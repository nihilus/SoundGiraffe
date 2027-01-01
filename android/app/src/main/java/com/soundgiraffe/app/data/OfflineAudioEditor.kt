package com.soundgiraffe.app.data

import java.io.File
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.roundToInt

/** Decoded interleaved PCM samples plus stream format metadata. */
data class DecodedAudio(
    val samples: FloatArray,
    val channels: Int,
    val sampleRate: Int,
) {
    val frames: Int get() = if (channels <= 0) 0 else samples.size / channels

    val rate: Int get() = sampleRate

    val durationMs: Long
        get() = if (sampleRate <= 0) 0L else frames * 1000L / sampleRate

    val peak: Float
        get() {
            var value = 0f
            for (sample in samples) {
                if (!sample.isFinite()) continue
                val magnitude = abs(sample)
                if (magnitude > value) value = magnitude
            }
            return value
        }

    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is DecodedAudio) return false
        return channels == other.channels &&
            sampleRate == other.sampleRate &&
            samples.contentEquals(other.samples)
    }

    override fun hashCode(): Int {
        var result = channels
        result = 31 * result + sampleRate
        result = 31 * result + samples.contentHashCode()
        return result
    }
}

sealed class EditOp {
    data class FadeIn(val ms: Long) : EditOp() {
        constructor(ms: Int) : this(ms.toLong())
    }

    data class FadeOut(val ms: Long) : EditOp() {
        constructor(ms: Int) : this(ms.toLong())
    }

    data class Normalize(val targetDb: Float = -1f) : EditOp() {
        constructor(targetDb: Double) : this(targetDb.toFloat())
    }

    data object Reverse : EditOp()

    data class Trim(val startMs: Long, val endMs: Long) : EditOp() {
        constructor(startMs: Int, endMs: Int) : this(startMs.toLong(), endMs.toLong())
    }

    data class Gain(val db: Float) : EditOp() {
        constructor(db: Double) : this(db.toFloat())
    }

    data class Silence(val startMs: Long, val endMs: Long) : EditOp() {
        constructor(startMs: Int, endMs: Int) : this(startMs.toLong(), endMs.toLong())
    }
}

object OfflineAudioEditor {
    const val MAX_FILE_BYTES = 64L * 1024L * 1024L
    const val MAX_TOTAL_SAMPLES = 32_000_000
    const val BIT_DEPTH_PCM16 = 16
    const val BIT_DEPTH_PCM24 = 24
    const val BIT_DEPTH_FLOAT32 = 32

    private const val WAV_HEADER_BYTES = 44
    private const val FORMAT_PCM = 1
    private const val FORMAT_FLOAT = 3
    private const val FORMAT_EXTENSIBLE = 0xFFFE

    fun applyChain(
        samples: FloatArray,
        channels: Int,
        rate: Int,
        ops: List<EditOp>,
    ): FloatArray {
        validateParameters(samples, channels, rate)
        var current = sanitize(samples)
        for (op in ops) {
            current = applyEditToClean(current, channels, rate, op)
        }
        return current
    }

    fun applyEdit(
        samples: FloatArray,
        channels: Int,
        rate: Int,
        op: EditOp,
    ): FloatArray = applyChain(samples, channels, rate, listOf(op))

    private fun applyEditToClean(
        samples: FloatArray,
        channels: Int,
        rate: Int,
        op: EditOp,
    ): FloatArray {
        val frames = samples.size / channels
        return when (op) {
            is EditOp.FadeIn -> {
                val count = msToFrames(op.ms, rate).coerceAtMost(frames)
                val out = samples.copyOf()
                for (frame in 0 until count) {
                    val gain = frame.toFloat() / count.toFloat()
                    val base = frame * channels
                    for (channel in 0 until channels) out[base + channel] *= gain
                }
                out
            }
            is EditOp.FadeOut -> {
                val count = msToFrames(op.ms, rate).coerceAtMost(frames)
                val out = samples.copyOf()
                val start = frames - count
                for (offset in 0 until count) {
                    val gain = (count - 1 - offset).toFloat() / count.toFloat()
                    val base = (start + offset) * channels
                    for (channel in 0 until channels) out[base + channel] *= gain
                }
                out
            }
            is EditOp.Normalize -> {
                require(op.targetDb.isFinite()) { "normalize targetDb must be finite" }
                val peak = samples.maxOfOrNull { abs(it) } ?: 0f
                if (peak <= 0f) return samples.copyOf()
                val gain = 10.0.pow(op.targetDb.toDouble() / 20.0) / peak.toDouble()
                require(gain.isFinite()) { "normalize targetDb out of range" }
                FloatArray(samples.size) { index -> (samples[index].toDouble() * gain).toFloat() }
            }
            EditOp.Reverse -> {
                val out = FloatArray(samples.size)
                for (frame in 0 until frames) {
                    val sourceBase = (frames - 1 - frame) * channels
                    val targetBase = frame * channels
                    for (channel in 0 until channels) {
                        out[targetBase + channel] = samples[sourceBase + channel]
                    }
                }
                out
            }
            is EditOp.Trim -> {
                val start = msToFrames(op.startMs, rate).coerceIn(0, frames)
                val end = msToFrames(op.endMs, rate).coerceIn(start, frames)
                samples.copyOfRange(start * channels, end * channels)
            }
            is EditOp.Gain -> {
                require(op.db.isFinite()) { "gain db must be finite" }
                val factor = 10.0.pow(op.db.toDouble() / 20.0)
                require(factor.isFinite()) { "gain db out of range" }
                FloatArray(samples.size) { index -> (samples[index].toDouble() * factor).toFloat() }
            }
            is EditOp.Silence -> {
                val start = msToFrames(op.startMs, rate).coerceIn(0, frames)
                val end = msToFrames(op.endMs, rate).coerceIn(0, frames)
                val out = samples.copyOf()
                if (end > start) {
                    out.fill(0f, start * channels, end * channels)
                }
                out
            }
        }
    }

    fun decodeWav(bytes: ByteArray): DecodedAudio {
        require(bytes.size <= MAX_FILE_BYTES) {
            "WAV input ${bytes.size} bytes exceeds $MAX_FILE_BYTES byte limit"
        }
        require(bytes.size >= 12) { "not a RIFF/WAVE file" }
        require(ascii(bytes, 0, 4) == "RIFF" && ascii(bytes, 8, 4) == "WAVE") {
            "not a RIFF/WAVE file"
        }
        val declaredEnd = leU32(bytes, 4).toLong() + 8L
        require(declaredEnd <= bytes.size.toLong()) { "truncated RIFF/WAVE data" }
        val end = declaredEnd.toInt()

        var fmtTag = -1
        var fmtStart = -1
        var fmtSize = 0
        var dataStart = -1
        var dataSize = 0
        var offset = 12
        while (offset + 8 <= end) {
            val id = ascii(bytes, offset, 4)
            val size = leU32(bytes, offset + 4).toLong()
            val chunkStart = offset + 8
            val chunkEnd = chunkStart + size
            require(chunkEnd <= end) { "truncated WAV chunk '$id'" }
            when (id) {
                "fmt " -> {
                    fmtTag = leU16(bytes, chunkStart)
                    fmtStart = chunkStart
                    fmtSize = size.toInt()
                }
                "data" -> {
                    if (dataStart < 0) {
                        dataStart = chunkStart
                        dataSize = size.toInt()
                    }
                }
            }
            val next = chunkEnd + (size and 1L)
            offset = if (next > end) end else next.toInt()
        }
        require(fmtTag >= 0) { "WAV fmt chunk is missing" }
        require(fmtSize >= 16) { "WAV fmt chunk is too short" }
        require(dataStart >= 0) { "WAV data chunk is missing" }

        val channels = leU16(bytes, fmtStart + 2)
        val sampleRate = leU32(bytes, fmtStart + 4)
        val byteRate = leU32(bytes, fmtStart + 8)
        val blockAlign = leU16(bytes, fmtStart + 12)
        val bitsPerSample = leU16(bytes, fmtStart + 14)
        var tag = fmtTag
        if (fmtTag == FORMAT_EXTENSIBLE) {
            require(fmtSize >= 40) { "WAV extensible fmt chunk is too short" }
            tag = leU16(bytes, fmtStart + 24)
        }
        require(channels > 0) { "WAV channels must be greater than zero" }
        require(sampleRate > 0) { "WAV sample rate must be greater than zero" }
        val bytesPerSample = when (tag) {
            FORMAT_PCM -> when (bitsPerSample) {
                16, 24 -> bitsPerSample / 8
                else -> throw IllegalArgumentException("unsupported WAV bit depth $bitsPerSample")
            }
            FORMAT_FLOAT -> {
                require(bitsPerSample == 32) { "unsupported WAV bit depth $bitsPerSample" }
                4
            }
            else -> throw IllegalArgumentException("unsupported WAV format tag $fmtTag")
        }
        val expectedAlign = channels.toLong() * bytesPerSample.toLong()
        require(expectedAlign <= 0xFFFFL && blockAlign.toLong() == expectedAlign) {
            "WAV block align $blockAlign does not match expected $expectedAlign"
        }
        val expectedByteRate = sampleRate.toLong() * blockAlign.toLong()
        require(byteRate.toLong() == expectedByteRate) {
            "WAV byte rate does not match sample rate and block align"
        }
        require(dataSize % blockAlign == 0) { "truncated PCM frame" }

        val totalFrames = dataSize / blockAlign
        val maxFrames = MAX_TOTAL_SAMPLES / channels
        val frames = totalFrames.coerceAtMost(maxFrames)
        val sampleCount = frames * channels
        val out = FloatArray(sampleCount)
        var source = dataStart
        var target = 0
        when {
            tag == FORMAT_FLOAT -> {
                for (index in 0 until sampleCount) {
                    val raw = leU32(bytes, source + index * 4)
                    val value = Float.fromBits(raw)
                    out[target++] = if (value.isFinite()) value else 0f
                }
            }
            bytesPerSample == 2 -> {
                for (index in 0 until sampleCount) {
                    val raw = leU16(bytes, source + index * 2).toShort().toInt()
                    out[target++] = raw / 32768f
                }
            }
            else -> {
                for (index in 0 until sampleCount) {
                    val position = source + index * 3
                    var raw = (bytes[position].toInt() and 0xFF) or
                        ((bytes[position + 1].toInt() and 0xFF) shl 8) or
                        ((bytes[position + 2].toInt() and 0xFF) shl 16)
                    if ((raw and 0x800000) != 0) raw = raw or -0x1000000
                    out[target++] = raw / 8_388_608f
                }
            }
        }
        return DecodedAudio(out, channels, sampleRate)
    }

    fun encodeWav(
        samples: FloatArray,
        channels: Int,
        rate: Int,
        bitDepth: Int = BIT_DEPTH_PCM24,
    ): ByteArray {
        validateParameters(samples, channels, rate)
        require(samples.size <= MAX_TOTAL_SAMPLES) {
            "sample count ${samples.size} exceeds $MAX_TOTAL_SAMPLES sample limit"
        }
        val bytesPerSample = when (bitDepth) {
            BIT_DEPTH_PCM16 -> 2
            BIT_DEPTH_PCM24 -> 3
            BIT_DEPTH_FLOAT32 -> 4
            else -> throw IllegalArgumentException(
                "unsupported WAV bit depth $bitDepth (expected 16, 24 or 32-bit float)",
            )
        }
        val blockAlign = channels.toLong() * bytesPerSample
        require(blockAlign <= 0xFFFFL) { "WAV block align exceeds 16-bit field" }
        val byteRate = rate.toLong() * blockAlign
        require(byteRate <= 0xFFFFFFFFL) { "WAV byte rate exceeds 32-bit field" }
        val dataBytes = samples.size.toLong() * bytesPerSample
        val totalBytes = WAV_HEADER_BYTES.toLong() + dataBytes
        require(totalBytes <= MAX_FILE_BYTES) {
            "WAV output $totalBytes bytes exceeds $MAX_FILE_BYTES byte limit"
        }
        require(totalBytes - 8L <= 0xFFFFFFFFL) { "WAV output exceeds RIFF size limit" }

        val out = ByteArray(totalBytes.toInt())
        writeAscii(out, 0, "RIFF")
        writeU32(out, 4, (totalBytes - 8L).toInt())
        writeAscii(out, 8, "WAVE")
        writeAscii(out, 12, "fmt ")
        writeU32(out, 16, 16)
        writeU16(out, 20, if (bitDepth == BIT_DEPTH_FLOAT32) FORMAT_FLOAT else FORMAT_PCM)
        writeU16(out, 22, channels)
        writeU32(out, 24, rate)
        writeU32(out, 28, byteRate.toInt())
        writeU16(out, 32, blockAlign.toInt())
        writeU16(out, 34, bitDepth)
        writeAscii(out, 36, "data")
        writeU32(out, 40, dataBytes.toInt())

        var offset = WAV_HEADER_BYTES
        when (bitDepth) {
            BIT_DEPTH_PCM16 -> {
                for (sample in samples) {
                    val value = if (!sample.isFinite()) {
                        0
                    } else {
                        val clamped = sample.coerceIn(-1f, 1f)
                        val scaled = if (clamped < 0f) clamped * 32768f else clamped * 32767f
                        scaled.roundToInt()
                    }
                    out[offset++] = (value and 0xFF).toByte()
                    out[offset++] = ((value shr 8) and 0xFF).toByte()
                }
            }
            BIT_DEPTH_PCM24 -> {
                for (sample in samples) {
                    val value = if (!sample.isFinite()) {
                        0
                    } else {
                        val clamped = sample.coerceIn(-1f, 1f)
                        val scaled = if (clamped < 0f) clamped * 8_388_608f else clamped * 8_388_607f
                        scaled.roundToInt()
                    }
                    out[offset++] = (value and 0xFF).toByte()
                    out[offset++] = ((value shr 8) and 0xFF).toByte()
                    out[offset++] = ((value shr 16) and 0xFF).toByte()
                }
            }
            BIT_DEPTH_FLOAT32 -> {
                for (sample in samples) {
                    val value = if (sample.isFinite()) sample else 0f
                    writeU32(out, offset, value.toRawBits())
                    offset += 4
                }
            }
        }
        return out
    }

    fun renderToWavFile(
        samples: FloatArray,
        channels: Int,
        sampleRate: Int,
        file: File,
        bitDepth: Int = BIT_DEPTH_PCM24,
    ): File {
        val bytes = encodeWav(samples, channels, sampleRate, bitDepth)
        file.parentFile?.mkdirs()
        file.writeBytes(bytes)
        return file
    }

    fun renderToWavFile(
        samples: FloatArray,
        channels: Int,
        sampleRate: Int,
        path: String,
        bitDepth: Int = BIT_DEPTH_PCM24,
    ): File = renderToWavFile(samples, channels, sampleRate, File(path), bitDepth)

    fun renderToWavFile(
        file: File,
        samples: FloatArray,
        channels: Int,
        sampleRate: Int,
        bitDepth: Int = BIT_DEPTH_PCM24,
    ): File = renderToWavFile(samples, channels, sampleRate, file, bitDepth)

    fun renderToWavFile(
        path: String,
        samples: FloatArray,
        channels: Int,
        sampleRate: Int,
        bitDepth: Int = BIT_DEPTH_PCM24,
    ): File = renderToWavFile(samples, channels, sampleRate, File(path), bitDepth)

    private fun validateParameters(samples: FloatArray, channels: Int, rate: Int) {
        require(channels > 0) { "audio channels must be greater than zero" }
        require(rate > 0) { "audio sample rate must be greater than zero" }
        require(samples.size % channels == 0) {
            "sample count ${samples.size} is not a multiple of $channels channels"
        }
    }

    private fun sanitize(samples: FloatArray): FloatArray {
        val out = samples.copyOf()
        for (index in out.indices) {
            if (!out[index].isFinite()) out[index] = 0f
        }
        return out
    }

    private fun msToFrames(ms: Long, rate: Int): Int {
        if (ms <= 0L) return 0
        val rateLong = rate.toLong()
        if (ms > Long.MAX_VALUE / rateLong) return Int.MAX_VALUE
        val frames = (ms * rateLong) / 1000L
        return frames.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
    }

    private fun ascii(bytes: ByteArray, offset: Int, length: Int): String =
        String(bytes, offset, length, Charsets.ISO_8859_1)

    private fun leU16(bytes: ByteArray, offset: Int): Int =
        (bytes[offset].toInt() and 0xFF) or
            ((bytes[offset + 1].toInt() and 0xFF) shl 8)

    private fun leU32(bytes: ByteArray, offset: Int): Int =
        (bytes[offset].toInt() and 0xFF) or
            ((bytes[offset + 1].toInt() and 0xFF) shl 8) or
            ((bytes[offset + 2].toInt() and 0xFF) shl 16) or
            ((bytes[offset + 3].toInt() and 0xFF) shl 24)

    private fun writeAscii(bytes: ByteArray, offset: Int, text: String) {
        for (index in text.indices) bytes[offset + index] = text[index].code.toByte()
    }

    private fun writeU16(bytes: ByteArray, offset: Int, value: Int) {
        bytes[offset] = (value and 0xFF).toByte()
        bytes[offset + 1] = ((value shr 8) and 0xFF).toByte()
    }

    private fun writeU32(bytes: ByteArray, offset: Int, value: Int) {
        bytes[offset] = (value and 0xFF).toByte()
        bytes[offset + 1] = ((value shr 8) and 0xFF).toByte()
        bytes[offset + 2] = ((value shr 16) and 0xFF).toByte()
        bytes[offset + 3] = ((value shr 24) and 0xFF).toByte()
    }
}

fun decodeWav(bytes: ByteArray): DecodedAudio = OfflineAudioEditor.decodeWav(bytes)

fun encodeWav(
    samples: FloatArray,
    channels: Int,
    rate: Int,
    bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
): ByteArray = OfflineAudioEditor.encodeWav(samples, channels, rate, bitDepth)

fun applyEdit(
    samples: FloatArray,
    channels: Int,
    rate: Int,
    op: EditOp,
): FloatArray = OfflineAudioEditor.applyEdit(samples, channels, rate, op)

fun applyChain(
    samples: FloatArray,
    channels: Int,
    rate: Int,
    ops: List<EditOp>,
): FloatArray = OfflineAudioEditor.applyChain(samples, channels, rate, ops)

fun renderToWavFile(
    samples: FloatArray,
    channels: Int,
    sampleRate: Int,
    file: File,
    bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
): File = OfflineAudioEditor.renderToWavFile(samples, channels, sampleRate, file, bitDepth)

fun renderToWavFile(
    samples: FloatArray,
    channels: Int,
    sampleRate: Int,
    path: String,
    bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
): File = OfflineAudioEditor.renderToWavFile(samples, channels, sampleRate, path, bitDepth)
