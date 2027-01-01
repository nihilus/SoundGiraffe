package com.soundgiraffe.app

import com.soundgiraffe.app.data.PlaylistCodecs
import com.soundgiraffe.app.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaylistCodecsTest {
    private val track = Track(
        id = "t1",
        title = "Rock & Roll",
        artist = "A <B>",
        album = "Album \"X\"",
        genre = "Rock",
        year = 2000,
        durationMs = 185_000L,
        rating = 0,
        playCount = 0,
        uri = "file:///music/a&b.mp3",
        path = "/music/a&b.mp3",
    )

    @Test
    fun exportXspfEscapesXmlMetadata() {
        val xspf = PlaylistCodecs.exportXspf("Mix & <Match>", listOf(track))
        assertTrue(xspf.startsWith("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"))
        assertTrue(xspf.contains("<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">"))
        assertTrue(xspf.contains("<title>Mix &amp; &lt;Match&gt;</title>"))
        assertTrue(xspf.contains("<location>file:///music/a&amp;b.mp3</location>"))
        assertTrue(xspf.contains("<title>Rock &amp; Roll</title>"))
        assertTrue(xspf.contains("<creator>A &lt;B&gt;</creator>"))
        assertTrue(xspf.contains("<album>Album &quot;X&quot;</album>"))
        assertTrue(xspf.contains("<duration>185000</duration>"))
        assertTrue(xspf.trimEnd().endsWith("</playlist>"))
    }

    @Test
    fun exportXspfOmitsEmptyOptionalFields() {
        val sparse = Track("", "Only Title", "", "", "", 0, 0L, 0, 0, "", "/tmp/only.mp3")
        val xspf = PlaylistCodecs.exportXspf("Empty", listOf(sparse))
        assertTrue(xspf.contains("<location>/tmp/only.mp3</location>"))
        assertTrue(xspf.contains("<title>Only Title</title>"))
        assertFalse(xspf.contains("<creator>"))
        assertFalse(xspf.contains("<album>"))
        assertFalse(xspf.contains("<duration>"))
    }

    @Test
    fun xspfRoundTripUnescapesEntities() {
        val xspf = PlaylistCodecs.exportXspf("Mix", listOf(track))
        assertEquals(listOf("file:///music/a&b.mp3"), PlaylistCodecs.parseXspf(xspf))
    }

    @Test
    fun parseXspfHandlesEntitiesCdataCommentsAndNamespaces() {
        val doc = """
            <?xml version="1.0"?>
            <xspf:playlist xmlns:xspf="http://xspf.org/ns/0/">
              <xspf:trackList>
                <!-- <location>ignored.mp3</location> -->
                <xspf:track>
                  <xspf:location> /music/&#38; &#x26; &amp; &apos;t&apos;.mp3 </xspf:location>
                </xspf:track>
                <xspf:track>
                  <xspf:location><![CDATA[/music/<cdata>.mp3]]></xspf:location>
                </xspf:track>
                <xspf:track><xspf:location/></xspf:track>
              </xspf:trackList>
            </xspf:playlist>
        """.trimIndent()
        assertEquals(
            listOf("/music/& & & 't'.mp3", "/music/<cdata>.mp3"),
            PlaylistCodecs.parseXspf(doc),
        )
    }

    @Test
    fun exportPlsWritesHeaderAndNumberedEntries() {
        val pls = PlaylistCodecs.exportPls(listOf(track))
        assertTrue(pls.startsWith("[playlist]\nNumberOfEntries=1\nVersion=2\n"))
        assertTrue(pls.contains("File1=file:///music/a&b.mp3\n"))
        assertTrue(pls.contains("Title1=Rock & Roll\n"))
        assertTrue(pls.contains("Length1=185\n"))
        assertEquals(listOf("file:///music/a&b.mp3"), PlaylistCodecs.parsePls(pls))
    }

    @Test
    fun exportPlsRoundsSecondsAndSanitizesNewlines() {
        val long = track.copy(durationMs = 185_600L, title = "Line1\nLine2", uri = "")
        val silent = track.copy(durationMs = 0L)
        val pls = PlaylistCodecs.exportPls(listOf(long, silent))
        assertTrue(pls.contains("NumberOfEntries=2\n"))
        assertTrue(pls.contains("File1=/music/a&b.mp3\n"))
        assertTrue(pls.contains("Title1=Line1 Line2\n"))
        assertTrue(pls.contains("Length1=186\n"))
        assertTrue(pls.contains("Length2=-1\n"))
        assertEquals(
            listOf("/music/a&b.mp3", "file:///music/a&b.mp3"),
            PlaylistCodecs.parsePls(pls),
        )
    }

    @Test
    fun parsePlsSortsNumericIndicesAndIgnoresNoise() {
        val pls = """
            [playlist]
            NumberOfEntries=3
            ; comment
            # another comment
            File10= /ten.mp3
            Title10=Ten
            File2=/two.mp3
            File1=/one.mp3
            File3=
            NotAFile1=/ignored.mp3
            FileX=/ignored.mp3
        """.trimIndent()
        assertEquals(listOf("/one.mp3", "/two.mp3", "/ten.mp3"), PlaylistCodecs.parsePls(pls))
    }
}
