use eframe::egui::Theme;
use soundgiraffe::desktop;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
const ICON_SIZES: [u32; 7] = [16, 22, 24, 32, 48, 64, 512];
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempDataHome {
    dir: PathBuf,
}

impl TempDataHome {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "soundgiraffe-desktop-install-{}-{nanos}-{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create unique temp data home");
        Self { dir }
    }

    fn path(&self) -> &Path {
        &self.dir
    }

    fn icon(&self, size: u32) -> PathBuf {
        self.path()
            .join(format!("icons/hicolor/{size}x{size}/apps/soundgiraffe.png"))
    }

    fn desktop_entry(&self) -> PathBuf {
        self.path().join("applications/soundgiraffe.desktop")
    }
}

impl Drop for TempDataHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn install_writes_all_themed_icons_and_desktop_entry() {
    let data_home = TempDataHome::new();
    let executable = Path::new("/usr/bin/soundgiraffe");

    let written = desktop::install(data_home.path(), executable).expect("install desktop files");
    assert_eq!(written.len(), ICON_SIZES.len() + 1);

    let mut expected: Vec<PathBuf> = ICON_SIZES
        .iter()
        .map(|&size| data_home.icon(size))
        .collect();
    expected.push(data_home.desktop_entry());
    let mut sorted_written = written.clone();
    sorted_written.sort();
    expected.sort();
    assert_eq!(sorted_written, expected);

    for &size in &ICON_SIZES {
        let path = data_home.icon(size);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        assert!(!bytes.is_empty(), "empty icon {}", path.display());
        assert!(
            bytes.starts_with(PNG_MAGIC),
            "invalid PNG magic in {}",
            path.display()
        );
        assert!(
            bytes.len() >= 24,
            "truncated PNG header in {}",
            path.display()
        );
        assert_eq!(
            &bytes[12..16],
            b"IHDR",
            "missing IHDR in {}",
            path.display()
        );
        let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        assert_eq!(
            (width, height),
            (size, size),
            "wrong size in {}",
            path.display()
        );
    }
    assert_eq!(
        std::fs::read(data_home.icon(64)).unwrap(),
        desktop::WINDOW_ICON_PNG
    );
    assert_eq!(
        std::fs::read(data_home.icon(512)).unwrap(),
        desktop::ICON_PNG
    );

    let entry_path = data_home.desktop_entry();
    let entry = std::fs::read_to_string(&entry_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", entry_path.display()));
    assert!(!entry.trim().is_empty());
    assert!(entry.starts_with("[Desktop Entry]\n"));
    assert!(entry.contains("Name=SoundGiraffe\n"));
    assert!(entry.contains("Exec=/usr/bin/soundgiraffe %f\n"));
    assert!(entry.contains("Icon=soundgiraffe\n"));
    assert!(entry.contains("Categories=Audio;"));
    assert_eq!(entry, desktop::menu_entry(executable).unwrap());
}

#[test]
fn data_home_fallback_logic() {
    let xdg = OsString::from("/var/tmp/soundgiraffe-data");
    let home = OsString::from("/home/example");
    let expected_xdg = PathBuf::from("/var/tmp/soundgiraffe-data");
    let expected_home = PathBuf::from("/home/example/.local/share");

    assert_eq!(
        desktop::data_home(Some(xdg.clone()), None),
        Some(expected_xdg.clone())
    );
    assert_eq!(
        desktop::data_home(Some(xdg), Some(home.clone())),
        Some(expected_xdg)
    );
    assert_eq!(
        desktop::data_home(Some(OsString::from("relative/data")), Some(home.clone())),
        Some(expected_home.clone())
    );
    assert_eq!(
        desktop::data_home(Some(OsString::new()), Some(home.clone())),
        Some(expected_home.clone())
    );
    assert_eq!(desktop::data_home(None, Some(home)), Some(expected_home));
    assert_eq!(desktop::data_home(None, None), None);
    assert_eq!(desktop::data_home(None, Some(OsString::new())), None);
    assert_eq!(
        desktop::data_home(Some(OsString::from("relative")), Some(OsString::new())),
        None
    );
}

#[test]
fn theme_setting_parsing() {
    let gnome = ("org.gnome.desktop.interface", "color-scheme");
    let mate = ("org.mate.interface", "gtk-theme");
    let cinnamon = ("org.cinnamon.desktop.interface", "gtk-theme");

    assert_eq!(desktop::theme_setting("MATE"), mate);
    assert_eq!(desktop::theme_setting("X-Cinnamon"), cinnamon);
    assert_eq!(desktop::theme_setting("ubuntu:X-Cinnamon:GNOME"), cinnamon);
    assert_eq!(desktop::theme_setting("MATE:X-Cinnamon"), mate);
    assert_eq!(desktop::theme_setting("GNOME:Ubuntu"), gnome);
    assert_eq!(desktop::theme_setting("KDE"), gnome);
    assert_eq!(desktop::theme_setting(""), gnome);

    assert_eq!(desktop::parse_theme("'prefer-dark'\n"), Some(Theme::Dark));
    assert_eq!(desktop::parse_theme("'Adwaita'\n"), Some(Theme::Light));
    assert_eq!(desktop::parse_theme("'BlackMATE'"), Some(Theme::Dark));
    assert_eq!(desktop::parse_theme("'gtk-DARK'"), Some(Theme::Dark));
    assert_eq!(desktop::parse_theme("''"), None);
    assert_eq!(desktop::parse_theme("prefer-dark"), None);
}
