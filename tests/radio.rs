mod common;

use common::Sandbox;
use soundgiraffe::library::track_id;
use soundgiraffe::radio::{
    RadioLibrary, Station, default_stations, resolve_playlist_url, station_from_json,
};

#[test]
fn station_new_and_default_stations() {
    let s = Station::new("Test FM", "https://example.org/stream", "Jazz", "SE");
    assert_eq!(s.id, track_id("https://example.org/stream"));
    assert_eq!(s.name, "Test FM");
    assert_eq!(s.genre, "Jazz");
    assert_eq!(s.country, "SE");
    assert_eq!(s.bitrate, 0);
    assert!(s.codec.is_empty());
    assert!(s.homepage.is_empty());
    assert!(s.favicon.is_empty());

    let defaults = default_stations();
    assert!(defaults.len() >= 8);
    let mut urls = std::collections::BTreeSet::new();
    for station in &defaults {
        assert!(station.url.starts_with("https://"));
        assert!(!station.name.is_empty());
        assert!(!station.genre.is_empty());
        assert!(
            urls.insert(station.url.clone()),
            "duplicate URL {}",
            station.url
        );
    }
}

#[test]
fn radio_library_favorites_and_persistence() {
    let sb = Sandbox::new("radio");
    let mut lib = RadioLibrary::with_defaults();
    assert_eq!(lib.favorites.len(), 4);
    assert_eq!(lib.stations.len(), default_stations().len());
    assert_eq!(
        lib.favorites,
        lib.stations
            .iter()
            .take(4)
            .map(|s| s.id.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(RadioLibrary::path(), sb.path("radio.json"));

    let extra = Station::new("Local", "https://example.org/local", "Eclectic", "DE");
    lib.add(extra.clone());
    assert_eq!(lib.station(&extra.id), Some(&extra));
    lib.add(Station::new("Duplicate", &extra.url, "Other", "NO"));
    assert_eq!(
        lib.stations.iter().filter(|s| s.url == extra.url).count(),
        1
    );

    assert!(!lib.is_favorite(&extra.id));
    lib.toggle_favorite(&extra.id);
    assert!(lib.is_favorite(&extra.id));
    lib.toggle_favorite(&extra.id);
    assert!(!lib.is_favorite(&extra.id));

    let fav_id = lib.favorites[0].clone();
    lib.toggle_favorite(&extra.id);
    lib.remove(&fav_id);
    assert!(lib.station(&fav_id).is_none());
    assert!(!lib.is_favorite(&fav_id));

    let path = sb.path("radio.json");
    lib.save(&path).unwrap();
    assert_eq!(RadioLibrary::load(&path), lib);
    assert_eq!(
        RadioLibrary::load(&sb.path("missing.json")),
        RadioLibrary::with_defaults()
    );
    std::fs::write(sb.path("bad.json"), "not json").unwrap();
    assert_eq!(
        RadioLibrary::load(&sb.path("bad.json")),
        RadioLibrary::with_defaults()
    );
}

#[test]
fn station_from_json_and_non_pls_url() {
    let value = serde_json::json!({
        "name": "JSON Radio",
        "url": "https://fallback.example/stream",
        "url_resolved": "https://resolved.example/stream",
        "tags": "Indie,Rock",
        "country": "GB",
        "bitrate": 192,
        "codec": "MP3",
        "homepage": "https://resolved.example",
        "favicon": "https://resolved.example/favicon.png"
    });
    let s = station_from_json(&value);
    assert_eq!(s.name, "JSON Radio");
    assert_eq!(s.url, "https://resolved.example/stream");
    assert_eq!(s.id, track_id("https://resolved.example/stream"));
    assert_eq!(s.genre, "Indie,Rock");
    assert_eq!(s.country, "GB");
    assert_eq!(s.bitrate, 192);
    assert_eq!(s.codec, "MP3");
    assert_eq!(s.homepage, "https://resolved.example");
    assert_eq!(s.favicon, "https://resolved.example/favicon.png");

    let minimal =
        station_from_json(&serde_json::json!({"name": "Minimal", "url": "https://x.example/a"}));
    assert_eq!(minimal.url, "https://x.example/a");
    assert_eq!(minimal.bitrate, 0);
    assert_eq!(minimal.genre, "");

    assert_eq!(
        resolve_playlist_url("https://example.org/live.mp3").unwrap(),
        "https://example.org/live.mp3"
    );
}
