package com.soundgiraffe.app

import com.soundgiraffe.app.data.PeerRangeResult
import com.soundgiraffe.app.data.PeerWifiSync
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.nio.file.Files

class PeerWifiSyncTest {
    @get:Rule
    val temp = TemporaryFolder()

    @Test
    fun parsesDiscoveryReplyWithoutToken() {
        val reply = JSONObject()
            .put("app", "SoundGiraffe")
            .put("device", "Pixel 9")
            .put("port", PeerWifiSync.PEER_PORT)
            .put("api_version", PeerWifiSync.API_VERSION)
            .toString()
        val peer = PeerWifiSync.parseDiscoveryReply(reply, "192.168.1.25")
        assertEquals("Pixel 9", peer?.device)
        assertEquals("192.168.1.25", peer?.host)
        assertEquals(4785, peer?.port)
    }

    @Test
    fun usesSenderHostWhenReplyOmitsHost() {
        val reply = """{"app":"SoundGiraffe","device":"Desktop","port":4785,"api_version":1}"""
        val peer = PeerWifiSync.parseDiscoveryReply(reply, "10.0.0.7")
        assertEquals("10.0.0.7", peer?.host)
        assertEquals("Desktop", peer?.device)
    }

    @Test
    fun rejectsInvalidDiscoveryReplies() {
        assertNull(PeerWifiSync.parseDiscoveryReply("""{"app":"Other","port":4785,"api_version":1}""", "10.0.0.1"))
        assertNull(PeerWifiSync.parseDiscoveryReply("""{"app":"SoundGiraffe","port":4785,"api_version":2}""", "10.0.0.1"))
        assertNull(PeerWifiSync.parseDiscoveryReply("""{"app":"SoundGiraffe","port":0,"api_version":1}""", "10.0.0.1"))
        assertNull(PeerWifiSync.parseDiscoveryReply("""{"app":"SoundGiraffe","port":70000,"api_version":1}""", "10.0.0.1"))
        assertNull(PeerWifiSync.parseDiscoveryReply("""{"app":"SoundGiraffe","api_version":1}""", null))
        assertNull(PeerWifiSync.parseDiscoveryReply("not json", "10.0.0.1"))
        val oversize = """{"app":"SoundGiraffe","device":"${"x".repeat(PeerWifiSync.MAX_DISCOVERY_DATAGRAM)}","port":4785,"api_version":1}"""
        assertNull(PeerWifiSync.parseDiscoveryReply(oversize, "10.0.0.1"))
    }

    @Test
    fun parsesHttpRequestLines() {
        val line = PeerWifiSync.parseRequestLine("GET /api/v1/sync/state HTTP/1.1\r\n")
        assertEquals("GET", line?.method)
        assertEquals("/api/v1/sync/state", line?.target)
        assertEquals("HTTP/1.1", line?.version)
        assertEquals("POST", PeerWifiSync.parseRequestLine("POST /api/v1/sync/delta HTTP/1.1")?.method)
        assertEquals("HTTP/1.0", PeerWifiSync.parseRequestLine("GET /api/v1/ping HTTP/1.0")?.version)
    }

    @Test
    fun rejectsMalformedRequestLines() {
        assertNull(PeerWifiSync.parseRequestLine(""))
        assertNull(PeerWifiSync.parseRequestLine("GET /api/v1/ping"))
        assertNull(PeerWifiSync.parseRequestLine("GET /api/v1/ping HTTP/2.0"))
        assertNull(PeerWifiSync.parseRequestLine("get /api/v1/ping HTTP/1.1"))
        assertNull(PeerWifiSync.parseRequestLine("GET api/v1/ping HTTP/1.1"))
        assertNull(PeerWifiSync.parseRequestLine("GET /api/v1/ping HTTP/1.1 extra"))
    }

    @Test
    fun splitsRequestPathAndQuery() {
        assertEquals("/api/v1/ping", PeerWifiSync.requestPath("/api/v1/ping"))
        assertEquals("/api/v1/playlist", PeerWifiSync.requestPath("/api/v1/playlist?id=pl-1"))
        assertEquals("id=pl-1", PeerWifiSync.requestQuery("/api/v1/playlist?id=pl-1"))
        assertEquals("", PeerWifiSync.requestQuery("/api/v1/ping"))
    }

    @Test
    fun parsesByteRanges() {
        val exact = PeerWifiSync.parseRange("bytes=10-25", 512L)
        assertTrue(exact is PeerRangeResult.Partial)
        assertEquals(10L, (exact as PeerRangeResult.Partial).start)
        assertEquals(25L, exact.end)

        val openEnd = PeerWifiSync.parseRange("bytes=500-", 512L)
        assertEquals(PeerRangeResult.Partial(500L, 511L), openEnd)

        val suffix = PeerWifiSync.parseRange("bytes=-10", 512L)
        assertEquals(PeerRangeResult.Partial(502L, 511L), suffix)

        val clamped = PeerWifiSync.parseRange("bytes=0-9999", 512L)
        assertEquals(PeerRangeResult.Partial(0L, 511L), clamped)

        val suffixLargerThanFile = PeerWifiSync.parseRange("bytes=-9999", 512L)
        assertEquals(PeerRangeResult.Partial(0L, 511L), suffixLargerThanFile)
    }

    @Test
    fun rejectsInvalidAndUnsatisfiableRanges() {
        assertEquals(PeerRangeResult.BadRequest, PeerWifiSync.parseRange("items=0-10", 512L))
        assertEquals(PeerRangeResult.BadRequest, PeerWifiSync.parseRange("bytes=0-10,20-30", 512L))
        assertEquals(PeerRangeResult.BadRequest, PeerWifiSync.parseRange("bytes=abc-10", 512L))
        assertEquals(PeerRangeResult.BadRequest, PeerWifiSync.parseRange("bytes=-0", 512L))
        assertEquals(PeerRangeResult.NotSatisfiable, PeerWifiSync.parseRange("bytes=512-600", 512L))
        assertEquals(PeerRangeResult.NotSatisfiable, PeerWifiSync.parseRange("bytes=30-10", 512L))
        assertEquals(PeerRangeResult.NotSatisfiable, PeerWifiSync.parseRange("bytes=0-10", 0L))
    }

    @Test
    fun checksSafeTrackIdsAndExtensions() {
        assertTrue(PeerWifiSync.isSafeTrackId("0123456789abcdef"))
        assertTrue(PeerWifiSync.isSafeTrackId("pl-Road_Trip-1"))
        assertFalse(PeerWifiSync.isSafeTrackId(""))
        assertFalse(PeerWifiSync.isSafeTrackId("../etc/passwd"))
        assertFalse(PeerWifiSync.isSafeTrackId("a/b"))
        assertFalse(PeerWifiSync.isSafeTrackId("a%2Fb"))
        assertFalse(PeerWifiSync.isSafeTrackId("a".repeat(129)))
        assertTrue(PeerWifiSync.isSafeExtension("mp3"))
        assertTrue(PeerWifiSync.isSafeExtension("FLAC"))
        assertFalse(PeerWifiSync.isSafeExtension(""))
        assertFalse(PeerWifiSync.isSafeExtension(".mp3"))
        assertFalse(PeerWifiSync.isSafeExtension("123456789"))
    }

    @Test
    fun confinesPathsToBaseDirectory() {
        val root = temp.newFolder("peer-music")
        val inside = File(root, "0123456789abcdef.mp3")
        assertTrue(PeerWifiSync.isSafePath(inside.absolutePath, root))
        assertEquals(inside.absolutePath, PeerWifiSync.safeTrackFile(root, "0123456789abcdef", "mp3")?.absolutePath)
        assertFalse(PeerWifiSync.isSafePath(File(root, "../escape.mp3").absolutePath, root))
        assertFalse(PeerWifiSync.isSafePath("/tmp/opencode/other.mp3", root))
        assertNull(PeerWifiSync.safeTrackFile(root, "../escape", "mp3"))
        assertNull(PeerWifiSync.safeTrackFile(root, "abc", "../mp3"))
    }

    @Test
    fun rejectsSymlinkEscapingBaseDirectory() {
        val root = temp.newFolder("peer-links")
        val outside = temp.newFile("outside.mp3")
        val link = File(root, "linked.mp3")
        Files.createSymbolicLink(link.toPath(), outside.toPath())
        assertFalse(PeerWifiSync.isSafePath(link.absolutePath, root))
    }

    @Test
    fun comparesLastWriteWinsTimestamps() {
        assertTrue(PeerWifiSync.shouldApplyTimestamp(2000L, 1000L))
        assertTrue(PeerWifiSync.shouldApplyTimestamp(1000L, 1000L))
        assertFalse(PeerWifiSync.shouldApplyTimestamp(999L, 1000L))
        assertFalse(PeerWifiSync.shouldApplyTimestamp(0L, 0L))
        assertFalse(PeerWifiSync.shouldApplyTimestamp(0L, 1000L))
        assertTrue(PeerWifiSync.shouldApplyTimestamp(1L, 0L))
    }

    @Test
    fun comparesTokensInConstantTimeAndDecodesMetadataHeaders() {
        assertTrue(PeerWifiSync.constantTimeEquals("secret", "secret"))
        assertFalse(PeerWifiSync.constantTimeEquals("secret", "secreu"))
        assertFalse(PeerWifiSync.constantTimeEquals("secret", "secret!"))
        assertNotNull(PeerWifiSync.constantTimeEquals("", ""))
        assertEquals("Aurora Field", PeerWifiSync.decodeHeaderValue("Aurora%20Field"))
        assertEquals("Café + Bar", PeerWifiSync.decodeHeaderValue("Caf%C3%A9%20%2B%20Bar"))
        assertEquals("Caf%C3%A9%20%2B%20Bar", PeerWifiSync.encodeHeaderValue("Café + Bar"))
    }
}
