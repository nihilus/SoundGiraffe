package com.soundgiraffe.app

import com.soundgiraffe.app.data.SgplCodec
import com.soundgiraffe.app.data.SgplEntry
import com.soundgiraffe.app.data.SgplMixing
import com.soundgiraffe.app.data.SgplPlaylist
import com.soundgiraffe.app.data.SgplRule
import com.soundgiraffe.app.data.SgplRuleSet
import com.soundgiraffe.app.data.Track
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class SgplCodecTest {
    private fun track(
        id: String,
        title: String,
        artist: String,
        album: String = "",
        genre: String = "",
        year: Int = 0,
        durationMs: Long = 0L,
        rating: Int = 0,
        playCount: Int = 0,
        uri: String = "",
        path: String = "",
    ): Track = Track(
        id = id,
        title = title,
        artist = artist,
        album = album,
        genre = genre,
        year = year,
        durationMs = durationMs,
        rating = rating,
        playCount = playCount,
        uri = uri,
        path = path,
    )

    private val sampleTracks = listOf(
        track("t1", "Midnight", "Nova", "Nightfall", "Jazz", 2001, 245_000L, 5),
        track("t2", "Blue", "Nova", "Nightfall", "Jazz", 2002, 180_000L, 3),
        track("t3", "Highway", "Vertex", "Road", "Rock", 2010, 210_000L, 5),
        track("t4", "Static", "Vertex", "Road", "Rock", 2011, 190_000L, 4),
        track("t5", "Drift", "Echo", "Air", "Ambient", 1999, 300_000L, 2),
    )

    private fun assertRejects(text: String, expectedMessage: String? = null) {
        try {
            SgplCodec.fromJson(text)
            fail("Expected fromJson to reject: $text")
        } catch (e: Exception) {
            if (expectedMessage != null) {
                assertTrue("Unexpected error: ${e.message}", e.message?.contains(expectedMessage) == true)
            }
        }
    }

    @Test
    fun jsonRoundTripPreservesMixingRulesEntriesAndMetadata() {
        val playlist = SgplPlaylist(
            format = SgplCodec.FORMAT,
            version = SgplCodec.VERSION,
            name = "Late Night Drive",
            description = "Smooth tracks",
            mixing = SgplMixing(
                crossfadeSecs = 5,
                normalization = true,
                eqPreset = "Jazz",
                masterGainDb = -1.5f,
                repeatMode = "one",
            ),
            rules = SgplRuleSet(
                match = "OR",
                rules = listOf(
                    SgplRule("genre", "=", "Jazz"),
                    SgplRule("rating", ">=", "4"),
                ),
                limit = 25,
                shuffle = true,
            ),
            entries = listOf(
                SgplEntry(
                    trackId = "t1",
                    path = "/music/Midnight.mp3",
                    title = "Midnight",
                    artist = "Nova",
                    durationMs = 245_500L,
                    rating = 5,
                    startMs = 1500L,
                    endMs = 240_000L,
                    gainDb = -2.5f,
                    eqPreset = "Vocal",
                    notes = "Opening track",
                    mood = "calm",
                    tags = listOf("intro", "vinyl"),
                    custom = mapOf("replaygain_track_gain" to "-3.2 dB", "cue" to "fade in"),
                ),
                SgplEntry("t2", "/music/Blue.mp3", "Blue", "Nova", 180_000L, 3),
            ),
            includes = listOf("/music/intro.sgpl"),
            tags = listOf("night", "focus"),
        )

        val json = SgplCodec.toJson(playlist)
        val root = JSONObject(json)
        assertEquals(SgplCodec.FORMAT, root.getString("format"))
        assertEquals(SgplCodec.VERSION, root.getInt("version"))
        assertEquals(5, root.getJSONObject("mixing").getInt("crossfade_secs"))
        assertEquals("Jazz", root.getJSONObject("mixing").getString("eq_preset"))
        assertEquals("OR", root.getJSONObject("rules").getString("match"))
        assertEquals(2, root.getJSONArray("entries").length())
        assertEquals(
            mapOf("replaygain_track_gain" to "-3.2 dB", "cue" to "fade in"),
            SgplCodec.fromJson(json).entries[0].custom,
        )
        assertEquals(playlist, SgplCodec.fromJson(json))
    }

    @Test
    fun fromJsonAcceptsCamelCaseKeysAndDefaults() {
        val json = """
            {
              "format": "soundgiraffe-playlist",
              "version": 1,
              "name": "Camel",
              "mixing": {"crossfadeSecs": 3, "eqPreset": "Rock", "masterGainDb": -0.5, "repeatMode": "one"},
              "rules": {"match": "OR", "rules": [{"field": "rating", "op": ">=", "value": "4"}], "limit": 5},
              "entries": [{"trackId": "t1", "path": "/a.mp3", "durationMs": 120000}],
              "includes": ["/b.sgpl"],
              "tags": ["road"]
            }
        """.trimIndent()
        val parsed = SgplCodec.fromJson(json)
        assertEquals("Camel", parsed.name)
        assertEquals(SgplMixing(crossfadeSecs = 3, eqPreset = "Rock", masterGainDb = -0.5f, repeatMode = "one"), parsed.mixing)
        assertEquals(SgplRuleSet("OR", listOf(SgplRule("rating", ">=", "4")), 5, false), parsed.rules)
        assertEquals(SgplEntry("t1", "/a.mp3", "", "", 120_000L, 0), parsed.entries[0])
        assertEquals(listOf("/b.sgpl"), parsed.includes)
        assertEquals(listOf("road"), parsed.tags)
        assertEquals("", parsed.description)
    }

    @Test
    fun evaluateRulesMatchesAllConditionsForAnd() {
        val rules = SgplRuleSet(
            match = "AND",
            rules = listOf(
                SgplRule("genre", "contains", "rock"),
                SgplRule("rating", ">=", "4"),
            ),
        )
        assertEquals(listOf("t3", "t4"), SgplCodec.evaluateRules(rules, sampleTracks).map { it.id })

        val negated = SgplRuleSet(
            match = "AND",
            rules = listOf(
                SgplRule("rating", ">=", "4"),
                SgplRule("artist", "!=", "Nova"),
            ),
        )
        assertEquals(listOf("t3", "t4"), SgplCodec.evaluateRules(negated, sampleTracks).map { it.id })
    }

    @Test
    fun evaluateRulesMatchesAnyConditionForOr() {
        val rules = SgplRuleSet(
            match = "OR",
            rules = listOf(
                SgplRule("genre", "=", "Jazz"),
                SgplRule("artist", "=", "Vertex"),
            ),
        )
        assertEquals(
            listOf("t1", "t2", "t3", "t4"),
            SgplCodec.evaluateRules(rules, sampleTracks).map { it.id },
        )

        val inRules = SgplRuleSet(
            match = "or",
            rules = listOf(SgplRule("genre", "in", "Jazz, Ambient")),
        )
        assertEquals(
            listOf("t1", "t2", "t5"),
            SgplCodec.evaluateRules(inRules, sampleTracks).map { it.id },
        )
        assertTrue(SgplCodec.evaluateRules(SgplRuleSet("OR", emptyList()), sampleTracks).isEmpty())
    }

    @Test
    fun evaluateRulesAppliesLimitAndDeterministicShuffle() {
        val base = SgplRuleSet("AND", emptyList(), limit = 2)
        assertEquals(listOf("t1", "t2"), SgplCodec.evaluateRules(base, sampleTracks).map { it.id })

        val shuffled = SgplCodec.evaluateRules(SgplRuleSet("AND", emptyList(), shuffle = true), sampleTracks)
        val again = SgplCodec.evaluateRules(SgplRuleSet("AND", emptyList(), shuffle = true), sampleTracks)
        assertEquals(shuffled.map { it.id }, again.map { it.id })
        assertEquals(sampleTracks.map { it.id }.toSet(), shuffled.map { it.id }.toSet())
        assertNotEquals(sampleTracks.map { it.id }, shuffled.map { it.id })

        val limitedShuffled = SgplCodec.evaluateRules(
            SgplRuleSet("AND", emptyList(), limit = 2, shuffle = true),
            sampleTracks,
        )
        assertEquals(shuffled.take(2).map { it.id }, limitedShuffled.map { it.id })
    }

    @Test
    fun fromTracksBuildsVersionTwoPlaylistWithEntries() {
        val tracks = listOf(
            track("t1", "Song", "Artist", durationMs = 201_000L, rating = 4, path = "/music/song.mp3"),
            track("t2", "Stream", "Radio", uri = "https://example.invalid/live"),
        )
        val playlist = SgplCodec.fromTracks("Imported", tracks)
        assertEquals(SgplCodec.FORMAT, playlist.format)
        assertEquals(SgplCodec.VERSION, playlist.version)
        assertEquals("Imported", playlist.name)
        assertEquals(SgplMixing(), playlist.mixing)
        assertEquals(null, playlist.rules)
        assertTrue(playlist.includes.isEmpty())
        assertTrue(playlist.tags.isEmpty())
        assertEquals(2, playlist.entries.size)
        assertEquals(SgplEntry("t1", "/music/song.mp3", "Song", "Artist", 201_000L, 4), playlist.entries[0])
        assertEquals("https://example.invalid/live", playlist.entries[1].path)
        assertEquals(0L, playlist.entries[0].startMs)
        assertEquals(0f, playlist.entries[0].gainDb)
        assertEquals("", playlist.entries[0].eqPreset)
        assertTrue(playlist.entries[0].tags.isEmpty())
        assertTrue(playlist.entries[0].custom.isEmpty())
    }

    @Test
    fun exportM3uWritesHeaderExtendedInfoAndPaths() {
        val playlist = SgplPlaylist(
            format = SgplCodec.FORMAT,
            version = SgplCodec.VERSION,
            name = "Road\nTrip",
            description = "",
            mixing = SgplMixing(),
            rules = null,
            entries = listOf(
                SgplEntry("t1", "/music/a.mp3", "First & Best", "Nova", 201_000L, 5,
                    notes = "only in sgpl"),
                SgplEntry("t2", "sub/second.mp3", "", "", 125_000L, 0),
                SgplEntry("t3", "", "No path", "Ghost", 100_000L, 0),
                SgplEntry("t4", "/music/c.mp3", "Line1\nLine2", "A\rB", 90_500L, 0),
            ),
            includes = emptyList(),
            tags = emptyList(),
        )
        val expected = buildString {
            append("#EXTM3U\n")
            append("#PLAYLIST:Road Trip\n")
            append("#EXTINF:201,Nova - First & Best\n")
            append("/music/a.mp3\n")
            append("#EXTINF:125,Unknown - second\n")
            append("sub/second.mp3\n")
            append("#EXTINF:90,A B - Line1 Line2\n")
            append("/music/c.mp3\n")
        }
        assertEquals(expected, SgplCodec.exportM3u(playlist))
        assertFalse(SgplCodec.exportM3u(playlist).contains("only in sgpl"))
    }

    @Test
    fun fromJsonRejectsUnsupportedVersionsAndFormats() {
        assertRejects("""{"format":"soundgiraffe-playlist","version":3,"name":"Future"}""", "version")
        assertRejects("""{"format":"soundgiraffe-playlist","version":2,"name":"Future"}""", "version")
        assertRejects("""{"format":"soundgiraffe-playlist","version":0}""", "version")
        assertRejects("""{"format":"soundgiraffe-playlist","version":"two"}""", "version")
        assertRejects("""{"format":"soundgiraffe-playlist","name":"Missing version"}""", "version")
        assertRejects("""{"format":"m3u","version":1,"name":"Impostor"}""", "format")
        assertRejects("{not json")
    }
}
