package com.soundgiraffe.app

import com.soundgiraffe.app.data.Bookmark
import com.soundgiraffe.app.data.BookmarkStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BookmarkStoreTest {
    @Test
    fun parseTimeAcceptsAllAbsoluteFormats() {
        assertEquals(0L, BookmarkStore.parseTime("0"))
        assertEquals(9_000L, BookmarkStore.parseTime("9"))
        assertEquals(59_000L, BookmarkStore.parseTime("59"))
        assertEquals(90_000L, BookmarkStore.parseTime("90"))
        assertEquals(90_000L, BookmarkStore.parseTime("1:30"))
        assertEquals(62_000L, BookmarkStore.parseTime("01:02"))
        assertEquals(90_250L, BookmarkStore.parseTime("1:30.250"))
        assertEquals(5L, BookmarkStore.parseTime("0:00.005"))
        assertEquals(500L, BookmarkStore.parseTime("0:00.5"))
        assertEquals(3_723_000L, BookmarkStore.parseTime("1:02:03"))
        assertEquals(3_723_456L, BookmarkStore.parseTime("01:02:03.456"))
        assertEquals(125_000L, BookmarkStore.parseTime("  2:05  "))
    }

    @Test
    fun parseTimeRejectsInvalidSpecs() {
        val invalid = listOf(
            "",
            "   ",
            "abc",
            ":",
            "1:",
            ":30",
            "1::30",
            "1:2:3:4",
            "1:60",
            "1:02:60",
            "1:02:60.000",
            "1.2.3",
            "1:30.",
            "1:30.1234",
            "1:30.abc",
            "1:-2",
            "-1:30",
            "+30s",
            "+30",
            "30s",
            "2m",
            "-15s",
            "1 2",
            "999999999999999999999999999999:00",
        )
        for (spec in invalid) {
            assertNull("expected None for $spec", BookmarkStore.parseTime(spec))
        }
    }

    @Test
    fun parseSeekHandlesRelativeOffsetsAndAbsolutePositions() {
        assertEquals(30_000L, BookmarkStore.parseSeek("+30s"))
        assertEquals(-15_000L, BookmarkStore.parseSeek("-15s"))
        assertEquals(30_000L, BookmarkStore.parseSeek("+30"))
        assertEquals(-45_000L, BookmarkStore.parseSeek("-45"))
        assertEquals(1_500L, BookmarkStore.parseSeek("+1.5s"))
        assertEquals(-250L, BookmarkStore.parseSeek("-0.25s"))
        assertEquals(500L, BookmarkStore.parseSeek("+500ms"))
        assertEquals(-250L, BookmarkStore.parseSeek("-250ms"))
        assertEquals(120_000L, BookmarkStore.parseSeek("+2m"))
        assertEquals(-60_000L, BookmarkStore.parseSeek("-1m"))
        assertEquals(3_600_000L, BookmarkStore.parseSeek("+1h"))
        assertEquals(90_000L, BookmarkStore.parseSeek("+1:30"))
        assertEquals(-90_250L, BookmarkStore.parseSeek("-1:30.250"))
        assertEquals(3_723_000L, BookmarkStore.parseSeek("+1:02:03"))
        assertEquals(0L, BookmarkStore.parseSeek("+0s"))
        assertEquals(30_000L, BookmarkStore.parseSeek("30s"))
        assertEquals(90_000L, BookmarkStore.parseSeek("1:30"))
        assertEquals(3_723_456L, BookmarkStore.parseSeek("01:02:03.456"))
    }

    @Test
    fun parseSeekRejectsInvalidSpecs() {
        val invalid = listOf(
            "",
            "   ",
            "+",
            "-",
            "++30s",
            "--30s",
            "+abc",
            "-15x",
            "+30.1234s",
            "+1:60",
            "+1:30.1234",
            "+1h2m",
            "+30ms.5",
            "-999999999999999999999999h",
            "not a time",
        )
        for (spec in invalid) {
            assertNull("expected None for $spec", BookmarkStore.parseSeek(spec))
        }
    }

    @Test
    fun formatTimeRoundTripsThroughParseTime() {
        val samples = listOf(0L, 5L, 500L, 999L, 1_000L, 90_250L, 3_723_456L, 3_600_000L, 7_265_432L)
        for (ms in samples) {
            val text = BookmarkStore.formatTime(ms)
            assertEquals("round trip for $ms ms", ms, BookmarkStore.parseTime(text))
        }
        assertEquals("01:30.250", BookmarkStore.formatTime(90_250L))
        assertEquals("01:02:03.456", BookmarkStore.formatTime(3_723_456L))
    }

    @Test
    fun addListsAndRemovesBookmarks() {
        val store = mutableListOf<Bookmark>()
        val first = BookmarkStore.add(store, "track-a", "Intro", 1_000L)
        val second = BookmarkStore.add(store, "track-a", "Chorus", 45_000L)
        val other = BookmarkStore.add(store, "track-b", "Solo", 12_345L)

        assertTrue(first.id.isNotBlank())
        assertTrue(first.id != second.id)
        assertTrue(second.id != other.id)
        assertEquals("track-a", first.trackId)
        assertEquals("Intro", first.label)
        assertEquals(1_000L, first.positionMs)
        assertEquals(3, store.size)

        val trackA = BookmarkStore.forTrack(store, "track-a")
        assertEquals(listOf(first, second), trackA)
        assertEquals(listOf(other), BookmarkStore.forTrack(store, "track-b"))
        assertTrue(BookmarkStore.forTrack(store, "unknown").isEmpty())

        assertTrue(BookmarkStore.remove(store, second.id))
        assertFalse(BookmarkStore.remove(store, second.id))
        assertFalse(BookmarkStore.remove(store, "missing-id"))
        assertEquals(listOf(first), BookmarkStore.forTrack(store, "track-a"))
        assertEquals(2, store.size)
    }

    @Test
    fun nearestBeforeSelectsClosestAtOrBeforePosition() {
        val store = mutableListOf<Bookmark>()
        assertNull(BookmarkStore.nearestBefore(store, "track-a", 10_000L))

        val intro = BookmarkStore.add(store, "track-a", "Intro", 1_000L)
        val verse = BookmarkStore.add(store, "track-a", "Verse", 10_000L)
        val chorus = BookmarkStore.add(store, "track-a", "Chorus", 45_000L)
        BookmarkStore.add(store, "track-b", "Solo", 20_000L)

        assertNull(BookmarkStore.nearestBefore(store, "track-a", 0L))
        assertNull(BookmarkStore.nearestBefore(store, "track-a", 999L))
        assertEquals(intro, BookmarkStore.nearestBefore(store, "track-a", 1_000L))
        assertEquals(intro, BookmarkStore.nearestBefore(store, "track-a", 9_999L))
        assertEquals(verse, BookmarkStore.nearestBefore(store, "track-a", 10_000L))
        assertEquals(verse, BookmarkStore.nearestBefore(store, "track-a", 44_999L))
        assertEquals(chorus, BookmarkStore.nearestBefore(store, "track-a", 45_000L))
        assertEquals(chorus, BookmarkStore.nearestBefore(store, "track-a", 1_000_000L))

        val duplicate = BookmarkStore.add(store, "track-a", "Later at same time", 45_000L)
        assertEquals(duplicate, BookmarkStore.nearestBefore(store, "track-a", 45_000L))
    }

    @Test
    fun storeCapEvictsOldestBookmarks() {
        val store = mutableListOf<Bookmark>()
        for (i in 0 until BookmarkStore.MAX_BOOKMARKS + 25) {
            BookmarkStore.add(store, "track-a", "mark-$i", i.toLong() * 100L)
        }
        assertEquals(BookmarkStore.MAX_BOOKMARKS, store.size)
        assertEquals("mark-25", store.first().label)
        assertEquals("mark-${BookmarkStore.MAX_BOOKMARKS + 24}", store.last().label)
    }

    @Test
    fun encodeDecodeRoundTripsAndBounds() {
        val bookmarks = listOf(
            Bookmark(id = "1", trackId = "t1", label = "Intro", positionMs = 1_500L),
            Bookmark(id = "2", trackId = "t2", label = "Bridge", positionMs = 90_000L),
        )
        assertEquals(bookmarks, BookmarkStore.decode(BookmarkStore.encode(bookmarks)))
        assertTrue(BookmarkStore.decode(null).isEmpty())
        assertTrue(BookmarkStore.decode("").isEmpty())
        assertTrue(BookmarkStore.decode("{oops").isEmpty())

        val legacy = BookmarkStore.decode(
            """{"bookmarks":[{"id":"a","track_id":"t","label":"L","position_ms":250,"created_ms":999}]}""",
        )
        assertEquals(listOf(Bookmark("a", "t", "L", 250L)), legacy)

        val oversized = (0 until BookmarkStore.MAX_BOOKMARKS + 10).map { i ->
            Bookmark("id-$i", "track-a", "mark-$i", i.toLong())
        }
        val encoded = BookmarkStore.decode(BookmarkStore.encode(oversized))
        assertEquals(BookmarkStore.MAX_BOOKMARKS, encoded.size)
        assertEquals("mark-10", encoded.first().label)
        assertEquals("mark-${BookmarkStore.MAX_BOOKMARKS + 9}", encoded.last().label)
    }

    @Test
    fun addedBookmarkIdsRemainUnique() {
        val store = mutableListOf<Bookmark>()
        val ids = HashSet<String>()
        repeat(100) { i ->
            val added = BookmarkStore.add(store, "track-a", "mark-$i", i.toLong())
            assertNotNull(added.id)
            assertTrue(ids.add(added.id))
        }
        assertEquals(100, ids.size)
    }
}
