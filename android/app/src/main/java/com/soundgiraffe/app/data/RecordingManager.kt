package com.soundgiraffe.app.data

import android.content.Context
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.os.SystemClock
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.OutputStream
import java.io.RandomAccessFile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

private const val MAX_RECORDING_MS = 600_000L
private const val MAX_RECORDING_BYTES = 512L * 1024L * 1024L
private const val TICK_MS = 250L
private const val BIT_RATE = 128_000
private const val WAV_HEADER_BYTES = 44
private const val WAV_FRAMES_PER_READ = 2048
private const val STOP_JOIN_TIMEOUT_MS = 5_000L
private const val MIME_WAV = "audio/wav"
private const val MIME_M4A = "audio/mp4"

enum class RecordFormat { Wav16, Wav24, AacM4a }

enum class RecordChannels { Mono, Stereo }

data class RecordOptions(
    val format: RecordFormat = RecordFormat.Wav16,
    val sampleRate: Int = 44_100,
    val channels: RecordChannels = RecordChannels.Stereo,
)

data class RecordingState(
    val isRecording: Boolean,
    val elapsedMs: Long,
    val file: File? = null,
    val error: String? = null,
    val options: RecordOptions = RecordOptions(),
    val bytes: Long = 0L,
)

private val RecordChannels.channelCount: Int
    get() = if (this == RecordChannels.Mono) 1 else 2

object RecordingManager {
    private val lock = Any()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var recorder: MediaRecorder? = null
    private var wavSession: WavSession? = null
    private var timerJob: Job? = null
    private var outputFile: File? = null
    private var activeOptions: RecordOptions = RecordOptions()
    private var appContext: Context? = null
    private var startedAtMs = 0L
    private var callback: ((RecordingState) -> Unit)? = null
    private var state = RecordingState(false, 0L)

    fun startRecording(
        context: Context,
        options: RecordOptions = RecordOptions(),
        onState: (RecordingState) -> Unit,
    ): Boolean {
        val app = context.applicationContext ?: context
        synchronized(lock) {
            if (hasActiveRecorderLocked()) {
                val busy = state.copy(isRecording = true, error = "Recording already in progress")
                state = busy
                onState(busy)
                return false
            }
        }
        if (options.sampleRate !in 8_000..192_000) {
            return failStart(onState, "Unsupported sample rate: ${options.sampleRate} Hz", options)
        }
        val dir = recordingsDir(app)
        if (!dir.isDirectory && !dir.mkdirs()) {
            return failStart(onState, "Could not create recordings directory", options)
        }
        val extension = if (options.format == RecordFormat.AacM4a) "m4a" else "wav"
        val file = File(dir, "recording-${System.currentTimeMillis()}.$extension")
        return if (options.format == RecordFormat.AacM4a) {
            startAac(app, file, options, onState)
        } else {
            startWav(app, file, options, onState)
        }
    }

    fun stopRecording(): File? = stopInternal(keepFile = true)

    fun cancelRecording(): Boolean {
        val wasRecording = synchronized(lock) { hasActiveRecorderLocked() }
        if (!wasRecording) return false
        stopInternal(keepFile = false)
        return true
    }

    fun isRecording(): Boolean = synchronized(lock) { hasActiveRecorderLocked() }

    fun elapsedMs(): Long = synchronized(lock) {
        if (hasActiveRecorderLocked()) {
            activeElapsedLocked()
        } else {
            state.elapsedMs
        }
    }

    private fun hasActiveRecorderLocked(): Boolean = recorder != null || wavSession != null

    private fun activeElapsedLocked(): Long =
        (SystemClock.elapsedRealtime() - startedAtMs).coerceIn(0L, MAX_RECORDING_MS)

    private fun startAac(
        context: Context,
        file: File,
        options: RecordOptions,
        onState: (RecordingState) -> Unit,
    ): Boolean {
        var newRecorder: MediaRecorder? = null
        try {
            newRecorder = createMediaRecorder(context)
            newRecorder.setAudioSource(MediaRecorder.AudioSource.MIC)
            newRecorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            newRecorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            newRecorder.setAudioEncodingBitRate(BIT_RATE)
            newRecorder.setAudioSamplingRate(options.sampleRate)
            newRecorder.setAudioChannels(options.channels.channelCount)
            newRecorder.setOutputFile(file.absolutePath)
            newRecorder.prepare()
            newRecorder.start()
        } catch (e: Exception) {
            releaseQuietly(newRecorder)
            file.delete()
            return failStart(onState, e.describe(), options)
        }
        val startedAt = SystemClock.elapsedRealtime()
        return publishStarted(context, file, options, startedAt, 0L, newRecorder, null, onState)
    }

    private fun startWav(
        context: Context,
        file: File,
        options: RecordOptions,
        onState: (RecordingState) -> Unit,
    ): Boolean {
        val session = try {
            createWavSession(file, options)
        } catch (e: Exception) {
            file.delete()
            return failStart(onState, e.describe(), options)
        }
        try {
            session.start()
        } catch (e: Exception) {
            session.abort()
            file.delete()
            return failStart(onState, e.describe(), options)
        }
        return publishStarted(
            context = context,
            file = file,
            options = options,
            startedAt = session.startedAtMs,
            startedBytes = WAV_HEADER_BYTES.toLong(),
            mediaRecorder = null,
            wav = session,
            onState = onState,
        )
    }

    private fun publishStarted(
        context: Context,
        file: File,
        options: RecordOptions,
        startedAt: Long,
        startedBytes: Long,
        mediaRecorder: MediaRecorder?,
        wav: WavSession?,
        onState: (RecordingState) -> Unit,
    ): Boolean {
        val startedState = RecordingState(
            isRecording = true,
            elapsedMs = 0L,
            file = file,
            error = null,
            options = options,
            bytes = startedBytes,
        )
        synchronized(lock) {
            recorder = mediaRecorder
            wavSession = wav
            outputFile = file
            activeOptions = options
            appContext = context
            startedAtMs = startedAt
            callback = onState
            state = startedState
            timerJob?.cancel()
            timerJob = scope.launch { tickWhileRecording() }
        }
        onState(startedState)
        return true
    }

    private fun createWavSession(file: File, options: RecordOptions): WavSession {
        val sampleRate = options.sampleRate
        val channelCount = options.channels.channelCount
        val channelMask = if (channelCount == 2) {
            AudioFormat.CHANNEL_IN_STEREO
        } else {
            AudioFormat.CHANNEL_IN_MONO
        }
        val outputBits = if (options.format == RecordFormat.Wav24) 24 else 16
        val candidates = mutableListOf<Int>()
        if (options.format == RecordFormat.Wav24) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                candidates.add(AudioFormat.ENCODING_PCM_24BIT_PACKED)
            }
            candidates.add(AudioFormat.ENCODING_PCM_32BIT)
            candidates.add(AudioFormat.ENCODING_PCM_16BIT)
        } else {
            candidates.add(AudioFormat.ENCODING_PCM_16BIT)
        }
        var lastError: Exception? = null
        for (encoding in candidates) {
            try {
                val minBuffer = AudioRecord.getMinBufferSize(sampleRate, channelMask, encoding)
                if (minBuffer <= 0) continue
                val inputFrameBytes = inputBytesPerSample(encoding) * channelCount
                val bufferSizeBytes = maxOf(minBuffer * 2, inputFrameBytes * WAV_FRAMES_PER_READ)
                val record = openWavRecorder(
                    sampleRate = sampleRate,
                    channelMask = channelMask,
                    encoding = encoding,
                    bufferSizeBytes = bufferSizeBytes,
                ) ?: continue
                return WavSession(
                    file = file,
                    sampleRate = sampleRate,
                    channelCount = channelCount,
                    outputBits = outputBits,
                    inputEncoding = encoding,
                    audioRecord = record,
                )
            } catch (e: SecurityException) {
                throw e
            } catch (e: Exception) {
                lastError = e
            }
        }
        throw lastError ?: IllegalStateException(
            "No supported PCM input format for WAV recording at $sampleRate Hz",
        )
    }

    private fun openWavRecorder(
        sampleRate: Int,
        channelMask: Int,
        encoding: Int,
        bufferSizeBytes: Int,
    ): AudioRecord? {
        val audioFormat = AudioFormat.Builder()
            .setEncoding(encoding)
            .setSampleRate(sampleRate)
            .setChannelMask(channelMask)
            .build()
        val record = try {
            AudioRecord.Builder()
                .setAudioSource(MediaRecorder.AudioSource.MIC)
                .setAudioFormat(audioFormat)
                .setBufferSizeInBytes(bufferSizeBytes)
                .build()
        } catch (e: SecurityException) {
            throw e
        } catch (e: Exception) {
            return null
        }
        if (record.state != AudioRecord.STATE_INITIALIZED) {
            releaseAudioQuietly(record)
            return null
        }
        try {
            record.startRecording()
        } catch (e: SecurityException) {
            releaseAudioQuietly(record)
            throw e
        } catch (e: Exception) {
            releaseAudioQuietly(record)
            return null
        }
        if (record.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
            releaseAudioQuietly(record)
            return null
        }
        return record
    }

    private fun stopInternal(keepFile: Boolean): File? {
        val activeRecorder: MediaRecorder?
        val activeWav: WavSession?
        val file: File?
        val context: Context?
        val cb: ((RecordingState) -> Unit)?
        val elapsed: Long
        val options: RecordOptions
        synchronized(lock) {
            activeRecorder = recorder
            activeWav = wavSession
            file = outputFile
            context = appContext
            cb = callback
            options = activeOptions
            elapsed = activeElapsedLocked()
            recorder = null
            wavSession = null
            outputFile = null
            timerJob?.cancel()
            timerJob = null
        }
        if (activeRecorder == null && activeWav == null) return null

        var error: String? = null
        if (activeRecorder != null) {
            try {
                activeRecorder.stop()
            } catch (e: RuntimeException) {
                error = e.describe()
            } finally {
                releaseQuietly(activeRecorder)
            }
        }
        if (activeWav != null) {
            val wavError = activeWav.stop()
            if (wavError != null) error = wavError
        }

        val hasAudio = activeWav == null || activeWav.pcmBytes > 0L
        var savedFile: File? = null
        var savedBytes = 0L
        if (keepFile &&
            error == null &&
            hasAudio &&
            file != null &&
            file.exists() &&
            file.length() > 0L
        ) {
            savedFile = file
            savedBytes = file.length()
            context?.let {
                MediaScannerConnection.scanFile(
                    it,
                    arrayOf(file.absolutePath),
                    arrayOf(mimeFor(options.format)),
                    null,
                )
            }
        } else {
            if (error == null && keepFile) {
                error = "Recording produced no audio"
            }
            file?.delete()
        }

        val finalState = RecordingState(
            isRecording = false,
            elapsedMs = elapsed,
            file = savedFile,
            error = error,
            options = options,
            bytes = savedBytes,
        )
        synchronized(lock) {
            state = finalState
            callback = null
        }
        cb?.invoke(finalState)
        return savedFile
    }

    private suspend fun tickWhileRecording() {
        while (scope.isActive) {
            delay(TICK_MS)
            var snapshot: RecordingState? = null
            var shouldStop = false
            var cb: ((RecordingState) -> Unit)? = null
            synchronized(lock) {
                val activeRecorder = recorder
                val activeWav = wavSession
                if (activeRecorder == null && activeWav == null) return
                val elapsed = activeElapsedLocked()
                if (elapsed >= MAX_RECORDING_MS || activeWav?.finished == true) {
                    shouldStop = true
                } else {
                    val bytes = when {
                        activeWav != null -> activeWav.bytesWritten
                        outputFile != null -> outputFile?.length() ?: 0L
                        else -> 0L
                    }
                    state = state.copy(
                        isRecording = true,
                        elapsedMs = elapsed,
                        options = activeOptions,
                        bytes = bytes,
                    )
                    snapshot = state
                    cb = callback
                }
            }
            if (shouldStop) {
                stopRecording()
                return
            }
            snapshot?.let { cb?.invoke(it) }
        }
    }

    private fun recordingsDir(context: Context): File {
        val base = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC) ?: context.filesDir
        return File(base, "recordings")
    }

    private fun createMediaRecorder(context: Context): MediaRecorder =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            MediaRecorder(context)
        } else {
            @Suppress("DEPRECATION")
            MediaRecorder()
        }

    private fun failStart(
        onState: (RecordingState) -> Unit,
        message: String,
        options: RecordOptions = RecordOptions(),
    ): Boolean {
        val failed = RecordingState(
            isRecording = false,
            elapsedMs = 0L,
            error = message,
            options = options,
        )
        synchronized(lock) {
            state = failed
            callback = null
        }
        onState(failed)
        return false
    }

    private fun releaseQuietly(target: MediaRecorder?) {
        if (target == null) return
        try {
            target.release()
        } catch (_: RuntimeException) {
        }
    }

    private fun releaseAudioQuietly(target: AudioRecord?) {
        if (target == null) return
        try {
            target.release()
        } catch (_: RuntimeException) {
        }
    }

    private fun mimeFor(format: RecordFormat): String =
        if (format == RecordFormat.AacM4a) MIME_M4A else MIME_WAV

    private fun Exception.describe(): String =
        message?.takeIf { it.isNotBlank() } ?: javaClass.simpleName

    private class WavSession(
        private val file: File,
        private val sampleRate: Int,
        private val channelCount: Int,
        private val outputBits: Int,
        private val inputEncoding: Int,
        private val audioRecord: AudioRecord,
    ) {
        val startedAtMs: Long = SystemClock.elapsedRealtime()
        private val inputBytesPerSample = inputBytesPerSample(inputEncoding)
        private val outputBytesPerSample = outputBits / 8
        private val inputFrameBytes = inputBytesPerSample * channelCount
        private val outputFrameBytes = outputBytesPerSample * channelCount
        private val maxDataBytes: Long =
            ((MAX_RECORDING_BYTES - WAV_HEADER_BYTES.toLong()) / outputFrameBytes.toLong()) *
                outputFrameBytes.toLong()
        private val readBuffer = ByteArray(inputFrameBytes * WAV_FRAMES_PER_READ)
        private val encodeBuffer = ByteArray(WAV_FRAMES_PER_READ * outputFrameBytes)
        private var thread: Thread? = null

        @Volatile
        private var stopRequested = false

        @Volatile
        var pcmBytes: Long = 0L
            private set

        @Volatile
        private var error: String? = null

        @Volatile
        var finished: Boolean = false
            private set

        val bytesWritten: Long
            get() = WAV_HEADER_BYTES.toLong() + pcmBytes

        fun start() {
            val worker = Thread({ runWorker() }, "SoundGiraffeWavRecorder")
            thread = worker
            try {
                worker.start()
            } catch (e: RuntimeException) {
                stopRequested = true
                releaseAudio()
                finished = true
                throw e
            }
        }

        fun abort() {
            stopRequested = true
            releaseAudio()
            finished = true
        }

        fun stop(): String? {
            stopRequested = true
            try {
                audioRecord.stop()
            } catch (_: RuntimeException) {
            }
            val worker = thread
            if (worker != null) {
                try {
                    worker.join(STOP_JOIN_TIMEOUT_MS)
                } catch (_: InterruptedException) {
                    Thread.currentThread().interrupt()
                }
                if (worker.isAlive) {
                    releaseAudio()
                    try {
                        worker.join(STOP_JOIN_TIMEOUT_MS)
                    } catch (_: InterruptedException) {
                        Thread.currentThread().interrupt()
                    }
                }
            } else {
                releaseAudio()
                finished = true
            }
            return error
        }

        private fun runWorker() {
            var output: OutputStream? = null
            var failure: String? = null
            try {
                val buffered = BufferedOutputStream(FileOutputStream(file), 32 * 1024)
                output = buffered
                buffered.write(buildWavHeader(sampleRate, channelCount, outputBits, 0L))

                var pending = 0
                while (!stopRequested) {
                    val elapsed = SystemClock.elapsedRealtime() - startedAtMs
                    if (elapsed >= MAX_RECORDING_MS) break
                    if (pcmBytes >= maxDataBytes) break

                    val read = audioRecord.read(readBuffer, pending, readBuffer.size - pending)
                    if (read < 0) {
                        if (!stopRequested) failure = "AudioRecord read failed ($read)"
                        break
                    }
                    if (read == 0) continue

                    val total = pending + read
                    val frames = total / inputFrameBytes
                    pending = total - frames * inputFrameBytes
                    if (frames > 0) {
                        val remaining = maxDataBytes - pcmBytes
                        val framesAllowed = minOf(
                            frames.toLong(),
                            remaining / outputFrameBytes.toLong(),
                        ).toInt()
                        if (framesAllowed > 0) {
                            val encoded = encodePcm(framesAllowed)
                            buffered.write(encodeBuffer, 0, encoded)
                            pcmBytes += encoded.toLong()
                        }
                        if (framesAllowed < frames) break
                    }
                    if (pending > 0) {
                        System.arraycopy(
                            readBuffer,
                            frames * inputFrameBytes,
                            readBuffer,
                            0,
                            pending,
                        )
                    }
                    if (pcmBytes >= maxDataBytes) break
                }
            } catch (e: SecurityException) {
                failure = e.describe()
            } catch (e: IOException) {
                failure = e.describe()
            } catch (e: RuntimeException) {
                failure = e.describe()
            } finally {
                error = failure
                try {
                    output?.close()
                } catch (_: IOException) {
                }
                if (file.exists() && file.length() >= WAV_HEADER_BYTES) {
                    try {
                        patchWavHeader(
                            file = file,
                            sampleRate = sampleRate,
                            channelCount = channelCount,
                            bitsPerSample = outputBits,
                            dataBytes = pcmBytes,
                        )
                    } catch (_: IOException) {
                    }
                }
                releaseAudio()
                finished = true
            }
        }

        private fun encodePcm(frames: Int): Int {
            val samples = frames * channelCount
            if (outputBits == 16 && inputBytesPerSample == 2) {
                val count = samples * 2
                System.arraycopy(readBuffer, 0, encodeBuffer, 0, count)
                return count
            }
            if (outputBits == 24 && inputEncoding == AudioFormat.ENCODING_PCM_24BIT_PACKED) {
                val count = samples * 3
                System.arraycopy(readBuffer, 0, encodeBuffer, 0, count)
                return count
            }
            var inIndex = 0
            var outIndex = 0
            if (outputBits == 24) {
                repeat(samples) {
                    val value24 = when (inputEncoding) {
                        AudioFormat.ENCODING_PCM_16BIT -> {
                            val lo = readBuffer[inIndex].toInt() and 0xff
                            val hi = readBuffer[inIndex + 1].toInt()
                            val sample16 = ((hi shl 8) or lo).toShort().toInt()
                            inIndex += 2
                            sample16 shl 8
                        }
                        AudioFormat.ENCODING_PCM_32BIT -> {
                            val b0 = readBuffer[inIndex].toInt() and 0xff
                            val b1 = readBuffer[inIndex + 1].toInt() and 0xff
                            val b2 = readBuffer[inIndex + 2].toInt() and 0xff
                            val b3 = readBuffer[inIndex + 3].toInt()
                            val sample32 = (b3 shl 24) or (b2 shl 16) or (b1 shl 8) or b0
                            inIndex += 4
                            sample32 shr 8
                        }
                        else -> {
                            val b0 = readBuffer[inIndex].toInt() and 0xff
                            val b1 = readBuffer[inIndex + 1].toInt() and 0xff
                            val b2 = readBuffer[inIndex + 2].toInt()
                            inIndex += 3
                            (b2 shl 16) or (b1 shl 8) or b0
                        }
                    }
                    encodeBuffer[outIndex] = value24.toByte()
                    encodeBuffer[outIndex + 1] = (value24 shr 8).toByte()
                    encodeBuffer[outIndex + 2] = (value24 shr 16).toByte()
                    outIndex += 3
                }
            }
            return outIndex
        }

        private fun releaseAudio() {
            try {
                if (audioRecord.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                    audioRecord.stop()
                }
            } catch (_: RuntimeException) {
            }
            try {
                audioRecord.release()
            } catch (_: RuntimeException) {
            }
        }
    }
}

private fun inputBytesPerSample(encoding: Int): Int = when (encoding) {
    AudioFormat.ENCODING_PCM_16BIT -> 2
    AudioFormat.ENCODING_PCM_24BIT_PACKED -> 3
    AudioFormat.ENCODING_PCM_32BIT -> 4
    else -> 2
}

private fun buildWavHeader(
    sampleRate: Int,
    channelCount: Int,
    bitsPerSample: Int,
    dataBytes: Long,
): ByteArray {
    val header = ByteArray(WAV_HEADER_BYTES)
    val blockAlign = channelCount * (bitsPerSample / 8)
    val byteRate = sampleRate * blockAlign
    val dataSize = dataBytes.coerceIn(0L, Int.MAX_VALUE.toLong()).toInt()
    writeAscii(header, 0, "RIFF")
    writeLe32(header, 4, 36 + dataSize)
    writeAscii(header, 8, "WAVE")
    writeAscii(header, 12, "fmt ")
    writeLe32(header, 16, 16)
    writeLe16(header, 20, 1)
    writeLe16(header, 22, channelCount)
    writeLe32(header, 24, sampleRate)
    writeLe32(header, 28, byteRate)
    writeLe16(header, 32, blockAlign)
    writeLe16(header, 34, bitsPerSample)
    writeAscii(header, 36, "data")
    writeLe32(header, 40, dataSize)
    return header
}

private fun patchWavHeader(
    file: File,
    sampleRate: Int,
    channelCount: Int,
    bitsPerSample: Int,
    dataBytes: Long,
) {
    val header = buildWavHeader(sampleRate, channelCount, bitsPerSample, dataBytes)
    RandomAccessFile(file, "rw").use { raf ->
        raf.seek(0L)
        raf.write(header)
    }
}

private fun writeAscii(target: ByteArray, offset: Int, text: String) {
    for (index in text.indices) {
        target[offset + index] = text[index].code.toByte()
    }
}

private fun writeLe16(target: ByteArray, offset: Int, value: Int) {
    target[offset] = value.toByte()
    target[offset + 1] = (value shr 8).toByte()
}

private fun writeLe32(target: ByteArray, offset: Int, value: Int) {
    target[offset] = value.toByte()
    target[offset + 1] = (value shr 8).toByte()
    target[offset + 2] = (value shr 16).toByte()
    target[offset + 3] = (value shr 24).toByte()
}
