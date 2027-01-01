mod common;

use common::Sandbox;
use serde_json::{Value, json};
use soundgiraffe::library::{Library, Track, track_id};
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::sync::{NowPlaying, SyncServer, SyncState};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "test-token";
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

struct Harness {
    server: SyncServer,
    addr: String,
    state: SyncState,
    _sb: Sandbox,
}

impl Harness {
    fn new() -> Self {
        let sb = Sandbox::new("sync-api");
        let id = track_id("/music/neon-sunrise.mp3");
        let mut library = Library::default();
        library.tracks.push(Track {
            id: id.clone(),
            path: "/music/neon-sunrise.mp3".into(),
            title: "Neon Sunrise".into(),
            artist: "Aurora Field".into(),
            album_artist: String::new(),
            album: "Night Drive".into(),
            genre: "Synth".into(),
            year: 2021,
            track: 1,
            disc: 1,
            duration_ms: 210_000,
            size_bytes: 0,
            rating: 0,
            play_count: 0,
            last_played: 0,
            lyrics: String::new(),
            comment: String::new(),
            cover_path: None,
        });
        let radio = RadioLibrary::with_defaults();
        let now_playing = NowPlaying {
            track_id: id,
            title: "Neon Sunrise".into(),
            artist: "Aurora Field".into(),
            album: "Night Drive".into(),
            position_ms: 12_000,
            duration_ms: 210_000,
            playing: true,
            source: "library".into(),
        };
        let state = SyncState {
            library: Arc::new(Mutex::new(library)),
            radio: Arc::new(Mutex::new(radio)),
            now_playing: Arc::new(Mutex::new(now_playing)),
            token: TOKEN.into(),
            ..SyncState::default()
        };
        let (server, addr) = start_server(state.clone());
        Self {
            server,
            addr,
            state,
            _sb: sb,
        }
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let body_text = body.map(Value::to_string).unwrap_or_default();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.addr
        );
        if let Some(token) = token {
            req.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        if !body_text.is_empty() {
            req.push_str("Content-Type: application/json\r\n");
            req.push_str(&format!("Content-Length: {}\r\n", body_text.len()));
        }
        req.push_str("\r\n");
        req.push_str(&body_text);

        let mut stream = TcpStream::connect(&self.addr).expect("connect sync server");
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
        stream.write_all(req.as_bytes()).expect("send HTTP request");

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
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .expect("HTTP status code");
        let payload = serde_json::from_slice(&raw[head_end + 4..]).expect("JSON response body");
        (status, payload)
    }

    fn stop(mut self) {
        self.server.stop();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("listener address").port()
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

#[test]
fn bearer_token_is_required() {
    let h = Harness::new();

    let (status, body) = h.request("GET", "/api/v1/ping", None, None);
    assert_eq!(status, 401);
    assert_eq!(body["error"], "unauthorized");

    let (status, body) = h.request("GET", "/api/v1/ping", Some("wrong-token"), None);
    assert_eq!(status, 401);
    assert_eq!(body["error"], "unauthorized");

    let (status, body) = h.request("GET", "/api/v1/ping", Some(TOKEN), None);
    assert_eq!(status, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["app"], "SoundGiraffe");
    assert_eq!(body["api_version"], 1);

    h.stop();
}

#[test]
fn library_skins_and_unknown_path() {
    let h = Harness::new();

    let (status, body) = h.request("GET", "/api/v1/library", Some(TOKEN), None);
    assert_eq!(status, 200);
    assert_eq!(body["tracks"].as_array().map(Vec::len), Some(1));
    assert_eq!(body["tracks"][0]["title"], "Neon Sunrise");
    assert_eq!(body["playlists"].as_array().map(Vec::len), Some(0));
    assert!(
        body["radio"]["stations"]
            .as_array()
            .is_some_and(|s| !s.is_empty())
    );
    assert_eq!(body["now_playing"]["title"], "Neon Sunrise");
    assert_eq!(body["now_playing"]["position_ms"], 12_000);
    assert_eq!(body["now_playing"]["playing"], true);
    assert!(body["skins"].as_array().is_some_and(|s| !s.is_empty()));

    let (status, body) = h.request("GET", "/api/v1/skins", Some(TOKEN), None);
    assert_eq!(status, 200);
    let skins = body["skins"].as_array().expect("skins array");
    assert!(skins.len() >= 2);
    assert!(skins.iter().any(|s| s["name"] == "Winamp Classic"));
    assert!(skins.iter().all(|s| s["palette"]["chrome"].is_string()));

    let (status, body) = h.request("GET", "/api/v1/does-not-exist", Some(TOKEN), None);
    assert_eq!(status, 404);
    assert_eq!(body["error"], "not found");

    h.stop();
}

#[test]
fn rating_and_playlist_update_in_memory_library() {
    let h = Harness::new();
    let id = h.state.library.lock().unwrap().tracks[0].id.clone();

    let (status, body) = h.request(
        "POST",
        "/api/v1/rating",
        Some(TOKEN),
        Some(&json!({"id": id, "rating": 4})),
    );
    assert_eq!(status, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["rating"], 4);
    assert_eq!(h.state.library.lock().unwrap().tracks[0].rating, 4);

    let (status, body) = h.request(
        "POST",
        "/api/v1/playlist",
        Some(TOKEN),
        Some(&json!({"name": "Road Trip", "track_ids": [id]})),
    );
    assert_eq!(status, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["name"], "Road Trip");
    assert_eq!(body["count"], 1);
    let playlist_id = body["id"].as_str().expect("playlist id").to_string();
    {
        let lib = h.state.library.lock().unwrap();
        let playlist = lib
            .playlists
            .iter()
            .find(|p| p.id == playlist_id)
            .expect("playlist");
        assert_eq!(playlist.name, "Road Trip");
        assert_eq!(playlist.track_ids, vec![id.clone()]);
    }
    assert!(
        Library::path().exists(),
        "library saved inside config sandbox"
    );

    let (status, body) = h.request("GET", "/api/v1/library", Some(TOKEN), None);
    assert_eq!(status, 200);
    assert_eq!(body["tracks"][0]["rating"], 4);
    assert_eq!(body["playlists"][0]["name"], "Road Trip");
    assert_eq!(body["playlists"][0]["track_ids"][0], id);

    h.stop();
}
