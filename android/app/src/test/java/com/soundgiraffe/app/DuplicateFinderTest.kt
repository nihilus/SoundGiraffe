package com.soundgiraffe.app

import com.soundgiraffe.app.data.DuplicateFinder
import com.soundgiraffe.app.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class DuplicateFinderTest {
    private fun track(
        id: String,
        artist: String = "Artist $id",
        title: String = "Title $id",
        durationMs: Long = 100_000L + (id.toIntOrNull() ?: 0) * 1_000L,
        path: String = "/music/$id.mp3",
    ) = Track(
        id = id,
        title = title,
        artist = artist,
        album = "Album",
        genre = "Rock",
        year = 2000,
        durationMs = durationMs,
        rating = 0,
        playCount = 0,
        uri = path,
        path = path,
    )

    @Test
    fun emptyAndUniqueLibrariesHaveNoDuplicates() {
        assertTrue(DuplicateFinder.findDuplicates(emptyList()).isEmpty())
        assertTrue(
            DuplicateFinder.findDuplicates(
                listOf(track("1"), track("2"), track("3")),
            ).isEmpty(),
        )
    }

    @Test
    fun normalisesArtistAndTitleWhenMatching() {
        val tracks = listOf(
            track("1", artist = "The Beatles", title = "Hey Jude"),
            track("2", artist = "the  BEATLES!", title = "Hey,  Jude"),
            track("3", artist = "The Beatles", title = "Let It Be"),
        )
        assertEquals(listOf(listOf("1", "2")), DuplicateFinder.findDuplicates(tracks))
    }

    @Test
    fun matchesByDurationAndPathLengthFingerprint() {
        val tracks = listOf(
            track("1", artist = "Alpha", title = "One", durationMs = 200_000L, path = "/a/song.mp3"),
            track("2", artist = "Beta", title = "Two", durationMs = 200_000L, path = "/b/file.mp3"),
            track("3", artist = "Gamma", title = "Three", durationMs = 201_000L, path = "/b/file.mp3"),
        )
        assertEquals(listOf(listOf("1", "2")), DuplicateFinder.findDuplicates(tracks))
    }

    @Test
    fun mergesGroupsTransitively() {
        val tracks = listOf(
            track("1", artist = "Same Artist", title = "Same Title", durationMs = 100_000L, path = "/a/one.mp3"),
            track("2", artist = "same artist!", title = "same-title", durationMs = 100_000L, path = "/b/tw.mp3"),
            track("3", artist = "Other", title = "Other", durationMs = 100_000L, path = "/c/zx.mp3"),
        )
        assertEquals(listOf(listOf("1", "2", "3")), DuplicateFinder.findDuplicates(tracks))
    }

    @Test
    fun ignoresBlankMetadataAndInvalidFingerprints() {
        val tracks = listOf(
            track("1", artist = "", title = "Same", durationMs = 0L, path = ""),
            track("2", artist = "", title = "Same", durationMs = 0L, path = ""),
            track("3", artist = "A", title = "", durationMs = -1L, path = "/a/x.mp3"),
            track("4", artist = "A", title = "", durationMs = -1L, path = "/b/y.mp3"),
        )
        assertTrue(DuplicateFinder.findDuplicates(tracks).isEmpty())
    }

    @Test
    fun reportsAllDuplicateGroups() {
        val tracks = listOf(
            track("1", artist = "A", title = "One", durationMs = 100_000L, path = "/a/one.mp3"),
            track("2", artist = "B", title = "Two", durationMs = 300_000L, path = "/b/two.mp3"),
            track("3", artist = "A", title = "One", durationMs = 100_000L, path = "/a/one.mp3"),
            track("4", artist = "B", title = "Two", durationMs = 300_000L, path = "/b/two.mp3"),
        )
        assertEquals(
            listOf(listOf("1", "3"), listOf("2", "4")),
            DuplicateFinder.findDuplicates(tracks),
        )
    }
}
