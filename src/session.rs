//! Session state persisted across restarts: queue, position, active view,
//! sort order, docked Winamp windows and selection.
//!
//! Settings, library, playlists, radio stations and skin choice live in their
//! own files; this file only restores UI state on reopening.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionState {
    pub queue: Vec<String>,
    pub queue_pos: usize,
    pub view: String,
    pub sort: String,
    pub ascending: bool,
    pub show_eq: bool,
    pub show_playlist: bool,
    pub show_visualizer: bool,
    pub selected: Vec<String>,
    pub radio_query: String,
    pub radio_tag: String,
    pub radio_only_favorites: bool,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            queue_pos: 0,
            view: "tracks".to_string(),
            sort: "title".to_string(),
            ascending: true,
            show_eq: false,
            show_playlist: true,
            show_visualizer: false,
            selected: Vec::new(),
            radio_query: String::new(),
            radio_tag: String::new(),
            radio_only_favorites: false,
        }
    }
}

pub fn path() -> PathBuf {
    crate::paths::file("session.json")
}

pub fn load(path: &std::path::Path) -> SessionState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(path: &std::path::Path, state: &SessionState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, text)
}

pub fn sort_key_from_str(s: &str) -> crate::library::SortKey {
    use crate::library::SortKey;
    match s {
        "artist" => SortKey::Artist,
        "album" => SortKey::Album,
        "genre" => SortKey::Genre,
        "year" => SortKey::Year,
        "rating" => SortKey::Rating,
        "duration" => SortKey::Duration,
        "play_count" => SortKey::PlayCount,
        "path" => SortKey::Path,
        _ => SortKey::Title,
    }
}

pub fn sort_key_to_str(key: crate::library::SortKey) -> &'static str {
    use crate::library::SortKey;
    match key {
        SortKey::Title => "title",
        SortKey::Artist => "artist",
        SortKey::Album => "album",
        SortKey::Genre => "genre",
        SortKey::Year => "year",
        SortKey::Rating => "rating",
        SortKey::Duration => "duration",
        SortKey::PlayCount => "play_count",
        SortKey::Path => "path",
    }
}

pub fn view_from_str(s: &str) -> &'static str {
    match s {
        "now_playing" => "now_playing",
        "artists" => "artists",
        "albums" => "albums",
        "genres" => "genres",
        "recent" => "recent",
        "top_rated" => "top_rated",
        "playlists" => "playlists",
        "radio" => "radio",
        "podcasts" => "podcasts",
        "plugins" => "plugins",
        "settings" => "settings",
        _ => "tracks",
    }
}

pub fn view_to_str(view: &str) -> &'static str {
    view_from_str(view)
}
