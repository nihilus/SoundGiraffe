mod common;

use common::Sandbox;
use eframe::egui::{Color32, CornerRadius, Theme};
use soundgiraffe::skins::{
    SkinPack, SkinPalette, available_skins, builtin_pack, install_skin, theme_from_dark,
    visuals_for_pack,
};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

fn tiny_bmp() -> Vec<u8> {
    // 2x2 24-bit uncompressed BMP (14-byte file header + 40-byte DIB + 16-byte pixels).
    let mut out = Vec::new();
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&70u32.to_le_bytes()); // file size
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes()); // pixel offset
    out.extend_from_slice(&40u32.to_le_bytes()); // DIB size
    out.extend_from_slice(&2i32.to_le_bytes()); // width
    out.extend_from_slice(&2i32.to_le_bytes()); // height
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&24u16.to_le_bytes()); // bpp
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&16u32.to_le_bytes()); // image size
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0, 0]);
    out.extend_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0, 0]);
    out
}

#[test]
fn palette_hex_colors_and_visuals() {
    assert_eq!(
        SkinPalette::from_hex("#6E727A"),
        Some(Color32::from_rgb(0x6E, 0x72, 0x7A))
    );
    assert_eq!(
        SkinPalette::from_hex("0a120a"),
        Some(Color32::from_rgb(0x0A, 0x12, 0x0A))
    );
    assert_eq!(SkinPalette::from_hex("#GGGGGG"), None);
    assert_eq!(SkinPalette::from_hex("#12345"), None);
    assert_eq!(SkinPalette::from_hex(""), None);

    let classic = SkinPalette::winamp_classic();
    let midnight = SkinPalette::winamp_midnight();
    assert!(!classic.dark);
    assert!(midnight.dark);
    assert_eq!(classic.color("chrome"), Color32::from_rgb(0x6E, 0x72, 0x7A));
    assert_eq!(classic.color("lcd_fg"), Color32::from_rgb(0x5B, 0xEB, 0x5B));
    assert_eq!(classic.color("unknown"), classic.color("chrome"));

    let mut broken = classic.clone();
    broken.chrome = "not-hex".into();
    assert_eq!(broken.color("chrome"), Color32::GRAY);

    let v = classic.visuals();
    assert!(!v.dark_mode);
    assert_eq!(v.panel_fill, classic.color("chrome"));
    assert_eq!(v.extreme_bg_color, classic.color("lcd_bg"));
    assert_eq!(v.widgets.active.bg_fill, classic.color("accent"));
    assert_eq!(
        v.widgets.noninteractive.corner_radius,
        CornerRadius::same(2)
    );
    assert_eq!(v.window_corner_radius, CornerRadius::same(3));
    assert!(midnight.visuals().dark_mode);
    assert_eq!(
        visuals_for_pack(&builtin_pack("winamp-midnight")).panel_fill,
        midnight.color("chrome")
    );
    assert_eq!(theme_from_dark(true), Theme::Dark);
    assert_eq!(theme_from_dark(false), Theme::Light);
}

#[test]
fn load_sgskin_json_and_install() {
    let sb = Sandbox::new("skins-json");
    let mut palette = SkinPalette::winamp_midnight();
    palette.name = "Custom Midnight".into();
    palette.author = "Test".into();
    palette.accent = "#123456".into();

    let path = sb.path("custom.sgskin");
    std::fs::write(&path, serde_json::to_string_pretty(&palette).unwrap()).unwrap();
    let pack = SkinPack::load(&path).unwrap();
    assert_eq!(pack.palette, palette);
    assert!(pack.bitmaps.is_empty());
    assert_eq!(pack.source, path);
    assert!(pack.to_json().unwrap().contains("Custom Midnight"));

    let installed = install_skin(&path).unwrap();
    assert_eq!(installed.palette, palette);
    assert_eq!(installed.source, sb.path("skins/custom.sgskin"));
    let list = available_skins();
    assert!(
        list.iter()
            .any(|(name, p)| name == "custom" && p == &installed.source)
    );
    assert!(list.len() >= 3);

    let unsupported = sb.path("bad.txt");
    std::fs::write(&unsupported, "{}").unwrap();
    assert!(SkinPack::load(&unsupported).is_err());
    assert!(SkinPack::load(&sb.path("missing.sgskin")).is_err());
}

#[test]
fn load_wsz_zip_with_xml_and_bitmap() {
    let sb = Sandbox::new("skins-wsz");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    zip.start_file("skin.xml", options).unwrap();
    zip.write_all(
        b"<skin>\n<name>Neon Classic</name>\n<author>Tester</author>\n\
          <lcd color=\"#102030\" />\n<text color=\"#AABBCC\" />\n</skin>\n",
    )
    .unwrap();
    zip.start_file("MAIN.BMP", options).unwrap();
    zip.write_all(&tiny_bmp()).unwrap();
    let data = zip.finish().unwrap().into_inner();
    let path = sb.path("neon.wsz");
    std::fs::write(&path, data).unwrap();

    let pack = SkinPack::load(&path).unwrap();
    assert_eq!(pack.palette.name, "Neon Classic");
    assert_eq!(pack.palette.author, "Tester");
    assert_eq!(pack.palette.lcd_bg, "#102030");
    assert_eq!(pack.palette.lcd_fg, "#AABBCC");
    assert_eq!(pack.source, path);
    let bmp = pack.bitmap("main.bmp").expect("MAIN.BMP decoded");
    assert_eq!((bmp.width(), bmp.height()), (2, 2));
    assert_eq!(pack.bitmaps.len(), 1);
    assert!(!visuals_for_pack(&pack).dark_mode);
}

#[test]
fn load_skin_directory() {
    let sb = Sandbox::new("skins-dir");
    let dir = sb.path("skin-dir");
    std::fs::create_dir_all(&dir).unwrap();
    let palette = SkinPalette::winamp_midnight();
    std::fs::write(
        dir.join("skin.json"),
        serde_json::to_string(&palette).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("main.bmp"), tiny_bmp()).unwrap();

    let pack = SkinPack::load(&dir).unwrap();
    assert_eq!(pack.palette, palette);
    assert!(pack.bitmap("MAIN.BMP").is_some());
    assert_eq!(pack.source, dir);
}
