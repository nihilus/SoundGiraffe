//! USB/MTP folder-bundle sync.
//!
//! A bundle is a plain directory that can be copied to or from a USB mass
//! storage device or an MTP share:
//!
//! - `<dir>/soundgiraffe-sync.json`: [`UsbManifest`], version 1
//! - `<dir>/audio/<file>`: audio payloads, keyed by track id in the manifest
//! - `<dir>/playlists/<safe-id>.sgpl`: native `.sgpl` playlists with metadata
//!
//! The metadata and playlist formats match the Wi-Fi sync API so both
//! transports exchange the same library representation. Imports merge with
//! last-write-wins conflict resolution driven by millisecond revisions.
//!
//! Export skips missing or oversized audio files, still writes a valid manifest
//! for the files that succeeded, and returns the collected errors joined into
//! one message. Import collects per-item failures in [`UsbImportReport::errors`]
//! and rejects malformed or unsafe manifests before changing the library.

use crate::library::{AutoPlaylist, Library, Playlist, Track};
use crate::radio::{RadioLibrary, Station};
use crate::sgpl::{Rule, RuleSet, SGPL_FORMAT, SGPL_VERSION, SgplEntry, SgplPlaylist};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BUNDLE_VERSION: u32 = 1;
pub const BUNDLE_LAYOUT_VERSION: u32 = 1;
pub const MANIFEST_NAME: &str = "soundgiraffe-sync.json";
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

pub type RadioStation = Station;

const MAX_AUDIO_BYTES: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PLAYLIST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_REVISIONS_BYTES: u64 = 1024 * 1024;
const COPY_CHUNK_BYTES: usize = 64 * 1024;
const MAX_NAME_LEN: usize = 128;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct UsbManifest {
    pub version: u32,
    /// Bundle directory layout, matching the Android `UsbSyncManager` layout.
    pub layout_version: u32,
    pub device_id: String,
    pub created_ms: u64,
    pub revisions: BTreeMap<String, u64>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<SgplPlaylist>,
    pub stations: Vec<RadioStation>,
    /// Track id to relative filename inside `audio/`.
    pub files: BTreeMap<String, String>,
    /// MD5 over the canonical manifest payload (excluding `md5` and the
    /// operational `revisions` timestamps). Empty on legacy bundles that
    /// predate integrity checking.
    pub md5: String,
}

impl Default for UsbManifest {
    fn default() -> Self {
        Self {
            version: 0,
            layout_version: BUNDLE_LAYOUT_VERSION,
            device_id: String::new(),
            created_ms: 0,
            revisions: BTreeMap::new(),
            tracks: Vec::new(),
            playlists: Vec::new(),
            stations: Vec::new(),
            files: BTreeMap::new(),
            md5: String::new(),
        }
    }
}

#[derive(Serialize)]
struct CanonicalManifest<'a> {
    version: u32,
    layout_version: u32,
    device_id: &'a str,
    created_ms: u64,
    tracks: &'a [Track],
    playlists: &'a [SgplPlaylist],
    stations: &'a [RadioStation],
    files: &'a BTreeMap<String, String>,
}

fn md5_hex(bytes: &[u8]) -> String {
    let digest = Md5::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(HEX_DIGITS[usize::from(byte >> 4)] as char);
        out.push(HEX_DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

/// Compute the lowercase MD5 checksum of the canonical manifest content.
/// The checksum covers the format/layout versions, device/created metadata,
/// tracks, playlists, stations and `files`; `md5` itself and volatile
/// `revisions` timestamps are excluded so LWW revision updates stay compatible.
pub fn manifest_md5(manifest: &UsbManifest) -> String {
    let canonical = CanonicalManifest {
        version: manifest.version,
        layout_version: manifest.layout_version,
        device_id: &manifest.device_id,
        created_ms: manifest.created_ms,
        tracks: &manifest.tracks,
        playlists: &manifest.playlists,
        stations: &manifest.stations,
        files: &manifest.files,
    };
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    md5_hex(&bytes)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsbImportReport {
    pub tracks_added: usize,
    pub tracks_updated: usize,
    pub files_copied: usize,
    pub playlists_merged: usize,
    pub stations_merged: usize,
    pub conflicts: usize,
    pub errors: Vec<String>,
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_safe_segment(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_NAME_LEN
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn sanitize_segment(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars().take(MAX_NAME_LEN) {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    let out = out.trim_matches('_');
    if out.is_empty() {
        "item".to_string()
    } else {
        out.to_string()
    }
}

fn safe_rel_filename(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err("invalid filename length".to_string());
    }
    if name.starts_with('.') || name.contains("..") || Path::new(name).is_absolute() {
        return Err("path traversal in filename".to_string());
    }
    if name
        .bytes()
        .any(|b| !b.is_ascii_alphanumeric() && !matches!(b, b'.' | b'-' | b'_'))
    {
        return Err("unsafe characters in filename".to_string());
    }
    Ok(())
}

fn safe_track_key(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_NAME_LEN
        && !id.contains("..")
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains('\0')
        && !Path::new(id).is_absolute()
}

fn temp_path(dest: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = dest.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    dest.with_file_name(format!(".{name}.tmp-{}-{seq}", std::process::id()))
}

fn atomic_rename(tmp: &Path, dest: &Path) -> Result<(), String> {
    match fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(e) if dest.exists() => {
            fs::remove_file(dest).map_err(|_| format!("{}: {e}", dest.display()))?;
            fs::rename(tmp, dest).map_err(|e| format!("{}: {e}", dest.display()))
        }
        Err(e) => Err(format!("{}: {e}", dest.display())),
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = temp_path(path);
    let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    file.write_all(bytes)
        .and_then(|_| file.flush())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    drop(file);
    atomic_rename(&tmp, path)
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > limit {
        return Err(format!("{}: exceeds {limit} byte limit", path.display()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{}: exceeds {limit} byte limit", path.display()));
    }
    Ok(bytes)
}

fn check_source_audio(path: &Path) -> Result<u64, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    if meta.len() > MAX_AUDIO_BYTES {
        return Err(format!("{}: exceeds 256 MiB limit", path.display()));
    }
    Ok(meta.len())
}

fn check_bundle_audio(path: &Path) -> Result<u64, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    if meta.len() > MAX_AUDIO_BYTES {
        return Err(format!("{}: exceeds 256 MiB limit", path.display()));
    }
    Ok(meta.len())
}

fn copy_bounded(src: &Path, dest: &Path) -> Result<u64, String> {
    let mut reader = File::open(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let tmp = temp_path(dest);
    let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let mut buf = [0u8; COPY_CHUNK_BYTES];
    let mut total = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("{}: {e}", src.display()))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_AUDIO_BYTES {
            drop(file);
            let _ = fs::remove_file(&tmp);
            return Err(format!("{}: exceeds 256 MiB limit", src.display()));
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    file.flush()
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    drop(file);
    atomic_rename(&tmp, dest)?;
    Ok(total)
}

fn files_equal(a: &Path, b: &Path) -> bool {
    let (Ok(meta_a), Ok(meta_b)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if meta_a.len() != meta_b.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let mut ba = [0u8; COPY_CHUNK_BYTES];
    let mut bb = [0u8; COPY_CHUNK_BYTES];
    loop {
        match (fa.read(&mut ba), fb.read(&mut bb)) {
            (Ok(0), Ok(0)) => return true,
            (Ok(na), Ok(nb)) if na == nb && ba[..na] == bb[..nb] => {}
            _ => return false,
        }
    }
}

fn revisions_path() -> PathBuf {
    crate::paths::config_dir().join("usb_sync_revisions.json")
}

fn load_revisions() -> BTreeMap<String, u64> {
    read_bounded(&revisions_path(), MAX_REVISIONS_BYTES)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_revisions(revisions: &BTreeMap<String, u64>) -> Result<(), String> {
    let bytes = serde_json::to_vec(revisions).map_err(|e| e.to_string())?;
    atomic_write(&revisions_path(), &bytes)
}

fn config_playlist_path(config: &Path, id: &str) -> Option<PathBuf> {
    if !is_safe_segment(id) {
        return None;
    }
    Some(config.join("playlists").join(format!("{id}.sgpl")))
}

fn config_playlist_modified_ms(config: &Path, id: &str) -> u64 {
    config_playlist_path(config, id)
        .and_then(|path| read_bounded(&path, MAX_PLAYLIST_BYTES).ok())
        .and_then(|bytes| serde_json::from_slice::<SgplPlaylist>(&bytes).ok())
        .map(|sgpl| sgpl.modified_ms)
        .unwrap_or(0)
}

fn save_config_playlist(config: &Path, sgpl: &SgplPlaylist) -> Result<(), String> {
    let path = config_playlist_path(config, &sgpl.id)
        .ok_or_else(|| format!("unsafe playlist id: {}", sgpl.id))?;
    atomic_write(&path, sgpl.to_json().as_bytes())
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join(MANIFEST_NAME)
}

fn read_manifest(dir: &Path) -> Result<UsbManifest, String> {
    let path = manifest_path(dir);
    let bytes = read_bounded(&path, MAX_MANIFEST_BYTES)?;
    let manifest: UsbManifest =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if manifest.version != BUNDLE_VERSION {
        return Err(format!(
            "unsupported bundle version {}; expected {BUNDLE_VERSION}",
            manifest.version
        ));
    }
    if manifest.layout_version != BUNDLE_LAYOUT_VERSION {
        return Err(format!(
            "unsupported bundle layout version {}; expected {BUNDLE_LAYOUT_VERSION}",
            manifest.layout_version
        ));
    }
    for (id, name) in &manifest.files {
        if !safe_track_key(id) {
            return Err(format!("unsafe track id in manifest: {id}"));
        }
        safe_rel_filename(name).map_err(|e| format!("unsafe audio path for track {id}: {e}"))?;
    }
    for sgpl in &manifest.playlists {
        if !is_safe_segment(&sgpl.id) {
            return Err(format!("unsafe playlist id in manifest: {}", sgpl.id));
        }
    }
    if !manifest.md5.is_empty() {
        let expected = manifest_md5(&manifest);
        if !expected.eq_ignore_ascii_case(&manifest.md5) {
            return Err(format!(
                "manifest md5 checksum mismatch: expected {expected}, got {}",
                manifest.md5
            ));
        }
    }
    Ok(manifest)
}

fn read_bundle_playlist(path: &Path) -> Result<SgplPlaylist, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    let bytes = read_bounded(path, MAX_PLAYLIST_BYTES)?;
    let text = String::from_utf8_lossy(&bytes);
    SgplPlaylist::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn enrich_entry(entry: &mut SgplEntry, track: &Track) {
    entry.rating = track.rating;
    entry.play_count = track.play_count;
    if entry.notes.is_none() && !track.comment.is_empty() {
        entry.notes = Some(track.comment.clone());
    }
    if entry.mood.is_none() && !track.genre.is_empty() {
        entry.mood = Some(track.genre.clone());
    }
    if entry.tags.is_empty() && !track.genre.is_empty() {
        entry.tags.push(track.genre.clone());
    }
    if track.year > 0 {
        entry
            .custom
            .entry("year".to_string())
            .or_insert_with(|| track.year.to_string());
    }
    if track.last_played > 0 {
        entry
            .custom
            .entry("last_played".to_string())
            .or_insert_with(|| track.last_played.to_string());
    }
    if !track.lyrics.is_empty() {
        entry
            .custom
            .entry("lyrics".to_string())
            .or_insert_with(|| track.lyrics.clone());
    }
}

fn playlist_to_sgpl(
    library: &Library,
    playlist: &Playlist,
    device_id: &str,
    now: u64,
) -> SgplPlaylist {
    let mut sgpl = SgplPlaylist::from_library_playlist(library, playlist);
    sgpl.format = SGPL_FORMAT.to_string();
    sgpl.version = SGPL_VERSION;
    sgpl.id = playlist.id.clone();
    sgpl.name = playlist.name.clone();
    for entry in &mut sgpl.entries {
        if let Some(track) = library.track_by_id(&entry.track_id) {
            enrich_entry(entry, track);
        }
    }
    sgpl.metadata
        .insert("source".to_string(), "usb".to_string());
    if !device_id.trim().is_empty() {
        sgpl.metadata
            .insert("device_id".to_string(), device_id.trim().to_string());
    }
    if sgpl.created_ms == 0 {
        sgpl.created_ms = now;
    }
    if sgpl.modified_ms == 0 {
        sgpl.modified_ms = sgpl.created_ms;
    }
    sgpl
}

fn auto_from_rules(rules: &RuleSet) -> AutoPlaylist {
    fn collect(rule: &Rule, out: &mut Vec<(String, String, String)>) {
        match rule {
            Rule::And { rules } => {
                for r in rules {
                    collect(r, out);
                }
            }
            Rule::Condition { field, op, value } => {
                out.push((field.clone(), op.clone(), value.clone()))
            }
            Rule::Or { .. } | Rule::Not { .. } => {}
        }
    }
    let mut terms = Vec::new();
    if let Some(rule) = &rules.rule {
        collect(rule, &mut terms);
    }
    let mut auto = AutoPlaylist::default();
    for (field, op, value) in terms {
        let value = value.trim();
        let op = op.trim().to_ascii_lowercase();
        match field.to_ascii_lowercase().as_str() {
            "artist" if op == "contains" || op == ":" => auto.artist_contains = value.to_string(),
            "album" if op == "contains" || op == ":" => auto.album_contains = value.to_string(),
            "genre" if op == "contains" || op == ":" => auto.genre_contains = value.to_string(),
            "title" if op == "contains" || op == ":" => auto.title_contains = value.to_string(),
            "rating" if op == ">=" || op == ">" => {
                auto.min_rating = value.parse::<u8>().unwrap_or(0).min(5);
            }
            "year" if op == ">=" || op == ">" => {
                auto.year_from = value.parse::<u32>().unwrap_or(0);
            }
            "year" if op == "<=" || op == "<" => {
                auto.year_to = value.parse::<u32>().unwrap_or(0);
            }
            _ => {}
        }
    }
    auto
}

fn sgpl_to_library_playlist(sgpl: &SgplPlaylist, library: &Library) -> Playlist {
    let auto = sgpl.rules.as_ref().map(auto_from_rules);
    let track_ids = if auto.is_some() {
        Vec::new()
    } else {
        sgpl.track_ids()
            .into_iter()
            .filter(|id| library.track_by_id(id).is_some())
            .collect()
    };
    let name = if sgpl.name.trim().is_empty() {
        "Untitled".to_string()
    } else {
        sgpl.name.trim().to_string()
    };
    Playlist {
        id: sgpl.id.clone(),
        name,
        track_ids,
        auto,
    }
}

fn export_file_name(track: &Track, used: &mut HashSet<String>) -> String {
    let path = Path::new(&track.path);
    let stem = sanitize_segment(path.file_stem().and_then(|s| s.to_str()).unwrap_or("audio"));
    let ext = sanitize_segment(path.extension().and_then(|s| s.to_str()).unwrap_or("bin"));
    let ext: String = ext.chars().take(8).collect();
    let prefix: String = sanitize_segment(&track.id).chars().take(24).collect();
    let stem: String = stem.chars().take(72).collect();
    let base = format!("{prefix}-{stem}.{ext}");
    let mut name = base.clone();
    let mut counter = 1;
    while !used.insert(name.clone()) {
        name = format!("{prefix}-{stem}-{counter}.{ext}");
        counter += 1;
    }
    name
}

pub fn export_bundle(
    dir: &Path,
    library: &Library,
    radio: &RadioLibrary,
    device_id: &str,
) -> Result<UsbManifest, String> {
    let audio_dir = dir.join("audio");
    let playlists_dir = dir.join("playlists");
    fs::create_dir_all(&audio_dir).map_err(|e| format!("{}: {e}", audio_dir.display()))?;
    fs::create_dir_all(&playlists_dir).map_err(|e| format!("{}: {e}", playlists_dir.display()))?;

    let now = now_ms();
    let stored_revisions = load_revisions();
    let mut manifest = UsbManifest {
        version: BUNDLE_VERSION,
        layout_version: BUNDLE_LAYOUT_VERSION,
        device_id: device_id.to_string(),
        created_ms: now,
        ..UsbManifest::default()
    };
    let mut errors = Vec::new();
    let mut used_names = HashSet::new();
    let mut used_playlist_names = HashSet::new();

    for track in &library.tracks {
        let src = Path::new(&track.path);
        if let Err(e) = check_source_audio(src) {
            errors.push(format!("track {}: {e}", track.id));
            continue;
        }
        let name = export_file_name(track, &mut used_names);
        let dest = audio_dir.join(&name);
        if let Err(e) = copy_bounded(src, &dest) {
            errors.push(format!("track {}: {e}", track.id));
            continue;
        }
        let key = format!("track:{}", track.id);
        manifest.revisions.insert(
            key.clone(),
            stored_revisions.get(&key).copied().unwrap_or(now),
        );
        manifest.files.insert(track.id.clone(), name);
        manifest.tracks.push(track.clone());
    }

    for playlist in &library.playlists {
        let sgpl = playlist_to_sgpl(library, playlist, device_id, now);
        let mut file_id = sanitize_segment(&playlist.id);
        file_id.truncate(MAX_NAME_LEN - 5);
        let mut base = file_id.clone();
        let mut counter = 1;
        while !used_playlist_names.insert(base.clone()) {
            base = format!("{file_id}-{counter}");
            counter += 1;
        }
        let path = playlists_dir.join(format!("{base}.sgpl"));
        if let Err(e) = atomic_write(&path, sgpl.to_json().as_bytes()) {
            errors.push(format!("playlist {}: {e}", playlist.id));
            continue;
        }
        manifest
            .revisions
            .insert(format!("playlist:{}", sgpl.id), sgpl.modified_ms);
        manifest.playlists.push(sgpl);
    }

    for station in &radio.stations {
        let key = format!("station:{}", station.id);
        manifest.revisions.insert(
            key.clone(),
            stored_revisions.get(&key).copied().unwrap_or(now),
        );
        manifest.stations.push(station.clone());
    }
    for id in &radio.favorites {
        manifest.revisions.insert(format!("favorite:{id}"), now);
    }
    manifest.revisions.insert("library".to_string(), now);
    manifest.revisions.insert("radio".to_string(), now);
    manifest.md5 = manifest_md5(&manifest);

    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    atomic_write(&manifest_path(dir), &manifest_bytes)?;

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(manifest)
}

fn import_destination(
    track: &Track,
    rel_name: &str,
    config: &Path,
    used: &mut HashSet<PathBuf>,
) -> PathBuf {
    let synced = config.join("synced");
    let candidate = Path::new(&track.path);
    if candidate.is_relative() {
        let mut safe = true;
        for comp in candidate.components() {
            if !matches!(comp, Component::Normal(part) if part.to_str().is_some_and(is_safe_segment))
            {
                safe = false;
                break;
            }
        }
        if safe {
            let resolved = config.join(candidate);
            if resolved.starts_with(&synced) {
                return resolved;
            }
        }
    }
    let mut dest = synced.join(rel_name);
    let stem = dest
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("audio")
        .to_string();
    let ext = dest
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{s}"))
        .unwrap_or_default();
    let mut counter = 1;
    while !used.insert(dest.clone()) {
        dest = synced.join(format!("{stem}-{counter}{ext}"));
        counter += 1;
    }
    dest
}

fn merge_playlists(
    dir: &Path,
    manifest: &UsbManifest,
    library: &mut Library,
    config: &Path,
    revisions: &mut BTreeMap<String, u64>,
    report: &mut UsbImportReport,
) {
    let playlists_dir = dir.join("playlists");
    let Ok(entries) = fs::read_dir(&playlists_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(stem) = name
            .strip_suffix(".sgpl")
            .or_else(|| name.strip_suffix(".SGPL"))
        else {
            continue;
        };
        if !is_safe_segment(stem) {
            report
                .errors
                .push(format!("unsafe playlist filename: {name}"));
            continue;
        }
        let sgpl = match read_bundle_playlist(&path) {
            Ok(sgpl) => sgpl,
            Err(e) => {
                report.errors.push(e);
                continue;
            }
        };
        if !is_safe_segment(&sgpl.id) {
            report.errors.push(format!(
                "unsafe playlist id in {}: {}",
                path.display(),
                sgpl.id
            ));
            continue;
        }
        let key = format!("playlist:{}", sgpl.id);
        let incoming = manifest
            .revisions
            .get(&key)
            .copied()
            .unwrap_or(sgpl.modified_ms)
            .max(1);
        let stored = revisions
            .get(&key)
            .copied()
            .unwrap_or_else(|| config_playlist_modified_ms(config, &sgpl.id));
        if stored >= incoming {
            if stored > incoming {
                report.conflicts += 1;
            }
            continue;
        }
        let playlist = sgpl_to_library_playlist(&sgpl, library);
        if let Some(existing) = library.playlists.iter_mut().find(|p| p.id == playlist.id) {
            if *existing != playlist {
                *existing = playlist;
                report.playlists_merged += 1;
            }
        } else {
            library.playlists.push(playlist);
            report.playlists_merged += 1;
        }
        if let Err(e) = save_config_playlist(config, &sgpl) {
            report.errors.push(e);
        }
        revisions.insert(key, incoming);
    }
}

fn merge_stations(
    manifest: &UsbManifest,
    radio: &mut RadioLibrary,
    revisions: &mut BTreeMap<String, u64>,
    report: &mut UsbImportReport,
) {
    for station in &manifest.stations {
        let key = format!("station:{}", station.id);
        let incoming = manifest
            .revisions
            .get(&key)
            .copied()
            .unwrap_or(manifest.created_ms)
            .max(1);
        let stored = revisions.get(&key).copied().unwrap_or(0);
        if stored >= incoming {
            if stored > incoming {
                report.conflicts += 1;
            }
            continue;
        }
        if let Some(existing) = radio
            .stations
            .iter_mut()
            .find(|s| s.id == station.id || s.url == station.url)
        {
            let mut merged = station.clone();
            merged.id = existing.id.clone();
            if *existing != merged {
                *existing = merged;
                report.stations_merged += 1;
            }
        } else {
            radio.add(station.clone());
            report.stations_merged += 1;
        }
        revisions.insert(key, incoming);
    }
    for key in manifest.revisions.keys() {
        let Some(id) = key.strip_prefix("favorite:") else {
            continue;
        };
        if !id.is_empty() && radio.station(id).is_some() && !radio.favorites.iter().any(|f| f == id)
        {
            radio.favorites.push(id.to_string());
        }
    }
}

pub fn import_bundle(
    dir: &Path,
    library: &mut Library,
    radio: &mut RadioLibrary,
    device_id: &str,
) -> Result<UsbImportReport, String> {
    let manifest = read_manifest(dir)?;
    let mut report = UsbImportReport::default();
    let mut revisions = load_revisions();
    let config = crate::paths::config_dir();
    let synced_dir = config.join("synced");
    fs::create_dir_all(&synced_dir).map_err(|e| format!("{}: {e}", synced_dir.display()))?;

    let mut used_dest = HashSet::new();
    for (track_id, rel_name) in &manifest.files {
        let Some(meta_track) = manifest.tracks.iter().find(|t| &t.id == track_id) else {
            report
                .errors
                .push(format!("no track metadata for {track_id} ({rel_name})"));
            continue;
        };
        let src = dir.join("audio").join(rel_name);
        let src_size = match check_bundle_audio(&src) {
            Ok(size) => size,
            Err(e) => {
                report.errors.push(e);
                continue;
            }
        };
        let key = format!("track:{track_id}");
        let incoming = manifest
            .revisions
            .get(&key)
            .copied()
            .unwrap_or(manifest.created_ms)
            .max(1);
        let stored = revisions.get(&key).copied().unwrap_or(0);
        let previous = library.track_by_id(track_id).cloned();
        if previous.is_some() && stored >= incoming {
            if stored > incoming {
                report.conflicts += 1;
            }
            continue;
        }
        let dest = import_destination(meta_track, rel_name, &config, &mut used_dest);
        if !dest.exists() || !files_equal(&src, &dest) {
            if let Err(e) = copy_bounded(&src, &dest) {
                report.errors.push(e);
                continue;
            }
            report.files_copied += 1;
        }
        let mut track = meta_track.clone();
        track.id = track_id.clone();
        track.path = dest.to_string_lossy().into_owned();
        track.size_bytes = src_size;
        if let Some(prev) = &previous {
            track.rating = prev.rating;
            track.play_count = prev.play_count;
            track.last_played = prev.last_played;
            if track.lyrics.is_empty() {
                track.lyrics = prev.lyrics.clone();
            }
        }
        if let Some(existing) = library.track_by_id_mut(track_id) {
            if *existing != track {
                *existing = track;
                report.tracks_updated += 1;
            }
        } else {
            library.tracks.push(track);
            report.tracks_added += 1;
        }
        revisions.insert(key, incoming);
    }

    merge_playlists(
        dir,
        &manifest,
        library,
        &config,
        &mut revisions,
        &mut report,
    );
    merge_stations(&manifest, radio, &mut revisions, &mut report);

    library
        .save(&Library::path())
        .map_err(|e| format!("save library: {e}"))?;
    let radio_json = serde_json::to_string_pretty(radio).map_err(|e| e.to_string())?;
    atomic_write(&RadioLibrary::path(), radio_json.as_bytes())?;
    save_revisions(&revisions)?;

    if !device_id.trim().is_empty() && !report.errors.is_empty() {
        for err in &mut report.errors {
            *err = format!("{device_id}: {err}");
        }
    }
    Ok(report)
}

pub fn bundle_status(dir: &Path) -> Result<UsbManifest, String> {
    read_manifest(dir)
}

/// Validate a bundle's manifest (including its MD5 checksum when present) and
/// verify that every referenced audio payload is a regular file within limits.
pub fn verify_bundle(dir: &Path) -> Result<UsbManifest, String> {
    let manifest = read_manifest(dir)?;
    for (id, name) in &manifest.files {
        let path = dir.join("audio").join(name);
        check_bundle_audio(&path).map_err(|e| format!("audio/{name} (track {id}): {e}"))?;
    }
    Ok(manifest)
}
