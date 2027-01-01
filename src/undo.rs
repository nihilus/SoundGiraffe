//! Bounded undo/redo history for editor and library snapshots.
//!
//! Each [`UndoEntry`] stores the label of a mutation together with the state
//! captured immediately before that mutation. Call [`UndoManager::push`] before
//! applying a change, then pass the state produced by the change to
//! [`UndoManager::undo`] or [`UndoManager::redo`] to move through history.

use std::time::{SystemTime, UNIX_EPOCH};

/// Default maximum number of retained history entries.
pub const DEFAULT_LIMIT: usize = 100;

/// A labelled snapshot of application state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoEntry<T> {
    pub label: String,
    pub state: T,
    pub timestamp_ms: u64,
}

/// Bounded past/future stacks of state snapshots.
///
/// `past` holds states that can be restored by [`Self::undo`]; `future` holds
/// states that can be restored by [`Self::redo`]. The total number of retained
/// entries never exceeds `limit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoManager<T> {
    past: Vec<UndoEntry<T>>,
    future: Vec<UndoEntry<T>>,
    limit: usize,
}

impl<T> UndoManager<T> {
    /// Creates a history retaining at most `limit` entries.
    pub fn new(limit: usize) -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
            limit,
        }
    }

    /// Records `before` under `label` prior to a mutation.
    ///
    /// Any redo branch is discarded, and the oldest past entries are evicted
    /// when the limit is exceeded.
    pub fn push(&mut self, label: impl Into<String>, before: T) {
        self.future.clear();
        self.past.push(UndoEntry {
            label: label.into(),
            state: before,
            timestamp_ms: now_ms(),
        });
        let excess = self.past.len().saturating_sub(self.limit);
        if excess > 0 {
            self.past.drain(..excess);
        }
    }

    /// Restores the most recent past state, storing `current` for redo.
    pub fn undo(&mut self, current: T) -> Option<UndoEntry<T>> {
        let entry = self.past.pop()?;
        self.future.push(UndoEntry {
            label: entry.label.clone(),
            state: current,
            timestamp_ms: entry.timestamp_ms,
        });
        Some(entry)
    }

    /// Restores the most recently undone state, storing `current` for undo.
    pub fn redo(&mut self, current: T) -> Option<UndoEntry<T>> {
        let entry = self.future.pop()?;
        self.past.push(UndoEntry {
            label: entry.label.clone(),
            state: current,
            timestamp_ms: entry.timestamp_ms,
        });
        Some(entry)
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.past.last().map(|entry| entry.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.future.last().map(|entry| entry.label.as_str())
    }

    /// Drops all undoable and redoable entries.
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
    }

    /// Total number of retained entries, including undone ones.
    pub fn len(&self) -> usize {
        self.past.len() + self.future.len()
    }

    pub fn is_empty(&self) -> bool {
        self.past.is_empty() && self.future.is_empty()
    }

    /// Labels of undoable changes, oldest first, for a history dialog.
    pub fn diff_labels(&self) -> Vec<String> {
        self.past.iter().map(|entry| entry.label.clone()).collect()
    }
}

impl<T> Default for UndoManager<T> {
    fn default() -> Self {
        Self::new(DEFAULT_LIMIT)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
