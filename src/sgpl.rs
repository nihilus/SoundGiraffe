//! Native `.sgpl` (SoundGiraffe Playlist) format.
//!
//! `.sgpl` is a UTF-8 JSON document that keeps what M3U, XSPF and PLS cannot:
//! deterministic mixing directives (crossfade, loudness normalisation, 10-band
//! EQ, gain, playback rate, repeat, gapless, shuffle seed), a nested AND/OR/NOT
//! rule tree with weighted boosts and similarity seeding, deduplication and
//! ordering controls, playlist includes/tags, and per-entry segment, gain, EQ,
//! lyrics, cover, mood and arbitrary `custom` key/value overrides.
//!
//! Version compatibility: this implementation writes and reads only
//! [`SGPL_VERSION`] (1). All features — mixing directives, rule AST, includes,
//! tags, metadata and per-entry overrides — are part of version 1; newer
//! versions are rejected rather than silently misread.
//!
//! `includes` names other `.sgpl` documents to compose at load time; resolving
//! them is the caller's job so parsing and [`evaluate`] stay pure and local.

use crate::library::{AutoPlaylist, Library, Playlist, Track, track_id};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SGPL_FORMAT: &str = "sgpl";
pub const SGPL_VERSION: u32 = 1;
pub const MIN_SUPPORTED_VERSION: u32 = 1;
pub const MAX_SUPPORTED_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MixingDirectives {
    #[serde(default)]
    pub crossfade_secs: f32,
    #[serde(default)]
    pub normalization: bool,
    #[serde(default)]
    pub eq_preset: Option<String>,
    #[serde(default)]
    pub eq_bands: Option<[f32; 10]>,
    #[serde(default)]
    pub master_gain_db: f32,
    #[serde(default)]
    pub playback_rate: f32,
    #[serde(default)]
    pub shuffle_seed: Option<u64>,
    #[serde(default)]
    pub repeat_mode: RepeatMode,
    #[serde(default)]
    pub gapless: bool,
}

impl Default for MixingDirectives {
    fn default() -> Self {
        Self {
            crossfade_secs: 0.0,
            normalization: false,
            eq_preset: None,
            eq_bands: None,
            master_gain_db: 0.0,
            playback_rate: 1.0,
            shuffle_seed: None,
            repeat_mode: RepeatMode::Off,
            gapless: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SgplEntry {
    pub track_id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_ms: u64,
    pub rating: u8,
    pub play_count: u32,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub gain_db: Option<f32>,
    pub eq_preset: Option<String>,
    pub crossfade_override_secs: Option<f32>,
    pub lyrics_override: Option<String>,
    pub cover_override: Option<String>,
    pub notes: Option<String>,
    pub mood: Option<String>,
    pub tags: Vec<String>,
    pub custom: BTreeMap<String, String>,
}

impl SgplEntry {
    /// Create an entry for `path` with a library-compatible track identifier.
    pub fn new(path: &str) -> Self {
        let title = Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(path)
            .to_string();
        Self {
            track_id: track_id(path),
            path: path.to_string(),
            title,
            ..Self::default()
        }
    }

    pub fn from_track(track: &Track) -> Self {
        Self {
            track_id: track.id.clone(),
            path: track.path.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            genre: track.genre.clone(),
            duration_ms: track.duration_ms,
            rating: track.rating,
            play_count: track.play_count,
            ..Self::default()
        }
    }

    pub fn title_or_stem(&self) -> &str {
        if !self.title.is_empty() {
            return &self.title;
        }
        Path::new(&self.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.path)
    }
}

/// Boolean expression over [`Track`] metadata. Empty `And` matches everything,
/// empty `Or` matches nothing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Rule {
    And {
        rules: Vec<Rule>,
    },
    Or {
        rules: Vec<Rule>,
    },
    Not {
        rule: Box<Rule>,
    },
    Condition {
        field: String,
        op: String,
        value: String,
    },
}

impl Rule {
    pub fn cond(field: impl Into<String>, op: impl Into<String>, value: impl Into<String>) -> Self {
        Self::Condition {
            field: field.into(),
            op: op.into(),
            value: value.into(),
        }
    }

    pub fn and(rules: Vec<Rule>) -> Self {
        Self::And { rules }
    }

    pub fn or(rules: Vec<Rule>) -> Self {
        Self::Or { rules }
    }

    pub fn not(rule: Rule) -> Self {
        Self::Not {
            rule: Box::new(rule),
        }
    }

    pub fn matches(&self, track: &Track) -> bool {
        match self {
            Rule::And { rules } => rules.iter().all(|r| r.matches(track)),
            Rule::Or { rules } => rules.iter().any(|r| r.matches(track)),
            Rule::Not { rule } => !rule.matches(track),
            Rule::Condition { field, op, value } => condition_matches(track, field, op, value),
        }
    }
}

/// Adds `weight` to a candidate's score when its condition matches.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct RuleBoost {
    pub field: String,
    pub op: String,
    pub value: String,
    pub weight: f32,
}

impl RuleBoost {
    pub fn new(
        field: impl Into<String>,
        op: impl Into<String>,
        value: impl Into<String>,
        weight: f32,
    ) -> Self {
        Self {
            field: field.into(),
            op: op.into(),
            value: value.into(),
            weight,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    Score,
    Title,
    Artist,
    Album,
    Genre,
    Year,
    Rating,
    PlayCount,
    Duration,
    Path,
}

/// Dynamic selection and ordering rules for a `.sgpl` playlist.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct RuleSet {
    pub rule: Option<Rule>,
    pub boosts: Vec<RuleBoost>,
    pub similar_to_track_id: Option<String>,
    /// Multiplier applied to similarity with `similar_to_track_id` (0 disables).
    pub similarity_weight: f32,
    /// Keep only the first (highest ranked) track per artist.
    pub dedupe_by_artist: bool,
    /// Keep only the first (highest ranked) track per `(artist, album)`.
    pub dedupe_by_album: bool,
    pub shuffle: bool,
    /// Seed for deterministic Fisher-Yates shuffle; defaults to 0.
    pub shuffle_seed: Option<u64>,
    pub limit: Option<usize>,
    pub sort_by: Option<SortBy>,
    /// `false` (default) sorts descending, including `Score` and `Title`.
    pub sort_ascending: bool,
}

impl Default for RuleSet {
    fn default() -> Self {
        Self {
            rule: None,
            boosts: Vec::new(),
            similar_to_track_id: None,
            similarity_weight: 1.0,
            dedupe_by_artist: false,
            dedupe_by_album: false,
            shuffle: false,
            shuffle_seed: None,
            limit: None,
            sort_by: None,
            sort_ascending: false,
        }
    }
}

impl RuleSet {
    /// Translate a legacy `AutoPlaylist` into an equivalent rule tree.
    pub fn from_auto_playlist(auto: &AutoPlaylist) -> Self {
        let mut terms = Vec::new();
        for (field, needle) in [
            ("artist", &auto.artist_contains),
            ("album", &auto.album_contains),
            ("genre", &auto.genre_contains),
            ("title", &auto.title_contains),
        ] {
            if !needle.trim().is_empty() {
                terms.push(Rule::cond(field, "contains", needle.trim()));
            }
        }
        if auto.min_rating > 0 {
            terms.push(Rule::cond("rating", ">=", auto.min_rating.to_string()));
        }
        if auto.year_from > 0 {
            terms.push(Rule::cond("year", ">=", auto.year_from.to_string()));
        }
        if auto.year_to > 0 {
            terms.push(Rule::cond("year", "<=", auto.year_to.to_string()));
        }
        Self {
            rule: Some(Rule::and(terms)),
            ..Self::default()
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SgplPlaylist {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub created_ms: u64,
    #[serde(default)]
    pub modified_ms: u64,
    #[serde(default)]
    pub mixing: MixingDirectives,
    #[serde(default)]
    pub rules: Option<RuleSet>,
    #[serde(default)]
    pub entries: Vec<SgplEntry>,
    #[serde(default)]
    pub includes: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub metadata: std::collections::BTreeMap<String, String>,
}

impl Default for SgplPlaylist {
    fn default() -> Self {
        Self::new("")
    }
}

impl SgplPlaylist {
    pub fn new(name: &str) -> Self {
        let created_ms = now_ms();
        let id = format!("sgpl-{}", track_id(&format!("sgpl\0{name}\0{created_ms}")));
        Self {
            format: SGPL_FORMAT.to_string(),
            version: SGPL_VERSION,
            id,
            name: name.to_string(),
            description: String::new(),
            created_ms,
            modified_ms: created_ms,
            mixing: MixingDirectives::default(),
            rules: None,
            entries: Vec::new(),
            includes: Vec::new(),
            tags: Vec::new(),
            metadata: std::collections::BTreeMap::new(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Parse and validate a `.sgpl` document, rejecting unsupported versions.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut playlist: Self =
            serde_json::from_str(text).map_err(|e| format!("invalid .sgpl JSON: {e}"))?;
        playlist.validate()?;
        for entry in &mut playlist.entries {
            if entry.track_id.is_empty() && !entry.path.is_empty() {
                entry.track_id = track_id(&entry.path);
            }
        }
        Ok(playlist)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Atomically write the playlist as pretty JSON.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let tmp = path.with_extension("sgpl.tmp");
        std::fs::write(&tmp, self.to_json()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn touch(&mut self) {
        self.modified_ms = now_ms();
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.format.eq_ignore_ascii_case(SGPL_FORMAT)
            && !self.format.eq_ignore_ascii_case("SoundGiraffe Playlist")
        {
            return Err(format!(
                "unsupported playlist format '{}'; expected '{SGPL_FORMAT}'",
                self.format
            ));
        }
        if !is_supported_version(self.version) {
            return Err(format!(
                "unsupported .sgpl version {}; supported versions are {}..={}",
                self.version, MIN_SUPPORTED_VERSION, MAX_SUPPORTED_VERSION
            ));
        }
        Ok(())
    }

    pub fn track_ids(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.track_id.clone()).collect()
    }

    /// Evaluate this playlist's [`RuleSet`] over `tracks`. When no rules are set,
    /// the static `entries` order is returned.
    pub fn evaluate(&self, tracks: &[Track], library: &Library) -> Vec<String> {
        match &self.rules {
            Some(rules) => evaluate(rules, tracks, library),
            None => self.track_ids(),
        }
    }

    /// Convert a library playlist (static or autoplaylist) into `.sgpl`.
    pub fn from_library_playlist(library: &Library, playlist: &Playlist) -> Self {
        let mut out = Self::new(&playlist.name);
        out.id = playlist.id.clone();
        let ids = if let Some(auto) = &playlist.auto {
            let rules = RuleSet::from_auto_playlist(auto);
            let evaluated = evaluate(&rules, &library.tracks, library);
            out.rules = Some(rules);
            evaluated
        } else {
            playlist.track_ids.clone()
        };
        for id in ids {
            if let Some(track) = library.track_by_id(&id) {
                out.entries.push(SgplEntry::from_track(track));
            }
        }
        out
    }

    /// Import an M3U/M3U8 document, resolving relative locations against `base`.
    /// `#PLAYLIST:` sets the name and `#EXTINF:` supplies duration/artist/title.
    /// Mixing directives, rules and advanced overrides are absent in M3U.
    pub fn import_m3u(text: &str, base: impl AsRef<Path>) -> Self {
        let dir = base_dir(base.as_ref());
        let mut out = Self::new(&fallback_name(dir));
        let mut pending: Option<ExtInf> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
                    if !rest.trim().is_empty() {
                        out.name = rest.trim().to_string();
                    }
                } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
                    pending = parse_extinf(rest);
                }
                continue;
            }
            let path = resolve_location(line, dir);
            if path.is_empty() {
                pending = None;
                continue;
            }
            let mut entry = SgplEntry::new(&path);
            if let Some(info) = pending.take() {
                entry.duration_ms = info.duration_ms;
                if let Some(title) = info.title {
                    entry.title = title;
                }
                if let Some(artist) = info.artist {
                    entry.artist = artist;
                }
            }
            out.entries.push(entry);
        }
        out
    }

    /// Import an XSPF 1.0 document, resolving relative `<location>` values
    /// against `base` and decoding `file://` URIs. `<duration>` is in ms.
    /// XSPF extension data, mixing, rules and overrides are not represented.
    pub fn import_xspf(text: &str, base: impl AsRef<Path>) -> Self {
        let dir = base_dir(base.as_ref());
        let mut out = Self::new(&fallback_name(dir));
        let lower = text.to_ascii_lowercase();
        let head_end = lower.find("<tracklist").unwrap_or(lower.len());
        if let Some(title) = tag_text(&text[..head_end], "title")
            && !title.trim().is_empty()
        {
            out.name = title.trim().to_string();
        }
        for block in blocks(text, "track") {
            let Some(location) = tag_text(&block, "location") else {
                continue;
            };
            let path = resolve_location(&location, dir);
            if path.is_empty() {
                continue;
            }
            let mut entry = SgplEntry::new(&path);
            if let Some(title) = tag_text(&block, "title")
                && !title.trim().is_empty()
            {
                entry.title = title.trim().to_string();
            }
            if let Some(creator) = tag_text(&block, "creator") {
                entry.artist = creator.trim().to_string();
            }
            if let Some(album) = tag_text(&block, "album") {
                entry.album = album.trim().to_string();
            }
            if let Some(duration) = tag_text(&block, "duration") {
                entry.duration_ms = duration.trim().parse::<u64>().unwrap_or(0);
            }
            out.entries.push(entry);
        }
        out
    }

    /// Import a PLS (INI-style) document, resolving relative `FileN` values
    /// against `base`. `LengthN` is in seconds; `TitleN` is split on `" - "`.
    /// Mixing, rules and overrides have no PLS equivalent.
    pub fn import_pls(text: &str, base: impl AsRef<Path>) -> Self {
        let dir = base_dir(base.as_ref());
        let mut out = Self::new(&fallback_name(dir));
        let mut rows: BTreeMap<usize, PlsRow> = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty()
                || line.starts_with(';')
                || line.starts_with('#')
                || line.starts_with('[')
            {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            let Some(index_start) = key.find(|c: char| c.is_ascii_digit()) else {
                continue;
            };
            let (prefix, index_text) = key.split_at(index_start);
            let Ok(index) = index_text.parse::<usize>() else {
                continue;
            };
            let row = rows.entry(index).or_default();
            match prefix.to_ascii_lowercase().as_str() {
                "file" => row.file = value.to_string(),
                "title" => row.title = value.to_string(),
                "length" => row.length = value.parse::<i64>().unwrap_or(-1),
                _ => {}
            }
        }
        for row in rows.into_values() {
            if row.file.is_empty() {
                continue;
            }
            let path = resolve_location(&row.file, dir);
            let mut entry = SgplEntry::new(&path);
            if !row.title.is_empty() {
                if let Some((artist, title)) = row.title.split_once(" - ") {
                    entry.artist = artist.trim().to_string();
                    entry.title = title.trim().to_string();
                } else {
                    entry.title = row.title;
                }
            }
            if row.length > 0 {
                entry.duration_ms = row.length as u64 * 1000;
            }
            out.entries.push(entry);
        }
        out
    }

    /// Lossy M3U export: only `#PLAYLIST:`, `#EXTINF:` and paths survive.
    /// Mixing directives, rules, includes, tags and all per-entry overrides
    /// (start/end, gain, EQ, crossfade, lyrics, cover, notes, mood, custom) are
    /// discarded.
    pub fn export_m3u(&self) -> String {
        let mut out = String::from("#EXTM3U\n");
        out.push_str(&format!("#PLAYLIST:{}\n", single_line(&self.name)));
        for entry in &self.entries {
            if entry.path.is_empty() {
                continue;
            }
            let artist = if entry.artist.is_empty() {
                "Unknown"
            } else {
                &entry.artist
            };
            out.push_str(&format!(
                "#EXTINF:{},{artist} - {}\n",
                entry.duration_ms / 1000,
                single_line(entry.title_or_stem())
            ));
            out.push_str(&single_line(&entry.path));
            out.push('\n');
        }
        out
    }

    /// Lossy XSPF 1.0 export: only playlist title, location, title, creator,
    /// album and duration (ms) survive. All advanced `.sgpl` data is discarded.
    pub fn export_xspf(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str("<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n");
        out.push_str(&format!("  <title>{}</title>\n", escape_xml(&self.name)));
        out.push_str("  <trackList>\n");
        for entry in &self.entries {
            if entry.path.is_empty() {
                continue;
            }
            out.push_str("    <track>\n");
            out.push_str(&format!(
                "      <location>{}</location>\n",
                escape_xml(&entry.path)
            ));
            out.push_str(&format!(
                "      <title>{}</title>\n",
                escape_xml(entry.title_or_stem())
            ));
            out.push_str(&format!(
                "      <creator>{}</creator>\n",
                escape_xml(&entry.artist)
            ));
            out.push_str(&format!(
                "      <album>{}</album>\n",
                escape_xml(&entry.album)
            ));
            out.push_str(&format!(
                "      <duration>{}</duration>\n",
                entry.duration_ms
            ));
            out.push_str("    </track>\n");
        }
        out.push_str("  </trackList>\n");
        out.push_str("</playlist>\n");
        out
    }

    /// Lossy PLS export: only `FileN`, `TitleN` and `LengthN` (seconds) survive.
    /// All advanced `.sgpl` data is discarded.
    pub fn export_pls(&self) -> String {
        let entries: Vec<&SgplEntry> = self.entries.iter().filter(|e| !e.path.is_empty()).collect();
        let mut out = format!("[playlist]\nNumberOfEntries={}\n", entries.len());
        for (i, entry) in entries.iter().enumerate() {
            let n = i + 1;
            let title = if entry.artist.is_empty() {
                entry.title_or_stem().to_string()
            } else {
                format!("{} - {}", entry.artist, entry.title_or_stem())
            };
            out.push_str(&format!(
                "File{n}={}\nTitle{n}={}\nLength{n}={}\n",
                single_line(&entry.path),
                single_line(&title),
                entry.duration_ms / 1000
            ));
        }
        out.push_str("Version=2\n");
        out
    }
}

pub fn is_supported_version(version: u32) -> bool {
    (MIN_SUPPORTED_VERSION..=MAX_SUPPORTED_VERSION).contains(&version)
}

/// Evaluate `rule_set` over `tracks`, returning ordered track IDs.
///
/// Pipeline: rule filter (excluding `similar_to_track_id` itself) → boost and
/// similarity scoring → sort (score descending when `sort_by` is `None`) →
/// artist/album deduplication → deterministic shuffle → limit. `library` is
/// used to resolve the similarity seed when it is not among `tracks`.
pub fn evaluate(rule_set: &RuleSet, tracks: &[Track], library: &Library) -> Vec<String> {
    let seed = rule_set
        .similar_to_track_id
        .as_deref()
        .and_then(|id| tracks.iter().find(|t| t.id == id))
        .or_else(|| {
            rule_set
                .similar_to_track_id
                .as_deref()
                .and_then(|id| library.track_by_id(id))
        });

    let mut ranked: Vec<(usize, &Track, f32)> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| rule_set.rule.as_ref().is_none_or(|r| r.matches(t)))
        .filter(|(_, t)| seed.is_none_or(|s| t.id != s.id))
        .map(|(index, track)| {
            let mut score = 0.0_f32;
            for boost in &rule_set.boosts {
                if condition_matches(track, &boost.field, &boost.op, &boost.value) {
                    score += boost.weight;
                }
            }
            if let Some(seed) = seed {
                score += rule_set.similarity_weight * track_similarity(track, seed);
            }
            (index, track, score)
        })
        .collect();

    match rule_set.sort_by {
        Some(sort_by) => ranked.sort_by(|a, b| {
            let order = compare_sort(a.1, a.2, b.1, b.2, sort_by);
            let order = if rule_set.sort_ascending {
                order
            } else {
                order.reverse()
            };
            order
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        }),
        None => ranked.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0))),
    }

    let mut seen_artists = HashSet::new();
    let mut seen_albums = HashSet::new();
    ranked.retain(|(_, track, _)| {
        let artist = track.artist.trim().to_lowercase();
        let album = track.album.trim().to_lowercase();
        if rule_set.dedupe_by_artist && !seen_artists.insert(artist.clone()) {
            return false;
        }
        if rule_set.dedupe_by_album && !seen_albums.insert(format!("{artist}\0{album}")) {
            return false;
        }
        true
    });

    if rule_set.shuffle {
        let mut state = rule_set.shuffle_seed.unwrap_or(0);
        for i in (1..ranked.len()).rev() {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = ((state >> 33) % (i + 1) as u64) as usize;
            ranked.swap(i, j);
        }
    }

    ranked
        .into_iter()
        .take(rule_set.limit.unwrap_or(usize::MAX))
        .map(|(_, track, _)| track.id.clone())
        .collect()
}

enum FieldValue {
    Text(String),
    Number(f64),
}

fn field_value(track: &Track, field: &str) -> Option<FieldValue> {
    match field.trim().to_ascii_lowercase().as_str() {
        "title" => Some(FieldValue::Text(track.display_title().to_string())),
        "artist" => Some(FieldValue::Text(track.display_artist().to_string())),
        "album_artist" => Some(FieldValue::Text(track.album_artist.clone())),
        "album" => Some(FieldValue::Text(track.display_album().to_string())),
        "genre" => Some(FieldValue::Text(track.genre.clone())),
        "path" => Some(FieldValue::Text(track.path.clone())),
        "comment" => Some(FieldValue::Text(track.comment.clone())),
        "id" | "track_id" => Some(FieldValue::Text(track.id.clone())),
        "year" => Some(FieldValue::Number(f64::from(track.year))),
        "rating" => Some(FieldValue::Number(f64::from(track.rating))),
        "plays" | "play_count" => Some(FieldValue::Number(f64::from(track.play_count))),
        "duration_ms" => Some(FieldValue::Number(track.duration_ms as f64)),
        "duration" | "duration_secs" => Some(FieldValue::Number(track.duration_ms as f64 / 1000.0)),
        _ => None,
    }
}

fn condition_matches(track: &Track, field: &str, op: &str, value: &str) -> bool {
    let Some(actual) = field_value(track, field) else {
        return false;
    };
    let op = op.trim().to_ascii_lowercase();
    let expected = value.trim();
    match actual {
        FieldValue::Text(actual) => {
            let actual = actual.to_lowercase();
            let expected = expected.to_lowercase();
            match op.as_str() {
                "=" | "==" | "eq" => actual == expected,
                "!=" | "ne" => actual != expected,
                "contains" | ":" => actual.contains(&expected),
                "not_contains" => !actual.contains(&expected),
                "starts_with" => actual.starts_with(&expected),
                "ends_with" => actual.ends_with(&expected),
                "in" => expected.split(',').any(|v| actual == v.trim()),
                "not_in" => expected.split(',').all(|v| actual != v.trim()),
                ">" => actual > expected,
                ">=" => actual >= expected,
                "<" => actual < expected,
                "<=" => actual <= expected,
                _ => false,
            }
        }
        FieldValue::Number(actual) => {
            let Ok(number) = expected.parse::<f64>() else {
                return false;
            };
            match op.as_str() {
                "=" | "==" | "eq" => actual == number,
                "!=" | "ne" => actual != number,
                ">" => actual > number,
                ">=" => actual >= number,
                "<" => actual < number,
                "<=" => actual <= number,
                "in" => expected
                    .split(',')
                    .filter_map(|v| v.trim().parse::<f64>().ok())
                    .any(|v| actual == v),
                "not_in" => expected
                    .split(',')
                    .filter_map(|v| v.trim().parse::<f64>().ok())
                    .all(|v| actual != v),
                _ => false,
            }
        }
    }
}

fn track_similarity(track: &Track, seed: &Track) -> f32 {
    let mut score = 0.0_f32;
    if !seed.genre.is_empty()
        && !track.genre.is_empty()
        && seed.genre.eq_ignore_ascii_case(&track.genre)
    {
        score += 0.4;
    }
    if !seed.artist.is_empty()
        && !track.artist.is_empty()
        && seed.artist.eq_ignore_ascii_case(&track.artist)
    {
        score += 0.25;
    }
    if !seed.album.is_empty()
        && !track.album.is_empty()
        && seed.album.eq_ignore_ascii_case(&track.album)
    {
        score += 0.15;
    }
    score += 0.1 * (1.0 - (f32::from(seed.rating) - f32::from(track.rating)).abs() / 5.0);
    if seed.year > 0 && track.year > 0 {
        score += 0.1 * (1.0 - (seed.year.abs_diff(track.year) as f32 / 20.0).min(1.0));
    }
    score.clamp(0.0, 1.0)
}

fn compare_sort(a: &Track, a_score: f32, b: &Track, b_score: f32, sort_by: SortBy) -> Ordering {
    match sort_by {
        SortBy::Score => a_score.total_cmp(&b_score),
        SortBy::Title => a
            .display_title()
            .to_lowercase()
            .cmp(&b.display_title().to_lowercase()),
        SortBy::Artist => a
            .display_artist()
            .to_lowercase()
            .cmp(&b.display_artist().to_lowercase()),
        SortBy::Album => a
            .display_album()
            .to_lowercase()
            .cmp(&b.display_album().to_lowercase()),
        SortBy::Genre => a.genre.to_lowercase().cmp(&b.genre.to_lowercase()),
        SortBy::Year => a.year.cmp(&b.year),
        SortBy::Rating => a.rating.cmp(&b.rating),
        SortBy::PlayCount => a.play_count.cmp(&b.play_count),
        SortBy::Duration => a.duration_ms.cmp(&b.duration_ms),
        SortBy::Path => a.path.cmp(&b.path),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn base_dir(base: &Path) -> &Path {
    let ext = base
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "m3u" | "m3u8" | "xspf" | "pls") {
        base.parent().unwrap_or(base)
    } else {
        base
    }
}

fn fallback_name(dir: &Path) -> String {
    dir.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported")
        .to_string()
}

fn single_line(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect()
}

struct ExtInf {
    duration_ms: u64,
    title: Option<String>,
    artist: Option<String>,
}

fn parse_extinf(rest: &str) -> Option<ExtInf> {
    let (duration, label) = match rest.split_once(',') {
        Some((d, l)) => (d.trim(), Some(l.trim())),
        None => (rest.trim(), None),
    };
    let duration_ms = duration
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|secs| (secs * 1000.0) as u64)
        .unwrap_or(0);
    let mut title = None;
    let mut artist = None;
    if let Some(label) = label
        && !label.is_empty()
    {
        if let Some((a, t)) = label.split_once(" - ") {
            artist = Some(a.trim().to_string()).filter(|s| !s.is_empty());
            title = Some(t.trim().to_string()).filter(|s| !s.is_empty());
        } else {
            title = Some(label.to_string());
        }
    }
    Some(ExtInf {
        duration_ms,
        title,
        artist,
    })
}

#[derive(Default)]
struct PlsRow {
    file: String,
    title: String,
    length: i64,
}

fn resolve_location(raw: &str, dir: &Path) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    if raw.len() >= 7 && raw[..7].eq_ignore_ascii_case("file://") {
        let rest = percent_decode(&raw[7..]);
        let rest = rest
            .strip_prefix("localhost/")
            .map(|p| format!("/{p}"))
            .unwrap_or(rest);
        let path = Path::new(&rest);
        return if path.is_absolute() {
            rest
        } else {
            dir.join(path).to_string_lossy().into_owned()
        };
    }
    if raw.contains("://") {
        return raw.to_string();
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        raw.to_string()
    } else {
        dir.join(path).to_string_lossy().into_owned()
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(byte) = u8::from_str_radix(hex, 16)
            {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ if c.is_control() && c != '\n' && c != '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let mut entity = String::new();
        while let Some(&next) = chars.peek() {
            if next == ';' {
                chars.next();
                break;
            }
            entity.push(next);
            chars.next();
            if entity.len() > 20 {
                break;
            }
        }
        match entity.as_str() {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                if let Ok(code) = u32::from_str_radix(&entity[2..], 16)
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                }
            }
            _ if entity.starts_with('#') => {
                if let Ok(code) = entity[1..].parse::<u32>()
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                }
            }
            _ => {
                out.push('&');
                out.push_str(&entity);
                out.push(';');
            }
        }
    }
    out
}

fn tag_text(xml: &str, name: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut offset = 0;
    while let Some(rel) = lower[offset..].find(&open) {
        let start = offset + rel;
        let after = start + open.len();
        let rest = &lower[after..];
        if !rest.starts_with(|c: char| c == '>' || c.is_whitespace() || c == '/') {
            offset = after;
            continue;
        }
        let Some(gt_rel) = rest.find('>') else {
            break;
        };
        let gt = after + gt_rel;
        if rest[..gt_rel].trim_end().ends_with('/') {
            offset = gt + 1;
            continue;
        }
        let content_start = gt + 1;
        let Some(close_rel) = lower[content_start..].find(&close) else {
            break;
        };
        return Some(unescape_xml(
            xml[content_start..content_start + close_rel].trim(),
        ));
    }
    None
}

fn blocks(xml: &str, name: &str) -> Vec<String> {
    let lower = xml.to_ascii_lowercase();
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut offset = 0;
    while let Some(rel) = lower[offset..].find(&open) {
        let start = offset + rel;
        let after = start + open.len();
        let rest = &lower[after..];
        if !rest.starts_with(|c: char| c == '>' || c.is_whitespace() || c == '/') {
            offset = after;
            continue;
        }
        let Some(gt_rel) = rest.find('>') else {
            break;
        };
        let gt = after + gt_rel;
        if rest[..gt_rel].trim_end().ends_with('/') {
            offset = gt + 1;
            continue;
        }
        let content_start = gt + 1;
        let Some(close_rel) = lower[content_start..].find(&close) else {
            break;
        };
        let content_end = content_start + close_rel;
        out.push(xml[content_start..content_end].to_string());
        offset = content_end + close.len();
    }
    out
}
