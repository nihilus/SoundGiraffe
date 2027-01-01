package com.soundgiraffe.app

import com.soundgiraffe.app.data.AutoPlaylist
import com.soundgiraffe.app.data.AutoPlaylistRules
import com.soundgiraffe.app.data.AutoPlaylistStore
import com.soundgiraffe.app.data.SgplCodec
import com.soundgiraffe.app.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AutoPlaylistStoreTest {
    private fun track(
        id: String,
        title: String = "Title $id",
        artist: String = "Artist $id",
        album: String = "Album $id",
        genre: String = "Rock",
        year: Int = 2000,
        durationMs: Long = 200_000L,
        rating: Int = 3,
    ): Track = Track(
        id = id,
        title = title,
        artist = artist,
        album = album,
        genre = genre,
        year = year,
        durationMs = durationMs,
        rating = rating,
        playCount = 0,
        uri = "content://tracks/$id",
        path = "/music/$id.mp3",
    )

    @Test
    fun emptyRulesMatchEveryTrackInOrder() {
        val tracks = listOf(track("1"), track("2"), track("3"))
        assertEquals(tracks, AutoPlaylistStore.evaluate(AutoPlaylistRules(), tracks))
        assertEquals(tracks, AutoPlaylistStore.evaluate(AutoPlaylist("", "", AutoPlaylistRules()), tracks))
    }

    @Test
    fun containsRulesAreCaseInsensitiveAndAnded() {
        val target = track(
            id = "target",
            title = "Come Together",
            artist = "The Beatles",
            album = "Abbey Road",
            genre = "Rock",
            rating = 5,
            year = 1969,
            durationMs = 259_000L,
        )
        val wrongTitle = target.copy(id = "wrong-title", title = "Something")
        val wrongArtist = target.copy(id = "wrong-artist", artist = "Other")
        val wrongAlbum = target.copy(id = "wrong-album", album = "Let It Be")
        val wrongGenre = target.copy(id = "wrong-genre", genre = "Pop")
        val tracks = listOf(wrongTitle, wrongArtist, wrongAlbum, wrongGenre, target)

        val rules = AutoPlaylistRules(
            artistContains = "  beatles ",
            albumContains = "ABBEY",
            genreContains = "roc",
            titleContains = "COME",
        )
        assertEquals(listOf(target), AutoPlaylistStore.evaluate(rules, tracks))
    }

    @Test
    fun numericRulesApplyInclusiveBoundsAndMaxDuration() {
        val low = track("low", rating = 2, year = 1999, durationMs = 250_000L)
        val boundaryLow = track("boundary-low", rating = 4, year = 2000, durationMs = 240_000L)
        val boundaryHigh = track("boundary-high", rating = 5, year = 2010, durationMs = 180_000L)
        val tooLong = track("too-long", rating = 5, year = 2005, durationMs = 240_001L)
        val tracks = listOf(low, boundaryLow, boundaryHigh, tooLong)

        val rating = AutoPlaylistStore.evaluate(
            AutoPlaylistRules(minRating = 4),
            tracks,
        )
        assertEquals(listOf(boundaryLow, boundaryHigh, tooLong), rating)

        val years = AutoPlaylistStore.evaluate(
            AutoPlaylistRules(yearFrom = 2000, yearTo = 2010),
            tracks,
        )
        assertEquals(listOf(boundaryLow, boundaryHigh, tooLong), years)

        val short = AutoPlaylistStore.evaluate(
            AutoPlaylistRules(maxDurationMs = 240_000L),
            tracks,
        )
        assertEquals(listOf(boundaryLow, boundaryHigh), short)

        val combined = AutoPlaylistStore.evaluate(
            AutoPlaylistRules(
                artistContains = "Artist",
                minRating = 4,
                yearFrom = 2000,
                yearTo = 2005,
                maxDurationMs = 240_000L,
            ),
            tracks,
        )
        assertEquals(listOf(boundaryLow), combined)
    }

    @Test
    fun limitAndShuffleAreDeterministic() {
        val tracks = (1..5).map { track(it.toString()) }
        val rules = AutoPlaylistRules(shuffle = true)
        val first = AutoPlaylistStore.evaluate(rules, tracks)
        val second = AutoPlaylistStore.evaluate(rules, tracks)
        assertEquals(first, second)
        assertEquals(tracks.size, first.size)
        assertEquals(tracks.toSet(), first.toSet())
        assertNotEquals(tracks, first)

        val limited = AutoPlaylistStore.evaluate(rules.copy(limit = 2), tracks)
        assertEquals(2, limited.size)
        assertEquals(first.take(2), limited)
        assertTrue(limited.all { it in tracks })
    }

    @Test
    fun encodeDecodeRoundTripsAndRejectsBadJson() {
        val playlist = AutoPlaylist(
            id = "auto:1",
            name = "Road Trip",
            rules = AutoPlaylistRules(
                artistContains = "Beatles",
                albumContains = "Abbey",
                genreContains = "Rock",
                titleContains = "Come",
                minRating = 4,
                yearFrom = 1965,
                yearTo = 1975,
                maxDurationMs = 300_000L,
                limit = 25,
                shuffle = true,
            ),
        )
        val decoded = AutoPlaylistStore.decode(AutoPlaylistStore.encode(listOf(playlist)))
        assertEquals(listOf(playlist), decoded)
        assertTrue(AutoPlaylistStore.decode(null).isEmpty())
        assertTrue(AutoPlaylistStore.decode("").isEmpty())
        assertTrue(AutoPlaylistStore.decode("{oops").isEmpty())
    }

    @Test
    fun sgplConversionPreservesRulesAndLimitShuffle() {
        val original = AutoPlaylist(
            id = "auto:2",
            name = "Road Trip",
            rules = AutoPlaylistRules(
                artistContains = "Beatles",
                albumContains = "Abbey",
                genreContains = "Rock",
                titleContains = "Come",
                minRating = 4,
                yearFrom = 1965,
                yearTo = 1975,
                maxDurationMs = 300_000L,
                limit = 10,
                shuffle = true,
            ),
        )
        val sgpl = AutoPlaylistStore.toSgpl(original)
        assertEquals(SgplCodec.FORMAT, sgpl.format)
        assertEquals(SgplCodec.VERSION, sgpl.version)
        assertEquals("Road Trip", sgpl.name)
        assertEquals("AND", sgpl.rules?.match)
        assertEquals(10, sgpl.rules?.limit)
        assertTrue(sgpl.rules?.shuffle == true)
        val json = SgplCodec.toJson(sgpl)
        val parsed = SgplCodec.fromJson(json)
        val restored = AutoPlaylistStore.fromSgpl(parsed)
        assertEquals(original.name, restored.name)
        assertEquals(original.rules, restored.rules)
    }

    @Test
    fun fromSgplIgnoresUnsupportedRuleTreesButKeepsKnownContainsRules() {
        val sgpl = AutoPlaylistStore.toSgpl(
            AutoPlaylist(
                id = "auto:3",
                name = "Jazz",
                rules = AutoPlaylistRules(
                    artistContains = "Miles",
                    genreContains = "Jazz",
                    minRating = 3,
                    yearFrom = 1950,
                    yearTo = 1980,
                    maxDurationMs = 600_000L,
                    limit = 5,
                    shuffle = false,
                ),
            ),
        )
        val restored = AutoPlaylistStore.fromSgpl(sgpl)
        assertEquals("Jazz", restored.name)
        assertEquals("Miles", restored.rules.artistContains)
        assertEquals("Jazz", restored.rules.genreContains)
        assertEquals(3, restored.rules.minRating)
        assertEquals(1950, restored.rules.yearFrom)
        assertEquals(1980, restored.rules.yearTo)
        assertEquals(600_000L, restored.rules.maxDurationMs)
        assertEquals(5, restored.rules.limit)
        assertFalse(restored.rules.shuffle)
    }

    @Test
    fun upsertUpdatesByIdAndAppendsNewPlaylist() {
        val first = AutoPlaylist(id = "a", name = "One", rules = AutoPlaylistRules())
        val second = AutoPlaylist(id = "b", name = "Two", rules = AutoPlaylistRules())
        val created = AutoPlaylistStore.upsert(listOf(first), second)
        assertEquals(listOf(first, second), created)
        val edited = AutoPlaylist(id = "a", name = "One edited", rules = AutoPlaylistRules(minRating = 5))
        val updated = AutoPlaylistStore.upsert(created, edited)
        assertEquals(listOf(edited, second), updated)
    }
}
