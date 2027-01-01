use soundgiraffe::library::Track;
use soundgiraffe::party::{PartyConfig, PartyState};

fn track(id: &str, artist: &str, genre: &str, rating: u8, play_count: u32) -> Track {
    Track {
        id: id.into(),
        path: format!("/music/{id}.mp3"),
        title: id.into(),
        artist: artist.into(),
        album_artist: artist.into(),
        album: "Album".into(),
        genre: genre.into(),
        year: 2020,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 0,
        rating,
        play_count,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

fn neutral_config() -> PartyConfig {
    PartyConfig {
        enabled: true,
        min_rating: 0,
        max_repeat_artist_gap: 0,
        genre_variety: false,
        prefer_less_played: false,
        avoid_recent_ms: 0,
        history_limit: 50,
    }
}

#[test]
fn higher_rated_tracks_are_preferred_and_min_rating_filters() {
    let mut cfg = neutral_config();
    let mut tracks = vec![
        track("a-low", "A", "Rock", 2, 0),
        track("z-high", "B", "Jazz", 5, 0),
    ];
    let mut state = PartyState::default();
    assert_eq!(
        state.next_track(&tracks, &cfg, 1_000).as_deref(),
        Some("z-high")
    );

    cfg.prefer_less_played = true;
    tracks[0].rating = 4;
    tracks[1].play_count = 100;
    cfg.min_rating = 0;
    assert_eq!(
        state.next_track(&tracks, &cfg, 1_000).as_deref(),
        Some("a-low")
    );

    cfg.min_rating = 5;
    assert_eq!(
        state.next_track(&tracks, &cfg, 1_000).as_deref(),
        Some("z-high"),
        "below-min_rating tracks are excluded"
    );

    cfg.min_rating = 6;
    assert_eq!(
        state.next_track(&tracks, &cfg, 1_000).as_deref(),
        Some("a-low"),
        "when nothing meets min_rating, fall back to the whole library"
    );
}

#[test]
fn artist_repeat_is_avoided_within_configured_gap() {
    let mut cfg = PartyConfig {
        max_repeat_artist_gap: 3,
        ..neutral_config()
    };
    let mut state = PartyState::default();
    state.record_play("prev", 1_000);

    let tracks = vec![
        track("prev", "Aurora", "Rock", 3, 0),
        track("a-same", " aurora ", "Jazz", 3, 0),
        track("z-other", "Boreal", "Rock", 3, 0),
    ];
    assert_eq!(
        state.next_track(&tracks, &cfg, 2_000).as_deref(),
        Some("z-other")
    );

    cfg.max_repeat_artist_gap = 1;
    state.reset();
    state.record_play("prev", 1_000);
    state.record_play("older", 2_000);
    assert_eq!(
        state.next_track(&tracks, &cfg, 3_000).as_deref(),
        Some("a-same"),
        "an artist older than the gap is eligible again"
    );
}

#[test]
fn genre_variety_prefers_a_different_genre_than_the_last_two_tracks() {
    let mut cfg = PartyConfig {
        genre_variety: true,
        ..neutral_config()
    };
    let mut state = PartyState::default();
    let tracks = vec![
        track("a-rock", "A", "Rock", 3, 0),
        track("m-metal", "B", "Metal", 3, 0),
        track("z-jazz", "C", "Jazz", 3, 0),
        track("h1", "X", "Rock", 0, 0),
        track("h2", "Y", "Rock", 0, 0),
        track("h3", "Z", "Jazz", 0, 0),
    ];
    state.record_play("h1", 1_000);
    state.record_play("h2", 2_000);

    assert_eq!(
        state.next_track(&tracks, &cfg, 3_000).as_deref(),
        Some("m-metal")
    );

    cfg.genre_variety = false;
    assert_eq!(
        state.next_track(&tracks, &cfg, 3_000).as_deref(),
        Some("a-rock"),
        "equal scores break by smallest id"
    );

    cfg.genre_variety = true;
    state.record_play("h3", 3_000);
    assert_eq!(
        state.next_track(&tracks, &cfg, 4_000).as_deref(),
        Some("m-metal"),
        "only the last two genres are considered"
    );
}

#[test]
fn less_played_tracks_are_preferred() {
    let mut cfg = PartyConfig {
        prefer_less_played: true,
        ..neutral_config()
    };
    let mut state = PartyState::default();
    let mut tracks = vec![
        track("a-popular", "A", "Rock", 3, 2),
        track("z-fresh", "B", "Jazz", 3, 0),
    ];
    assert_eq!(
        state.next_track(&tracks, &cfg, 1_000).as_deref(),
        Some("z-fresh")
    );

    state.record_play("z-fresh", 2_000);
    state.record_play("z-fresh", 3_000);
    state.record_play("z-fresh", 4_000);
    assert_eq!(
        state.next_track(&tracks, &cfg, 5_000).as_deref(),
        Some("a-popular"),
        "plays recorded in party history count against the track"
    );

    tracks[1].play_count = 0;
    cfg.prefer_less_played = false;
    state.reset();
    assert_eq!(
        state.next_track(&tracks, &cfg, 5_000).as_deref(),
        Some("a-popular")
    );
}

#[test]
fn recently_played_tracks_get_a_recency_penalty() {
    let cfg = PartyConfig {
        avoid_recent_ms: 60_000,
        ..neutral_config()
    };
    let mut state = PartyState::default();
    state.record_play("a-recent", 9_000);
    let tracks = vec![
        track("a-recent", "A", "Rock", 4, 0),
        track("b-fresh", "B", "Jazz", 4, 0),
    ];
    assert_eq!(
        state.next_track(&tracks, &cfg, 10_000).as_deref(),
        Some("b-fresh")
    );

    assert_eq!(
        state.next_track(&tracks, &cfg, 100_000).as_deref(),
        Some("a-recent"),
        "once the recency window expires, ids break the tie"
    );

    state.reset();
    let mut tagged = tracks.clone();
    tagged[0].last_played = 9_000;
    assert_eq!(
        state.next_track(&tagged, &cfg, 10_000).as_deref(),
        Some("b-fresh")
    );
}

#[test]
fn empty_library_duplicates_and_disabled_config_fall_back_cleanly() {
    let mut state = PartyState::default();
    let cfg = PartyConfig::default();
    assert!(!cfg.enabled);
    assert_eq!(state.next_track(&[], &cfg, 1_000), None);

    let tracks = vec![
        track("first", "A", "Rock", 1, 99),
        track("first", "A", "Rock", 1, 99),
        track("second", "B", "Jazz", 5, 0),
    ];
    assert_eq!(
        state.next_track(&tracks, &cfg, 1_000).as_deref(),
        Some("first"),
        "disabled config falls back to library order"
    );

    let mut enabled = PartyConfig {
        enabled: true,
        ..PartyConfig::default()
    };
    state.record_play("unknown-id", 500);
    assert_eq!(
        state.next_track(&tracks, &enabled, 1_000).as_deref(),
        Some("second"),
        "duplicate entries and unknown history ids are harmless"
    );

    enabled.history_limit = 0;
    assert!(state.next_track(&tracks, &enabled, 2_000).is_some());
    assert_eq!(state.history_len(), 0);
    assert!(state.played_at.is_empty());
}

#[test]
fn history_is_capped_by_config_and_reset_clears_all_state() {
    let cfg = PartyConfig {
        history_limit: 3,
        ..neutral_config()
    };
    let tracks = vec![
        track("t1", "A", "Rock", 3, 0),
        track("t2", "B", "Jazz", 3, 0),
        track("t3", "C", "Rock", 3, 0),
        track("t4", "D", "Jazz", 3, 0),
    ];
    let mut state = PartyState::default();
    let mut expected = Vec::new();
    for i in 0..8 {
        let now = 1_000 + i * 100;
        let pick = state.next_track(&tracks, &cfg, now).unwrap();
        assert_eq!(state.history, expected);
        assert_eq!(state.history_len(), expected.len());
        assert!(state.history_len() <= cfg.history_limit);
        assert!(state.played_at.len() <= state.history_len());

        state.record_play(&pick, now);
        expected.push(pick);
        if expected.len() > cfg.history_limit {
            expected.remove(0);
        }
    }
    assert_eq!(state.history_len(), 4);
    state.next_track(&tracks, &cfg, 9_000);
    assert_eq!(state.history, expected);
    assert_eq!(state.history_len(), cfg.history_limit);

    state.reset();
    assert_eq!(state.history_len(), 0);
    assert!(state.history.is_empty());
    assert!(state.played_at.is_empty());
}

#[test]
fn scoring_is_deterministic_and_exact_ties_break_by_id() {
    let cfg = PartyConfig {
        max_repeat_artist_gap: 3,
        genre_variety: true,
        prefer_less_played: true,
        avoid_recent_ms: 60_000,
        ..neutral_config()
    };
    let tracks = vec![
        track("b-same", "A", "Rock", 4, 1),
        track("a-same", "A", "Rock", 4, 1),
        track("c-same", "A", "Rock", 4, 1),
    ];
    let mut state = PartyState::default();
    state.record_play("b-same", 500);

    let first = state.next_track(&tracks, &cfg, 1_000);
    for now in [1_000, 1_000, 5_000, 99_000] {
        assert_eq!(state.next_track(&tracks, &cfg, now), first);
    }
    assert_eq!(first.as_deref(), Some("a-same"));
}
