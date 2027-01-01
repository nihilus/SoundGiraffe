mod common;

use common::Sandbox;
use soundgiraffe::audio::AudioEngine;
use soundgiraffe::dsp::MixerConfig;
use soundgiraffe::library::{AutoPlaylist, Library, Playlist, Track, track_id};
use soundgiraffe::radio::{RadioLibrary, Station};
use soundgiraffe::session::{self, SessionState};
use soundgiraffe::settings::{self, Settings};
use soundgiraffe::theme::{Pref, Skin, preference_from_str};

/// 16-bit mono PCM WAV with `samples` frames of silence.
fn wav_bytes(sample_rate: u32, samples: u16) -> Vec<u8> {
    let data_len = usize::from(samples) * 2;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    out.resize(out.len() + data_len, 0);
    out
}

fn synthetic_track(path: String, size_bytes: u64, artist: &str, album: &str, rating: u8) -> Track {
    let stem = std::path::Path::new(&path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();
    Track {
        id: track_id(&path),
        path,
        title: stem,
        artist: artist.into(),
        album_artist: artist.into(),
        album: album.into(),
        genre: "Ambient".into(),
        year: 2021,
        track: 1,
        disc: 1,
        duration_ms: 100,
        size_bytes,
        rating,
        play_count: 7,
        last_played: 1_700_000_000,
        lyrics: "Saved lyrics".into(),
        comment: String::new(),
        cover_path: None,
    }
}

#[test]
fn desktop_exit_and_reopen_restores_all_state() {
    let mut sb = Sandbox::new("persistence");
    let custom_settings = sb.path("settings.txt");
    sb.set_var("SG_SETTINGS", &custom_settings);

    let music_dir = sb.path("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let alpha_path = music_dir.join("Alpha.wav");
    let beta_path = music_dir.join("Beta.wav");
    let alpha_bytes = wav_bytes(8000, 800);
    let beta_bytes = wav_bytes(8000, 800);
    std::fs::write(&alpha_path, &alpha_bytes).unwrap();
    std::fs::write(&beta_path, &beta_bytes).unwrap();
    let alpha_path_s = alpha_path.to_string_lossy().into_owned();
    let beta_path_s = beta_path.to_string_lossy().into_owned();
    let alpha_id = track_id(&alpha_path_s);
    let beta_id = track_id(&beta_path_s);
    let music_dir_s = music_dir.to_string_lossy().into_owned();

    let eq_bands = [1.0, -2.0, 3.0, -1.5, 0.0, 2.5, -3.0, 1.5, -0.5, 2.0];
    let rules = AutoPlaylist {
        artist_contains: "aurora".into(),
        album_contains: "night".into(),
        genre_contains: "amb".into(),
        title_contains: "alpha".into(),
        min_rating: 4,
        year_from: 2000,
        year_to: 2025,
    };
    let playlists = vec![
        Playlist {
            id: "pl-favorites".into(),
            name: "Favorites".into(),
            track_ids: vec![alpha_id.clone()],
            auto: None,
        },
        Playlist {
            id: "pl-roadtrip".into(),
            name: "Road Trip".into(),
            track_ids: vec![beta_id.clone(), alpha_id.clone()],
            auto: None,
        },
        Playlist {
            id: "ap-top".into(),
            name: "Top Rated".into(),
            track_ids: Vec::new(),
            auto: Some(rules.clone()),
        },
    ];
    let mut radio = RadioLibrary::with_defaults();
    let extra_station = Station::new("Local Jazz", "https://example.invalid/jazz", "Jazz", "SE");
    radio.add(extra_station.clone());
    radio.toggle_favorite(&extra_station.id);
    let favorite_id = extra_station.id.clone();
    let existing_favorite = radio.favorites[0].clone();
    let session_state = SessionState {
        queue: vec![alpha_id.clone(), beta_id.clone()],
        queue_pos: 1,
        view: "playlists".into(),
        sort: "rating".into(),
        ascending: false,
        show_eq: true,
        show_playlist: false,
        show_visualizer: true,
        selected: vec![beta_id.clone()],
        radio_query: "jazz".into(),
        radio_tag: "smooth".into(),
        radio_only_favorites: true,
    };

    let settings_path = settings::path_from_env();
    let library_path = Library::path();
    let radio_path = RadioLibrary::path();
    let session_path = session::path();
    assert_eq!(settings_path, sb.path("settings.txt"));

    {
        let settings = Settings {
            theme: "dark".into(),
            skin: "winamp-classic".into(),
            volume: 0.42,
            shuffle: true,
            repeat: "one".into(),
            music_folders: vec!["/tmp/music".into()],
            show_lyrics: false,
            fetch_art_and_lyrics: false,
            organize_pattern: "<Artist>/<Title>".into(),
            sync_enabled: true,
            sync_port: 4799,
            sync_bind: "0.0.0.0".into(),
            sync_token: "persist-token".into(),
            eq_enabled: true,
            eq_bands,
            preamp_db: 2.5,
            balance: -0.2,
            crossfade_secs: 3,
            normalize: true,
            plugin_dirs: vec!["/tmp/plugins".into()],
            window_w: 1280,
            window_h: 720,
        };
        settings.save(&settings::path_from_env()).unwrap();

        let tracks = vec![
            synthetic_track(
                alpha_path_s.clone(),
                alpha_bytes.len() as u64,
                "Aurora Field",
                "Night Drive",
                5,
            ),
            synthetic_track(
                beta_path_s.clone(),
                beta_bytes.len() as u64,
                "Boreal",
                "Winter",
                3,
            ),
        ];
        let library = Library {
            tracks,
            playlists: playlists.clone(),
            folders: vec![music_dir_s.clone()],
        };
        library.save(&Library::path()).unwrap();

        radio.save(&RadioLibrary::path()).unwrap();
        session::save(&session::path(), &session_state).unwrap();
    }

    // Reopen: every component loads from the same paths with fresh state.
    let reloaded_settings = Settings::load(&settings_path);
    assert_eq!(reloaded_settings.theme, "dark");
    assert_eq!(reloaded_settings.skin, "winamp-classic");
    assert_eq!(reloaded_settings.volume, 0.42);
    assert!(reloaded_settings.shuffle);
    assert_eq!(reloaded_settings.repeat, "one");
    assert_eq!(reloaded_settings.music_folders, vec!["/tmp/music"]);
    assert!(!reloaded_settings.show_lyrics);
    assert!(!reloaded_settings.fetch_art_and_lyrics);
    assert_eq!(reloaded_settings.organize_pattern, "<Artist>/<Title>");
    assert!(reloaded_settings.sync_enabled);
    assert_eq!(reloaded_settings.sync_port, 4799);
    assert_eq!(reloaded_settings.sync_bind, "0.0.0.0");
    assert_eq!(reloaded_settings.sync_token, "persist-token");
    assert!(reloaded_settings.eq_enabled);
    assert_eq!(reloaded_settings.eq_bands, eq_bands);
    assert_eq!(reloaded_settings.preamp_db, 2.5);
    assert_eq!(reloaded_settings.balance, -0.2);
    assert_eq!(reloaded_settings.crossfade_secs, 3);
    assert!(reloaded_settings.normalize);
    assert_eq!(reloaded_settings.plugin_dirs, vec!["/tmp/plugins"]);
    assert_eq!(reloaded_settings.window_w, 1280);
    assert_eq!(reloaded_settings.window_h, 720);

    let reloaded_library = Library::load(&library_path);
    assert_eq!(reloaded_library.tracks.len(), 2);
    assert_eq!(reloaded_library.folders, vec![music_dir_s.clone()]);
    assert_eq!(reloaded_library.playlists, playlists.clone());
    assert_eq!(reloaded_library.playlists[2].auto, Some(rules.clone()));
    assert_eq!(
        reloaded_library.playlist_track_ids(&reloaded_library.playlists[2]),
        vec![alpha_id.clone()]
    );
    assert_eq!(reloaded_library.track_by_id(&alpha_id).unwrap().rating, 5);

    let reloaded_radio = RadioLibrary::load(&radio_path);
    assert_eq!(reloaded_radio, radio);
    assert!(reloaded_radio.is_favorite(&favorite_id));
    assert!(reloaded_radio.is_favorite(&existing_favorite));
    assert_eq!(reloaded_radio.favorites.len(), 5);

    let reloaded_session = session::load(&session_path);
    assert_eq!(
        reloaded_session.queue,
        vec![alpha_id.clone(), beta_id.clone()]
    );
    assert_eq!(reloaded_session.queue_pos, session_state.queue_pos);
    assert_eq!(reloaded_session.view, "playlists");
    assert_eq!(reloaded_session.sort, "rating");
    assert!(!reloaded_session.ascending);
    assert!(reloaded_session.show_eq);
    assert!(!reloaded_session.show_playlist);
    assert!(reloaded_session.show_visualizer);
    assert_eq!(reloaded_session.selected, session_state.selected);
    assert_eq!(reloaded_session.radio_query, session_state.radio_query);
    assert_eq!(reloaded_session.radio_tag, session_state.radio_tag);
    assert_eq!(
        reloaded_session.radio_only_favorites,
        session_state.radio_only_favorites
    );

    // Applying reloaded settings to the audio engine and theme takes effect.
    let mut engine = AudioEngine::new();
    engine.set_volume(reloaded_settings.volume);
    engine.set_mixer(MixerConfig::from_settings(&reloaded_settings));
    assert_eq!(engine.volume(), 0.42);
    assert!(engine.mixer().eq_enabled);
    assert_eq!(engine.mixer().eq_bands, eq_bands);
    assert_eq!(engine.mixer().preamp_db, 2.5);
    assert_eq!(engine.mixer().balance, -0.2);
    assert_eq!(engine.mixer().crossfade_secs, 3);
    assert!(engine.mixer().normalize);

    let skin = Skin::from_str(&reloaded_settings.skin);
    assert_eq!(skin, Skin::WinampClassic);
    assert_eq!(skin.as_str(), "winamp-classic");
    assert!(skin.is_classic());
    assert_eq!(preference_from_str(&reloaded_settings.theme), Pref::Dark);

    // Rescanning the music folder refreshes tags but preserves playlists and user state.
    let mut rescanned = Library::load(&library_path);
    let report = rescanned.scan_folders(&[music_dir_s]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!((report.added, report.removed), (0, 0));
    assert_eq!(rescanned.tracks.len(), 2);
    assert_eq!(rescanned.playlists, playlists);
    assert_eq!(rescanned.playlists[2].auto, Some(rules));
    let alpha = rescanned.track_by_id(&alpha_id).unwrap();
    assert_eq!(alpha.rating, 5);
    assert_eq!(alpha.play_count, 7);
    assert_eq!(alpha.last_played, 1_700_000_000);
    assert_eq!(alpha.lyrics, "Saved lyrics");
    assert_eq!(
        rescanned.playlist_track_ids(&rescanned.playlists[0]),
        vec![alpha_id.clone()]
    );
    assert_eq!(
        rescanned.playlist_track_ids(&rescanned.playlists[1]),
        vec![beta_id, alpha_id]
    );
}
