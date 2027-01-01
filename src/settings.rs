//! User settings persistence in a hand-rolled `key\tvalue` text format,
//! following `DecompilationCraft/src/settings.rs`. Unknown lines are ignored,
//! and loading never fails: malformed values fall back to their default.
//!
//! Stored at [`path_from_env`]: `$SG_SETTINGS`, else
//! `<config_dir>/settings.txt` (see [`crate::paths`]).

use crate::paths;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const EQ_BANDS_HZ: [u32; 10] = [60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub skin: String,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: String,
    pub music_folders: Vec<String>,
    pub show_lyrics: bool,
    pub fetch_art_and_lyrics: bool,
    pub organize_pattern: String,
    pub sync_enabled: bool,
    pub sync_port: u16,
    pub sync_bind: String,
    pub sync_token: String,
    pub eq_enabled: bool,
    pub eq_bands: [f32; 10],
    pub preamp_db: f32,
    pub balance: f32,
    pub crossfade_secs: u32,
    pub normalize: bool,
    pub plugin_dirs: Vec<String>,
    pub window_w: u32,
    pub window_h: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            skin: "modern".to_string(),
            volume: 0.75,
            shuffle: false,
            repeat: "all".to_string(),
            music_folders: Vec::new(),
            show_lyrics: true,
            fetch_art_and_lyrics: true,
            organize_pattern: "<Artist>/<Album>/<Track> - <Title>".to_string(),
            sync_enabled: false,
            sync_port: 4783,
            sync_bind: "127.0.0.1".to_string(),
            sync_token: String::new(),
            eq_enabled: false,
            eq_bands: [0.0; 10],
            preamp_db: 0.0,
            balance: 0.0,
            crossfade_secs: 0,
            normalize: false,
            plugin_dirs: Vec::new(),
            window_w: 1440,
            window_h: 900,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut settings = Self::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return settings;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('\t').or_else(|| line.split_once('=')) else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "theme" if matches!(value, "system" | "dark" | "light") => {
                    settings.theme = value.to_string();
                }
                "skin" if !value.is_empty() => {
                    settings.skin = value.to_string();
                }
                "volume" => {
                    if let Ok(v) = value.parse::<f32>()
                        && (0.0..=1.0).contains(&v)
                    {
                        settings.volume = v;
                    }
                }
                "shuffle" => settings.shuffle = parse_bool(value),
                "repeat" if matches!(value, "off" | "all" | "one") => {
                    settings.repeat = value.to_string();
                }
                "music_folder" | "music_folders" => {
                    if !value.is_empty() {
                        settings.music_folders.push(value.to_string());
                    }
                }
                "show_lyrics" => settings.show_lyrics = parse_bool(value),
                "fetch_art_and_lyrics" => settings.fetch_art_and_lyrics = parse_bool(value),
                "organize_pattern" if !value.is_empty() => {
                    settings.organize_pattern = value.to_string();
                }
                "sync_enabled" => settings.sync_enabled = parse_bool(value),
                "sync_port" => {
                    if let Ok(port) = value.parse::<u16>()
                        && port > 0
                    {
                        settings.sync_port = port;
                    }
                }
                "sync_bind" if !value.is_empty() => settings.sync_bind = value.to_string(),
                "sync_token" => settings.sync_token = value.to_string(),
                "eq_enabled" => settings.eq_enabled = parse_bool(value),
                "eq_band" => {
                    if let Some((idx, gain)) = value.split_once(',')
                        && let Ok(i) = idx.parse::<usize>()
                        && i < 10
                        && let Ok(g) = gain.parse::<f32>()
                        && (-12.0..=12.0).contains(&g)
                    {
                        settings.eq_bands[i] = g;
                    }
                }
                "preamp_db" => {
                    if let Ok(v) = value.parse::<f32>()
                        && (-12.0..=12.0).contains(&v)
                    {
                        settings.preamp_db = v;
                    }
                }
                "balance" => {
                    if let Ok(v) = value.parse::<f32>()
                        && (-1.0..=1.0).contains(&v)
                    {
                        settings.balance = v;
                    }
                }
                "crossfade_secs" => {
                    settings.crossfade_secs = value.parse().unwrap_or(0).min(12);
                }
                "normalize" => settings.normalize = parse_bool(value),
                "plugin_dir" => {
                    if !value.is_empty() {
                        settings.plugin_dirs.push(value.to_string());
                    }
                }
                "window_w" => settings.window_w = value.parse().unwrap_or(0),
                "window_h" => settings.window_h = value.parse().unwrap_or(0),
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = String::new();
        let mut line = |key: &str, value: &str| {
            out.push_str(key);
            out.push('\t');
            out.push_str(value);
            out.push('\n');
        };
        line("theme", &self.theme);
        line("skin", &self.skin);
        line("volume", &format!("{:.3}", self.volume));
        line("shuffle", &bool_str(self.shuffle));
        line("repeat", &self.repeat);
        for folder in &self.music_folders {
            line("music_folder", folder);
        }
        line("show_lyrics", &bool_str(self.show_lyrics));
        line("fetch_art_and_lyrics", &bool_str(self.fetch_art_and_lyrics));
        line("organize_pattern", &self.organize_pattern);
        line("sync_enabled", &bool_str(self.sync_enabled));
        line("sync_port", &self.sync_port.to_string());
        line("sync_bind", &self.sync_bind);
        line("sync_token", &self.sync_token);
        line("eq_enabled", &bool_str(self.eq_enabled));
        for (i, gain) in self.eq_bands.iter().enumerate() {
            line("eq_band", &format!("{i},{gain:.2}"));
        }
        line("preamp_db", &format!("{:.2}", self.preamp_db));
        line("balance", &format!("{:.3}", self.balance));
        line("crossfade_secs", &self.crossfade_secs.to_string());
        line("normalize", &bool_str(self.normalize));
        for dir in &self.plugin_dirs {
            line("plugin_dir", dir);
        }
        line("window_w", &self.window_w.to_string());
        line("window_h", &self.window_h.to_string());
        std::fs::write(path, out)
    }

    /// Bind the sync server to the LAN when enabled for Android pairing,
    /// otherwise loopback only.
    pub fn sync_bind_address(&self) -> String {
        if self.sync_bind == "0.0.0.0" || self.sync_bind == "::" {
            self.sync_bind.clone()
        } else if self.sync_enabled {
            "0.0.0.0".to_string()
        } else {
            "127.0.0.1".to_string()
        }
    }
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn bool_str(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

pub fn path_from_env() -> PathBuf {
    std::env::var_os("SG_SETTINGS")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths::file("settings.txt"))
}

/// Ensures a non-empty sync token exists when sync is enabled. Existing
/// tokens are kept so paired Android clients do not lose authentication.
pub fn ensure_sync_token(settings: &mut Settings) -> bool {
    if !settings.sync_token.is_empty() {
        return false;
    }
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    settings.sync_token = format!("sg-{nanos:016x}-{:08x}", std::process::id());
    true
}

pub fn data_home_from_env() -> Option<OsString> {
    std::env::var_os("XDG_DATA_HOME")
}
