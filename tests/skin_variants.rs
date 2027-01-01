mod common;

use common::Sandbox;
use eframe::egui::{Color32, Theme, ThemePreference, Ui};
use soundgiraffe::skins::{SkinPack, SkinPalette, installed_skin_by_name};
use soundgiraffe::theme::{self, Skin};
use std::path::{Path, PathBuf};

const PALETTE_KEYS: [&str; 12] = [
    "name",
    "author",
    "dark",
    "chrome",
    "panel",
    "raised",
    "lcd_bg",
    "lcd_fg",
    "accent",
    "text",
    "bevel_light",
    "bevel_dark",
];

const _: fn(&str) -> Option<SkinPack> = installed_skin_by_name;
const _: fn(&mut Ui, &SkinPalette, fn(&mut Ui)) = theme::lcd_panel_with_palette;

fn sample_skin(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tools/skins")
        .join(name)
}

#[test]
fn skin_all_has_six_variants_with_expected_labels() {
    assert_eq!(Skin::ALL.len(), 6);
    let expected = [
        (Skin::Modern, "Modern", "modern"),
        (Skin::Chrome, "Chrome", "chrome"),
        (Skin::WinampClassic, "Winamp Classic", "winamp-classic"),
        (Skin::WinampMidnight, "Winamp Midnight", "winamp-midnight"),
        (Skin::Xmms, "XMMS", "xmms"),
        (Skin::Audacity, "Audacity", "audacity"),
    ];
    for (skin, (expected_skin, label, id)) in Skin::ALL.iter().zip(expected) {
        assert_eq!(*skin, expected_skin);
        assert_eq!(skin.label(), label);
        assert_eq!(skin.as_str(), id);
        assert_eq!(Skin::from_str(id), *skin);
    }
    assert_eq!(Skin::is_classic(Skin::Modern), false);
    assert!(Skin::ALL.iter().skip(1).all(|s| s.is_classic()));
}

#[test]
fn apply_theme_resolves_each_variant() {
    let cases = [
        (
            Skin::Modern,
            false,
            Color32::from_rgb(0xF7, 0xF9, 0xFC),
            Color32::from_rgb(0x17, 0x1D, 0x27),
        ),
        (
            Skin::Chrome,
            false,
            Color32::from_rgb(0x6E, 0x72, 0x7A),
            Color32::from_rgb(0x2E, 0x35, 0x40),
        ),
        (
            Skin::WinampClassic,
            true,
            Color32::from_rgb(0x2E, 0x35, 0x40),
            Color32::from_rgb(0x2E, 0x35, 0x40),
        ),
        (
            Skin::WinampMidnight,
            true,
            Color32::from_rgb(0x23, 0x2A, 0x33),
            Color32::from_rgb(0x23, 0x2A, 0x33),
        ),
        (
            Skin::Xmms,
            true,
            Color32::from_rgb(0x3D, 0x46, 0x4D),
            Color32::from_rgb(0x3D, 0x46, 0x4D),
        ),
        (
            Skin::Audacity,
            false,
            Color32::from_rgb(0xC7, 0xCD, 0xD5),
            Color32::from_rgb(0xC7, 0xCD, 0xD5),
        ),
    ];

    for (skin, expected_dark, expected_light_fill, expected_dark_fill) in cases {
        let ctx = eframe::egui::Context::default();
        assert_eq!(
            theme::apply_theme(&ctx, ThemePreference::System, Some(Theme::Light), skin),
            expected_dark,
            "theme resolution for {}",
            skin.label()
        );
        let active = if expected_dark {
            Theme::Dark
        } else {
            Theme::Light
        };
        assert_eq!(ctx.theme(), active, "active theme for {}", skin.label());
        assert_eq!(
            ctx.style_of(Theme::Light).visuals.panel_fill,
            expected_light_fill,
            "light panel fill for {}",
            skin.label()
        );
        assert_eq!(
            ctx.style_of(Theme::Dark).visuals.panel_fill,
            expected_dark_fill,
            "dark panel fill for {}",
            skin.label()
        );
    }

    let ctx = eframe::egui::Context::default();
    assert!(theme::apply_theme(
        &ctx,
        ThemePreference::System,
        Some(Theme::Dark),
        Skin::Modern,
    ));
    assert_eq!(ctx.theme(), Theme::Dark);
    assert_eq!(
        ctx.style_of(Theme::Dark).visuals.panel_fill,
        Color32::from_rgb(0x17, 0x1D, 0x27)
    );
}

#[test]
fn load_sample_skins_from_tools() {
    let cases = [
        ("soundgiraffe-classic.sgskin", "SoundGiraffe Classic", false),
        ("xmms-90s.sgskin", "XMMS 90s", true),
        ("audacity-classic.sgskin", "Audacity Classic", false),
    ];
    for (file, expected_name, expected_dark) in cases {
        let path = sample_skin(file);
        let pack = SkinPack::load(&path).unwrap_or_else(|e| panic!("load {file}: {e}"));
        assert_eq!(pack.palette.name, expected_name, "{file}");
        assert_eq!(pack.palette.author, "SoundGiraffe Contributors", "{file}");
        assert_eq!(pack.palette.dark, expected_dark, "{file}");
        assert!(pack.bitmaps.is_empty(), "{file}");
        assert_eq!(pack.source, path, "{file}");
    }

    let path = sample_skin("soundgiraffe-demo.wsz");
    let pack = SkinPack::load(&path).unwrap_or_else(|e| panic!("load demo wsz: {e}"));
    assert_eq!(pack.palette.name, "SoundGiraffe Classic");
    assert_eq!(pack.palette.author, "SoundGiraffe Contributors");
    assert!(!pack.palette.dark);
    assert_eq!(pack.source, path);
    assert!(pack.bitmaps.contains_key("MAIN.BMP"));
    let main = pack.bitmap("main.bmp").expect("MAIN.BMP decoded");
    assert_eq!(main.size, [275, 116]);
}

#[test]
fn skin_pack_to_json_is_version_free_palette() {
    for file in [
        "soundgiraffe-classic.sgskin",
        "soundgiraffe-demo.wsz",
        "xmms-90s.sgskin",
        "audacity-classic.sgskin",
    ] {
        let pack = SkinPack::load(&sample_skin(file)).unwrap();
        let json = pack.to_json().unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let map = value.as_object().expect("palette object");
        assert_eq!(map.len(), 12, "{file}");
        for key in PALETTE_KEYS {
            assert!(map.contains_key(key), "{file} missing {key}");
        }
        assert!(!map.contains_key("version"), "{file} has version key");
        let roundtrip: SkinPalette = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, pack.palette, "{file}");
    }
}

#[test]
fn installed_skin_by_name_loads_copied_sample() {
    let sb = Sandbox::new("skin-variants-installed");
    let skins_dir = sb.path("skins");
    std::fs::create_dir_all(&skins_dir).unwrap();
    std::fs::copy(
        sample_skin("soundgiraffe-classic.sgskin"),
        skins_dir.join("soundgiraffe-classic.sgskin"),
    )
    .unwrap();
    std::fs::copy(
        sample_skin("soundgiraffe-demo.wsz"),
        skins_dir.join("soundgiraffe-demo.wsz"),
    )
    .unwrap();

    let by_name = installed_skin_by_name as fn(&str) -> Option<SkinPack>;
    let classic = by_name("soundgiraffe-classic").expect("installed classic skin");
    assert_eq!(classic.palette.name, "SoundGiraffe Classic");
    assert_eq!(
        classic.source,
        skins_dir.join("soundgiraffe-classic.sgskin")
    );
    let demo = by_name("soundgiraffe-demo").expect("installed demo skin");
    assert_eq!(demo.palette.name, "SoundGiraffe Classic");
    assert!(demo.bitmap("MAIN.BMP").is_some());
    assert!(by_name("missing").is_none());
    assert!(by_name("../soundgiraffe-classic").is_none());
}
