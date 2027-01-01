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

const TOKEN: &str = "sync-errors-token";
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
        let sb = Sandbox::new("sync-errors");
        let id = track_id("/music/night-drive.mp3");
        let mut library = Library::default();
        library.tracks.push(Track {
            id: id.clone(),
            path: "/music/night-drive.mp3".into(),
            title: "Night Drive".into(),
            artist: "Aurora Field".into(),
            album_artist: String::new(),
            album: "Midnight".into(),
            genre: "Synth".into(),
            year: 2022,
            track: 1,
            disc: 1,
            duration_ms: 180_000,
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
            title: "Night Drive".into(),
            artist: "Aurora Field".into(),
            album: "Midnight".into(),
            position_ms: 0,
            duration_ms: 180_000,
            playing: false,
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
        body: Option<&str>,
    ) -> (u16, Value) {
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.addr
        );
        if let Some(token) = token {
            req.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        if let Some(body) = body {
            req.push_str("Content-Type: application/json\r\n");
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");
        if let Some(body) = body {
            req.push_str(body);
        }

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
fn malformed_json_on_rating_and_playcount_returns_400() {
    let h = Harness::new();
    let before = h.state.library.lock().unwrap().clone();

    let (status, body) = h.request("POST", "/api/v1/rating", Some(TOKEN), Some("{broken"));
    assert_eq!(status, 400);
    assert_eq!(body["error"], "bad JSON");

    let (status, body) = h.request("POST", "/api/v1/playcount", Some(TOKEN), Some("[1,"));
    assert_eq!(status, 400);
    assert_eq!(body["error"], "bad JSON");

    assert_eq!(*h.state.library.lock().unwrap(), before);
    assert!(!Library::path().exists(), "no library write on bad JSON");

    h.stop();
}

#[test]
fn unknown_track_id_returns_404() {
    let h = Harness::new();
    let before = h.state.library.lock().unwrap().clone();

    let body = json!({"id": "no-such-track", "rating": 5}).to_string();
    let (status, resp) = h.request("POST", "/api/v1/rating", Some(TOKEN), Some(&body));
    assert_eq!(status, 404);
    assert_eq!(resp["error"], "track not found");

    let body = json!({"id": "no-such-track", "delta": 3}).to_string();
    let (status, resp) = h.request("POST", "/api/v1/playcount", Some(TOKEN), Some(&body));
    assert_eq!(status, 404);
    assert_eq!(resp["error"], "track not found");

    assert_eq!(*h.state.library.lock().unwrap(), before);

    h.stop();
}

#[test]
fn delete_unknown_playlist_returns_404() {
    let h = Harness::new();

    let (status, body) = h.request(
        "DELETE",
        "/api/v1/playlist?id=no-such-playlist",
        Some(TOKEN),
        None,
    );
    assert_eq!(status, 404);
    assert_eq!(body["error"], "playlist not found");
    assert!(h.state.library.lock().unwrap().playlists.is_empty());

    h.stop();
}

#[test]
fn missing_playlist_name_returns_400() {
    let h = Harness::new();
    let before = h.state.library.lock().unwrap().clone();

    for body in ["{}", r#"{"name": "   ", "track_ids": []}"#] {
        let (status, resp) = h.request("POST", "/api/v1/playlist", Some(TOKEN), Some(body));
        assert_eq!(status, 400);
        assert_eq!(resp["error"], "missing playlist name");
    }
    assert_eq!(*h.state.library.lock().unwrap(), before);

    h.stop();
}

#[test]
fn invalid_station_url_returns_400() {
    let h = Harness::new();
    let before = h.state.radio.lock().unwrap().clone();

    for url in ["ftp://example.org/stream", "not-a-url"] {
        let body = json!({"station": {"name": "Bad FM", "url": url}}).to_string();
        let (status, resp) = h.request("POST", "/api/v1/radio", Some(TOKEN), Some(&body));
        assert_eq!(status, 400);
        assert_eq!(resp["error"], "invalid station");
    }
    assert_eq!(*h.state.radio.lock().unwrap(), before);

    h.stop();
}

#[test]
fn nowplaying_updates_shared_state() {
    let h = Harness::new();
    let id = h.state.library.lock().unwrap().tracks[0].id.clone();
    let expected = NowPlaying {
        track_id: id.clone(),
        title: "Night Drive".into(),
        artist: "Aurora Field".into(),
        album: "Midnight".into(),
        position_ms: 42_000,
        duration_ms: 180_000,
        playing: true,
        source: "library".into(),
    };
    let body = serde_json::to_string(&expected).expect("serialize NowPlaying");

    let (status, resp) = h.request("POST", "/api/v1/nowplaying", Some(TOKEN), Some(&body));
    assert_eq!(status, 200);
    assert_eq!(resp["ok"], true);
    assert_eq!(*h.state.now_playing.lock().unwrap(), expected);

    let (status, lib) = h.request("GET", "/api/v1/library", Some(TOKEN), None);
    assert_eq!(status, 200);
    assert_eq!(lib["now_playing"]["position_ms"], 42_000);
    assert_eq!(lib["now_playing"]["playing"], true);

    h.stop();
}

#[test]
fn skins_returns_json_array() {
    let h = Harness::new();

    let (status, body) = h.request("GET", "/api/v1/skins", Some(TOKEN), None);
    assert_eq!(status, 200);
    let skins = body["skins"].as_array().expect("skins array");
    assert!(skins.len() >= 2);
    assert!(
        skins
            .iter()
            .all(|s| s["name"].is_string() && s["palette"].is_object())
    );

    h.stop();
}

#[test]
fn wrong_bearer_token_returns_401_on_post() {
    let h = Harness::new();
    let before = h.state.library.lock().unwrap().clone();
    let body = json!({"id": h.state.library.lock().unwrap().tracks[0].id, "rating": 5}).to_string();

    let (status, resp) = h.request("POST", "/api/v1/rating", Some("wrong-token"), Some(&body));
    assert_eq!(status, 401);
    assert_eq!(resp["error"], "unauthorized");

    let (status, resp) = h.request("POST", "/api/v1/rating", None, Some(&body));
    assert_eq!(status, 401);
    assert_eq!(resp["error"], "unauthorized");

    assert_eq!(*h.state.library.lock().unwrap(), before);

    h.stop();
}
