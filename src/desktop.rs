//! What SoundGiraffe takes from and gives to a desktop: the compiled-in icon,
//! the freedesktop menu entry, and the OS light/dark setting (Follow OS).

use eframe::egui::Theme;
use std::ffi::OsString;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const ICON_PNG: &[u8] = include_bytes!("../docs/icon.png");
pub const WINDOW_ICON_PNG: &[u8] = include_bytes!("../packaging/icons/64.png");

const SMALL_ICONS: [(u32, &[u8]); 6] = [
    (16, include_bytes!("../packaging/icons/16.png")),
    (22, include_bytes!("../packaging/icons/22.png")),
    (24, include_bytes!("../packaging/icons/24.png")),
    (32, include_bytes!("../packaging/icons/32.png")),
    (48, include_bytes!("../packaging/icons/48.png")),
    (64, WINDOW_ICON_PNG),
];

const UNMARKED_DARK_THEMES: [&str; 2] = ["BlackMATE", "HighContrastInverse"];

/// The desktop's colour scheme on Linux/BSD, where winit reports none.
/// `None` on Windows, macOS, or when `gsettings` cannot tell.
pub fn system_theme() -> Option<Theme> {
    if cfg!(any(windows, target_os = "macos")) {
        return None;
    }
    let current_desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let (schema, key) = theme_setting(&current_desktop);
    let output = Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    parse_theme(&String::from_utf8_lossy(&output.stdout))
}

pub fn theme_setting(current_desktop: &str) -> (&'static str, &'static str) {
    for name in current_desktop.split(':') {
        match name {
            "MATE" => return ("org.mate.interface", "gtk-theme"),
            "X-Cinnamon" => return ("org.cinnamon.desktop.interface", "gtk-theme"),
            _ => {}
        }
    }
    ("org.gnome.desktop.interface", "color-scheme")
}

pub fn parse_theme(output: &str) -> Option<Theme> {
    let name = output
        .trim()
        .strip_prefix('\'')?
        .strip_suffix('\'')
        .filter(|name| !name.is_empty())?;
    let dark = UNMARKED_DARK_THEMES.contains(&name)
        || name
            .split('-')
            .any(|word| word.eq_ignore_ascii_case("dark"));
    Some(if dark { Theme::Dark } else { Theme::Light })
}

pub fn data_home(xdg_data_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let xdg = xdg_data_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    xdg.or_else(|| {
        home.filter(|home| !home.is_empty())
            .map(|home| Path::new(&home).join(".local/share"))
    })
}

/// Write themed icons and `applications/soundgiraffe.desktop`; return their paths.
pub fn install(data_home: &Path, executable: &Path) -> Result<Vec<PathBuf>> {
    let entry = menu_entry(executable)?;
    let themed = |size: u32, png| {
        let path = format!("icons/hicolor/{size}x{size}/apps/soundgiraffe.png");
        (data_home.join(path), png)
    };
    let mut files: Vec<(PathBuf, &[u8])> = SMALL_ICONS
        .iter()
        .map(|&(size, png)| themed(size, png))
        .collect();
    files.push(themed(512, ICON_PNG));
    files.push((
        data_home.join("applications/soundgiraffe.desktop"),
        entry.as_bytes(),
    ));
    for (path, contents) in &files {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, contents)?;
    }
    Ok(files.into_iter().map(|(path, _)| path).collect())
}

pub fn menu_entry(executable: &Path) -> Result<String> {
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=SoundGiraffe\n\
         Comment=Music library manager and player\n\
         Exec={} %f\n\
         Icon=soundgiraffe\n\
         Terminal=false\n\
         Categories=Audio;AudioVideo;Player;Music;\n\
         MimeType=audio/mpeg;audio/flac;audio/ogg;audio/x-wav;audio/mp4;\n\
         StartupWMClass=SoundGiraffe\n",
        exec_argument(executable)?
    ))
}

fn exec_argument(executable: &Path) -> Result<String> {
    let s = executable
        .to_str()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "executable path is not UTF-8"))?;
    Ok(s.replace(' ', "\\ "))
}
