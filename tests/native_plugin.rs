#[cfg(unix)]
mod native_abi {
    use soundgiraffe::library::{Track, track_id};
    use soundgiraffe::plugins::PluginHost;
    use std::path::PathBuf;

    const PLUGIN_NAME: &str = "Hello Native";

    fn library_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/libhello.so")
    }

    fn sample_track(path: &str, rating: u8) -> Track {
        Track {
            id: track_id(path),
            path: path.into(),
            title: String::new(),
            artist: String::new(),
            album_artist: String::new(),
            album: "Album".into(),
            genre: "Genre".into(),
            year: 2020,
            track: 0,
            disc: 1,
            duration_ms: 60_000,
            size_bytes: 0,
            rating,
            play_count: 0,
            last_played: 0,
            lyrics: String::new(),
            comment: String::new(),
            cover_path: None,
        }
    }

    #[test]
    fn loads_and_runs_native_c_plugin() {
        let mut host = PluginHost::new();
        let loaded = host
            .load_native(&library_path())
            .expect("failed to load examples/plugins/libhello.so");
        assert_eq!(loaded, PLUGIN_NAME);

        let info = host.info();
        let native = info
            .iter()
            .find(|i| i.name == PLUGIN_NAME)
            .expect("plugin name missing from host.info()");
        assert_eq!(native.version, "0.1.0");
        assert_eq!(native.kind, "native");
        assert!(native.enabled);

        let tracks = vec![
            sample_track("/music/Aurora - Sun.mp3", 5),
            sample_track("/music/Boreal - Ice.mp3", 4),
            sample_track("/music/Cirrus - Haze.mp3", 2),
        ];
        assert_eq!(
            host.run_named(PLUGIN_NAME, &tracks).unwrap(),
            vec![
                "[Hello Native] hello from the native C plugin",
                "[Hello Native] 3 track(s), 2 rated 4+",
            ]
        );
        assert_eq!(
            host.run_named(PLUGIN_NAME, &[]).unwrap(),
            vec![
                "[Hello Native] hello from the native C plugin",
                "[Hello Native] 0 track(s), 0 rated 4+",
            ]
        );
    }
}
