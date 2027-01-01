mod common;

use common::Sandbox;
use soundgiraffe::dsp::MixerConfig;
use soundgiraffe::id3;
use soundgiraffe::library;
use soundgiraffe::settings::Settings;
use soundgiraffe::skins::{SkinPack, SkinPalette};
use soundgiraffe::sync::NowPlaying;
use soundgiraffe::web;
use std::path::Path;

fn sample_skin(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tools/skins")
        .join(name)
}

#[test]
fn load_generated_demo_wsz() {
    let path = sample_skin("soundgiraffe-demo.wsz");
    let pack = SkinPack::load(&path).expect("load generated demo skin");

    assert_eq!(pack.palette.name, "SoundGiraffe Classic");
    assert_eq!(pack.palette.author, "SoundGiraffe Contributors");
    assert_eq!(pack.palette.lcd_bg, "#0A120A");
    assert_eq!(pack.palette.lcd_fg, "#5BEB5B");
    assert_eq!(pack.source, path);

    let main = pack.bitmap("MAIN.BMP").expect("MAIN.BMP present");
    assert_eq!(main.width(), 275);
    assert_eq!(main.height(), 116);
    assert_eq!(pack.bitmaps.len(), 4);
    for name in ["EQMAIN.BMP", "PLAYPAUS.BMP", "POSBAR.BMP"] {
        assert!(pack.bitmap(name).is_some(), "{name} missing");
    }
}

#[test]
fn skin_palette_json_round_trip() {
    let sgskin = sample_skin("soundgiraffe-classic.sgskin");
    let pack = SkinPack::load(&sgskin).expect("load generated palette");
    let palette: SkinPalette = pack.palette.clone();
    let json = serde_json::to_string_pretty(&palette).unwrap();
    let decoded: SkinPalette = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, palette);
    assert_eq!(pack.to_json().unwrap(), json);
    assert_eq!(
        decoded.color("accent"),
        SkinPalette::from_hex("#7AD86E").unwrap()
    );
    assert!(!decoded.dark);

    let midnight_path = sample_skin("soundgiraffe-demo.wsz");
    let wsz = SkinPack::load(&midnight_path).unwrap();
    let round_tripped: SkinPalette = serde_json::from_str(&wsz.to_json().unwrap()).unwrap();
    assert_eq!(round_tripped, wsz.palette);
}

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7f) as u8,
        ((n >> 14) & 0x7f) as u8,
        ((n >> 7) & 0x7f) as u8,
        (n & 0x7f) as u8,
    ]
}

fn frame(id: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(id.as_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(payload);
    out
}

fn unsynced_tag24(frames: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = frames.iter().flatten().copied().collect();
    let mut out = vec![b'I', b'D', b'3', 4, 0, 0x02];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out
}

#[test]
fn id3v2_unsynchronisation_edge_cases() {
    // Consecutive 0xFF 0x00 pairs collapse each filler byte; 0xFF 0xFE and a
    // trailing 0xFF are not sync patterns and must survive untouched.
    let payload = b"\x00A\xFF\x00\xFF\x00B\xFF\xFE\xFF";
    let tag = unsynced_tag24(&[frame("TIT2", payload), frame("TPE1", b"\x00C\xFF\x00")]);
    let parsed = id3::parse_id3v2(&tag).unwrap();
    assert_eq!(parsed.version, (4, 0));
    assert_eq!(
        parsed.title.as_deref(),
        Some("A\u{FF}\u{FF}B\u{FF}\u{FE}\u{FF}")
    );
    assert_eq!(parsed.artist.as_deref(), Some("C\u{FF}"));

    // 0xFF 0x00 0x00 removes only the immediate filler byte.
    let extra = unsynced_tag24(&[frame("TALB", b"\x00X\xFF\x00\x00Y")]);
    assert_eq!(
        id3::parse_id3v2(&extra).unwrap().album.as_deref(),
        Some("X\u{FF}\0Y")
    );

    // Without the unsynchronisation flag, 0xFF 0x00 stays as two bytes.
    let mut plain = vec![b'I', b'D', b'3', 4, 0, 0];
    let body = frame("TIT2", payload);
    plain.extend_from_slice(&syncsafe(body.len()));
    plain.extend_from_slice(&body);
    assert_eq!(
        id3::parse_id3v2(&plain).unwrap().title.as_deref(),
        Some("A\u{FF}\0\u{FF}\0B\u{FF}\u{FE}\u{FF}")
    );
}

#[test]
fn format_duration_over_one_hour() {
    assert_eq!(library::format_duration(0), "0:00");
    assert_eq!(library::format_duration(59_999), "0:59");
    assert_eq!(library::format_duration(60_000), "1:00");
    assert_eq!(library::format_duration(3_600_000), "1:00:00");
    assert_eq!(library::format_duration(3_661_000), "1:01:01");
    assert_eq!(library::format_duration(12_345_678), "3:25:45");
}

#[test]
fn now_playing_json_round_trip() {
    let now = NowPlaying {
        track_id: "0123456789abcdef".into(),
        title: "Morning Song".into(),
        artist: "Giraffe Quartet".into(),
        album: "Savanna".into(),
        position_ms: 125_000,
        duration_ms: 240_500,
        playing: true,
        source: "library".into(),
    };
    let json = serde_json::to_string(&now).unwrap();
    let decoded: NowPlaying = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.track_id, now.track_id);
    assert_eq!(decoded.title, now.title);
    assert_eq!(decoded.artist, now.artist);
    assert_eq!(decoded.album, now.album);
    assert_eq!(decoded.position_ms, 125_000);
    assert_eq!(decoded.duration_ms, 240_500);
    assert!(decoded.playing);
    assert_eq!(decoded.source, "library");

    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["position_ms"], 125_000);
    assert_eq!(value["playing"], true);
    let defaults: NowPlaying = serde_json::from_str("{}").unwrap();
    assert_eq!(defaults.duration_ms, 0);
    assert!(!defaults.playing);
}

#[test]
fn mixer_presets_applied_to_settings() {
    let _sb = Sandbox::new("advanced-mixer");
    let path = _sb.path("settings.txt");
    for name in MixerConfig::PRESET_NAMES {
        let bands = MixerConfig::preset(name).expect("preset exists");
        let mut settings = Settings::default();
        settings.eq_enabled = true;
        settings.eq_bands = bands;
        settings.preamp_db = -2.0;
        settings.balance = 0.15;
        settings.crossfade_secs = 3;
        settings.save(&path).unwrap();

        let reloaded = Settings::load(&path);
        let cfg = MixerConfig::from_settings(&reloaded);
        assert!(cfg.eq_enabled);
        assert_eq!(
            cfg.eq_bands, bands,
            "preset {name} changed across save/load"
        );
        assert_eq!(cfg.preamp_db, -2.0);
        assert_eq!(cfg.balance, 0.15);
        assert_eq!(cfg.crossfade_secs, 3);
    }
    assert_eq!(MixerConfig::preset("unknown"), None);
}

#[test]
fn plain_lyrics_with_timestamped_lrc() {
    let lrc = concat!(
        "[ar:Test Artist]\n",
        "[ti:Long Road]\n",
        "[00:01.20]First line\n",
        "[00:03.00][01:12.50]Refrain\n",
        "[01:15.00]Last line\n",
        "\n",
    );
    assert_eq!(web::plain_lyrics(lrc), "First line\nRefrain\nLast line");
    assert_eq!(web::plain_lyrics("[00:01.00]\n[00:02.00]   \n"), "");
}
