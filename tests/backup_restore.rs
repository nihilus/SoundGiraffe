mod common;

use common::Sandbox;
use soundgiraffe::bookmarks::BookmarkStore;
use soundgiraffe::lastfm::{self, LastFmConfig};
use soundgiraffe::library::{
    self, AutoPlaylist, BACKUP_FORMAT, BACKUP_VERSION, Library, Playlist, Track, track_id,
};
use soundgiraffe::paths;
use soundgiraffe::radio::{RadioLibrary, Station};
use soundgiraffe::session::{self, SessionState};
use soundgiraffe::settings::{self, Settings};
use std::path::Path;

const SYNC_TOKEN: &str = "sync-token-do-not-leak";
const LASTFM_API_SECRET: &str = "lastfm-secret-do-not-leak";
const LASTFM_SESSION_KEY: &str = "lastfm-session-do-not-leak";

struct Fixture {
    library: Library,
    radio: RadioLibrary,
    settings: Settings,
    session: SessionState,
    bookmarks: BookmarkStore,
    lastfm: LastFmConfig,
}

fn synthetic_track(path: String, title: &str, artist: &str, rating: u8) -> Track {
    Track {
        id: track_id(&path),
        path,
        title: title.into(),
        artist: artist.into(),
        album_artist: artist.into(),
        album: "Night Drive".into(),
        genre: "Ambient".into(),
        year: 2021,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 4_096,
        rating,
        play_count: 3,
        last_played: 1_700_000_000,
        lyrics: "Saved lyrics".into(),
        comment: String::new(),
        cover_path: None,
    }
}

/// Write every backup-covered config file through its real save method.
fn seed(sb: &mut Sandbox, dir_name: &str) -> Fixture {
    let dir = sb.path(dir_name);
    std::fs::create_dir_all(&dir).unwrap();
    sb.set_var("SG_CONFIG_DIR", &dir);
    sb.remove_var("SG_SETTINGS");

    let alpha = synthetic_track(
        dir.join("music/Alpha.mp3").to_string_lossy().into_owned(),
        "Alpha",
        "Aurora Field",
        5,
    );
    let beta = synthetic_track(
        dir.join("music/Beta.mp3").to_string_lossy().into_owned(),
        "Beta",
        "Boreal",
        3,
    );
    let library = Library {
        tracks: vec![alpha.clone(), beta.clone()],
        playlists: vec![
            Playlist {
                id: "pl-static".into(),
                name: "Road Trip".into(),
                track_ids: vec![alpha.id.clone(), beta.id.clone()],
                auto: None,
            },
            Playlist {
                id: "pl-auto".into(),
                name: "Top Rated".into(),
                track_ids: Vec::new(),
                auto: Some(AutoPlaylist {
                    artist_contains: "aurora".into(),
                    min_rating: 4,
                    ..AutoPlaylist::default()
                }),
            },
        ],
        folders: vec![dir.join("music").to_string_lossy().into_owned()],
    };
    library.save(&Library::path()).unwrap();

    let jazz = Station::new("Local Jazz", "https://example.invalid/jazz", "Jazz", "SE");
    let radio = RadioLibrary {
        stations: vec![jazz.clone()],
        favorites: vec![jazz.id.clone()],
    };
    radio.save(&RadioLibrary::path()).unwrap();

    let settings = Settings {
        theme: "dark".into(),
        skin: "winamp-classic".into(),
        volume: 0.42,
        shuffle: true,
        repeat: "one".into(),
        music_folders: vec!["/music".into()],
        sync_enabled: true,
        sync_port: 4799,
        sync_token: SYNC_TOKEN.into(),
        ..Settings::default()
    };
    settings.save(&settings::path_from_env()).unwrap();

    let session = SessionState {
        queue: vec![alpha.id.clone(), beta.id.clone()],
        queue_pos: 1,
        view: "playlists".into(),
        sort: "rating".into(),
        selected: vec![beta.id.clone()],
        radio_only_favorites: true,
        ..SessionState::default()
    };
    session::save(&session::path(), &session).unwrap();

    let mut bookmarks = BookmarkStore::default();
    bookmarks.add(&alpha.id, "Intro", 12_345);
    bookmarks.add(&beta.id, "Chorus", 67_890);
    bookmarks.save(&BookmarkStore::path()).unwrap();

    let lastfm = LastFmConfig {
        api_key: "lastfm-api-key".into(),
        api_secret: LASTFM_API_SECRET.into(),
        session_key: LASTFM_SESSION_KEY.into(),
        username: "listener".into(),
        enabled: true,
    };
    lastfm.save().unwrap();

    Fixture {
        library,
        radio,
        settings,
        session,
        bookmarks,
        lastfm,
    }
}

fn assert_restored(dir: &Path, fixture: &Fixture, with_secrets: bool) {
    assert_eq!(paths::config_dir(), dir);

    let library = Library::load(&Library::path());
    assert_eq!(library, fixture.library);
    assert_eq!(library.tracks.len(), 2);
    assert_eq!(library.playlists[0].auto, None);
    assert!(library.playlists[1].auto.is_some());
    assert_eq!(
        library.playlist_track_ids(&library.playlists[1]),
        vec![fixture.library.tracks[0].id.clone()]
    );

    assert_eq!(RadioLibrary::load(&RadioLibrary::path()), fixture.radio);
    assert_eq!(
        BookmarkStore::load(&BookmarkStore::path()),
        fixture.bookmarks
    );

    let session = session::load(&session::path());
    assert_eq!(session.queue, fixture.session.queue);
    assert_eq!(session.queue_pos, fixture.session.queue_pos);
    assert_eq!(session.view, fixture.session.view);
    assert_eq!(session.sort, fixture.session.sort);
    assert_eq!(session.selected, fixture.session.selected);
    assert_eq!(
        session.radio_only_favorites,
        fixture.session.radio_only_favorites
    );

    let settings = Settings::load(&settings::path_from_env());
    assert_eq!(settings.theme, fixture.settings.theme);
    assert_eq!(settings.volume, fixture.settings.volume);
    assert_eq!(settings.sync_port, fixture.settings.sync_port);
    assert_eq!(settings.sync_enabled, fixture.settings.sync_enabled);
    if with_secrets {
        assert_eq!(settings.sync_token, SYNC_TOKEN);
        assert_eq!(LastFmConfig::load(), fixture.lastfm);
    } else {
        assert!(settings.sync_token.is_empty());
        assert!(!lastfm::config_path().exists());
        let settings_text = std::fs::read_to_string(settings::path_from_env()).unwrap();
        assert!(!settings_text.contains("sync_token"));
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let text = std::fs::read_to_string(&path).unwrap();
                for secret in [SYNC_TOKEN, LASTFM_API_SECRET, LASTFM_SESSION_KEY] {
                    assert!(
                        !text.contains(secret),
                        "secret leaked into {}",
                        path.display()
                    );
                }
            }
        }
    }
}

#[test]
fn backup_without_secrets_round_trips_into_a_fresh_config_dir() {
    let mut sb = Sandbox::new("backup-clean");
    let fixture = seed(&mut sb, "source");

    let backup_path = sb.path("backup-clean.json");
    let backup = library::create_backup(&backup_path, false).unwrap();
    let raw = std::fs::read_to_string(&backup_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();

    assert_eq!(backup.format, BACKUP_FORMAT);
    assert_eq!(backup.version, BACKUP_VERSION);
    assert_eq!(BACKUP_VERSION, 1);
    assert_eq!(json["format"].as_str(), Some(BACKUP_FORMAT));
    assert_eq!(json["version"].as_u64(), Some(1));
    assert_eq!(backup.library, fixture.library);
    assert_eq!(backup.radio, fixture.radio);
    assert_eq!(json["library"]["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(json["library"]["playlists"].as_array().unwrap().len(), 2);
    assert!(json["radio"]["favorites"].is_array());

    let settings_text = json["settings"].as_str().expect("settings included");
    assert!(settings_text.contains("theme\tdark"));
    assert!(!settings_text.contains("sync_token"));
    assert!(!settings_text.contains(SYNC_TOKEN));
    assert!(json["session"].is_string());
    assert!(json["bookmarks"].is_string());
    assert!(backup.lastfm.is_none());
    assert!(json["lastfm"].is_null());
    for secret in [SYNC_TOKEN, LASTFM_API_SECRET, LASTFM_SESSION_KEY] {
        assert!(!raw.contains(secret), "secret in backup: {secret}");
    }

    let restored_dir = sb.path("restored-clean");
    std::fs::create_dir_all(&restored_dir).unwrap();
    sb.set_var("SG_CONFIG_DIR", &restored_dir);
    assert!(!Library::path().exists());

    library::restore_backup(&backup_path).unwrap();
    assert_restored(&restored_dir, &fixture, false);
}

#[test]
fn backup_with_secrets_restores_lastfm_and_sync_token() {
    let mut sb = Sandbox::new("backup-secrets");
    let fixture = seed(&mut sb, "source");

    let backup_path = sb.path("backup-secrets.json");
    let backup = library::create_backup(&backup_path, true).unwrap();
    let raw = std::fs::read_to_string(&backup_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();

    assert_eq!(backup.format, BACKUP_FORMAT);
    assert_eq!(backup.version, BACKUP_VERSION);
    assert_eq!(json["format"].as_str(), Some(BACKUP_FORMAT));
    assert_eq!(json["version"].as_u64(), Some(1));
    let lastfm_text = json["lastfm"].as_str().expect("lastfm included");
    assert_eq!(backup.lastfm.as_deref(), Some(lastfm_text));
    assert_eq!(
        serde_json::from_str::<LastFmConfig>(lastfm_text).unwrap(),
        fixture.lastfm
    );
    assert!(json["settings"].as_str().unwrap().contains(SYNC_TOKEN));
    assert!(raw.contains(LASTFM_API_SECRET));
    assert!(raw.contains(LASTFM_SESSION_KEY));

    let restored_dir = sb.path("restored-secrets");
    std::fs::create_dir_all(&restored_dir).unwrap();
    sb.set_var("SG_CONFIG_DIR", &restored_dir);

    library::restore_backup(&backup_path).unwrap();
    assert_restored(&restored_dir, &fixture, true);
}

#[test]
fn restore_rejects_invalid_format_version_and_missing_file() {
    let mut sb = Sandbox::new("backup-invalid");
    seed(&mut sb, "source");

    let valid_path = sb.path("valid.json");
    library::create_backup(&valid_path, false).unwrap();
    let base: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&valid_path).unwrap()).unwrap();

    let restored_dir = sb.path("restored-invalid");
    std::fs::create_dir_all(&restored_dir).unwrap();
    sb.set_var("SG_CONFIG_DIR", &restored_dir);

    let mut bad_format = base.clone();
    bad_format["format"] = serde_json::Value::from("not-a-soundgiraffe-backup");
    let bad_format_path = sb.path("bad-format.json");
    std::fs::write(&bad_format_path, bad_format.to_string()).unwrap();
    let err = library::restore_backup(&bad_format_path).unwrap_err();
    assert!(err.contains("unsupported backup format"), "{err}");

    let mut bad_version = base;
    bad_version["version"] = serde_json::json!(BACKUP_VERSION + 1);
    let bad_version_path = sb.path("bad-version.json");
    std::fs::write(&bad_version_path, bad_version.to_string()).unwrap();
    let err = library::restore_backup(&bad_version_path).unwrap_err();
    assert!(err.contains("unsupported backup version"), "{err}");

    let missing = sb.path("missing.json");
    let err = library::restore_backup(&missing).unwrap_err();
    assert!(err.contains("cannot read backup"), "{err}");

    assert!(!Library::path().exists());
    assert!(!RadioLibrary::path().exists());
    assert!(!settings::path_from_env().exists());
    assert!(!session::path().exists());
    assert!(!BookmarkStore::path().exists());
    assert!(!lastfm::config_path().exists());
}
