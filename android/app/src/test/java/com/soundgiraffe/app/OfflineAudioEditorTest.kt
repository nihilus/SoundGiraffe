package com.soundgiraffe.app

import com.soundgiraffe.app.data.DecodedAudio
import com.soundgiraffe.app.data.EditOp
import com.soundgiraffe.app.data.OfflineAudioEditor
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import kotlin.math.abs
import kotlin.math.pow

class OfflineAudioEditorTest {
    private fun assertClose(expected: Float, actual: Float, tolerance: Float = 1e-4f) {
        assertTrue(
            "expected $expected but was $actual (tolerance $tolerance)",
            abs(expected - actual) <= tolerance,
        )
    }

    private fun wavBytes(formatTag: Int, channels: Int, rate: Int, bits: Int, data: ByteArray): ByteArray {
        val blockAlign = channels * (bits / 8)
        val out = ByteArray(44 + data.size)
        fun ascii(offset: Int, text: String) {
            for (i in text.indices) out[offset + i] = text[i].code.toByte()
        }
        fun u16(offset: Int, value: Int) {
            out[offset] = (value and 0xFF).toByte()
            out[offset + 1] = ((value shr 8) and 0xFF).toByte()
        }
        fun u32(offset: Int, value: Int) {
            out[offset] = (value and 0xFF).toByte()
            out[offset + 1] = ((value shr 8) and 0xFF).toByte()
            out[offset + 2] = ((value shr 16) and 0xFF).toByte()
            out[offset + 3] = ((value shr 24) and 0xFF).toByte()
        }
        ascii(0, "RIFF")
        u32(4, 36 + data.size)
        ascii(8, "WAVE")
        ascii(12, "fmt ")
        u32(16, 16)
        u16(20, formatTag)
        u16(22, channels)
        u32(24, rate)
        u32(28, rate * blockAlign)
        u16(32, blockAlign)
        u16(34, bits)
        ascii(36, "data")
        u32(40, data.size)
        data.copyInto(out, 44)
        return out
    }

    @Test
    fun pcm16RoundTripAndDecodeMetadata() {
        val samples = floatArrayOf(0f, 0.25f, -0.5f, 0.75f, -0.75f, 0.5f, -0.25f, 0f)
        val bytes = OfflineAudioEditor.encodeWav(samples, 2, 44_100, 16)
        assertEquals(44 + samples.size * 2, bytes.size)
        assertEquals("RIFF".toByteArray()[0], bytes[0])
        assertEquals("WAVE".toByteArray()[0], bytes[8])
        assertEquals(16, (bytes[34].toInt() and 0xFF))

        val decoded = OfflineAudioEditor.decodeWav(bytes)
        assertEquals(2, decoded.channels)
        assertEquals(44_100, decoded.sampleRate)
        assertEquals(4, decoded.frames)
        assertEquals(0L, decoded.durationMs)
        for (i in samples.indices) assertClose(samples[i], decoded.samples[i], 1f / 32768f)
    }

    @Test
    fun pcm24AndFloat32RoundTrip() {
        val samples = floatArrayOf(-0.75f, -0.125f, 0f, 0.125f, 0.5f, 1f)
        for (bitDepth in listOf(24, 32)) {
            val bytes = OfflineAudioEditor.encodeWav(samples, 2, 48_000, bitDepth)
            val decoded = OfflineAudioEditor.decodeWav(bytes)
            assertEquals(2, decoded.channels)
            assertEquals(48_000, decoded.sampleRate)
            assertEquals(3, decoded.frames)
            for (i in samples.indices) {
                val tolerance = if (bitDepth == 24) 1f / 8_388_608f + 1e-7f else 1e-6f
                assertClose(samples[i], decoded.samples[i], tolerance)
            }
        }
        val floatBytes = OfflineAudioEditor.encodeWav(samples, 2, 48_000, 32)
        val fmtTag = (floatBytes[20].toInt() and 0xFF) or ((floatBytes[21].toInt() and 0xFF) shl 8)
        assertEquals(3, fmtTag)
    }

    @Test
    fun decodeSkipsUnknownChunksAndRejectsInvalidWav() {
        val pcm = byteArrayOf(0, 0, 0x00, 0x40) // 0.0, 0.5 in 16-bit
        val base = wavBytes(1, 1, 8_000, 16, pcm)
        // Rebuild with a LIST chunk (odd-sized data plus pad) between fmt and data.
        val listData = byteArrayOf(1, 2, 3, 4, 5)
        val out = ByteArray(36 + 8 + 6 + 8 + pcm.size)
        base.copyInto(out, 0, 0, 36)
        var offset = 36
        "LIST".toByteArray().copyInto(out, offset)
        out[offset + 4] = listData.size.toByte()
        listData.copyInto(out, offset + 8)
        offset += 8 + 6
        "data".toByteArray().copyInto(out, offset)
        out[offset + 4] = pcm.size.toByte()
        pcm.copyInto(out, offset + 8)
        val riffSize = out.size - 8
        out[4] = (riffSize and 0xFF).toByte()
        out[5] = ((riffSize shr 8) and 0xFF).toByte()
        val decoded = OfflineAudioEditor.decodeWav(out)
        assertEquals(1, decoded.channels)
        assertEquals(8_000, decoded.sampleRate)
        assertEquals(2, decoded.samples.size)
        assertClose(0f, decoded.samples[0])
        assertClose(0.5f, decoded.samples[1], 1f / 32768f)

        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.decodeWav(byteArrayOf(1, 2, 3))
        }
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.decodeWav(wavBytes(2, 1, 8_000, 16, pcm))
        }
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.decodeWav(wavBytes(1, 1, 8_000, 8, byteArrayOf(1, 2)))
        }
        val truncated = base.copyOf(base.size - 1)
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.decodeWav(truncated)
        }
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.encodeWav(floatArrayOf(1f), 1, 8_000, 8)
        }
    }

    @Test
    fun fadeInAndFadeOutEnvelopesAreMonotonic() {
        val fadeIn = OfflineAudioEditor.applyEdit(
            FloatArray(100) { 1f },
            1,
            1_000,
            EditOp.FadeIn(50),
        )
        assertEquals(0f, fadeIn[0], 0.0001f)
        assertEquals(1f, fadeIn[50], 0.0001f)
        assertEquals(1f, fadeIn[99], 0.0001f)
        for (i in 1 until 50) assertTrue(fadeIn[i] > fadeIn[i - 1])

        val fadeOut = OfflineAudioEditor.applyEdit(
            FloatArray(100) { 1f },
            1,
            1_000,
            EditOp.FadeOut(50),
        )
        assertEquals(1f, fadeOut[49], 0.0001f)
        assertEquals(0f, fadeOut[99], 0.0001f)
        for (i in 51 until 100) assertTrue(fadeOut[i] < fadeOut[i - 1])

        val stereo = OfflineAudioEditor.applyEdit(
            FloatArray(20) { 1f },
            2,
            1_000,
            EditOp.FadeIn(5),
        )
        assertEquals(0f, stereo[0], 0.0001f)
        assertEquals(0f, stereo[1], 0.0001f)
        assertEquals(0.8f, stereo[8], 0.0001f)
        assertEquals(0.8f, stereo[9], 0.0001f)
    }

    @Test
    fun normalizeScalesPeakAndLeavesSilenceUntouched() {
        val normalized = OfflineAudioEditor.applyEdit(
            floatArrayOf(0.25f, -0.5f, 0.125f, -0.25f),
            1,
            44_100,
            EditOp.Normalize(-6f),
        )
        val target = 10.0.pow(-6.0 / 20.0).toFloat()
        assertClose(target, normalized.maxOf { abs(it) }, 1e-5f)
        assertClose(target * 0.5f, normalized[0], 1e-5f)
        assertClose(target * 0.25f, normalized[2], 1e-5f)

        val silent = FloatArray(8)
        val after = OfflineAudioEditor.applyEdit(silent, 2, 44_100, EditOp.Normalize(-1f))
        assertTrue(after.all { it == 0f })
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.applyEdit(silent, 1, 44_100, EditOp.Normalize(Float.NaN))
        }
    }

    @Test
    fun reversePreservesStereoFrames() {
        val samples = floatArrayOf(0.1f, -0.2f, 0.3f, -0.4f, 0.5f, -0.6f, 0.7f, -0.8f)
        val reversed = OfflineAudioEditor.applyEdit(samples, 2, 44_100, EditOp.Reverse)
        assertArrayEquals(
            floatArrayOf(0.7f, -0.8f, 0.5f, -0.6f, 0.3f, -0.4f, 0.1f, -0.2f),
            reversed,
            0f,
        )
        assertArrayEquals(
            floatArrayOf(0.1f, -0.2f, 0.3f, -0.4f, 0.5f, -0.6f, 0.7f, -0.8f),
            samples,
            0f,
        )
    }

    @Test
    fun trimResizesAndIsFrameAligned() {
        val samples = FloatArray(20) { it.toFloat() }
        val trimmed = OfflineAudioEditor.applyEdit(
            samples,
            2,
            1_000,
            EditOp.Trim(2, 5),
        )
        assertEquals(6, trimmed.size)
        assertArrayEquals(floatArrayOf(4f, 5f, 6f, 7f, 8f, 9f), trimmed, 0f)

        val inverted = OfflineAudioEditor.applyEdit(samples, 2, 1_000, EditOp.Trim(8, 2))
        assertEquals(0, inverted.size)

        val clamped = OfflineAudioEditor.applyEdit(samples, 2, 1_000, EditOp.Trim(7, 99))
        assertEquals(6, clamped.size)
        assertArrayEquals(floatArrayOf(14f, 15f, 16f, 17f, 18f, 19f), clamped, 0f)
    }

    @Test
    fun gainSilenceAndMultiStepChain() {
        val gained = OfflineAudioEditor.applyEdit(
            floatArrayOf(0.2f, -0.4f, 0.8f),
            1,
            44_100,
            EditOp.Gain(6f),
        )
        val factor = 10.0.pow(6.0 / 20.0).toFloat()
        assertClose(0.2f * factor, gained[0], 1e-5f)
        assertClose(-0.4f * factor, gained[1], 1e-5f)
        assertClose(0.8f * factor, gained[2], 1e-5f)

        val silenced = OfflineAudioEditor.applyEdit(
            FloatArray(20) { 1f },
            2,
            1_000,
            EditOp.Silence(3, 6),
        )
        for (frame in 0 until 10) {
            val expected = if (frame in 3..5) 0f else 1f
            assertClose(expected, silenced[frame * 2], 1e-6f)
            assertClose(expected, silenced[frame * 2 + 1], 1e-6f)
        }

        val chained = OfflineAudioEditor.applyChain(
            FloatArray(4) { 1f },
            1,
            1_000,
            listOf(
                EditOp.Gain(-6f),
                EditOp.Silence(0, 2),
                EditOp.FadeIn(2),
            ),
        )
        assertEquals(4, chained.size)
        assertEquals(0f, chained[0], 1e-6f)
        assertEquals(0f, chained[1], 1e-6f)
        assertClose(10f.pow(-6f / 20f), chained[2], 1e-4f)
        assertClose(10f.pow(-6f / 20f), chained[3], 1e-4f)

        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.applyEdit(floatArrayOf(1f), 1, 44_100, EditOp.Gain(Float.POSITIVE_INFINITY))
        }
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.applyChain(FloatArray(5), 2, 1_000, emptyList())
        }
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.applyChain(FloatArray(4), 0, 1_000, emptyList())
        }
        assertThrows(IllegalArgumentException::class.java) {
            OfflineAudioEditor.applyChain(FloatArray(4), 1, 0, emptyList())
        }
    }

    @Test
    fun renderToWavFileWritesDecodableBoundedFile() {
        val dir = Files.createTempDirectory("sg-offline-edit").toFile()
        try {
            val target = File(dir, "nested/out.wav")
            val samples = FloatArray(32) { index -> if (index % 2 == 0) 0.5f else -0.25f }
            val written = OfflineAudioEditor.renderToWavFile(samples, 2, 22_050, target, 24)
            assertEquals(target, written)
            assertTrue(target.isFile)
            val decoded = OfflineAudioEditor.decodeWav(target.readBytes())
            assertEquals(2, decoded.channels)
            assertEquals(22_050, decoded.sampleRate)
            assertEquals(samples.size, decoded.samples.size)
            for (i in samples.indices) assertClose(samples[i], decoded.samples[i], 1e-5f)

            val stringTarget = File(dir, "nested/out-string.wav")
            OfflineAudioEditor.renderToWavFile(samples, 1, 8_000, stringTarget.path, 16)
            val decoded16 = OfflineAudioEditor.decodeWav(stringTarget.readBytes())
            assertEquals(1, decoded16.channels)
            assertEquals(8_000, decoded16.sampleRate)
            assertEquals(samples.size, decoded16.samples.size)

            assertThrows(IllegalArgumentException::class.java) {
                OfflineAudioEditor.encodeWav(floatArrayOf(1f), 1, 8_000, 8)
            }
            assertThrows(IllegalArgumentException::class.java) {
                OfflineAudioEditor.encodeWav(floatArrayOf(1f, 2f, 3f), 2, 8_000, 16)
            }
            assertThrows(IllegalArgumentException::class.java) {
                OfflineAudioEditor.encodeWav(floatArrayOf(1f), 1, 0, 16)
            }
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun decodedAudioEqualityAndDuration() {
        val audio = DecodedAudio(floatArrayOf(0.1f, -0.2f, 0.3f, -0.4f), 2, 2)
        assertEquals(2, audio.frames)
        assertEquals(1000L, audio.durationMs)
        assertEquals(0.4f, audio.peak, 0.0001f)
        assertEquals(audio, DecodedAudio(floatArrayOf(0.1f, -0.2f, 0.3f, -0.4f), 2, 2))
    }
}
