//! Writing ID3v2/ID3v1 and generic tags through `lofty`, plus tag inference from filenames.
//!
//! Only fields present in [`TagEdits`] are modified; `None` leaves existing values intact.
//! Ratings are written through `ItemKey::Popularimeter` (`Popularimeter::musicbee`,
//! 0..=5 stars, with 0 clearing the rating). On ID3v2 this is a POPM frame; on Vorbis
//! Comments (FLAC/Ogg/Opus) lofty maps it to `RATING:MusicBee` with the 20-per-star
//! scale, so there is no POPM play counter or tag-based rating in formats without a
//! popularimeter mapping (such as plain RIFF INFO), which silently skip the rating.

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::items::popularimeter::{Popularimeter, StarRating};
use lofty::tag::{ItemKey, Tag, TagType};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagEdits {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub rating: Option<u8>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayGainTags {
    pub track_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub album_peak: Option<f32>,
}

const ALL_TAG_TYPES: [TagType; 7] = [
    TagType::Id3v1,
    TagType::Id3v2,
    TagType::VorbisComments,
    TagType::Mp4Ilst,
    TagType::Ape,
    TagType::RiffInfo,
    TagType::AiffText,
];

const PICTURE_TAG_TYPES: [TagType; 4] = [
    TagType::Id3v2,
    TagType::VorbisComments,
    TagType::Mp4Ilst,
    TagType::Ape,
];

fn apply_edits(tag: &mut Tag, edits: &TagEdits) {
    if let Some(ref title) = edits.title {
        tag.insert_text(ItemKey::TrackTitle, title.clone());
    }
    if let Some(ref artist) = edits.artist {
        tag.insert_text(ItemKey::TrackArtist, artist.clone());
    }
    if let Some(ref album) = edits.album {
        tag.insert_text(ItemKey::AlbumTitle, album.clone());
    }
    if let Some(ref genre) = edits.genre {
        tag.insert_text(ItemKey::Genre, genre.clone());
    }
    if let Some(year) = edits.year {
        let value = year.to_string();
        if !tag.insert_text(ItemKey::Year, value.clone()) {
            tag.insert_text(ItemKey::RecordingDate, value);
        }
    }
    if let Some(track) = edits.track {
        tag.insert_text(ItemKey::TrackNumber, track.to_string());
    }
    if let Some(rating) = edits.rating {
        if rating == 0 {
            tag.remove_key(ItemKey::Popularimeter);
        } else if let Ok(stars) = StarRating::try_from(rating) {
            let popm = Popularimeter::musicbee(stars, 0);
            tag.insert_text(ItemKey::Popularimeter, popm.to_string());
        }
    }
    if let Some(ref comment) = edits.comment {
        tag.insert_text(ItemKey::Comment, comment.clone());
    }
}

fn open_for_write(path: &Path) -> Result<TaggedFile, String> {
    let mut tagged = lofty::read_from_path(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let primary = tagged.primary_tag_type();
    if tagged.primary_tag_mut().is_none() {
        if !tagged.tag_support(primary).is_writable() {
            return Err(format!(
                "{}: tag type {primary:?} is not writable",
                path.display()
            ));
        }
        tagged.insert_tag(Tag::new(primary));
    }
    Ok(tagged)
}

fn save_tagged(path: &Path, tagged: &mut TaggedFile) -> Result<(), String> {
    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn tag_types_to_visit(tagged: &TaggedFile) -> Vec<TagType> {
    let primary = tagged.primary_tag_type();
    let mut types = vec![primary];
    for tag_type in ALL_TAG_TYPES {
        if tag_type != primary {
            types.push(tag_type);
        }
    }
    types
}

/// Apply non-`None` edits to a file, creating a primary tag when none is present.
///
/// Existing tags other than the edited fields (cover art, lyrics, custom frames, etc.)
/// are preserved. All writable tags present on the file are updated so that an
/// accompanying ID3v1 tag does not keep stale values.
pub fn write_tags(path: &Path, edits: &TagEdits) -> Result<(), String> {
    if let Some(rating) = edits.rating
        && rating > 5
    {
        return Err(format!("rating must be 0..=5, got {rating}"));
    }

    let mut tagged = open_for_write(path)?;
    for tag_type in tag_types_to_visit(&tagged) {
        if tagged.tag_support(tag_type).is_writable()
            && let Some(tag) = tagged.tag_mut(tag_type)
        {
            apply_edits(tag, edits);
        }
    }
    save_tagged(path, &mut tagged)
}

fn inferred_mime(data: &[u8]) -> &'static str {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

/// Write a front-cover picture into every writable picture-capable tag.
pub fn write_cover(path: &Path, data: &[u8], mime: &str) -> Result<(), String> {
    if data.is_empty() {
        return Err("cover image data is empty".to_string());
    }
    let mime = if mime.trim().is_empty() {
        inferred_mime(data)
    } else {
        mime.trim()
    };
    let picture = Picture::unchecked(data.to_vec())
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::from_str(mime))
        .description("Cover")
        .build();
    let mut tagged = open_for_write(path)?;
    let mut applied = 0usize;
    for tag_type in PICTURE_TAG_TYPES {
        if tagged.tag_support(tag_type).is_writable()
            && let Some(tag) = tagged.tag_mut(tag_type)
        {
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(picture.clone());
            applied += 1;
        }
    }
    if applied == 0 {
        return Err(format!(
            "{}: no writable tag supports pictures",
            path.display()
        ));
    }
    save_tagged(path, &mut tagged)
}

/// Write lyrics using `ItemKey::Lyrics` where supported and `UnsyncLyrics` otherwise.
///
/// An empty string clears lyrics from the writable tags.
pub fn write_lyrics(path: &Path, lyrics: &str) -> Result<(), String> {
    let mut tagged = open_for_write(path)?;
    let mut applied = 0usize;
    for tag_type in tag_types_to_visit(&tagged) {
        if tag_type == TagType::Id3v1 {
            continue;
        }
        if !tagged.tag_support(tag_type).is_writable() {
            continue;
        }
        let Some(tag) = tagged.tag_mut(tag_type) else {
            continue;
        };
        if lyrics.is_empty() {
            tag.remove_key(ItemKey::Lyrics);
            tag.remove_key(ItemKey::UnsyncLyrics);
            applied += 1;
        } else if tag.insert_text(ItemKey::Lyrics, lyrics.to_string()) {
            tag.remove_key(ItemKey::UnsyncLyrics);
            applied += 1;
        } else if tag.insert_text(ItemKey::UnsyncLyrics, lyrics.to_string()) {
            tag.remove_key(ItemKey::Lyrics);
            applied += 1;
        }
    }
    if applied == 0 {
        return Err(format!(
            "{}: no writable tag supports lyrics",
            path.display()
        ));
    }
    save_tagged(path, &mut tagged)
}

fn normalise_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn resolve_item_key(key: &str) -> Option<ItemKey> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalised = normalise_key(trimmed);
    let alias = match normalised.as_str() {
        "title" | "tracktitle" => Some(ItemKey::TrackTitle),
        "artist" | "trackartist" => Some(ItemKey::TrackArtist),
        "album" | "albumtitle" => Some(ItemKey::AlbumTitle),
        "albumartist" => Some(ItemKey::AlbumArtist),
        "genre" => Some(ItemKey::Genre),
        "year" => Some(ItemKey::Year),
        "date" | "recordingdate" => Some(ItemKey::RecordingDate),
        "track" | "tracknumber" | "trackno" => Some(ItemKey::TrackNumber),
        "disc" | "discnumber" | "disknumber" => Some(ItemKey::DiscNumber),
        "comment" => Some(ItemKey::Comment),
        "lyrics" => Some(ItemKey::Lyrics),
        "unsyncedlyrics" => Some(ItemKey::UnsyncLyrics),
        "mbid" | "musicbrainzrecordingid" | "musicbrainztrackid" => {
            Some(ItemKey::MusicBrainzRecordingId)
        }
        "musicbrainzalbumid" | "musicbrainzreleaseid" => Some(ItemKey::MusicBrainzReleaseId),
        "musicbrainzartistid" => Some(ItemKey::MusicBrainzArtistId),
        "musicbrainzreleasegroupid" => Some(ItemKey::MusicBrainzReleaseGroupId),
        "acoustid" | "acoustidid" => Some(ItemKey::AcoustId),
        "acoustidfingerprint" => Some(ItemKey::AcoustIdFingerprint),
        _ => None,
    };
    if alias.is_some() {
        return alias;
    }
    for tag_type in [
        TagType::Id3v2,
        TagType::VorbisComments,
        TagType::Ape,
        TagType::Mp4Ilst,
        TagType::RiffInfo,
        TagType::AiffText,
    ] {
        if let Some(item_key) = ItemKey::from_key(tag_type, trimmed) {
            return Some(item_key);
        }
    }
    ItemKey::VARIANTS
        .iter()
        .copied()
        .find(|item_key| normalise_key(&format!("{item_key:?}")) == normalised)
}

/// Write an arbitrary supported metadata field identified by `key`.
///
/// Keys may be common names (`"comment"`, `"composer"`, `"title"`), native
/// format keys (`"TCOM"`, `"MUSICBRAINZ_TRACKID"`) or lofty `ItemKey` names.
/// An empty value removes the field.
pub fn write_custom_tag(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let item_key = resolve_item_key(key).ok_or_else(|| format!("unsupported tag key: {key}"))?;
    let mut tagged = open_for_write(path)?;
    let mut applied = 0usize;
    for tag_type in tag_types_to_visit(&tagged) {
        if !tagged.tag_support(tag_type).is_writable() {
            continue;
        }
        let Some(tag) = tagged.tag_mut(tag_type) else {
            continue;
        };
        if value.is_empty() {
            tag.remove_key(item_key);
            applied += 1;
        } else if tag.insert_text(item_key, value.to_string()) {
            applied += 1;
        }
    }
    if applied == 0 {
        return Err(format!(
            "{}: tag key {item_key:?} is not supported by any writable tag",
            path.display()
        ));
    }
    save_tagged(path, &mut tagged)
}

fn format_gain(db: f32) -> String {
    format!("{db:.2} dB")
}

fn format_peak(peak: f32) -> String {
    format!("{peak:.6}")
}

/// Write ReplayGain track and album gain/peak fields as text tags.
pub fn write_replaygain_tags(
    path: &Path,
    track_gain_db: f32,
    track_peak: f32,
    album_gain_db: f32,
    album_peak: f32,
) -> Result<(), String> {
    for (name, value) in [
        ("track gain", track_gain_db),
        ("track peak", track_peak),
        ("album gain", album_gain_db),
        ("album peak", album_peak),
    ] {
        if !value.is_finite() {
            return Err(format!("{name} must be finite, got {value}"));
        }
    }
    let values = [
        (ItemKey::ReplayGainTrackGain, format_gain(track_gain_db)),
        (ItemKey::ReplayGainTrackPeak, format_peak(track_peak)),
        (ItemKey::ReplayGainAlbumGain, format_gain(album_gain_db)),
        (ItemKey::ReplayGainAlbumPeak, format_peak(album_peak)),
    ];
    let mut tagged = open_for_write(path)?;
    let mut applied = 0usize;
    for tag_type in tag_types_to_visit(&tagged) {
        if !tagged.tag_support(tag_type).is_writable() {
            continue;
        }
        let Some(tag) = tagged.tag_mut(tag_type) else {
            continue;
        };
        let mut wrote_any = false;
        for (key, value) in &values {
            if tag.insert_text(*key, value.clone()) {
                wrote_any = true;
            }
        }
        if wrote_any {
            applied += 1;
        }
    }
    if applied == 0 {
        return Err(format!(
            "{}: no writable tag supports ReplayGain fields",
            path.display()
        ));
    }
    save_tagged(path, &mut tagged)
}

fn parse_gain(text: &str) -> Option<f32> {
    let trimmed = text.trim();
    let number = if trimmed.len() >= 2
        && trimmed
            .get(trimmed.len() - 2..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("db"))
    {
        trimmed[..trimmed.len() - 2].trim()
    } else {
        trimmed
    };
    number.parse::<f32>().ok().filter(|value| value.is_finite())
}

fn parse_peak(text: &str) -> Option<f32> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

fn tag_string_across(tagged: &TaggedFile, key: ItemKey) -> Option<String> {
    if let Some(tag) = tagged.primary_tag()
        && let Some(value) = tag.get_string(key)
    {
        return Some(value.to_string());
    }
    for tag in tagged.tags() {
        if let Some(value) = tag.get_string(key) {
            return Some(value.to_string());
        }
    }
    None
}

/// Read ReplayGain track and album gain/peak fields back from a file.
pub fn read_replaygain_tags(path: &Path) -> Result<ReplayGainTags, String> {
    let tagged = lofty::read_from_path(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(ReplayGainTags {
        track_gain_db: tag_string_across(&tagged, ItemKey::ReplayGainTrackGain)
            .as_deref()
            .and_then(parse_gain),
        track_peak: tag_string_across(&tagged, ItemKey::ReplayGainTrackPeak)
            .as_deref()
            .and_then(parse_peak),
        album_gain_db: tag_string_across(&tagged, ItemKey::ReplayGainAlbumGain)
            .as_deref()
            .and_then(parse_gain),
        album_peak: tag_string_across(&tagged, ItemKey::ReplayGainAlbumPeak)
            .as_deref()
            .and_then(parse_peak),
    })
}

/// Derive title, artist and track number from a filename such as
/// `03 - Artist - Title.mp3`, `03. Artist - Title.flac` or `Artist - Title.mp3`.
pub fn auto_tag_filename(path: &Path) -> Result<TagEdits, String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("{}: no UTF-8 filename stem", path.display()))?;
    let normalized = stem.trim().replace('_', " ");
    let mut rest = normalized.as_str();

    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let mut track = None;
    if (1..=3).contains(&digits.len())
        && let Ok(number) = digits.parse::<u32>()
    {
        let after = &rest[digits.len()..];
        let sep: String = after
            .chars()
            .take_while(|c| matches!(c, ' ' | '.' | '-'))
            .collect();
        let tail = &after[sep.len()..];
        if !sep.is_empty() && !tail.is_empty() {
            track = Some(number);
            rest = tail;
        }
    }

    let mut edits = TagEdits {
        track,
        ..Default::default()
    };
    if let Some((artist, title)) = split_artist_title(rest) {
        if !artist.is_empty() {
            edits.artist = Some(artist);
        }
        if !title.is_empty() {
            edits.title = Some(title);
        }
    } else if !rest.trim().is_empty() {
        edits.title = Some(rest.trim().to_string());
    }
    Ok(edits)
}

fn split_artist_title(s: &str) -> Option<(String, String)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((artist, title)) = s.split_once(sep) {
            return Some((artist.trim().to_string(), title.trim().to_string()));
        }
    }
    None
}
