mod common;

use common::Sandbox;
use eframe::egui::{Color32, Visuals};
use soundgiraffe::app::SoundGiraffeApp;
use soundgiraffe::audio::PlaybackStatus;
use soundgiraffe::library::{Library, track_id};
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::settings::{self, Settings};
use soundgiraffe::skins::{SkinPack, SkinPalette};
use soundgiraffe::theme::{self, Skin};

fn sandbox(name: &str, settings_text: &str) -> Sandbox {
    let mut sb = Sandbox::new(name);
    let path = sb.path("settings.txt");
    std::fs::write(&path, settings_text).expect("write settings");
    sb.set_var("SG_SETTINGS", &path);
    sb
}

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7F) as u8,
        ((n >> 14) & 0x7F) as u8,
        ((n >> 7) & 0x7F) as u8,
        (n & 0x7F) as u8,
    ]
}

fn id3_frame(id: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(id.as_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(payload);
    out
}

fn text_frame(id: &str, text: &str) -> Vec<u8> {
    let mut payload = vec![0];
    payload.extend_from_slice(text.as_bytes());
    id3_frame(id, &payload)
}

fn id3v23(frames: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = frames.iter().flatten().copied().collect();
    let mut out = vec![b'I', b'D', b'3', 3, 0, 0];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out
}

fn mp3_bytes(title: &str, artist: &str, album: &str) -> Vec<u8> {
    let tag = id3v23(&[
        text_frame("TIT2", title),
        text_frame("TPE1", artist),
        text_frame("TALB", album),
    ]);
    let mut out = tag;
    let mut mpeg_frame = vec![0u8; 417];
    mpeg_frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    for _ in 0..4 {
        out.extend_from_slice(&mpeg_frame);
    }
    out
}

#[test]
fn default_construction_loads_sandboxed_settings() {
    let sb = sandbox(
        "app-default",
        "skin\twinamp-midnight\nvolume\t0.4\nshuffle\t1\n",
    );
    assert_eq!(settings::path_from_env(), sb.path("settings.txt"));
    assert_eq!(Library::path(), sb.path("library.json"));
    assert_eq!(RadioLibrary::path(), sb.path("radio.json"));

    let app = SoundGiraffeApp::default();
    assert_eq!(app.settings, Settings::load(&sb.path("settings.txt")));
    assert_eq!(app.settings.skin, "winamp-midnight");
    assert!((app.settings.volume - 0.4).abs() < f32::EPSILON);
    assert!(app.settings.shuffle);

    // default() leaves skin_name/skin_pack at their built-in values; init() is
    // what applies settings.skin.
    assert_eq!(app.skin_name, "modern");
    assert_eq!(app.skin_pack.palette, SkinPalette::winamp_classic());
    assert!(app.skin_pack.bitmaps.is_empty());
    assert!(app.skin_pack.source.as_os_str().is_empty());
    assert_eq!(app.current_skin(), Skin::Modern);
    assert!(!app.is_winamp());

    assert!(app.library.lock().unwrap().tracks.is_empty());
    assert_eq!(app.audio.status(), PlaybackStatus::Stopped);
    assert!(app.now_playing.lock().unwrap().track_id.is_empty());
}

#[test]
fn skin_name_and_skin_pack_drive_current_skin() {
    let _sb = sandbox("app-skin", "");
    let mut app = SoundGiraffeApp::default();

    for skin in Skin::ALL {
        app.skin_name = skin.as_str().to_string();
        assert_eq!(app.current_skin(), skin);
        assert_eq!(app.is_winamp(), skin.is_classic());
    }

    app.skin_name = "custom-pack".to_string();
    assert_eq!(app.current_skin(), Skin::WinampClassic);
    assert!(app.is_winamp());

    app.skin_pack = SkinPack::builtin(SkinPalette::winamp_midnight());
    app.skin_name = "winamp-midnight".to_string();
    assert_eq!(app.current_skin(), Skin::WinampMidnight);
    assert!(app.is_winamp());
    assert_eq!(app.skin_pack.palette, SkinPalette::winamp_midnight());
    assert_eq!(app.skin_pack.palette.name, "Winamp Midnight");
}

#[test]
fn skin_parsing_and_metadata() {
    assert_eq!(Skin::ALL.len(), 6);
    assert_eq!(Skin::from_str("modern"), Skin::Modern);
    assert_eq!(Skin::from_str("chrome"), Skin::Chrome);
    assert_eq!(Skin::from_str("winamp-classic"), Skin::WinampClassic);
    assert_eq!(Skin::from_str("winamp-90s"), Skin::WinampClassic);
    assert_eq!(Skin::from_str("winamp-midnight"), Skin::WinampMidnight);
    assert_eq!(Skin::from_str("xmms"), Skin::Xmms);
    assert_eq!(Skin::from_str("audacity"), Skin::Audacity);
    assert_eq!(Skin::from_str(""), Skin::WinampClassic);
    assert_eq!(Skin::from_str("unknown"), Skin::WinampClassic);

    assert_eq!(Skin::Modern.as_str(), "modern");
    assert_eq!(Skin::Chrome.as_str(), "chrome");
    assert_eq!(Skin::WinampClassic.as_str(), "winamp-classic");
    assert_eq!(Skin::WinampMidnight.as_str(), "winamp-midnight");
    assert_eq!(Skin::Xmms.as_str(), "xmms");
    assert_eq!(Skin::Audacity.as_str(), "audacity");
    assert_eq!(Skin::Modern.label(), "Modern");
    assert_eq!(Skin::Chrome.label(), "Chrome");
    assert_eq!(Skin::WinampClassic.label(), "Winamp Classic");
    assert_eq!(Skin::WinampMidnight.label(), "Winamp Midnight");
    assert_eq!(Skin::Xmms.label(), "XMMS");
    assert_eq!(Skin::Audacity.label(), "Audacity");
    assert!(!Skin::Modern.is_classic());
    assert!(Skin::Chrome.is_classic());
    assert!(Skin::WinampClassic.is_classic());
    assert!(Skin::WinampMidnight.is_classic());
    assert!(Skin::Xmms.is_classic());
    assert!(Skin::Audacity.is_classic());

    for skin in Skin::ALL {
        assert_eq!(Skin::from_str(skin.as_str()), skin);
        assert_eq!(skin.is_classic(), skin != Skin::Modern);
        assert!(!skin.label().is_empty());
    }
}

#[test]
fn scan_and_persist_library_write_only_to_sandbox() {
    let sb = sandbox("app-scan", "");
    let music = sb.dir.join("music");
    std::fs::create_dir_all(&music).expect("create music dir");
    let first = music.join("01.mp3");
    let second = music.join("02.mp3");
    std::fs::write(
        &first,
        mp3_bytes("Neon Sunrise", "Aurora Field", "Night Drive"),
    )
    .expect("write first track");
    std::fs::write(
        &second,
        mp3_bytes("Cold Static", "Aurora Field", "Night Drive"),
    )
    .expect("write second track");

    let mut app = SoundGiraffeApp::default();
    app.scan(vec![music.to_string_lossy().into_owned()]);
    let first_id = track_id(&first.to_string_lossy());

    {
        let lib = app.library.lock().unwrap();
        assert_eq!(lib.tracks.len(), 2);
        assert_eq!(lib.folders, vec![music.to_string_lossy().into_owned()]);
        let track = lib.track_by_id(&first_id).expect("first track");
        assert_eq!(track.title, "Neon Sunrise");
        assert_eq!(track.artist, "Aurora Field");
        assert_eq!(track.album, "Night Drive");
    }
    assert!(Library::path().is_file());
    assert_eq!(Library::load(&Library::path()).tracks.len(), 2);

    app.library
        .lock()
        .unwrap()
        .track_by_id_mut(&first_id)
        .expect("first track")
        .rating = 5;
    app.persist_library();
    assert_eq!(
        Library::load(&Library::path())
            .track_by_id(&first_id)
            .expect("persisted first track")
            .rating,
        5
    );

    std::fs::remove_file(&second).expect("remove second track");
    app.scan(Vec::new());
    assert_eq!(app.library.lock().unwrap().tracks.len(), 1);
    assert_eq!(Library::load(&Library::path()).tracks.len(), 1);
}

#[test]
fn set_queue_marks_selected_track_as_played() {
    let sb = sandbox("app-queue", "");
    let music = sb.dir.join("queue-music");
    std::fs::create_dir_all(&music).expect("create queue music dir");
    let first = music.join("a.mp3");
    let second = music.join("b.mp3");
    std::fs::write(&first, mp3_bytes("First Song", "Artist", "Album")).expect("write first track");
    std::fs::write(&second, mp3_bytes("Second Song", "Artist", "Album"))
        .expect("write second track");

    let mut app = SoundGiraffeApp::default();
    app.settings.fetch_art_and_lyrics = false;
    app.scan(vec![music.to_string_lossy().into_owned()]);
    let first_id = track_id(&first.to_string_lossy());
    let second_id = track_id(&second.to_string_lossy());

    app.set_queue(Vec::new(), 5);
    assert!(app.now_playing.lock().unwrap().track_id.is_empty());
    assert_eq!(
        app.library
            .lock()
            .unwrap()
            .track_by_id(&first_id)
            .expect("first track")
            .play_count,
        0
    );

    // Out-of-range start clamps to the last entry.
    app.set_queue(vec![first_id.clone(), second_id.clone()], 99);
    {
        let lib = app.library.lock().unwrap();
        assert_eq!(lib.track_by_id(&first_id).unwrap().play_count, 0);
        let selected = lib.track_by_id(&second_id).unwrap();
        assert_eq!(selected.play_count, 1);
        assert!(selected.last_played > 0);
    }
    assert_eq!(
        Library::load(&Library::path())
            .track_by_id(&second_id)
            .unwrap()
            .play_count,
        1
    );

    app.set_queue(vec![first_id.clone(), second_id.clone()], 0);
    {
        let lib = app.library.lock().unwrap();
        assert_eq!(lib.track_by_id(&first_id).unwrap().play_count, 1);
        assert_eq!(lib.track_by_id(&second_id).unwrap().play_count, 1);
    }

    app.set_queue(vec!["missing-id".to_string()], 0);
    assert_eq!(
        app.library
            .lock()
            .unwrap()
            .track_by_id(&first_id)
            .unwrap()
            .play_count,
        1
    );
}

#[test]
fn mix_colors_interpolates_channels() {
    let a = Color32::from_rgb(0x00, 0x40, 0xFF);
    let b = Color32::from_rgb(0xFF, 0xC0, 0x00);
    assert_eq!(theme::mix_colors(a, b, 0.0), a);
    assert_eq!(theme::mix_colors(a, b, 1.0), b);
    assert_eq!(
        theme::mix_colors(a, b, 0.5),
        Color32::from_rgb(0x80, 0x80, 0x80)
    );
}

#[test]
fn classic_colors_for_builtin_and_custom_palettes() {
    let chrome = theme::classic_colors(&SkinPalette::winamp_classic());
    assert_eq!(chrome.chrome, Color32::from_rgb(0x6E, 0x72, 0x7A));
    assert_eq!(chrome.panel, Color32::from_rgb(0x8A, 0x8F, 0x98));
    assert_eq!(chrome.bevel_light, Color32::from_rgb(0xC8, 0xCE, 0xD8));
    assert_eq!(chrome.bevel_dark, Color32::from_rgb(0x36, 0x39, 0x40));
    assert_eq!(chrome.titlebar, Color32::from_rgb(0x46, 0x50, 0x5E));
    assert_eq!(chrome.titlebar_text, Color32::WHITE);
    assert_eq!(chrome.lcd_bg, Color32::from_rgb(0x0A, 0x12, 0x0A));
    assert_eq!(chrome.lcd_fg, Color32::from_rgb(0x5B, 0xEB, 0x5B));
    assert_eq!(chrome.text, Color32::from_rgb(0xF2, 0xF2, 0xEE));
    assert_eq!(chrome.led_off, Color32::from_rgb(0x24, 0x34, 0x24));

    let winamp = theme::classic_colors(&theme::classic_palette(Skin::WinampClassic));
    assert_eq!(winamp.chrome, Color32::from_rgb(0x2E, 0x35, 0x40));
    assert_eq!(winamp.panel, Color32::from_rgb(0x20, 0x27, 0x32));
    assert_eq!(winamp.bevel_light, Color32::from_rgb(0x62, 0x6F, 0x80));
    assert_eq!(winamp.bevel_dark, Color32::from_rgb(0x0C, 0x10, 0x16));
    assert_eq!(winamp.titlebar, Color32::from_rgb(0x1B, 0x2E, 0x52));
    assert_eq!(winamp.titlebar_text, Color32::from_rgb(0xE8, 0xF0, 0xFF));
    assert_eq!(winamp.lcd_bg, Color32::from_rgb(0x00, 0x0C, 0x00));
    assert_eq!(winamp.lcd_fg, Color32::from_rgb(0x00, 0xFF, 0x00));
    assert_eq!(winamp.text, Color32::from_rgb(0xE6, 0xED, 0xF5));
    assert_eq!(winamp.led_off, Color32::from_rgb(0x1F, 0x2A, 0x24));

    let midnight = theme::classic_colors(&SkinPalette::winamp_midnight());
    assert_eq!(midnight.chrome, Color32::from_rgb(0x2E, 0x35, 0x40));
    assert_eq!(midnight.panel, Color32::from_rgb(0x28, 0x2F, 0x3A));
    assert_eq!(midnight.bevel_light, Color32::from_rgb(0xC0, 0xC5, 0xCC));
    assert_eq!(midnight.bevel_dark, Color32::from_rgb(0x29, 0x2B, 0x2F));
    assert_eq!(midnight.titlebar, Color32::from_rgb(0x2C, 0x3B, 0x5A));
    assert_eq!(midnight.titlebar_text, Color32::WHITE);
    assert_eq!(midnight.lcd_bg, Color32::from_rgb(0x08, 0x10, 0x0B));
    assert_eq!(midnight.lcd_fg, Color32::from_rgb(0x62, 0xF2, 0xA2));
    assert_eq!(midnight.text, Color32::from_rgb(0xE6, 0xED, 0xF5));
    assert_eq!(midnight.led_off, Color32::from_rgb(0x1C, 0x24, 0x1E));

    let mut custom = SkinPalette::winamp_classic();
    custom.chrome = "#102030".into();
    custom.lcd_fg = "#AABBCC".into();
    let derived = theme::classic_colors(&custom);
    assert_eq!(
        derived.chrome,
        theme::mix_colors(
            custom.color("raised"),
            Color32::from_rgb(0xB8, 0xB8, 0xB8),
            0.35
        )
    );
    assert_eq!(derived.lcd_fg, Color32::from_rgb(0xAA, 0xBB, 0xCC));
    assert_ne!(derived, chrome);
    assert_ne!(derived, winamp);
}

#[test]
fn classic_colors_round_trip_through_visuals() {
    let mut palettes: Vec<SkinPalette> = Skin::ALL
        .iter()
        .map(|s| theme::classic_palette(*s))
        .collect();
    palettes.push(SkinPalette::winamp_midnight());
    for palette in palettes {
        let expected = theme::classic_colors(&palette);
        let visuals: Visuals = theme::classic_visuals(&palette);
        assert_eq!(visuals.dark_mode, palette.dark);
        let recovered = theme::classic_colors_from_visuals(&visuals);
        assert_eq!(recovered.chrome, expected.chrome);
        assert_eq!(recovered.panel, expected.panel);
        assert_eq!(recovered.bevel_light, expected.bevel_light);
        assert_eq!(recovered.bevel_dark, expected.bevel_dark);
        assert_eq!(recovered.titlebar, expected.titlebar);
        assert_eq!(recovered.lcd_bg, expected.lcd_bg);
        assert_eq!(recovered.lcd_fg, expected.lcd_fg);
        assert_eq!(recovered.text, expected.text);
    }
}
