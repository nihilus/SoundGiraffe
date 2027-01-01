//! Intelligent continuous playback ("party mode").
//!
//! [`PartyState`] keeps a bounded play history and per-track last-play times.
//! [`PartyState::next_track`] scores the library on rating, play-count balance,
//! recency, recent artist repetition and genre variety, then returns the best
//! track id without changing state. Call [`PartyState::record_play`] once the
//! track actually starts. Scoring is pure and deterministic: a small mood
//! offset is derived from `now_ms` and a hash of the history, and exact score
//! ties break on the lexicographically smallest id.

use crate::library::Track;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const RATING_WEIGHT: f64 = 10.0;
const PLAY_BALANCE_WEIGHT: f64 = 12.0;
const RECENCY_WEIGHT: f64 = 25.0;
const ARTIST_REPEAT_WEIGHT: f64 = 30.0;
const GENRE_VARIETY_BONUS: f64 = 5.0;
const GENRE_REPEAT_PENALTY: f64 = 10.0;
const GENRE_HISTORY_WINDOW: usize = 2;

/// Upper bound on stored plays when `record_play` is called without a following
/// `next_track` to apply the configured history limit.
const HARD_HISTORY_CAP: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyConfig {
    pub enabled: bool,
    pub min_rating: u8,
    pub max_repeat_artist_gap: usize,
    pub genre_variety: bool,
    pub prefer_less_played: bool,
    pub avoid_recent_ms: u64,
    pub history_limit: usize,
}

impl Default for PartyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            min_rating: 0,
            max_repeat_artist_gap: 3,
            genre_variety: true,
            prefer_less_played: true,
            avoid_recent_ms: 120_000,
            history_limit: 50,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartyState {
    pub history: Vec<String>,
    pub played_at: HashMap<String, u64>,
}

/// Load party history and play timestamps from `path`; missing or malformed
/// files yield an empty state.
pub fn load_state(path: &Path) -> PartyState {
    PartyState::load(path)
}

/// Persist party history and play timestamps to `path`.
pub fn save_state(path: &Path, state: &PartyState) -> std::io::Result<()> {
    state.save(path)
}

impl PartyState {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default()
    }

    pub fn load_state(path: &Path) -> Self {
        Self::load(path)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn save_state(&self, path: &Path) -> std::io::Result<()> {
        self.save(path)
    }

    /// Fill up to `count` upcoming picks without repeating a track, recording
    /// each chosen id in history at `now_ms`.
    pub fn prefill_queue(
        &mut self,
        tracks: &[Track],
        cfg: &PartyConfig,
        now_ms: u64,
        count: usize,
    ) -> Vec<String> {
        if count == 0 || tracks.is_empty() {
            return Vec::new();
        }
        let mut remaining: Vec<Track> = Vec::new();
        let mut seen_ids: HashSet<&str> = HashSet::new();
        for track in tracks {
            if seen_ids.insert(track.id.as_str()) {
                remaining.push(track.clone());
            }
        }
        let prior_history: HashSet<String> = self.history.iter().cloned().collect();
        let mut picked = Vec::with_capacity(count.min(remaining.len()));
        for _ in 0..count {
            if remaining.is_empty() {
                break;
            }
            let candidates: Vec<Track> = remaining
                .iter()
                .filter(|track| !prior_history.contains(&track.id))
                .cloned()
                .collect();
            let pool = if candidates.is_empty() {
                &remaining
            } else {
                &candidates
            };
            let Some(id) = self.next_track(pool, cfg, now_ms) else {
                break;
            };
            remaining.retain(|track| track.id != id);
            self.record_play(id.clone(), now_ms);
            picked.push(id);
        }
        picked
    }

    /// Returns the next track id for continuous playback, or `None` if
    /// `tracks` is empty. Does not mutate state; call [`Self::record_play`]
    /// when the returned track starts playing.
    pub fn next_track(
        &mut self,
        tracks: &[Track],
        cfg: &PartyConfig,
        now_ms: u64,
    ) -> Option<String> {
        self.prune(cfg.history_limit);
        if tracks.is_empty() {
            return None;
        }
        if !cfg.enabled {
            return Some(tracks[0].id.clone());
        }

        let mut candidates: Vec<&Track> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for track in tracks {
            if seen.insert(track.id.as_str()) {
                candidates.push(track);
            }
        }
        let by_id: HashMap<&str, &Track> = candidates
            .iter()
            .map(|track| (track.id.as_str(), *track))
            .collect();

        let eligible: Vec<&Track> = candidates
            .iter()
            .copied()
            .filter(|track| track.rating >= cfg.min_rating)
            .collect();
        let pool = if eligible.is_empty() {
            &candidates
        } else {
            &eligible
        };

        let mut history_plays: HashMap<&str, u64> = HashMap::new();
        for id in &self.history {
            *history_plays.entry(id.as_str()).or_insert(0) += 1;
        }

        let recent_artists: Vec<String> = self
            .history
            .iter()
            .rev()
            .take(cfg.max_repeat_artist_gap)
            .filter_map(|id| by_id.get(id.as_str()))
            .map(|track| normalize(&track.artist))
            .filter(|artist| !artist.is_empty())
            .collect();
        let recent_genres: Vec<String> = self
            .history
            .iter()
            .rev()
            .take(GENRE_HISTORY_WINDOW)
            .filter_map(|id| by_id.get(id.as_str()))
            .map(|track| normalize(&track.genre))
            .filter(|genre| !genre.is_empty())
            .collect();

        let seed = mix_seed(now_ms, history_hash(&self.history));
        let mood = (seed >> 11) as f64 / (1u64 << 53) as f64;

        let scored = pool.iter().map(|track| {
            let score = score_track(
                track,
                history_plays.get(track.id.as_str()).copied().unwrap_or(0),
                last_play_ms(track, &self.played_at),
                &recent_artists,
                &recent_genres,
                cfg,
                now_ms,
                mood,
            );
            (score, track.id.as_str())
        });
        scored
            .max_by(|(a_score, a_id), (b_score, b_id)| {
                a_score.total_cmp(b_score).then_with(|| b_id.cmp(a_id))
            })
            .map(|(_, id)| id.to_string())
    }

    /// Records a play of `id` at `now_ms`, keeping the most recent timestamp.
    pub fn record_play(&mut self, id: impl Into<String>, now_ms: u64) {
        let id = id.into();
        self.played_at.insert(id.clone(), now_ms);
        self.history.push(id);
        let excess = self.history.len().saturating_sub(HARD_HISTORY_CAP);
        if excess > 0 {
            self.history.drain(..excess);
        }
        self.drop_unreferenced_played_at();
    }

    /// Clears history and play timestamps.
    pub fn reset(&mut self) {
        self.history.clear();
        self.played_at.clear();
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    fn prune(&mut self, limit: usize) {
        let excess = self.history.len().saturating_sub(limit);
        if excess > 0 {
            self.history.drain(..excess);
        }
        self.drop_unreferenced_played_at();
    }

    fn drop_unreferenced_played_at(&mut self) {
        let retained: HashSet<&str> = self.history.iter().map(String::as_str).collect();
        self.played_at
            .retain(|id, _| retained.contains(id.as_str()));
    }
}

#[allow(clippy::too_many_arguments)]
fn score_track(
    track: &Track,
    history_plays: u64,
    last_play: Option<u64>,
    recent_artists: &[String],
    recent_genres: &[String],
    cfg: &PartyConfig,
    now_ms: u64,
    mood: f64,
) -> f64 {
    let mut score = (track.rating.min(5) as f64) * (RATING_WEIGHT + mood * 0.2);

    if cfg.prefer_less_played {
        let plays = (track.play_count as u64).saturating_add(history_plays);
        score += (PLAY_BALANCE_WEIGHT + mood * 0.4) / (1.0 + plays as f64);
    }

    if cfg.avoid_recent_ms > 0
        && let Some(last) = last_play
    {
        let elapsed = now_ms.saturating_sub(last);
        if elapsed < cfg.avoid_recent_ms {
            let proximity = 1.0 - (elapsed as f64 / cfg.avoid_recent_ms as f64);
            score -= (RECENCY_WEIGHT + mood * 2.0) * proximity;
        }
    }

    if cfg.max_repeat_artist_gap > 0 {
        let artist = normalize(&track.artist);
        if !artist.is_empty()
            && let Some(pos) = recent_artists.iter().position(|recent| recent == &artist)
        {
            let decay = 1.0 - (pos as f64 / recent_artists.len() as f64);
            score -= (ARTIST_REPEAT_WEIGHT + mood * 2.0) * decay.max(0.2);
        }
    }

    if cfg.genre_variety && !recent_genres.is_empty() {
        let genre = normalize(&track.genre);
        if !genre.is_empty() {
            if recent_genres.iter().any(|recent| recent == &genre) {
                score -= GENRE_REPEAT_PENALTY;
            } else {
                score += GENRE_VARIETY_BONUS + mood;
            }
        }
    }

    score
}

fn last_play_ms(track: &Track, played_at: &HashMap<String, u64>) -> Option<u64> {
    let last = played_at
        .get(&track.id)
        .copied()
        .unwrap_or(0)
        .max(track.last_played);
    (last > 0).then_some(last)
}

fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}

fn history_hash(history: &[String]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for id in history {
        for byte in id.as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn mix_seed(now_ms: u64, history_hash: u64) -> u64 {
    let mut x = now_ms ^ history_hash.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
