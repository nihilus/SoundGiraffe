package com.soundgiraffe.app

import com.soundgiraffe.app.data.RadioStation
import com.soundgiraffe.app.data.UsbManifest
import com.soundgiraffe.app.data.UsbPlaylist
import com.soundgiraffe.app.data.UsbSyncManager
import com.soundgiraffe.app.data.UsbTrack
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class UsbSyncManagerTest {
    private fun sampleManifest(): UsbManifest {
        val sgpl = JSONObject()
            .put("format", "sgpl")
            .put("version", 1)
            .put("id", "pl-static")
            .put("name", "Road Trip")
            .put("created_ms", 1000L)
            .put("modified_ms", 2500L)
            .put("entries", org.json.JSONArray())
        return UsbManifest(
            version = UsbSyncManager.VERSION,
            deviceId = "desktop-1",
            createdMs = 1700000000000L,
            revisions = linkedMapOf(
                "library" to 1700000000000L,
                "track:t1" to 1700000000001L,
                "playlist:pl-static" to 2500L,
                "station:s1" to 1700000000002L,
            ),
            tracks = listOf(
                UsbTrack(
                    id = "t1",
                    path = "/music/neon.wav",
                    title = "Neon Sunrise",
                    artist = "Aurora Field",
                    album = "Night Drive",
                    genre = "Synth",
                    year = 2021,
                    durationMs = 245000L,
                    rating = 4,
                    playCount = 7,
                ),
            ),
            playlists = listOf(UsbPlaylist("pl-static", "Road Trip", 2500L, sgpl)),
            stations = listOf(
                RadioStation("s1", "SomaFM", "https://ice1.somafm.com/groovesalad-128-mp3", "Ambient", "US", 128),
            ),
            files = linkedMapOf("t1" to "t1-neon-sunrise.wav"),
        )
    }

    private fun assertRejects(text: String, expected: String) {
        try {
            UsbSyncManager.parseManifest(text)
            fail("Expected parseManifest to reject: $text")
        } catch (e: IllegalArgumentException) {
            assertTrue("Unexpected message: ${e.message}", e.message.orEmpty().contains(expected))
        }
    }

    @Test
    fun manifestSerializationAndParsingRoundTrip() {
        val original = sampleManifest()
        val parsed = UsbSyncManager.parseManifest(UsbSyncManager.serializeManifest(original))

        assertEquals(UsbSyncManager.VERSION, parsed.version)
        assertEquals("desktop-1", parsed.deviceId)
        assertEquals(1700000000000L, parsed.createdMs)
        assertEquals(original.revisions, parsed.revisions)
        assertEquals(original.tracks, parsed.tracks)
        assertEquals(original.files, parsed.files)
        assertEquals(original.stations, parsed.stations)
        assertEquals(1, parsed.playlists.size)
        assertEquals("pl-static", parsed.playlists[0].id)
        assertEquals("Road Trip", parsed.playlists[0].name)
        assertEquals(2500L, parsed.playlists[0].modifiedMs)
        assertEquals("sgpl", parsed.playlists[0].json.optString("format"))
        assertEquals(1, parsed.playlists[0].json.optInt("version"))
    }

    @Test
    fun parseManifestAcceptsEmptyOptionalSections() {
        val parsed = UsbSyncManager.parseManifest("""{"version": 1, "device_id": "phone"}""")
        assertEquals(1, parsed.version)
        assertEquals("phone", parsed.deviceId)
        assertTrue(parsed.tracks.isEmpty())
        assertTrue(parsed.playlists.isEmpty())
        assertTrue(parsed.stations.isEmpty())
        assertTrue(parsed.files.isEmpty())
        assertTrue(parsed.revisions.isEmpty())
    }

    @Test
    fun parseManifestRejectsUnsupportedVersion() {
        val base = sampleManifest()
        for (version in listOf(0, 2, 99)) {
            val obj = JSONObject(UsbSyncManager.serializeManifest(base)).put("version", version)
            assertRejects(obj.toString(), "version")
        }
    }

    @Test
    fun parseManifestRejectsUnsafeAudioPaths() {
        val base = sampleManifest()
        for (bad in listOf(
            "../outside.wav",
            "/etc/passwd",
            "sub/nested.wav",
            "..\\windows.wav",
            ".hidden.wav",
            "a..b.wav",
            "caf\u00e9.wav",
        )) {
            val obj = JSONObject(UsbSyncManager.serializeManifest(base))
            obj.getJSONObject("files").put("t1", bad)
            assertRejects(obj.toString(), "unsafe")
        }
        val badKey = JSONObject(UsbSyncManager.serializeManifest(base))
        badKey.getJSONObject("files").remove("t1")
        badKey.getJSONObject("files").put("../escape", "ok.wav")
        assertRejects(badKey.toString(), "unsafe")
    }

    @Test
    fun parseManifestRejectsUnsafePlaylistIdsAndVersions() {
        val base = sampleManifest()
        for (bad in listOf("../escape", "a/b", ".hidden")) {
            val obj = JSONObject(UsbSyncManager.serializeManifest(base))
            obj.getJSONArray("playlists").getJSONObject(0).put("id", bad)
            assertRejects(obj.toString(), "unsafe")
        }
        val wrongVersion = JSONObject(UsbSyncManager.serializeManifest(base))
        wrongVersion.getJSONArray("playlists").getJSONObject(0).put("version", 2)
        assertRejects(wrongVersion.toString(), "version")
    }

    @Test
    fun safeFileNameSanitizesTraversalSeparatorsAndNonAscii() {
        assertEquals("etc_passwd", UsbSyncManager.safeFileName("../etc/passwd"))
        assertEquals("a_b_c_d", UsbSyncManager.safeFileName("a/b\\c:d"))
        assertEquals("item", UsbSyncManager.safeFileName(""))
        assertEquals("item", UsbSyncManager.safeFileName("___"))
        assertEquals("track-01_Flat", UsbSyncManager.safeFileName("track-01_Flat"))
        val long = UsbSyncManager.safeFileName("x".repeat(300))
        assertEquals(128, long.length)
        val unicode = UsbSyncManager.safeFileName("caf\u00e9/\u00e9toile")
        assertTrue(unicode.all { it.isAscii })
        assertFalse(unicode.contains('/'))
        assertFalse(unicode.contains(".."))
    }

    @Test
    fun safePathPredicatesMatchBundleRules() {
        assertTrue(UsbSyncManager.isSafeSegment("pl-static_01"))
        assertFalse(UsbSyncManager.isSafeSegment("../escape"))
        assertFalse(UsbSyncManager.isSafeSegment(".hidden"))
        assertFalse(UsbSyncManager.isSafeSegment(""))

        assertTrue(UsbSyncManager.isSafeAudioFileName("t1-neon-sunrise.wav"))
        assertTrue(UsbSyncManager.isSafeAudioFileName("A_B-01.FLAC"))
        for (bad in listOf("../a.mp3", "/etc/passwd", "sub/a.mp3", "..\\a.mp3", ".hidden", "a..b.mp3", "")) {
            assertFalse("$bad should be rejected", UsbSyncManager.isSafeAudioFileName(bad))
        }
        assertFalse(UsbSyncManager.isSafeTrackKey("../escape"))
        assertFalse(UsbSyncManager.isSafeTrackKey("a/b"))
        assertTrue(UsbSyncManager.isSafeTrackKey("track:1"))
    }

    private val Char.isAscii: Boolean get() = code in 0..127
}
