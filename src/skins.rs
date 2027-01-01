//! Winamp-style skin support: load `.wsz`/`.zip` classic skin archives,
//! skin directories, or portable `.sgskin` JSON palettes shared with Android.
//!
//! Classic Winamp skins supply bitmaps (`MAIN.BMP`, `EQMAIN.BMP`,
//! `PLAYPAUS.BMP`, `POSBAR.BMP`, ...) and optional `skin.xml`/`skin.ini`
//! colour metadata. Missing bitmaps fall back to the palette visuals so any
//! skin loads gracefully on Linux, Windows and macOS.

use crate::skin_layout::{self, Rect};
use eframe::egui::{Color32, ColorImage, CornerRadius, Stroke, Theme, Visuals};
use image::GenericImageView;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkinPalette {
    pub name: String,
    pub author: String,
    pub dark: bool,
    pub chrome: String,
    pub panel: String,
    pub raised: String,
    pub lcd_bg: String,
    pub lcd_fg: String,
    pub accent: String,
    pub text: String,
    pub bevel_light: String,
    pub bevel_dark: String,
}

impl SkinPalette {
    pub fn winamp_classic() -> Self {
        Self {
            name: "Winamp Classic".into(),
            author: "SoundGiraffe".into(),
            dark: false,
            chrome: "#6E727A".into(),
            panel: "#5A5E66".into(),
            raised: "#8A8F98".into(),
            lcd_bg: "#0A120A".into(),
            lcd_fg: "#5BEB5B".into(),
            accent: "#7AD86E".into(),
            text: "#F2F2EE".into(),
            bevel_light: "#B4BAC2".into(),
            bevel_dark: "#363940".into(),
        }
    }

    pub fn winamp_midnight() -> Self {
        Self {
            name: "Winamp Midnight".into(),
            author: "SoundGiraffe".into(),
            dark: true,
            chrome: "#2E3540".into(),
            panel: "#202732".into(),
            raised: "#3A4350".into(),
            lcd_bg: "#08100B".into(),
            lcd_fg: "#62F2A2".into(),
            accent: "#6EC2FF".into(),
            text: "#E6EDF5".into(),
            bevel_light: "#626F80".into(),
            bevel_dark: "#12161D".into(),
        }
    }

    pub fn from_hex(s: &str) -> Option<Color32> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(s.get(..2)?, 16).ok()?;
        let g = u8::from_str_radix(s.get(2..4)?, 16).ok()?;
        let b = u8::from_str_radix(s.get(4..6)?, 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    }

    pub fn color(&self, field: &str) -> Color32 {
        Self::from_hex(match field {
            "chrome" => &self.chrome,
            "panel" => &self.panel,
            "raised" => &self.raised,
            "lcd_bg" => &self.lcd_bg,
            "lcd_fg" => &self.lcd_fg,
            "accent" => &self.accent,
            "text" => &self.text,
            "bevel_light" => &self.bevel_light,
            "bevel_dark" => &self.bevel_dark,
            _ => &self.chrome,
        })
        .unwrap_or(Color32::GRAY)
    }

    pub fn visuals(&self) -> Visuals {
        let mut v = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        v.panel_fill = self.color("chrome");
        v.window_fill = self.color("chrome");
        v.faint_bg_color = self.color("panel");
        v.extreme_bg_color = self.color("lcd_bg");
        v.widgets.noninteractive.bg_fill = self.color("chrome");
        v.widgets.inactive.weak_bg_fill = self.color("raised");
        v.widgets.hovered.weak_bg_fill = self.color("bevel_light");
        v.widgets.active.weak_bg_fill = self.color("accent");
        v.widgets.noninteractive.fg_stroke.color = self.color("text");
        v.widgets.inactive.fg_stroke.color = self.color("text");
        v.widgets.hovered.fg_stroke.color = self.color("text");
        v.widgets.active.fg_stroke.color = self.color("lcd_bg");
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, self.color("bevel_dark"));
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, self.color("bevel_light"));
        v.widgets.active.bg_stroke = Stroke::new(1.0, self.color("lcd_fg"));
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            w.corner_radius = CornerRadius::same(2);
        }
        v.window_corner_radius = CornerRadius::same(3);
        v.menu_corner_radius = CornerRadius::same(2);
        v
    }
}

/// A loaded skin: palette plus optional decoded Winamp bitmap elements.
#[derive(Clone, Debug)]
pub struct SkinPack {
    pub palette: SkinPalette,
    pub bitmaps: BTreeMap<String, eframe::egui::ColorImage>,
    pub source: PathBuf,
}

fn to_egui_image(img: image::RgbaImage) -> eframe::egui::ColorImage {
    let (w, h) = img.dimensions();
    eframe::egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img)
}

impl SkinPack {
    pub fn builtin(palette: SkinPalette) -> Self {
        Self {
            palette,
            bitmaps: BTreeMap::new(),
            source: PathBuf::new(),
        }
    }

    pub fn bitmap(&self, name: &str) -> Option<&eframe::egui::ColorImage> {
        let upper = name.to_ascii_uppercase();
        self.bitmaps
            .get(&upper)
            .or_else(|| self.bitmaps.get(&upper.replace(".BMP", ".PNG")))
            .or_else(|| {
                let wanted = skin_layout::canonical_asset(name);
                self.bitmaps
                    .iter()
                    .find(|(key, _)| skin_layout::canonical_asset(key) == wanted)
                    .map(|(_, image)| image)
            })
    }

    /// Slice a named region (or its pressed variant) out of an asset bitmap.
    ///
    /// `asset` accepts names with or without extension and case-insensitively
    /// (`"CBUTTONS.BMP"`, `"cbuttons"`, ...). Returns `None` when the bitmap
    /// is missing, the part is unknown, or the region does not fit the bitmap.
    pub fn bitmap_region(&self, asset: &str, part: &str, pressed: bool) -> Option<ColorImage> {
        let image = self.bitmap(asset)?;
        let rect = skin_layout::region_for(asset, part, pressed)?;
        skin_layout::slice_color(image, rect)
    }

    /// Compose the classic main window from `MAIN.BMP` plus whichever skin
    /// sheets are present, placing each at its classic Winamp 2.x coordinate.
    ///
    /// The result is a `width x height` canvas; a zero width or height falls
    /// back to the matching dimension of `MAIN.BMP`. Regions that would fall
    /// outside the canvas or the source bitmap are clipped or skipped.
    pub fn composited_main(&self, width: u32, height: u32) -> Option<ColorImage> {
        let main = self.bitmap("MAIN.BMP")?;
        if main.size[0] == 0 || main.size[1] == 0 {
            return None;
        }
        let out_w = if width == 0 {
            main.size[0] as u32
        } else {
            width
        };
        let out_h = if height == 0 {
            main.size[1] as u32
        } else {
            height
        };
        if out_w == 0 || out_h == 0 {
            return None;
        }
        let mut canvas = ColorImage::filled(
            [out_w as usize, out_h as usize],
            Color32::from_rgba_unmultiplied(0, 0, 0, 0),
        );
        blit_color(main, Rect::new(0, 0, out_w, out_h), &mut canvas);

        let mut overlay = |asset: &str, part: &str, dest: Rect| {
            if let Some(source) = self.bitmap_region(asset, part, false) {
                blit_color(&source, dest, &mut canvas);
            }
        };

        // Title bar strip and its window buttons.
        overlay("TITLEBAR.BMP", "titlebar", skin_layout::MAIN_TITLEBAR_RECT);
        overlay("TITLEBAR.BMP", "options", skin_layout::MAIN_OPTIONS_RECT);
        overlay("TITLEBAR.BMP", "minimize", skin_layout::MAIN_MINIMIZE_RECT);
        overlay("TITLEBAR.BMP", "shade", skin_layout::MAIN_SHADE_RECT);
        overlay("TITLEBAR.BMP", "close", skin_layout::MAIN_CLOSE_RECT);

        // Playback state and transport controls.
        overlay("PLAYPAUS.BMP", "playing", skin_layout::MAIN_PLAYPAUS_RECT);
        overlay("CBUTTONS.BMP", "previous", skin_layout::MAIN_PREVIOUS_RECT);
        overlay("CBUTTONS.BMP", "play", skin_layout::MAIN_PLAY_RECT);
        overlay("CBUTTONS.BMP", "pause", skin_layout::MAIN_PAUSE_RECT);
        overlay("CBUTTONS.BMP", "stop", skin_layout::MAIN_STOP_RECT);
        overlay("CBUTTONS.BMP", "next", skin_layout::MAIN_NEXT_RECT);
        overlay("CBUTTONS.BMP", "eject", skin_layout::MAIN_EJECT_RECT);

        // Shuffle/repeat and the EQ/playlist toggles.
        overlay("SHUFREP.BMP", "shuffle", skin_layout::MAIN_SHUFFLE_RECT);
        overlay("SHUFREP.BMP", "repeat", skin_layout::MAIN_REPEAT_RECT);
        overlay("SHUFREP.BMP", "eq", skin_layout::MAIN_EQ_BUTTON_RECT);
        overlay(
            "SHUFREP.BMP",
            "playlist",
            skin_layout::MAIN_PLAYLIST_BUTTON_RECT,
        );

        // Seek track, volume and balance strips.
        overlay("POSBAR.BMP", "background", skin_layout::MAIN_POSBAR_RECT);
        overlay("VOLUME.BMP", "background", skin_layout::MAIN_VOLUME_RECT);
        overlay("BALANCE.BMP", "background", skin_layout::MAIN_BALANCE_RECT);

        // Static time digits ("00:00", with the colon coming from the sheet).
        for digit_slot in skin_layout::MAIN_TIME_DIGITS {
            overlay("NUMBERS.BMP", "0", digit_slot);
        }
        if let Some(numbers) = self.bitmap("NUMBERS.BMP")
            && let Some(colon) = skin_layout::region_for("NUMBERS.BMP", "colon", false)
            && let Some(sprite) = skin_layout::slice_color(numbers, colon)
        {
            let dest = Rect::new(69, 26, 9, 13);
            blit_color(&sprite, dest, &mut canvas);
        }

        // Placeholder title text from the bitmap font when present.
        if let Some(font) = self.bitmap("TEXT.BMP")
            && let Some(layout) = skin_layout::layout_for("TEXT.BMP")
        {
            for (index, ch) in "SOUNDGIRAFFE".chars().enumerate() {
                let Some(glyph_index) = text_glyph_index(ch) else {
                    continue;
                };
                let Some(rect) = layout.sprite_rect(glyph_index) else {
                    continue;
                };
                let Some(sprite) = skin_layout::slice_color(font, rect) else {
                    continue;
                };
                let x = skin_layout::MAIN_TITLE_TEXT_RECT.x + index as u32 * 5;
                if x + 5 > out_w {
                    break;
                }
                let glyph_dest = Rect::new(x, skin_layout::MAIN_TITLE_TEXT_RECT.y, 5, 6);
                blit_color(&sprite, glyph_dest, &mut canvas);
            }
        }

        Some(canvas)
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.palette).map_err(|e| e.to_string())
    }

    /// Associated alias for [`load_xsk`].
    pub fn load_xsk(path: &Path) -> Result<SkinPalette, String> {
        load_xsk(path)
    }

    /// Load a `.sgskin`/`.json` palette file, a `.wsz`/`.zip` archive, or a
    /// directory containing skin bitmaps and `skin.xml`/`skin.ini`/`skin.json`.
    pub fn load(path: &Path) -> Result<Self, String> {
        if path.is_dir() {
            return load_dir(path, path.to_path_buf());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "json" || ext == "sgskin" {
            let palette: SkinPalette =
                serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            return Ok(Self {
                palette,
                bitmaps: BTreeMap::new(),
                source: path.to_path_buf(),
            });
        }
        if ext == "wsz" || ext == "zip" {
            return load_zip(&bytes, path.to_path_buf());
        }
        if ext == "xsk" {
            let palette = load_xsk(path)?;
            return Ok(Self {
                palette,
                bitmaps: BTreeMap::new(),
                source: path.to_path_buf(),
            });
        }
        Err(format!(
            "{}: unsupported skin (expected .wsz, .zip, .xsk, .sgskin, .json or a directory)",
            path.display()
        ))
    }
}

/// Load an XMMS `.xsk` skin palette from XML or key=value/INI text.
///
/// Palette keys (`chrome`, `panel`, `lcd_bg`, ...) and XMMS colour names
/// (`NormalBGColor`, `NormalFGColor`, `SelectedBGColor`, ...) are accepted.
/// The file must contain at least one valid colour assignment.
pub fn load_xsk(path: &Path) -> Result<SkinPalette, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8 text", path.display()))?;
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(format!("{}: empty XMMS skin", path.display()));
    }
    if text.contains('\0') {
        return Err(format!("{}: invalid NUL byte in XMMS skin", path.display()));
    }

    let mut palette = SkinPalette::winamp_classic();
    palette.name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("XMMS skin")
        .to_string();
    palette.author = "XMMS".to_string();
    let mut colors = 0usize;
    let mut explicit_dark = false;
    let mut explicit_name = false;

    if text.starts_with('<') {
        parse_xsk_xml(
            text,
            &mut palette,
            &mut colors,
            &mut explicit_dark,
            &mut explicit_name,
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;
    } else {
        parse_xsk_ini(
            text,
            &mut palette,
            &mut colors,
            &mut explicit_dark,
            &mut explicit_name,
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;
    }

    if colors == 0 {
        return Err(format!(
            "{}: no colour settings in XMMS skin",
            path.display()
        ));
    }
    if !explicit_name {
        palette.name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("XMMS skin")
            .to_string();
    }
    if !explicit_dark {
        if let Some(bg) = SkinPalette::from_hex(&palette.panel) {
            let luma = 299u32 * bg.r() as u32 + 587u32 * bg.g() as u32 + 114u32 * bg.b() as u32;
            palette.dark = luma < 128_000;
        }
    }
    Ok(palette)
}

fn xsk_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn xsk_field(key: &str) -> Option<&'static str> {
    if let Some(field) = palette_field(key) {
        return Some(field);
    }
    match xsk_key(key).as_str() {
        "normalbgcolor" | "normalbg" | "windowbgcolor" | "windowbg" | "bgcolor" | "bg" => {
            Some("panel")
        }
        "normalfgcolor" | "normalfg" | "fgcolor" | "fg" => Some("text"),
        "normalbgcoloralt" | "normalbgalt" => Some("chrome"),
        "normalfgcoloralt" | "normalfgalt" => Some("bevel_light"),
        "selectedbgcolor" | "selectedbg" | "selectionbgcolor" | "selectionbg" => Some("accent"),
        "selectedfgcolor" | "selectedfg" | "selectionfgcolor" | "selectionfg" => Some("lcd_fg"),
        "activefgcolor" | "activefg" => Some("lcd_fg"),
        "widgetbgcolor" | "widgetbg" => Some("raised"),
        "widgetfgcolor" | "widgetfg" => Some("text"),
        "lcdbgcolor" => Some("lcd_bg"),
        "lcdfgcolor" => Some("lcd_fg"),
        _ => None,
    }
}

fn normalize_xsk_color(value: &str) -> Option<String> {
    let value = value.trim().trim_matches('"').trim_matches('\'');
    let value = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    let value = value.strip_prefix('#').unwrap_or(value);
    if value.len() == 6 && value.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", value.to_ascii_uppercase()))
    } else {
        None
    }
}

fn apply_xsk_entry(
    palette: &mut SkinPalette,
    key: &str,
    value: &str,
    colors: &mut usize,
    explicit_dark: &mut bool,
    explicit_name: &mut bool,
) -> Result<bool, String> {
    let key_trimmed = key.trim();
    let value_trimmed = value.trim().trim_matches('"').trim_matches('\'');
    match xsk_key(key_trimmed).as_str() {
        "name" | "skinname" | "title" => {
            if !value_trimmed.is_empty() {
                palette.name = value_trimmed.to_string();
                *explicit_name = true;
                return Ok(true);
            }
            return Ok(false);
        }
        "author" | "skinnameauthor" => {
            if !value_trimmed.is_empty() {
                palette.author = value_trimmed.to_string();
                return Ok(true);
            }
            return Ok(false);
        }
        "dark" => {
            let dark = if value_trimmed.is_empty() {
                true
            } else {
                parse_dark_flag(value_trimmed)
                    .ok_or_else(|| format!("invalid dark value '{value_trimmed}'"))?
            };
            palette.dark = dark;
            *explicit_dark = true;
            return Ok(true);
        }
        _ => {}
    }
    let Some(field) = xsk_field(key_trimmed) else {
        return Ok(false);
    };
    let Some(hex) = normalize_xsk_color(value_trimmed) else {
        return Err(format!(
            "invalid colour '{value_trimmed}' for {key_trimmed} (expected #RRGGBB)"
        ));
    };
    if !set_palette_field(palette, field, &hex) {
        return Err(format!(
            "invalid colour '{value_trimmed}' for {key_trimmed}"
        ));
    }
    *colors += 1;
    Ok(true)
}

fn strip_xsk_comment(line: &str) -> &str {
    if let Some(idx) = line.find(" ;") {
        return &line[..idx];
    }
    if let Some(idx) = line.find(" //") {
        return &line[..idx];
    }
    line
}

fn parse_xsk_ini(
    text: &str,
    palette: &mut SkinPalette,
    colors: &mut usize,
    explicit_dark: &mut bool,
    explicit_name: &mut bool,
) -> Result<(), String> {
    let mut saw_entry = false;
    for (line_no, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with(';')
            || line.starts_with("//")
        {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') || line.len() < 3 {
                return Err(format!("line {}: malformed section header", line_no + 1));
            }
            continue;
        }
        let line = strip_xsk_comment(line).trim();
        let pair = line.split_once('=').or_else(|| line.split_once(':'));
        let Some((key, value)) = pair else {
            return Err(format!("line {}: expected key=value", line_no + 1));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(format!("line {}: missing key", line_no + 1));
        }
        let value = value.trim();
        apply_xsk_entry(palette, key, value, colors, explicit_dark, explicit_name)
            .map_err(|e| format!("line {}: {e}", line_no + 1))?;
        saw_entry = true;
    }
    if !saw_entry {
        return Err("no colour settings found".to_string());
    }
    Ok(())
}

struct XskXmlTag {
    name: String,
    attrs: Vec<(String, String)>,
    body: Option<String>,
}

fn xml_attr_value(attrs: &[(String, String)], names: &[&str]) -> Option<String> {
    for name in names {
        if let Some((_, value)) = attrs.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)) {
            if !value.trim().is_empty() {
                return Some(value.clone());
            }
        }
    }
    None
}

fn scan_xsk_xml(text: &str) -> Result<Vec<XskXmlTag>, String> {
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<(String, Vec<(String, String)>, usize)> = Vec::new();
    let mut tags: Vec<XskXmlTag> = Vec::new();
    let mut saw_element = false;

    while pos < bytes.len() {
        let Some(rel) = text[pos..].find('<') else {
            break;
        };
        let start = pos + rel;
        if text[start..].starts_with("<!--") {
            let Some(end_rel) = text[start + 4..].find("-->") else {
                return Err("unterminated XML comment".to_string());
            };
            pos = start + 4 + end_rel + 3;
            continue;
        }
        if text[start..].starts_with("<![CDATA[") {
            let Some(end_rel) = text[start + 9..].find("]]>") else {
                return Err("unterminated CDATA section".to_string());
            };
            pos = start + 9 + end_rel + 3;
            continue;
        }
        if text[start..].starts_with("<?") {
            let Some(end_rel) = text[start + 2..].find("?>") else {
                return Err("unterminated XML processing instruction".to_string());
            };
            pos = start + 2 + end_rel + 2;
            continue;
        }
        if text[start..].starts_with("<!") {
            let Some(end_rel) = text[start + 2..].find('>') else {
                return Err("unterminated XML declaration".to_string());
            };
            pos = start + 2 + end_rel + 1;
            continue;
        }

        let mut p = start + 1;
        let closing = bytes.get(p) == Some(&b'/');
        if closing {
            p += 1;
        }
        let name_start = p;
        while p < bytes.len()
            && !bytes[p].is_ascii_whitespace()
            && bytes[p] != b'>'
            && bytes[p] != b'/'
        {
            p += 1;
        }
        if p == name_start {
            return Err("empty XML tag name".to_string());
        }
        let name = text[name_start..p].to_string();
        if closing {
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            if bytes.get(p) != Some(&b'>') {
                return Err(format!("malformed closing tag </{name}>"));
            }
            let close_pos = p + 1;
            let Some((open_name, attrs, body_start)) = stack.pop() else {
                return Err(format!("unexpected closing tag </{name}>"));
            };
            if !open_name.eq_ignore_ascii_case(&name) {
                return Err(format!(
                    "mismatched closing tag </{name}> for <{open_name}>"
                ));
            }
            let body = text[body_start..start].to_string();
            tags.push(XskXmlTag {
                name: open_name,
                attrs,
                body: Some(body),
            });
            pos = close_pos;
            continue;
        }

        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            let Some(&b) = bytes.get(p) else {
                return Err(format!("unterminated XML tag <{name}>"));
            };
            if b == b'>' {
                p += 1;
                break;
            }
            if b == b'/' {
                if bytes.get(p + 1) != Some(&b'>') {
                    return Err(format!("malformed self-closing tag <{name}/>"));
                }
                self_closing = true;
                p += 2;
                break;
            }
            let attr_start = p;
            while p < bytes.len()
                && !bytes[p].is_ascii_whitespace()
                && bytes[p] != b'='
                && bytes[p] != b'>'
                && bytes[p] != b'/'
            {
                p += 1;
            }
            if p == attr_start {
                return Err(format!("malformed attribute in <{name}>"));
            }
            let attr_name = text[attr_start..p].to_string();
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            let mut attr_value = String::new();
            if bytes.get(p) == Some(&b'=') {
                p += 1;
                while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                    p += 1;
                }
                let Some(&quote) = bytes.get(p) else {
                    return Err(format!("unterminated attribute in <{name}>"));
                };
                if quote == b'"' || quote == b'\'' {
                    p += 1;
                    let value_start = p;
                    while p < bytes.len() && bytes[p] != quote {
                        if bytes[p] == b'<' {
                            return Err(format!("unescaped '<' in attribute of <{name}>"));
                        }
                        p += 1;
                    }
                    if p >= bytes.len() {
                        return Err(format!("unterminated attribute in <{name}>"));
                    }
                    attr_value = text[value_start..p].to_string();
                    p += 1;
                } else {
                    let value_start = p;
                    while p < bytes.len()
                        && !bytes[p].is_ascii_whitespace()
                        && bytes[p] != b'>'
                        && bytes[p] != b'/'
                    {
                        p += 1;
                    }
                    attr_value = text[value_start..p].to_string();
                }
            }
            attrs.push((attr_name, attr_value));
        }

        saw_element = true;
        if self_closing {
            tags.push(XskXmlTag {
                name,
                attrs,
                body: None,
            });
        } else {
            let body_start = p;
            stack.push((name, attrs, body_start));
        }
        pos = p;
    }

    if !stack.is_empty() {
        return Err(format!("unclosed XML tag <{}>", stack.last().unwrap().0));
    }
    if !saw_element {
        return Err("no XML elements found".to_string());
    }
    Ok(tags)
}

fn parse_xsk_xml(
    text: &str,
    palette: &mut SkinPalette,
    colors: &mut usize,
    explicit_dark: &mut bool,
    explicit_name: &mut bool,
) -> Result<(), String> {
    let tags = scan_xsk_xml(text)?;
    let mut saw_entry = false;
    for tag in &tags {
        let tag_key = xsk_key(&tag.name);
        if tag_key == "color" {
            if let Some(key) = xml_attr_value(&tag.attrs, &["key", "name", "id"]) {
                let value = xml_attr_value(&tag.attrs, &["value", "color", "rgb"])
                    .or_else(|| tag.body.as_deref().map(|s| s.trim().to_string()));
                if let Some(value) = value {
                    saw_entry = true;
                    apply_xsk_entry(palette, &key, &value, colors, explicit_dark, explicit_name)?;
                }
            } else if let Some(value) = tag.attrs.iter().find_map(|(name, value)| {
                let name = xsk_key(name);
                if matches!(name.as_str(), "value" | "color" | "rgb") {
                    None
                } else if xsk_field(name.as_str()).is_some() {
                    Some((name.clone(), value.clone()))
                } else {
                    None
                }
            }) {
                saw_entry = true;
                apply_xsk_entry(
                    palette,
                    &value.0,
                    &value.1,
                    colors,
                    explicit_dark,
                    explicit_name,
                )?;
            }
        } else if xsk_field(&tag.name).is_some()
            || matches!(
                xsk_key(&tag.name).as_str(),
                "name" | "skinname" | "author" | "dark"
            )
        {
            let is_dark_tag = xsk_key(&tag.name) == "dark";
            let value = xml_attr_value(&tag.attrs, &["value", "color", "rgb"])
                .or_else(|| tag.body.as_deref().map(|body| body.trim().to_string()))
                .or_else(|| is_dark_tag.then(|| "true".to_string()));
            if let Some(value) = value {
                if !value.is_empty() || is_dark_tag {
                    saw_entry = true;
                    apply_xsk_entry(
                        palette,
                        &tag.name,
                        &value,
                        colors,
                        explicit_dark,
                        explicit_name,
                    )?;
                }
            }
        }
        for (attr_name, attr_value) in &tag.attrs {
            let attr_key = xsk_key(attr_name);
            if matches!(attr_key.as_str(), "key" | "value" | "color" | "rgb" | "id") {
                continue;
            }
            if xsk_field(attr_name).is_some()
                || matches!(attr_key.as_str(), "name" | "author" | "dark" | "skinname")
            {
                if attr_key == "name" && tag_key == "color" {
                    continue;
                }
                if attr_value.trim().is_empty() && attr_key != "dark" {
                    continue;
                }
                saw_entry = true;
                apply_xsk_entry(
                    palette,
                    attr_name,
                    attr_value,
                    colors,
                    explicit_dark,
                    explicit_name,
                )?;
            }
        }
    }
    if !saw_entry {
        return Err("no colour settings found".to_string());
    }
    Ok(())
}

fn text_glyph_index(ch: char) -> Option<usize> {
    let lower = ch.to_ascii_lowercase();
    if lower.is_ascii_lowercase() {
        return Some((lower as u8 - b'a') as usize);
    }
    match ch {
        ' ' => Some(30),
        '0'..='9' => Some(31 + (ch as u8 - b'0') as usize),
        ':' => Some(31 + 12),
        '.' => Some(31 + 11),
        '-' => Some(31 + 15),
        '_' => Some(31 + 18),
        '?' => Some(62 + 3),
        _ => None,
    }
}

fn blit_color(src: &ColorImage, dest: Rect, dst: &mut ColorImage) {
    if dest.is_empty() || src.size[0] == 0 || src.size[1] == 0 {
        return;
    }
    let dst_w = dst.size[0];
    let dst_h = dst.size[1];
    let src_w = src.size[0];
    let src_h = src.size[1];
    let copy_w = (src_w as u32)
        .min(dest.w)
        .min((dst_w as u32).saturating_sub(dest.x));
    let copy_h = (src_h as u32)
        .min(dest.h)
        .min((dst_h as u32).saturating_sub(dest.y));
    for dy in 0..copy_h {
        for dx in 0..copy_w {
            let sx = dx as usize;
            let sy = dy as usize;
            let Some(mut px) = src.pixels.get(sy * src_w + sx).copied() else {
                continue;
            };
            let sx_index = (dest.x + dx) as usize;
            let sy_index = (dest.y + dy) as usize;
            let Some(dst_pixel) = dst.pixels.get(sy_index * dst_w + sx_index).copied() else {
                continue;
            };
            let alpha = px.a() as u32;
            if alpha == 0 {
                continue;
            }
            if alpha != 255 {
                let da = dst_pixel.a() as u32;
                let out_a = alpha + da * (255 - alpha) / 255;
                if out_a > 0 {
                    let inv = da * (255 - alpha) / 255;
                    let r = (px.r() as u32 * alpha + dst_pixel.r() as u32 * inv) / out_a;
                    let g = (px.g() as u32 * alpha + dst_pixel.g() as u32 * inv) / out_a;
                    let b = (px.b() as u32 * alpha + dst_pixel.b() as u32 * inv) / out_a;
                    px = Color32::from_rgba_unmultiplied(r as u8, g as u8, b as u8, out_a as u8);
                } else {
                    continue;
                }
            }
            if let Some(slot) = dst.pixels.get_mut(sy_index * dst_w + sx_index) {
                *slot = px;
            }
        }
    }
}

fn load_zip(bytes: &[u8], source: PathBuf) -> Result<SkinPack, String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| e.to_string())?;
    let mut palette = SkinPalette::winamp_classic();
    let mut bitmaps = BTreeMap::new();
    let mut embedded_palettes: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry
            .name()
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if name.is_empty() {
            continue;
        }
        if name == "SKIN.XML" || name == "SKIN.INI" {
            let mut text = String::new();
            entry
                .take(256 * 1024)
                .read_to_string(&mut text)
                .unwrap_or_default();
            parse_skin_metadata(&text, &mut palette);
        } else if name.ends_with(".SGSKIN") || name.ends_with(".JSON") {
            let mut text = String::new();
            if entry.take(64 * 1024).read_to_string(&mut text).is_ok() {
                embedded_palettes.push(text);
            }
        } else if name.ends_with(".BMP") || name.ends_with(".PNG") {
            let mut data = Vec::new();
            if entry.read_to_end(&mut data).is_ok()
                && let Ok(img) = image::load_from_memory(&data)
            {
                let (w, h) = img.dimensions();
                if w <= 4096 && h <= 4096 {
                    bitmaps.insert(name.clone(), to_egui_image(img.to_rgba8()));
                }
            }
        }
    }
    for text in &embedded_palettes {
        apply_palette_overrides(text, &mut palette);
    }
    if bitmaps.is_empty() && palette.name == "Winamp Classic" {
        palette.name = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom skin")
            .to_string();
    }
    Ok(SkinPack {
        palette,
        bitmaps,
        source,
    })
}

fn load_dir(dir: &Path, source: PathBuf) -> Result<SkinPack, String> {
    let mut palette = SkinPalette::winamp_classic();
    let mut bitmaps = BTreeMap::new();
    let mut embedded_palettes: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_uppercase();
        if name == "SKIN.XML" || name == "SKIN.INI" {
            if let Ok(text) = std::fs::read_to_string(&path) {
                parse_skin_metadata(&text, &mut palette);
            }
        } else if name.ends_with(".JSON") || name.ends_with(".SGSKIN") {
            if let Ok(text) = std::fs::read_to_string(&path) {
                embedded_palettes.push(text);
            }
        } else if name.ends_with(".BMP") || name.ends_with(".PNG") {
            if let Ok(img) = image::open(&path) {
                let (w, h) = img.dimensions();
                if w <= 4096 && h <= 4096 {
                    bitmaps.insert(name.clone(), to_egui_image(img.to_rgba8()));
                }
            }
        }
    }
    for text in &embedded_palettes {
        apply_palette_overrides(text, &mut palette);
    }
    Ok(SkinPack {
        palette,
        bitmaps,
        source,
    })
}

/// Parse colour declarations and metadata from `skin.xml` (`<color key="..."
/// value="#RRGGBB"/>`, `<skininfo dark="true">`, `<dark>`) and legacy
/// `skin.ini` (`[Winamp]` colour keys).
fn parse_skin_metadata(text: &str, palette: &mut SkinPalette) {
    parse_xml_metadata(text, palette);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('<')
            || line.starts_with('#')
            || line.starts_with(';')
            || line.starts_with('[')
        {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim().trim_matches('"').trim_matches('\'');
        if key.eq_ignore_ascii_case("name") && !value.is_empty() {
            palette.name = value.to_string();
        } else if key.eq_ignore_ascii_case("author") && !value.is_empty() {
            palette.author = value.to_string();
        } else if key.eq_ignore_ascii_case("dark") {
            if let Some(dark) = parse_dark_flag(value) {
                palette.dark = dark;
            }
        } else if let Some(field) = palette_field(key) {
            set_palette_field(palette, field, value);
        }
    }
}

fn parse_xml_metadata(text: &str, palette: &mut SkinPalette) {
    let lower = text.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find('<') {
        let start = pos + rel;
        if lower[start..].starts_with("<!--") {
            let Some(end) = lower[start..].find("-->") else {
                break;
            };
            pos = start + end + 3;
            continue;
        }
        let Some(end) = lower[start..].find('>') else {
            break;
        };
        let tag_end = start + end;
        let open = &text[start..=tag_end];
        let open_lower = &lower[start..=tag_end];
        pos = tag_end + 1;
        let name_start = start + 1;
        let mut name_end = name_start;
        while name_end < tag_end
            && !open_lower.as_bytes()[name_end - start].is_ascii_whitespace()
            && open_lower.as_bytes()[name_end - start] != b'/'
        {
            name_end += 1;
        }
        let tag = &lower[name_start..name_end];
        if tag.is_empty() || tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(dark) = xml_attr(open, &["dark"]).and_then(|v| parse_dark_flag(&v)) {
            palette.dark = dark;
        }
        let self_closing = open_lower[..open_lower.len() - 1].trim_end().ends_with('/');
        let body = if self_closing {
            ""
        } else {
            let close = format!("</{tag}>");
            let body_end = lower[pos..]
                .find(&close)
                .map(|p| pos + p)
                .unwrap_or(text.len());
            &text[pos..body_end]
        };
        match tag {
            "name" => {
                let value = body.trim().trim_matches('"');
                if !value.is_empty() {
                    palette.name = value.to_string();
                }
            }
            "author" => {
                let value = body.trim().trim_matches('"');
                if !value.is_empty() {
                    palette.author = value.to_string();
                }
            }
            "dark" => {
                let flag = xml_attr(open, &["value", "enabled", "flag"]).or_else(|| {
                    let body = body.trim();
                    if body.is_empty() {
                        None
                    } else {
                        Some(body.to_string())
                    }
                });
                if let Some(flag) = flag {
                    if let Some(dark) = parse_dark_flag(&flag) {
                        palette.dark = dark;
                    }
                } else {
                    palette.dark = true;
                }
            }
            "color" => {
                let key = xml_attr(open, &["key", "name", "id"]);
                let value = xml_attr(open, &["value", "color", "rgb"]);
                if let Some(key) = key
                    && let Some(field) = palette_field(&key)
                {
                    let hex = value
                        .or_else(|| first_hex(body))
                        .or_else(|| first_hex(open));
                    if let Some(hex) = hex {
                        set_palette_field(palette, field, &hex);
                    }
                } else if let Some(field) = first_child_field(body) {
                    let hex = value.or_else(|| first_hex(body));
                    if let Some(hex) = hex {
                        set_palette_field(palette, field, &hex);
                    }
                }
            }
            _ => {
                let field = match tag {
                    "text" | "foreground" => Some("lcd_fg"),
                    _ => palette_field(tag),
                };
                if let Some(field) = field {
                    let hex = xml_attr(open, &["value", "color", "rgb"])
                        .or_else(|| first_hex(body))
                        .or_else(|| first_hex(open));
                    if let Some(hex) = hex {
                        set_palette_field(palette, field, &hex);
                    }
                }
            }
        }
    }
}

fn apply_palette_overrides(text: &str, palette: &mut SkinPalette) {
    let Ok(serde_json::Value::Object(fields)) = serde_json::from_str::<serde_json::Value>(text)
    else {
        return;
    };
    for (key, value) in fields {
        match key.to_ascii_lowercase().as_str() {
            "name" => {
                if let Some(s) = value.as_str() {
                    palette.name = s.to_string();
                }
            }
            "author" => {
                if let Some(s) = value.as_str() {
                    palette.author = s.to_string();
                }
            }
            "dark" => {
                if let Some(dark) = value.as_bool() {
                    palette.dark = dark;
                }
            }
            _ => {
                if let Some(hex) = value.as_str()
                    && let Some(field) = palette_field(&key)
                {
                    set_palette_field(palette, field, hex);
                }
            }
        }
    }
}

fn xml_attr(tag: &str, names: &[&str]) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for name in names {
        let mut search = 0;
        while let Some(rel) = lower[search..].find(name) {
            let idx = search + rel;
            let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
            if before_ok && bytes.get(idx + name.len()) == Some(&b'=') {
                let mut p = idx + name.len() + 1;
                while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                    p += 1;
                }
                let quote = match bytes.get(p) {
                    Some(b'"') => Some(b'"'),
                    Some(b'\'') => Some(b'\''),
                    _ => None,
                };
                if quote.is_some() {
                    p += 1;
                }
                let start = p;
                while p < bytes.len() {
                    let b = bytes[p];
                    if let Some(q) = quote {
                        if b == q {
                            break;
                        }
                    } else if b.is_ascii_whitespace() || b == b'>' || b == b'/' {
                        break;
                    }
                    p += 1;
                }
                let value = tag[start..p].trim().trim_matches('"').trim_matches('\'');
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
            search = idx + name.len();
        }
    }
    None
}

fn parse_dark_flag(value: &str) -> Option<bool> {
    match value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_ascii_lowercase()
        .as_str()
    {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn palette_field(key: &str) -> Option<&'static str> {
    let normalized: String = key
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match normalized.as_str() {
        "chrome" => Some("chrome"),
        "panel" => Some("panel"),
        "raised" => Some("raised"),
        "lcd" | "lcdbg" | "lcdbackground" | "display" | "background" => Some("lcd_bg"),
        "lcdfg" | "lcdforeground" | "foreground" => Some("lcd_fg"),
        "accent" => Some("accent"),
        "text" => Some("text"),
        "bevellight" => Some("bevel_light"),
        "beveldark" => Some("bevel_dark"),
        _ => None,
    }
}

fn set_palette_field(palette: &mut SkinPalette, field: &str, hex: &str) -> bool {
    let hex = hex.trim().trim_matches('"').trim_matches('\'');
    let hex = if hex.starts_with('#') {
        hex.to_string()
    } else {
        format!("#{hex}")
    };
    if SkinPalette::from_hex(&hex).is_none() {
        return false;
    }
    match field {
        "chrome" => palette.chrome = hex,
        "panel" => palette.panel = hex,
        "raised" => palette.raised = hex,
        "lcd_bg" => palette.lcd_bg = hex,
        "lcd_fg" => palette.lcd_fg = hex,
        "accent" => palette.accent = hex,
        "text" => palette.text = hex,
        "bevel_light" => palette.bevel_light = hex,
        "bevel_dark" => palette.bevel_dark = hex,
        _ => return false,
    }
    true
}

fn first_hex(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    for i in 0..bytes.len().saturating_sub(6) {
        if bytes[i] == b'#' {
            let candidate = &line[i..i + 7];
            if SkinPalette::from_hex(candidate).is_some() {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

fn first_child_field(body: &str) -> Option<&'static str> {
    let lower = body.to_ascii_lowercase();
    let start = lower.find('<')? + 1;
    let rest = &lower[start..];
    let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')?;
    palette_field(&rest[..end])
}

/// Skins installed in `<config_dir>/skins` plus the built-in presets.
pub fn available_skins() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = crate::theme::Skin::ALL
        .iter()
        .map(|skin| (skin.label().to_string(), PathBuf::new()))
        .collect();
    let dir = crate::paths::config_dir().join("skins");
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if path.is_dir() || matches!(ext.as_str(), "wsz" | "zip" | "xsk" | "sgskin" | "json") {
                let label = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("skin")
                    .to_string();
                out.push((label, path));
            }
        }
    }
    out
}

/// Copy a skin file into `<config_dir>/skins` and load it.
pub fn install_skin(path: &Path) -> Result<SkinPack, String> {
    let pack = SkinPack::load(path)?;
    let dir = crate::paths::config_dir().join("skins");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if path.is_file() {
        let dest = dir.join(path.file_name().ok_or("skin has no file name")?);
        if path != dest {
            std::fs::copy(path, &dest).map_err(|e| e.to_string())?;
        }
        Ok(SkinPack {
            source: dest,
            ..pack
        })
    } else {
        Ok(pack)
    }
}

/// Load an installed skin from `<config_dir>/skins` by its file stem or
/// directory name (`<name>.wsz/.zip/.sgskin/.json` or `<name>/`).
pub fn installed_skin_by_name(name: &str) -> Option<SkinPack> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return None;
    }
    let dir = crate::paths::config_dir().join("skins");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    for path in paths {
        let matches = if path.is_dir() {
            path.file_name().and_then(|s| s.to_str()) == Some(name)
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            matches!(ext.as_str(), "wsz" | "zip" | "xsk" | "sgskin" | "json")
                && path.file_stem().and_then(|s| s.to_str()) == Some(name)
        };
        if matches && let Ok(pack) = SkinPack::load(&path) {
            return Some(pack);
        }
    }
    None
}

pub fn builtin_pack(name: &str) -> SkinPack {
    match name {
        "winamp-midnight" => SkinPack::builtin(SkinPalette::winamp_midnight()),
        _ => SkinPack::builtin(SkinPalette::winamp_classic()),
    }
}

pub fn visuals_for_pack(pack: &SkinPack) -> Visuals {
    pack.palette.visuals()
}

pub fn palette_visuals(pack: &SkinPack) -> Visuals {
    visuals_for_pack(pack)
}

pub fn theme_from_dark(dark: bool) -> Theme {
    if dark { Theme::Dark } else { Theme::Light }
}
