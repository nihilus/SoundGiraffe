//! Music library: metadata scanning, track identity, playlists, autoplaylists,
//! ratings, M3U import/export and file organisation.
//!
//! One `Track` per file path, identified by a stable hash of the normalised
//! path. User-owned fields (rating, play count, last played, lyrics overrides)
//! survive rescans; tag fields are refreshed from the file.

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::ItemKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use crate::formats::extensions as supported_extensions;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub genre: String,
    pub year: u32,
    pub track: u32,
    pub disc: u32,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub rating: u8,
    pub play_count: u32,
    pub last_played: u64,
    pub lyrics: String,
    pub comment: String,
    pub cover_path: Option<String>,
}

impl Track {
    pub fn display_title(&self) -> &str {
        if self.title.is_empty() {
            Path::new(&self.path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&self.path)
        } else {
            &self.title
        }
    }

    pub fn display_artist(&self) -> &str {
        if self.artist.is_empty() {
            "Unknown artist"
        } else {
            &self.artist
        }
    }

    pub fn display_album(&self) -> &str {
        if self.album.is_empty() {
            "Unknown album"
        } else {
            &self.album
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        [&self.title, &self.artist, &self.album, &self.genre]
            .iter()
            .any(|field| field.to_lowercase().contains(&q))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AutoPlaylist {
    pub artist_contains: String,
    pub album_contains: String,
    pub genre_contains: String,
    pub title_contains: String,
    pub min_rating: u8,
    pub year_from: u32,
    pub year_to: u32,
}

impl AutoPlaylist {
    pub fn matches(&self, t: &Track) -> bool {
        if self.min_rating > 0 && t.rating < self.min_rating {
            return false;
        }
        if self.year_from > 0 && t.year < self.year_from {
            return false;
        }
        if self.year_to > 0 && t.year > self.year_to {
            return false;
        }
        let contains = |needle: &str, haystack: &str| {
            needle.trim().is_empty() || haystack.to_lowercase().contains(&needle.to_lowercase())
        };
        contains(&self.artist_contains, &t.artist)
            && contains(&self.album_contains, &t.album)
            && contains(&self.genre_contains, &t.genre)
            && contains(&self.title_contains, &t.title)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub track_ids: Vec<String>,
    pub auto: Option<AutoPlaylist>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Library {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub folders: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganizeItem {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub sidecar: Option<(PathBuf, PathBuf)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrganizeReport {
    pub moved: usize,
    pub sidecars_moved: usize,
    pub skipped: usize,
}

pub const BACKUP_FORMAT: &str = "soundgiraffe-backup";
pub const BACKUP_VERSION: u32 = 1;
pub const MAX_BACKUP_ASSET_BYTES: u64 = 512 * 1024 * 1024;

/// Optional content selected for a backup or restore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackupOptions {
    pub include_secrets: bool,
    pub include_audio: bool,
    pub include_caches: bool,
    pub include_sessions: bool,
}

fn map_is_empty(map: &BTreeMap<String, String>) -> bool {
    map.is_empty()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LibraryBackup {
    pub format: String,
    pub version: u32,
    pub created_ms: u64,
    pub library: Library,
    pub radio: crate::radio::RadioLibrary,
    pub settings: Option<String>,
    pub session: Option<String>,
    pub bookmarks: Option<String>,
    pub lastfm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub podcasts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub podcast_state: Option<String>,
    #[serde(default, skip_serializing_if = "map_is_empty")]
    pub sessions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "map_is_empty")]
    pub assets: BTreeMap<String, String>,
}

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("backup");
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.tmp-{}-{sequence}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn atomic_write_text(path: &Path, text: &str) -> Result<(), String> {
    atomic_write_bytes(path, text.as_bytes())
}

fn read_first_text(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .map(|name| crate::paths::file(name))
        .find(|path| path.is_file())
        .and_then(|path| std::fs::read_to_string(&path).ok())
}

fn optional_destination(primary: &str, alternate: &str) -> PathBuf {
    let primary_path = crate::paths::file(primary);
    let alternate_path = crate::paths::file(alternate);
    if !primary_path.exists() && alternate_path.exists() {
        alternate_path
    } else {
        primary_path
    }
}

/// Drop secret-bearing lines (`sync_token`, Last.fm credentials) from settings text.
fn redact_settings(text: &str) -> String {
    text.lines()
        .filter(|line| {
            let key = line
                .split_once('\t')
                .or_else(|| line.split_once('='))
                .map(|(k, _)| k.trim().to_ascii_lowercase())
                .unwrap_or_default();
            !(key == "sync_token"
                || key.starts_with("lastfm")
                || key.contains("token")
                || key.contains("secret")
                || key.contains("password")
                || key.contains("api_key"))
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if cleaned.len() % 4 != 0 {
        return Err("invalid base64 length".to_string());
    }
    let decode = |byte: u8| -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    let chunks = cleaned.len() / 4;
    for (index, chunk) in cleaned.chunks_exact(4).enumerate() {
        let last = index + 1 == chunks;
        if chunk[0] == b'=' || chunk[1] == b'=' {
            return Err("invalid base64 padding".to_string());
        }
        let v0 = decode(chunk[0]).ok_or_else(|| "invalid base64 character".to_string())?;
        let v1 = decode(chunk[1]).ok_or_else(|| "invalid base64 character".to_string())?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 || pad3) && !last {
            return Err("invalid base64 padding".to_string());
        }
        if pad2 && !pad3 {
            return Err("invalid base64 padding".to_string());
        }
        out.push((v0 << 2) | (v1 >> 4));
        if !pad2 {
            let v2 = decode(chunk[2]).ok_or_else(|| "invalid base64 character".to_string())?;
            out.push((v1 << 4) | (v2 >> 2));
            if !pad3 {
                let v3 = decode(chunk[3]).ok_or_else(|| "invalid base64 character".to_string())?;
                out.push((v2 << 6) | v3);
            }
        }
    }
    Ok(out)
}

fn add_backup_asset(
    assets: &mut BTreeMap<String, String>,
    key: String,
    bytes: &[u8],
    used: &mut u64,
) -> Result<(), String> {
    let next = used
        .checked_add(bytes.len() as u64)
        .ok_or_else(|| "backup asset size overflow".to_string())?;
    if next > MAX_BACKUP_ASSET_BYTES {
        return Err(format!(
            "backup assets exceed {} MiB limit",
            MAX_BACKUP_ASSET_BYTES / (1024 * 1024)
        ));
    }
    *used = next;
    assets.insert(key, base64_encode(bytes));
    Ok(())
}

fn add_backup_file_asset(
    assets: &mut BTreeMap<String, String>,
    key: String,
    path: &Path,
    used: &mut u64,
) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Ok(());
    }
    let next = used
        .checked_add(meta.len())
        .ok_or_else(|| "backup asset size overflow".to_string())?;
    if next > MAX_BACKUP_ASSET_BYTES {
        return Err(format!(
            "backup assets exceed {} MiB limit",
            MAX_BACKUP_ASSET_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    add_backup_asset(assets, key, &bytes, used)
}

fn safe_track_asset_id(track: &Track) -> String {
    let id = track.id.trim();
    if !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        id.to_string()
    } else {
        track_id(&track.path)
    }
}

fn collect_audio_assets(
    library: &Library,
    assets: &mut BTreeMap<String, String>,
    used: &mut u64,
) -> Result<(), String> {
    for track in &library.tracks {
        let path = Path::new(&track.path);
        if !path.is_file() {
            continue;
        }
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .filter(|ext| !ext.is_empty())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let key = format!("audio/{}.{}", safe_track_asset_id(track), extension);
        add_backup_file_asset(assets, key, path, used)?;
    }
    Ok(())
}

fn collect_cache_assets(
    dir: &Path,
    rel: &Path,
    assets: &mut BTreeMap<String, String>,
    used: &mut u64,
    depth: usize,
) -> Result<(), String> {
    if depth > 8 {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name() else {
            continue;
        };
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel_path = if rel.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            rel.join(name)
        };
        if meta.is_dir() {
            collect_cache_assets(&path, &rel_path, assets, used, depth + 1)?;
        } else if meta.is_file() {
            let rel_text = rel_path
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if rel_text.is_empty() {
                continue;
            }
            let key = format!("caches/{rel_text}");
            add_backup_file_asset(assets, key, &path, used)?;
        }
    }
    Ok(())
}

fn collect_sessions(sessions: &mut BTreeMap<String, String>) {
    let dir = crate::paths::file("sessions");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    let suffix = crate::multitrack::SESSION_EXTENSION;
    for path in paths {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !name.ends_with(suffix) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            sessions.insert(name.to_string(), text);
        }
    }
}

/// Collect the current library, radio, settings, session, bookmarks, podcast
/// feeds and optional Last.fm state into a backup, optionally including audio,
/// caches and `.sgsession` files, and write it as JSON to `path`.
pub fn create_backup_with_options(
    path: &Path,
    options: BackupOptions,
) -> Result<LibraryBackup, String> {
    let settings = std::fs::read_to_string(crate::settings::path_from_env())
        .ok()
        .map(|text| {
            if options.include_secrets {
                text
            } else {
                redact_settings(&text)
            }
        });
    let library = Library::load(&Library::path());
    let mut assets = BTreeMap::new();
    let mut used = 0u64;
    if options.include_audio {
        collect_audio_assets(&library, &mut assets, &mut used)?;
    }
    if options.include_caches {
        collect_cache_assets(
            &crate::paths::cache_dir(),
            Path::new(""),
            &mut assets,
            &mut used,
            0,
        )?;
    }
    let mut sessions = BTreeMap::new();
    if options.include_sessions {
        collect_sessions(&mut sessions);
    }
    let backup = LibraryBackup {
        format: BACKUP_FORMAT.to_string(),
        version: BACKUP_VERSION,
        created_ms: now_millis(),
        library,
        radio: crate::radio::RadioLibrary::load(&crate::radio::RadioLibrary::path()),
        settings,
        session: read_first_text(&["session.json"]),
        bookmarks: read_first_text(&["bookmarks.json", "bookmarks.txt"]),
        lastfm: if options.include_secrets {
            read_first_text(&["lastfm.json", "lastfm.txt"])
        } else {
            None
        },
        podcasts: read_first_text(&["podcasts.json"]),
        podcast_state: read_first_text(&["podcast_state.json"]),
        sessions,
        assets,
    };
    let json = serde_json::to_string_pretty(&backup)
        .map_err(|e| format!("{}: cannot encode backup: {e}", path.display()))?;
    atomic_write_text(path, &json)?;
    Ok(backup)
}

/// Collect the current library, radio, settings, session, bookmarks and
/// optional Last.fm state into a backup and write it as JSON to `path`.
/// Without `include_secrets`, secret strings are omitted from the result.
pub fn create_backup(path: &Path, include_secrets: bool) -> Result<LibraryBackup, String> {
    create_backup_with_options(
        path,
        BackupOptions {
            include_secrets,
            ..BackupOptions::default()
        },
    )
}

fn safe_single_filename(name: &str) -> Result<&str, String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(format!("unsafe backup asset name: {name}"));
    }
    Ok(name)
}

fn safe_relative_path(rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() {
        return Err("empty backup asset path".to_string());
    }
    let mut out = PathBuf::new();
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(part) => out.push(part),
            _ => return Err(format!("unsafe backup asset path: {rel}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("unsafe backup asset path: {rel}"));
    }
    Ok(out)
}

fn restored_audio_track_path(backup: &LibraryBackup, filename: &str) -> Option<PathBuf> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|name| name.to_str())?;
    backup
        .library
        .tracks
        .iter()
        .find(|track| track.id == stem || track_id(&track.path) == stem)
        .map(|track| PathBuf::from(&track.path))
        .filter(|path| !path.as_os_str().is_empty())
}

fn write_restore_files(writes: &[(PathBuf, Vec<u8>)]) -> Result<(), String> {
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(writes.len());
    let result: Result<(), String> = (|| {
        for (path, bytes) in writes {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("restore");
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let tmp =
                path.with_file_name(format!(".{name}.restore-{}-{sequence}", std::process::id()));
            std::fs::write(&tmp, bytes).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("{}: {e}", path.display())
            })?;
            staged.push((tmp, path.clone()));
        }
        for (tmp, path) in &staged {
            std::fs::rename(tmp, path).map_err(|e| {
                let _ = std::fs::remove_file(tmp);
                format!("{}: {e}", path.display())
            })?;
        }
        Ok(())
    })();
    if result.is_err() {
        for (tmp, _) in &staged {
            let _ = std::fs::remove_file(tmp);
        }
    }
    result
}

/// Validate and restore a [`LibraryBackup`] file into the config dir.
///
/// When `options.include_audio`, `options.include_caches` or
/// `options.include_sessions` is set, matching assets from the backup are
/// restored atomically as well (`audio/<track_id>.<ext>` under the config dir
/// plus the original track path when it is still referenced, `caches/...`
/// under the cache dir, and `sessions/*.sgsession` under the config dir).
pub fn restore_backup_with_options(path: &Path, options: BackupOptions) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{}: cannot read backup: {e}", path.display()))?;
    let backup: LibraryBackup = serde_json::from_str(&text)
        .map_err(|e| format!("{}: cannot parse backup: {e}", path.display()))?;
    if !matches!(
        backup.format.as_str(),
        "soundgiraffe-backup" | "soundgiraffe" | "sg-backup"
    ) {
        return Err(format!(
            "{}: unsupported backup format '{}'",
            path.display(),
            backup.format
        ));
    }
    if backup.version != BACKUP_VERSION {
        return Err(format!(
            "{}: unsupported backup version {}",
            path.display(),
            backup.version
        ));
    }

    let mut writes: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    writes.push((
        Library::path(),
        serde_json::to_string(&backup.library)
            .map_err(|e| format!("library.json: cannot encode: {e}"))?
            .into_bytes(),
    ));
    writes.push((
        crate::radio::RadioLibrary::path(),
        serde_json::to_string_pretty(&backup.radio)
            .map_err(|e| format!("radio.json: cannot encode: {e}"))?
            .into_bytes(),
    ));
    if let Some(settings) = &backup.settings {
        let settings = if options.include_secrets {
            settings.clone()
        } else {
            redact_settings(settings)
        };
        writes.push((crate::settings::path_from_env(), settings.into_bytes()));
    }
    if let Some(session) = &backup.session {
        writes.push((crate::session::path(), session.as_bytes().to_vec()));
    }
    if let Some(bookmarks) = &backup.bookmarks {
        writes.push((
            optional_destination("bookmarks.json", "bookmarks.txt"),
            bookmarks.as_bytes().to_vec(),
        ));
    }
    if options.include_secrets
        && let Some(lastfm) = &backup.lastfm
    {
        writes.push((
            optional_destination("lastfm.json", "lastfm.txt"),
            lastfm.as_bytes().to_vec(),
        ));
    }
    if let Some(podcasts) = &backup.podcasts {
        writes.push((
            crate::paths::file("podcasts.json"),
            podcasts.as_bytes().to_vec(),
        ));
    }
    if let Some(podcast_state) = &backup.podcast_state {
        writes.push((
            crate::paths::file("podcast_state.json"),
            podcast_state.as_bytes().to_vec(),
        ));
    }
    if options.include_sessions {
        for (name, text) in &backup.sessions {
            let filename = safe_single_filename(name)?;
            writes.push((
                crate::paths::file("sessions").join(filename),
                text.as_bytes().to_vec(),
            ));
        }
    }
    let mut decoded_total = 0u64;
    for (key, encoded) in &backup.assets {
        if let Some(filename) = key.strip_prefix("audio/") {
            if !options.include_audio {
                continue;
            }
            let filename = safe_single_filename(filename)?;
            let data = base64_decode(encoded).map_err(|e| format!("{key}: {e}"))?;
            decoded_total = decoded_total
                .checked_add(data.len() as u64)
                .ok_or_else(|| "backup assets size overflow".to_string())?;
            if decoded_total > MAX_BACKUP_ASSET_BYTES {
                return Err(format!(
                    "backup assets exceed {} MiB limit",
                    MAX_BACKUP_ASSET_BYTES / (1024 * 1024)
                ));
            }
            let archive_path = crate::paths::config_dir().join("audio").join(filename);
            if let Some(track_path) = restored_audio_track_path(&backup, filename)
                && track_path != archive_path
            {
                writes.push((track_path, data.clone()));
            }
            writes.push((archive_path, data));
        } else if let Some(rel) = key
            .strip_prefix("caches/")
            .or_else(|| key.strip_prefix("cache/"))
        {
            if !options.include_caches {
                continue;
            }
            let rel_path = safe_relative_path(rel)?;
            let data = base64_decode(encoded).map_err(|e| format!("{key}: {e}"))?;
            decoded_total = decoded_total
                .checked_add(data.len() as u64)
                .ok_or_else(|| "backup assets size overflow".to_string())?;
            if decoded_total > MAX_BACKUP_ASSET_BYTES {
                return Err(format!(
                    "backup assets exceed {} MiB limit",
                    MAX_BACKUP_ASSET_BYTES / (1024 * 1024)
                ));
            }
            writes.push((crate::paths::cache_dir().join(rel_path), data));
        }
    }
    write_restore_files(&writes)
}

/// Validate and atomically restore a [`LibraryBackup`] file into the config dir.
pub fn restore_backup(path: &Path) -> Result<(), String> {
    restore_backup_with_options(
        path,
        BackupOptions {
            include_secrets: true,
            include_audio: true,
            include_caches: true,
            include_sessions: true,
        },
    )
}

pub fn is_audio_file(path: &Path) -> bool {
    crate::formats::for_path(path).is_some()
}

/// Stable, filesystem-safe identifier derived from a path string.
pub fn track_id(path: &str) -> String {
    let normalised = path.replace('\\', "/");
    let mut h: u64 = 0xcbf29ce484222325;
    for b in normalised.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", h)
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn first_string(tag: &lofty::tag::Tag, keys: &[ItemKey]) -> Option<String> {
    for key in keys {
        if let Some(s) = tag.get_string(*key)
            && !s.trim().is_empty()
        {
            return Some(s.trim().to_string());
        }
    }
    None
}

fn leading_number(s: &str) -> u32 {
    s.trim()
        .split('/')
        .next()
        .unwrap_or("")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

fn first_year(s: &str) -> u32 {
    s.chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .get(..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or(0)
}

const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;

fn lrc_sidecar(path: &Path) -> String {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return String::new();
    };
    let lrc = path.with_file_name(format!("{stem}.lrc"));
    let Ok(bytes) = std::fs::read(lrc) else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    text.strip_prefix('\u{FEFF}').unwrap_or(&text).to_string()
}

fn choose_lyrics(tag: Option<String>, sidecar: &str) -> Option<String> {
    let sidecar = sidecar.trim();
    let tag = tag.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if sidecar.is_empty() {
        return tag;
    }
    match tag {
        None => Some(sidecar.to_string()),
        Some(tag) => {
            let sidecar_synced = crate::web::parse_lrc(sidecar).len() >= 2;
            let tag_synced = crate::web::parse_lrc(&tag).len() >= 2;
            if sidecar_synced && !tag_synced || sidecar.len() >= tag.len() {
                Some(sidecar.to_string())
            } else {
                Some(tag)
            }
        }
    }
}

fn cover_extension(data: &[u8], mime: Option<&str>) -> &'static str {
    match mime {
        Some("image/png") => return "png",
        Some("image/webp") => return "webp",
        _ => {}
    }
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "png"
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "webp"
    } else {
        "jpg"
    }
}

fn save_cover(track_id: &str, tag: &lofty::tag::Tag) -> Option<String> {
    let picture = tag.pictures().first()?;
    let data = picture.data();
    if data.is_empty() || data.len() > MAX_COVER_BYTES {
        return None;
    }
    let ext = cover_extension(data, picture.mime_type().map(|m| m.as_str()));
    let dir = crate::paths::cache_dir().join("covers");
    let path = dir.join(format!("{track_id}.{ext}"));
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.is_file()
        && meta.len() > 0
        && meta.len() == data.len() as u64
        && crate::web::cache_is_fresh(track_id, "embedded", crate::web::cache_ttl())
    {
        return Some(path.to_string_lossy().into_owned());
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, data).ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// Read tags for one file, preserving caller-owned state when `previous` is given.
pub fn read_track(path: &Path, previous: Option<&Track>) -> Result<Track, String> {
    let path_str = path.to_string_lossy().into_owned();
    let id = track_id(&path_str);
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let tagged = lofty::read_from_path(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let tag = tagged.primary_tag();
    let duration_ms = tagged.properties().duration().as_millis() as u64;
    let lofty_rating = tag.and_then(|tag| tag.ratings().next().map(|popm| popm.rating as u8));

    let (title, artist, album_artist, album, genre, year, track_no, disc, lyrics, comment, cover) =
        match tag {
            Some(tag) => (
                first_string(tag, &[ItemKey::TrackTitle]),
                first_string(tag, &[ItemKey::TrackArtist]),
                first_string(tag, &[ItemKey::AlbumArtist]),
                first_string(tag, &[ItemKey::AlbumTitle]),
                first_string(tag, &[ItemKey::Genre]),
                first_string(
                    tag,
                    &[ItemKey::Year, ItemKey::RecordingDate, ItemKey::ReleaseDate],
                )
                .as_deref()
                .map(first_year)
                .unwrap_or(0),
                first_string(tag, &[ItemKey::TrackNumber])
                    .as_deref()
                    .map(leading_number)
                    .unwrap_or(0),
                first_string(tag, &[ItemKey::DiscNumber])
                    .as_deref()
                    .map(leading_number)
                    .unwrap_or(1),
                first_string(tag, &[ItemKey::Lyrics, ItemKey::UnsyncLyrics]),
                first_string(tag, &[ItemKey::Comment]),
                save_cover(&id, tag),
            ),
            None => (None, None, None, None, None, 0, 0, 1, None, None, None),
        };

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();
    let sidecar = lrc_sidecar(path);
    let id3 = crate::id3::read_file(path).ok();
    let tag_lyrics = lyrics.or_else(|| id3.as_ref().and_then(|t| t.lyrics.clone()));
    let imported_rating = lofty_rating
        .or_else(|| id3.as_ref().and_then(|t| t.rating))
        .unwrap_or(0);
    Ok(Track {
        id,
        path: path_str,
        title: title.unwrap_or(stem),
        artist: artist.unwrap_or_default(),
        album_artist: album_artist.unwrap_or_default(),
        album: album.unwrap_or_default(),
        genre: genre.unwrap_or_default(),
        year,
        track: track_no,
        disc,
        duration_ms,
        size_bytes: meta.len(),
        rating: previous.map(|t| t.rating).unwrap_or(imported_rating).min(5),
        play_count: previous.map(|t| t.play_count).unwrap_or(0),
        last_played: previous.map(|t| t.last_played).unwrap_or(0),
        lyrics: choose_lyrics(tag_lyrics, &sidecar)
            .or_else(|| previous.map(|t| t.lyrics.clone()))
            .unwrap_or_default(),
        comment: comment.unwrap_or_default(),
        cover_path: cover.or_else(|| previous.and_then(|t| t.cover_path.clone())),
    })
}

impl Library {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn path() -> PathBuf {
        crate::paths::file("library.json")
    }

    pub fn track_by_id(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_by_id_mut(&mut self, id: &str) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// Recursively scan `folders` together with every folder already in the
    /// library, add new files, refresh changed tags and prune missing files.
    pub fn scan_folders(&mut self, folders: &[String]) -> ScanReport {
        let mut report = ScanReport::default();
        let mut all_folders: Vec<String> = self.folders.clone();
        for folder in folders {
            if !all_folders.contains(folder) {
                all_folders.push(folder.clone());
            }
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        for folder in &all_folders {
            collect_audio(Path::new(folder), &mut paths, &mut report.errors, 0);
        }
        let found: HashMap<String, PathBuf> = paths
            .iter()
            .map(|p| (track_id(&p.to_string_lossy()), p.clone()))
            .collect();
        let existing: HashMap<String, Track> = self
            .tracks
            .iter()
            .map(|t| (t.id.clone(), t.clone()))
            .collect();

        let mut scanned = Vec::with_capacity(paths.len());
        for (id, path) in &found {
            match read_track(path, existing.get(id)) {
                Ok(track) => scanned.push(track),
                Err(e) => report.errors.push(e),
            }
        }

        report.added = scanned
            .iter()
            .filter(|t| !existing.contains_key(&t.id))
            .count();
        report.updated = scanned
            .iter()
            .filter(|t| existing.get(&t.id).is_some_and(|old| old != *t))
            .count();
        report.removed = existing
            .keys()
            .filter(|id| !found.contains_key(*id))
            .count();

        scanned.sort_by(|a, b| a.path.cmp(&b.path));
        self.tracks = scanned;
        let ids: BTreeSet<&str> = self.tracks.iter().map(|t| t.id.as_str()).collect();
        for playlist in &mut self.playlists {
            playlist.track_ids.retain(|id| ids.contains(id.as_str()));
        }
        self.folders = all_folders;
        report
    }

    pub fn add_folder(&mut self, folder: &str) -> ScanReport {
        let mut folders = self.folders.clone();
        folders.push(folder.to_string());
        self.scan_folders(&folders)
    }

    pub fn remove_folder(&mut self, folder: &str) -> ScanReport {
        self.folders.retain(|f| f != folder);
        let remaining = self.folders.clone();
        self.scan_folders(&remaining)
    }

    pub fn create_playlist(&mut self, name: &str, ids: Vec<String>) -> String {
        let id = format!(
            "pl-{:08x}",
            now_secs() as u32 ^ (self.playlists.len() as u32)
        );
        self.playlists.push(Playlist {
            id,
            name: name.to_string(),
            track_ids: ids,
            auto: None,
        });
        self.playlists.last().unwrap().id.clone()
    }

    pub fn create_autoplaylist(&mut self, name: &str, rules: AutoPlaylist) -> String {
        let id = format!(
            "ap-{:08x}",
            now_secs() as u32 ^ (self.playlists.len() as u32)
        );
        self.playlists.push(Playlist {
            id,
            name: name.to_string(),
            track_ids: Vec::new(),
            auto: Some(rules),
        });
        self.playlists.last().unwrap().id.clone()
    }

    pub fn delete_playlist(&mut self, id: &str) {
        self.playlists.retain(|p| p.id != id);
    }

    pub fn playlist_track_ids(&self, playlist: &Playlist) -> Vec<String> {
        if let Some(rules) = &playlist.auto {
            self.tracks
                .iter()
                .filter(|t| rules.matches(t))
                .map(|t| t.id.clone())
                .collect()
        } else {
            playlist.track_ids.clone()
        }
    }

    pub fn all_tracks(&self) -> Vec<&Track> {
        self.tracks.iter().collect()
    }

    pub fn sorted_tracks(&self, sort: SortKey, ascending: bool) -> Vec<&Track> {
        let mut tracks: Vec<&Track> = self.tracks.iter().collect();
        let key = |t: &&Track| match sort {
            SortKey::Title => t.display_title().to_lowercase(),
            SortKey::Artist => t.display_artist().to_lowercase(),
            SortKey::Album => t.display_album().to_lowercase(),
            SortKey::Genre => t.genre.to_lowercase(),
            SortKey::Year => t.year.to_string(),
            SortKey::Rating => t.rating.to_string(),
            SortKey::Duration => format!("{:020}", t.duration_ms),
            SortKey::PlayCount => format!("{:020}", t.play_count),
            SortKey::Path => t.path.clone(),
        };
        tracks.sort_by_cached_key(key);
        if !ascending {
            tracks.reverse();
        }
        tracks
    }

    pub fn artists(&self) -> Vec<String> {
        self.group_values(|t| {
            if t.artist.is_empty() {
                "Unknown artist"
            } else {
                &t.artist
            }
            .to_string()
        })
    }

    pub fn albums(&self) -> Vec<String> {
        self.group_values(|t| {
            if t.album.is_empty() {
                "Unknown album"
            } else {
                &t.album
            }
            .to_string()
        })
    }

    pub fn genres(&self) -> Vec<String> {
        self.group_values(|t| {
            if t.genre.is_empty() {
                "Unknown genre"
            } else {
                &t.genre
            }
            .to_string()
        })
    }

    fn group_values(&self, key: impl Fn(&Track) -> String) -> Vec<String> {
        let mut map: BTreeMap<String, usize> = BTreeMap::new();
        for t in &self.tracks {
            *map.entry(key(t)).or_insert(0) += 1;
        }
        let mut out: Vec<String> = map.into_iter().map(|(k, _)| k).collect();
        out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        out
    }

    pub fn export_m3u(&self, ids: &[String], playlist_name: &str) -> String {
        let mut out = String::from("#EXTM3U\n");
        out.push_str(&format!("#PLAYLIST:{playlist_name}\n"));
        for id in ids {
            if let Some(t) = self.track_by_id(id) {
                let artist = if t.artist.is_empty() {
                    "Unknown"
                } else {
                    &t.artist
                };
                let seconds = t.duration_ms / 1000;
                out.push_str(&format!(
                    "#EXTINF:{seconds},{artist} - {}\n",
                    t.display_title()
                ));
                out.push_str(&t.path);
                out.push('\n');
            }
        }
        out
    }

    /// Import an M3U/M3U8 playlist, resolving relative paths against `base_dir`.
    pub fn import_m3u(&mut self, text: &str, base_dir: &Path) -> (String, Vec<String>) {
        let mut name = Path::new(base_dir)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported")
            .to_string();
        let mut ids = Vec::new();
        let mut pending_title: Option<String> = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
                    if !rest.is_empty() {
                        name = rest.to_string();
                    }
                } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
                    pending_title = rest.split_once(',').map(|(_, title)| title.to_string());
                }
                continue;
            }
            let path = Path::new(line);
            let full = if path.is_absolute() {
                path.to_path_buf()
            } else {
                base_dir.join(path)
            };
            let key = track_id(&full.to_string_lossy());
            if self.track_by_id(&key).is_none() && is_audio_file(&full) {
                if let Ok(track) = read_track(&full, None) {
                    self.tracks.push(track);
                }
            }
            if let Some(track) = self.track_by_id(&key) {
                if let Some(title) = pending_title.take()
                    && track.title.is_empty()
                    && let Some(t) = self.track_by_id_mut(&key)
                {
                    t.title = title;
                }
                ids.push(key);
            }
        }
        (name, ids)
    }

    /// Render a destination path for one track using `<Artist>`, `<Album>`,
    /// `<Title>`, `<Track>`, `<Year>`, `<Genre>` and `<Disc>` placeholders.
    pub fn organize_path(template: &str, track: &Track) -> String {
        let sanitize = |s: &str| -> String {
            s.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
                .trim()
                .to_string()
        };
        let track_no = if track.track > 0 {
            format!("{:02}", track.track)
        } else {
            String::new()
        };
        let mut result = template.replace("<Artist>", &sanitize(track.display_artist()));
        result = result.replace("<AlbumArtist>", &sanitize(&track.album_artist));
        result = result.replace("<Album>", &sanitize(track.display_album()));
        result = result.replace("<Title>", &sanitize(track.display_title()));
        result = result.replace("<Track>", &track_no);
        result = result.replace("<Year>", &track.year.to_string());
        result = result.replace("<Genre>", &sanitize(&track.genre));
        result = result.replace("<Disc>", &track.disc.to_string());
        result
    }

    fn organize_destination(template: &str, track: &Track) -> PathBuf {
        let src = Path::new(&track.path);
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("mp3");
        let mut dest = PathBuf::from(Self::organize_path(template, track));
        let needs_extension = dest
            .file_name()
            .is_some_and(|name| Path::new(name).extension().is_none());
        if needs_extension {
            let file_name = dest
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            dest.set_file_name(format!("{file_name}.{ext}"));
        }
        dest
    }

    /// Build a collision-free move plan including `.lrc` sidecars.
    pub fn organize_plan(
        &self,
        template: &str,
        ids: &[String],
    ) -> Result<Vec<OrganizeItem>, String> {
        if template.trim().is_empty() {
            return Err("organize template is empty".to_string());
        }
        let mut reserved: BTreeSet<PathBuf> = BTreeSet::new();
        let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
        let mut out = Vec::new();
        for id in ids {
            if !seen_ids.insert(id.as_str()) {
                continue;
            }
            let Some(track) = self.track_by_id(id) else {
                continue;
            };
            let source = PathBuf::from(&track.path);
            let base = Self::organize_destination(template, track);
            let sidecar_source = lrc_sidecar_path(&source).filter(|path| path.is_file());
            let mut attempt = 0usize;
            loop {
                if attempt > 10_000 {
                    return Err(format!(
                        "could not find a free destination for {}",
                        source.display()
                    ));
                }
                let candidate = numbered_destination(&base, attempt);
                let candidate_sidecar = sidecar_source
                    .as_ref()
                    .map(|_| candidate.with_extension("lrc"));
                let destination_conflict = candidate != source && candidate.exists();
                let sidecar_conflict = match (&sidecar_source, &candidate_sidecar) {
                    (Some(src), Some(dst)) => *dst != *src && dst.exists(),
                    _ => false,
                };
                let reserved_conflict = reserved.contains(&candidate)
                    || candidate_sidecar
                        .as_ref()
                        .is_some_and(|path| reserved.contains(path));
                if !destination_conflict && !sidecar_conflict && !reserved_conflict {
                    reserved.insert(candidate.clone());
                    if let Some(sidecar) = &candidate_sidecar {
                        reserved.insert(sidecar.clone());
                    }
                    out.push(OrganizeItem {
                        source: source.clone(),
                        destination: candidate,
                        sidecar: sidecar_source.clone().zip(candidate_sidecar),
                    });
                    break;
                }
                attempt += 1;
            }
        }
        Ok(out)
    }

    /// Move planned files and sidecars, rolling back earlier moves on failure.
    pub fn execute_organize(&mut self, items: &[OrganizeItem]) -> Result<OrganizeReport, String> {
        let mut report = OrganizeReport::default();
        let mut moved_files: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut audio_moves: Vec<(PathBuf, PathBuf)> = Vec::new();
        let outcome: Result<(), String> = (|| {
            for item in items {
                if item.source == item.destination
                    || !item.source.is_file()
                    || item.destination.exists()
                {
                    report.skipped += 1;
                    continue;
                }
                move_file_checked(&item.source, &item.destination, &mut moved_files)?;
                if let Some((sidecar_source, sidecar_destination)) = &item.sidecar {
                    if sidecar_source != sidecar_destination
                        && sidecar_source.is_file()
                        && !sidecar_destination.exists()
                    {
                        move_file_checked(sidecar_source, sidecar_destination, &mut moved_files)?;
                        report.sidecars_moved += 1;
                    }
                }
                report.moved += 1;
                audio_moves.push((item.source.clone(), item.destination.clone()));
            }
            Ok(())
        })();
        if let Err(error) = outcome {
            let mut rollback_errors = Vec::new();
            for (from, to) in moved_files.into_iter().rev() {
                if let Some(parent) = from.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(err) = std::fs::rename(&to, &from) {
                    rollback_errors.push(format!("{}: {err}", to.display()));
                }
            }
            if rollback_errors.is_empty() {
                return Err(error);
            }
            return Err(format!(
                "{error}; rollback failed: {}",
                rollback_errors.join("; ")
            ));
        }

        let mut renamed_ids = Vec::new();
        for (from, to) in &audio_moves {
            let from_text = from.to_string_lossy();
            let to_text = to.to_string_lossy();
            let old_id = track_id(&from_text);
            let new_id = track_id(&to_text);
            let mut updated = false;
            if let Some(track) = self
                .tracks
                .iter_mut()
                .find(|track| track.path == from_text.as_ref() || track.id == old_id)
            {
                track.path = to_text.into_owned();
                track.id = new_id.clone();
                updated = true;
            }
            if updated {
                renamed_ids.push((old_id, new_id));
            }
        }
        if !renamed_ids.is_empty() {
            for playlist in &mut self.playlists {
                for (old_id, new_id) in &renamed_ids {
                    for track_id_value in &mut playlist.track_ids {
                        if track_id_value == old_id {
                            *track_id_value = new_id.clone();
                        }
                    }
                }
            }
            let bookmark_path = crate::bookmarks::BookmarkStore::path();
            if bookmark_path.is_file() {
                let mut store = crate::bookmarks::BookmarkStore::load(&bookmark_path);
                let mut changed = false;
                for bookmark in &mut store.bookmarks {
                    for (old_id, new_id) in &renamed_ids {
                        if bookmark.track_id == *old_id {
                            bookmark.track_id = new_id.clone();
                            changed = true;
                        }
                    }
                }
                if changed {
                    let _ = store.save(&bookmark_path);
                }
            }
        }
        Ok(report)
    }

    /// Compute `(source, destination)` pairs without touching the filesystem.
    pub fn organize_preview(&self, template: &str, ids: &[String]) -> Vec<(PathBuf, PathBuf)> {
        self.organize_plan(template, ids)
            .map(|items| {
                items
                    .into_iter()
                    .map(|item| (item.source, item.destination))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn lrc_sidecar_path(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    Some(path.with_file_name(format!("{stem}.lrc")))
}

fn numbered_destination(path: &Path, attempt: usize) -> PathBuf {
    if attempt == 0 {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().into_owned())
        .filter(|ext| !ext.is_empty());
    let name = match extension {
        Some(ext) => format!("{stem} ({attempt}).{ext}"),
        None => format!("{stem} ({attempt})"),
    };
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

fn move_file_checked(
    from: &Path,
    to: &Path,
    moved: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    if let Some(parent) = to.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::rename(from, to)
        .map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))?;
    moved.push((from.to_path_buf(), to.to_path_buf()));
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Title,
    Artist,
    Album,
    Genre,
    Year,
    Rating,
    Duration,
    PlayCount,
    Path,
}

const MAX_SCAN_DEPTH: usize = 12;
const MAX_SCAN_FILES: usize = 100_000;

fn collect_audio(dir: &Path, out: &mut Vec<PathBuf>, errors: &mut Vec<String>, depth: usize) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        errors.push(format!("{}: cannot read directory", dir.display()));
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_audio(&path, out, errors, depth + 1);
        } else if meta.is_file() && is_audio_file(&path) {
            out.push(path);
        }
    }
}

pub fn format_duration(ms: u64) -> String {
    let total = ms / 1000;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
