use soundgiraffe::library::{AutoPlaylist, Library, Playlist, Track, track_id};
use soundgiraffe::sgpl::{
    MAX_SUPPORTED_VERSION, MIN_SUPPORTED_VERSION, MixingDirectives, RepeatMode, Rule, RuleBoost,
    RuleSet, SGPL_FORMAT, SGPL_VERSION, SgplEntry, SgplPlaylist, SortBy, evaluate,
    is_supported_version,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "soundgiraffe-sgpl-{}-{}-{seq}",
            std::process::id(),
            label
        ));
        std::fs::create_dir_all(&dir).expect("create test dir");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_track(
    id: &str,
    title: &str,
    artist: &str,
    album: &str,
    genre: &str,
    year: u32,
    rating: u8,
) -> Track {
    let path = format!("/music/{artist}/{album}/{title}.mp3");
    Track {
        id: id.to_string(),
        path,
        title: title.to_string(),
        artist: artist.to_string(),
        album_artist: artist.to_string(),
        album: album.to_string(),
        genre: genre.to_string(),
        year,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 1_000_000,
        rating,
        play_count: 3,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

fn sample_library() -> Library {
    Library {
        tracks: vec![
            make_track("t1", "Midnight", "Nova", "Nightfall", "Jazz", 2018, 5),
            make_track("t2", "Blue Train", "Nova", "Nightfall", "Jazz", 2018, 4),
            make_track("t3", "Static", "Vertex", "Pulse", "Rock", 2020, 5),
            make_track("t4", "Echo", "Vertex", "Pulse", "Rock", 2020, 2),
            make_track("t5", "Drift", "Solo", "Far", "Ambient", 2001, 3),
        ],
        playlists: Vec::new(),
        folders: vec!["/music".to_string()],
    }
}

fn ids(order: &[String]) -> BTreeSet<String> {
    order.iter().cloned().collect()
}

#[test]
fn json_round_trip_preserves_nested_rules_mixing_and_custom_fields() {
    let mut pl = SgplPlaylist::new("Late Night Drive");
    pl.description = "Smooth tracks for long drives".to_string();
    pl.tags = vec!["night".to_string(), "focus".to_string()];
    pl.includes = vec!["/music/intro.sgpl".to_string()];
    pl.mixing = MixingDirectives {
        crossfade_secs: 4.5,
        normalization: true,
        eq_preset: Some("jazz".to_string()),
        eq_bands: Some([1.0, 2.0, 3.0, 4.0, 5.0, -1.0, -2.0, -3.0, -4.0, -5.0]),
        master_gain_db: -1.25,
        playback_rate: 0.98,
        shuffle_seed: Some(77),
        repeat_mode: RepeatMode::All,
        gapless: false,
    };
    pl.rules = Some(RuleSet {
        rule: Some(Rule::and(vec![
            Rule::or(vec![
                Rule::cond("genre", "=", "Jazz"),
                Rule::cond("rating", ">=", "4"),
            ]),
            Rule::not(Rule::cond("artist", "contains", "Vertex")),
        ])),
        boosts: vec![
            RuleBoost::new("rating", ">=", "4", 3.5),
            RuleBoost::new("genre", "in", "Jazz,Ambient", 1.25),
        ],
        similar_to_track_id: Some("t1".to_string()),
        similarity_weight: 0.75,
        dedupe_by_artist: true,
        dedupe_by_album: false,
        shuffle: true,
        shuffle_seed: Some(99),
        limit: Some(25),
        sort_by: Some(SortBy::Score),
        sort_ascending: false,
    });
    let mut custom = BTreeMap::new();
    custom.insert("replaygain_track_gain".to_string(), "-3.2 dB".to_string());
    custom.insert("cue".to_string(), "fade in".to_string());
    pl.entries = vec![
        SgplEntry {
            track_id: "t1".to_string(),
            path: "/music/Nova/Nightfall/Midnight.mp3".to_string(),
            title: "Midnight".to_string(),
            artist: "Nova".to_string(),
            album: "Nightfall".to_string(),
            genre: "Jazz".to_string(),
            duration_ms: 245_500,
            rating: 5,
            play_count: 12,
            start_ms: Some(1500),
            end_ms: Some(240_000),
            gain_db: Some(-2.5),
            eq_preset: Some("vocal".to_string()),
            crossfade_override_secs: Some(6.0),
            lyrics_override: Some("[00:01] custom line".to_string()),
            cover_override: Some("/art/midnight.png".to_string()),
            notes: Some("opening track".to_string()),
            mood: Some("calm".to_string()),
            tags: vec!["intro".to_string(), "vinyl".to_string()],
            custom: custom.clone(),
        },
        SgplEntry::new("/music/second.mp3"),
    ];

    let json = pl.to_json();
    assert!(json.contains("\"crossfade_secs\""));
    assert!(json.contains("\"eq_bands\""));
    assert!(json.contains("\"similar_to_track_id\""));
    assert!(json.contains("\"replaygain_track_gain\""));
    let parsed = SgplPlaylist::from_json(&json).expect("valid .sgpl round-trip");
    assert_eq!(parsed, pl);
    assert_eq!(parsed.format, SGPL_FORMAT);
    assert_eq!(parsed.version, SGPL_VERSION);
    assert_eq!(
        parsed.track_ids(),
        vec!["t1".to_string(), track_id("/music/second.mp3")]
    );
    assert_eq!(parsed.entries[0].custom, custom);

    let dir = TempDir::new("json-save");
    let file = dir.path("drive.sgpl");
    pl.save(&file).expect("save");
    assert_eq!(SgplPlaylist::load(&file).expect("load"), pl);
}

#[test]
fn version_check_accepts_only_1_and_rejects_newer_or_wrong_format() {
    assert_eq!(SGPL_VERSION, 1);
    assert_eq!(MIN_SUPPORTED_VERSION, 1);
    assert_eq!(MAX_SUPPORTED_VERSION, 1);
    assert!(is_supported_version(1));
    assert!(!is_supported_version(2));
    assert!(!is_supported_version(0));

    let v1 = r#"{"format":"sgpl","version":1,"name":"Current","entries":[{"path":"/a.mp3"}]}"#;
    let parsed = SgplPlaylist::from_json(v1).expect("version 1 supported");
    assert_eq!(parsed.version, 1);
    assert_eq!(parsed.name, "Current");
    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(parsed.entries[0].track_id, track_id("/a.mp3"));
    assert_eq!(parsed.mixing, MixingDirectives::default());

    let future = r#"{"format":"sgpl","version":1,"name":"Future"}"#;
    let err = SgplPlaylist::from_json(future).expect_err("version 2 rejected");
    assert!(err.contains("version"), "{err}");

    let old = r#"{"format":"sgpl","version":0,"name":"Proto"}"#;
    assert!(SgplPlaylist::from_json(old).is_err());

    let wrong = r#"{"format":"m3u","version":1,"name":"Impostor"}"#;
    let err = SgplPlaylist::from_json(wrong).expect_err("wrong format rejected");
    assert!(err.contains("format"), "{err}");

    assert!(SgplPlaylist::from_json(r#"{"name":"No version"}"#).is_err());
}

#[test]
fn malformed_json_is_rejected() {
    for bad in [
        "",
        "{not json",
        r#"{"format":"sgpl","version":"two"}"#,
        r#"{"format":"sgpl","version":1,"entries":"not a list"}"#,
        r#"{"format":"sgpl","version":1,"mixing":{"eq_bands":[0.0,0.0]}}"#,
        r#"{"format":"sgpl","version":1,"rules":{"rule":{"kind":"not"}}}"#,
    ] {
        assert!(
            SgplPlaylist::from_json(bad).is_err(),
            "expected error for {bad}"
        );
    }
}

#[test]
fn rule_evaluation_handles_and_or_not() {
    let lib = sample_library();
    let rule = Rule::and(vec![
        Rule::or(vec![
            Rule::cond("genre", "=", "jazz"),
            Rule::cond("rating", ">=", "5"),
        ]),
        Rule::not(Rule::cond("artist", "contains", "Vertex")),
    ]);
    let rules = RuleSet {
        rule: Some(rule),
        ..RuleSet::default()
    };
    let result = evaluate(&rules, &lib.tracks, &lib);
    assert_eq!(ids(&result), ids(&["t1".to_string(), "t2".to_string()]));

    let empty_or = RuleSet {
        rule: Some(Rule::or(vec![])),
        ..RuleSet::default()
    };
    assert!(evaluate(&empty_or, &lib.tracks, &lib).is_empty());

    let empty_and = RuleSet {
        rule: Some(Rule::and(vec![])),
        ..RuleSet::default()
    };
    assert_eq!(
        evaluate(&empty_and, &lib.tracks, &lib).len(),
        lib.tracks.len()
    );
}

#[test]
fn weighted_boosts_similarity_limit_and_dedupe() {
    let lib = sample_library();
    let rules = RuleSet {
        boosts: vec![
            RuleBoost::new("genre", "=", "Rock", 5.0),
            RuleBoost::new("rating", ">=", "4", 2.0),
        ],
        ..RuleSet::default()
    };
    let result = evaluate(&rules, &lib.tracks, &lib);
    assert_eq!(&result[0], "t3");
    assert_eq!(&result[1], "t4");
    assert_eq!(result.len(), 5);

    let similar = RuleSet {
        similar_to_track_id: Some("t1".to_string()),
        limit: Some(3),
        ..RuleSet::default()
    };
    let result = evaluate(&similar, &lib.tracks, &lib);
    assert_eq!(result.len(), 3);
    assert!(!result.contains(&"t1".to_string()), "seed is excluded");
    assert_eq!(&result[0], "t2", "same artist/genre/album ranks first");

    let dedupe_artist = RuleSet {
        dedupe_by_artist: true,
        ..RuleSet::default()
    };
    let result = evaluate(&dedupe_artist, &lib.tracks, &lib);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0], "t1", "highest ranked Nova track kept");
    assert!(result.contains(&"t3".to_string()));
    assert!(result.contains(&"t5".to_string()));

    let dedupe_album = RuleSet {
        dedupe_by_album: true,
        sort_by: Some(SortBy::Title),
        sort_ascending: true,
        ..RuleSet::default()
    };
    let result = evaluate(&dedupe_album, &lib.tracks, &lib);
    assert_eq!(result.len(), 3);
    assert_eq!(
        ids(&result),
        ids(&["t5".to_string(), "t2".to_string(), "t4".to_string()])
    );
}

#[test]
fn shuffle_is_deterministic_for_a_given_seed() {
    let mut lib = Library::default();
    for i in 0..12 {
        lib.tracks.push(make_track(
            &format!("s{i}"),
            &format!("Song {i:02}"),
            "Artist",
            "Album",
            "Genre",
            2020,
            3,
        ));
    }
    let rules = RuleSet {
        shuffle: true,
        shuffle_seed: Some(1234),
        ..RuleSet::default()
    };
    let first = evaluate(&rules, &lib.tracks, &lib);
    let second = evaluate(&rules, &lib.tracks, &lib);
    assert_eq!(first, second);
    assert_eq!(ids(&first), (0..12).map(|i| format!("s{i}")).collect());

    let other = RuleSet {
        shuffle_seed: Some(5678),
        ..rules
    };
    let third = evaluate(&other, &lib.tracks, &lib);
    assert_ne!(first, third);
    assert_eq!(ids(&third), ids(&first));
}

#[test]
fn from_library_playlist_handles_static_and_auto_playlists() {
    let mut lib = sample_library();
    lib.playlists.push(Playlist {
        id: "pl-static".to_string(),
        name: "Static".to_string(),
        track_ids: vec!["t3".to_string(), "missing".to_string(), "t1".to_string()],
        auto: None,
    });
    lib.playlists.push(Playlist {
        id: "pl-auto".to_string(),
        name: "Jazz Favourites".to_string(),
        track_ids: Vec::new(),
        auto: Some(AutoPlaylist {
            genre_contains: "Jazz".to_string(),
            min_rating: 4,
            ..AutoPlaylist::default()
        }),
    });

    let static_sgpl = SgplPlaylist::from_library_playlist(&lib, &lib.playlists[0]);
    assert_eq!(static_sgpl.id, "pl-static");
    assert_eq!(static_sgpl.name, "Static");
    assert_eq!(static_sgpl.track_ids(), vec!["t3", "t1"]);
    assert_eq!(static_sgpl.entries[0].title, "Static");
    assert_eq!(static_sgpl.entries[0].artist, "Vertex");
    assert!(static_sgpl.rules.is_none());

    let auto_sgpl = SgplPlaylist::from_library_playlist(&lib, &lib.playlists[1]);
    assert_eq!(auto_sgpl.id, "pl-auto");
    assert!(auto_sgpl.rules.is_some());
    assert_eq!(
        ids(&auto_sgpl.track_ids()),
        ids(&["t1".to_string(), "t2".to_string()])
    );
    assert_eq!(auto_sgpl.evaluate(&lib.tracks, &lib), auto_sgpl.track_ids());
}

#[test]
fn m3u_import_export_and_lossy_conversion() {
    let base = Path::new("/music/playlists");
    let mut pl = SgplPlaylist::new("Road Trip");
    pl.mixing.crossfade_secs = 5.0;
    pl.tags = vec!["car".to_string()];
    pl.rules = Some(RuleSet {
        limit: Some(2),
        ..RuleSet::default()
    });
    let mut custom = BTreeMap::new();
    custom.insert("key".to_string(), "value".to_string());
    pl.entries = vec![
        SgplEntry {
            track_id: "t1".to_string(),
            path: "/music/a.mp3".to_string(),
            title: "First & Best".to_string(),
            artist: "Nova".to_string(),
            album: "Nightfall".to_string(),
            genre: "Jazz".to_string(),
            duration_ms: 201_000,
            rating: 5,
            play_count: 2,
            start_ms: Some(1000),
            gain_db: Some(-3.0),
            custom,
            ..SgplEntry::default()
        },
        SgplEntry {
            path: "sub/second.mp3".to_string(),
            duration_ms: 125_000,
            ..SgplEntry::default()
        },
    ];

    let m3u = pl.export_m3u();
    assert!(m3u.starts_with("#EXTM3U\n"));
    assert!(m3u.contains("#PLAYLIST:Road Trip\n"));
    assert!(m3u.contains("#EXTINF:201,Nova - First & Best\n"));
    assert!(m3u.contains("#EXTINF:125,Unknown - second\n"));
    assert_eq!(
        soundgiraffe::library::Library::default()
            .import_m3u(&m3u, base)
            .0,
        "Road Trip"
    );

    let imported = SgplPlaylist::import_m3u(&m3u, base);
    assert_eq!(imported.name, "Road Trip");
    assert_eq!(imported.entries.len(), 2);
    assert_eq!(imported.entries[0].path, "/music/a.mp3");
    assert_eq!(imported.entries[0].artist, "Nova");
    assert_eq!(imported.entries[0].title, "First & Best");
    assert_eq!(imported.entries[0].duration_ms, 201_000);
    assert_eq!(imported.entries[1].path, "/music/playlists/sub/second.mp3");
    assert_eq!(imported.entries[1].duration_ms, 125_000);
    assert_eq!(imported.mixing, MixingDirectives::default());
    assert!(imported.rules.is_none());
    assert!(imported.entries[0].custom.is_empty());
    assert!(imported.entries[0].gain_db.is_none());

    let relative = "#EXTM3U\n#PLAYLIST:Compact\n#EXTINF:42,Artist - Title\nrel/track.flac\n";
    let parsed = SgplPlaylist::import_m3u(relative, base);
    assert_eq!(parsed.name, "Compact");
    assert_eq!(parsed.entries[0].path, "/music/playlists/rel/track.flac");
    assert_eq!(parsed.entries[0].duration_ms, 42_000);

    let from_file = SgplPlaylist::import_m3u(relative, base.join("list.m3u"));
    assert_eq!(from_file.name, "Compact");
    assert_eq!(from_file.entries[0].path, "/music/playlists/rel/track.flac");
}

#[test]
fn xspf_import_export_and_lossy_conversion() {
    let base = Path::new("/music/playlists");
    let mut pl = SgplPlaylist::new("Rock & Roll <3");
    pl.mixing.normalization = true;
    pl.entries = vec![SgplEntry {
        path: "/music/a & b.mp3".to_string(),
        title: "A & B <Intro>".to_string(),
        artist: "Nova & Friends".to_string(),
        album: "Best 'Of'".to_string(),
        duration_ms: 185_250,
        notes: Some("only in sgpl".to_string()),
        ..SgplEntry::default()
    }];

    let xspf = pl.export_xspf();
    assert!(xspf.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(xspf.contains("xmlns=\"http://xspf.org/ns/0/\""));
    assert!(xspf.contains("<title>Rock &amp; Roll &lt;3</title>"));
    assert!(xspf.contains("<location>/music/a &amp; b.mp3</location>"));
    assert!(xspf.contains("<duration>185250</duration>"));
    assert_eq!(
        soundgiraffe::advanced::parse_xspf(&xspf),
        vec!["/music/a & b.mp3".to_string()]
    );

    let imported = SgplPlaylist::import_xspf(&xspf, base);
    assert_eq!(imported.name, "Rock & Roll <3");
    assert_eq!(imported.entries.len(), 1);
    assert_eq!(imported.entries[0].path, "/music/a & b.mp3");
    assert_eq!(imported.entries[0].title, "A & B <Intro>");
    assert_eq!(imported.entries[0].artist, "Nova & Friends");
    assert_eq!(imported.entries[0].album, "Best 'Of'");
    assert_eq!(imported.entries[0].duration_ms, 185_250);
    assert!(!imported.mixing.normalization);
    assert!(imported.entries[0].notes.is_none());

    let hand_written = r#"<?xml version="1.0" encoding="UTF-8"?>
<playlist version="1" xmlns="http://xspf.org/ns/0/">
  <title>Handmade</title>
  <trackList>
    <track><location>file:///music/my%20song.mp3</location><title>My Song</title><creator>Nova</creator><duration>150000</duration></track>
    <track><location>rel/next.mp3</location></track>
  </trackList>
</playlist>"#;
    let parsed = SgplPlaylist::import_xspf(hand_written, base);
    assert_eq!(parsed.name, "Handmade");
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(parsed.entries[0].path, "/music/my song.mp3");
    assert_eq!(parsed.entries[0].title, "My Song");
    assert_eq!(parsed.entries[0].artist, "Nova");
    assert_eq!(parsed.entries[0].duration_ms, 150_000);
    assert_eq!(parsed.entries[1].path, "/music/playlists/rel/next.mp3");
    assert_eq!(parsed.entries[1].title, "next");
}

#[test]
fn pls_import_export_sorts_indices_and_is_lossy() {
    let base = Path::new("/music/playlists");
    let mut pl = SgplPlaylist::new("PLS Source");
    pl.mixing.playback_rate = 1.1;
    pl.entries = vec![
        SgplEntry {
            path: "/music/one.mp3".to_string(),
            title: "One".to_string(),
            artist: "Nova".to_string(),
            duration_ms: 180_000,
            ..SgplEntry::default()
        },
        SgplEntry {
            path: "/music/two.mp3".to_string(),
            title: "Two".to_string(),
            duration_ms: 95_000,
            ..SgplEntry::default()
        },
    ];

    let pls = pl.export_pls();
    assert!(pls.starts_with("[playlist]\nNumberOfEntries=2\n"));
    assert!(pls.contains("File1=/music/one.mp3\n"));
    assert!(pls.contains("Title1=Nova - One\n"));
    assert!(pls.contains("Length1=180\n"));
    assert!(pls.ends_with("Version=2\n"));
    assert_eq!(
        soundgiraffe::advanced::parse_pls(&pls),
        vec!["/music/one.mp3".to_string(), "/music/two.mp3".to_string()]
    );

    let imported = SgplPlaylist::import_pls(&pls, base);
    assert_eq!(imported.name, "playlists");
    assert_eq!(imported.entries.len(), 2);
    assert_eq!(imported.entries[0].artist, "Nova");
    assert_eq!(imported.entries[0].title, "One");
    assert_eq!(imported.entries[0].duration_ms, 180_000);
    assert_eq!(imported.entries[1].path, "/music/two.mp3");
    assert_eq!(imported.entries[1].title, "Two");
    assert_eq!(imported.entries[1].duration_ms, 95_000);
    assert_eq!(imported.mixing.playback_rate, 1.0);

    let unordered = "[playlist]\n;comment\nFile2=second.mp3\nTitle2=B - Two\nLength2=20\n\nFile1=first.mp3\nLength1=10\nNumberOfEntries=2\nVersion=2\n";
    let parsed = SgplPlaylist::import_pls(unordered, base);
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(parsed.entries[0].path, "/music/playlists/first.mp3");
    assert_eq!(parsed.entries[0].duration_ms, 10_000);
    assert_eq!(parsed.entries[1].path, "/music/playlists/second.mp3");
    assert_eq!(parsed.entries[1].artist, "B");
    assert_eq!(parsed.entries[1].title, "Two");
}
