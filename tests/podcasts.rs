mod common;

use common::Sandbox;
use soundgiraffe::paths;
use soundgiraffe::podcasts::{self, Episode, Feed};

const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Signal &amp; Noise</title>
    <link>https://example.org/podcast</link>
    <description><!-- ignored comment --><![CDATA[A <b>show</b> about &amp; sound]]></description>
    <item>
      <title><![CDATA[Episode 1: Rock & Roll]]></title>
      <enclosure url="https://cdn.example.org/ep1.mp3?a=1&amp;b=2" type="audio/mpeg" />
      <pubDate>Mon, 01 Jan 2024 12:00:00 GMT</pubDate>
      <description><![CDATA[Notes &amp; <em>links</em>]]></description>
      <itunes:duration>01:02:03</itunes:duration>
    </item>
    <item>
      <title>Episode 2: 99&#x25; Pure</title>
      <enclosure url='https://cdn.example.org/ep2.mp3' length="123" />
      <pubDate>Tue, 02 Jan 2024 12:00:00 GMT</pubDate>
      <description>Second &quot;show&quot; &apos;notes&apos;</description>
      <itunes:duration>720</itunes:duration>
    </item>
  </channel>
</rss>
"#;

#[test]
fn parse_feed_reads_items_cdata_and_entities() {
    let feed = podcasts::parse_feed(RSS).unwrap();
    assert_eq!(feed.title, "Signal & Noise");
    assert_eq!(feed.url, "https://example.org/podcast");
    assert_eq!(feed.episodes.len(), 2);

    assert_eq!(
        feed.episodes[0],
        Episode {
            title: "Episode 1: Rock & Roll".into(),
            url: "https://cdn.example.org/ep1.mp3?a=1&b=2".into(),
            published: "Mon, 01 Jan 2024 12:00:00 GMT".into(),
            description: "Notes & <em>links</em>".into(),
            duration_ms: 3_723_000,
        }
    );
    assert_eq!(feed.episodes[1].title, "Episode 2: 99% Pure");
    assert_eq!(feed.episodes[1].url, "https://cdn.example.org/ep2.mp3");
    assert_eq!(feed.episodes[1].description, "Second \"show\" 'notes'");
    assert_eq!(feed.episodes[1].duration_ms, 720_000);
}

#[test]
fn parse_feed_handles_malformed_and_minimal_documents() {
    let empty = podcasts::parse_feed("").unwrap();
    assert_eq!(empty, Feed::default());

    let minimal = podcasts::parse_feed(
        "<rss><channel><item><title>Only title</title></item></channel></rss>",
    )
    .unwrap();
    assert_eq!(minimal.episodes.len(), 1);
    assert_eq!(minimal.episodes[0].title, "Only title");
    assert!(minimal.episodes[0].url.is_empty());

    assert!(podcasts::parse_feed("<![CDATA[unterminated").is_err());
    assert!(podcasts::parse_feed("<!-- unterminated").is_err());
    assert!(podcasts::parse_feed("<title").is_err());
}

#[test]
fn feed_urls_round_trip_through_json() {
    let sb = Sandbox::new("podcasts");
    let path = paths::file("podcasts.json");
    assert_eq!(path, sb.path("podcasts.json"));
    assert!(podcasts::load_feeds(&path).is_empty());

    let feeds = vec![
        "https://example.org/feed.xml".to_string(),
        "https://another.example/rss?format=1&lang=en".to_string(),
    ];
    podcasts::save_feeds(&path, &feeds).unwrap();
    assert_eq!(podcasts::load_feeds(&path), feeds);

    std::fs::write(&path, "not json").unwrap();
    assert!(podcasts::load_feeds(&path).is_empty());
}
