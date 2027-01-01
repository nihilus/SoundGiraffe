package com.soundgiraffe.app

import com.soundgiraffe.app.data.BluetoothPeerSync
import com.soundgiraffe.app.data.PEER_PROTOCOL_VERSION
import com.soundgiraffe.app.data.PeerMessage
import com.soundgiraffe.app.data.PeerMessageType
import com.soundgiraffe.app.data.Playlist
import com.soundgiraffe.app.data.SgplCodec
import com.soundgiraffe.app.data.Track
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.nio.charset.StandardCharsets
import java.util.Base64

class BluetoothPeerSyncTest {
    @get:Rule
    val temp = TemporaryFolder()

    private fun playlistJson(
        id: String,
        name: String,
        modifiedMs: Long,
        trackId: String = "track-1",
        version: Int = SgplCodec.VERSION,
    ): String {
        val track = Track(
            id = trackId,
            title = "Neon Sunrise",
            artist = "Aurora Field",
            album = "Night Drive",
            genre = "Synth",
            year = 2021,
            durationMs = 245_000L,
            rating = 4,
            playCount = 3,
            uri = "/music/$trackId.mp3",
            path = "/music/$trackId.mp3",
        )
        val sgpl = SgplCodec.fromTracks(name, listOf(track))
        return JSONObject(SgplCodec.toJson(sgpl))
            .put("id", id)
            .put("modified_ms", modifiedMs)
            .put("version", version)
            .toString()
    }

    private fun chunkLine(
        trackId: String,
        index: Int,
        total: Int,
        data: ByteArray,
        filename: String = "neon.mp3",
        bytes: Long = data.size.toLong(),
        device: String = "phone-a",
    ): String = BluetoothPeerSync.encode(
        PeerMessage(
            PeerMessageType.CHUNK,
            device,
            JSONObject()
                .put("track_id", trackId)
                .put("index", index)
                .put("total", total)
                .put("bytes", bytes)
                .put("filename", filename)
                .put("data", Base64.getEncoder().encodeToString(data)),
        ),
    )

    private fun assertRejects(line: String) {
        try {
            BluetoothPeerSync.decode(line)
            fail("Expected decode to reject: ${line.take(160)}")
        } catch (_: IllegalArgumentException) {
        }
    }

    @Test
    fun encodeDecodeRoundTripForEveryMessageType() {
        val hello = PeerMessage(
            PeerMessageType.HELLO,
            "Phone A",
            JSONObject().put("device_name", "Phone A").put("library_count", 42).put("playlist_count", 3),
        )
        val playlist = PeerMessage(
            PeerMessageType.PLAYLIST,
            "Phone A",
            JSONObject().put("json", playlistJson("pl-1", "Road Trip", 1700L)),
        )
        val track = PeerMessage(
            PeerMessageType.TRACK,
            "Phone A",
            JSONObject()
                .put("id", "track-1")
                .put("title", "Neon Sunrise")
                .put("artist", "Aurora Field")
                .put("album", "Night Drive")
                .put("genre", "Synth")
                .put("year", 2021)
                .put("duration_ms", 245_000L)
                .put("rating", 4)
                .put("play_count", 7)
                .put("filename", "neon.mp3"),
        )
        val chunk = PeerMessage(
            PeerMessageType.CHUNK,
            "Phone A",
            JSONObject()
                .put("track_id", "track-1")
                .put("index", 0)
                .put("total", 1)
                .put("bytes", 3)
                .put("filename", "neon.mp3")
                .put("data", Base64.getEncoder().encodeToString("abc".toByteArray(StandardCharsets.UTF_8))),
        )
        val done = PeerMessage(
            PeerMessageType.DONE,
            "Phone A",
            JSONObject().put("phase", "complete").put("playlists", 2).put("tracks", 5).put("files", 1).put("bytes", 4096L),
        )
        val error = PeerMessage(
            PeerMessageType.ERROR,
            "Phone A",
            JSONObject().put("message", "Transfer cap exceeded"),
        )

        for (original in listOf(hello, playlist, track, chunk, done, error)) {
            val line = BluetoothPeerSync.encode(original)
            assertFalse(line.contains('\n'))
            assertFalse(line.contains('\r'))
            assertTrue(line.toByteArray(StandardCharsets.UTF_8).size <= BluetoothPeerSync.MAX_LINE_BYTES)
            val decoded = BluetoothPeerSync.decode(line)
            assertEquals(PEER_PROTOCOL_VERSION, decoded.version)
            assertEquals(original.type, decoded.type)
            assertEquals(original.device, decoded.device)
            assertEquals(original.payload.toString(), decoded.payload.toString())
        }

        val decodedPlaylist = BluetoothPeerSync.decode(BluetoothPeerSync.encode(playlist))
        assertEquals("pl-1", BluetoothPeerSync.parsePlaylistRevision(decodedPlaylist.payload.getString("json"))?.first)
    }

    @Test
    fun decodeRejectsMalformedAndOversizedLines() {
        assertRejects("")
        assertRejects("   ")
        assertRejects("not json")
        assertRejects("[1, 2, 3]")
        assertRejects("""{"type":"HELLO","device":"a","payload":{}}""")
        assertRejects("""{"v":2,"type":"HELLO","device":"a","payload":{}}""")
        assertRejects("""{"v":"1","type":"HELLO","device":"a","payload":{}}""")
        assertRejects("""{"v":1,"device":"a","payload":{}}""")
        assertRejects("""{"v":1,"type":"BOGUS","device":"a","payload":{}}""")
        assertRejects("""{"v":1,"type":"HELLO","payload":{}}""")
        assertRejects("""{"v":1,"type":"HELLO","device":7,"payload":{}}""")
        assertRejects("""{"v":1,"type":"HELLO","device":"a","payload":[]}""")
        assertRejects("""{"v":1,"type":"HELLO","device":"a","payload":{"device_name":"a","library_count":"3","playlist_count":1}}""")
        assertRejects("""{"v":1,"type":"HELLO","device":"a","payload":{"device_name":"a","library_count":-1,"playlist_count":1}}""")
        assertRejects("""{"v":1,"type":"ERROR","device":"a","payload":{}}""")
        assertRejects("""{"v":1,"type":"TRACK","device":"a","payload":{"id":"t1"}}""")
        assertRejects("""{"v":1,"type":"PLAYLIST","device":"a","payload":{"json":"{}"}}""")
        assertRejects("""{"v":1,"type":"CHUNK","device":"a","payload":{"track_id":"t1","index":0,"total":1,"bytes":1,"data":"!!!"}}""")
        assertRejects("""{"v":1,"type":"CHUNK","device":"a","payload":{"track_id":"t1","index":0,"total":1,"bytes":2,"data":"YQ=="}}""")
        assertRejects("""{"v":1,"type":"CHUNK","device":"a","payload":{"track_id":"t1","index":2,"total":2,"bytes":0,"data":""}}""")
        assertRejects("""{"v":1,"type":"HELLO","device":"a","payload":{"device_name":"a","library_count":0,"playlist_count":0}}""" + "\n" + """{"v":1}""")
        assertRejects("x".repeat(BluetoothPeerSync.MAX_LINE_BYTES + 1))

        val hugeLine = """{"v":1,"type":"PLAYLIST","device":"phone","payload":{"json":"""" +
            "x".repeat(BluetoothPeerSync.MAX_LINE_BYTES) + """"}}"""
        assertRejects(hugeLine)

        try {
            BluetoothPeerSync.encode(
                PeerMessage(
                    PeerMessageType.PLAYLIST,
                    "phone",
                    JSONObject().put("json", "x".repeat(BluetoothPeerSync.MAX_LINE_BYTES)),
                ),
            )
            fail("Expected encode to reject an oversized payload")
        } catch (_: IllegalArgumentException) {
        }
    }

    @Test
    fun chunkFileAndWriteChunkAssembleInOrder() {
        val source = temp.newFile("neon.mp3")
        val bytes = ByteArray(40_000) { (it * 31 + 7).toByte() }
        source.writeBytes(bytes)

        val lines = BluetoothPeerSync.chunkFile(source, "track-7", 16_384)
        assertEquals(3, lines.size)
        var total = 0L
        for ((index, line) in lines.withIndex()) {
            val msg = BluetoothPeerSync.decode(line)
            assertEquals(PeerMessageType.CHUNK, msg.type)
            assertEquals("track-7", msg.payload.getString("track_id"))
            assertEquals(index, msg.payload.getInt("index"))
            assertEquals(3, msg.payload.getInt("total"))
            assertEquals("neon.mp3", msg.payload.getString("filename"))
            total += msg.payload.getLong("bytes")
        }
        assertEquals(bytes.size.toLong(), total)

        val dest = temp.newFolder("received")
        val first = BluetoothPeerSync.writeChunk(dest, lines[0])
        assertFalse(first.complete)
        assertEquals(1, first.receivedChunks)
        assertEquals(3, first.totalChunks)
        assertNull(first.file)
        val second = BluetoothPeerSync.writeChunk(dest, lines[1])
        assertFalse(second.complete)
        assertEquals(2, second.receivedChunks)
        val last = BluetoothPeerSync.writeChunk(dest, lines[2])
        assertTrue(last.complete)
        assertEquals(3, last.receivedChunks)
        assertEquals(bytes.size.toLong(), last.totalBytes)
        assertNotNull(last.file)
        assertEquals("neon.mp3", last.file!!.name)
        assertTrue(last.file!!.readBytes().contentEquals(bytes))
        assertFalse(File(dest, ".track-7.parts").exists())
    }

    @Test
    fun writeChunkHandlesOutOfOrderAndDuplicateChunks() {
        val source = temp.newFile("song.wav")
        val bytes = ByteArray(35_000) { (it xor 0x5a).toByte() }
        source.writeBytes(bytes)
        val lines = BluetoothPeerSync.chunkFile(source, "track-9", 16_384)
        assertEquals(3, lines.size)

        val dest = temp.newFolder("out-of-order")
        val outOfOrder = listOf(lines[2], lines[0], lines[1], lines[1])
        val statuses = outOfOrder.map { BluetoothPeerSync.writeChunk(dest, it) }
        assertFalse(statuses[0].complete)
        assertFalse(statuses[1].complete)
        assertTrue(statuses[2].complete)
        assertEquals(3, statuses[2].receivedChunks)
        assertEquals(bytes.size.toLong(), statuses[2].totalBytes)
        assertTrue(statuses[3].complete)
        assertEquals(0L, statuses[3].bytesAdded)
        assertTrue(statuses[3].file!!.readBytes().contentEquals(bytes))
    }

    @Test
    fun writeChunkRejectsPathTraversal() {
        val dest = temp.newFolder("safe")
        val outside = temp.newFolder("outside")
        val data = "abc".toByteArray(StandardCharsets.UTF_8)

        for (badId in listOf("../escape", "a/b", "..", ".hidden", "a\\b", "", "a..b")) {
            try {
                BluetoothPeerSync.writeChunk(dest, chunkLine(badId, 0, 1, data))
                fail("Expected unsafe track_id to be rejected: $badId")
            } catch (_: IllegalArgumentException) {
            }
        }
        for (badName in listOf("../escape.mp3", "/etc/passwd", "sub/evil.mp3", "..\\evil.mp3", ".hidden.mp3")) {
            try {
                BluetoothPeerSync.writeChunk(dest, chunkLine("track-1", 0, 1, data, filename = badName))
                fail("Expected unsafe filename to be rejected: $badName")
            } catch (_: IllegalArgumentException) {
            }
        }
        assertEquals(0, outside.listFiles()?.size ?: 0)
        assertFalse(File(dest.parentFile, "escape.mp3").exists())
        assertTrue(BluetoothPeerSync.isSafeTrackId("track-1"))
        assertFalse(BluetoothPeerSync.isSafeAudioFileName("../evil.mp3"))
        assertEquals("Neon_Sunrise.mp3", BluetoothPeerSync.sanitizeAudioFileName("Neon Sunrise.mp3"))
    }

    @Test
    fun playlistLwwMergeAcceptsNewerAndRejectsStale() {
        val older = playlistJson("pl-1", "Road Trip", 1000L, "t1")
        val newer = playlistJson("pl-1", "Road Trip Deluxe", 2000L, "t2")
        assertEquals("pl-1" to 1000L, BluetoothPeerSync.parsePlaylistRevision(older))

        val local = listOf(Playlist("pl-1", "Road Trip", listOf("t1")))

        val accepted = BluetoothPeerSync.mergePlaylistState(newer, local, mapOf("pl-1" to 1000L))
        assertTrue(accepted.accepted)
        assertEquals(2000L, accepted.modifiedMs)
        assertEquals(1000L, accepted.storedModifiedMs)
        assertEquals(1, accepted.playlists.size)
        assertEquals("Road Trip Deluxe", accepted.playlists[0].name)
        assertEquals(listOf("t2"), accepted.playlists[0].trackIds)

        val rejectedStale = BluetoothPeerSync.mergePlaylistState(older, local, mapOf("pl-1" to 2000L))
        assertFalse(rejectedStale.accepted)
        assertEquals(local, rejectedStale.playlists)

        val rejectedEqual = BluetoothPeerSync.mergePlaylistState(older, local, mapOf("pl-1" to 1000L))
        assertFalse(rejectedEqual.accepted)

        val added = BluetoothPeerSync.mergePlaylistState(
            playlistJson("pl-2", "Workout", 1500L, "t3"),
            local,
            emptyMap(),
        )
        assertTrue(added.accepted)
        assertEquals(2, added.playlists.size)
        assertEquals("pl-2", added.playlists[1].id)

        try {
            BluetoothPeerSync.mergePlaylistState(playlistJson("pl-3", "Bad", 3000L, version = 99), local, emptyMap())
            fail("Expected unsupported .sgpl version to be rejected")
        } catch (_: IllegalArgumentException) {
        }
    }
}
