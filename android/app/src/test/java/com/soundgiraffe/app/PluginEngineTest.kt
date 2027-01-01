package com.soundgiraffe.app

import com.soundgiraffe.app.data.PluginEngine
import com.soundgiraffe.app.data.PluginManifest
import com.soundgiraffe.app.data.Track
import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class PluginEngineTest {
    @get:Rule
    val temp = TemporaryFolder()

    private fun track(
        id: String,
        title: String = "Title $id",
        artist: String = "Artist $id",
        album: String = "Album",
        genre: String = "Rock",
        year: Int = 2000,
        durationMs: Long = 100_000L,
        rating: Int = 0,
        uri: String = "content://media/$id",
        path: String = "/music/$id.mp3",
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
        uri = uri,
        path = path,
    )

    private val sampleTracks = listOf(
        track(
            id = "t1",
            title = "",
            artist = "",
            album = "Daylight",
            genre = "Ambient",
            year = 2021,
            durationMs = 65_000L,
            rating = 5,
            uri = "content://media/1",
            path = "/music/Aurora - Sun.mp3",
        ),
        track(
            id = "t2",
            title = "Ice",
            artist = "Boreal",
            album = "Winter",
            genre = "Jazz",
            year = 1998,
            durationMs = 30_000L,
            rating = 3,
            uri = "content://media/2",
            path = "/music/Boreal - Ice.mp3",
        ),
        track(
            id = "t3",
            title = "Highway",
            artist = "Boreal",
            album = "Winter",
            genre = "Jazz",
            year = 1998,
            durationMs = 40_000L,
            rating = 4,
            uri = "",
            path = "/music/Boreal - Highway.mp3",
        ),
    )

    @Test
    fun parseManifestHandlesCommentsTrimAndRepeatedKeys() {
        val parsed = PluginEngine.parseManifest(
            "\uFEFF# comment\r\n" +
                "\n" +
                " name = Sample Plugin \r\n" +
                "kind=declarative\n" +
                "action = filter\n" +
                "value = a=b\n" +
                "no separator\n" +
                "name = Overridden\n" +
                "=ignored\n",
        )
        assertEquals("Overridden", parsed["name"])
        assertEquals("declarative", parsed["kind"])
        assertEquals("filter", parsed["action"])
        assertEquals("a=b", parsed["value"])
        assertFalse(parsed.containsKey("no separator"))
        assertFalse(parsed.containsKey(""))
        assertTrue(PluginEngine.parseManifest("").isEmpty())
    }

    @Test
    fun builtinsRunAndProduceOutput() {
        val builtins = PluginEngine.builtins()
        assertEquals(
            listOf(
                "Top Rated Report" to "top-rated",
                "Auto-Tag Preview" to "auto-tag",
                "Library Summary" to "summary",
                "Duplicate Report" to "duplicates",
            ),
            builtins.map { it.name to it.action },
        )
        assertTrue(builtins.all { it.kind == "builtin" && it.enabled })

        val topRated = PluginEngine.run(builtins[0], sampleTracks)
        assertNull(topRated.error)
        assertEquals(
            listOf(
                "Unknown artist - Aurora - Sun (5/5)",
                "Boreal - Highway (4/5)",
            ),
            topRated.lines,
        )

        val autoTag = PluginEngine.run(builtins[1], sampleTracks)
        assertNull(autoTag.error)
        assertEquals(
            listOf(
                "would split 'Aurora - Sun' into artist 'Aurora' / title 'Sun'",
                "1 filenames contain 'Artist - Title'",
            ),
            autoTag.lines,
        )

        val summary = PluginEngine.run(builtins[2], sampleTracks)
        assertNull(summary.error)
        assertEquals(
            "[Library Summary] 3 tracks, 2 artists, 2:15, 2 rated 4+",
            summary.lines.first(),
        )
        assertTrue(summary.lines.contains("Top artist: Boreal (2 tracks)"))
        assertTrue(summary.lines.contains("Top artist: Unknown artist (1 track)"))

        val duplicates = PluginEngine.run(builtins[3], sampleTracks)
        assertNull(duplicates.error)
        assertEquals(listOf("no duplicate groups found"), duplicates.lines)

        val all = PluginEngine.runAll(builtins, sampleTracks)
        assertEquals(builtins.map { it.name }, all.map { it.plugin })
        assertTrue(all.all { it.error == null })
    }

    @Test
    fun filterMatchesMetadataAndPathCaseInsensitively() {
        val filter = PluginManifest("Jazz Filter", "1", "declarative", "filter", "jazz", true)
        val result = PluginEngine.run(filter, sampleTracks)
        assertNull(result.error)
        assertEquals(listOf("[Jazz Filter] 2 of 3 tracks match 'jazz'"), result.lines)

        val pathFilter = filter.copy(name = "Path Filter", value = "AURORA")
        assertEquals(
            listOf("[Path Filter] 1 of 3 tracks match 'AURORA'"),
            PluginEngine.run(pathFilter, sampleTracks).lines,
        )

        val emptyFilter = filter.copy(name = "All Filter", value = "")
        assertEquals(
            listOf("[All Filter] 3 of 3 tracks match ''"),
            PluginEngine.run(emptyFilter, sampleTracks).lines,
        )
    }

    @Test
    fun statsJsonReportsCountsDurationAndRatings() {
        val stats = PluginManifest("Stats", "1", "declarative", "stats-json", "", true)
        val result = PluginEngine.run(stats, sampleTracks)
        assertNull(result.error)
        val json = JSONObject(result.lines.single())
        assertEquals("Stats", json.getString("name"))
        assertEquals(3, json.getInt("tracks"))
        assertEquals(2, json.getInt("artists"))
        assertEquals(2, json.getInt("albums"))
        assertEquals(135_000L, json.getLong("total_duration_ms"))
        assertEquals(2, json.getInt("rated_4_plus"))
    }

    @Test
    fun renamePatternRendersPlaceholdersAndLimitsExamples() {
        val rename = PluginManifest(
            "Rename",
            "1",
            "declarative",
            "rename-pattern",
            "<Artist>/<Album>/<Track> - <Title>",
            true,
        )
        val tracks = listOf(
            track("1", title = "Midnight", artist = "Nova", album = "Nightfall"),
            track("2", title = "Blue/Ice", artist = "A.C.", album = "Winter"),
        ) + (3..6).map { track("$it", title = "Song $it", artist = "Artist", album = "Album") }
        val result = PluginEngine.run(rename, tracks)
        assertNull(result.error)
        assertEquals(5, result.lines.size)
        assertEquals("Nova/Nightfall/ - Midnight", result.lines[0])
        assertEquals("A.C./Winter/ - Blue_Ice", result.lines[1])

        val defaultPattern = rename.copy(value = "")
        assertEquals(
            listOf("Artist/Album/ - Song 3"),
            PluginEngine.run(defaultPattern, listOf(tracks[2])).lines,
        )
    }

    @Test
    fun coverCheckUsesUriPresence() {
        val cover = PluginManifest("Cover Check", "1", "declarative", "cover-check", "", true)
        val result = PluginEngine.run(cover, sampleTracks)
        assertNull(result.error)
        assertEquals(listOf("[Cover Check] 1 of 3 tracks missing cover art"), result.lines)
    }

    @Test
    fun autoTagPreviewsMissingMetadataFromFilename() {
        val tracks = (1..6).map {
            track(
                id = "$it",
                title = "",
                artist = "",
                path = "/music/Artist$it - Song$it.mp3",
                uri = "",
            )
        } + track(
            id = "known",
            title = "Known",
            artist = "Known",
            path = "/music/Known - Known.mp3",
        ) + track(
            id = "nosep",
            title = "",
            artist = "",
            path = "/music/NoSeparator.mp3",
            uri = "",
        )
        val autoTag = PluginManifest("Auto-Tag Preview", "1", "builtin", "auto-tag", "", true)
        val result = PluginEngine.run(autoTag, tracks)
        assertNull(result.error)
        assertEquals(6, result.lines.size)
        assertEquals(
            "would split 'Artist1 - Song1' into artist 'Artist1' / title 'Song1'",
            result.lines.first(),
        )
        assertEquals("6 filenames contain 'Artist - Title'", result.lines.last())
    }

    @Test
    fun duplicatesRenderGroupsAndBoundOutput() {
        val duplicates = PluginManifest("Duplicate Report", "1", "builtin", "duplicates", "", true)
        val result = PluginEngine.run(
            duplicates,
            emptyList(),
            listOf(listOf("a", "b"), listOf("c", "d", "e")),
        )
        assertNull(result.error)
        assertEquals(
            listOf("Group 1: a, b", "Group 2: c, d, e"),
            result.lines,
        )

        assertEquals(
            listOf("no duplicate groups found"),
            PluginEngine.run(duplicates, emptyList()).lines,
        )

        val many = (1..150).map { listOf("x$it", "y$it") }
        val bounded = PluginEngine.run(duplicates, emptyList(), many)
        assertEquals(100, bounded.lines.size)
    }

    @Test
    fun loadManifestsSortsAndDisablesUnsupportedEntries() {
        val dir = temp.newFolder("plugins")
        File(dir, "a-summary.sgplugin").writeText(
            "name=Library Summary\nversion=0.1\nkind=declarative\naction=summary\nvalue=\nenabled=1\n",
        )
        File(dir, "b-disabled.sgplugin").writeText(
            "name=Disabled Filter\nkind=declarative\naction=filter\nvalue=rock\nenabled=false\n",
        )
        File(dir, "c-native.sgplugin").writeText(
            "name=Native Thing\nkind=native\nentry=libx.so\nenabled=true\n",
        )
        File(dir, "d-builtin.sgplugin").writeText(
            "name=Builtin Manifest\nkind=builtin\naction=summary\n",
        )
        File(dir, "notes.txt").writeText("name=Ignored\nkind=declarative\n")

        val loaded = PluginEngine.loadManifests(dir)
        assertEquals(
            listOf("Library Summary", "Disabled Filter", "Native Thing", "Builtin Manifest"),
            loaded.map { it.name },
        )
        assertEquals("0.1", loaded[0].version)
        assertTrue(loaded[0].enabled)
        assertFalse(loaded[1].enabled)
        assertEquals("native", loaded[2].kind)
        assertFalse(loaded[2].enabled)
        assertEquals("builtin", loaded[3].kind)
        assertTrue(loaded[3].enabled)

        val results = PluginEngine.runAll(loaded, sampleTracks)
        assertEquals(listOf("Library Summary", "Builtin Manifest"), results.map { it.plugin })
        assertTrue(results.all { it.error == null })

        val nativeResult = PluginEngine.run(loaded[2], sampleTracks)
        assertNotNull(nativeResult.error)
        assertTrue(nativeResult.error!!.contains("native"))
        assertTrue(nativeResult.lines.isEmpty())
    }

    @Test
    fun disabledPluginsAreSkippedByRunAll() {
        val enabled = PluginManifest("On", "1", "declarative", "summary", "", true)
        val disabled = PluginManifest("Off", "1", "declarative", "summary", "", false)
        val results = PluginEngine.runAll(listOf(enabled, disabled), sampleTracks)
        assertEquals(listOf("On"), results.map { it.plugin })
    }

    @Test
    fun malformedManifestsAndUnknownActionsAreSafe() {
        val dir = temp.newFolder("malformed")
        File(dir, "a-broken.sgplugin").writeText(
            "garbage without separator\n=missing key\nname=\n",
        )
        File(dir, "b-empty.sgplugin").writeText("")
        File(dir, "c-unknown.sgplugin").writeText(
            "name=Mystery\nkind=other\naction=summary\n",
        )

        val loaded = PluginEngine.loadManifests(dir)
        assertEquals(3, loaded.size)
        assertEquals("unnamed", loaded[0].name)
        assertEquals("unnamed", loaded[1].name)
        assertEquals("other", loaded[2].kind)
        assertTrue(loaded.all { !it.enabled })
        for (manifest in loaded) {
            val result = PluginEngine.run(manifest, emptyList())
            assertNotNull(result.error)
            assertTrue(result.lines.isEmpty())
        }

        val badAction = PluginManifest("Bad", "1", "declarative", "explode", "", true)
        val badResult = PluginEngine.run(badAction, sampleTracks)
        assertNotNull(badResult.error)
        assertTrue(badResult.error!!.contains("unknown declarative action 'explode'"))
        assertTrue(badResult.lines.isEmpty())

        assertTrue(PluginEngine.loadManifests(File(dir, "missing")).isEmpty())
    }
}
