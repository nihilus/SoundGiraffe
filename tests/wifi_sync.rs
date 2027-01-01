mod common;

use common::Sandbox;
use serde_json::{Value, json};
use soundgiraffe::library::{Track, track_id};
use soundgiraffe::sync::{DISCOVERY_PORT, SyncServer, SyncState};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

const TOKEN: &str = "wifi-sync-token";
const IO_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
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
    port: u16,
    state: SyncState,
    sb: Sandbox,
}

impl Harness {
    fn start(name: &str, bind: &str) -> Self {
        let sb = Sandbox::new(name);
        let state = SyncState {
            token: TOKEN.into(),
            ..Default::default()
        };
        let (server, port) = start_server(bind, state.clone());
        Self {
            server,
            addr: format!("127.0.0.1:{port}"),
            port,
            state,
            sb,
        }
    }

    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Response {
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
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        )
    }

    fn stop(mut self) {
        self.server.stop();
    }
}

fn free_port(bind: &str) -> u16 {
    TcpListener::bind(format!("{bind}:0"))
        .expect("bind ephemeral port")
        .local_addr()
        .expect("listener address")
        .port()
}

fn start_server(bind: &str, state: SyncState) -> (SyncServer, u16) {
    for _ in 0..10 {
        let port = free_port(bind);
        if let Ok(server) = SyncServer::start(bind, port, state.clone()) {
            return (server, port);
        }
    }
    panic!("could not bind a sync server on {bind}");
}

fn make_track(id: &str, path: &str) -> Track {
    Track {
        id: id.to_string(),
        path: path.to_string(),
        title: "Wi-Fi Track".into(),
        artist: "Aurora Field".into(),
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
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

#[test]
fn udp_discovery_answers_without_token() {
    let probe_socket = match UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) {
        Ok(socket) => socket,
        Err(e) => {
            eprintln!(
                "skipping UDP discovery test: UDP port {DISCOVERY_PORT} is already in use ({e})"
            );
            return;
        }
    };
    drop(probe_socket);

    // The discovery beacon starts on a LAN bind; all client traffic stays on loopback.
    let h = Harness::start("wifi-discovery", "0.0.0.0");
    let client = UdpSocket::bind("127.0.0.1:0").expect("bind UDP probe socket");
    client.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    client
        .send_to(b"SG_DISCOVER", ("127.0.0.1", DISCOVERY_PORT))
        .expect("send discovery probe");

    let mut buf = [0u8; 2048];
    let (len, from) = client.recv_from(&mut buf).expect("receive discovery reply");
    assert_eq!(from.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    let reply: Value = serde_json::from_slice(&buf[..len]).expect("discovery reply JSON");
    assert_eq!(reply["app"], "SoundGiraffe");
    assert_eq!(reply["api_version"], 1);
    assert_eq!(reply["port"], h.port);
    assert!(
        reply.get("token").is_none(),
        "discovery reply leaked a token"
    );
    assert!(
        reply.get("sync_token").is_none(),
        "discovery reply leaked a sync_token"
    );

    h.stop();
}

#[test]
fn http_sync_v1_serves_state_and_files_and_increments_revisions() {
    let h = Harness::start("wifi-sync-http", "127.0.0.1");
    let audio: Vec<u8> = (0..512).map(|i| (i % 251) as u8).collect();
    let path = h.sb.path("wifi-track.mp3");
    std::fs::write(&path, &audio).expect("write audio file");
    let path_str = path.to_string_lossy().into_owned();
    let id = track_id(&path_str);
    h.state
        .library
        .lock()
        .unwrap()
        .tracks
        .push(make_track(&id, &path_str));

    let ping = h.get("/api/v1/ping");
    assert_eq!(ping.status, 200);
    let ping_body = ping.json();
    assert_eq!(ping_body["ok"], true);
    assert_eq!(ping_body["app"], "SoundGiraffe");
    assert_eq!(ping_body["api_version"], 1);

    let state = h.get("/api/v1/sync/state");
    assert_eq!(state.status, 200);
    let state_body = state.json();
    assert_eq!(state_body["api_version"], 1);
    assert_eq!(state_body["library_revision"], 0);
    assert_eq!(state_body["playlist_revision"], 0);
    let file = state_body["files"]
        .as_array()
        .expect("file inventory")
        .iter()
        .find(|f| f["track_id"] == id)
        .expect("synced file entry");
    assert_eq!(file["size_bytes"], audio.len());
    assert_eq!(file["available"], true);

    let full = h.get(&format!("/api/v1/files/{id}"));
    assert_eq!(full.status, 200);
    assert_eq!(full.body, audio);

    let partial = h.request(
        "GET",
        &format!("/api/v1/files/{id}"),
        &[("Range", "bytes=10-25")],
        &[],
    );
    assert_eq!(partial.status, 206);
    assert_eq!(partial.header("content-range"), Some("bytes 10-25/512"));
    assert_eq!(partial.body, audio[10..26]);

    let delta = h.post_json(
        "/api/v1/sync/delta",
        &json!({
            "device_id": "wifi-client",
            "base_library_revision": 0,
            "base_playlist_revision": 0,
            "ratings": [{"track_id": id, "rating": 4, "modified_ms": 1000}],
        }),
    );
    assert_eq!(delta.status, 200);
    let delta_body = delta.json();
    assert_eq!(delta_body["ok"], true);
    assert_eq!(delta_body["library_revision"], 1);
    assert_eq!(delta_body["playlist_revision"], 1);
    assert_eq!(delta_body["state"]["api_version"], 1);
    assert_eq!(delta_body["state"]["library_revision"], 1);
    assert_eq!(h.get("/api/v1/sync/state").json()["library_revision"], 1);

    let delta2 = h.post_json(
        "/api/v1/sync/delta",
        &json!({
            "device_id": "wifi-client",
            "base_library_revision": 1,
            "base_playlist_revision": 1,
            "ratings": [],
        }),
    );
    assert_eq!(delta2.status, 200);
    assert_eq!(delta2.json()["library_revision"], 2);
    assert_eq!(delta2.json()["playlist_revision"], 2);

    h.stop();
}
