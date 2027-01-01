mod common;

use common::Sandbox;
use serde_json::{Value, json};
use soundgiraffe::library::{AutoPlaylist, Library, Playlist, Track, track_id};
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::sgpl::SgplPlaylist;
use soundgiraffe::sync::{SyncServer, SyncState};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const TOKEN: &str = "sync-files-token";
const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("JSON response body")
    }
}

struct Harness {
    server: SyncServer,
    addr: String,
    state: SyncState,
    sb: Sandbox,
}

impl Harness {
    fn new(name: &str) -> Self {
        let sb = Sandbox::new(name);
        let state = SyncState {
            token: TOKEN.into(),
            ..Default::default()
        };
        let (server, addr) = start_server(state.clone());
        Self {
            server,
            addr,
            state,
            sb,
        }
    }

    fn request(&self, method: &str, path: &str, body: &[u8], headers: &[(&str, &str)]) -> Response {
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n",
            self.addr
        );
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if !body.is_empty()
            && !headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");

        let mut stream = TcpStream::connect(&self.addr).expect("connect sync server");
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        stream.write_all(req.as_bytes()).expect("send HTTP request");
        if !body.is_empty() {
            stream.write_all(body).expect("send HTTP body");
        }

        let mut raw = Vec::new();
        (&mut stream)
            .take(MAX_RESPONSE_BYTES)
            .read_to_end(&mut raw)
            .expect("read HTTP response");
        let head_end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("response headers");
        let head = std::str::from_utf8(&raw[..head_end]).expect("UTF-8 headers");
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .expect("HTTP status code");
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        Response {
            status,
            headers,
            body: raw[head_end + 4..].to_vec(),
        }
    }

    fn get(&self, path: &str) -> Response {
        self.request("GET", path, &[], &[])
    }

    fn post_json(&self, path: &str, value: &Value) -> Response {
        let body = value.to_string();
        self.request(
            "POST",
            path,
            body.as_bytes(),
            &[("Content-Type", "application/json")],
        )
    }

    fn stop(mut self) {
        self.server.stop();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind ephemeral port")
        .local_addr()
        .expect("listener address")
        .port()
}

fn start_server(state: SyncState) -> (SyncServer, String) {
    for _ in 0..10 {
        let port = free_port();
        if let Ok(server) = SyncServer::start("127.0.0.1", port, state.clone()) {
            let addr = server.addr().to_string();
            return (server, addr);
        }
    }
    panic!("could not bind a loopback sync server");
}

fn make_track(id: &str, path: &str, title: &str, artist: &str) -> Track {
    Track {
        id: id.to_string(),
        path: path.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album_artist: String::new(),
        album: "Night Drive".into(),
        genre: "Synth".into(),
        year: 2021,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 0,
        rating: 0,
        play_count: 0,
        last_played: 0,
        lyrics: "la la la".into(),
        comment: "Great track".into(),
        cover_path: None,
    }
}

fn sample_audio(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[test]
fn sync_state_exposes_sgpl_playlists_with_metadata_and_file_inventory() {
    let h = Harness::new("sync-state");
    let audio = sample_audio(4096);
    let path = h.sb.path("neon-sunrise.mp3");
    std::fs::write(&path, &audio).expect("write audio file");
    let path_str = path.to_string_lossy().into_owned();
    let id = track_id(&path_str);
    {
        let mut lib = h.state.library.lock().unwrap();
        let mut track = make_track(&id, &path_str, "Neon Sunrise", "Aurora Field");
        track.rating = 4;
        track.play_count = 7;
        lib.tracks.push(track);
        lib.playlists.push(Playlist {
            id: "pl-static".into(),
            name: "Road Trip".into(),
            track_ids: vec![id.clone()],
            auto: None,
        });
        lib.playlists.push(Playlist {
            id: "pl-auto".into(),
            name: "Aurora Mix".into(),
            track_ids: Vec::new(),
            auto: Some(AutoPlaylist {
                artist_contains: "Aurora".into(),
                ..Default::default()
            }),
        });
    }
    *h.state.radio.lock().unwrap() = RadioLibrary::with_defaults();

    let resp = h.get("/api/v1/sync/state");
    assert_eq!(resp.status, 200);
    let state = resp.json();
    assert_eq!(state["api_version"], 1);
    assert!(state["server_time_ms"].as_u64().unwrap_or(0) > 0);
    assert_eq!(state["library_revision"], 0);
    assert_eq!(state["playlist_revision"], 0);
    assert_eq!(state["tracks"].as_array().map(Vec::len), Some(1));
    assert!(state["radio"].as_array().is_some_and(|r| !r.is_empty()));
    assert!(state["skins"].as_array().is_some_and(|s| !s.is_empty()));

    let playlists = state["playlists"].as_array().expect("playlists array");
    assert_eq!(playlists.len(), 2);
    let static_pl = playlists
        .iter()
        .find(|p| p["id"] == "pl-static")
        .expect("static sgpl playlist");
    assert_eq!(static_pl["format"], "sgpl");
    assert_eq!(static_pl["version"], 1);
    assert_eq!(static_pl["name"], "Road Trip");
    let entry = &static_pl["entries"][0];
    assert_eq!(entry["track_id"], id);
    assert_eq!(entry["rating"], 4);
    assert_eq!(entry["play_count"], 7);
    assert_eq!(entry["mood"], "Synth");
    assert_eq!(entry["notes"], "Great track");
    assert!(
        entry["tags"]
            .as_array()
            .is_some_and(|t| t.iter().any(|v| v == "Synth"))
    );
    assert_eq!(entry["custom"]["year"], "2021");
    assert_eq!(entry["custom"]["lyrics"], "la la la");
    assert_eq!(static_pl["metadata"]["source"], "desktop");

    let auto_pl = playlists
        .iter()
        .find(|p| p["id"] == "pl-auto")
        .expect("auto sgpl playlist");
    assert!(auto_pl["rules"].is_object());
    assert_eq!(auto_pl["entries"][0]["track_id"], id);

    let sgpl_file = h.sb.path("playlists/pl-static.sgpl");
    assert!(sgpl_file.exists(), "sgpl playlist persisted");
    let loaded = SgplPlaylist::load(&sgpl_file).expect("load persisted sgpl");
    assert_eq!(loaded.id, "pl-static");
    assert_eq!(loaded.entries.len(), 1);

    let files = state["files"].as_array().expect("file inventory");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["track_id"], id);
    assert_eq!(files[0]["size_bytes"], audio.len());
    assert!(files[0]["mtime_ms"].as_u64().unwrap_or(0) > 0);
    assert_eq!(files[0]["available"], true);

    h.stop();
}

#[test]
fn file_get_streams_full_range_and_rejects_unknown_or_traversal() {
    let h = Harness::new("sync-files-get");
    let audio = sample_audio(4096);
    let path = h.sb.path("night-drive.mp3");
    std::fs::write(&path, &audio).expect("write audio file");
    let path_str = path.to_string_lossy().into_owned();
    let id = track_id(&path_str);
    let missing = h.sb.path("deleted.mp3");
    let missing_id = track_id(&missing.to_string_lossy());
    {
        let mut lib = h.state.library.lock().unwrap();
        lib.tracks
            .push(make_track(&id, &path_str, "Night Drive", "Aurora Field"));
        lib.tracks.push(make_track(
            &missing_id,
            &missing.to_string_lossy(),
            "Gone",
            "Aurora Field",
        ));
    }

    let resp = h.get(&format!("/api/v1/files/{id}"));
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("content-type"), Some("audio/mpeg"));
    assert_eq!(resp.header("content-length"), Some("4096"));
    assert_eq!(resp.body, audio);

    let resp = h.request(
        "GET",
        &format!("/api/v1/files/{id}"),
        &[],
        &[("Range", "bytes=100-199")],
    );
    assert_eq!(resp.status, 206);
    assert_eq!(resp.header("content-range"), Some("bytes 100-199/4096"));
    assert_eq!(resp.header("content-length"), Some("100"));
    assert_eq!(resp.body, audio[100..200]);

    let resp = h.request(
        "GET",
        &format!("/api/v1/files/{id}"),
        &[],
        &[("Range", "bytes=4000-")],
    );
    assert_eq!(resp.status, 206);
    assert_eq!(resp.header("content-range"), Some("bytes 4000-4095/4096"));
    assert_eq!(resp.body, audio[4000..]);

    for bad in [
        "/api/v1/files/0000000000000000",
        "/api/v1/files/..%2f..%2fetc%2fpasswd",
        "/api/v1/files/../../etc/passwd",
        &format!("/api/v1/files/{missing_id}"),
    ] {
        let resp = h.get(bad);
        assert_eq!(resp.status, 404, "expected 404 for {bad}");
    }

    h.stop();
}

#[test]
fn file_post_upload_adds_track_to_library() {
    let h = Harness::new("sync-files-post");
    let audio = b"uploaded-audio-payload-1234567890";
    let resp = h.request(
        "POST",
        "/api/v1/files/upload-one",
        audio,
        &[
            ("Content-Type", "application/octet-stream"),
            ("X-SG-Ext", "mp3"),
            ("X-SG-Title", "Sunset%20Drive"),
            ("X-SG-Artist", "Aurora+Field"),
            ("X-SG-Album", "Night%20Drive"),
            ("X-SG-Genre", "Synth"),
            ("X-SG-Year", "2024"),
        ],
    );
    assert_eq!(resp.status, 200);
    let body = resp.json();
    assert_eq!(body["ok"], true);
    let track = &body["track"];
    assert_eq!(track["id"], "upload-one");
    assert_eq!(track["title"], "Sunset Drive");
    assert_eq!(track["artist"], "Aurora Field");
    assert_eq!(track["album"], "Night Drive");
    assert_eq!(track["genre"], "Synth");
    assert_eq!(track["year"], 2024);
    assert_eq!(track["size_bytes"], audio.len());

    let saved_path = h.sb.path("synced/upload-one.mp3");
    assert_eq!(std::fs::read(&saved_path).unwrap(), audio);
    let persisted = Library::load(&Library::path());
    assert_eq!(
        persisted
            .track_by_id("upload-one")
            .map(|t| t.title.as_str()),
        Some("Sunset Drive")
    );

    let resp = h.get("/api/v1/files/upload-one");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, audio);

    let state = h.get("/api/v1/sync/state").json();
    let file = state["files"]
        .as_array()
        .expect("files")
        .iter()
        .find(|f| f["track_id"] == "upload-one")
        .expect("uploaded file entry");
    assert_eq!(file["size_bytes"], audio.len());
    assert_eq!(file["available"], true);
    assert!(state["library_revision"].as_u64().unwrap_or(0) >= 1);

    let resp = h.request(
        "POST",
        "/api/v1/files/bad-ext",
        b"data",
        &[("X-SG-Ext", "../evil")],
    );
    assert_eq!(resp.status, 400);

    h.stop();
}

#[test]
fn delta_merges_rating_playlists_and_stations_with_lww_conflicts() {
    let h = Harness::new("sync-files-delta");
    let first = h.sb.path("first.mp3");
    let second = h.sb.path("second.mp3");
    std::fs::write(&first, b"first-audio").expect("write first audio");
    std::fs::write(&second, b"second-audio").expect("write second audio");
    let id1 = track_id(&first.to_string_lossy());
    let id2 = track_id(&second.to_string_lossy());
    {
        let mut lib = h.state.library.lock().unwrap();
        lib.tracks.push(make_track(
            &id1,
            &first.to_string_lossy(),
            "First",
            "Aurora Field",
        ));
        lib.tracks.push(make_track(
            &id2,
            &second.to_string_lossy(),
            "Second",
            "Aurora Field",
        ));
        lib.playlists.push(Playlist {
            id: "pl-old".into(),
            name: "Old List".into(),
            track_ids: vec![id2.clone()],
            auto: None,
        });
    }
    *h.state.radio.lock().unwrap() = RadioLibrary::with_defaults();

    let delta1 = json!({
        "device_id": "android-1",
        "base_library_revision": 0,
        "base_playlist_revision": 0,
        "ratings": [{"track_id": id1, "rating": 4, "modified_ms": 1000}],
        "play_counts": [{"track_id": id1, "delta": 3, "modified_ms": 1000}],
        "playlists_upsert": [
            {
                "id": "pl-roadtrip",
                "name": "Road Trip",
                "modified_ms": 1000,
                "entries": [{"track_id": id1, "notes": "opening track"}]
            },
            {
                "id": "pl-smart",
                "name": "Top Rated",
                "modified_ms": 1000,
                "rules": {"rule": {"kind": "condition", "field": "rating", "op": ">=", "value": "4"}}
            }
        ],
        "playlists_delete": [],
        "stations_upsert": [
            {"id": "st-test", "name": "Test FM", "url": "http://example.org/stream", "genre": "Jazz", "country": "SE"}
        ]
    });
    let resp = h.post_json("/api/v1/sync/delta", &delta1);
    assert_eq!(resp.status, 200);
    let body = resp.json();
    assert_eq!(body["ok"], true);
    assert_eq!(body["library_revision"], 1);
    assert_eq!(body["playlist_revision"], 1);
    assert_eq!(body["conflicts"], 0);
    assert_eq!(body["state"]["api_version"], 1);
    assert_eq!(body["state"]["library_revision"], 1);
    assert_eq!(body["state"]["playlist_revision"], 1);

    let track1 = body["state"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id1)
        .expect("first track");
    assert_eq!(track1["rating"], 4);
    assert_eq!(track1["play_count"], 3);
    let playlists = body["state"]["playlists"].as_array().unwrap();
    let roadtrip = playlists
        .iter()
        .find(|p| p["id"] == "pl-roadtrip")
        .expect("roadtrip playlist");
    assert_eq!(roadtrip["entries"][0]["track_id"], id1);
    assert_eq!(roadtrip["entries"][0]["notes"], "opening track");
    assert_eq!(roadtrip["entries"][0]["rating"], 4);
    let smart = playlists
        .iter()
        .find(|p| p["id"] == "pl-smart")
        .expect("smart playlist");
    assert!(smart["rules"].is_object());
    assert!(
        body["state"]["radio"]
            .as_array()
            .is_some_and(|r| r.iter().any(|s| s["name"] == "Test FM"))
    );
    assert!(h.sb.path("playlists/pl-roadtrip.sgpl").exists());
    assert!(h.sb.path("playlists/pl-smart.sgpl").exists());
    assert!(h.sb.path("radio.json").exists());
    {
        let lib = h.state.library.lock().unwrap();
        let smart = lib.playlists.iter().find(|p| p.id == "pl-smart").unwrap();
        assert_eq!(smart.auto.as_ref().map(|a| a.min_rating), Some(4));
    }
    assert!(!h.state.device_log.is_empty());

    let delta2 = json!({
        "device_id": "android-1",
        "base_library_revision": 1,
        "base_playlist_revision": 1,
        "ratings": [
            {"track_id": id1, "rating": 1, "modified_ms": 500},
            {"track_id": id2, "rating": 5, "modified_ms": 2000}
        ],
        "play_counts": [{"track_id": id1, "delta": 2, "modified_ms": 2000}],
        "playlists_upsert": [
            {
                "id": "pl-roadtrip",
                "name": "Road Trip",
                "modified_ms": 500,
                "entries": [{"track_id": id2}]
            }
        ],
        "playlists_delete": ["pl-old"],
        "stations_upsert": []
    });
    let resp = h.post_json("/api/v1/sync/delta", &delta2);
    assert_eq!(resp.status, 200);
    let body = resp.json();
    assert_eq!(body["ok"], true);
    assert_eq!(body["library_revision"], 2);
    assert_eq!(body["playlist_revision"], 2);
    assert_eq!(body["conflicts"], 2);

    let tracks = body["state"]["tracks"].as_array().unwrap();
    let track1 = tracks.iter().find(|t| t["id"] == id1).unwrap();
    let track2 = tracks.iter().find(|t| t["id"] == id2).unwrap();
    assert_eq!(track1["rating"], 4, "stale rating rejected by LWW");
    assert_eq!(track1["play_count"], 5);
    assert_eq!(track2["rating"], 5, "newer rating applied");
    let playlists = body["state"]["playlists"].as_array().unwrap();
    let roadtrip = playlists
        .iter()
        .find(|p| p["id"] == "pl-roadtrip")
        .expect("roadtrip playlist");
    assert_eq!(
        roadtrip["entries"][0]["track_id"], id1,
        "stale playlist rejected"
    );
    assert!(
        playlists.iter().all(|p| p["id"] != "pl-old"),
        "playlist deleted"
    );
    assert!(!h.sb.path("playlists/pl-old.sgpl").exists());
    assert!(Library::path().exists());

    h.stop();
}

#[test]
fn file_get_rejects_unsatisfiable_range_and_bad_delta() {
    let h = Harness::new("sync-files-errors");
    let audio = sample_audio(64);
    let path = h.sb.path("short.mp3");
    std::fs::write(&path, &audio).expect("write audio file");
    let path_str = path.to_string_lossy().into_owned();
    let id = track_id(&path_str);
    h.state.library.lock().unwrap().tracks.push(make_track(
        &id,
        &path_str,
        "Short",
        "Aurora Field",
    ));

    let resp = h.request(
        "GET",
        &format!("/api/v1/files/{id}"),
        &[],
        &[("Range", "bytes=100-200")],
    );
    assert_eq!(resp.status, 416);

    let bad_delta = h.post_json("/api/v1/sync/delta", &json!({"ratings": "not-an-array"}));
    assert_eq!(bad_delta.status, 400);

    h.stop();
}
