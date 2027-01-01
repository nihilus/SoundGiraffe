//! Playback queue model with repeat modes, shuffle ordering, reordering,
//! remove/play-next edits and JSON snapshot/restore.
//!
//! Positions are zero-based indexes into [`Queue::ids`]. The position always
//! stays in range when the queue is non-empty: advancing past the last track
//! with repeat off returns `None` and leaves the current track at the tail.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "one" => RepeatMode::One,
            "all" => RepeatMode::All,
            _ => RepeatMode::Off,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }
}

impl std::fmt::Display for RepeatMode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    #[serde(alias = "queue")]
    ids: Vec<String>,
    #[serde(alias = "queue_pos")]
    position: usize,
    shuffle: bool,
    repeat: RepeatMode,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the queue contents and selects `start`, clamped to the last
    /// track when non-empty (or `0` when empty). Shuffle and repeat mode are
    /// preserved.
    pub fn set<I, S>(&mut self, items: I, start: usize)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.ids = items.into_iter().map(Into::into).collect();
        self.position = if self.ids.is_empty() {
            0
        } else {
            start.min(self.ids.len() - 1)
        };
    }

    pub fn current(&self) -> Option<&str> {
        self.ids.get(self.position).map(String::as_str)
    }

    /// Advances to the next track.
    ///
    /// With [`RepeatMode::One`], an automatic advance (`manual == false`)
    /// repeats the current track; a manual advance still moves on. At the tail,
    /// [`RepeatMode::All`] wraps to the first track, while off/one returns
    /// `None` and stays on the last track.
    pub fn next(&mut self, manual: bool) -> Option<&str> {
        if self.ids.is_empty() {
            self.position = 0;
            return None;
        }
        if !manual && self.repeat == RepeatMode::One {
            self.position = self.position.min(self.ids.len() - 1);
            return self.current();
        }
        if self.position + 1 < self.ids.len() {
            self.position += 1;
            return self.current();
        }
        if self.repeat == RepeatMode::All {
            self.position = 0;
            return self.current();
        }
        None
    }

    /// Moves to the previous track, restarting the first track at the head.
    pub fn previous(&mut self) -> Option<&str> {
        if self.ids.is_empty() {
            self.position = 0;
            return None;
        }
        self.position = self.position.min(self.ids.len() - 1);
        if self.position > 0 {
            self.position -= 1;
        }
        self.current()
    }

    /// Moves the entry at `from` to `to`, keeping the same track current.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.ids.len() || to >= self.ids.len() {
            return false;
        }
        if from == to {
            return true;
        }
        let old_position = self.position;
        let item = self.ids.remove(from);
        self.ids.insert(to, item);
        self.position = if old_position == from {
            to
        } else if from < old_position && to >= old_position {
            old_position - 1
        } else if from > old_position && to <= old_position {
            old_position + 1
        } else {
            old_position
        };
        true
    }

    /// Removes the first entry matching `id`.
    ///
    /// If the current entry is removed, the following entry takes its place
    /// (or the new last entry when the tail was removed).
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(index) = self.ids.iter().position(|item| item == id) else {
            return false;
        };
        self.ids.remove(index);
        if self.ids.is_empty() {
            self.position = 0;
        } else if index < self.position {
            self.position -= 1;
        } else if index == self.position && self.position >= self.ids.len() {
            self.position = self.ids.len() - 1;
        }
        true
    }

    /// Inserts `id` immediately after the current entry (or as the only entry
    /// when the queue is empty) and returns its index.
    pub fn insert_next(&mut self, id: impl Into<String>) -> usize {
        let id = id.into();
        if self.ids.is_empty() {
            self.ids.push(id);
            self.position = 0;
            return 0;
        }
        let index = (self.position + 1).min(self.ids.len());
        self.ids.insert(index, id);
        index
    }

    /// Deterministically shuffles the entries after the current position using
    /// a Fisher-Yates pass seeded with `seed`. The current track and already
    /// played prefix stay fixed.
    pub fn shuffle_remaining(&mut self, seed: u64) {
        if self.ids.len() < 2 || self.position + 1 >= self.ids.len() {
            return;
        }
        let start = self.position + 1;
        let mut state = seed;
        for index in (start + 1..self.ids.len()).rev() {
            let span = index - start + 1;
            let swap_index = start + (next_random(&mut state) as usize) % span;
            self.ids.swap(index, swap_index);
        }
    }

    /// Toggles shuffle, shuffling the remaining entries when enabling it.
    /// Returns the new shuffle state.
    pub fn toggle_shuffle(&mut self) -> bool {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.shuffle_remaining(fresh_seed());
        }
        self.shuffle
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.position = 0;
    }

    /// Serializes the queue state to JSON.
    pub fn snapshot(&self) -> String {
        serde_json::to_string(self).expect("queue snapshot is serializable")
    }

    /// Restores a queue from [`Queue::snapshot`] JSON and clamps an
    /// out-of-range position into the valid range.
    pub fn restore(json: &str) -> Result<Self, String> {
        let mut queue: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if queue.ids.is_empty() {
            queue.position = 0;
        } else if queue.position >= queue.ids.len() {
            queue.position = queue.ids.len() - 1;
        }
        Ok(queue)
    }

    /// Restores JSON into this queue in place.
    pub fn restore_into(&mut self, json: &str) -> Result<(), String> {
        *self = Self::restore(json)?;
        Ok(())
    }
}

fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn fresh_seed() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    now ^ sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}
