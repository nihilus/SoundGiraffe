mod common;

use common::Sandbox;
use lofty::file::TaggedFileExt;
use lofty::tag::items::popularimeter::StarRating;
use lofty::tag::{Accessor, ItemKey};
use soundgiraffe::tagwrite::{TagEdits, auto_tag_filename, write_tags};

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
fn write_tags_creates_tag_and_preserves_unedited_fields() {
    let sb = Sandbox::new("tagwrite");
    let path = sb.path("track.wav");
    std::fs::write(&path, minimal_wav()).unwrap();

    write_tags(
        &path,
        &TagEdits {
            title: Some("Sunset Drive".into()),
            artist: Some("The Waves".into()),
            album: Some("Horizon".into()),
            genre: Some("Electronic".into()),
            year: Some(2004),
            track: Some(7),
            rating: Some(4),
            comment: Some("Great mix".into()),
        },
    )
    .unwrap();

    let tagged = lofty::read_from_path(&path).unwrap();
    let tag = tagged.primary_tag().unwrap();
    assert_eq!(tag.title().as_deref(), Some("Sunset Drive"));
    assert_eq!(tag.artist().as_deref(), Some("The Waves"));
    assert_eq!(tag.album().as_deref(), Some("Horizon"));
    assert_eq!(tag.genre().as_deref(), Some("Electronic"));
    assert_eq!(
        tag.get_string(ItemKey::Year)
            .or_else(|| tag.get_string(ItemKey::RecordingDate)),
        Some("2004")
    );
    assert_eq!(tag.track(), Some(7));
    assert_eq!(tag.comment().as_deref(), Some("Great mix"));
    assert_eq!(tag.ratings().next().unwrap().rating(), StarRating::Four);

    write_tags(
        &path,
        &TagEdits {
            title: Some("Sunset Drive (Remaster)".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let tagged = lofty::read_from_path(&path).unwrap();
    let tag = tagged.primary_tag().unwrap();
    assert_eq!(tag.title().as_deref(), Some("Sunset Drive (Remaster)"));
    assert_eq!(tag.artist().as_deref(), Some("The Waves"));
    assert_eq!(tag.album().as_deref(), Some("Horizon"));
    assert_eq!(tag.track(), Some(7));
    assert_eq!(tag.comment().as_deref(), Some("Great mix"));
    assert_eq!(tag.ratings().next().unwrap().rating(), StarRating::Four);
}

#[test]
fn write_tags_rejects_out_of_range_rating_and_missing_file() {
    let sb = Sandbox::new("tagwrite-errors");
    let path = sb.path("track.wav");
    std::fs::write(&path, minimal_wav()).unwrap();
    assert!(
        write_tags(
            &path,
            &TagEdits {
                rating: Some(6),
                ..Default::default()
            }
        )
        .is_err()
    );
    let missing = sb.path("missing.wav");
    assert!(write_tags(&missing, &TagEdits::default()).is_err());
}

#[test]
fn auto_tag_filename_parses_track_and_artist_title() {
    let edits =
        auto_tag_filename(std::path::Path::new("/music/Album/03 - Artist - Title.mp3")).unwrap();
    assert_eq!(edits.track, Some(3));
    assert_eq!(edits.artist.as_deref(), Some("Artist"));
    assert_eq!(edits.title.as_deref(), Some("Title"));

    let edits = auto_tag_filename(std::path::Path::new("02. The Band - Song Name.flac")).unwrap();
    assert_eq!(edits.track, Some(2));
    assert_eq!(edits.artist.as_deref(), Some("The Band"));
    assert_eq!(edits.title.as_deref(), Some("Song Name"));

    let edits = auto_tag_filename(std::path::Path::new("07_Artist_-_Title.mp3")).unwrap();
    assert_eq!(edits.track, Some(7));
    assert_eq!(edits.artist.as_deref(), Some("Artist"));
    assert_eq!(edits.title.as_deref(), Some("Title"));

    let edits = auto_tag_filename(std::path::Path::new("Artist - Title.wav")).unwrap();
    assert_eq!(edits.track, None);
    assert_eq!(edits.artist.as_deref(), Some("Artist"));
    assert_eq!(edits.title.as_deref(), Some("Title"));

    let edits = auto_tag_filename(std::path::Path::new("Just A Title.ogg")).unwrap();
    assert_eq!(edits.track, None);
    assert_eq!(edits.artist, None);
    assert_eq!(edits.title.as_deref(), Some("Just A Title"));

    assert!(auto_tag_filename(std::path::Path::new("/")).is_err());
}
