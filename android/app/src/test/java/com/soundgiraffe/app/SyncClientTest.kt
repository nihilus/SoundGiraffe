package com.soundgiraffe.app

import com.soundgiraffe.app.data.NowPlayingState
import com.soundgiraffe.app.data.RadioStation
import com.soundgiraffe.app.data.SyncClient
import com.soundgiraffe.app.data.SyncConfig
import com.sun.net.httpserver.HttpServer
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.After
import org.junit.Before
import org.junit.Test
import java.net.InetSocketAddress
import java.nio.charset.StandardCharsets

class SyncClientTest {
    private data class CapturedRequest(
        val method: String,
        val path: String,
        val authorization: String?,
        val contentType: String?,
        val body: String,
    )

    private lateinit var server: HttpServer
    private val requests = mutableListOf<CapturedRequest>()
    private var responseBody: String = """{"ok":true}"""
    private lateinit var client: SyncClient

    @Before
    fun startServer() {
        requests.clear()
        responseBody = """{"ok":true}"""
        server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/api/v1") { exchange ->
            val body = exchange.requestBody.bufferedReader(StandardCharsets.UTF_8).use { it.readText() }
            synchronized(requests) {
                requests += CapturedRequest(
                    method = exchange.requestMethod,
                    path = exchange.requestURI.toString(),
                    authorization = exchange.requestHeaders.getFirst("Authorization"),
                    contentType = exchange.requestHeaders.getFirst("Content-Type"),
                    body = body,
                )
            }
            val bytes = responseBody.toByteArray(StandardCharsets.UTF_8)
            exchange.responseHeaders.set("Content-Type", "application/json")
            exchange.sendResponseHeaders(200, bytes.size.toLong())
            exchange.responseBody.use { it.write(bytes) }
        }
        server.start()
        client = SyncClient(SyncConfig(host = "127.0.0.1/", port = server.address.port, token = "secret"))
    }

    @After
    fun stopServer() {
        server.stop(0)
    }

    private fun lastRequest(): CapturedRequest = synchronized(requests) { requests.last() }

    @Test
    fun pushRatingSendsBearerAuthAndJsonBody() {
        val response = client.pushRating("track-1", 4)
        assertTrue(response.getBoolean("ok"))
        val request = lastRequest()
        assertEquals("POST", request.method)
        assertEquals("/api/v1/rating", request.path)
        assertEquals("Bearer secret", request.authorization)
        assertEquals("application/json", request.contentType)
        val body = JSONObject(request.body)
        assertEquals("track-1", body.getString("id"))
        assertEquals(4, body.getInt("rating"))
    }

    @Test
    fun pushPlayCountSendsDeltaDefaultingToOne() {
        client.pushPlayCount("track-2")
        val defaultBody = JSONObject(lastRequest().body)
        assertEquals("/api/v1/playcount", lastRequest().path)
        assertEquals("track-2", defaultBody.getString("id"))
        assertEquals(1, defaultBody.getInt("delta"))

        client.pushPlayCount("track-2", 3)
        assertEquals(3, JSONObject(lastRequest().body).getInt("delta"))
    }

    @Test
    fun pushPlaylistSendsNameAndTrackIdArray() {
        client.pushPlaylist("Road Trip", listOf("a", "b", "c"))
        val request = lastRequest()
        assertEquals("POST", request.method)
        assertEquals("/api/v1/playlist", request.path)
        val body = JSONObject(request.body)
        assertEquals("Road Trip", body.getString("name"))
        val ids = body.getJSONArray("track_ids")
        assertEquals(3, ids.length())
        assertEquals("a", ids.getString(0))
        assertEquals("b", ids.getString(1))
        assertEquals("c", ids.getString(2))
    }

    @Test
    fun deletePlaylistUsesDeleteWithQueryString() {
        client.deletePlaylist("pl-7")
        val request = lastRequest()
        assertEquals("DELETE", request.method)
        assertEquals("/api/v1/playlist?id=pl-7", request.path)
        assertEquals("", request.body)
    }

    @Test
    fun pushStationWrapsStationObject() {
        val station = RadioStation(
            id = "s1",
            name = "Jazz FM",
            url = "https://example.com/stream.pls",
            genre = "Jazz",
            country = "SE",
            bitrate = 192,
        )
        client.pushStation(station)
        assertEquals("/api/v1/radio", lastRequest().path)
        val s = JSONObject(lastRequest().body).getJSONObject("station")
        assertEquals("s1", s.getString("id"))
        assertEquals("Jazz FM", s.getString("name"))
        assertEquals("https://example.com/stream.pls", s.getString("url"))
        assertEquals("Jazz", s.getString("genre"))
        assertEquals("SE", s.getString("country"))
    }

    @Test
    fun pushNowPlayingSendsAllStateFields() {
        val state = NowPlayingState(
            trackId = "t9",
            title = "Song",
            artist = "Band",
            album = "Record",
            positionMs = 12_345L,
            durationMs = 240_000L,
            playing = true,
            source = "local",
        )
        client.pushNowPlaying(state)
        val request = lastRequest()
        assertEquals("/api/v1/nowplaying", request.path)
        val body = JSONObject(request.body)
        assertEquals("t9", body.getString("track_id"))
        assertEquals("Song", body.getString("title"))
        assertEquals("Band", body.getString("artist"))
        assertEquals("Record", body.getString("album"))
        assertEquals(12_345L, body.getLong("position_ms"))
        assertEquals(240_000L, body.getLong("duration_ms"))
        assertTrue(body.getBoolean("playing"))
        assertEquals("local", body.getString("source"))
    }

    @Test
    fun pingUsesGetWithoutBody() {
        client.ping()
        val request = lastRequest()
        assertEquals("GET", request.method)
        assertEquals("/api/v1/ping", request.path)
        assertEquals("Bearer secret", request.authorization)
        assertEquals("", request.body)
    }

    @Test
    fun fetchLibraryParsesTracksAndNowPlaying() {
        responseBody = """
            {
              "tracks": [{"id":"t1","title":"Song","artist":"Band","album":"Record",
                "genre":"Rock","year":2001,"duration_ms":180000,"rating":4,
                "play_count":7,"path":"/music/song.mp3"}],
              "playlists": [{"id":"p1","name":"Favs","track_ids":["t1"]}],
              "radio": [{"id":"r1","name":"FM","url":"https://example.com","genre":"Pop",
                "country":"NO","bitrate":128}],
              "radio_favorites": ["r1"],
              "now_playing": {"track_id":"t1","playing":true,"position_ms":5000,"duration_ms":180000}
            }
        """.trimIndent()
        val payload = client.fetchLibrary()
        assertEquals("GET", lastRequest().method)
        assertEquals("/api/v1/library", lastRequest().path)
        assertEquals(1, payload.tracks.size)
        assertEquals("/music/song.mp3", payload.tracks[0].uri)
        assertEquals(7, payload.tracks[0].playCount)
        assertEquals("Favs", payload.playlists[0].name)
        assertEquals(listOf("t1"), payload.playlists[0].trackIds)
        assertEquals(128, payload.radio[0].bitrate)
        assertEquals(listOf("r1"), payload.radioFavorites)
        assertEquals(listOf("r1"), payload.radioFavorites)
        assertEquals("t1", payload.nowPlaying.trackId)
        assertTrue(payload.nowPlaying.playing)
        assertEquals(5_000L, payload.nowPlaying.positionMs)
    }
}
