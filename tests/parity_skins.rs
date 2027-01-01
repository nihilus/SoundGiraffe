mod common;

use common::Sandbox;
use eframe::egui::{Color32, ColorImage};
use image::{Rgba, RgbaImage};
use soundgiraffe::skin_layout::{self, Rect, SkinLayout, layout_for, region_for, slice};
use soundgiraffe::skins::{SkinPack, SkinPalette, load_xsk};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn sample_skin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tools/skins")
        .join(name)
}

fn filled_image(width: usize, height: usize, rgba: [u8; 4]) -> ColorImage {
    ColorImage::filled(
        [width, height],
        Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]),
    )
}

fn pixel(image: &ColorImage, x: usize, y: usize) -> Color32 {
    image.pixels[y * image.size[0] + x]
}

#[test]
fn classic_region_coordinates_and_layout_tables() {
    assert_eq!(
        region_for("MAIN.BMP", "background", false),
        Some(Rect::new(0, 0, 275, 116))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "previous", false),
        Some(Rect::new(0, 0, 23, 18))
    );
    assert_eq!(
        region_for("cbuttons", "previous", true),
        Some(Rect::new(0, 18, 23, 18))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "play", false),
        Some(Rect::new(23, 0, 23, 18))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "play", true),
        Some(Rect::new(23, 18, 23, 18))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "pause", false),
        Some(Rect::new(46, 0, 23, 18))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "stop", false),
        Some(Rect::new(69, 0, 23, 18))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "next", false),
        Some(Rect::new(92, 0, 23, 18))
    );
    assert_eq!(
        region_for("CBUTTONS.BMP", "eject", false),
        Some(Rect::new(114, 0, 22, 16))
    );

    assert_eq!(
        region_for("NUMBERS.BMP", "0", false),
        Some(Rect::new(0, 0, 9, 13))
    );
    assert_eq!(
        region_for("NUMBERS.BMP", "5", false),
        Some(Rect::new(45, 0, 9, 13))
    );
    assert_eq!(
        region_for("numbers.bmp", "digit9", false),
        Some(Rect::new(81, 0, 9, 13))
    );

    assert_eq!(
        region_for("TITLEBAR.BMP", "titlebar", false),
        Some(Rect::new(27, 0, 275, 14))
    );
    assert_eq!(
        region_for("TITLEBAR.BMP", "close", true),
        Some(Rect::new(18, 9, 9, 9))
    );
    assert_eq!(
        region_for("titlebar", "clutter", false),
        Some(Rect::new(304, 0, 8, 43))
    );

    assert_eq!(
        region_for("POSBAR.BMP", "background", false),
        Some(Rect::new(0, 0, 248, 10))
    );
    assert_eq!(
        region_for("POSBAR.BMP", "thumb", false),
        Some(Rect::new(248, 0, 29, 10))
    );
    assert_eq!(
        region_for("POSBAR.BMP", "thumb", true),
        Some(Rect::new(278, 0, 29, 10))
    );

    let volume = region_for("VOLUME.BMP", "background", false).unwrap();
    assert_eq!((volume.w, volume.h), (68, 13));
    assert_eq!(volume, Rect::new(0, 0, 68, 13));
    let balance = region_for("BALANCE.BMP", "background", false).unwrap();
    assert_eq!(balance, Rect::new(9, 0, 38, 13));
    assert_eq!(
        region_for("BALANCE.BMP", "thumb", true),
        Some(Rect::new(0, 422, 14, 11))
    );

    assert_eq!(
        region_for("SHUFREP.BMP", "repeat", false),
        Some(Rect::new(0, 0, 28, 15))
    );
    assert_eq!(
        region_for("SHUFREP.BMP", "repeat", true),
        Some(Rect::new(0, 15, 28, 15))
    );
    assert_eq!(
        region_for("SHUFREP.BMP", "shuffle", false),
        Some(Rect::new(28, 0, 47, 15))
    );
    assert_eq!(
        region_for("SHUFREP.BMP", "eq", false),
        Some(Rect::new(0, 61, 23, 12))
    );
    assert_eq!(
        region_for("SHUFREP.BMP", "playlist", false),
        Some(Rect::new(23, 61, 23, 12))
    );

    assert_eq!(
        region_for("PLAYPAUS.BMP", "playing", false),
        Some(Rect::new(0, 0, 9, 9))
    );
    assert_eq!(
        region_for("PLAYPAUS.BMP", "paused", false),
        Some(Rect::new(9, 0, 9, 9))
    );
    assert_eq!(
        region_for("PLAYPAUS.BMP", "stopped", false),
        Some(Rect::new(18, 0, 9, 9))
    );

    assert_eq!(
        region_for("EQMAIN.BMP", "background", false),
        Some(Rect::new(0, 0, 275, 116))
    );
    assert_eq!(
        region_for("EQMAIN.BMP", "presets", false),
        Some(Rect::new(224, 164, 44, 12))
    );
    assert_eq!(
        region_for("EQMAIN.BMP", "slider_background", false),
        Some(Rect::new(13, 164, 209, 129))
    );

    assert_eq!(
        region_for("PLEDIT.BMP", "titlebar", false),
        Some(Rect::new(26, 21, 100, 20))
    );
    assert_eq!(
        region_for("PLEDIT.BMP", "add_file", true),
        Some(Rect::new(23, 149, 22, 18))
    );
    assert_eq!(
        region_for("PLEDIT.BMP", "scroll_handle", false),
        Some(Rect::new(52, 53, 8, 18))
    );
    assert_eq!(
        region_for("TEXT.BMP", "glyph", false),
        Some(Rect::new(0, 0, 5, 6))
    );

    assert_eq!(region_for("CBUTTONS.BMP", "unknown_part", false), None);
    assert_eq!(region_for("UNKNOWN.BMP", "play", false), None);
    assert!(SkinLayout::for_asset("cbuttons.bmp").is_some());
    assert!(layout_for("not-a-skin").is_none());
}

#[test]
fn all_classic_regions_fit_their_sheet_dimensions() {
    let expected_sheets = [
        ("MAIN.BMP", 275, 116),
        ("CBUTTONS.BMP", 136, 36),
        ("TITLEBAR.BMP", 344, 87),
        ("POSBAR.BMP", 307, 10),
        ("VOLUME.BMP", 68, 433),
        ("BALANCE.BMP", 68, 433),
        ("SHUFREP.BMP", 92, 85),
        ("NUMBERS.BMP", 99, 13),
        ("TEXT.BMP", 155, 18),
        ("PLAYPAUS.BMP", 48, 9),
        ("EQMAIN.BMP", 275, 315),
        ("PLEDIT.BMP", 280, 186),
    ];
    for (asset, w, h) in expected_sheets {
        let layout = layout_for(asset).unwrap_or_else(|| panic!("missing layout {asset}"));
        assert_eq!((layout.width, layout.height), (w, h), "{asset}");
        for region in layout.regions {
            assert!(
                region.normal.fits_in(w, h),
                "{asset} {} normal {:?}",
                region.part,
                region.normal
            );
            if let Some(pressed) = region.pressed {
                assert!(
                    pressed.fits_in(w, h),
                    "{asset} {} pressed {:?}",
                    region.part,
                    pressed
                );
            }
        }
    }
    for layout in skin_layout::SKIN_LAYOUTS {
        assert!(layout.width > 0 && layout.height > 0, "{}", layout.asset);
        assert!(!layout.regions.is_empty(), "{}", layout.asset);
    }
}

#[test]
fn bounded_slicing_of_rgba_and_color_images() {
    let mut rgba = RgbaImage::new(16, 10);
    for y in 0..10 {
        for x in 0..16 {
            rgba.put_pixel(x, y, Rgba([x as u8, y as u8, (x + y) as u8, 255]));
        }
    }
    let rect = Rect::new(3, 2, 5, 4);
    let cut = slice(&rgba, rect).expect("valid slice");
    assert_eq!(cut.dimensions(), (5, 4));
    assert_eq!(*cut.get_pixel(0, 0), *rgba.get_pixel(3, 2));
    assert_eq!(*cut.get_pixel(4, 3), *rgba.get_pixel(7, 5));
    assert!(slice(&rgba, Rect::new(12, 0, 5, 4)).is_none());
    assert!(slice(&rgba, Rect::new(0, 8, 4, 4)).is_none());
    assert!(slice(&rgba, Rect::new(0, 0, 0, 4)).is_none());

    let mut color = ColorImage::filled([16, 10], Color32::TRANSPARENT);
    for y in 0..10 {
        for x in 0..16 {
            color.pixels[y * 16 + x] = Color32::from_rgb(x as u8, y as u8, (x + y) as u8);
        }
    }
    let cut_color = skin_layout::slice_color(&color, rect).unwrap();
    assert_eq!(cut_color.size, [5, 4]);
    assert_eq!(pixel(&cut_color, 0, 0), pixel(&color, 3, 2));
    assert_eq!(pixel(&cut_color, 4, 3), pixel(&color, 7, 5));
    assert!(skin_layout::slice_color(&color, Rect::new(14, 0, 5, 4)).is_none());

    let layout = layout_for("NUMBERS.BMP").unwrap();
    let numbers = filled_image(99, 13, [1, 2, 3, 255]);
    let digit = layout.slice_color_sprite(&numbers, 4).unwrap();
    assert_eq!(digit.size, [9, 13]);
    assert!(layout.slice_color_sprite(&numbers, 11).is_none());
    assert_eq!(layout.sprite_rect(4), Some(Rect::new(36, 0, 9, 13)));

    let text = layout_for("TEXT.BMP").unwrap();
    assert_eq!(text.sprite_rect(0), Some(Rect::new(0, 0, 5, 6)));
    assert_eq!(text.sprite_rect(31), Some(Rect::new(0, 6, 5, 6)));
    assert_eq!(text.sprite_rect(93), None);
}

#[test]
fn composited_main_uses_main_bitmap_and_optional_regions() {
    let mut pack = SkinPack {
        palette: SkinPalette::winamp_classic(),
        bitmaps: BTreeMap::new(),
        source: PathBuf::new(),
    };
    assert!(pack.composited_main(275, 116).is_none());

    pack.bitmaps
        .insert("MAIN.BMP".into(), filled_image(275, 116, [10, 20, 30, 255]));
    let only_main = pack.composited_main(275, 116).unwrap();
    assert_eq!(only_main.size, [275, 116]);
    assert_eq!(pixel(&only_main, 270, 110), Color32::from_rgb(10, 20, 30));

    pack.bitmaps.insert(
        "CBUTTONS.BMP".into(),
        filled_image(136, 36, [200, 30, 40, 255]),
    );
    pack.bitmaps.insert(
        "POSBAR.BMP".into(),
        filled_image(307, 10, [30, 200, 40, 255]),
    );
    pack.bitmaps.insert(
        "VOLUME.BMP".into(),
        filled_image(68, 433, [30, 40, 200, 255]),
    );
    pack.bitmaps.insert(
        "BALANCE.BMP".into(),
        filled_image(68, 433, [220, 200, 20, 255]),
    );
    pack.bitmaps.insert(
        "PLAYPAUS.BMP".into(),
        filled_image(48, 9, [220, 20, 200, 255]),
    );
    pack.bitmaps.insert(
        "SHUFREP.BMP".into(),
        filled_image(92, 85, [20, 220, 200, 255]),
    );
    let composite = pack.composited_main(275, 116).unwrap();
    assert_eq!(composite.size, [275, 116]);
    // Untouched background corner from MAIN.BMP.
    assert_eq!(pixel(&composite, 272, 112), Color32::from_rgb(10, 20, 30));
    // Transport button, play-pause indicator and slider strips.
    assert_eq!(pixel(&composite, 40, 90), Color32::from_rgb(200, 30, 40));
    assert_eq!(pixel(&composite, 27, 29), Color32::from_rgb(220, 20, 200));
    assert_eq!(pixel(&composite, 116, 73), Color32::from_rgb(30, 200, 40));
    assert_eq!(pixel(&composite, 110, 60), Color32::from_rgb(30, 40, 200));
    assert_eq!(pixel(&composite, 180, 60), Color32::from_rgb(220, 200, 20));
    assert_eq!(pixel(&composite, 165, 90), Color32::from_rgb(20, 220, 200));

    let clipped = pack.composited_main(100, 50).unwrap();
    assert_eq!(clipped.size, [100, 50]);
    assert_eq!(pixel(&clipped, 99, 49), Color32::from_rgb(10, 20, 30));
    let fallback = pack.composited_main(0, 0).unwrap();
    assert_eq!(fallback.size, [275, 116]);
}

#[test]
fn composited_main_from_demo_wsz() {
    let pack = SkinPack::load(&sample_skin("soundgiraffe-demo.wsz")).unwrap();
    let main = pack.bitmap("MAIN.BMP").unwrap().clone();
    let posbar = pack.bitmap("POSBAR.BMP").unwrap().clone();
    let composite = pack
        .composited_main(275, 116)
        .expect("composited demo main");
    assert_eq!(composite.size, [275, 116]);
    // POSBAR.BMP is present in the demo skin and replaces the track region.
    assert_eq!(pixel(&composite, 16, 72), pixel(&posbar, 0, 0));
    assert_eq!(pixel(&composite, 270, 110), pixel(&main, 270, 110));
}

#[test]
fn bitmap_region_slices_named_parts_and_states() {
    let pack = SkinPack::load(&sample_skin("soundgiraffe-demo.wsz")).unwrap();
    let main_region = pack.bitmap_region("MAIN.BMP", "background", false).unwrap();
    assert_eq!(main_region.size, [275, 116]);
    assert_eq!(main_region, *pack.bitmap("MAIN.BMP").unwrap());
    let posbar = pack
        .bitmap_region("posbar.bmp", "background", false)
        .expect("posbar track");
    assert_eq!(posbar.size, [248, 10]);
    assert!(pack.bitmap_region("CBUTTONS.BMP", "play", false).is_none());
    assert!(pack.bitmap_region("POSBAR.BMP", "thumb", false).is_none());

    let mut cbuttons = RgbaImage::new(136, 36);
    for y in 0..36 {
        for x in 0..136 {
            cbuttons.put_pixel(x, y, Rgba([x as u8, y as u8, 7, 255]));
        }
    }
    let cbuttons_color = ColorImage::from_rgba_unmultiplied([136, 36], cbuttons.as_raw());
    let pack = SkinPack {
        palette: SkinPalette::winamp_classic(),
        bitmaps: BTreeMap::from([("CBUTTONS.BMP".to_string(), cbuttons_color)]),
        source: PathBuf::new(),
    };
    let normal = pack.bitmap_region("CBUTTONS.BMP", "play", false).unwrap();
    let pressed = pack.bitmap_region("CBUTTONS.BMP", "play", true).unwrap();
    assert_eq!(normal.size, [23, 18]);
    assert_eq!(pressed.size, [23, 18]);
    assert_eq!(pixel(&normal, 0, 0), Color32::from_rgb(23, 0, 7));
    assert_eq!(pixel(&pressed, 0, 0), Color32::from_rgb(23, 18, 7));
}

#[test]
fn load_xsk_xml_and_ini_into_palette() {
    let sb = Sandbox::new("parity-skins-xsk");
    let xml_path = sb.path("neon.xsk");
    std::fs::write(
        &xml_path,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<xmms-skin name="Neon XSK" author="Tester">
  <color key="NormalBGColor" value="#102030"/>
  <color key="NormalFGColor" value="#E0E0E0"/>
  <color key="SelectedBGColor" value="#33AA55"/>
  <color key="SelectedFGColor" value="#AABBCC"/>
  <color key="lcd_bg" value="#050505"/>
</xmms-skin>
"##,
    )
    .unwrap();
    let palette = load_xsk(&xml_path).unwrap();
    assert_eq!(palette.name, "Neon XSK");
    assert_eq!(palette.author, "Tester");
    assert_eq!(palette.panel, "#102030");
    assert_eq!(palette.text, "#E0E0E0");
    assert_eq!(palette.accent, "#33AA55");
    assert_eq!(palette.lcd_fg, "#AABBCC");
    assert_eq!(palette.lcd_bg, "#050505");
    assert!(palette.dark);

    let pack = SkinPack::load(&xml_path).unwrap();
    assert_eq!(pack.palette, palette);
    assert!(pack.bitmaps.is_empty());
    assert_eq!(pack.source, xml_path);

    let ini_path = sb.path("ini-skin.xsk");
    std::fs::write(
        &ini_path,
        "[xmms]\nName = Ini Skin\nAuthor = Someone\n\
         NormalBGColor: #102030\nNormalFGColor=#F0E0D0\n\
         SelectedBGColor=#00FF00\ndark=false\n",
    )
    .unwrap();
    let ini = load_xsk(&ini_path).unwrap();
    assert_eq!(ini.name, "Ini Skin");
    assert_eq!(ini.author, "Someone");
    assert_eq!(ini.panel, "#102030");
    assert_eq!(ini.text, "#F0E0D0");
    assert_eq!(ini.accent, "#00FF00");
    assert!(!ini.dark);
    assert_eq!(SkinPack::load(&ini_path).unwrap().palette, ini);

    let tag_path = sb.path("tags.xsk");
    std::fs::write(
        &tag_path,
        "<skin><name>Tag Skin</name><chrome>#112233</chrome>\
         <NormalBGColor>#010203</NormalBGColor><dark/></skin>",
    )
    .unwrap();
    let tagged = load_xsk(&tag_path).unwrap();
    assert_eq!(tagged.name, "Tag Skin");
    assert_eq!(tagged.chrome, "#112233");
    assert_eq!(tagged.panel, "#010203");
    assert!(tagged.dark);
}

#[test]
fn invalid_xsk_files_are_rejected() {
    let sb = Sandbox::new("parity-skins-xsk-invalid");
    assert!(load_xsk(&sb.path("missing.xsk")).is_err());

    let empty = sb.path("empty.xsk");
    std::fs::write(&empty, "   \n").unwrap();
    assert!(load_xsk(&empty).is_err());

    let garbage = sb.path("garbage.xsk");
    std::fs::write(&garbage, "this is not a skin file").unwrap();
    assert!(load_xsk(&garbage).is_err());

    let bad_hex = sb.path("bad-hex.xsk");
    std::fs::write(&bad_hex, "NormalBGColor=#ZZZZZZ\n").unwrap();
    assert!(load_xsk(&bad_hex).is_err());

    let malformed_xml = sb.path("malformed.xsk");
    std::fs::write(
        &malformed_xml,
        "<skin><color key=\"chrome\" value=\"#123456\"></skin>",
    )
    .unwrap();
    assert!(load_xsk(&malformed_xml).is_err());

    let no_colors = sb.path("no-colors.xsk");
    std::fs::write(&no_colors, "<skin><name>No Colours</name></skin>").unwrap();
    assert!(load_xsk(&no_colors).is_err());

    let not_utf8 = sb.path("binary.xsk");
    std::fs::write(&not_utf8, [0xff, 0xfe, 0x00, 0x01]).unwrap();
    assert!(load_xsk(&not_utf8).is_err());

    let unknown_only = sb.path("unknown.xsk");
    std::fs::write(&unknown_only, "SomeUnknownKey=value\n").unwrap();
    assert!(load_xsk(&unknown_only).is_err());
}
