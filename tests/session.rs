mod common;

use soundgiraffe::session::{self, SessionState};

#[test]
fn session_state_round_trip() {
    let sb = common::Sandbox::new("session-roundtrip");
    let path = sb.path("session.json");
    let mut state = SessionState {
        queue: vec!["aaaa".into(), "bbbb".into()],
        queue_pos: 1,
        view: "winamp".into(),
        sort: "rating".into(),
        ascending: false,
        show_eq: true,
        show_playlist: false,
        show_visualizer: true,
        selected: vec!["bbbb".into()],
        radio_query: "jazz".into(),
        radio_tag: "smooth".into(),
        radio_only_favorites: true,
    };
    session::save(&path, &state).unwrap();
    let loaded = session::load(&path);
    assert_eq!(loaded.queue, state.queue);
    assert_eq!(loaded.queue_pos, 1);
    assert_eq!(loaded.view, "winamp");
    assert_eq!(loaded.sort, "rating");
    assert!(!loaded.ascending);
    assert!(loaded.show_eq);
    assert!(!loaded.show_playlist);
    assert!(loaded.show_visualizer);
    assert_eq!(loaded.selected, vec!["bbbb"]);
    assert_eq!(loaded.radio_query, "jazz");
    assert_eq!(loaded.radio_tag, "smooth");
    assert!(loaded.radio_only_favorites);

    state.queue.clear();
    let reloaded = session::load(&path);
    assert_eq!(reloaded.queue.len(), 2);
}

#[test]
fn missing_or_corrupt_session_uses_defaults() {
    let sb = common::Sandbox::new("session-defaults");
    let path = sb.path("missing.json");
    assert_eq!(session::load(&path).queue.len(), 0);
    assert_eq!(session::load(&path).view, "tracks");
    assert_eq!(session::load(&path).sort, "title");
    assert!(session::load(&path).ascending);

    std::fs::write(&path, "{not json").unwrap();
    let loaded = session::load(&path);
    assert_eq!(loaded.sort, "title");
}

#[test]
fn sort_and_view_mappings_round_trip() {
    use soundgiraffe::library::SortKey;
    for key in [
        SortKey::Title,
        SortKey::Artist,
        SortKey::Album,
        SortKey::Genre,
        SortKey::Year,
        SortKey::Rating,
        SortKey::Duration,
        SortKey::PlayCount,
        SortKey::Path,
    ] {
        assert_eq!(
            session::sort_key_from_str(session::sort_key_to_str(key)),
            key
        );
    }
    for view in [
        "tracks",
        "now_playing",
        "artists",
        "albums",
        "genres",
        "recent",
        "top_rated",
        "playlists",
        "radio",
        "podcasts",
        "plugins",
        "settings",
    ] {
        assert_eq!(session::view_from_str(session::view_to_str(view)), view);
    }
    assert_eq!(session::view_from_str("nonsense"), "tracks");
}

#[test]
fn session_path_uses_config_dir() {
    let sb = common::Sandbox::new("session-path");
    assert_eq!(session::path(), sb.path("session.json"));
}
