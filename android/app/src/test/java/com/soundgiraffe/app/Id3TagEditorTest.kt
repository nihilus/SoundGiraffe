package com.soundgiraffe.app

import com.soundgiraffe.app.data.EditableTags
import com.soundgiraffe.app.data.Id3TagEditor
import java.io.ByteArrayOutputStream
import java.io.File
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class Id3TagEditorTest {
    @get:Rule
    val temp = TemporaryFolder()

    private val allFields = EditableTags(
        title = "Get Lucky",
        artist = "Daft Punk",
        album = "Random Access Memories",
        albumArtist = "Daft Punk",
        genre = "Electronic",
        year = 2013,
        track = 8,
        disc = 1,
        comment = "Nice track",
        lyrics = "Line one\nLine two",
        rating = 4,
    )

    @Test
    fun readsSyntheticV23Frames() {
        val body = ByteArrayOutputStream().apply {
            write(textFrameV23("TIT2", 0, "Caf\u00e9".toByteArray(Charsets.ISO_8859_1)))
            write(
                textFrameV23(
                    "TPE1",
                    1,
                    byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + "Bj\u00f6rk".toByteArray(Charsets.UTF_16LE),
                ),
            )
            write(textFrameV23("TALB", 2, "Homogenic".toByteArray(Charsets.UTF_16BE)))
            write(textFrameV23("TPE2", 3, "Various".toByteArray(Charsets.UTF_8)))
            write(textFrameV23("TCON", 0, "(17)".toByteArray(Charsets.ISO_8859_1)))
            write(textFrameV23("TYER", 0, "1997".toByteArray(Charsets.ISO_8859_1)))
            write(textFrameV23("TRCK", 0, "3/10".toByteArray(Charsets.ISO_8859_1)))
            write(textFrameV23("TPOS", 0, "2/2".toByteArray(Charsets.ISO_8859_1)))
            write(
                describedFrameV23(
                    "COMM",
                    3,
                    "A comment".toByteArray(Charsets.UTF_8),
                ),
            )
            write(
                describedFrameV23(
                    "USLT",
                    3,
                    "Line one\nLine two".toByteArray(Charsets.UTF_8),
                ),
            )
            write(popmV23("user@example.com", 204))
        }.toByteArray()
        val bytes = id3v2Header(3, 0, body.size) + body
        assertEquals(
            EditableTags(
                title = "Caf\u00e9",
                artist = "Bj\u00f6rk",
                album = "Homogenic",
                albumArtist = "Various",
                genre = "Rock",
                year = 1997,
                track = 3,
                disc = 2,
                comment = "A comment",
                lyrics = "Line one\nLine two",
                rating = 4,
            ),
            Id3TagEditor.readTag(bytes),
        )
    }

    @Test
    fun readsSyntheticV22Frames() {
        val body = ByteArrayOutputStream().apply {
            write(frameV22("TT2", byteArrayOf(0) + "Old Title".toByteArray(Charsets.ISO_8859_1)))
            write(frameV22("TP1", byteArrayOf(0) + "Old Artist".toByteArray(Charsets.ISO_8859_1)))
            write(
                frameV22(
                    "ULT",
                    byteArrayOf(3) + "eng".toByteArray(Charsets.ISO_8859_1) +
                        byteArrayOf(0) + "Old lyrics".toByteArray(Charsets.UTF_8),
                ),
            )
            write(
                frameV22(
                    "POP",
                    "listener".toByteArray(Charsets.ISO_8859_1) + byteArrayOf(0, 0xFF.toByte()),
                ),
            )
        }.toByteArray()
        val tag = Id3TagEditor.readTag(id3v2Header(2, 0, body.size) + body)
        assertEquals("Old Title", tag.title)
        assertEquals("Old Artist", tag.artist)
        assertEquals("Old lyrics", tag.lyrics)
        assertEquals(5, tag.rating)
    }

    @Test
    fun readsV24UnsyncFrames() {
        val unsynced = byteArrayOf(0) + byteArrayOf(
            'A'.code.toByte(),
            0xFF.toByte(),
            0x00,
            'B'.code.toByte(),
        )
        val frame = frameV24("TIT2", unsynced, flags2 = 0x02)
        val tag = Id3TagEditor.readTag(id3v2Header(4, 0, frame.size) + frame)
        assertEquals("A\u00ffB", tag.title)
    }

    @Test
    fun readsV23TagLevelUnsynchronisation() {
        val frame = textFrameV23("TIT2", 0, "A\u00ffB".toByteArray(Charsets.ISO_8859_1))
        val unsyncedBody = ByteArrayOutputStream().apply {
            for (b in frame) {
                write(b.toInt())
                if (b == 0xFF.toByte()) write(0)
            }
        }.toByteArray()
        val bytes = id3v2Header(3, 0x80, unsyncedBody.size) + unsyncedBody
        assertEquals("A\u00ffB", Id3TagEditor.readTag(bytes).title)
    }

    @Test
    fun buildAndReadRoundTripsV23AndV24() {
        for (version in listOf(3, 4)) {
            val built = Id3TagEditor.buildTag(allFields, version)
            assertEquals("ID3", String(built, 0, 3, Charsets.ISO_8859_1))
            assertEquals(version, built[3].toInt() and 0xff)
            assertEquals(allFields, Id3TagEditor.readTag(built))
        }
    }

    @Test
    fun buildTagSkipsNullAndUnsupportedFields() {
        val built = Id3TagEditor.buildTag(EditableTags(rating = 6))
        assertEquals(10, built.size)
        assertEquals(EditableTags(), Id3TagEditor.readTag(built))

        val titleOnly = Id3TagEditor.buildTag(EditableTags(title = "Only Title"), version = 3)
        assertEquals(EditableTags(title = "Only Title"), Id3TagEditor.readTag(titleOnly))
    }

    @Test
    fun frameSizesAndSynchsafeEncoding() {
        assertArrayEquals(byteArrayOf(0, 0, 0, 0), Id3TagEditor.synchsafe(0))
        assertArrayEquals(byteArrayOf(0, 0, 1, 0), Id3TagEditor.synchsafe(128))
        assertArrayEquals(
            byteArrayOf(0x7f, 0x7f, 0x7f, 0x7f),
            Id3TagEditor.synchsafe(0x0FFFFFFF),
        )

        val v23 = Id3TagEditor.frame("TIT2", ByteArray(200), 3)
        assertArrayEquals(byteArrayOf(0, 0, 0, 200.toByte()), v23.copyOfRange(4, 8))
        assertEquals(210, v23.size)

        val v24 = Id3TagEditor.frame("TIT2", ByteArray(200), 4)
        assertArrayEquals(byteArrayOf(0, 0, 1, 72), v24.copyOfRange(4, 8))
        assertEquals(210, v24.size)

        assertThrows(IllegalArgumentException::class.java) {
            Id3TagEditor.frame("TIT2", ByteArray(1), 2)
        }
        assertThrows(IllegalArgumentException::class.java) {
            Id3TagEditor.buildTag(allFields, 5)
        }
        assertThrows(IllegalArgumentException::class.java) {
            Id3TagEditor.synchsafe(-1)
        }
    }

    @Test
    fun writeTagsToFileReplacesExistingTagAndPreservesAudio() {
        val audio = ByteArray(512) { ((it * 7 + 3) and 0xff).toByte() }
        val oldTag = Id3TagEditor.buildTag(EditableTags(title = "Old", artist = "Old"), 3)
        val folder = temp.newFolder("write")
        val file = File(folder, "track.mp3").apply { writeBytes(oldTag + audio) }

        val result = Id3TagEditor.writeTagsToFile(file.absolutePath, allFields)
        assertTrue(result.isSuccess)
        val expected = Id3TagEditor.buildTag(allFields, 3) + audio
        assertArrayEquals(expected, file.readBytes())
        assertEquals(allFields, Id3TagEditor.readTag(file.readBytes()))
        val leftovers = folder.listFiles()?.filter { it.name != file.name } ?: emptyList()
        assertTrue("unexpected temp files: $leftovers", leftovers.isEmpty())
    }

    @Test
    fun writeTagsToFileAddsTagWithoutCorruptingAudio() {
        val audio = ByteArray(256) { (it * 13).toByte() }
        val file = temp.newFile("untagged.mp3").apply { writeBytes(audio) }
        val edits = EditableTags(title = "Fresh", rating = 3)
        val result = Id3TagEditor.writeTagsToFile(file.absolutePath, edits)
        assertTrue(result.isSuccess)
        assertArrayEquals(Id3TagEditor.buildTag(edits, 3) + audio, file.readBytes())
    }

    @Test
    fun writeTagsToFileFailureLeavesFileUntouched() {
        val original = id3v2Header(3, 0, 200) + byteArrayOf(1, 2, 3)
        val file = temp.newFile("broken.mp3").apply { writeBytes(original) }
        val result = Id3TagEditor.writeTagsToFile(file.absolutePath, allFields)
        assertTrue(result.isFailure)
        assertArrayEquals(original, file.readBytes())

        val missing = File(temp.root, "missing.mp3")
        assertTrue(Id3TagEditor.writeTagsToFile(missing.absolutePath, allFields).isFailure)
        assertFalse(missing.exists())
    }

    @Test
    fun malformedInputsAreSafe() {
        assertEquals(EditableTags(), Id3TagEditor.readTag(ByteArray(0)))
        assertEquals(EditableTags(), Id3TagEditor.readTag("not an id3 tag".toByteArray()))
        assertEquals(
            EditableTags(),
            Id3TagEditor.readTag(
                byteArrayOf('I'.code.toByte(), 'D'.code.toByte(), '3'.code.toByte(), 3, 0, 0, 0x80.toByte(), 0, 0, 0),
            ),
        )
        assertEquals(
            EditableTags(),
            Id3TagEditor.readTag(id3v2Header(3, 0, 200)),
        )
        val brokenFrame = id3v2Header(3, 0, 20) + frameV23("TIT2", byteArrayOf(9, 'x'.code.toByte()))
        assertEquals(EditableTags(), Id3TagEditor.readTag(brokenFrame))

        val bogusSize = id3v2Header(3, 0, 14) +
            "TIT2".toByteArray(Charsets.ISO_8859_1) +
            byteArrayOf(0x7f, 0x7f, 0x7f, 0x7f.toByte(), 0, 0)
        assertEquals(EditableTags(), Id3TagEditor.readTag(bogusSize))

        val badVersion = byteArrayOf('I'.code.toByte(), 'D'.code.toByte(), '3'.code.toByte(), 9, 0, 0, 0, 0, 0, 0)
        assertEquals(EditableTags(), Id3TagEditor.readTag(badVersion))

        val invalidSyncsafeFrame = id3v2Header(4, 0, 14) +
            "TIT2".toByteArray(Charsets.ISO_8859_1) +
            byteArrayOf(0x80.toByte(), 0, 0, 1, 0, 0) +
            byteArrayOf(3, 'x'.code.toByte())
        assertEquals(EditableTags(), Id3TagEditor.readTag(invalidSyncsafeFrame))
    }

    private fun id3v2Header(major: Int, flags: Int, size: Int): ByteArray =
        byteArrayOf(
            'I'.code.toByte(),
            'D'.code.toByte(),
            '3'.code.toByte(),
            major.toByte(),
            0,
            flags.toByte(),
        ) + Id3TagEditor.synchsafe(size)

    private fun textFrameV23(id: String, encoding: Int, textBytes: ByteArray): ByteArray =
        frameV23(id, byteArrayOf(encoding.toByte()) + textBytes)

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
            Id3TagEditor.synchsafe(payload.size) +
            byteArrayOf(0, flags2.toByte()) +
            payload

    private fun frameV22(id: String, payload: ByteArray): ByteArray =
        id.toByteArray(Charsets.ISO_8859_1) +
            byteArrayOf(
                ((payload.size shr 16) and 0xff).toByte(),
                ((payload.size shr 8) and 0xff).toByte(),
                (payload.size and 0xff).toByte(),
            ) +
            payload

    private fun describedFrameV23(id: String, encoding: Int, textBytes: ByteArray): ByteArray =
        frameV23(
            id,
            byteArrayOf(encoding.toByte()) +
                "eng".toByteArray(Charsets.ISO_8859_1) +
                byteArrayOf(0) +
                textBytes,
        )

    private fun popmV23(email: String, ratingByte: Int): ByteArray =
        frameV23(
            "POPM",
            email.toByteArray(Charsets.ISO_8859_1) +
                byteArrayOf(0, ratingByte.toByte(), 0, 0, 0, 0),
        )
}
