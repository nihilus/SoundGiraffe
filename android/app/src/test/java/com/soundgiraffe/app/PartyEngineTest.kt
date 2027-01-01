package com.soundgiraffe.app

import com.soundgiraffe.app.data.PartyConfig
import com.soundgiraffe.app.data.PartyEngine
import com.soundgiraffe.app.data.PartyState
import com.soundgiraffe.app.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PartyEngineTest {
    private fun track(
        id: String,
        artist: String = "Artist $id",
        genre: String = "Rock",
        rating: Int = 3,
        playCount: Int = 0,
    ): Track = Track(
        id = id,
        title = "Title $id",
        artist = artist,
        album = "Album",
        genre = genre,
        year = 2020,
        durationMs = 180_000L,
        rating = rating,
        playCount = playCount,
        uri = "content://tracks/$id",
        path = "/music/$id.mp3",
    )

    private fun neutralConfig(): PartyConfig = PartyConfig(
        enabled = true,
        minRating = 0,
        maxRepeatArtistGap = 0,
        genreVariety = false,
        preferLessPlayed = false,
        avoidRecentMs = 0L,
        historyLimit = 50,
    )

    @Test
    fun higherRatedTracksArePreferredAndMinRatingFilters() {
        var cfg = neutralConfig()
        val state = PartyState()
        val rated = listOf(
            track("a-low", artist = "A", genre = "Rock", rating = 2),
            track("z-high", artist = "B", genre = "Jazz", rating = 5),
        )
        assertEquals("z-high", PartyEngine.nextTrack(rated, state, cfg, 1_000L)?.id)

        cfg = cfg.copy(preferLessPlayed = true)
        val mixed = listOf(
            track("a-low", artist = "A", genre = "Rock", rating = 4, playCount = 0),
            track("z-high", artist = "B", genre = "Jazz", rating = 5, playCount = 100),
        )
        assertEquals("a-low", PartyEngine.nextTrack(mixed, state, cfg, 1_000L)?.id)

        assertEquals(
            "z-high",
            PartyEngine.nextTrack(mixed, state, cfg.copy(minRating = 5), 1_000L)?.id,
        )
        assertEquals(
            "a-low",
            PartyEngine.nextTrack(mixed, state, cfg.copy(minRating = 6), 1_000L)?.id,
        )
    }

    @Test
    fun artistRepeatIsAvoidedWithinConfiguredGap() {
        val cfg = neutralConfig().copy(maxRepeatArtistGap = 3)
        var state = PartyEngine.recordPlay(PartyState(), "prev", 1_000L)
        val tracks = listOf(
            track("prev", artist = "Aurora", genre = "Rock"),
            track("a-same", artist = " aurora ", genre = "Jazz"),
            track("z-other", artist = "Boreal", genre = "Rock"),
        )
        assertEquals("z-other", PartyEngine.nextTrack(tracks, state, cfg, 2_000L)?.id)

        state = PartyEngine.recordPlay(PartyState(), "prev", 1_000L)
        state = PartyEngine.recordPlay(state, "older", 2_000L)
        assertEquals(
            "a-same",
            PartyEngine.nextTrack(tracks, state, cfg.copy(maxRepeatArtistGap = 1), 3_000L)?.id,
        )
    }

    @Test
    fun genreVarietyPrefersDifferentGenreThanLastTwoTracks() {
        val cfg = neutralConfig().copy(genreVariety = true)
        var state = PartyEngine.recordPlay(PartyState(), "h1", 1_000L)
        state = PartyEngine.recordPlay(state, "h2", 2_000L)
        val tracks = listOf(
            track("a-rock", artist = "A", genre = "Rock"),
            track("m-metal", artist = "B", genre = "Metal"),
            track("z-jazz", artist = "C", genre = "Jazz"),
            track("h1", artist = "X", genre = "Rock", rating = 0),
            track("h2", artist = "Y", genre = "Rock", rating = 0),
            track("h3", artist = "Z", genre = "Jazz", rating = 0),
        )
        assertEquals("m-metal", PartyEngine.nextTrack(tracks, state, cfg, 3_000L)?.id)
        assertEquals(
            "a-rock",
            PartyEngine.nextTrack(tracks, state, cfg.copy(genreVariety = false), 3_000L)?.id,
        )

        state = PartyEngine.recordPlay(state, "h3", 3_000L)
        assertEquals("m-metal", PartyEngine.nextTrack(tracks, state, cfg, 4_000L)?.id)
    }

    @Test
    fun lessPlayedTracksArePreferred() {
        val cfg = neutralConfig().copy(preferLessPlayed = true)
        var state = PartyState()
        val tracks = listOf(
            track("a-popular", artist = "A", genre = "Rock", rating = 3, playCount = 2),
            track("z-fresh", artist = "B", genre = "Jazz", rating = 3, playCount = 0),
        )
        assertEquals("z-fresh", PartyEngine.nextTrack(tracks, state, cfg, 1_000L)?.id)

        state = PartyEngine.recordPlay(state, "z-fresh", 2_000L)
        state = PartyEngine.recordPlay(state, "z-fresh", 3_000L)
        state = PartyEngine.recordPlay(state, "z-fresh", 4_000L)
        assertEquals("a-popular", PartyEngine.nextTrack(tracks, state, cfg, 5_000L)?.id)

        assertEquals(
            "a-popular",
            PartyEngine.nextTrack(tracks, PartyState(), cfg.copy(preferLessPlayed = false), 5_000L)?.id,
        )
    }

    @Test
    fun recentlyPlayedTracksGetRecencyPenalty() {
        val cfg = neutralConfig().copy(avoidRecentMs = 60_000L)
        val state = PartyEngine.recordPlay(PartyState(), "a-recent", 9_000L)
        val tracks = listOf(
            track("a-recent", artist = "A", genre = "Rock", rating = 4),
            track("b-fresh", artist = "B", genre = "Jazz", rating = 4),
        )
        assertEquals("b-fresh", PartyEngine.nextTrack(tracks, state, cfg, 10_000L)?.id)
        assertEquals("a-recent", PartyEngine.nextTrack(tracks, state, cfg, 100_000L)?.id)
    }

    @Test
    fun emptyLibraryDuplicatesAndDisabledConfigFallBackCleanly() {
        val defaultConfig = PartyConfig()
        assertFalse(defaultConfig.enabled)
        assertNull(PartyEngine.nextTrack(emptyList(), PartyState(), defaultConfig, 1_000L))

        val tracks = listOf(
            track("first", artist = "A", genre = "Rock", rating = 1, playCount = 99),
            track("first", artist = "A", genre = "Rock", rating = 1, playCount = 99),
            track("second", artist = "B", genre = "Jazz", rating = 5),
        )
        var state = PartyState()
        assertEquals("first", PartyEngine.nextTrack(tracks, state, defaultConfig, 1_000L)?.id)

        val enabled = defaultConfig.copy(enabled = true)
        state = PartyEngine.recordPlay(state, "unknown-id", 500L)
        assertEquals("second", PartyEngine.nextTrack(tracks, state, enabled, 1_000L)?.id)

        val zeroHistory = enabled.copy(historyLimit = 0)
        assertNotNull(PartyEngine.nextTrack(tracks, state, zeroHistory, 2_000L))
        assertTrue(state.history.isEmpty())
        assertTrue(state.playedAt.isEmpty())
    }

    @Test
    fun historyIsCappedByConfigAndPrunedByNextTrack() {
        val cfg = neutralConfig().copy(historyLimit = 3)
        val tracks = (1..4).map {
            track("t$it", artist = "Artist $it", genre = "Genre $it", rating = 3)
        }
        var state = PartyState()
        val expected = mutableListOf<String>()
        for (i in 0 until 8) {
            val now = 1_000L + i * 100L
            val pick = PartyEngine.nextTrack(tracks, state, cfg, now)?.id
                ?: error("expected a pick")
            assertEquals(expected, state.history)
            assertTrue(state.history.size <= cfg.historyLimit)
            assertTrue(state.playedAt.size <= state.history.size)
            state = PartyEngine.recordPlay(state, pick, now)
            expected += pick
            if (expected.size > cfg.historyLimit) expected.removeAt(0)
        }
        assertEquals(4, state.history.size)
        PartyEngine.nextTrack(tracks, state, cfg, 9_000L)
        assertEquals(expected, state.history)
        assertEquals(cfg.historyLimit, state.history.size)
    }

    @Test
    fun prefillQueueIsDeterministicUniqueAndUpdatesHistory() {
        val cfg = neutralConfig()
        val tracks = listOf("a", "b", "c", "d", "e").map {
            track(it, artist = "Artist $it", genre = "Genre $it", rating = 3)
        }
        val state = PartyState()
        assertTrue(PartyEngine.prefillQueue(tracks, state, cfg, 10_000L, 0).isEmpty())
        assertTrue(state.history.isEmpty())

        val first = PartyEngine.prefillQueue(tracks, state, cfg, 10_000L, 4)
        assertEquals(listOf("a", "b", "c", "d"), first.map { it.id })
        assertEquals(listOf("a", "b", "c", "d"), state.history)
        for (id in listOf("a", "b", "c", "d")) {
            assertEquals(10_000L, state.playedAt[id])
        }

        val fresh = PartyState()
        val same = PartyEngine.prefillQueue(tracks, fresh, cfg, 10_000L, 4)
        assertEquals(first.map { it.id }, same.map { it.id })

        val second = PartyEngine.prefillQueue(tracks, state, cfg, 11_000L, 1)
        assertEquals(listOf("e"), second.map { it.id })
        assertEquals(listOf("a", "b", "c", "d", "e"), state.history)

        val bounded = PartyState()
        val all = PartyEngine.prefillQueue(tracks, bounded, cfg, 20_000L, 20)
        assertEquals(tracks.size, all.size)
        assertEquals(tracks.size, all.map { it.id }.toSet().size)
        assertEquals(tracks.map { it.id }, all.map { it.id })
    }

    @Test
    fun prefillHistoryLimitStaysBounded() {
        val cfg = neutralConfig().copy(historyLimit = 3)
        val tracks = (1..5).map { track("t$it", rating = 3) }
        val state = PartyState()
        val picks = PartyEngine.prefillQueue(tracks, state, cfg, 5_000L, 5)
        assertEquals(5, picks.size)
        assertEquals(3, state.history.size)
        assertEquals(3, state.playedAt.size)
        assertTrue(state.playedAt.keys.all { it in state.history })
    }

    @Test
    fun recordPlayIsPureAndDropsUnreferencedTimestamps() {
        val original = PartyState(
            history = listOf("old"),
            playedAt = mapOf("old" to 1L, "ghost" to 2L),
        )
        val next = PartyEngine.recordPlay(original, "new", 3L)
        assertEquals(listOf("old"), original.history)
        assertEquals(mapOf("old" to 1L, "ghost" to 2L), original.playedAt)
        assertEquals(listOf("old", "new"), next.history)
        assertEquals(mapOf("old" to 1L, "new" to 3L), next.playedAt)

        val again = PartyEngine.recordPlay(next, "new", 10L)
        assertEquals(10L, again.playedAt["new"])
        assertEquals(listOf("old", "new", "new"), again.history)
    }

    @Test
    fun encodeDecodeRoundTripsAndRejectsCorruptJson() {
        val state = PartyState(
            history = listOf("a", "b", "a"),
            playedAt = mapOf("a" to 100L, "b" to 200L),
        )
        assertEquals(state, PartyEngine.decode(PartyEngine.encode(state)))
        assertEquals(PartyState(), PartyEngine.decode(null))
        assertEquals(PartyState(), PartyEngine.decode(""))
        assertEquals(PartyState(), PartyEngine.decode("{not json"))
    }

    @Test
    fun scoreTrackPrefersRatingsAndPenalizesRecencyAndHistoryPlays() {
        val cfg = neutralConfig().copy(preferLessPlayed = true, avoidRecentMs = 60_000L)
        val low = track("low", artist = "A", genre = "Rock", rating = 2)
        val high = track("high", artist = "B", genre = "Jazz", rating = 5)
        assertTrue(
            PartyEngine.scoreTrack(high, PartyState(), cfg, 1_000L) >
                PartyEngine.scoreTrack(low, PartyState(), cfg, 1_000L),
        )

        val recentState = PartyEngine.recordPlay(PartyState(), "low", 1_000L)
        assertTrue(
            PartyEngine.scoreTrack(low, PartyState(), cfg, 2_000L) >
                PartyEngine.scoreTrack(low, recentState, cfg, 2_000L),
        )

        val playedState = PartyState(history = List(5) { "low" })
        assertTrue(
            PartyEngine.scoreTrack(low, PartyState(), cfg.copy(avoidRecentMs = 0L), 2_000L) >
                PartyEngine.scoreTrack(low, playedState, cfg.copy(avoidRecentMs = 0L), 2_000L),
        )
    }

    @Test
    fun equalScoresBreakBySmallestIdDeterministically() {
        val cfg = neutralConfig()
        val tracks = listOf(
            track("b-same", artist = "A", genre = "Rock", rating = 4, playCount = 1),
            track("a-same", artist = "A", genre = "Rock", rating = 4, playCount = 1),
            track("c-same", artist = "A", genre = "Rock", rating = 4, playCount = 1),
        )
        val first = PartyEngine.nextTrack(tracks, PartyState(), cfg, 1_000L)?.id
        assertEquals("a-same", first)
        repeat(3) {
            assertEquals(first, PartyEngine.nextTrack(tracks, PartyState(), cfg, 1_000L)?.id)
        }
    }
}
