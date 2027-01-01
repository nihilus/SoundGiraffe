package com.soundgiraffe.app

import com.soundgiraffe.app.data.PodcastClient
import com.soundgiraffe.app.data.PodcastEpisode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PodcastClientTest {
    @Test
    fun parsesFeedWithTwoItems() {
        val xml = """
            <?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Test &amp; Show</title>
                <link>https://example.com/feed</link>
                <description>Channel description</description>
                <item>
                  <title>Episode One</title>
                  <enclosure url="https://cdn.example.com/ep1.mp3" type="audio/mpeg" length="12345"/>
                  <pubDate>Mon, 01 Jan 2024 10:00:00 +0000</pubDate>
                  <description>First episode</description>
                  <itunes:duration>125</itunes:duration>
                </item>
                <item>
                  <title>Episode Two</title>
                  <enclosure url="https://cdn.example.com/ep2.mp3" type="audio/mpeg" length="54321"/>
                  <pubDate>Tue, 02 Jan 2024 11:00:00 +0000</pubDate>
                  <description>Second episode</description>
                  <itunes:duration>01:02:03</itunes:duration>
                </item>
              </channel>
            </rss>
        """.trimIndent()

        val feed = PodcastClient.parseFeed(xml)

        assertEquals("Test & Show", feed.title)
        assertEquals("https://example.com/feed", feed.url)
        assertEquals(2, feed.episodes.size)
        assertEquals(
            PodcastEpisode(
                title = "Episode One",
                url = "https://cdn.example.com/ep1.mp3",
                published = "Mon, 01 Jan 2024 10:00:00 +0000",
                description = "First episode",
                durationMs = 125_000L,
            ),
            feed.episodes[0],
        )
        assertEquals(
            PodcastEpisode(
                title = "Episode Two",
                url = "https://cdn.example.com/ep2.mp3",
                published = "Tue, 02 Jan 2024 11:00:00 +0000",
                description = "Second episode",
                durationMs = 3_723_000L,
            ),
            feed.episodes[1],
        )
    }

    @Test
    fun parsesCdataEntitiesAndEnclosure() {
        val xml = """
            <rss>
              <channel>
                <title><![CDATA[CDATA <Title>]]></title>
                <item>
                  <title><![CDATA[Tom &amp; Jerry <Live>]]></title>
                  <description>Rock &amp; roll &lt;3 &quot;quoted&quot; &apos;single&apos; &#65;</description>
                  <enclosure url="https://cdn.example.com/a.mp3?x=1&amp;y=2" type="audio/mpeg"/>
                  <itunes:duration>1:30</itunes:duration>
                </item>
              </channel>
            </rss>
        """.trimIndent()

        val feed = PodcastClient.parseFeed(xml, "https://fallback.example.com/rss")

        assertEquals("CDATA <Title>", feed.title)
        assertEquals("https://fallback.example.com/rss", feed.url)
        assertEquals(1, feed.episodes.size)
        val episode = feed.episodes[0]
        assertEquals("Tom &amp; Jerry <Live>", episode.title)
        assertEquals("https://cdn.example.com/a.mp3?x=1&y=2", episode.url)
        assertEquals("Rock & roll <3 \"quoted\" 'single' A", episode.description)
        assertEquals(90_000L, episode.durationMs)
    }

    @Test
    fun handlesCommentsSingleQuotedAttributesAndGuidFallback() {
        val xml = """
            <rss>
              <channel>
                <!-- <item><title>Ignored</title></item> -->
                <item>
                  <title>Guid Episode</title>
                  <guid isPermaLink="true">https://example.com/episodes/guid.mp3</guid>
                  <itunes:duration> 2:05 </itunes:duration>
                </item>
                <item>
                  <title>Single Quoted Enclosure</title>
                  <enclosure type='audio/mpeg' url='https://cdn.example.com/single.mp3'/>
                </item>
                <item>
                  <description>No title or url is skipped</description>
                </item>
              </channel>
            </rss>
        """.trimIndent()

        val feed = PodcastClient.parseFeed(xml)

        assertEquals(2, feed.episodes.size)
        assertEquals("Guid Episode", feed.episodes[0].title)
        assertEquals("https://example.com/episodes/guid.mp3", feed.episodes[0].url)
        assertEquals(125_000L, feed.episodes[0].durationMs)
        assertEquals("Single Quoted Enclosure", feed.episodes[1].title)
        assertEquals("https://cdn.example.com/single.mp3", feed.episodes[1].url)
    }

    @Test
    fun parsesDurations() {
        assertEquals(0L, PodcastClient.parseDurationMs(""))
        assertEquals(0L, PodcastClient.parseDurationMs("   "))
        assertEquals(42_000L, PodcastClient.parseDurationMs("42"))
        assertEquals(1_500L, PodcastClient.parseDurationMs("1.5"))
        assertEquals(90_000L, PodcastClient.parseDurationMs("1:30"))
        assertEquals(3_723_000L, PodcastClient.parseDurationMs("01:02:03"))
        assertEquals(3_723_500L, PodcastClient.parseDurationMs("1:02:03.5"))
        assertEquals(0L, PodcastClient.parseDurationMs("not-a-duration"))
        assertEquals(0L, PodcastClient.parseDurationMs("1:2:3:4"))
        assertEquals(0L, PodcastClient.parseDurationMs("-10"))
    }

    @Test
    fun malformedOrEmptyXmlReturnsEmptyFeed() {
        val empty = PodcastClient.parseFeed("")
        assertEquals("", empty.title)
        assertEquals("", empty.url)
        assertTrue(empty.episodes.isEmpty())

        val garbage = PodcastClient.parseFeed("this is not xml at all")
        assertEquals("", garbage.title)
        assertTrue(garbage.episodes.isEmpty())

        val broken = PodcastClient.parseFeed("<rss><channel><title>Unterminated")
        assertEquals("", broken.title)
        assertTrue(broken.episodes.isEmpty())

        val emptyChannel = PodcastClient.parseFeed("<rss><channel></channel></rss>")
        assertEquals("", emptyChannel.title)
        assertTrue(emptyChannel.episodes.isEmpty())

        val unclosedCdata = PodcastClient.parseFeed("<rss><channel><title><![CDATA[oops")
        assertEquals("", unclosedCdata.title)
        assertTrue(unclosedCdata.episodes.isEmpty())
    }

    @Test
    fun xmlUnescapeDecodesNamedAndNumericEntities() {
        assertEquals("&", PodcastClient.xmlUnescape("&amp;"))
        assertEquals("<", PodcastClient.xmlUnescape("&lt;"))
        assertEquals(">", PodcastClient.xmlUnescape("&gt;"))
        assertEquals("\"", PodcastClient.xmlUnescape("&quot;"))
        assertEquals("'", PodcastClient.xmlUnescape("&apos;"))
        assertEquals("\u00A0", PodcastClient.xmlUnescape("&nbsp;"))
        assertEquals("A B C", PodcastClient.xmlUnescape("&#65; &#x42; &#X43;"))
        assertEquals("\uD83D\uDE00", PodcastClient.xmlUnescape("&#x1F600;"))
        assertEquals("Av & Bv", PodcastClient.xmlUnescape("Av &amp; Bv"))
        assertEquals("plain text", PodcastClient.xmlUnescape("plain text"))
    }

    @Test
    fun xmlUnescapeLeavesMalformedEntitiesUnchanged() {
        assertEquals("a & b", PodcastClient.xmlUnescape("a & b"))
        assertEquals("&unknown;", PodcastClient.xmlUnescape("&unknown;"))
        assertEquals("&#xZZ;", PodcastClient.xmlUnescape("&#xZZ;"))
        assertEquals("x&y", PodcastClient.xmlUnescape("x&y"))
        assertEquals("&;", PodcastClient.xmlUnescape("&;"))
    }

    @Test
    fun feedUrlIsUsedWhenChannelLinkMissing() {
        val xml = "<rss><channel><title>Feed</title></channel></rss>"
        val feed = PodcastClient.parseFeed(xml, "https://example.com/feed.xml")
        assertEquals("https://example.com/feed.xml", feed.url)
        assertFalse(feed.title.isEmpty())
    }
}
