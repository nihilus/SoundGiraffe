package com.soundgiraffe.app.data

import android.content.Context
import android.content.res.AssetFileDescriptor
import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.os.SystemClock
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/** Decodes local audio files into a bounded peak-amplitude envelope for waveform display. */
object WaveformAnalyzer {
    const val MAX_BUCKETS = 2048
    const val DEFAULT_BUCKETS = 256
    const val MAX_DECODED_SAMPLES = 32_000_000L
    const val MAX_INPUT_BYTES = 64L * 1024L * 1024L

    private const val MAX_DECODE_TIME_MS = 15_000L
    private const val MAX_CODEC_ITERATIONS = 250_000
    private const val CODEC_TIMEOUT_US = 10_000L
    private const val CHUNK_FRAMES = 512
    private const val PROCESS_UNSUPPORTED = -2
    private const val PROCESS_LIMIT_EXCEEDED = -1

    private val GOLDEN_RATIO_64 = 0x9E3779B97F4A7C15uL.toLong()
    private val MIX_64_A = 0xBF58476D1CE4E5B9uL.toLong()
    private val MIX_64_B = 0x94D049BB133111EBuL.toLong()

    data class Peaks(val durationMs: Long, val buckets: FloatArray)

    /** True only for local file/content URIs; network radio streams are never decoded. */
    fun isLocalUri(uri: Uri): Boolean = when (uri.scheme?.lowercase()) {
        null, "", "file", "content" -> uri.toString().isNotBlank()
        else -> false
    }

    /**
     * Decodes [uri] off the main thread and returns normalized absolute peaks in [0, 1].
     * Returns null for unsupported formats, radio streams, bound violations and decode errors.
     */
    fun analyze(context: Context, uri: Uri, buckets: Int = DEFAULT_BUCKETS): Peaks? {
        if (!isLocalUri(uri)) return null
        val bucketCount = buckets.coerceIn(1, MAX_BUCKETS)
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        var codecStarted = false
        var source: OpenedSource? = null
        try {
            source = openSource(context, uri, extractor) ?: return null
            val trackIndex = (0 until extractor.trackCount).firstOrNull { index ->
                val mime = extractor.getTrackFormat(index).getString(MediaFormat.KEY_MIME)
                mime != null && mime.startsWith("audio/")
            } ?: return null
            extractor.selectTrack(trackIndex)
            val inputFormat = extractor.getTrackFormat(trackIndex)
            val mime = inputFormat.getString(MediaFormat.KEY_MIME) ?: return null
            val formatDurationUs = if (inputFormat.containsKey(MediaFormat.KEY_DURATION)) {
                inputFormat.getLong(MediaFormat.KEY_DURATION).coerceAtLeast(0L)
            } else {
                0L
            }

            codec = MediaCodec.createDecoderByType(mime)
            codec.configure(inputFormat, null, null, 0)
            codec.start()
            codecStarted = true

            val info = MediaCodec.BufferInfo()
            var inputDone = false
            var outputDone = false
            var channels = inputFormat.getInteger(MediaFormat.KEY_CHANNEL_COUNT, 1).coerceAtLeast(1)
            var sampleRate = inputFormat.getInteger(MediaFormat.KEY_SAMPLE_RATE, 44_100).coerceAtLeast(1)
            var pcmEncoding = AudioFormat.ENCODING_PCM_16BIT
            val accumulator = PeakAccumulator(CHUNK_FRAMES)
            val deadlineUptimeMs = SystemClock.uptimeMillis() + MAX_DECODE_TIME_MS
            var iterations = 0

            while (!outputDone) {
                iterations++
                if (iterations > MAX_CODEC_ITERATIONS || SystemClock.uptimeMillis() > deadlineUptimeMs) {
                    return null
                }

                if (!inputDone) {
                    val inputIndex = codec.dequeueInputBuffer(CODEC_TIMEOUT_US)
                    if (inputIndex >= 0) {
                        val inputBuffer = codec.getInputBuffer(inputIndex)
                        if (inputBuffer == null) {
                            codec.queueInputBuffer(
                                inputIndex,
                                0,
                                0,
                                0L,
                                MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                            )
                            inputDone = true
                        } else {
                            val sampleSize = runCatching {
                                extractor.readSampleData(inputBuffer, 0)
                            }.getOrDefault(-1)
                            if (sampleSize < 0) {
                                codec.queueInputBuffer(
                                    inputIndex,
                                    0,
                                    0,
                                    0L,
                                    MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                                )
                                inputDone = true
                            } else {
                                val sampleTime = extractor.sampleTime.coerceAtLeast(0L)
                                codec.queueInputBuffer(inputIndex, 0, sampleSize, sampleTime, 0)
                                extractor.advance()
                            }
                        }
                    }
                }

                val outputIndex = codec.dequeueOutputBuffer(info, CODEC_TIMEOUT_US)
                when {
                    outputIndex == MediaCodec.INFO_TRY_AGAIN_LATER -> Unit
                    outputIndex == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        val outputFormat = codec.outputFormat
                        channels = outputFormat
                            .getInteger(MediaFormat.KEY_CHANNEL_COUNT, channels)
                            .coerceAtLeast(1)
                        sampleRate = outputFormat
                            .getInteger(MediaFormat.KEY_SAMPLE_RATE, sampleRate)
                            .coerceAtLeast(1)
                        pcmEncoding = if (outputFormat.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                            outputFormat.getInteger(MediaFormat.KEY_PCM_ENCODING)
                        } else {
                            AudioFormat.ENCODING_PCM_16BIT
                        }
                    }
                    outputIndex >= 0 -> {
                        val endOfStream =
                            info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                        if (info.size > 0) {
                            val outputBuffer = codec.getOutputBuffer(outputIndex)
                            if (outputBuffer != null) {
                                val remaining = MAX_DECODED_SAMPLES - accumulator.totalFrames
                                val added = processOutputBuffer(
                                    buffer = outputBuffer,
                                    info = info,
                                    channels = channels,
                                    pcmEncoding = pcmEncoding,
                                    accumulator = accumulator,
                                    frameBudget = remaining,
                                )
                                if (added < 0) return null
                            }
                        }
                        codec.releaseOutputBuffer(outputIndex, false)
                        if (endOfStream) outputDone = true
                    }
                }
            }

            val totalFrames = accumulator.totalFrames
            if (totalFrames <= 0L) return null
            val durationMs = if (formatDurationUs > 0L) {
                (formatDurationUs + 500L) / 1000L
            } else {
                (totalFrames * 1000L) / sampleRate
            }
            if (durationMs <= 0L) return null
            return Peaks(durationMs = durationMs, buckets = accumulator.toBuckets(bucketCount))
        } catch (_: Exception) {
            return null
        } catch (_: LinkageError) {
            return null
        } finally {
            if (codec != null) {
                if (codecStarted) {
                    runCatching { codec.stop() }
                }
                runCatching { codec.release() }
            }
            runCatching { extractor.release() }
            source?.afd?.let { afd -> runCatching { afd.close() } }
        }
    }

    /** Deterministic fallback envelope used when real decoding is unavailable. */
    fun renderSynthetic(durationMs: Long, buckets: Int = 256, seed: Long = 1): FloatArray {
        val count = buckets.coerceIn(1, MAX_BUCKETS)
        val out = FloatArray(count)
        val durationPhase = (durationMs.coerceAtLeast(0L) % 16_000L).toDouble() / 16_000.0
        val phase = ((seed and 31L).toDouble() / 31.0 + durationPhase) * PI
        for (i in 0 until count) {
            val ratio = if (count == 1) 0.0 else i.toDouble() / (count - 1).toDouble()
            var hash = seed xor ((i + 1).toLong() * GOLDEN_RATIO_64)
            hash = (hash xor (hash ushr 30)) * MIX_64_A
            hash = (hash xor (hash ushr 27)) * MIX_64_B
            hash = hash xor (hash ushr 31)
            val noise = (hash and 0xFFFFL).toDouble() / 65535.0
            val envelope = 0.35 + 0.65 * abs(sin(ratio * 7.0 * PI + phase))
            val beat = 0.72 + 0.28 * abs(cos(ratio * 64.0 * PI))
            out[i] = (0.07 + envelope * beat * (0.32 + 0.68 * noise))
                .coerceIn(0.05, 1.0)
                .toFloat()
        }
        return out
    }

    private data class OpenedSource(val afd: AssetFileDescriptor?)

    private fun openSource(
        context: Context,
        uri: Uri,
        extractor: MediaExtractor,
    ): OpenedSource? {
        return when (uri.scheme?.lowercase()) {
            "content" -> {
                val afd = context.contentResolver.openAssetFileDescriptor(uri, "r")
                    ?: return null
                val length = afd.length.takeIf { it >= 0L }
                    ?: afd.parcelFileDescriptor.statSize
                if (length > MAX_INPUT_BYTES) {
                    runCatching { afd.close() }
                    return null
                }
                if (length == 0L) {
                    runCatching { afd.close() }
                    return null
                }
                if (length > 0L) {
                    extractor.setDataSource(afd.fileDescriptor, afd.startOffset, length)
                    OpenedSource(afd)
                } else {
                    runCatching { afd.close() }
                    extractor.setDataSource(context, uri, null)
                    OpenedSource(null)
                }
            }
            "file", null, "" -> {
                val path = if (uri.scheme.isNullOrEmpty()) uri.toString() else uri.path
                if (path.isNullOrBlank()) return null
                val file = File(path)
                if (!file.isFile || file.length() <= 0L || file.length() > MAX_INPUT_BYTES) {
                    return null
                }
                extractor.setDataSource(path)
                OpenedSource(null)
            }
            else -> null
        }
    }

    private fun processOutputBuffer(
        buffer: ByteBuffer,
        info: MediaCodec.BufferInfo,
        channels: Int,
        pcmEncoding: Int,
        accumulator: PeakAccumulator,
        frameBudget: Long,
    ): Int {
        if (frameBudget <= 0L) return PROCESS_LIMIT_EXCEEDED
        val view = buffer.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        val offset = info.offset.coerceAtLeast(0)
        val size = info.size.coerceAtLeast(0).coerceAtMost(view.capacity() - offset)
        if (size <= 0) return 0
        view.position(offset)
        view.limit(offset + size)

        val isFloat = when (pcmEncoding) {
            AudioFormat.ENCODING_PCM_FLOAT -> true
            AudioFormat.ENCODING_PCM_16BIT, AudioFormat.ENCODING_DEFAULT -> false
            else -> return PROCESS_UNSUPPORTED
        }
        val bytesPerSample = if (isFloat) 4 else 2
        val bytesPerFrame = bytesPerSample * channels
        val frames = size / bytesPerFrame
        if (frames <= 0) return 0
        if (frames.toLong() > frameBudget) return PROCESS_LIMIT_EXCEEDED

        if (isFloat) {
            val floats = view.asFloatBuffer()
            for (frame in 0 until frames) {
                val base = frame * channels
                var sum = 0f
                for (channel in 0 until channels) {
                    val sample = floats.get(base + channel)
                    if (sample.isFinite()) sum += sample
                }
                val mono = sum / channels
                accumulator.add(abs(mono).coerceIn(0f, 1f))
            }
        } else {
            val shorts = view.asShortBuffer()
            val invScale = 1f / 32768f
            for (frame in 0 until frames) {
                val base = frame * channels
                var sum = 0f
                for (channel in 0 until channels) {
                    sum += shorts.get(base + channel).toInt() * invScale
                }
                val mono = sum / channels
                accumulator.add(abs(mono).coerceIn(0f, 1f))
            }
        }
        return frames
    }

    private class PeakAccumulator(private val chunkFrames: Int) {
        private var peaks = FloatArray(1024)
        private var chunkCount = 0
        private var currentMax = 0f
        private var currentFrames = 0
        var totalFrames = 0L
            private set

        fun add(value: Float) {
            if (value > currentMax) currentMax = value
            currentFrames++
            totalFrames++
            if (currentFrames >= chunkFrames) flushChunk()
        }

        private fun flushChunk() {
            if (currentFrames <= 0) return
            if (chunkCount == peaks.size) peaks = peaks.copyOf(peaks.size * 2)
            peaks[chunkCount++] = currentMax
            currentMax = 0f
            currentFrames = 0
        }

        fun toBuckets(buckets: Int): FloatArray {
            flushChunk()
            val out = FloatArray(buckets)
            val frames = totalFrames
            if (frames <= 0L || chunkCount == 0) return out
            var frameCursor = 0L
            for (i in 0 until chunkCount) {
                val start = frameCursor
                val end = (start + chunkFrames).coerceAtMost(frames)
                if (end <= start) break
                frameCursor = end
                val peak = peaks[i]
                val firstBucket = ((start * buckets) / frames).toInt().coerceIn(0, buckets - 1)
                val lastBucket = (((end - 1) * buckets) / frames).toInt().coerceIn(0, buckets - 1)
                for (bucket in firstBucket..lastBucket) {
                    if (peak > out[bucket]) out[bucket] = peak
                }
            }
            return out
        }
    }
}
