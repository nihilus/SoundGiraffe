mod common;

use common::Sandbox;
use soundgiraffe::advanced::{self, QueryExpr};
use soundgiraffe::bookmarks::{self, BookmarkStore};
use soundgiraffe::library::Track;
use soundgiraffe::party::{self, PartyConfig, PartyState};
use soundgiraffe::podcasts::{self, Episode, PodcastState};
use soundgiraffe::radio;
use std::collections::BTreeSet;

fn track(id: &str, title: &str, artist: &str, genre: &str, year: u32, rating: u8) -> Track {
    Track {
        id: id.to_string(),
        path: format!("/music/{id}.mp3"),
        title: title.to_string(),
        artist: artist.to_string(),
        album_artist: artist.to_string(),
        album: "Album".to_string(),
        genre: genre.to_string(),
        year,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 1024,
        rating,
        play_count: 2,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

#[test]
fn query_expr_precedence_negation_parens_and_legacy_and() {
    let rock = track("rock", "Rock or Roll", "The Giraffes", "Rock", 2015, 4);
    let jazz = track("jazz", "Blue Note", "Quartet", "Jazz", 2005, 5);
    let ambient = track("ambient", "Drift", "Nova", "Ambient", 2020, 2);

    let matches = |expr: &str, t: &Track| {
        advanced::matches_expr(t, &advanced::parse_query_expr(expr).expect("valid query"))
    };

    // AND binds tighter than OR: `rock OR (jazz AND year >= 2010)`.
    assert!(matches("genre:Rock OR genre:Jazz AND year:>=2010", &rock));
    assert!(!matches("genre:Rock OR genre:Jazz AND year:>=2010", &jazz));
    assert!(!matches(
        "genre:Rock OR genre:Jazz AND year:>=2010",
        &ambient
    ));

    // Parentheses override precedence.
    assert!(matches("(genre:Rock OR genre:Jazz) AND year:>=2010", &rock));
    assert!(!matches(
        "(genre:Rock OR genre:Jazz) AND year:>=2010",
        &jazz
    ));
    assert!(matches("(genre:Rock OR genre:Jazz) AND year:<2010", &jazz));

    // NOT binds tighter than AND and applies to grouped expressions.
    assert!(!matches("NOT genre:Rock AND rating:>=4", &rock));
    assert!(matches("NOT genre:Rock AND rating:>=4", &jazz));
    assert!(!matches("NOT genre:Rock AND rating:>=4", &ambient));
    assert!(matches("NOT (genre:Rock OR genre:Jazz)", &ambient));
    assert!(!matches("NOT (genre:Rock OR genre:Jazz)", &rock));
    assert!(matches("NOT NOT genre:Jazz", &jazz));
    assert!(!matches("NOT NOT genre:Jazz", &rock));

    // Implicit AND, quoted strings (including keyword/operator text), and !=.
    assert!(matches("genre:Rock year:>=2010 plays:<=10", &rock));
    assert!(!matches("genre:Rock year:<2010", &rock));
    assert!(matches("\"rock or roll\"", &rock));
    assert!(matches("title:\"Rock or Roll\"", &rock));
    assert!(matches("genre:!=Jazz", &rock));
    assert!(!matches("genre:!=Jazz", &jazz));
    assert!(matches("(genre:Rock)AND(year:>=2010)", &rock));

    // Empty expression matches everything; malformed expressions fail.
    let empty = advanced::parse_query_expr("   ").expect("empty query");
    assert!(advanced::matches_expr(&rock, &empty));
    assert!(advanced::matches_expr(&jazz, &empty));
    assert!(matches!(
        advanced::parse_query_expr("a OR b AND c").unwrap(),
        QueryExpr::Or(ref branches)
            if branches.len() == 2
                && branches
                    .get(1)
                    .is_some_and(|expr| matches!(expr, QueryExpr::And(_)))
    ));
    for bad in [
        "(genre:Rock",
        "genre:Rock OR",
        "OR genre:Rock",
        "NOT",
        "()",
        ")",
        "title:\"unterminated",
        "genre:",
    ] {
        assert!(
            advanced::parse_query_expr(bad).is_err(),
            "expected parse error for {bad:?}"
        );
    }

    // Legacy parse_query keeps AND semantics by ignoring OR separators.
    let legacy = advanced::parse_query("genre:Rock OR genre:Jazz");
    assert_eq!(legacy.len(), 2);
    assert!(!advanced::matches_terms(&rock, &legacy));
    assert!(!advanced::matches_terms(&jazz, &legacy));
    assert!(advanced::matches_terms(
        &rock,
        &advanced::parse_query("genre:Rock year:>=2010")
    ));
}

#[test]
fn radio_mirrors_and_paged_search_url_config() {
    assert!(radio::MIRRORS.len() >= 2);
    let mut unique = BTreeSet::new();
    for mirror in radio::MIRRORS {
        assert!(
            mirror.starts_with("https://"),
            "mirror must be https: {mirror}"
        );
        assert!(
            !mirror.ends_with('/'),
            "mirror must not have trailing slash"
        );
        assert!(unique.insert(*mirror), "duplicate mirror {mirror}");
    }
    assert!(
        radio::MIRRORS
            .iter()
            .any(|m| m.contains("api.radio-browser.info"))
    );

    let url = radio::directory_search_url(
        &format!("{}/", radio::MIRRORS[1]),
        "Jazz FM",
        "jazz, smooth",
        "SE",
        0,
        40,
    );
    assert!(url.starts_with(&format!("{}/json/stations/search?", radio::MIRRORS[1])));
    assert!(url.contains("hidebroken=true"));
    assert!(url.contains("order=votes"));
    assert!(url.contains("reverse=true"));
    assert!(url.contains("limit=1"));
    assert!(url.contains("offset=40"));
    assert!(url.contains("name=Jazz+FM"));
    assert!(url.contains("tag=jazz%2C+smooth"));
    assert!(url.contains("countrycode=SE"));

    let capped = radio::directory_search_url(radio::MIRRORS[0], "", "", "", 250, 0);
    assert!(capped.contains("limit=100"));
    assert!(capped.contains("offset=0"));
    assert!(!capped.contains("name="));
    assert!(!capped.contains("tag="));
    assert!(!capped.contains("countrycode="));
}

#[test]
fn podcast_state_persists_listened_and_rejects_non_http_downloads() {
    let sb = Sandbox::new("parity-podcasts");
    let state_path = sb.path("podcast_state.json");
    assert_eq!(PodcastState::path(), state_path);
    assert_eq!(podcasts::state_file(), state_path);
    assert_eq!(PodcastState::load(&state_path), PodcastState::default());

    let ep1 = "https://cdn.example.org/ep1.mp3";
    let ep2 = "https://cdn.example.org/ep2.mp3";
    let mut state = PodcastState::default();
    state.last_refresh_ms = 1_000_000;
    podcasts::mark_listened(&mut state, ep1, true);
    assert!(podcasts::episode_is_listened(&state, ep1));
    assert!(!podcasts::episode_is_listened(&state, ep2));
    state.mark_listened(ep2, true);
    assert!(state.is_listened(ep2));
    podcasts::mark_listened(&mut state, ep1, false);
    assert!(!podcasts::episode_is_listened(&state, ep1));
    assert!(podcasts::episode_is_listened(&state, ep2));
    state
        .downloaded
        .insert(ep2.to_string(), "/cache/ep2.mp3".to_string());

    podcasts::save_state(&state_path, &state).unwrap();
    let loaded = PodcastState::load(&state_path);
    assert_eq!(loaded, state);
    assert_eq!(PodcastState::load_state(&state_path), state);
    assert_eq!(loaded.last_refresh_ms, 1_000_000);
    assert!(loaded.listened.contains(ep2));
    assert_eq!(
        loaded.downloaded.get(ep2).map(String::as_str),
        Some("/cache/ep2.mp3")
    );

    // Nested save path creates parents; corrupt/missing files yield defaults.
    let nested = sb.path("nested/podcast_state.json");
    state.save(&nested).unwrap();
    assert_eq!(PodcastState::load(&nested), state);
    std::fs::write(&nested, "not json").unwrap();
    assert_eq!(PodcastState::load(&nested), PodcastState::default());

    // refresh_due reads the persisted timestamp and interval policy.
    podcasts::save_state(&state_path, &state).unwrap();
    assert!(!podcasts::refresh_due(
        "https://feed.example/rss",
        1_000_500,
        60_000
    ));
    assert!(podcasts::refresh_due(
        "https://feed.example/rss",
        1_060_000,
        60_000
    ));
    assert!(podcasts::refresh_due(
        "https://feed.example/rss",
        1_200_000,
        60_000
    ));
    assert!(!podcasts::refresh_due(
        "https://feed.example/rss",
        1_200_000,
        0
    ));
    let mut never_refreshed = state.clone();
    never_refreshed.last_refresh_ms = 0;
    podcasts::save_state(&state_path, &never_refreshed).unwrap();
    assert!(podcasts::refresh_due(
        "https://feed.example/rss",
        1_000,
        60_000
    ));

    // Non-http(s) URLs are rejected before touching the network or directory.
    let dir = sb.path("episodes");
    for url in [
        "file:///etc/passwd",
        "ftp://example.org/episode.mp3",
        "data:audio/mpeg;base64,AA==",
        "",
    ] {
        let episode = Episode {
            title: "Bad".into(),
            url: url.into(),
            ..Episode::default()
        };
        assert!(
            podcasts::download_episode(&episode, &dir).is_err(),
            "expected rejection for {url:?}"
        );
    }
    assert!(!dir.exists());
    assert_eq!(podcasts::MAX_EPISODE_BYTES, 128 * 1024 * 1024);
}

fn neutral_party_config() -> PartyConfig {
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
fn party_prefill_is_deterministic_unique_and_persists_history() {
    let sb = Sandbox::new("parity-party");
    let cfg = neutral_party_config();
    let tracks = vec![
        track("a", "A", "Artist A", "Rock", 2020, 3),
        track("b", "B", "Artist B", "Jazz", 2020, 3),
        track("c", "C", "Artist C", "Metal", 2020, 3),
        track("d", "D", "Artist D", "Pop", 2020, 3),
        track("e", "E", "Artist E", "Folk", 2020, 3),
    ];

    let mut state = PartyState::default();
    assert!(state.prefill_queue(&tracks, &cfg, 10_000, 0).is_empty());
    assert!(state.history.is_empty());

    let first = state.prefill_queue(&tracks, &cfg, 10_000, 4);
    assert_eq!(
        first,
        vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "d".to_string()
        ]
    );
    assert_eq!(state.history, first);
    for id in &first {
        assert_eq!(state.played_at.get(id), Some(&10_000u64));
    }

    // A fresh state makes the same deterministic choice.
    let mut same = PartyState::default();
    assert_eq!(same.prefill_queue(&tracks, &cfg, 10_000, 4), first);

    // Tracks already in history are preferred to be skipped before cycling.
    let second = state.prefill_queue(&tracks, &cfg, 11_000, 1);
    assert_eq!(second, vec!["e".to_string()]);
    assert_eq!(
        state.history,
        vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "d".to_string(),
            "e".to_string(),
        ]
    );

    // Asking for more than the unique library size never repeats within a call.
    let mut bounded = PartyState::default();
    let all = bounded.prefill_queue(&tracks, &cfg, 20_000, 20);
    assert_eq!(all.len(), tracks.len());
    let unique: BTreeSet<&String> = all.iter().collect();
    assert_eq!(unique.len(), tracks.len());

    // History and played_at round-trip through JSON.
    let state_path = sb.path("nested/party_state.json");
    party::save_state(&state_path, &state).unwrap();
    let loaded = party::load_state(&state_path);
    assert_eq!(loaded, state);
    assert_eq!(loaded.history, state.history);
    assert_eq!(loaded.played_at, state.played_at);
    state.save(&state_path).unwrap();
    assert_eq!(PartyState::load_state(&state_path), state);

    let corrupt = sb.path("corrupt_party.json");
    std::fs::write(&corrupt, "{not json").unwrap();
    assert_eq!(party::load_state(&corrupt), PartyState::default());
    assert_eq!(
        party::load_state(&sb.path("missing_party.json")),
        PartyState::default()
    );
}

#[test]
fn bookmark_migration_and_organize_remap() {
    let mut store = BookmarkStore::default();
    store.add("old-a", "Intro", 1_000);
    store.add("old-a", "Chorus", 45_000);
    store.add("old-b", "Solo", 12_000);
    store.add("keep", "Bridge", 30_000);

    assert_eq!(store.migrate_track("old-a", "new-a"), 2);
    assert!(store.for_track("old-a").is_empty());
    let migrated = store.for_track("new-a");
    assert_eq!(migrated.len(), 2);
    assert_eq!(migrated[0].label, "Intro");
    assert_eq!(migrated[1].label, "Chorus");
    assert_eq!(store.migrate_track("old-a", "new-a"), 0);
    assert_eq!(store.migrate_track("new-a", "new-a"), 0);
    assert_eq!(store.migrate_track("missing", "x"), 0);
    assert!(store.nearest_before("new-a", 10_000).is_some());

    let moves = vec![
        ("old-b".to_string(), "new-b".to_string()),
        ("keep".to_string(), "moved-keep".to_string()),
    ];
    assert_eq!(bookmarks::remap_after_organize(&mut store, &moves), 2);
    assert_eq!(store.for_track("old-b").len(), 0);
    assert_eq!(store.for_track("new-b").len(), 1);
    assert_eq!(store.for_track("keep").len(), 0);
    assert_eq!(store.for_track("moved-keep").len(), 1);
    assert_eq!(bookmarks::remap_after_organize(&mut store, &moves), 0);
    let follow_up = [("new-b".to_string(), "final-b".to_string())];
    assert_eq!(store.remap_after_organize(&follow_up), 1);
    assert_eq!(store.for_track("final-b").len(), 1);
}
