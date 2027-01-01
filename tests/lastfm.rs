mod common;

use common::Sandbox;
use soundgiraffe::lastfm::{self, LastFmConfig};
use std::collections::BTreeMap;

#[test]
fn api_signature_matches_known_md5_vector() {
    let mut params = BTreeMap::new();
    params.insert("track".to_string(), "Blood and Thunder".to_string());
    params.insert("method".to_string(), "track.updateNowPlaying".to_string());
    params.insert("artist".to_string(), "Mastodon".to_string());
    params.insert("album".to_string(), "Leviathan".to_string());
    assert_eq!(
        lastfm::api_signature(&params, "s3cr3t"),
        "dd11940dd105ac856344766c3e6412d9"
    );
    assert_ne!(
        lastfm::api_signature(&params, "other"),
        "dd11940dd105ac856344766c3e6412d9"
    );
    assert_eq!(
        lastfm::api_signature(&BTreeMap::new(), ""),
        "d41d8cd98f00b204e9800998ecf8427e"
    );
}

#[test]
fn form_encode_is_ordered_and_escaped() {
    let mut params = BTreeMap::new();
    params.insert("track".to_string(), "Café & Bar".to_string());
    params.insert("artist".to_string(), "AC/DC".to_string());
    params.insert("method".to_string(), "track.love".to_string());
    assert_eq!(
        lastfm::form_encode(&params),
        "artist=AC%2FDC&method=track.love&track=Caf%C3%A9+%26+Bar"
    );
    assert_eq!(lastfm::form_encode(&BTreeMap::new()), "");
}

#[test]
fn should_scrobble_enforces_lastfm_rules() {
    assert!(!lastfm::should_scrobble(0, 0));
    assert!(!lastfm::should_scrobble(30_000, 29_999));
    assert!(!lastfm::should_scrobble(240_000, 29_000));
    assert!(!lastfm::should_scrobble(14_999, 30_000));
    assert!(lastfm::should_scrobble(15_000, 30_000));
    assert!(!lastfm::should_scrobble(15_000, 30_001));
    assert!(lastfm::should_scrobble(15_001, 30_001));
    assert!(!lastfm::should_scrobble(239_999, 600_000));
    assert!(lastfm::should_scrobble(240_000, 600_000));
    assert!(!lastfm::should_scrobble(0, 600_000));
    assert!(lastfm::should_scrobble(u64::MAX, u64::MAX));
}

#[test]
fn config_round_trip_and_secret_isolation() {
    let sb = Sandbox::new("lastfm");
    assert_eq!(lastfm::config_path(), sb.path("lastfm.json"));

    let cfg = LastFmConfig {
        api_key: "key-123".into(),
        api_secret: "super-secret".into(),
        session_key: "sk-456".into(),
        username: "listener".into(),
        enabled: true,
    };
    cfg.save().unwrap();

    let raw = std::fs::read_to_string(lastfm::config_path()).unwrap();
    assert!(raw.contains("super-secret"));
    assert!(raw.contains("sk-456"));
    assert_eq!(LastFmConfig::load(), cfg);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(lastfm::config_path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn config_load_falls_back_on_missing_or_corrupt_file() {
    let _sb = Sandbox::new("lastfm-missing");
    assert_eq!(LastFmConfig::load(), LastFmConfig::default());
    std::fs::write(lastfm::config_path(), "{not json").unwrap();
    assert_eq!(LastFmConfig::load(), LastFmConfig::default());
}

#[test]
fn missing_credentials_and_track_metadata_fail_without_network() {
    let _sb = Sandbox::new("lastfm-guards");
    let cfg = LastFmConfig::default();
    let params = BTreeMap::new();
    assert!(lastfm::signed_request("track.love", &params, &cfg).is_err());
    assert!(lastfm::update_now_playing("Artist", "Title", "", 200, &cfg).is_err());
    assert!(lastfm::scrobble("Artist", "Title", "", 1_700_000_000u64, 200, &cfg).is_err());
    assert!(lastfm::love_track("Artist", "Title", &cfg).is_err());
    assert!(lastfm::unlove_track("Artist", "Title", &cfg).is_err());
    assert!(lastfm::auth_get_session("token", &cfg).is_err());
    assert!(lastfm::track_info("", "Title", "api-key").is_err());
    assert!(lastfm::similar_tracks("Artist", "", "api-key").is_err());
    assert!(lastfm::track_info("Artist", "Title", "").is_err());
}
