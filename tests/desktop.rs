mod common;

use common::Sandbox;
use eframe::egui::Theme;
use soundgiraffe::desktop;
use std::ffi::OsString;
use std::path::Path;

#[test]
fn parse_theme_outputs() {
    assert_eq!(desktop::parse_theme("'prefer-dark'\n"), Some(Theme::Dark));
    assert_eq!(desktop::parse_theme("'Adwaita'\n"), Some(Theme::Light));
    assert_eq!(desktop::parse_theme("'BlackMATE'"), Some(Theme::Dark));
    assert_eq!(
        desktop::parse_theme("'HighContrastInverse'"),
        Some(Theme::Dark)
    );
    assert_eq!(desktop::parse_theme("'gtk-DARK'"), Some(Theme::Dark));
    assert_eq!(desktop::parse_theme("' '"), Some(Theme::Light));
    assert_eq!(desktop::parse_theme(""), None);
    assert_eq!(desktop::parse_theme("prefer-dark"), None);
    assert_eq!(desktop::parse_theme("''"), None);
}

#[test]
fn theme_setting_by_desktop() {
    assert_eq!(
        desktop::theme_setting("MATE"),
        ("org.mate.interface", "gtk-theme")
    );
    assert_eq!(
        desktop::theme_setting("ubuntu:X-Cinnamon:GNOME"),
        ("org.cinnamon.desktop.interface", "gtk-theme")
    );
    assert_eq!(
        desktop::theme_setting("GNOME:Ubuntu"),
        ("org.gnome.desktop.interface", "color-scheme")
    );
    assert_eq!(
        desktop::theme_setting(""),
        ("org.gnome.desktop.interface", "color-scheme")
    );
}

#[test]
fn data_home_prefers_absolute_xdg() {
    let abs = OsString::from("/tmp/sg-data-home");
    let home = OsString::from("/home/example");
    assert_eq!(
        desktop::data_home(Some(abs.clone()), Some(home.clone())),
        Some(Path::new("/tmp/sg-data-home").to_path_buf())
    );
    assert_eq!(
        desktop::data_home(Some(OsString::from("relative")), Some(home.clone())),
        Some(Path::new("/home/example/.local/share").to_path_buf())
    );
    assert_eq!(
        desktop::data_home(Some(OsString::from("relative")), None),
        None
    );
}

#[test]
fn menu_entry_and_install() {
    let entry = desktop::menu_entry(Path::new("/usr/bin/soundgiraffe")).unwrap();
    assert!(entry.starts_with("[Desktop Entry]\n"));
    assert!(entry.contains("Name=SoundGiraffe\n"));
    assert!(entry.contains("Exec=/usr/bin/soundgiraffe %f\n"));
    assert!(entry.contains("Icon=soundgiraffe\n"));
    assert!(entry.contains("Terminal=false\n"));
    assert!(entry.contains("Categories=Audio;AudioVideo;Player;Music;\n"));

    let escaped = desktop::menu_entry(Path::new("/opt/my app/soundgiraffe")).unwrap();
    assert!(escaped.contains("Exec=/opt/my\\ app/soundgiraffe %f\n"));

    let sb = Sandbox::new("desktop");
    let files = desktop::install(&sb.dir, Path::new("/usr/bin/soundgiraffe")).unwrap();
    assert_eq!(files.len(), 8);
    for file in &files {
        assert!(file.is_file(), "missing {}", file.display());
    }
    let desktop_file = files
        .iter()
        .find(|p| p.ends_with("applications/soundgiraffe.desktop"))
        .unwrap();
    assert_eq!(std::fs::read_to_string(desktop_file).unwrap(), entry);
    let icon = files
        .iter()
        .find(|p| p.ends_with("icons/hicolor/64x64/apps/soundgiraffe.png"))
        .unwrap();
    assert_eq!(std::fs::read(icon).unwrap(), desktop::WINDOW_ICON_PNG);
    assert!(desktop::ICON_PNG.starts_with(&[0x89, b'P', b'N', b'G']));
}
