package com.soundgiraffe.app

import com.soundgiraffe.app.data.hasEmbeddedPicture
import com.soundgiraffe.app.data.readEmbeddedLyrics
import com.soundgiraffe.app.data.readSidecarLyrics
import java.io.ByteArrayOutputStream
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class Id3LyricsTest {
    @get:Rule
    val temp = TemporaryFolder()

    @Test
    fun readsV23UsltUtf8WithDescriptorAndLanguage() {
        val payload = byteArrayOf(3) +
            "eng".toByteArray(Charsets.ISO_8859_1) +
            "desc".toByteArray(Charsets.UTF_8) +
            byteArrayOf(0) +
            "Line one\nLine two".toByteArray(Charsets.UTF_8)
        val file = writeTag("v23-utf8.mp3", id3v2Tag(3, frameV23("USLT", payload)))
        assertEquals("Line one\nLine two", readEmbeddedLyrics(file.absolutePath))
    }

    @Test
    fun readsAllUsltTextEncodings() {
        val latin = byteArrayOf(0) +
            "eng".toByteArray() +
            byteArrayOf(0) +
            "caf\u00e9".toByteArray(Charsets.ISO_8859_1)
        assertEquals(
            "caf\u00e9",
            readEmbeddedLyrics(writeTag("latin.mp3", id3v2Tag(3, frameV23("USLT", latin))).absolutePath),
        )

        val utf16WithBom = byteArrayOf(1) +
            "eng".toByteArray() +
            byteArrayOf(0xFF.toByte(), 0xFE.toByte()) +
            "d".toByteArray(Charsets.UTF_16LE) +
            byteArrayOf(0, 0) +
            byteArrayOf(0xFF.toByte(), 0xFE.toByte()) +
            "Hello".toByteArray(Charsets.UTF_16LE)
        assertEquals(
            "Hello",
            readEmbeddedLyrics(
                writeTag("utf16-bom.mp3", id3v2Tag(3, frameV23("USLT", utf16WithBom))).absolutePath,
            ),
        )

        val utf16Be = byteArrayOf(2) +
            "eng".toByteArray() +
            byteArrayOf(0, 0) +
            "Hi".toByteArray(Charsets.UTF_16BE)
        assertEquals(
            "Hi",
            readEmbeddedLyrics(
                writeTag("utf16be.mp3", id3v2Tag(3, frameV23("USLT", utf16Be))).absolutePath,
            ),
        )
    }

    @Test
    fun readsV24SyncsafeFrameWithUnsyncFlag() {
        val payload = byteArrayOf(0) +
            "eng".toByteArray() +
            byteArrayOf(0) +
            byteArrayOf(0xFF.toByte(), 0x41)
        val unsynced = byteArrayOf(0) +
            "eng".toByteArray() +
            byteArrayOf(0) +
            byteArrayOf(0xFF.toByte(), 0x00, 0x41)
        val frame = frameV24("USLT", unsynced, flags2 = 0x02)
        val file = writeTag("v24-unsync.mp3", id3v2Tag(4, frame))
        assertEquals("\u00ffA", readEmbeddedLyrics(file.absolutePath))
    }

    @Test
    fun readsV24LargeSyncsafeFrameSize() {
        val lyrics = "x".repeat(200)
        val payload = byteArrayOf(3) + "eng".toByteArray() + byteArrayOf(0) + lyrics.toByteArray()
        val file = writeTag("v24-large.mp3", id3v2Tag(4, frameV24("USLT", payload)))
        assertEquals(lyrics, readEmbeddedLyrics(file.absolutePath))
    }

    @Test
    fun readsV23TagLevelUnsynchronisation() {
        val payload = byteArrayOf(0) +
            "eng".toByteArray() +
            byteArrayOf(0) +
            byteArrayOf(0xFF.toByte(), 0x41)
        val frame = frameV23("USLT", payload)
        val unsyncedBody = ByteArrayOutputStream().apply {
            for (b in frame) {
                write(b.toInt())
                if (b == 0xFF.toByte()) write(0)
            }
        }.toByteArray()
        val bytes = id3v2Header(3, 0x80, unsyncedBody.size) + unsyncedBody
        val file = temp.newFile("v23-unsync.mp3").apply { writeBytes(bytes) }
        assertEquals("\u00ffA", readEmbeddedLyrics(file.absolutePath))
    }

    @Test
    fun readsV22UltFrame() {
        val payload = byteArrayOf(0) + "eng".toByteArray() + byteArrayOf(0) + "Old".toByteArray()
        val frame = byteArrayOf('U'.code.toByte(), 'L'.code.toByte(), 'T'.code.toByte()) +
            byteArrayOf(
                ((payload.size shr 16) and 0xff).toByte(),
                ((payload.size shr 8) and 0xff).toByte(),
                (payload.size and 0xff).toByte(),
            ) +
            payload
        val file = writeTag("v22.mp3", id3v2Tag(2, frame))
        assertEquals("Old", readEmbeddedLyrics(file.absolutePath))
    }

    @Test
    fun detectsApicPictureAndIgnoresItForLyrics() {
        val picture = byteArrayOf(0) +
            "image/png".toByteArray() +
            byteArrayOf(0) +
            byteArrayOf(3) +
            byteArrayOf(0) +
            byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte())
        val file = writeTag("apic.mp3", id3v2Tag(3, frameV23("APIC", picture)))
        assertTrue(hasEmbeddedPicture(file.absolutePath))
        assertNull(readEmbeddedLyrics(file.absolutePath))

        val plain = writeTag("plain.mp3", byteArrayOf(0x55, 0x56, 0x57))
        assertFalse(hasEmbeddedPicture(plain.absolutePath))
        assertNull(readEmbeddedLyrics(plain.absolutePath))
    }

    @Test
    fun sidecarStripsBomAndRequiresSameStem() {
        val folder = temp.newFolder("sidecar")
        val audio = File(folder, "song.mp3").apply { writeBytes(byteArrayOf(0)) }
        val lrc = File(folder, "song.lrc")
        lrc.writeBytes(
            byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) +
                "[00:01.00]Hello\n".toByteArray(Charsets.UTF_8),
        )
        assertEquals("[00:01.00]Hello", readSidecarLyrics(audio.absolutePath))
        File(folder, "song.lrc").delete()
        assertNull(readSidecarLyrics(audio.absolutePath))
    }

    @Test
    fun malformedAndNonId3FilesReturnNull() {
        val notId3 = writeTag("not-id3.mp3", byteArrayOf(1, 2, 3, 4))
        assertNull(readEmbeddedLyrics(notId3.absolutePath))

        val invalidSize = temp.newFile("bad-size.mp3").apply {
            writeBytes(byteArrayOf('I'.code.toByte(), 'D'.code.toByte(), '3'.code.toByte(), 3, 0, 0, 0x80.toByte(), 0, 0, 0))
        }
        assertNull(readEmbeddedLyrics(invalidSize.absolutePath))

        val truncated = temp.newFile("truncated.mp3").apply {
            writeBytes(
                id3v2Header(3, 0, 200) +
                    frameV23("USLT", byteArrayOf(3) + "eng".toByteArray() + byteArrayOf(0) + "Hi".toByteArray()),
            )
        }
        assertNull(readEmbeddedLyrics(truncated.absolutePath))
    }

    private fun writeTag(name: String, bytes: ByteArray): File =
        temp.newFile(name).apply { writeBytes(bytes) }

    private fun id3v2Tag(major: Int, vararg frames: ByteArray): ByteArray {
        val body = frames.fold(ByteArrayOutputStream()) { out, frame -> out.apply { write(frame) } }.toByteArray()
        return id3v2Header(major, 0, body.size) + body
    }

    private fun id3v2Header(major: Int, flags: Int, size: Int): ByteArray =
        byteArrayOf(
            'I'.code.toByte(),
            'D'.code.toByte(),
            '3'.code.toByte(),
            major.toByte(),
            0,
            flags.toByte(),
        ) + syncsafe(size)

    private fun frameV23(id: String, payload: ByteArray, flags2: Int = 0): ByteArray =
        id.toByteArray(Charsets.ISO_8859_1) +
            byteArrayOf(
                ((payload.size shr 24) and 0xff).toByte(),
                ((payload.size shr 16) and 0xff).toByte(),
                ((payload.size shr 8) and 0xff).toByte(),
                (payload.size and 0xff).toByte(),
                0,
                flags2.toByte(),
            ) +
            payload

    private fun frameV24(id: String, payload: ByteArray, flags2: Int = 0): ByteArray =
        id.toByteArray(Charsets.ISO_8859_1) +
            syncsafe(payload.size) +
            byteArrayOf(0, flags2.toByte()) +
            payload

    private fun syncsafe(value: Int): ByteArray = byteArrayOf(
        ((value shr 21) and 0x7f).toByte(),
        ((value shr 14) and 0x7f).toByte(),
        ((value shr 7) and 0x7f).toByte(),
        (value and 0x7f).toByte(),
    )
}
