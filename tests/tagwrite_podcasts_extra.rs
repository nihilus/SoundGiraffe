mod common;

use common::Sandbox;
use soundgiraffe::library::read_track;
use soundgiraffe::paths;
use soundgiraffe::podcasts::{self, Episode, Feed};
use soundgiraffe::tagwrite::{TagEdits, auto_tag_filename, write_tags};
use std::path::Path;

fn minimal_wav() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&38u32.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8000u32.to_le_bytes());
    out.extend_from_slice(&16000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[test]
fn write_tags_round_trips_core_fields_through_read_track() {
    let sb = Sandbox::new("tagwrite-roundtrip");
    let path = sb.path("song.wav");
    std::fs::write(&path, minimal_wav()).unwrap();

    write_tags(
        &path,
        &TagEdits {
            title: Some("Paper Lanterns".into()),
            artist: Some("Northbound".into()),
            album: Some("Quiet Hours".into()),
            genre: Some("Ambient".into()),
            year: Some(2011),
            track: Some(3),
            ..Default::default()
        },
    )
    .unwrap();

    let track = read_track(&path, None).unwrap();
    assert_eq!(track.title, "Paper Lanterns");
    assert_eq!(track.artist, "Northbound");
    assert_eq!(track.album, "Quiet Hours");
    assert_eq!(track.genre, "Ambient");
    assert_eq!(track.year, 2011);
    assert_eq!(track.track, 3);
    assert_eq!(track.path.as_str(), path.to_string_lossy().as_ref());
}

#[test]
fn auto_tag_filename_handles_artist_track_and_title_patterns() {
    let edits = auto_tag_filename(Path::new("Artist - 03 - Song.wav")).unwrap();
    assert_eq!(edits.track, None);
    assert_eq!(edits.artist.as_deref(), Some("Artist"));
    assert_eq!(edits.title.as_deref(), Some("03 - Song"));

    let edits = auto_tag_filename(Path::new("01 Title.wav")).unwrap();
    assert_eq!(edits.track, Some(1));
    assert_eq!(edits.artist, None);
    assert_eq!(edits.title.as_deref(), Some("Title"));
}

#[test]
fn tagwrite_handles_empty_edits_and_invalid_inputs() {
    let sb = Sandbox::new("tagwrite-errors");
    let path = sb.path("untagged.wav");
    std::fs::write(&path, minimal_wav()).unwrap();

    write_tags(&path, &TagEdits::default()).unwrap();
    let track = read_track(&path, None).unwrap();
    assert_eq!(track.title, "untagged");
    assert_eq!(track.artist, "");
    assert_eq!(track.year, 0);
    assert_eq!(track.track, 0);

    assert!(
        write_tags(
            &path,
            &TagEdits {
                rating: Some(9),
                ..Default::default()
            }
        )
        .is_err()
    );

    let garbage = sb.path("garbage.wav");
    std::fs::write(&garbage, b"not an audio file").unwrap();
    assert!(write_tags(&garbage, &TagEdits::default()).is_err());
    assert!(read_track(&garbage, None).is_err());
    assert!(write_tags(&sb.path("missing.wav"), &TagEdits::default()).is_err());
    assert!(auto_tag_filename(Path::new("/")).is_err());
}

const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Field Notes</title>
    <link>https://pod.example.org/feed</link>
    <description>Audio essays</description>
    <item>
      <title>Episode One</title>
      <enclosure url="https://cdn.example.org/one.mp3?a=1&amp;b=2" type="audio/mpeg" length="1024" />
      <pubDate>Mon, 01 Jan 2024 12:00:00 GMT</pubDate>
      <description><![CDATA[First &amp; foremost]]></description>
      <itunes:duration>01:02:03</itunes:duration>
    </item>
    <item>
      <title>Episode Two</title>
      <enclosure url='https://cdn.example.org/two.mp3' length="2048" />
      <enclosure url="https://cdn.example.org/two-backup.mp3" type="audio/mpeg" />
      <pubDate>Tue, 02 Jan 2024 12:00:00 GMT</pubDate>
      <description>Second notes</description>
      <itunes:duration>12:34</itunes:duration>
    </item>
    <item>
      <title>Episode Three</title>
      <enclosure url="https://cdn.example.org/three.mp3" type="audio/mpeg" />
      <pubDate>Wed, 03 Jan 2024 12:00:00 GMT</pubDate>
      <description>Third notes</description>
      <itunes:duration>95</itunes:duration>
    </item>
  </channel>
</rss>
"#;

#[test]
fn parse_feed_reads_namespaced_durations_and_multiple_enclosures() {
    let feed = podcasts::parse_feed(RSS).unwrap();
    assert_eq!(feed.title, "Field Notes");
    assert_eq!(feed.url, "https://pod.example.org/feed");
    assert_eq!(feed.episodes.len(), 3);

    assert_eq!(
        feed.episodes[0],
        Episode {
            title: "Episode One".into(),
            url: "https://cdn.example.org/one.mp3?a=1&b=2".into(),
            published: "Mon, 01 Jan 2024 12:00:00 GMT".into(),
            description: "First & foremost".into(),
            duration_ms: 3_723_000,
        }
    );
    assert_eq!(feed.episodes[1].url, "https://cdn.example.org/two.mp3");
    assert_eq!(feed.episodes[1].duration_ms, 754_000);
    assert_eq!(feed.episodes[2].url, "https://cdn.example.org/three.mp3");
    assert_eq!(feed.episodes[2].duration_ms, 95_000);
}

#[test]
fn parse_feed_handles_empty_and_malformed_documents() {
    assert_eq!(podcasts::parse_feed("").unwrap(), Feed::default());
    assert_eq!(podcasts::parse_feed("  \n\t ").unwrap(), Feed::default());
    assert_eq!(
        podcasts::parse_feed("<rss><channel></channel></rss>").unwrap(),
        Feed::default()
    );

    let ignored = podcasts::parse_feed(
        "<rss><channel><item><description>No title or link</description></item></channel></rss>",
    )
    .unwrap();
    assert!(ignored.episodes.is_empty());

    let bad_duration = podcasts::parse_feed(
        r#"<rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel><item><title>Bad duration</title><itunes:duration>n/a</itunes:duration></item></channel></rss>"#,
    )
    .unwrap();
    assert_eq!(bad_duration.episodes.len(), 1);
    assert_eq!(bad_duration.episodes[0].duration_ms, 0);

    assert!(podcasts::parse_feed("<![CDATA[unterminated").is_err());
    assert!(podcasts::parse_feed("<!-- unterminated").is_err());
    assert!(podcasts::parse_feed("<title").is_err());
}

#[test]
fn feeds_file_load_save_round_trips_under_sg_config_dir() {
    let sb = Sandbox::new("podcasts-extra");
    let file = podcasts::feeds_file();
    assert_eq!(file, paths::file("podcasts.json"));
    assert_eq!(file, sb.path("podcasts.json"));
    assert!(podcasts::load_feeds(&file).is_empty());

    let feeds = vec![
        "https://pod.example.org/feed.xml".to_string(),
        "https://other.example.org/rss?lang=en&v=2".to_string(),
    ];
    podcasts::save_feeds(&file, &feeds).unwrap();
    assert_eq!(podcasts::load_feeds(&file), feeds);
    assert_eq!(podcasts::load_feeds(&paths::file("podcasts.json")), feeds);

    std::fs::write(&file, "not json").unwrap();
    assert!(podcasts::load_feeds(&file).is_empty());

    std::fs::write(&file, "{}").unwrap();
    assert!(podcasts::load_feeds(&file).is_empty());

    let nested = sb.path("nested/subscriptions.json");
    podcasts::save_feeds(&nested, &feeds[..1]).unwrap();
    assert_eq!(podcasts::load_feeds(&nested).as_slice(), &feeds[..1]);
    assert!(podcasts::load_feeds(&sb.path("nested/missing.json")).is_empty());

    podcasts::save_feeds(&file, &[]).unwrap();
    assert!(podcasts::load_feeds(&file).is_empty());
}
