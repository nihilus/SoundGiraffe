//! Classic Winamp 2.x skin coordinates and bitmap layout specification.
//!
//! The tables below describe the classic base skin's bitmap sheets and the
//! named sprite regions inside them. All coordinates are in pixels with the
//! origin at the top-left of each sheet. Slicing helpers are bounds-checked
//! and return `None` when a region does not fit inside the supplied bitmap.

use eframe::egui::{Color32, ColorImage};
use image::RgbaImage;

/// Classic main window size in pixels.
pub const MAIN_WIDTH: u32 = 275;
pub const MAIN_HEIGHT: u32 = 116;
/// Classic equalizer window size in pixels (the visible window).
pub const EQ_WIDTH: u32 = 275;
pub const EQ_HEIGHT: u32 = 116;
/// Classic playlist window size in pixels.
pub const PLAYLIST_WIDTH: u32 = 280;
pub const PLAYLIST_HEIGHT: u32 = 186;

/// Classic base-sheet dimensions used for bounds checks and tests.
pub const MAIN_SHEET_SIZE: (u32, u32) = (275, 116);
pub const EQMAIN_SHEET_SIZE: (u32, u32) = (275, 315);
pub const PLEDIT_SHEET_SIZE: (u32, u32) = (280, 186);
pub const PLAYPAUS_SHEET_SIZE: (u32, u32) = (48, 9);
pub const POSBAR_SHEET_SIZE: (u32, u32) = (307, 10);
pub const CBUTTONS_SHEET_SIZE: (u32, u32) = (136, 36);
pub const NUMBERS_SHEET_SIZE: (u32, u32) = (99, 13);
pub const NUMS_EX_SHEET_SIZE: (u32, u32) = (108, 13);
pub const TEXT_SHEET_SIZE: (u32, u32) = (155, 18);
pub const TITLEBAR_SHEET_SIZE: (u32, u32) = (344, 87);
pub const SHUFREP_SHEET_SIZE: (u32, u32) = (92, 85);
pub const VOLUME_SHEET_SIZE: (u32, u32) = (68, 433);
pub const BALANCE_SHEET_SIZE: (u32, u32) = (68, 433);
pub const MONOSTER_SHEET_SIZE: (u32, u32) = (58, 24);

/// Destination rectangles in the main window (275 x 116).
pub const MAIN_WINDOW_RECT: Rect = Rect::new(0, 0, MAIN_WIDTH, MAIN_HEIGHT);
pub const MAIN_TITLEBAR_RECT: Rect = Rect::new(0, 0, 275, 14);
pub const MAIN_OPTIONS_RECT: Rect = Rect::new(6, 3, 9, 9);
pub const MAIN_MINIMIZE_RECT: Rect = Rect::new(244, 3, 9, 9);
pub const MAIN_SHADE_RECT: Rect = Rect::new(254, 3, 9, 9);
pub const MAIN_CLOSE_RECT: Rect = Rect::new(264, 3, 9, 9);
pub const MAIN_CLUTTER_RECT: Rect = Rect::new(10, 22, 8, 43);
pub const MAIN_PLAYPAUS_RECT: Rect = Rect::new(26, 28, 9, 9);
pub const MAIN_WORK_RECT: Rect = Rect::new(24, 28, 3, 9);
pub const MAIN_TIME_RECT: Rect = Rect::new(39, 26, 59, 13);
/// The four digit cells of the main time display (minutes, seconds).
pub const MAIN_TIME_DIGITS: [Rect; 4] = [
    Rect::new(48, 26, 9, 13),
    Rect::new(60, 26, 9, 13),
    Rect::new(78, 26, 9, 13),
    Rect::new(90, 26, 9, 13),
];
pub const MAIN_TITLE_TEXT_RECT: Rect = Rect::new(111, 24, 154, 6);
pub const MAIN_BITRATE_RECT: Rect = Rect::new(111, 43, 15, 6);
pub const MAIN_SAMPLERATE_RECT: Rect = Rect::new(156, 43, 10, 6);
pub const MAIN_VISUALIZER_RECT: Rect = Rect::new(24, 43, 76, 16);
pub const MAIN_MONOSTER_RECT: Rect = Rect::new(212, 41, 57, 12);
pub const MAIN_VOLUME_RECT: Rect = Rect::new(107, 57, 68, 13);
pub const MAIN_BALANCE_RECT: Rect = Rect::new(177, 57, 38, 13);
pub const MAIN_EQ_BUTTON_RECT: Rect = Rect::new(219, 58, 23, 12);
pub const MAIN_PLAYLIST_BUTTON_RECT: Rect = Rect::new(242, 58, 23, 12);
pub const MAIN_POSBAR_RECT: Rect = Rect::new(16, 72, 248, 10);
pub const MAIN_PREVIOUS_RECT: Rect = Rect::new(16, 88, 23, 18);
pub const MAIN_PLAY_RECT: Rect = Rect::new(39, 88, 23, 18);
pub const MAIN_PAUSE_RECT: Rect = Rect::new(62, 88, 23, 18);
pub const MAIN_STOP_RECT: Rect = Rect::new(85, 88, 23, 18);
pub const MAIN_NEXT_RECT: Rect = Rect::new(108, 88, 22, 18);
pub const MAIN_EJECT_RECT: Rect = Rect::new(136, 89, 22, 16);
pub const MAIN_SHUFFLE_RECT: Rect = Rect::new(164, 89, 47, 15);
pub const MAIN_REPEAT_RECT: Rect = Rect::new(210, 89, 28, 15);

/// Destination window rectangles for the equalizer and playlist windows.
pub const EQ_WINDOW_RECT: Rect = Rect::new(0, 0, EQ_WIDTH, EQ_HEIGHT);
pub const EQ_TITLEBAR_RECT: Rect = Rect::new(0, 0, 275, 14);
pub const PLAYLIST_WINDOW_RECT: Rect = Rect::new(0, 0, PLAYLIST_WIDTH, PLAYLIST_HEIGHT);
pub const PLAYLIST_TITLEBAR_RECT: Rect = Rect::new(0, 0, 280, 20);

/// A pixel rectangle `(x, y, w, h)` within a skin bitmap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> u32 {
        self.x.saturating_add(self.w)
    }

    pub const fn bottom(self) -> u32 {
        self.y.saturating_add(self.h)
    }

    /// True when the rectangle is non-empty and lies completely inside
    /// `width x height`.
    pub const fn fits_in(self, width: u32, height: u32) -> bool {
        self.w > 0 && self.h > 0 && self.right() <= width && self.bottom() <= height
    }

    pub const fn is_empty(self) -> bool {
        self.w == 0 || self.h == 0
    }
}

/// One named region of a skin sheet. `pressed` is the alternate state used
/// when the caller asks for `pressed = true`; when absent the normal rect is
/// returned for both states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionDef {
    pub part: &'static str,
    pub normal: Rect,
    pub pressed: Option<Rect>,
}

const fn r(part: &'static str, x: u32, y: u32, w: u32, h: u32) -> RegionDef {
    RegionDef {
        part,
        normal: Rect::new(x, y, w, h),
        pressed: None,
    }
}

#[allow(clippy::too_many_arguments)]
const fn rp(
    part: &'static str,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    px: u32,
    py: u32,
    pw: u32,
    ph: u32,
) -> RegionDef {
    RegionDef {
        part,
        normal: Rect::new(x, y, w, h),
        pressed: Some(Rect::new(px, py, pw, ph)),
    }
}

/// A sheet's layout table: asset name, classic dimensions, and named regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkinLayout {
    pub asset: &'static str,
    pub width: u32,
    pub height: u32,
    pub regions: &'static [RegionDef],
}

impl SkinLayout {
    pub const fn new(
        asset: &'static str,
        width: u32,
        height: u32,
        regions: &'static [RegionDef],
    ) -> Self {
        Self {
            asset,
            width,
            height,
            regions,
        }
    }

    /// Find this layout by asset name (case-insensitive, optional extension).
    pub fn for_asset(asset: &str) -> Option<&'static SkinLayout> {
        layout_for(asset)
    }

    /// Look up a named region, optionally selecting its pressed state.
    pub fn region(&self, part: &str, pressed: bool) -> Option<Rect> {
        let key = normalize_token(&canonical_part(self.asset, part));
        for region in self.regions {
            if normalize_token(region.part) == key {
                if pressed {
                    return Some(region.pressed.unwrap_or(region.normal));
                }
                return Some(region.normal);
            }
        }
        None
    }

    /// Alias for [`SkinLayout::region`].
    pub fn region_for(&self, part: &str, pressed: bool) -> Option<Rect> {
        self.region(part, pressed)
    }

    /// Rect for an asset's sequential sprite index (row-major for sheets such
    /// as `NUMBERS.BMP` and `TEXT.BMP`, or the documented state order for
    /// `CBUTTONS.BMP`, `SHUFREP.BMP` and `PLAYPAUS.BMP`).
    pub fn sprite_rect(&self, index: usize) -> Option<Rect> {
        match self.asset {
            "CBUTTONS" => {
                let sprites = [
                    Rect::new(0, 0, 23, 18),
                    Rect::new(0, 18, 23, 18),
                    Rect::new(23, 0, 23, 18),
                    Rect::new(23, 18, 23, 18),
                    Rect::new(46, 0, 23, 18),
                    Rect::new(46, 18, 23, 18),
                    Rect::new(69, 0, 23, 18),
                    Rect::new(69, 18, 23, 18),
                    Rect::new(92, 0, 23, 18),
                    Rect::new(92, 18, 23, 18),
                    Rect::new(114, 0, 22, 16),
                    Rect::new(114, 16, 22, 16),
                ];
                sprites.get(index).copied()
            }
            "PLAYPAUS" => {
                let sprites = [
                    Rect::new(0, 0, 9, 9),
                    Rect::new(9, 0, 9, 9),
                    Rect::new(18, 0, 9, 9),
                    Rect::new(36, 0, 9, 9),
                    Rect::new(39, 0, 9, 9),
                ];
                sprites.get(index).copied()
            }
            "NUMBERS" => {
                if index < 11 {
                    Some(Rect::new(index as u32 * 9, 0, 9, 13))
                } else {
                    None
                }
            }
            "NUMS_EX" => match index {
                0..=9 => Some(Rect::new(index as u32 * 9, 0, 9, 13)),
                10 => Some(Rect::new(90, 0, 9, 13)),
                11 => Some(Rect::new(99, 0, 9, 13)),
                _ => None,
            },
            "TEXT" => {
                const COLS: usize = 31;
                if index < COLS * 3 {
                    Some(Rect::new(
                        (index % COLS) as u32 * 5,
                        (index / COLS) as u32 * 6,
                        5,
                        6,
                    ))
                } else {
                    None
                }
            }
            "VOLUME" => match index {
                0..=27 => Some(Rect::new(0, index as u32 * 15, 68, 13)),
                28 => Some(Rect::new(15, 422, 14, 11)),
                29 => Some(Rect::new(0, 422, 14, 11)),
                _ => None,
            },
            "BALANCE" => match index {
                0..=27 => Some(Rect::new(9, index as u32 * 15, 38, 13)),
                28 => Some(Rect::new(15, 422, 14, 11)),
                29 => Some(Rect::new(0, 422, 14, 11)),
                _ => None,
            },
            "POSBAR" => {
                let sprites = [
                    Rect::new(0, 0, 248, 10),
                    Rect::new(248, 0, 29, 10),
                    Rect::new(278, 0, 29, 10),
                ];
                sprites.get(index).copied()
            }
            "SHUFREP" => {
                let sprites = [
                    Rect::new(0, 0, 28, 15),
                    Rect::new(0, 15, 28, 15),
                    Rect::new(0, 30, 28, 15),
                    Rect::new(0, 45, 28, 15),
                    Rect::new(28, 0, 47, 15),
                    Rect::new(28, 15, 47, 15),
                    Rect::new(28, 30, 47, 15),
                    Rect::new(28, 45, 47, 15),
                    Rect::new(0, 61, 23, 12),
                    Rect::new(46, 61, 23, 12),
                    Rect::new(0, 73, 23, 12),
                    Rect::new(46, 73, 23, 12),
                    Rect::new(23, 61, 23, 12),
                    Rect::new(69, 61, 23, 12),
                    Rect::new(23, 73, 23, 12),
                    Rect::new(69, 73, 23, 12),
                ];
                sprites.get(index).copied()
            }
            "TITLEBAR" => {
                let sprites = [
                    Rect::new(27, 0, 275, 14),
                    Rect::new(27, 15, 275, 14),
                    Rect::new(0, 0, 9, 9),
                    Rect::new(0, 9, 9, 9),
                    Rect::new(9, 0, 9, 9),
                    Rect::new(9, 9, 9, 9),
                    Rect::new(18, 0, 9, 9),
                    Rect::new(18, 9, 9, 9),
                    Rect::new(0, 18, 9, 9),
                    Rect::new(9, 18, 9, 9),
                ];
                sprites.get(index).copied()
            }
            _ => self.regions.get(index).map(|region| region.normal),
        }
    }

    /// Bounds-checked slice of an `image::RgbaImage` for a named region.
    pub fn slice_rgba(&self, image: &RgbaImage, part: &str, pressed: bool) -> Option<RgbaImage> {
        let rect = self.region(part, pressed)?;
        slice(image, rect)
    }

    /// Aliases for the region slicing helpers.
    pub fn slice(&self, image: &RgbaImage, part: &str, pressed: bool) -> Option<RgbaImage> {
        self.slice_rgba(image, part, pressed)
    }

    pub fn slice_region(&self, image: &RgbaImage, part: &str, pressed: bool) -> Option<RgbaImage> {
        self.slice_rgba(image, part, pressed)
    }

    pub fn slice_rgba_region(
        &self,
        image: &RgbaImage,
        part: &str,
        pressed: bool,
    ) -> Option<RgbaImage> {
        self.slice_rgba(image, part, pressed)
    }

    pub fn slice_color_region(
        &self,
        image: &ColorImage,
        part: &str,
        pressed: bool,
    ) -> Option<ColorImage> {
        self.slice_color(image, part, pressed)
    }

    /// Bounds-checked slice of an `egui::ColorImage` for a named region.
    pub fn slice_color(&self, image: &ColorImage, part: &str, pressed: bool) -> Option<ColorImage> {
        let rect = self.region(part, pressed)?;
        slice_color(image, rect)
    }

    pub fn slice_color_image(
        &self,
        image: &ColorImage,
        part: &str,
        pressed: bool,
    ) -> Option<ColorImage> {
        self.slice_color(image, part, pressed)
    }

    pub fn slice_rgba_rect(&self, image: &RgbaImage, rect: Rect) -> Option<RgbaImage> {
        slice(image, rect)
    }

    pub fn slice_color_rect(&self, image: &ColorImage, rect: Rect) -> Option<ColorImage> {
        slice_color(image, rect)
    }

    /// Bounds-checked slice of an `image::RgbaImage` by sprite index.
    pub fn slice_rgba_sprite(&self, image: &RgbaImage, index: usize) -> Option<RgbaImage> {
        let rect = self.sprite_rect(index)?;
        slice(image, rect)
    }

    /// Bounds-checked slice of an `egui::ColorImage` by sprite index.
    pub fn slice_color_sprite(&self, image: &ColorImage, index: usize) -> Option<ColorImage> {
        let rect = self.sprite_rect(index)?;
        slice_color(image, rect)
    }
}

// --- Classic sheet region tables -------------------------------------------

const MAIN_REGIONS: &[RegionDef] = &[
    r("background", 0, 0, 275, 116),
    r("titlebar", 0, 0, 275, 14),
];

const CBUTTONS_REGIONS: &[RegionDef] = &[
    rp("previous", 0, 0, 23, 18, 0, 18, 23, 18),
    rp("play", 23, 0, 23, 18, 23, 18, 23, 18),
    rp("pause", 46, 0, 23, 18, 46, 18, 23, 18),
    rp("stop", 69, 0, 23, 18, 69, 18, 23, 18),
    rp("next", 92, 0, 23, 18, 92, 18, 23, 18),
    rp("eject", 114, 0, 22, 16, 114, 16, 22, 16),
];

const TITLEBAR_REGIONS: &[RegionDef] = &[
    rp("titlebar", 27, 0, 275, 14, 27, 15, 275, 14),
    r("titlebar_inactive", 27, 15, 275, 14),
    r("titlebar_easter", 27, 57, 275, 14),
    r("titlebar_easter_inactive", 27, 72, 275, 14),
    rp("options", 0, 0, 9, 9, 0, 9, 9, 9),
    rp("minimize", 9, 0, 9, 9, 9, 9, 9, 9),
    rp("close", 18, 0, 9, 9, 18, 9, 9, 9),
    rp("shade", 0, 18, 9, 9, 9, 18, 9, 9),
    rp("shade_selected", 0, 27, 9, 9, 9, 27, 9, 9),
    r("clutter", 304, 0, 8, 43),
    r("clutter_disabled", 312, 0, 8, 43),
    r("clutter_o", 304, 47, 8, 8),
    r("clutter_a", 312, 55, 8, 7),
    r("clutter_i", 320, 62, 8, 7),
    r("clutter_d", 328, 69, 8, 8),
    r("clutter_v", 336, 77, 8, 7),
    r("shade_background", 27, 42, 275, 14),
    r("shade_background_selected", 27, 29, 275, 14),
    r("shade_position", 0, 36, 17, 7),
    r("shade_position_thumb", 20, 36, 3, 7),
    r("shade_position_thumb_left", 17, 36, 3, 7),
    r("shade_position_thumb_right", 23, 36, 3, 7),
];

const POSBAR_REGIONS: &[RegionDef] = &[
    r("background", 0, 0, 248, 10),
    rp("thumb", 248, 0, 29, 10, 278, 0, 29, 10),
];

const VOLUME_REGIONS: &[RegionDef] = &[
    r("background", 0, 0, 68, 13),
    r("sheet", 0, 0, 68, 420),
    rp("thumb", 15, 422, 14, 11, 0, 422, 14, 11),
];

const BALANCE_REGIONS: &[RegionDef] = &[
    r("background", 9, 0, 38, 13),
    r("sheet", 9, 0, 38, 420),
    rp("thumb", 15, 422, 14, 11, 0, 422, 14, 11),
];

const SHUFREP_REGIONS: &[RegionDef] = &[
    rp("repeat", 0, 0, 28, 15, 0, 15, 28, 15),
    rp("repeat_selected", 0, 30, 28, 15, 0, 45, 28, 15),
    rp("shuffle", 28, 0, 47, 15, 28, 15, 47, 15),
    rp("shuffle_selected", 28, 30, 47, 15, 28, 45, 47, 15),
    rp("eq", 0, 61, 23, 12, 46, 61, 23, 12),
    rp("eq_selected", 0, 73, 23, 12, 46, 73, 23, 12),
    rp("playlist", 23, 61, 23, 12, 69, 61, 23, 12),
    rp("playlist_selected", 23, 73, 23, 12, 69, 73, 23, 12),
];

const NUMBERS_REGIONS: &[RegionDef] = &[
    r("0", 0, 0, 9, 13),
    r("1", 9, 0, 9, 13),
    r("2", 18, 0, 9, 13),
    r("3", 27, 0, 9, 13),
    r("4", 36, 0, 9, 13),
    r("5", 45, 0, 9, 13),
    r("6", 54, 0, 9, 13),
    r("7", 63, 0, 9, 13),
    r("8", 72, 0, 9, 13),
    r("9", 81, 0, 9, 13),
    r("colon", 90, 0, 9, 13),
];

const NUMS_EX_REGIONS: &[RegionDef] = &[
    r("0", 0, 0, 9, 13),
    r("1", 9, 0, 9, 13),
    r("2", 18, 0, 9, 13),
    r("3", 27, 0, 9, 13),
    r("4", 36, 0, 9, 13),
    r("5", 45, 0, 9, 13),
    r("6", 54, 0, 9, 13),
    r("7", 63, 0, 9, 13),
    r("8", 72, 0, 9, 13),
    r("9", 81, 0, 9, 13),
    r("no_minus", 90, 0, 9, 13),
    r("minus", 99, 0, 9, 13),
];

const TEXT_REGIONS: &[RegionDef] = &[
    r("glyph", 0, 0, 5, 6),
    r("row0", 0, 0, 155, 6),
    r("row1", 0, 6, 155, 6),
    r("row2", 0, 12, 155, 6),
];

const PLAYPAUS_REGIONS: &[RegionDef] = &[
    r("playing", 0, 0, 9, 9),
    r("paused", 9, 0, 9, 9),
    r("stopped", 18, 0, 9, 9),
    r("not_working", 36, 0, 9, 9),
    r("working", 39, 0, 9, 9),
];

const MONOSTER_REGIONS: &[RegionDef] = &[
    r("stereo", 0, 0, 29, 12),
    r("stereo_inactive", 0, 12, 29, 12),
    r("mono", 29, 0, 27, 12),
    r("mono_inactive", 29, 12, 27, 12),
];

const EQMAIN_REGIONS: &[RegionDef] = &[
    r("background", 0, 0, 275, 116),
    r("sheet", 0, 0, 275, 315),
    r("titlebar", 0, 134, 275, 14),
    r("titlebar_inactive", 0, 149, 275, 14),
    rp("close", 0, 116, 9, 9, 0, 125, 9, 9),
    rp("on", 10, 119, 25, 12, 128, 119, 25, 12),
    rp("on_selected", 69, 119, 25, 12, 187, 119, 25, 12),
    rp("auto", 35, 119, 33, 12, 153, 119, 33, 12),
    rp("auto_selected", 94, 119, 33, 12, 212, 119, 33, 12),
    rp("slider_thumb", 0, 164, 11, 11, 0, 176, 11, 11),
    r("slider_background", 13, 164, 209, 129),
    rp("presets", 224, 164, 44, 12, 224, 176, 44, 12),
    r("presets_selected", 224, 176, 44, 12),
    r("graph", 0, 294, 113, 19),
    r("graph_line_colors", 115, 294, 1, 19),
    r("preamp_line", 0, 314, 113, 1),
];

const PLEDIT_REGIONS: &[RegionDef] = &[
    r("top_tile", 127, 21, 25, 20),
    r("top_left_corner", 0, 21, 25, 20),
    rp("titlebar", 26, 21, 100, 20, 26, 0, 100, 20),
    r("top_right_corner", 153, 21, 25, 20),
    r("top_tile_selected", 127, 0, 25, 20),
    r("top_left_corner_selected", 0, 0, 25, 20),
    r("titlebar_selected", 26, 0, 100, 20),
    r("top_right_corner_selected", 153, 0, 25, 20),
    r("left_tile", 0, 42, 12, 29),
    r("right_tile", 31, 42, 20, 29),
    r("bottom_tile", 179, 0, 25, 38),
    r("bottom_left_corner", 0, 72, 125, 38),
    r("bottom_right_corner", 126, 72, 150, 38),
    r("visualizer_background", 205, 0, 75, 38),
    r("shade_background", 72, 57, 25, 14),
    r("shade_background_left", 72, 42, 25, 14),
    r("shade_background_right", 99, 57, 50, 14),
    r("shade_background_right_selected", 99, 42, 50, 14),
    rp("scroll_handle", 52, 53, 8, 18, 61, 53, 8, 18),
    rp("add_url", 0, 111, 22, 18, 23, 111, 22, 18),
    rp("add_dir", 0, 130, 22, 18, 23, 130, 22, 18),
    rp("add_file", 0, 149, 22, 18, 23, 149, 22, 18),
    rp("remove_all", 54, 111, 22, 18, 77, 111, 22, 18),
    rp("crop", 54, 130, 22, 18, 77, 130, 22, 18),
    rp("remove_selected", 54, 149, 22, 18, 77, 149, 22, 18),
    rp("remove_misc", 54, 168, 22, 18, 77, 168, 22, 18),
    rp("invert_selection", 104, 111, 22, 18, 127, 111, 22, 18),
    rp("select_zero", 104, 130, 22, 18, 127, 130, 22, 18),
    rp("select_all", 104, 149, 22, 18, 127, 149, 22, 18),
    rp("sort_list", 154, 111, 22, 18, 177, 111, 22, 18),
    rp("file_info", 154, 130, 22, 18, 177, 130, 22, 18),
    rp("misc_options", 154, 149, 22, 18, 177, 149, 22, 18),
    rp("new_list", 204, 111, 22, 18, 227, 111, 22, 18),
    rp("save_list", 204, 130, 22, 18, 227, 130, 22, 18),
    rp("load_list", 204, 149, 22, 18, 227, 149, 22, 18),
    r("add_menu_bar", 48, 111, 3, 54),
    r("remove_menu_bar", 100, 111, 3, 72),
    r("select_menu_bar", 150, 111, 3, 54),
    r("misc_menu_bar", 200, 111, 3, 54),
    r("list_bar", 250, 111, 3, 54),
    r("close", 52, 42, 9, 9),
    r("collapse", 62, 42, 9, 9),
    r("expand", 150, 42, 9, 9),
];

pub const MAIN_LAYOUT: SkinLayout = SkinLayout::new("MAIN", MAIN_WIDTH, MAIN_HEIGHT, MAIN_REGIONS);
pub const CBUTTONS_LAYOUT: SkinLayout = SkinLayout::new(
    "CBUTTONS",
    CBUTTONS_SHEET_SIZE.0,
    CBUTTONS_SHEET_SIZE.1,
    CBUTTONS_REGIONS,
);
pub const TITLEBAR_LAYOUT: SkinLayout = SkinLayout::new(
    "TITLEBAR",
    TITLEBAR_SHEET_SIZE.0,
    TITLEBAR_SHEET_SIZE.1,
    TITLEBAR_REGIONS,
);
pub const POSBAR_LAYOUT: SkinLayout = SkinLayout::new(
    "POSBAR",
    POSBAR_SHEET_SIZE.0,
    POSBAR_SHEET_SIZE.1,
    POSBAR_REGIONS,
);
pub const VOLUME_LAYOUT: SkinLayout = SkinLayout::new(
    "VOLUME",
    VOLUME_SHEET_SIZE.0,
    VOLUME_SHEET_SIZE.1,
    VOLUME_REGIONS,
);
pub const BALANCE_LAYOUT: SkinLayout = SkinLayout::new(
    "BALANCE",
    BALANCE_SHEET_SIZE.0,
    BALANCE_SHEET_SIZE.1,
    BALANCE_REGIONS,
);
pub const SHUFREP_LAYOUT: SkinLayout = SkinLayout::new(
    "SHUFREP",
    SHUFREP_SHEET_SIZE.0,
    SHUFREP_SHEET_SIZE.1,
    SHUFREP_REGIONS,
);
pub const NUMBERS_LAYOUT: SkinLayout = SkinLayout::new(
    "NUMBERS",
    NUMBERS_SHEET_SIZE.0,
    NUMBERS_SHEET_SIZE.1,
    NUMBERS_REGIONS,
);
pub const NUMS_EX_LAYOUT: SkinLayout = SkinLayout::new(
    "NUMS_EX",
    NUMS_EX_SHEET_SIZE.0,
    NUMS_EX_SHEET_SIZE.1,
    NUMS_EX_REGIONS,
);
pub const TEXT_LAYOUT: SkinLayout =
    SkinLayout::new("TEXT", TEXT_SHEET_SIZE.0, TEXT_SHEET_SIZE.1, TEXT_REGIONS);
pub const PLAYPAUS_LAYOUT: SkinLayout = SkinLayout::new(
    "PLAYPAUS",
    PLAYPAUS_SHEET_SIZE.0,
    PLAYPAUS_SHEET_SIZE.1,
    PLAYPAUS_REGIONS,
);
pub const MONOSTER_LAYOUT: SkinLayout = SkinLayout::new(
    "MONOSTER",
    MONOSTER_SHEET_SIZE.0,
    MONOSTER_SHEET_SIZE.1,
    MONOSTER_REGIONS,
);
pub const EQMAIN_LAYOUT: SkinLayout = SkinLayout::new(
    "EQMAIN",
    EQMAIN_SHEET_SIZE.0,
    EQMAIN_SHEET_SIZE.1,
    EQMAIN_REGIONS,
);
pub const PLEDIT_LAYOUT: SkinLayout = SkinLayout::new(
    "PLEDIT",
    PLEDIT_SHEET_SIZE.0,
    PLEDIT_SHEET_SIZE.1,
    PLEDIT_REGIONS,
);

/// All known classic sheet layouts.
pub const SKIN_LAYOUTS: &[SkinLayout] = &[
    MAIN_LAYOUT,
    CBUTTONS_LAYOUT,
    TITLEBAR_LAYOUT,
    POSBAR_LAYOUT,
    VOLUME_LAYOUT,
    BALANCE_LAYOUT,
    SHUFREP_LAYOUT,
    NUMBERS_LAYOUT,
    NUMS_EX_LAYOUT,
    TEXT_LAYOUT,
    PLAYPAUS_LAYOUT,
    MONOSTER_LAYOUT,
    EQMAIN_LAYOUT,
    PLEDIT_LAYOUT,
];

/// Canonical asset key: basename without extension, uppercase alphanumerics.
pub fn canonical_asset(asset: &str) -> String {
    let base = asset
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(asset)
        .trim();
    let stem = base.rsplit_once('.').map(|(head, _)| head).unwrap_or(base);
    let key: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    match key.as_str() {
        "NUMSEX" => "NUMS_EX".to_string(),
        "EQMAINBMP" => "EQMAIN".to_string(),
        _ => key,
    }
}

/// Find the layout table for an asset (`MAIN.BMP`, `cbuttons`, etc.).
pub fn layout_for(asset: &str) -> Option<&'static SkinLayout> {
    let key = canonical_asset(asset);
    SKIN_LAYOUTS
        .iter()
        .find(|layout| canonical_asset(layout.asset) == canonical_asset(&key))
}

/// Look up a named region in an asset sheet.
pub fn region_for(asset: &str, part: &str, pressed: bool) -> Option<Rect> {
    layout_for(asset)?.region(part, pressed)
}

/// Look up a sequential sprite rect in an asset sheet.
pub fn sprite_for(asset: &str, index: usize) -> Option<Rect> {
    layout_for(asset)?.sprite_rect(index)
}

fn normalize_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn canonical_part(asset: &str, part: &str) -> String {
    let raw = part.trim();
    if raw == ":" {
        return "colon".to_string();
    }
    let key = normalize_token(raw);
    if let Some(rest) = key.strip_prefix("digit") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return rest.to_string();
        }
    }
    let key = match key.as_str() {
        "prev" | "previous" | "rewind" | "back" => "previous".to_string(),
        "nexttrack" | "forward" | "skip" | "ff" => "next".to_string(),
        "knob" => "thumb".to_string(),
        "char" | "character" | "font" | "glyph" => "glyph".to_string(),
        _ => key,
    };
    let asset = canonical_asset(asset);
    let mapped = match asset.as_str() {
        "MAIN" => match key.as_str() {
            "main" | "window" | "windowbackground" | "windowbg" => Some("background"),
            _ => None,
        },
        "TITLEBAR" => match key.as_str() {
            "active" | "main" | "title" | "titlebar" => Some("titlebar"),
            "inactive" | "titlebarinactive" => Some("titlebarinactive"),
            "easteregg" | "easter" => Some("titlebareaster"),
            "option" | "options" | "menu" => Some("options"),
            "min" | "minimise" | "minimizebutton" => Some("minimize"),
            "closebutton" => Some("close"),
            "shadebutton" | "windowshade" => Some("shade"),
            "shadebackground" | "titlebarshade" => Some("shadebackground"),
            _ => None,
        },
        "POSBAR" => match key.as_str() {
            "track" | "bar" | "slider" | "posbar" | "background" | "posbarbg" => Some("background"),
            "thumb" | "sliderthumb" | "posbarthumb" => Some("thumb"),
            _ => None,
        },
        "VOLUME" | "BALANCE" => match key.as_str() {
            "track" | "bar" | "slider" | "level" | "sliderbackground" => Some("background"),
            "full" | "fullsheet" => Some("sheet"),
            _ => None,
        },
        "SHUFREP" => match key.as_str() {
            "pl" | "playlistbutton" => Some("playlist"),
            "plselected" | "playlistselected" => Some("playlist_selected"),
            "eqbutton" => Some("eq"),
            "eqselected" => Some("eq_selected"),
            "shufflebutton" => Some("shuffle"),
            "repeatbutton" => Some("repeat"),
            _ => None,
        },
        "PLAYPAUS" => match key.as_str() {
            "play" | "playing" | "playindicator" => Some("playing"),
            "pause" | "paused" | "pauseindicator" => Some("paused"),
            "stop" | "stopped" | "stopindicator" => Some("stopped"),
            "notworking" => Some("notworking"),
            "work" | "working" | "workindicator" => Some("working"),
            _ => None,
        },
        "EQMAIN" => match key.as_str() {
            "main" | "window" | "eqbackground" => Some("background"),
            "full" | "fullsheet" => Some("sheet"),
            "slider" | "sliderthumb" | "thumb" => Some("slider_thumb"),
            "sliders" | "sliderbackground" => Some("slider_background"),
            "preset" => Some("presets"),
            "graphbackground" => Some("graph"),
            "titlebarselected" => Some("titlebar"),
            _ => None,
        },
        "PLEDIT" => match key.as_str() {
            "title" => Some("titlebar"),
            "scrollbar" | "scroll" => Some("scroll_handle"),
            "vis" | "visualizer" => Some("visualizer_background"),
            "remove" => Some("remove_selected"),
            _ => None,
        },
        _ => None,
    };
    mapped.unwrap_or(key.as_str()).to_string()
}

/// Bounds-checked copy of `rect` from an `image::RgbaImage`.
pub fn slice<'a>(image: &'a RgbaImage, rect: Rect) -> Option<RgbaImage> {
    if rect.is_empty() {
        return None;
    }
    let right = rect.x.checked_add(rect.w)?;
    let bottom = rect.y.checked_add(rect.h)?;
    if right > image.width() || bottom > image.height() {
        return None;
    }
    let mut out = RgbaImage::new(rect.w, rect.h);
    for dy in 0..rect.h {
        for dx in 0..rect.w {
            let pixel = *image.get_pixel(rect.x + dx, rect.y + dy);
            out.put_pixel(dx, dy, pixel);
        }
    }
    Some(out)
}

/// Bounds-checked copy of `rect` from an `egui::ColorImage`.
pub fn slice_color(image: &ColorImage, rect: Rect) -> Option<ColorImage> {
    if rect.is_empty() {
        return None;
    }
    let width = u32::try_from(image.size[0]).ok()?;
    let height = u32::try_from(image.size[1]).ok()?;
    let right = rect.x.checked_add(rect.w)?;
    let bottom = rect.y.checked_add(rect.h)?;
    if right > width || bottom > height {
        return None;
    }
    let mut pixels = Vec::with_capacity((rect.w as usize).saturating_mul(rect.h as usize));
    for dy in 0..rect.h {
        let row = (rect.y + dy) as usize * width as usize;
        let start = row + rect.x as usize;
        let end = start + rect.w as usize;
        pixels.extend_from_slice(&image.pixels[start..end]);
    }
    Some(ColorImage::new([rect.w as usize, rect.h as usize], pixels))
}

/// Convenience alias used by compositing code.
pub fn pixel_at(image: &ColorImage, x: u32, y: u32) -> Option<Color32> {
    if x as usize >= image.size[0] || y as usize >= image.size[1] {
        return None;
    }
    image
        .pixels
        .get(y as usize * image.size[0] + x as usize)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_regions_fit_their_sheets() {
        for layout in SKIN_LAYOUTS {
            for region in layout.regions {
                assert!(
                    region.normal.fits_in(layout.width, layout.height),
                    "{} {} normal {:?} does not fit {}x{}",
                    layout.asset,
                    region.part,
                    region.normal,
                    layout.width,
                    layout.height
                );
                if let Some(pressed) = region.pressed {
                    assert!(
                        pressed.fits_in(layout.width, layout.height),
                        "{} {} pressed {:?} does not fit {}x{}",
                        layout.asset,
                        region.part,
                        pressed,
                        layout.width,
                        layout.height
                    );
                }
            }
        }
    }

    #[test]
    fn cbuttons_sprites_are_23x18() {
        assert_eq!(
            region_for("CBUTTONS.BMP", "play", false),
            Some(Rect::new(23, 0, 23, 18))
        );
        assert_eq!(
            region_for("cbuttons", "play", true),
            Some(Rect::new(23, 18, 23, 18))
        );
        for part in ["previous", "play", "pause", "stop", "next"] {
            let rect = region_for("CBUTTONS.BMP", part, false).unwrap();
            assert_eq!((rect.w, rect.h), (23, 18), "{part}");
            assert!(rect.fits_in(136, 36));
        }
    }

    #[test]
    fn numbers_text_and_slices() {
        let rect = region_for("NUMBERS.BMP", "5", false).unwrap();
        assert_eq!(rect, Rect::new(45, 0, 9, 13));
        let layout = layout_for("numbers.bmp").unwrap();
        assert_eq!(layout.sprite_rect(5), Some(rect));
        assert_eq!(layout.sprite_rect(10), Some(Rect::new(90, 0, 9, 13)));
        let img = RgbaImage::from_pixel(99, 13, image::Rgba([1, 2, 3, 255]));
        let digit = slice(&img, rect).unwrap();
        assert_eq!(digit.dimensions(), (9, 13));
        assert!(slice(&img, Rect::new(95, 0, 9, 13)).is_none());
        assert!(slice(&img, Rect::new(0, 0, 0, 0)).is_none());
    }

    #[test]
    fn sprite_indices_fit_sheets() {
        for layout in SKIN_LAYOUTS {
            for index in 0..self::tests::sprite_count(layout) {
                let rect = layout.sprite_rect(index);
                if let Some(rect) = rect {
                    assert!(
                        rect.fits_in(layout.width, layout.height),
                        "{} sprite {index} {rect:?} out of bounds",
                        layout.asset
                    );
                }
            }
        }
    }

    fn sprite_count(layout: &SkinLayout) -> usize {
        match layout.asset {
            "CBUTTONS" => 12,
            "PLAYPAUS" => 5,
            "NUMBERS" => 11,
            "NUMS_EX" => 12,
            "TEXT" => 93,
            "VOLUME" | "BALANCE" => 30,
            "POSBAR" => 3,
            "SHUFREP" => 16,
            "TITLEBAR" => 10,
            _ => layout.regions.len(),
        }
    }
}
