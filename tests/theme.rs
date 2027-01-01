use eframe::egui::{Color32, Theme, ThemePreference};
use soundgiraffe::theme;

#[test]
fn skin_parse_and_metadata() {
    assert_eq!(theme::Skin::ALL.len(), 6);
    assert_eq!(theme::Skin::from_str("chrome"), theme::Skin::Chrome);
    assert_eq!(
        theme::Skin::from_str("winamp-classic"),
        theme::Skin::WinampClassic
    );
    assert_eq!(
        theme::Skin::from_str("winamp-midnight"),
        theme::Skin::WinampMidnight
    );
    assert_eq!(theme::Skin::from_str("xmms"), theme::Skin::Xmms);
    assert_eq!(theme::Skin::from_str("audacity"), theme::Skin::Audacity);
    assert_eq!(theme::Skin::from_str("modern"), theme::Skin::Modern);
    assert_eq!(theme::Skin::from_str("unknown"), theme::Skin::WinampClassic);

    for skin in theme::Skin::ALL {
        assert_eq!(theme::Skin::from_str(skin.as_str()), skin);
        assert!(!skin.label().is_empty());
        assert_eq!(skin.is_classic(), skin != theme::Skin::Modern);
    }
    assert_eq!(theme::Skin::Modern.label(), "Modern");
    assert_eq!(theme::Skin::Chrome.label(), "Chrome");
    assert_eq!(theme::Skin::WinampClassic.label(), "Winamp Classic");
    assert_eq!(theme::Skin::WinampMidnight.label(), "Winamp Midnight");
    assert_eq!(theme::Skin::Xmms.label(), "XMMS");
    assert_eq!(theme::Skin::Audacity.label(), "Audacity");
}

#[test]
fn preference_round_trip() {
    assert_eq!(theme::preference_from_str("dark"), ThemePreference::Dark);
    assert_eq!(theme::preference_from_str("light"), ThemePreference::Light);
    assert_eq!(
        theme::preference_from_str("system"),
        ThemePreference::System
    );
    assert_eq!(
        theme::preference_from_str("anything"),
        ThemePreference::System
    );
    for p in [
        ThemePreference::Dark,
        ThemePreference::Light,
        ThemePreference::System,
    ] {
        assert_eq!(theme::preference_from_str(theme::preference_to_str(p)), p);
    }
}

#[test]
fn visuals_and_ui_colors() {
    let light = theme::light_visuals();
    let dark = theme::dark_visuals();
    assert!(!light.dark_mode);
    assert!(dark.dark_mode);
    assert_eq!(light.panel_fill, Color32::from_rgb(0xF7, 0xF9, 0xFC));
    assert_eq!(dark.panel_fill, Color32::from_rgb(0x17, 0x1D, 0x27));
    assert_ne!(light.panel_fill, dark.panel_fill);

    let classic = theme::winamp_visuals(false);
    let midnight = theme::winamp_visuals(true);
    assert!(!classic.dark_mode);
    assert!(midnight.dark_mode);
    assert_eq!(classic.panel_fill, Color32::from_rgb(0x6E, 0x72, 0x7A));
    assert_eq!(midnight.panel_fill, Color32::from_rgb(0x2E, 0x35, 0x40));
    assert_eq!(
        classic.widgets.noninteractive.corner_radius,
        eframe::egui::CornerRadius::same(1)
    );
    assert_eq!(
        classic.window_corner_radius,
        eframe::egui::CornerRadius::same(3)
    );

    let lc = theme::ui_colors(&light);
    let dc = theme::ui_colors(&dark);
    assert_eq!(lc.surface, Color32::WHITE);
    assert_eq!(dc.surface, Color32::from_rgb(0x1D, 0x25, 0x32));
    assert_eq!(lc.warning, light.warn_fg_color);
    assert_eq!(dc.error, dark.error_fg_color);
    assert_ne!(lc.accent, dc.accent);
    assert_eq!(lc.lcd_fg, Color32::from_rgb(0x5B, 0xEB, 0x5B));
    assert_eq!(dc.lcd_fg, Color32::from_rgb(0x62, 0xF2, 0x62));
}

#[test]
fn apply_theme_resolves_system_and_skin() {
    let ctx = eframe::egui::Context::default();
    assert!(theme::apply_theme(
        &ctx,
        ThemePreference::Dark,
        Some(Theme::Light),
        theme::Skin::Modern,
    ));
    assert_eq!(ctx.theme(), Theme::Dark);
    let modern_spacing = ctx.global_style().spacing.item_spacing;

    assert!(!theme::apply_theme(
        &ctx,
        ThemePreference::System,
        Some(Theme::Light),
        theme::Skin::Chrome,
    ));
    assert_eq!(ctx.theme(), Theme::Light);
    assert_eq!(
        ctx.style_of(Theme::Light).visuals.panel_fill,
        Color32::from_rgb(0x6E, 0x72, 0x7A)
    );
    let classic_spacing = ctx.global_style().spacing.item_spacing;
    assert_ne!(classic_spacing, modern_spacing);

    assert!(theme::apply_theme(
        &ctx,
        ThemePreference::System,
        Some(Theme::Light),
        theme::Skin::WinampClassic,
    ));
    assert_eq!(ctx.theme(), Theme::Dark);
    assert_eq!(
        ctx.style_of(Theme::Light).visuals.panel_fill,
        Color32::from_rgb(0x2E, 0x35, 0x40)
    );

    assert!(!theme::apply_theme(
        &ctx,
        ThemePreference::Dark,
        Some(Theme::Dark),
        theme::Skin::Audacity,
    ));
    assert_eq!(ctx.theme(), Theme::Light);

    assert!(theme::apply_theme(
        &ctx,
        ThemePreference::System,
        Some(Theme::Dark),
        theme::Skin::WinampMidnight,
    ));
    assert_eq!(ctx.theme(), Theme::Dark);
    assert_eq!(
        ctx.style_of(Theme::Dark).visuals.panel_fill,
        Color32::from_rgb(0x23, 0x2A, 0x33)
    );

    assert!(theme::apply_theme(
        &ctx,
        ThemePreference::Light,
        Some(Theme::Light),
        theme::Skin::Xmms,
    ));
    assert_eq!(ctx.theme(), Theme::Dark);
    assert_eq!(
        ctx.style_of(Theme::Dark).visuals.panel_fill,
        Color32::from_rgb(0x3D, 0x46, 0x4D)
    );

    assert!(!theme::apply_theme(
        &ctx,
        ThemePreference::Light,
        Some(Theme::Dark),
        theme::Skin::Modern,
    ));
    assert_eq!(ctx.theme(), Theme::Light);
}
