package com.soundgiraffe.app

import com.soundgiraffe.app.data.LoudnessReport
import com.soundgiraffe.app.data.OfflineAudioEditor
import com.soundgiraffe.app.data.ReplayGain
import com.soundgiraffe.app.data.ReplayGainTags
import com.soundgiraffe.app.data.analyzeWav
import com.soundgiraffe.app.data.buildReplayGainFrames
import com.soundgiraffe.app.data.buildReplayGainTag
import com.soundgiraffe.app.data.formatGainDb
import com.soundgiraffe.app.data.gainLinear
import com.soundgiraffe.app.data.integratedLufs
import com.soundgiraffe.app.data.parseGainDb
import com.soundgiraffe.app.data.parseReplayGainFromTxxx
import com.soundgiraffe.app.data.parseReplayGainId3
import com.soundgiraffe.app.data.readTagsFromFile
import com.soundgiraffe.app.data.replaceOrPrependReplayGain
import com.soundgiraffe.app.data.writeTagsToFile
import java.io.File
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.sin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ReplayGainTest {
    @get:Rule
    val temp = TemporaryFolder()

    private fun assertClose(expected: Float, actual: Float, tolerance: Float) {
        assertTrue(
            "expected $expected but was $actual (tolerance $tolerance)",
            abs(expected - actual) <= tolerance,
        )
    }

    private fun sine(
        amplitude: Float,
        seconds: Float,
        channels: Int,
        sampleRate: Int = 48_000,
        frequency: Float = 1_000f,
    ): FloatArray {
        val frames = (seconds * sampleRate).toInt()
        val out = FloatArray(frames * channels)
        for (frame in 0 until frames) {
            val value = amplitude * sin(2.0 * PI * frequency * frame / sampleRate).toFloat()
            for (channel in 0 until channels) out[frame * channels + channel] = value
        }
        return out
    }

    @Test
    fun kWeightingMonoSineMatchesBs1770() {
        val samples = sine(1f, 2f, 1)
        val lufs = integratedLufs(samples, 1, 48_000)
        assertNotNull(lufs)
        assertClose(-3.01f, lufs!!, 1.2f)

        val quiet = sine(0.1f, 2f, 1)
        val quietLufs = ReplayGain.integratedLufs(quiet, 1, 48_000)
        assertNotNull(quietLufs)
        assertClose(lufs - 20f, quietLufs!!, 1.0f)
    }

    @Test
    fun stereoIdenticalChannelsAddThreeDb() {
        val mono = sine(0.5f, 2f, 1)
        val stereo = sine(0.5f, 2f, 2)
        val monoLufs = integratedLufs(mono, 1, 48_000)!!
        val stereoLufs = integratedLufs(stereo, 2, 48_000)!!
        assertClose(3.0103f, stereoLufs - monoLufs, 0.15f)
    }

    @Test
    fun silenceAndShortAudioHaveNoLoudness() {
        val silence = FloatArray(2 * 48_000)
        assertNull(integratedLufs(silence, 1, 48_000))
        assertNull(integratedLufs(sine(1f, 0.3f, 1), 1, 48_000))
        assertNull(integratedLufs(FloatArray(0), 1, 48_000))

        val report = ReplayGain.analyzeSamples(silence, 1, 48_000)
        assertNull(report.integratedLufs)
        assertEquals(-120f, report.peakDbfs)
        assertNull(report.trackGainDb)
        assertNull(report.ebuGainDb)
    }

    @Test
    fun gainLinearClampsAndHandlesNonFinite() {
        assertClose(1f, gainLinear(0f), 1e-6f)
        assertClose(10f.pow(6f / 20f), gainLinear(6f), 1e-4f)
        assertClose(10f.pow(24f / 20f), gainLinear(100f), 1e-4f)
        assertClose(gainLinear(24f), gainLinear(100f), 1e-6f)
        assertClose(gainLinear(-24f), gainLinear(-100f), 1e-6f)
        assertClose(10f.pow(-24f / 20f), gainLinear(-100f), 1e-5f)
        assertEquals(1f, gainLinear(Float.NaN))
        assertEquals(1f, gainLinear(Float.POSITIVE_INFINITY))

        assertClose(8f, ReplayGain.replayGainDb(-10f, -18f), 1e-6f)
        assertClose(24f, ReplayGain.replayGainDb(-100f, -18f), 1e-6f)
        assertClose(-24f, ReplayGain.replayGainDb(10f, -18f), 1e-6f)
        assertEquals(0f, ReplayGain.replayGainDb(Float.NaN, -18f))
    }

    @Test
    fun tagTextParsingAndFormatting() {
        assertEquals("-6.20 dB", formatGainDb(-6.2f))
        assertEquals("0.00 dB", formatGainDb(0f))
        assertClose(-6.2f, parseGainDb("-6.20 dB")!!, 1e-4f)
        assertClose(3.1f, parseGainDb("+3.10 dB")!!, 1e-4f)
        assertClose(-4.5f, parseGainDb(" -4.5dB ")!!, 1e-4f)
        assertClose(0f, parseGainDb("0")!!, 1e-6f)
        assertNull(parseGainDb(null))
        assertNull(parseGainDb(""))
        assertNull(parseGainDb("loud"))

        val tags = parseReplayGainFromTxxx(
            mapOf(
                "replaygain_track_gain" to "-6.20 dB",
                "REPLAYGAIN_TRACK_PEAK" to "0.987654",
                " ReplayGain_Album_Gain " to "-7.50 dB",
                "REPLAYGAIN_ALBUM_PEAK" to "1.0",
            ),
        )
        assertClose(-6.2f, tags.trackGainDb!!, 1e-4f)
        assertClose(0.987654f, tags.trackPeak!!, 1e-6f)
        assertClose(-7.5f, tags.albumGainDb!!, 1e-4f)
        assertClose(1f, tags.albumPeak!!, 1e-6f)
        assertNull(parseReplayGainFromTxxx(emptyMap()).trackGainDb)
        assertTrue(parseReplayGainFromTxxx(emptyMap()).isEmpty)
    }

    @Test
    fun buildsAndParsesTxxxId3Tag() {
        val tags = ReplayGainTags(
            trackGainDb = -6.2f,
            trackPeak = 0.987654f,
            albumGainDb = -7.5f,
            albumPeak = 1f,
        )
        val frames = buildReplayGainFrames(tags)
        assertEquals(4, frames.size)
        val tag = buildReplayGainTag(tags)
        assertEquals("ID3", String(tag, 0, 3, Charsets.ISO_8859_1))
        val text = String(tag, Charsets.ISO_8859_1)
        assertTrue(text.contains("REPLAYGAIN_TRACK_GAIN"))
        assertTrue(text.contains("-6.20 dB"))
        assertTrue(text.contains("0.987654"))

        val parsed = ReplayGain.parseReplayGainId3(tag)
        assertNotNull(parsed)
        assertClose(-6.2f, parsed!!.trackGainDb!!, 0.01f)
        assertClose(0.987654f, parsed.trackPeak!!, 1e-6f)
        assertClose(-7.5f, parsed.albumGainDb!!, 0.01f)
        assertClose(1f, parsed.albumPeak!!, 1e-6f)

        assertNull(parseReplayGainId3(byteArrayOf(1, 2, 3)))
        assertNull(parseReplayGainId3(buildReplayGainTag(ReplayGainTags())))
    }

    @Test
    fun replaceKeepsExistingFramesAndAudio() {
        val oldCustom = txxxPayloadV23(0, "CUSTOM", "keep-me")
        val oldGain = txxxPayloadV23(0, "REPLAYGAIN_TRACK_GAIN", "-1.00 dB")
        val existingTag = id3v2Tag(3, frameV23("TXXX", oldCustom), frameV23("TXXX", oldGain))
        val audio = ByteArray(128) { index -> (index and 0x7f).toByte() }
        val input = existingTag + audio

        val tags = ReplayGainTags(trackGainDb = -12.34f, trackPeak = 0.5f)
        val replaced = replaceOrPrependReplayGain(input, tags)
        val audioStart = id3TagEnd(replaced)
        assertTrue(audioStart > 0)
        assertTrue(replaced.copyOfRange(audioStart, replaced.size).contentEquals(audio))
        val text = String(replaced, Charsets.ISO_8859_1)
        assertTrue(text.contains("CUSTOM"))
        assertTrue(text.contains("keep-me"))
        assertFalse(text.contains("-1.00 dB"))
        assertEquals(1, countOccurrences(text, "REPLAYGAIN_TRACK_GAIN"))

        val parsed = parseReplayGainId3(replaced)
        assertNotNull(parsed)
        assertClose(-12.34f, parsed!!.trackGainDb!!, 0.01f)
        assertClose(0.5f, parsed.trackPeak!!, 1e-6f)
        assertNull(parsed.albumGainDb)

        val bare = replaceOrPrependReplayGain(audio, tags)
        assertEquals("ID3", String(bare, 0, 3, Charsets.ISO_8859_1))
        val bareStart = id3TagEnd(bare)
        assertTrue(bare.copyOfRange(bareStart, bare.size).contentEquals(audio))
        assertNotNull(parseReplayGainId3(bare))

        val onlyTag = replaceOrPrependReplayGain(null, tags)
        assertNotNull(parseReplayGainId3(onlyTag))
    }

    @Test
    fun writesAndReadsTagsFromFile() {
        val path = temp.newFile("song.mp3")
        val custom = txxxPayloadV23(0, "CUSTOM", "x")
        val tag = id3v2Tag(3, frameV23("TXXX", custom))
        val audio = ByteArray(256) { index -> (index * 3 and 0xff).toByte() }
        path.writeBytes(tag + audio)

        val tags = ReplayGainTags(-6.2f, 0.987654f, -7.5f, 1f)
        assertTrue(writeTagsToFile(path.absolutePath, tags))
        val read = readTagsFromFile(path.absolutePath)
        assertNotNull(read)
        assertClose(-6.2f, read!!.trackGainDb!!, 0.01f)
        assertClose(0.987654f, read.trackPeak!!, 1e-6f)
        assertClose(-7.5f, read.albumGainDb!!, 0.01f)
        assertClose(1f, read.albumPeak!!, 1e-6f)

        val bytes = path.readBytes()
        val audioStart = id3TagEnd(bytes)
        assertTrue(bytes.copyOfRange(audioStart, bytes.size).contentEquals(audio))
        assertTrue(String(bytes, Charsets.ISO_8859_1).contains("CUSTOM"))

        val updated = ReplayGainTags(trackGainDb = -2f)
        assertTrue(ReplayGain.writeTagsToFile(path.absolutePath, updated))
        val reread = ReplayGain.readTagsFromFile(path.absolutePath)
        assertClose(-2f, reread!!.trackGainDb!!, 0.01f)
        assertNull(reread.trackPeak)
        assertNull(reread.albumGainDb)

        val untagged = temp.newFile("untagged.mp3")
        val rawAudio = ByteArray(64) { index -> index.toByte() }
        untagged.writeBytes(rawAudio)
        assertNull(readTagsFromFile(untagged.absolutePath))
        assertTrue(writeTagsToFile(untagged.absolutePath, tags))
        assertNotNull(readTagsFromFile(untagged.absolutePath))
        val untaggedBytes = untagged.readBytes()
        assertTrue(
            untaggedBytes.copyOfRange(id3TagEnd(untaggedBytes), untaggedBytes.size)
                .contentEquals(rawAudio),
        )

        assertFalse(writeTagsToFile(temp.root.resolve("missing.mp3").absolutePath, tags))
        assertNull(readTagsFromFile(temp.root.resolve("missing.mp3").absolutePath))
        assertNull(readTagsFromFile(""))
    }

    @Test
    fun parsesUtf8AndUtf16TxxxAndRva2Gain() {
        val utf8Payload = txxxPayloadV23(3, "REPLAYGAIN_TRACK_GAIN", "-4.25 dB")
        val rva2Payload = "album".toByteArray(Charsets.ISO_8859_1) +
            byteArrayOf(0) +
            byteArrayOf(1) +
            byteArrayOf(0, 0) +
            byteArrayOf(0xF1.toByte(), 0x00) + // -3840 / 512 = -7.5 dB
            byteArrayOf(0)
        val tag = id3v2Tag(
            3,
            frameV23("TXXX", utf8Payload),
            frameV23("RVA2", rva2Payload),
        )
        val parsed = parseReplayGainId3(tag)
        assertNotNull(parsed)
        assertClose(-4.25f, parsed!!.trackGainDb!!, 0.01f)
        assertClose(-7.5f, parsed.albumGainDb!!, 0.01f)

        val desc = "REPLAYGAIN_TRACK_PEAK".toByteArray(Charsets.UTF_16LE)
        val value = "0.750000".toByteArray(Charsets.UTF_16LE)
        val utf16Payload = byteArrayOf(1) +
            byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + desc +
            byteArrayOf(0, 0) +
            byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + value
        val utf16Tag = id3v2Tag(3, frameV23("TXXX", utf16Payload))
        val parsed16 = parseReplayGainId3(utf16Tag)
        assertNotNull(parsed16)
        assertClose(0.75f, parsed16!!.trackPeak!!, 1e-6f)
    }

    @Test
    fun analyzeWavSyntheticPcm16() {
        val rate = 44_100
        val samples = sine(0.5f, 2f, 1, sampleRate = rate)
        val wav = OfflineAudioEditor.encodeWav(samples, 1, rate, 16)
        val report = analyzeWav(wav, -18f)
        assertNotNull(report)
        val lufs = report!!.integratedLufs
        assertNotNull(lufs)
        assertClose(-9.01f, lufs!!, 1.0f)
        assertClose(-6.02f, report.peakDbfs, 0.05f)
        assertClose(ReplayGain.replayGainDb(lufs, -18f), report.trackGainDb!!, 1e-6f)
        assertClose(ReplayGain.replayGainDb(lufs, -23f), report.ebuGainDb!!, 1e-6f)
        assertClose(-9f, report.trackGainDb!!, 1.0f)
        assertClose(-14f, report.ebuGainDb!!, 1.0f)

        val silenceWav = OfflineAudioEditor.encodeWav(FloatArray(rate), 1, rate, 16)
        val silenceReport: LoudnessReport? = ReplayGain.analyzeWav(silenceWav)
        assertNotNull(silenceReport)
        assertNull(silenceReport!!.integratedLufs)
        assertEquals(-120f, silenceReport.peakDbfs)
        assertNull(silenceReport.trackGainDb)
        assertNull(silenceReport.ebuGainDb)

        assertNull(ReplayGain.analyzeWav(byteArrayOf(1, 2, 3, 4)))
        assertNull(ReplayGain.analyzeWav(ByteArray(0)))
    }

    // ---- ID3 test helpers ------------------------------------------------

    private fun frameV23(id: String, payload: ByteArray): ByteArray {
        val out = ByteArray(10 + payload.size)
        id.toByteArray(Charsets.ISO_8859_1).copyInto(out, 0)
        writeBe32(out, 4, payload.size)
        payload.copyInto(out, 10)
        return out
    }

    private fun txxxPayloadV23(encoding: Int, description: String, value: String): ByteArray {
        val descBytes = when (encoding) {
            1 -> byteArrayOf(0xFF.toByte(), 0xFE.toByte()) +
                description.toByteArray(Charsets.UTF_16LE)
            3 -> description.toByteArray(Charsets.UTF_8)
            else -> description.toByteArray(Charsets.ISO_8859_1)
        }
        val valueBytes = when (encoding) {
            1 -> byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + value.toByteArray(Charsets.UTF_16LE)
            3 -> value.toByteArray(Charsets.UTF_8)
            else -> value.toByteArray(Charsets.ISO_8859_1)
        }
        val terminator = if (encoding == 1) byteArrayOf(0, 0) else byteArrayOf(0)
        return byteArrayOf(encoding.toByte()) + descBytes + terminator + valueBytes
    }

    private fun id3v2Tag(version: Int, vararg frames: ByteArray): ByteArray {
        val bodySize = frames.sumOf { it.size }
        val out = ByteArray(10 + bodySize)
        out[0] = 'I'.code.toByte()
        out[1] = 'D'.code.toByte()
        out[2] = '3'.code.toByte()
        out[3] = version.toByte()
        out[4] = 0
        out[5] = 0
        val size = bodySize
        out[6] = ((size shr 21) and 0x7F).toByte()
        out[7] = ((size shr 14) and 0x7F).toByte()
        out[8] = ((size shr 7) and 0x7F).toByte()
        out[9] = (size and 0x7F).toByte()
        var offset = 10
        for (frame in frames) {
            frame.copyInto(out, offset)
            offset += frame.size
        }
        return out
    }

    private fun id3TagEnd(bytes: ByteArray): Int {
        if (bytes.size < 10 || bytes[0] != 'I'.code.toByte() ||
            bytes[1] != 'D'.code.toByte() || bytes[2] != '3'.code.toByte()
        ) {
            return 0
        }
        var size = 0
        for (i in 6..9) {
            size = (size shl 7) or (bytes[i].toInt() and 0x7f)
        }
        return 10 + size
    }

    private fun writeBe32(bytes: ByteArray, offset: Int, value: Int) {
        bytes[offset] = ((value shr 24) and 0xff).toByte()
        bytes[offset + 1] = ((value shr 16) and 0xff).toByte()
        bytes[offset + 2] = ((value shr 8) and 0xff).toByte()
        bytes[offset + 3] = (value and 0xff).toByte()
    }

    private fun countOccurrences(text: String, needle: String): Int {
        var count = 0
        var index = text.indexOf(needle)
        while (index >= 0) {
            count++
            index = text.indexOf(needle, index + needle.length)
        }
        return count
    }
}
