package com.soundgiraffe.app

import com.soundgiraffe.app.data.LastFmClient
import com.soundgiraffe.app.data.LastFmConfig
import com.soundgiraffe.app.data.LastFmStore
import com.soundgiraffe.app.data.ScrobbleEntry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.IOException

class LastFmClientTest {
    @Test
    fun apiSignatureMatchesKnownMd5Vectors() {
        val cher = linkedMapOf(
            "method" to "track.love",
            "api_key" to "abc",
            "track" to "Believe",
            "artist" to "Cher",
        )
        assertEquals("8f09cfa7f1dbc2c558efb1d1c913e65d", LastFmClient.apiSignature(cher, "secret"))
        assertEquals("399fc7a4706dcccf2b6e39311baa5204", LastFmClient.apiSignature(cher, "s3cr3t"))

        val mastodon = mapOf(
            "track" to "Blood and Thunder",
            "method" to "track.updateNowPlaying",
            "artist" to "Mastodon",
            "album" to "Leviathan",
        )
        assertEquals("dd11940dd105ac856344766c3e6412d9", LastFmClient.apiSignature(mastodon, "s3cr3t"))

        assertEquals(
            "d41d8cd98f00b204e9800998ecf8427e",
            LastFmClient.apiSignature(emptyMap(), ""),
        )
    }

    @Test
    fun shouldScrobbleEnforcesLastFmRules() {
        assertFalse(LastFmClient.shouldScrobble(0, 0))
        assertFalse(LastFmClient.shouldScrobble(30_000, 29_999))
        assertFalse(LastFmClient.shouldScrobble(240_000, 29_000))
        assertFalse(LastFmClient.shouldScrobble(14_999, 30_000))
        assertTrue(LastFmClient.shouldScrobble(15_000, 30_000))
        assertFalse(LastFmClient.shouldScrobble(15_000, 30_001))
        assertTrue(LastFmClient.shouldScrobble(15_001, 30_001))
        assertFalse(LastFmClient.shouldScrobble(239_999, 600_000))
        assertTrue(LastFmClient.shouldScrobble(240_000, 600_000))
        assertFalse(LastFmClient.shouldScrobble(0, 600_000))
        assertFalse(LastFmClient.shouldScrobble(-1, 60_000))
        assertTrue(LastFmClient.shouldScrobble(Long.MAX_VALUE, Long.MAX_VALUE))
        assertTrue(LastFmStore.shouldScrobble(240_000, 600_000))
        assertFalse(LastFmStore.shouldScrobble(0, 600_000))
    }

    @Test
    fun formEncodeIsOrderedAndEscaped() {
        val params = linkedMapOf(
            "track" to "Café & Bar",
            "artist" to "AC/DC",
            "method" to "track.love",
        )
        assertEquals(
            "artist=AC%2FDC&method=track.love&track=Caf%C3%A9+%26+Bar",
            LastFmClient.formEncode(params),
        )
        assertEquals("", LastFmClient.formEncode(emptyMap()))
        assertEquals("Caf%C3%A9+%26+Bar", LastFmClient.urlEncode("Café & Bar"))
        assertEquals("AC%2FDC", LastFmClient.urlEncode("AC/DC"))
    }

    @Test
    fun redactRemovesSecretAndSessionKey() {
        val config = LastFmConfig(
            apiKey = "key-123",
            apiSecret = "super secret",
            sessionKey = "sk-456",
            username = "listener",
            enabled = true,
        )
        val raw = "HTTP 500 api_secret=super secret sk=sk-456 encoded=super+secret"
        val safe = LastFmClient.redact(raw, config)
        assertFalse(safe.contains("super secret"))
        assertFalse(safe.contains("sk-456"))
        assertFalse(safe.contains("super+secret"))
        assertTrue(safe.contains("[redacted]"))
        assertEquals("no secrets here", LastFmClient.redact("no secrets here", "", ""))
    }

    @Test
    fun requestGuardsRejectMissingCredentialsAndMetadataWithoutNetwork() {
        val defaultConfig = LastFmConfig()
        try {
            LastFmClient.signedRequest("track.love", emptyMap(), defaultConfig)
            fail("expected IOException for missing API key and secret")
        } catch (e: IOException) {
            assertTrue(e.message.orEmpty().contains("required"))
        }
        try {
            LastFmClient.loveTrack("  ", "Title", defaultConfig)
            fail("expected IOException for missing artist")
        } catch (e: IOException) {
            assertTrue(e.message.orEmpty().contains("required"))
        }
        try {
            LastFmClient.authGetSession("token", defaultConfig)
            fail("expected IOException for missing API key and secret")
        } catch (e: IOException) {
            assertTrue(e.message.orEmpty().contains("required"))
        }
        try {
            LastFmClient.authGetSession("", LastFmConfig(apiKey = "k", apiSecret = "s"))
            fail("expected IOException for missing auth token")
        } catch (e: IOException) {
            assertTrue(e.message.orEmpty().contains("token"))
        }
        try {
            LastFmClient.trackInfo("Artist", "Title", "")
            fail("expected IOException for missing API key")
        } catch (e: IOException) {
            assertTrue(e.message.orEmpty().contains("API key"))
        }
        try {
            LastFmClient.similarTracks("Artist", " ", "api-key")
            fail("expected IOException for missing title")
        } catch (e: IOException) {
            assertTrue(e.message.orEmpty().contains("required"))
        }
    }

    @Test
    fun pendingScrobbleEncodingRoundTripsAndCapsFifo() {
        val entry = ScrobbleEntry(
            artist = "Artist",
            title = "Title",
            album = "Album",
            timestampSec = 1_700_000_000L,
            durationSec = 215L,
        )
        assertEquals(listOf(entry), LastFmStore.decodePending(LastFmStore.encodePending(listOf(entry))))
        assertTrue(LastFmStore.decodePending(null).isEmpty())
        assertTrue(LastFmStore.decodePending("").isEmpty())
        assertTrue(LastFmStore.decodePending("{not json").isEmpty())

        val many = (1..120).map { index ->
            ScrobbleEntry("artist-$index", "title-$index", "album-$index", index.toLong(), 200L)
        }
        val capped = LastFmStore.capPending(many)
        assertEquals(100, capped.size)
        assertEquals("artist-21", capped.first().artist)
        assertEquals("artist-120", capped.last().artist)
    }
}
