//! SoundGiraffe visuals: polished Light and Dark palettes, Follow OS (like
//! HexCraft), plus Winamp-inspired classic skins for both desktop and Android.

use crate::skins::SkinPalette;
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Painter, Rect, Shadow, Stroke, TextStyle, Theme,
    ThemePreference, Visuals,
};

pub use eframe::egui::ThemePreference as Pref;

/// Semantic colours that stay readable on either surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiColors {
    pub warning: Color32,
    pub error: Color32,
    pub success: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub subtitle: Color32,
    pub surface: Color32,
    pub star: Color32,
    /// LCD / display background used by Winamp-style skins.
    pub lcd_bg: Color32,
    /// LCD / display text colour.
    pub lcd_fg: Color32,
    /// Metallic chrome fill for classic skins.
    pub chrome: Color32,
    /// Highlight / bevel light edge.
    pub bevel_light: Color32,
    /// Bevel shadow edge.
    pub bevel_dark: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    Modern,
    Chrome,
    WinampClassic,
    WinampMidnight,
    Xmms,
    Audacity,
}

impl Skin {
    pub const ALL: [Skin; 6] = [
        Skin::Modern,
        Skin::Chrome,
        Skin::WinampClassic,
        Skin::WinampMidnight,
        Skin::Xmms,
        Skin::Audacity,
    ];

    pub fn from_str(s: &str) -> Self {
        match s {
            "modern" => Skin::Modern,
            "chrome" => Skin::Chrome,
            "winamp-midnight" => Skin::WinampMidnight,
            "xmms" => Skin::Xmms,
            "audacity" => Skin::Audacity,
            "winamp-classic" | "winamp-90s" => Skin::WinampClassic,
            _ => Skin::WinampClassic,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Skin::Modern => "modern",
            Skin::Chrome => "chrome",
            Skin::WinampClassic => "winamp-classic",
            Skin::WinampMidnight => "winamp-midnight",
            Skin::Xmms => "xmms",
            Skin::Audacity => "audacity",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Skin::Modern => "Modern",
            Skin::Chrome => "Chrome",
            Skin::WinampClassic => "Winamp Classic",
            Skin::WinampMidnight => "Winamp Midnight",
            Skin::Xmms => "XMMS",
            Skin::Audacity => "Audacity",
        }
    }

    pub fn is_classic(self) -> bool {
        self != Skin::Modern
    }
}

/// Palette for each built-in skin, including the original chrome look.
pub fn classic_palette(skin: Skin) -> SkinPalette {
    match skin {
        Skin::Chrome | Skin::Modern => SkinPalette::winamp_classic(),
        Skin::WinampClassic => SkinPalette {
            name: "Winamp Classic".into(),
            author: "SoundGiraffe".into(),
            dark: true,
            chrome: "#2E3540".into(),
            panel: "#202732".into(),
            raised: "#3A4350".into(),
            lcd_bg: "#000C00".into(),
            lcd_fg: "#00FF00".into(),
            accent: "#00FF00".into(),
            text: "#E6EDF5".into(),
            bevel_light: "#626F80".into(),
            bevel_dark: "#0C1016".into(),
        },
        Skin::WinampMidnight => SkinPalette {
            name: "Winamp Midnight".into(),
            author: "SoundGiraffe".into(),
            dark: true,
            chrome: "#232A33".into(),
            panel: "#171D26".into(),
            raised: "#313A47".into(),
            lcd_bg: "#000806".into(),
            lcd_fg: "#62F2A2".into(),
            accent: "#62F2A2".into(),
            text: "#DCE6F2".into(),
            bevel_light: "#4F5D70".into(),
            bevel_dark: "#080B10".into(),
        },
        Skin::Xmms => SkinPalette {
            name: "XMMS".into(),
            author: "SoundGiraffe".into(),
            dark: true,
            chrome: "#3D464D".into(),
            panel: "#2B3238".into(),
            raised: "#4C5760".into(),
            lcd_bg: "#000000".into(),
            lcd_fg: "#33FF66".into(),
            accent: "#33FF66".into(),
            text: "#DCE6EC".into(),
            bevel_light: "#7C8D9A".into(),
            bevel_dark: "#171B1F".into(),
        },
        Skin::Audacity => SkinPalette {
            name: "Audacity".into(),
            author: "SoundGiraffe".into(),
            dark: false,
            chrome: "#D9DDE3".into(),
            panel: "#B9C0C9".into(),
            raised: "#E6E9EE".into(),
            lcd_bg: "#1E2430".into(),
            lcd_fg: "#5CE65C".into(),
            accent: "#4A6FA5".into(),
            text: "#1A2029".into(),
            bevel_light: "#FFFFFF".into(),
            bevel_dark: "#6A7078".into(),
        },
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn radius(v: &mut Visuals, r: u8, window: u8) {
    v.widgets.noninteractive.corner_radius = CornerRadius::same(r);
    v.widgets.inactive.corner_radius = CornerRadius::same(r);
    v.widgets.hovered.corner_radius = CornerRadius::same(r);
    v.widgets.active.corner_radius = CornerRadius::same(r);
    v.window_corner_radius = CornerRadius::same(window);
    v.menu_corner_radius = CornerRadius::same(window);
}

pub fn light_visuals() -> Visuals {
    let mut v = Visuals::light();
    // Deep slate-indigo / clean paper palette. panel_fill and surface are
    // intentional anchors shared with the desktop shell.
    v.panel_fill = rgb(0xF7, 0xF9, 0xFC);
    v.window_fill = rgb(0xFF, 0xFF, 0xFF);
    v.extreme_bg_color = rgb(0xED, 0xF2, 0xF8);
    v.text_edit_bg_color = Some(rgb(0xFF, 0xFF, 0xFF));
    v.faint_bg_color = rgb(0xEE, 0xF3, 0xFA);
    v.code_bg_color = rgb(0xF2, 0xF6, 0xFB);
    v.warn_fg_color = rgb(0xB4, 0x5A, 0x08);
    v.error_fg_color = rgb(0xC4, 0x25, 0x25);
    v.hyperlink_color = rgb(0x25, 0x63, 0xC7);
    v.selection = egui::style::Selection {
        bg_fill: rgb(0xD4, 0xE3, 0xFF),
        stroke: Stroke::new(1.0, rgb(0x0F, 0x24, 0x47)),
    };
    v.widgets.noninteractive.bg_fill = rgb(0xF1, 0xF5, 0xFA);
    v.widgets.noninteractive.weak_bg_fill = rgb(0xF1, 0xF5, 0xFA);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgb(0xDC, 0xE4, 0xEF));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, rgb(0x1C, 0x26, 0x35));
    v.widgets.inactive.bg_fill = rgb(0xC4, 0xD2, 0xE8);
    v.widgets.inactive.weak_bg_fill = rgb(0xFF, 0xFF, 0xFF);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, rgb(0xD2, 0xDD, 0xEC));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, rgb(0x1F, 0x2B, 0x3D));
    v.widgets.hovered.bg_fill = rgb(0xA9, 0xC0, 0xE4);
    v.widgets.hovered.weak_bg_fill = rgb(0xEA, 0xF1, 0xFD);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, rgb(0x7E, 0xA6, 0xE8));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, rgb(0x10, 0x1C, 0x30));
    v.widgets.active.bg_fill = rgb(0x2E, 0x6F, 0xE8);
    v.widgets.active.weak_bg_fill = rgb(0xD9, 0xE7, 0xFF);
    v.widgets.active.bg_stroke = Stroke::new(1.0, rgb(0x2E, 0x6F, 0xE8));
    v.widgets.active.fg_stroke = Stroke::new(1.0, rgb(0x0C, 0x18, 0x2C));
    v.widgets.open = v.widgets.hovered;
    v.slider_trailing_fill = true;
    v.window_stroke = Stroke::new(1.0, rgb(0xDC, 0xE3, 0xED));
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(34),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(26),
    };
    radius(&mut v, 10, 12);
    v
}

pub fn dark_visuals() -> Visuals {
    let mut v = Visuals::dark();
    // Rich deep-slate with indigo/teal accents; panel_fill/surface stay pinned.
    v.panel_fill = rgb(0x17, 0x1D, 0x27);
    v.window_fill = rgb(0x1D, 0x25, 0x32);
    v.extreme_bg_color = rgb(0x0F, 0x15, 0x1F);
    v.text_edit_bg_color = Some(rgb(0x12, 0x19, 0x25));
    v.faint_bg_color = rgb(0x1E, 0x27, 0x36);
    v.code_bg_color = rgb(0x12, 0x18, 0x23);
    v.warn_fg_color = rgb(0xFB, 0xC0, 0x5C);
    v.error_fg_color = rgb(0xF6, 0x7A, 0x7A);
    v.hyperlink_color = rgb(0x7D, 0xBA, 0xFF);
    v.selection = egui::style::Selection {
        bg_fill: rgb(0x2D, 0x4A, 0x7E),
        stroke: Stroke::new(1.0, rgb(0xF2, 0xF6, 0xFF)),
    };
    v.widgets.noninteractive.bg_fill = rgb(0x1B, 0x24, 0x32);
    v.widgets.noninteractive.weak_bg_fill = rgb(0x1B, 0x24, 0x32);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgb(0x2A, 0x37, 0x4C));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, rgb(0xD8, 0xE1, 0xF0));
    v.widgets.inactive.bg_fill = rgb(0x35, 0x45, 0x60);
    v.widgets.inactive.weak_bg_fill = rgb(0x22, 0x2C, 0x3C);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, rgb(0x30, 0x3E, 0x55));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, rgb(0xD8, 0xE1, 0xF0));
    v.widgets.hovered.bg_fill = rgb(0x44, 0x5A, 0x80);
    v.widgets.hovered.weak_bg_fill = rgb(0x2C, 0x3B, 0x52);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, rgb(0x56, 0x7A, 0xB8));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.bg_fill = rgb(0x5B, 0x8C, 0xFF);
    v.widgets.active.weak_bg_fill = rgb(0x33, 0x4E, 0x7D);
    v.widgets.active.bg_stroke = Stroke::new(1.0, rgb(0x5B, 0x8C, 0xFF));
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.open = v.widgets.hovered;
    v.slider_trailing_fill = true;
    v.window_stroke = Stroke::new(1.0, rgb(0x2E, 0x3A, 0x4E));
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    radius(&mut v, 10, 12);
    v
}

/// Brushed-metal bevel chrome with sharp corners, inspired by classic Winamp.
pub fn winamp_visuals(midnight: bool) -> Visuals {
    let mut v = if midnight {
        dark_visuals()
    } else {
        light_visuals()
    };
    let chrome = if midnight {
        rgb(0x2E, 0x35, 0x40)
    } else {
        rgb(0x6E, 0x72, 0x7A)
    };
    let raised = if midnight {
        rgb(0x3A, 0x43, 0x50)
    } else {
        rgb(0x8A, 0x8F, 0x98)
    };
    let pressed = if midnight {
        rgb(0x4B, 0x5A, 0x6E)
    } else {
        rgb(0xA6, 0xAC, 0xB4)
    };
    v.panel_fill = chrome;
    v.window_fill = chrome;
    v.faint_bg_color = raised;
    v.widgets.noninteractive.bg_fill = chrome;
    v.widgets.inactive.weak_bg_fill = raised;
    v.widgets.hovered.weak_bg_fill = pressed;
    v.widgets.active.weak_bg_fill = pressed;
    v.widgets.inactive.bg_stroke = Stroke::new(
        1.0,
        if midnight {
            rgb(0x14, 0x18, 0x1F)
        } else {
            rgb(0x3F, 0x43, 0x4A)
        },
    );
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, rgb(0xC7, 0xD6, 0xE6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, rgb(0x7A, 0xD6, 0x75));
    v.slider_trailing_fill = false;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    radius(&mut v, 1, 3);
    v
}

/// Colours of the classic docked windows: chrome, bevels, LCD and selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassicColors {
    pub chrome: Color32,
    pub panel: Color32,
    pub bevel_light: Color32,
    pub bevel_dark: Color32,
    pub titlebar: Color32,
    pub titlebar_text: Color32,
    pub lcd_bg: Color32,
    pub lcd_fg: Color32,
    pub text: Color32,
    pub led_off: Color32,
    pub selection: Color32,
}

pub fn mix_colors(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix_channel = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round() as u8;
    Color32::from_rgb(
        mix_channel(a.r(), b.r()),
        mix_channel(a.g(), b.g()),
        mix_channel(a.b(), b.b()),
    )
}

/// Resolve colours for each built-in skin palette; custom `.wsz`/`.sgskin`
/// palettes keep their own chrome, LCD and bevel values.
pub fn classic_colors(palette: &SkinPalette) -> ClassicColors {
    if *palette == classic_palette(Skin::Chrome) {
        return ClassicColors {
            chrome: rgb(0x6E, 0x72, 0x7A),
            panel: rgb(0x8A, 0x8F, 0x98),
            bevel_light: rgb(0xC8, 0xCE, 0xD8),
            bevel_dark: rgb(0x36, 0x39, 0x40),
            titlebar: rgb(0x46, 0x50, 0x5E),
            titlebar_text: Color32::WHITE,
            lcd_bg: rgb(0x0A, 0x12, 0x0A),
            lcd_fg: rgb(0x5B, 0xEB, 0x5B),
            text: palette.color("text"),
            led_off: rgb(0x24, 0x34, 0x24),
            selection: rgb(0x7A, 0xD6, 0x75),
        };
    }
    if *palette == classic_palette(Skin::WinampClassic) {
        return ClassicColors {
            chrome: rgb(0x2E, 0x35, 0x40),
            panel: rgb(0x20, 0x27, 0x32),
            bevel_light: rgb(0x62, 0x6F, 0x80),
            bevel_dark: rgb(0x0C, 0x10, 0x16),
            titlebar: rgb(0x1B, 0x2E, 0x52),
            titlebar_text: rgb(0xE8, 0xF0, 0xFF),
            lcd_bg: rgb(0x00, 0x0C, 0x00),
            lcd_fg: rgb(0x00, 0xFF, 0x00),
            text: palette.color("text"),
            led_off: rgb(0x1F, 0x2A, 0x24),
            selection: rgb(0x00, 0xFF, 0x00),
        };
    }
    if *palette == classic_palette(Skin::WinampMidnight) {
        return ClassicColors {
            chrome: rgb(0x23, 0x2A, 0x33),
            panel: rgb(0x17, 0x1D, 0x26),
            bevel_light: rgb(0x4F, 0x5D, 0x70),
            bevel_dark: rgb(0x08, 0x0B, 0x10),
            titlebar: rgb(0x10, 0x1B, 0x2E),
            titlebar_text: rgb(0xD8, 0xE4, 0xF5),
            lcd_bg: rgb(0x00, 0x08, 0x06),
            lcd_fg: palette.color("lcd_fg"),
            text: palette.color("text"),
            led_off: rgb(0x1A, 0x24, 0x20),
            selection: palette.color("lcd_fg"),
        };
    }
    if *palette == classic_palette(Skin::Xmms) {
        return ClassicColors {
            chrome: rgb(0x3D, 0x46, 0x4D),
            panel: rgb(0x2B, 0x32, 0x38),
            bevel_light: rgb(0x7C, 0x8D, 0x9A),
            bevel_dark: rgb(0x17, 0x1B, 0x1F),
            titlebar: rgb(0x2E, 0x4E, 0x80),
            titlebar_text: rgb(0xF0, 0xF6, 0xFF),
            lcd_bg: rgb(0x00, 0x00, 0x00),
            lcd_fg: rgb(0x33, 0xFF, 0x66),
            text: rgb(0xDC, 0xE6, 0xEC),
            led_off: rgb(0x18, 0x30, 0x20),
            selection: rgb(0x33, 0xFF, 0x66),
        };
    }
    if *palette == classic_palette(Skin::Audacity) {
        return ClassicColors {
            chrome: rgb(0xD9, 0xDD, 0xE3),
            panel: rgb(0xB9, 0xC0, 0xC9),
            bevel_light: Color32::WHITE,
            bevel_dark: rgb(0x6A, 0x70, 0x78),
            titlebar: rgb(0x4A, 0x6F, 0xA5),
            titlebar_text: Color32::WHITE,
            lcd_bg: rgb(0x1E, 0x24, 0x30),
            lcd_fg: rgb(0x5C, 0xE6, 0x5C),
            text: rgb(0x1A, 0x20, 0x29),
            led_off: rgb(0x2A, 0x34, 0x44),
            selection: rgb(0x4A, 0x6F, 0xA5),
        };
    }
    let chrome = if palette.dark {
        palette.color("chrome")
    } else {
        mix_colors(palette.color("raised"), rgb(0xB8, 0xB8, 0xB8), 0.35)
    };
    let lcd_fg = palette.color("lcd_fg");
    ClassicColors {
        chrome,
        panel: mix_colors(chrome, palette.color("panel"), 0.45),
        bevel_light: mix_colors(palette.color("bevel_light"), Color32::WHITE, 0.6),
        bevel_dark: mix_colors(palette.color("bevel_dark"), rgb(0x40, 0x40, 0x40), 0.5),
        titlebar: mix_colors(palette.color("chrome"), rgb(0x2B, 0x3D, 0x63), 0.75),
        titlebar_text: Color32::WHITE,
        lcd_bg: palette.color("lcd_bg"),
        lcd_fg,
        text: if palette.dark {
            palette.color("text")
        } else {
            rgb(0x10, 0x10, 0x10)
        },
        led_off: mix_colors(palette.color("lcd_bg"), rgb(0x30, 0x38, 0x30), 0.5),
        selection: lcd_fg,
    }
}

/// Visuals for the classic docked windows: sharp 90s bevels and small controls.
pub fn classic_visuals(palette: &SkinPalette) -> Visuals {
    let colors = classic_colors(palette);
    let mut v = if palette.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = if palette.dark {
        palette.color("chrome")
    } else {
        mix_colors(colors.chrome, colors.panel, 0.55)
    };
    v.window_fill = colors.chrome;
    v.extreme_bg_color = colors.lcd_bg;
    v.faint_bg_color = colors.panel;
    v.selection.bg_fill = colors.selection;
    v.widgets.noninteractive.bg_fill = colors.chrome;
    v.widgets.inactive.weak_bg_fill = colors.chrome;
    v.widgets.hovered.weak_bg_fill = mix_colors(colors.chrome, colors.bevel_light, 0.18);
    v.widgets.active.weak_bg_fill = colors.panel;
    v.widgets.noninteractive.fg_stroke.color = colors.lcd_fg;
    v.widgets.inactive.fg_stroke.color = colors.text;
    v.widgets.hovered.fg_stroke.color = colors.text;
    v.widgets.active.fg_stroke.color = colors.text;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, colors.bevel_dark);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, colors.bevel_light);
    v.widgets.active.bg_stroke = Stroke::new(1.0, colors.titlebar);
    radius(&mut v, 0, 0);
    v
}

/// Recover the classic palette encoded in `classic_visuals`.
pub fn classic_colors_from_visuals(v: &Visuals) -> ClassicColors {
    let lcd_fg = v.widgets.noninteractive.fg_stroke.color;
    ClassicColors {
        chrome: v.widgets.noninteractive.bg_fill,
        panel: v.faint_bg_color,
        bevel_light: v.widgets.hovered.bg_stroke.color,
        bevel_dark: v.widgets.inactive.bg_stroke.color,
        titlebar: v.widgets.active.bg_stroke.color,
        titlebar_text: Color32::WHITE,
        lcd_bg: v.extreme_bg_color,
        lcd_fg,
        text: v.widgets.inactive.fg_stroke.color,
        led_off: mix_colors(v.extreme_bg_color, rgb(0x30, 0x38, 0x30), 0.5),
        selection: v.selection.bg_fill,
    }
}

/// Paint the 1px Win95/Winamp directional bevel around `rect`.
pub fn draw_bevel(painter: &Painter, rect: Rect, colors: ClassicColors, raised: bool) {
    let r = rect.shrink(0.5);
    let light = if raised {
        colors.bevel_light
    } else {
        colors.bevel_dark
    };
    let dark = if raised {
        colors.bevel_dark
    } else {
        colors.bevel_light
    };
    let top_left = Stroke::new(1.0, light);
    let bottom_right = Stroke::new(1.0, dark);
    painter.line_segment([r.left_top(), r.right_top()], top_left);
    painter.line_segment([r.left_top(), r.left_bottom()], top_left);
    painter.line_segment([r.right_top(), r.right_bottom()], bottom_right);
    painter.line_segment([r.left_bottom(), r.right_bottom()], bottom_right);
}

/// A square-cornered raised metal panel with the classic 1px light/dark bevel.
pub fn classic_frame(
    ui: &mut egui::Ui,
    colors: ClassicColors,
    content: impl FnOnce(&mut egui::Ui),
) {
    let margin = Margin::symmetric(3, 2);
    egui::Frame::NONE
        .fill(colors.chrome)
        .inner_margin(margin)
        .show(ui, |ui| {
            let outer = ui
                .max_rect()
                .expand2(egui::vec2(margin.left as f32, margin.top as f32));
            draw_bevel(&ui.painter_at(outer), outer, colors, true);
            content(ui);
        });
}

pub fn ui_colors(visuals: &Visuals) -> UiColors {
    if visuals.dark_mode {
        UiColors {
            warning: visuals.warn_fg_color,
            error: visuals.error_fg_color,
            success: rgb(0x56, 0xD6, 0x8D),
            accent: rgb(0x5B, 0x8C, 0xFF),
            accent_soft: rgb(0x22, 0x32, 0x52),
            subtitle: rgb(0x96, 0xA5, 0xBD),
            surface: rgb(0x1D, 0x25, 0x32),
            star: rgb(0xFF, 0xC1, 0x57),
            lcd_bg: rgb(0x0B, 0x13, 0x0C),
            lcd_fg: rgb(0x62, 0xF2, 0x62),
            chrome: rgb(0x2E, 0x35, 0x40),
            bevel_light: rgb(0x62, 0x6F, 0x80),
            bevel_dark: rgb(0x12, 0x16, 0x1D),
        }
    } else {
        UiColors {
            warning: visuals.warn_fg_color,
            error: visuals.error_fg_color,
            success: rgb(0x16, 0x8A, 0x52),
            accent: rgb(0x2E, 0x6F, 0xE8),
            accent_soft: rgb(0xE5, 0xEE, 0xFD),
            subtitle: rgb(0x64, 0x74, 0x8C),
            surface: rgb(0xFF, 0xFF, 0xFF),
            star: rgb(0xE3, 0x9B, 0x18),
            lcd_bg: rgb(0x0A, 0x12, 0x0A),
            lcd_fg: rgb(0x5B, 0xEB, 0x5B),
            chrome: rgb(0x6E, 0x72, 0x7A),
            bevel_light: rgb(0xB4, 0xBA, 0xC2),
            bevel_dark: rgb(0x36, 0x39, 0x40),
        }
    }
}

pub fn apply_style(ctx: &egui::Context, skin: Skin) {
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = if skin.is_classic() {
        egui::vec2(3.0, 2.0)
    } else {
        egui::vec2(8.0, 6.0)
    };
    style.spacing.button_padding = if skin.is_classic() {
        egui::vec2(4.0, 2.0)
    } else {
        egui::vec2(12.0, 6.0)
    };
    style.spacing.window_margin = if skin.is_classic() {
        egui::Margin::same(4)
    } else {
        egui::Margin::same(14)
    };
    if skin.is_classic() {
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.interact_size = egui::vec2(40.0, 20.0);
        style.spacing.slider_width = 100.0;
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(11.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(10.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(10.0));
    } else {
        style.spacing.menu_margin = egui::Margin::symmetric(8, 6);
        style.spacing.interact_size = egui::vec2(40.0, 26.0);
        style.spacing.slider_width = 140.0;
        let mut scroll = egui::style::ScrollStyle::thin();
        scroll.floating = true;
        scroll.bar_width = 9.0;
        scroll.floating_width = 5.0;
        scroll.floating_allocated_width = 4.0;
        scroll.foreground_color = false;
        scroll.dormant_background_opacity = 0.0;
        scroll.active_background_opacity = 0.0;
        scroll.interact_background_opacity = 0.35;
        scroll.dormant_handle_opacity = 0.55;
        scroll.active_handle_opacity = 0.85;
        scroll.interact_handle_opacity = 1.0;
        scroll.handle_min_length = 28.0;
        style.spacing.scroll = scroll;
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(20.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(12.0));
    }
    ctx.set_global_style(style);
}

pub fn apply_theme(
    ctx: &egui::Context,
    preference: ThemePreference,
    system_theme: Option<Theme>,
    skin: Skin,
) -> bool {
    let light = match skin {
        Skin::Modern => light_visuals(),
        Skin::Chrome => winamp_visuals(false),
        Skin::WinampClassic => classic_visuals(&classic_palette(Skin::WinampClassic)),
        Skin::WinampMidnight => classic_visuals(&classic_palette(Skin::WinampMidnight)),
        Skin::Xmms => classic_visuals(&classic_palette(Skin::Xmms)),
        Skin::Audacity => classic_visuals(&classic_palette(Skin::Audacity)),
    };
    if ctx.style_of(Theme::Light).visuals != light {
        ctx.set_visuals_of(Theme::Light, light);
    }
    let dark = match skin {
        Skin::Modern => dark_visuals(),
        Skin::Chrome => winamp_visuals(true),
        Skin::WinampClassic => classic_visuals(&classic_palette(Skin::WinampClassic)),
        Skin::WinampMidnight => classic_visuals(&classic_palette(Skin::WinampMidnight)),
        Skin::Xmms => classic_visuals(&classic_palette(Skin::Xmms)),
        Skin::Audacity => classic_visuals(&classic_palette(Skin::Audacity)),
    };
    if ctx.style_of(Theme::Dark).visuals != dark {
        ctx.set_visuals_of(Theme::Dark, dark);
    }
    let resolved = match skin {
        Skin::Modern => match (preference, system_theme) {
            (ThemePreference::System, Some(desktop)) => ThemePreference::from(desktop),
            (chosen, _) => chosen,
        },
        Skin::Chrome | Skin::Audacity => ThemePreference::Light,
        Skin::WinampClassic | Skin::WinampMidnight | Skin::Xmms => ThemePreference::Dark,
    };
    ctx.set_theme(resolved);
    apply_style(ctx, skin);
    ctx.theme() == Theme::Dark
}

pub fn preference_from_str(s: &str) -> ThemePreference {
    match s {
        "dark" => ThemePreference::Dark,
        "light" => ThemePreference::Light,
        _ => ThemePreference::System,
    }
}

pub fn preference_to_str(p: ThemePreference) -> &'static str {
    match p {
        ThemePreference::Dark => "dark",
        ThemePreference::Light => "light",
        ThemePreference::System => "system",
    }
}

pub fn card(ui: &mut egui::Ui, accent: bool, content: impl FnOnce(&mut egui::Ui)) {
    let colors = ui_colors(ui.visuals());
    let classic = ui.visuals().widgets.noninteractive.corner_radius.nw <= 2;
    if classic {
        classic_frame(ui, classic_colors_from_visuals(ui.visuals()), content);
        return;
    }
    let dark = ui.visuals().dark_mode;
    let fill = if accent {
        colors.accent_soft
    } else {
        colors.surface
    };
    let stroke = if accent {
        Stroke::new(
            1.2,
            if dark {
                mix_colors(colors.accent, colors.surface, 0.18)
            } else {
                colors.accent
            },
        )
    } else if dark {
        Stroke::new(1.0, rgb(0x2B, 0x37, 0x4B))
    } else {
        Stroke::new(1.0, rgb(0xDF, 0xE6, 0xF0))
    };
    let shadow = Shadow {
        offset: [0, if accent { 4 } else { 2 }],
        blur: if accent { 20 } else { 12 },
        spread: 0,
        color: Color32::from_black_alpha(if dark {
            if accent { 110 } else { 70 }
        } else if accent {
            26
        } else {
            16
        }),
    };
    let inner_margin = if accent { 16 } else { 14 };
    let response = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(inner_margin))
        .shadow(shadow)
        .show(ui, content);
    if dark {
        let rect = response.response.rect;
        ui.painter().line_segment(
            [
                egui::pos2(rect.left() + 16.0, rect.top() + 1.0),
                egui::pos2(rect.right() - 16.0, rect.top() + 1.0),
            ],
            Stroke::new(
                1.0,
                if accent {
                    Color32::from_white_alpha(18)
                } else {
                    Color32::from_white_alpha(10)
                },
            ),
        );
    }
}

/// The LCD panel used by Winamp skins, coloured from a specific palette.
pub fn lcd_panel_with_palette(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    content: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::group(ui.style())
        .fill(palette.color("lcd_bg"))
        .stroke(Stroke::new(1.0, palette.color("bevel_dark")))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let lcd_fg = palette.color("lcd_fg");
            ui.style_mut()
                .visuals
                .widgets
                .noninteractive
                .fg_stroke
                .color = lcd_fg;
            ui.style_mut().visuals.override_text_color = Some(lcd_fg);
            content(ui);
        });
}

fn color_hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// The LCD panel used by Winamp skins (also used for the modern display).
pub fn lcd_panel(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let colors = ui_colors(ui.visuals());
    let mut palette = SkinPalette::winamp_classic();
    palette.lcd_bg = color_hex(colors.lcd_bg);
    palette.lcd_fg = color_hex(colors.lcd_fg);
    palette.bevel_dark = color_hex(colors.bevel_dark);
    lcd_panel_with_palette(ui, &palette, content);
}
