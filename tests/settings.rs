mod common;

use common::Sandbox;
use soundgiraffe::settings::{self, EQ_BANDS_HZ, Settings};

#[test]
fn round_trip_all_fields() {
    let sb = Sandbox::new("settings");
    let path = sb.path("settings.txt");
    let mut s = Settings::default();
    s.theme = "dark".into();
    s.skin = "winamp-midnight".into();
    s.volume = 0.42;
    s.shuffle = true;
    s.repeat = "one".into();
    s.music_folders = vec!["/music/a".into(), "/music/b".into()];
    s.show_lyrics = false;
    s.fetch_art_and_lyrics = false;
    s.organize_pattern = "<Artist>/<Title>".into();
    s.sync_enabled = true;
    s.sync_port = 8123;
    s.sync_bind = "0.0.0.0".into();
    s.sync_token = "secret-token".into();
    s.eq_enabled = true;
    s.eq_bands = [0.0, 1.25, -3.5, 2.0, 0.0, 4.5, -1.0, 0.0, 0.75, -2.25];
    s.preamp_db = 3.5;
    s.balance = -0.4;
    s.crossfade_secs = 6;
    s.plugin_dirs = vec!["/plugins/one".into(), "/plugins/two".into()];
    s.window_w = 1280;
    s.window_h = 720;

    s.save(&path).unwrap();
    assert_eq!(Settings::load(&path), s);
}

#[test]
fn malformed_lines_fall_back_to_defaults() {
    let sb = Sandbox::new("settings-bad");
    let path = sb.path("malformed.txt");
    std::fs::write(
        &path,
        concat!(
            "# comment\n",
            "\n",
            "no separator here\n",
            "unknown_key\twhatever\n",
            "theme\tneon\n",
            "theme=light\n",
            "skin\twinamp-ultra\n",
            "volume\t2.5\n",
            "shuffle\tmaybe\n",
            "repeat\tsometimes\n",
            "music_folder\t\n",
            "music_folders=/music/valid\n",
            "show_lyrics\t0\n",
            "fetch_art_and_lyrics\tYES\n",
            "organize_pattern\t\n",
            "sync_enabled\ton\n",
            "sync_port\t0\n",
            "sync_port\t70000\n",
            "sync_port\t4784\n",
            "sync_bind\t\n",
            "eq_enabled\tfalse\n",
            "eq_band\t99,5.0\n",
            "eq_band\t3,99\n",
            "eq_band\tx,2.0\n",
            "eq_band\t3,-2.50\n",
            "preamp_db\t50\n",
            "balance\t2.0\n",
            "crossfade_secs\t999\n",
            "plugin_dir\t\n",
            "plugin_dir\t/plugins/valid\n",
            "window_w\tabc\n",
            "window_h\t800\n",
        ),
    )
    .unwrap();

    let s = Settings::load(&path);
    let d = Settings::default();
    assert_eq!(s.theme, "light");
    assert_eq!(s.skin, d.skin);
    assert_eq!(s.volume, d.volume);
    assert!(!s.shuffle);
    assert_eq!(s.repeat, d.repeat);
    assert_eq!(s.music_folders, vec!["/music/valid"]);
    assert!(!s.show_lyrics);
    assert!(s.fetch_art_and_lyrics);
    assert_eq!(s.organize_pattern, d.organize_pattern);
    assert!(s.sync_enabled);
    assert_eq!(s.sync_port, 4784);
    assert_eq!(s.sync_bind, d.sync_bind);
    assert!(!s.eq_enabled);
    assert_eq!(s.eq_bands[3], -2.5);
    assert_eq!(s.eq_bands[0], 0.0);
    assert_eq!(s.preamp_db, d.preamp_db);
    assert_eq!(s.balance, d.balance);
    assert_eq!(s.crossfade_secs, 12);
    assert_eq!(s.plugin_dirs, vec!["/plugins/valid"]);
    assert_eq!(s.window_w, 0);
    assert_eq!(s.window_h, 800);
}

#[test]
fn path_from_env_and_sync_token() {
    let mut sb = Sandbox::new("settings-env");
    let custom = sb.path("custom-settings.txt");
    sb.set_var("SG_SETTINGS", &custom);
    assert_eq!(settings::path_from_env(), custom);

    let mut s = Settings::default();
    assert!(settings::ensure_sync_token(&mut s));
    assert!(s.sync_token.starts_with("sg-"));
    let token = s.sync_token.clone();
    assert!(!settings::ensure_sync_token(&mut s));
    assert_eq!(s.sync_token, token);
}

#[test]
fn sync_bind_address_and_eq_bands() {
    assert_eq!(EQ_BANDS_HZ.len(), 10);
    let mut s = Settings::default();
    assert_eq!(s.sync_bind_address(), "127.0.0.1");
    s.sync_enabled = true;
    assert_eq!(s.sync_bind_address(), "0.0.0.0");
    s.sync_bind = "::".into();
    assert_eq!(s.sync_bind_address(), "::");
}
