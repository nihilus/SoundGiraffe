//! Cross-platform configuration and data paths.
//!
//! `$SG_CONFIG_DIR` overrides everything, otherwise:
//! - Linux/BSD: `$XDG_CONFIG_HOME/soundgiraffe` or `~/.config/soundgiraffe`
//! - Windows: `%APPDATA%\soundgiraffe` (fallback `%USERPROFILE%\AppData\Roaming`)
//! - macOS: `~/Library/Application Support/soundgiraffe`
//! - other: `~/.soundgiraffe`

use std::path::PathBuf;

pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SG_CONFIG_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA")
            && !appdata.is_empty()
        {
            return PathBuf::from(appdata).join("soundgiraffe");
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(profile)
                .join("AppData")
                .join("Roaming")
                .join("soundgiraffe");
        }
    }
    if cfg!(target_os = "macos")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("soundgiraffe");
    }
    if !cfg!(windows)
        && let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("soundgiraffe");
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        return PathBuf::from(home).join(".soundgiraffe");
    }
    PathBuf::from("soundgiraffe-config")
}

pub fn file(name: &str) -> PathBuf {
    config_dir().join(name)
}

pub fn ensure_config_dir() -> std::io::Result<PathBuf> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn cache_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
    } else {
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
    };
    let base = base.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")));
    match base {
        Some(dir) => dir.join("soundgiraffe"),
        None => config_dir().join("cache"),
    }
}
