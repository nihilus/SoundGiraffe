package com.soundgiraffe.app

import com.soundgiraffe.app.data.FileOrganizer
import com.soundgiraffe.app.data.OrganizeItem
import com.soundgiraffe.app.data.Track
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class FileOrganizerTest {
    @get:Rule
    val temp = TemporaryFolder()

    private fun track(
        path: File,
        title: String,
        artist: String = "Artist",
        album: String = "Album",
        genre: String = "Rock",
        year: Int = 1980,
    ) = Track(
        id = path.absolutePath,
        title = title,
        artist = artist,
        album = album,
        genre = genre,
        year = year,
        durationMs = 180_000L,
        rating = 0,
        playCount = 0,
        uri = path.absolutePath,
        path = path.absolutePath,
    )

    @Test
    fun renderPathReplacesPlaceholdersAndSanitizes() {
        val source = File(temp.root, "Hells Bells.mp3")
        val sample = track(
            path = source,
            title = "Hells Bells",
            artist = "AC/DC: The Band",
            album = "Back? in Black",
            genre = "Hard Rock",
            year = 1980,
        )
        assertEquals(
            "AC_DC_ The Band/Back_ in Black/Hells Bells",
            FileOrganizer.renderPath("<Artist>/<Album>/<Title>", sample),
        )
        assertEquals(
            "AC_DC_ The Band/1980/Hard Rock/0/Hells Bells",
            FileOrganizer.renderPath("<AlbumArtist>/<Year>/<Genre>/<Disc>/<Title>", sample),
        )
        val fallback = track(source, "Song", artist = "", album = "")
        assertEquals(
            "Unknown artist/Unknown album/Song",
            FileOrganizer.renderPath("<Artist>/<Album>/<Title>", fallback),
        )
        val rendered = FileOrganizer.renderPath(
            "<Artist>/<Album>/<Track> - <Title>",
            sample,
        )
        assertFalse(rendered.contains("<"))
    }

    @Test
    fun planAvoidsExistingAndPlannedCollisionsWithSidecars() {
        val inbox = temp.newFolder("inbox")
        val a = File(inbox, "a.wav").apply { writeText("audio-a") }
        val b = File(inbox, "b.wav").apply { writeText("audio-b") }
        val aLrc = File(inbox, "a.lrc").apply { writeText("[00:01.00]A") }
        val bLrc = File(inbox, "b.lrc").apply { writeText("[00:02.00]B") }
        val out = File(temp.root, "out")
        val existing = File(out, "Artist/Album/Same.wav")
        existing.parentFile.mkdirs()
        existing.writeText("existing")

        val plan = FileOrganizer.plan(
            listOf(track(a, "Same"), track(b, "Same")),
            "<Artist>/<Album>/<Title>",
            out,
        )
        assertTrue(plan.errors.isEmpty())
        assertEquals(2, plan.items.size)
        val destA = File(out, "Artist/Album/Same (1).wav")
        val destB = File(out, "Artist/Album/Same (2).wav")
        assertEquals(destA, plan.items[0].destination)
        assertEquals(destB, plan.items[1].destination)
        assertEquals(aLrc, plan.items[0].sidecarSource)
        assertEquals(File(out, "Artist/Album/Same (1).lrc"), plan.items[0].sidecarDestination)
        assertEquals(bLrc, plan.items[1].sidecarSource)
        assertEquals(File(out, "Artist/Album/Same (2).lrc"), plan.items[1].sidecarDestination)
        assertEquals("existing", existing.readText())
    }

    @Test
    fun executeMovesAudioAndLrcSidecar() {
        val inbox = temp.newFolder("inbox")
        val source = File(inbox, "song.wav").apply { writeText("audio") }
        val sidecar = File(inbox, "song.lrc").apply { writeText("[00:01.00]lyrics") }
        val out = File(temp.root, "out")
        val plan = FileOrganizer.plan(
            listOf(track(source, "Song")),
            "<Artist>/<Title>",
            out,
        )
        assertEquals(1, plan.items.size)
        assertEquals(sidecar, plan.items[0].sidecarSource)

        val report = FileOrganizer.execute(plan.items, dryRun = false)
        assertEquals(1, report.moved)
        assertEquals(1, report.sidecarsMoved)
        assertEquals(0, report.skipped)
        assertTrue(report.errors.isEmpty())
        val destination = File(out, "Artist/Song.wav")
        val sidecarDestination = File(out, "Artist/Song.lrc")
        assertFalse(source.exists())
        assertFalse(sidecar.exists())
        assertEquals("audio", destination.readText())
        assertEquals("[00:01.00]lyrics", sidecarDestination.readText())
    }

    @Test
    fun dryRunCountsWithoutChangingFilesystem() {
        val inbox = temp.newFolder("inbox")
        val source = File(inbox, "song.wav").apply { writeText("audio") }
        val sidecar = File(inbox, "song.lrc").apply { writeText("lyrics") }
        val out = File(temp.root, "out")
        val plan = FileOrganizer.plan(
            listOf(track(source, "Song")),
            "<Artist>/<Title>",
            out,
        )
        val report = FileOrganizer.execute(plan.items)
        assertEquals(1, report.moved)
        assertEquals(1, report.sidecarsMoved)
        assertEquals(0, report.skipped)
        assertTrue(source.isFile)
        assertTrue(sidecar.isFile)
        assertFalse(out.exists())
        assertFalse(plan.items[0].destination.exists())
    }

    @Test
    fun executeSkipsMissingAndUndoReversesMoves() {
        val inbox = temp.newFolder("inbox")
        val present = File(inbox, "present.wav").apply { writeText("audio-present") }
        val missing = File(inbox, "missing.wav")
        val sidecar = File(inbox, "present.lrc").apply { writeText("lyrics-present") }
        val out = File(temp.root, "out")
        val plan = FileOrganizer.plan(
            listOf(track(present, "Present"), track(missing, "Missing")),
            "<Artist>/<Title>",
            out,
        )
        val report = FileOrganizer.execute(plan.items, dryRun = false)
        assertEquals(1, report.moved)
        assertEquals(1, report.sidecarsMoved)
        assertEquals(1, report.skipped)
        assertTrue(report.errors.isEmpty())
        assertFalse(present.exists())
        assertFalse(sidecar.exists())
        val destination = File(out, "Artist/Present.wav")
        assertTrue(destination.isFile)
        assertFalse(plan.items[1].destination.exists())

        val undoReport = FileOrganizer.undo(report, plan.items)
        assertEquals(1, undoReport.moved)
        assertEquals(1, undoReport.sidecarsMoved)
        assertTrue(undoReport.errors.isEmpty())
        assertTrue(present.isFile)
        assertEquals("audio-present", present.readText())
        assertTrue(sidecar.isFile)
        assertFalse(destination.exists())
    }

    @Test
    fun executeRollsBackEarlierMovesWhenDestinationIsBlocked() {
        val inbox = temp.newFolder("inbox")
        val x = File(inbox, "x.wav").apply { writeText("audio-x") }
        val y = File(inbox, "y.wav").apply { writeText("audio-y") }
        val xLrc = File(inbox, "x.lrc").apply { writeText("lyrics-x") }
        val out = File(temp.root, "out")
        val blocker = File(temp.root, "blocker").apply { writeText("not a directory") }
        val items = listOf(
            OrganizeItem(
                source = x,
                destination = File(out, "x.wav"),
                sidecarSource = xLrc,
                sidecarDestination = File(out, "x.lrc"),
            ),
            OrganizeItem(
                source = y,
                destination = File(blocker, "bad.wav"),
            ),
        )

        val report = FileOrganizer.execute(items, dryRun = false)
        assertEquals(0, report.moved)
        assertEquals(0, report.sidecarsMoved)
        assertTrue(report.errors.isNotEmpty())
        assertTrue(x.isFile)
        assertEquals("audio-x", x.readText())
        assertTrue(xLrc.isFile)
        assertTrue(y.isFile)
        assertFalse(File(out, "x.wav").exists())
        assertFalse(File(out, "x.lrc").exists())
    }
}
