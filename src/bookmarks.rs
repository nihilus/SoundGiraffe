//! Classic player bookmarks and time/seek parsing.
//!
//! Bookmarks are persisted as JSON at `crate::paths::file("bookmarks.json")`
//! and bounded to [`MAX_BOOKMARKS`] entries. [`parse_time`] handles absolute
//! positions (`SS`, `MM:SS[.mmm]`, `HH:MM:SS[.mmm]`), while [`parse_seek`]
//! additionally accepts signed relative offsets (`+30s`, `-15s`, `-1:30`).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of bookmarks retained in a [`BookmarkStore`].
pub const MAX_BOOKMARKS: usize = 500;

/// A named position inside a track.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: String,
    pub track_id: String,
    pub label: String,
    pub position_ms: u64,
    pub created_ms: u64,
}

/// Parse an absolute time position into milliseconds.
///
/// Accepts `SS`, `MM:SS`, `MM:SS.mmm`, `HH:MM:SS` and `HH:MM:SS.mmm`, with
/// 1 to 3 fractional digits. Returns `None` for relative offsets, negative
/// values, out-of-range minutes/seconds or unparseable text.
pub fn parse_time(spec: &str) -> Option<u64> {
    let spec = spec.trim();
    let (core, millis) = split_fraction(spec)?;
    let parts: Vec<&str> = core.split(':').collect();
    let (hours, minutes, seconds) = match parts.as_slice() {
        [s] => (0, 0, parse_u64(s)?),
        [m, s] => (0, parse_u64(m)?, parse_u64(s)?),
        [h, m, s] => (parse_u64(h)?, parse_u64(m)?, parse_u64(s)?),
        _ => return None,
    };
    if parts.len() >= 2 && seconds >= 60 {
        return None;
    }
    if parts.len() >= 3 && minutes >= 60 {
        return None;
    }
    hours
        .checked_mul(3_600_000)?
        .checked_add(minutes.checked_mul(60_000)?)?
        .checked_add(seconds.checked_mul(1000)?)?
        .checked_add(millis)
}

/// Parse a seek target into signed milliseconds.
///
/// Accepts everything [`parse_time`] accepts as a positive position, plus
/// signed or unsigned relative offsets: `+30s`, `-15s`, `+1.5s`, `-250ms`,
/// `+2m`, `+1h`, `-1:30` and `+30` (bare numbers are seconds).
pub fn parse_seek(spec: &str) -> Option<i64> {
    let spec = spec.trim();
    if let Some(rest) = spec.strip_prefix('+') {
        return i64::try_from(parse_offset_ms(rest)?).ok();
    }
    if let Some(rest) = spec.strip_prefix('-') {
        return i64::try_from(parse_offset_ms(rest)?)
            .ok()
            .and_then(i64::checked_neg);
    }
    if let Some(ms) = parse_offset_ms(spec) {
        return i64::try_from(ms).ok();
    }
    i64::try_from(parse_time(spec)?).ok()
}

/// Format a position in milliseconds as `MM:SS.mmm` or `HH:MM:SS.mmm`.
pub fn format_time(position_ms: u64) -> String {
    let total_secs = position_ms / 1000;
    let millis = position_ms % 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
    } else {
        format!("{minutes:02}:{seconds:02}.{millis:03}")
    }
}

/// Bounded collection of bookmarks across all tracks.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct BookmarkStore {
    pub bookmarks: Vec<Bookmark>,
}

impl BookmarkStore {
    /// Path of the bookmarks file in the configuration directory.
    pub fn path() -> PathBuf {
        crate::paths::file("bookmarks.json")
    }

    /// Load bookmarks from `path`, returning an empty store if missing or
    /// corrupt. Loaded stores are trimmed to [`MAX_BOOKMARKS`].
    pub fn load(path: &Path) -> Self {
        let mut store = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default();
        store.enforce_cap();
        store
    }

    /// Persist bookmarks to `path`, creating parent directories as needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    /// Add a bookmark for `track_id` at `position_ms`, evicting the oldest
    /// entries when [`MAX_BOOKMARKS`] is exceeded.
    pub fn add(&mut self, track_id: &str, label: impl Into<String>, position_ms: u64) -> &Bookmark {
        let created_ms = now_ms();
        let id = self.new_id();
        self.bookmarks.push(Bookmark {
            id: id.clone(),
            track_id: track_id.to_string(),
            label: label.into(),
            position_ms,
            created_ms,
        });
        self.enforce_cap();
        self.bookmarks
            .iter()
            .find(|b| b.id == id)
            .expect("newly added bookmark is retained")
    }

    /// Remove the bookmark with `id`, returning whether it existed.
    pub fn remove(&mut self, id: &str) -> bool {
        if let Some(pos) = self.bookmarks.iter().position(|b| b.id == id) {
            self.bookmarks.remove(pos);
            true
        } else {
            false
        }
    }

    /// Bookmarks belonging to `track_id`, in creation order.
    pub fn for_track(&self, track_id: &str) -> Vec<&Bookmark> {
        self.bookmarks
            .iter()
            .filter(|b| b.track_id == track_id)
            .collect()
    }

    /// Bookmark at or immediately before `position_ms` on `track_id`.
    pub fn nearest_before(&self, track_id: &str, position_ms: u64) -> Option<&Bookmark> {
        self.bookmarks
            .iter()
            .filter(|b| b.track_id == track_id && b.position_ms <= position_ms)
            .max_by_key(|b| (b.position_ms, b.created_ms))
    }

    /// Reassign bookmarks from `old_track_id` to `new_track_id`, returning
    /// how many entries were migrated.
    pub fn migrate_track(&mut self, old_track_id: &str, new_track_id: &str) -> usize {
        if old_track_id == new_track_id {
            return 0;
        }
        let mut migrated = 0;
        for bookmark in &mut self.bookmarks {
            if bookmark.track_id == old_track_id {
                bookmark.track_id = new_track_id.to_string();
                migrated += 1;
            }
        }
        migrated
    }

    /// Remap bookmarks after an organize/move operation.
    pub fn remap_after_organize(&mut self, moves: &[(String, String)]) -> usize {
        remap_after_organize(self, moves)
    }

    fn new_id(&self) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seed = format!(
            "bm\0{nanos}\0{}\0{}",
            std::process::id(),
            self.bookmarks.len()
        );
        let base = crate::library::track_id(&seed);
        let mut id = base.clone();
        let mut seq = 0u32;
        while self.bookmarks.iter().any(|b| b.id == id) {
            seq += 1;
            id = format!("{base}-{seq:x}");
        }
        id
    }

    fn enforce_cap(&mut self) {
        let excess = self.bookmarks.len().saturating_sub(MAX_BOOKMARKS);
        if excess == 0 {
            return;
        }
        let mut oldest: Vec<usize> = (0..self.bookmarks.len()).collect();
        oldest.sort_by_key(|&i| (self.bookmarks[i].created_ms, i));
        let mut drop: Vec<usize> = oldest.into_iter().take(excess).collect();
        drop.sort_unstable();
        for i in drop.into_iter().rev() {
            self.bookmarks.remove(i);
        }
    }
}

/// Apply `(old_track_id, new_track_id)` moves to all bookmarks simultaneously,
/// returning how many entries changed.
pub fn remap_after_organize(store: &mut BookmarkStore, moves: &[(String, String)]) -> usize {
    if moves.is_empty() {
        return 0;
    }
    let mut moved = 0;
    for bookmark in &mut store.bookmarks {
        if let Some((_, new_id)) = moves
            .iter()
            .find(|(old_id, _)| old_id == &bookmark.track_id)
            && &bookmark.track_id != new_id
        {
            bookmark.track_id = new_id.clone();
            moved += 1;
        }
    }
    moved
}

fn parse_offset_ms(spec: &str) -> Option<u64> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    if let Some(rest) = spec.strip_suffix("ms") {
        return parse_u64(rest);
    }
    if let Some(rest) = spec.strip_suffix('s') {
        return parse_decimal(rest, 1000);
    }
    if let Some(rest) = spec.strip_suffix('m') {
        return parse_decimal(rest, 60_000);
    }
    if let Some(rest) = spec.strip_suffix('h') {
        return parse_decimal(rest, 3_600_000);
    }
    if spec.contains(':') {
        return parse_time(spec);
    }
    parse_decimal(spec, 1000)
}

fn parse_decimal(spec: &str, unit_ms: u64) -> Option<u64> {
    let (whole, frac, digits) = split_fraction_parts(spec)?;
    let whole_ms = parse_u64(whole)?.checked_mul(unit_ms)?;
    let scale = 10u64.pow(digits);
    let frac_ms = frac.checked_mul(unit_ms)? / scale;
    whole_ms.checked_add(frac_ms)
}

fn split_fraction(spec: &str) -> Option<(&str, u64)> {
    let (whole, frac, digits) = split_fraction_parts(spec)?;
    let scale = 10u64.pow(3 - digits);
    Some((whole, frac * scale))
}

fn split_fraction_parts(spec: &str) -> Option<(&str, u64, u32)> {
    if let Some(dot) = spec.find('.') {
        let (whole, tail) = spec.split_at(dot);
        let frac = &tail[1..];
        if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((whole, frac.parse().ok()?, frac.len() as u32))
    } else {
        Some((spec, 0, 0))
    }
}

fn parse_u64(spec: &str) -> Option<u64> {
    if spec.is_empty() || !spec.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    spec.parse().ok()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
