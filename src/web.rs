//! Web services for cover art and lyrics, with bounded HTTPS requests,
//! explicit timeouts, on-disk caching and no OpenSSL dependency (rustls +
//! ring, like HexCraft's IMAP stack).
//!
//! Providers:
//! - Cover art: iTunes Search API, with MusicBrainz + Cover Art Archive fallback.
//! - Lyrics: LRCLIB (synced/plain) with lyrics.ovh fallback.
//! - Metadata: MusicBrainz recording search and AcoustID fingerprint lookup.
//!
//! Cached covers and lyrics expire after 30 days by default; set
//! `SG_CACHE_TTL_DAYS` to override the TTL (0 treats all entries as stale).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

const USER_AGENT: &str = "SoundGiraffe/0.1 (https://github.com/nihilus/SoundGiraffe)";
const MAX_JSON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const DEFAULT_CACHE_TTL_DAYS: u64 = 30;
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;
const CACHE_IMAGE_EXTENSIONS: [&str; 3] = ["jpg", "png", "webp"];
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

static AGENT: OnceLock<ureq::Agent> = OnceLock::new();

/// Shared HTTPS agent with the ring crypto provider (no cmake/aws-lc-rs).
pub fn agent() -> &'static ureq::Agent {
    AGENT.get_or_init(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .user_agent(USER_AGENT)
            .build()
            .new_agent()
    })
}

pub fn get_bounded(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let response = agent().get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{url}: {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{url}: response exceeds {limit} bytes"));
    }
    Ok(bytes)
}

pub fn get_json(url: &str) -> Result<Value, String> {
    get_json_bounded(url, MAX_JSON_BYTES)
}

pub fn get_json_bounded(url: &str, limit: u64) -> Result<Value, String> {
    let bytes = get_bounded(url, limit)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{url}: invalid JSON: {e}"))
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Cache TTL from `SG_CACHE_TTL_DAYS` (default 30 days). Zero disables reuse.
pub fn cache_ttl() -> Duration {
    let days = std::env::var("SG_CACHE_TTL_DAYS")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_CACHE_TTL_DAYS);
    Duration::from_secs(days.saturating_mul(SECONDS_PER_DAY))
}

fn cache_path(id: &str, kind: &str, ext: &str) -> PathBuf {
    crate::paths::cache_dir()
        .join(kind)
        .join(format!("{id}.{ext}"))
}

fn file_is_fresh(path: &Path, max_age: Duration) -> bool {
    if max_age.is_zero() {
        return false;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let Ok(modified) = meta.modified() else {
        return false;
    };
    match SystemTime::now().duration_since(modified) {
        Ok(age) => age <= max_age,
        Err(_) => true,
    }
}

fn fresh_in_dir(track_id: &str, kind: &str, exts: &[&str], max_age: Duration) -> bool {
    exts.iter()
        .any(|ext| file_is_fresh(&cache_path(track_id, kind, ext), max_age))
}

/// Whether the cache entry for `track_id` exists and is no older than `max_age`.
///
/// `kind` accepts `"cover"`/`"covers"` (downloaded or extracted cover art),
/// `"webcovers"`, `"embedded"`, `"lyrics"`, or another cache directory name.
pub fn cache_is_fresh(track_id: &str, kind: &str, max_age: Duration) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "cover" | "covers" => {
            fresh_in_dir(track_id, "webcovers", &CACHE_IMAGE_EXTENSIONS, max_age)
                || fresh_in_dir(track_id, "covers", &CACHE_IMAGE_EXTENSIONS, max_age)
        }
        "webcover" | "webcovers" => {
            fresh_in_dir(track_id, "webcovers", &CACHE_IMAGE_EXTENSIONS, max_age)
        }
        "embedded" | "embedded_covers" => {
            fresh_in_dir(track_id, "covers", &CACHE_IMAGE_EXTENSIONS, max_age)
        }
        "lyric" | "lyrics" => fresh_in_dir(track_id, "lyrics", &["txt"], max_age),
        "" => false,
        other => fresh_in_dir(track_id, other, &["txt", "jpg", "png", "webp"], max_age),
    }
}

fn cached_string(id: &str, kind: &str) -> Option<String> {
    let path = cache_path(id, kind, "txt");
    if !file_is_fresh(&path, cache_ttl()) {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn store_string(id: &str, kind: &str, value: &str) {
    let path = cache_path(id, kind, "txt");
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_ok()
    {
        let _ = std::fs::write(path, value);
    }
}

fn cached_cover_fresh(track_id: &str, max_age: Duration) -> Option<PathBuf> {
    for ext in CACHE_IMAGE_EXTENSIONS {
        let path = cache_path(track_id, "webcovers", ext);
        if file_is_fresh(&path, max_age) {
            return Some(path);
        }
    }
    None
}

/// Return a cached downloaded cover path, if any and not expired.
pub fn cached_cover_exists(track_id: &str) -> Option<PathBuf> {
    cached_cover_fresh(track_id, cache_ttl())
}

/// Remove all cached downloaded cover files for `track_id`.
pub fn clear_cover_cache(track_id: &str) {
    for ext in CACHE_IMAGE_EXTENSIONS {
        let _ = std::fs::remove_file(cache_path(track_id, "webcovers", ext));
    }
}

/// Remove the cached lyrics for `track_id`.
pub fn clear_lyrics_cache(track_id: &str) {
    let _ = std::fs::remove_file(cache_path(track_id, "lyrics", "txt"));
}

/// Fetch cover art bytes for `(artist, album)`. Checks the on-disk cache first,
/// then iTunes Search API, then MusicBrainz + Cover Art Archive.
pub fn fetch_cover(track_id: &str, artist: &str, album: &str) -> Result<PathBuf, String> {
    if let Some(path) = cached_cover_exists(track_id) {
        return Ok(path);
    }
    let term = url_encode(&format!("{artist} {album}").trim());
    if term.is_empty() {
        return Err("no artist/album to search".to_string());
    }
    let mut errors = Vec::new();

    let itunes = format!("https://itunes.apple.com/search?term={term}&entity=album&limit=1");
    match get_json(&itunes) {
        Ok(value) => {
            if let Some(url) = value
                .get("results")
                .and_then(Value::as_array)
                .and_then(|r| r.first())
                .and_then(|r| r.get("artworkUrl100"))
                .and_then(Value::as_str)
            {
                let large = url.replace("100x100bb", "600x600bb");
                match download_image(&large, track_id) {
                    Ok(path) => return Ok(path),
                    Err(e) => errors.push(e),
                }
            }
        }
        Err(e) => errors.push(e),
    }

    let mb = format!(
        "https://musicbrainz.org/ws/2/release/?query=release:{}%20AND%20artist:{}&fmt=json&limit=1",
        url_encode(album),
        url_encode(artist)
    );
    match get_json(&mb) {
        Ok(value) => {
            let release = value
                .get("releases")
                .and_then(Value::as_array)
                .and_then(|r| r.first());
            if let Some(mbid) = release.and_then(|r| r.get("id")).and_then(Value::as_str) {
                let caa = format!("https://coverartarchive.org/release/{mbid}/front-500");
                match download_image(&caa, track_id) {
                    Ok(path) => return Ok(path),
                    Err(e) => errors.push(e),
                }
            }
            if let Some(rgid) = release
                .and_then(|r| r.get("release-group"))
                .and_then(|rg| rg.get("id"))
                .and_then(Value::as_str)
            {
                let caa_group =
                    format!("https://coverartarchive.org/release-group/{rgid}/front-500");
                match download_image(&caa_group, track_id) {
                    Ok(path) => return Ok(path),
                    Err(e) => errors.push(e),
                }
            }
        }
        Err(e) => errors.push(e),
    }
    Err(errors.join("; "))
}

fn download_image(url: &str, track_id: &str) -> Result<PathBuf, String> {
    let bytes = get_bounded(url, MAX_IMAGE_BYTES)?;
    let ext =
        image_extension(&bytes).ok_or_else(|| format!("{url}: not a PNG, JPEG or WebP image"))?;
    let dest = cache_path(track_id, "webcovers", ext);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
    for old in CACHE_IMAGE_EXTENSIONS {
        if old != ext {
            let _ = std::fs::remove_file(cache_path(track_id, "webcovers", old));
        }
    }
    Ok(dest)
}

/// Detect PNG, JPEG or WebP magic and return the matching file extension.
pub fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&PNG_MAGIC) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

pub fn looks_like_image(bytes: &[u8]) -> bool {
    image_extension(bytes).is_some()
}

/// Fetch lyrics for a track. Checks the cache, then LRCLIB, then lyrics.ovh.
pub fn fetch_lyrics(
    track_id: &str,
    artist: &str,
    title: &str,
    album: &str,
    duration_secs: u32,
) -> Result<String, String> {
    if let Some(lyrics) = cached_string(track_id, "lyrics")
        && !lyrics.trim().is_empty()
    {
        return Ok(lyrics);
    }
    if artist.trim().is_empty() || title.trim().is_empty() {
        return Err("artist and title are needed to look up lyrics".to_string());
    }
    let mut errors = Vec::new();
    let mut lrclib = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        url_encode(artist),
        url_encode(title)
    );
    if !album.is_empty() {
        lrclib.push_str(&format!("&album_name={}", url_encode(album)));
    }
    if duration_secs > 0 {
        lrclib.push_str(&format!("&duration={duration_secs}"));
    }
    match get_json(&lrclib) {
        Ok(value) => {
            if let Some(text) = value
                .get("syncedLyrics")
                .or_else(|| value.get("plainLyrics"))
                .and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                let text = text.to_string();
                store_string(track_id, "lyrics", &text);
                return Ok(text);
            }
        }
        Err(e) => errors.push(e),
    }

    let ovh = format!(
        "https://api.lyrics.ovh/v1/{}/{}",
        url_encode(artist),
        url_encode(title)
    );
    match get_json(&ovh) {
        Ok(value) => {
            if let Some(text) = value.get("lyrics").and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                let text = text.to_string();
                store_string(track_id, "lyrics", &text);
                return Ok(text);
            }
        }
        Err(e) => errors.push(e),
    }
    Err(errors.join("; "))
}

/// Metadata returned by a MusicBrainz or AcoustID recording lookup.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingLookup {
    pub release: String,
    pub year: u32,
    pub genres: Vec<String>,
    pub mbid: String,
    pub score: u32,
}

fn json_u32(value: &Value) -> Option<u32> {
    match value {
        Value::Number(number) => number
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .or_else(|| number.as_f64().map(|n| n.round().max(0.0) as u32)),
        Value::String(text) => text.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn year_from_text(text: &str) -> u32 {
    text.chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .get(..4)
        .and_then(|year| year.parse().ok())
        .unwrap_or(0)
}

fn genres_from_value(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for field in ["genres", "tags"] {
        let Some(items) = value.get(field).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| item.as_str())
                .map(str::trim)
                .filter(|name| !name.is_empty());
            if let Some(name) = name
                && !out
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(name))
            {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// Look up a recording on MusicBrainz by artist and title.
pub fn lookup_recording(artist: &str, title: &str) -> Result<RecordingLookup, String> {
    let artist = artist.trim();
    let title = title.trim();
    if artist.is_empty() && title.is_empty() {
        return Err("artist and title are needed for MusicBrainz lookup".to_string());
    }
    let mut clauses = Vec::new();
    if !title.is_empty() {
        clauses.push(format!("recording:{title}"));
    }
    if !artist.is_empty() {
        clauses.push(format!("artist:{artist}"));
    }
    let query = clauses.join(" AND ");
    let url = format!(
        "https://musicbrainz.org/ws/2/recording/?query={}&fmt=json&limit=1",
        url_encode(&query)
    );
    let value = get_json(&url)?;
    let recording = value
        .get("recordings")
        .and_then(Value::as_array)
        .and_then(|recordings| recordings.first())
        .ok_or_else(|| "no MusicBrainz recording found".to_string())?;
    let mbid = recording
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if mbid.is_empty() {
        return Err("MusicBrainz recording has no id".to_string());
    }
    let score = recording.get("score").and_then(json_u32).unwrap_or(0);
    let releases = recording.get("releases").and_then(Value::as_array);
    let first_release = releases.and_then(|list| {
        list.iter()
            .find(|release| release.get("title").and_then(Value::as_str).is_some())
            .or_else(|| list.first())
    });
    let mut release = first_release
        .and_then(|r| r.get("title"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if release.is_empty()
        && let Some(title) = first_release
            .and_then(|r| r.get("release-group"))
            .and_then(|rg| rg.get("title"))
            .and_then(Value::as_str)
    {
        release = title.to_string();
    }
    let mut year = first_release
        .and_then(|r| {
            r.get("date")
                .or_else(|| r.get("first-release-date"))
                .or_else(|| {
                    r.get("release-group")
                        .and_then(|rg| rg.get("first-release-date"))
                })
        })
        .and_then(Value::as_str)
        .map(year_from_text)
        .unwrap_or(0);
    if year == 0 {
        year = recording
            .get("first-release-date")
            .and_then(Value::as_str)
            .map(year_from_text)
            .unwrap_or(0);
    }
    let mut genres = genres_from_value(recording);
    if genres.is_empty()
        && let Some(release) = first_release
    {
        genres = genres_from_value(release);
        if genres.is_empty()
            && let Some(group) = release.get("release-group")
        {
            genres = genres_from_value(group);
        }
    }
    Ok(RecordingLookup {
        release,
        year,
        genres,
        mbid,
        score,
    })
}

fn acoustid_score(value: Option<&Value>) -> u32 {
    let Some(value) = value else {
        return 0;
    };
    match value {
        Value::Number(number) => number
            .as_f64()
            .map(|score| {
                let percent = if score <= 1.0 { score * 100.0 } else { score };
                percent.round().clamp(0.0, 100.0) as u32
            })
            .unwrap_or(0),
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .map(|score| {
                let percent = if score <= 1.0 { score * 100.0 } else { score };
                percent.round().clamp(0.0, 100.0) as u32
            })
            .unwrap_or(0),
        _ => 0,
    }
}

/// Look up recordings through the AcoustID API using a supplied fingerprint.
///
/// SoundGiraffe does not generate fingerprints locally (see
/// [`fingerprint_unavailable`]); callers pass a hex fingerprint string.
pub fn lookup_by_fingerprint(
    fingerprint: &str,
    duration_secs: u32,
    api_key: &str,
) -> Result<Vec<RecordingLookup>, String> {
    let api_key = api_key.trim();
    let fingerprint = fingerprint.trim();
    if api_key.is_empty() {
        return Err("AcoustID API key is required".to_string());
    }
    if fingerprint.is_empty() {
        return Err("fingerprint is required".to_string());
    }
    let url = format!(
        "https://api.acoustid.org/v2/lookup?client={}&meta=recordings+releasegroups&duration={}&fingerprint={}",
        url_encode(api_key),
        duration_secs,
        url_encode(fingerprint)
    );
    let value = get_json(&url)?;
    if let Some(status) = value.get("status").and_then(Value::as_str)
        && !status.eq_ignore_ascii_case("ok")
    {
        let message = value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("AcoustID lookup failed");
        return Err(format!("AcoustID: {message}"));
    }
    let mut out = Vec::new();
    if let Some(results) = value.get("results").and_then(Value::as_array) {
        for result in results {
            let score = acoustid_score(result.get("score"));
            let Some(recordings) = result.get("recordings").and_then(Value::as_array) else {
                continue;
            };
            for recording in recordings {
                let mbid = recording
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if mbid.is_empty() && recording.get("title").is_none() {
                    continue;
                }
                let release_groups = recording
                    .get("releasegroups")
                    .and_then(Value::as_array)
                    .or_else(|| recording.get("release-groups").and_then(Value::as_array));
                let first_group = release_groups.and_then(|groups| groups.first());
                let release = first_group
                    .and_then(|group| group.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let year = first_group
                    .and_then(|group| {
                        group
                            .get("first-release-date")
                            .or_else(|| group.get("date"))
                    })
                    .and_then(Value::as_str)
                    .map(year_from_text)
                    .unwrap_or(0);
                let mut genres = genres_from_value(recording);
                if genres.is_empty()
                    && let Some(group) = first_group
                {
                    genres = genres_from_value(group);
                }
                out.push(RecordingLookup {
                    release,
                    year,
                    genres,
                    mbid,
                    score,
                });
            }
        }
    }
    out.sort_by(|a, b| b.score.cmp(&a.score));
    out.dedup_by(|a, b| !a.mbid.is_empty() && a.mbid == b.mbid);
    Ok(out)
}

/// Local fingerprint generation is unavailable without an extra dependency;
/// callers must supply an externally computed fingerprint to
/// [`lookup_by_fingerprint`].
pub fn fingerprint_unavailable() -> bool {
    true
}

/// Strip LRC timestamps while keeping the lyrics lines, for plain display.
pub fn plain_lyrics(lrc: &str) -> String {
    lrc.trim_start_matches('\u{FEFF}')
        .lines()
        .filter_map(|line| {
            let mut s = line.trim();
            while s.starts_with('[') {
                if let Some(end) = s.find(']') {
                    s = s[end + 1..].trim_start();
                } else {
                    break;
                }
            }
            if s.is_empty() { None } else { Some(s) }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn lrc_number(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (first, rest) = tag.split_once(':')?;
    let (hours, minutes, time) = match rest.split_once(':') {
        Some((m, s)) => (lrc_number(first)?, m, s),
        None => (0, first, rest),
    };
    let minutes = lrc_number(minutes)?;
    let (seconds, frac) = match time.split_once('.') {
        Some((s, f)) => (s, Some(f)),
        None => (time, None),
    };
    let seconds = lrc_number(seconds)?;
    let millis = match frac {
        Some(f) => {
            if f.is_empty() || f.len() > 3 {
                return None;
            }
            lrc_number(f)? * 10u64.pow((3 - f.len()) as u32)
        }
        None => 0,
    };
    Some(
        hours
            .saturating_mul(3_600_000)
            .saturating_add(minutes.saturating_mul(60_000))
            .saturating_add(seconds.saturating_mul(1000))
            .saturating_add(millis),
    )
}

/// Parse `[mm:ss.xx]` (or `[hh:mm:ss.xxx]`) LRC timestamps into `(ms, text)` pairs.
pub fn parse_lrc(lrc: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in lrc.trim_start_matches('\u{FEFF}').lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(end) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..end];
            rest = after_open[end + 1..].trim_start();
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(ms);
            }
        }
        let text = rest.trim();
        if text.is_empty() {
            continue;
        }
        for ms in stamps {
            out.push((ms, text.to_string()));
        }
    }
    out.sort_by_key(|(ms, _)| *ms);
    out
}

/// Index of the last lyric line whose timestamp is at or before `position_ms`.
pub fn active_lyric_line(lines: &[(u64, String)], position_ms: u64) -> Option<usize> {
    let mut best: Option<(u64, usize)> = None;
    for (idx, (ts, _)) in lines.iter().enumerate() {
        if *ts > position_ms {
            continue;
        }
        if best
            .is_none_or(|(best_ts, best_idx)| *ts > best_ts || (*ts == best_ts && idx > best_idx))
        {
            best = Some((*ts, idx));
        }
    }
    best.map(|(_, idx)| idx)
}
