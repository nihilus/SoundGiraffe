mod common;

use common::Sandbox;
use serde_json::{Value, json};
use soundgiraffe::library::{Library, Playlist, Track, track_id};
use soundgiraffe::plugins::{DeclarativePlugin, PluginHost, SoundGiraffePlugin};
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::sync::{RateLimiter, SyncServer, SyncState, generate_sync_token};
use soundgiraffe::usb_sync::{
    BUNDLE_LAYOUT_VERSION, BUNDLE_VERSION, MANIFEST_NAME, bundle_status, export_bundle,
    import_bundle, manifest_md5, verify_bundle,
};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOKEN: &str = "parity-sync-plugin-token";
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

fn make_track(path: &str, title: &str, artist: &str, album: &str) -> Track {
    Track {
        id: track_id(path),
        path: path.into(),
        title: title.into(),
        artist: artist.into(),
        album_artist: String::new(),
        album: album.into(),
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

fn request(
    addr: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> (u16, Value) {
    let body_text = body.map(Value::to_string).unwrap_or_default();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    if let Some(token) = token {
        req.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if !body_text.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body_text.len()));
    }
    req.push_str("\r\n");
    req.push_str(&body_text);

    let mut stream = TcpStream::connect(addr).expect("connect sync server");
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

fn get(addr: &str, path: &str) -> (u16, Value) {
    request(addr, "GET", path, Some(TOKEN), None)
}

fn post(addr: &str, path: &str, body: Value) -> (u16, Value) {
    request(addr, "POST", path, Some(TOKEN), Some(&body))
}

#[test]
fn sync_token_uses_os_entropy_and_has_expected_shape() {
    let first = generate_sync_token();
    let second = generate_sync_token();

    assert!(first.starts_with("sg-"));
    assert_eq!(first.len(), 3 + 32);
    assert!(first[3..].bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(second.starts_with("sg-"));
    assert_eq!(second.len(), first.len());
    assert_ne!(first, second);
}

#[test]
fn rate_limiter_enforces_sliding_window_and_reset() {
    let limiter = RateLimiter::new(2, Duration::from_secs(10));
    let ip = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1));
    let other = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));
    let start = Instant::now();

    assert!(limiter.allow_at(ip, start));
    assert!(limiter.allow_at(ip, start + Duration::from_secs(1)));
    assert!(!limiter.allow_at(ip, start + Duration::from_secs(2)));
    assert!(
        !limiter.allow_at(other, start + Duration::from_secs(2)),
        "global limit applies across IPs"
    );

    limiter.reset();
    assert!(limiter.allow_at(ip, start + Duration::from_secs(3)));
    assert!(limiter.allow_at(ip, start + Duration::from_secs(4)));
    assert!(!limiter.allow_at(ip, start + Duration::from_secs(5)));
    assert!(
        limiter.allow_at(ip, start + Duration::from_secs(20)),
        "entries older than the window expire"
    );
}

#[test]
fn sync_server_returns_429_after_rate_limit_and_resets() {
    let _sb = Sandbox::new("parity-rate-limit");
    let state = SyncState {
        token: TOKEN.into(),
        ..SyncState::default()
    };
    let (mut server, addr) = start_server(state);

    for i in 0..soundgiraffe::sync::RATE_LIMIT_MAX_REQUESTS {
        let (status, body) = get(&addr, "/api/v1/ping");
        assert_eq!(status, 200, "request {i} should be allowed: {body}");
        assert_eq!(body["ok"], true);
    }

    let (status, body) = get(&addr, "/api/v1/ping");
    assert_eq!(status, 429);
    assert_eq!(body["error"], "rate limit exceeded");

    server.reset_rate_limit();
    let (status, body) = get(&addr, "/api/v1/ping");
    assert_eq!(status, 200);
    assert_eq!(body["ok"], true);

    server.stop();
}

#[test]
fn queue_playback_search_and_playlist_tracks_endpoints() {
    let _sb = Sandbox::new("parity-sync-endpoints");
    let track_a = make_track(
        "/music/neon.mp3",
        "Neon Sunrise",
        "Aurora Field",
        "Night Drive",
    );
    let track_b = make_track("/music/ice.mp3", "Ice", "Boreal", "Winter");
    let mut library = Library::default();
    library.tracks.push(track_a.clone());
    library.tracks.push(track_b.clone());
    library.playlists.push(Playlist {
        id: "pl-parity".into(),
        name: "Parity List".into(),
        track_ids: vec![track_b.id.clone(), track_a.id.clone()],
        auto: None,
    });
    let state = SyncState {
        library: Arc::new(Mutex::new(library)),
        radio: Arc::new(Mutex::new(RadioLibrary::default())),
        token: TOKEN.into(),
        ..SyncState::default()
    };
    let (mut server, addr) = start_server(state.clone());

    let (status, body) = get(&addr, "/api/v1/queue");
    assert_eq!(status, 200);
    assert_eq!(body["queue"], json!([]));
    assert_eq!(body["queue_pos"], 0);
    assert_eq!(body["shuffle"], false);
    assert_eq!(body["repeat"], "all");

    let queue_ids = vec![track_a.id.clone(), track_b.id.clone()];
    let (status, body) = post(
        &addr,
        "/api/v1/queue",
        json!({
            "queue": queue_ids,
            "queue_pos": 0,
            "shuffle": false,
            "repeat": "all",
        }),
    );
    assert_eq!(status, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["queue"].as_array().map(Vec::len), Some(2));

    let (status, body) = post(
        &addr,
        "/api/v1/queue",
        json!({"shuffle": true, "queue_pos": 1}),
    );
    assert_eq!(status, 200);
    assert_eq!(body["shuffle"], true);
    assert_eq!(body["queue_pos"], 1);
    assert_eq!(body["repeat"], "all");

    let (status, body) = post(&addr, "/api/v1/queue", json!({"repeat": "bogus"}));
    assert_eq!(status, 400);
    assert_eq!(body["error"], "invalid repeat");

    let (status, body) = get(&addr, "/api/v1/queue");
    assert_eq!(status, 200);
    assert_eq!(body["queue"], json!(queue_ids));
    assert_eq!(body["queue_pos"], 1);
    assert_eq!(body["shuffle"], true);

    let (status, body) = post(&addr, "/api/v1/playback", json!({"action": "play"}));
    assert_eq!(status, 200);
    assert_eq!(body["ok"], true);
    assert_eq!(body["playing"], true);
    assert_eq!(body["now_playing"]["track_id"], track_b.id);
    assert_eq!(body["now_playing"]["title"], "Ice");
    assert_eq!(state.now_playing.lock().unwrap().track_id, track_b.id);

    let (status, body) = post(&addr, "/api/v1/playback", json!({"action": "pause"}));
    assert_eq!(status, 200);
    assert_eq!(body["now_playing"]["playing"], false);
    assert_eq!(body["playing"], false);

    let (status, body) = post(&addr, "/api/v1/playback", json!({"action": "prev"}));
    assert_eq!(status, 200);
    assert_eq!(body["queue_pos"], 0);
    assert_eq!(body["now_playing"]["track_id"], track_a.id);
    assert_eq!(body["now_playing"]["playing"], true);

    let (status, body) = post(&addr, "/api/v1/playback", json!({"action": "next"}));
    assert_eq!(status, 200);
    assert_eq!(body["queue_pos"], 1);
    assert_eq!(body["now_playing"]["track_id"], track_b.id);

    let (status, body) = post(&addr, "/api/v1/playback", json!({"action": "next"}));
    assert_eq!(status, 200);
    assert_eq!(body["queue_pos"], 0);
    assert_eq!(body["now_playing"]["track_id"], track_a.id);

    let (status, body) = post(
        &addr,
        "/api/v1/playback",
        json!({"action": "play", "track_id": track_b.id}),
    );
    assert_eq!(status, 200);
    assert_eq!(body["queue_pos"], 1);
    assert_eq!(body["now_playing"]["track_id"], track_b.id);

    let (status, body) = post(
        &addr,
        "/api/v1/playback",
        json!({"action": "play", "track_id": "missing-track"}),
    );
    assert_eq!(status, 404);
    assert_eq!(body["error"], "track not found");

    let (status, body) = post(&addr, "/api/v1/playback", json!({"action": "rewind"}));
    assert_eq!(status, 400);
    assert!(body["error"].as_str().is_some_and(|e| e.contains("rewind")));

    let (status, body) = get(&addr, "/api/v1/search?q=Neon%20Sunrise");
    assert_eq!(status, 200);
    assert_eq!(body["count"], 1);
    assert_eq!(body["total"], 1);
    assert_eq!(body["tracks"][0]["id"], track_a.id);
    assert_eq!(body["results"][0]["id"], track_a.id);

    let (status, body) = get(&addr, "/api/v1/search?q=a&limit=1");
    assert_eq!(status, 200);
    assert_eq!(body["count"], 1);
    assert_eq!(body["total"], 2);
    assert_eq!(body["limit"], 1);

    let (status, body) = get(&addr, "/api/v1/search?q=aurora+field");
    assert_eq!(status, 200);
    assert_eq!(body["total"], 1);
    assert_eq!(body["tracks"][0]["artist"], "Aurora Field");

    let (status, body) = get(&addr, "/api/v1/playlists/pl-parity/tracks");
    assert_eq!(status, 200);
    assert_eq!(body["id"], "pl-parity");
    assert_eq!(body["name"], "Parity List");
    assert_eq!(
        body["track_ids"],
        json!(vec![track_b.id.clone(), track_a.id.clone()])
    );
    assert_eq!(body["count"], 2);
    assert_eq!(body["tracks"][0]["id"], track_b.id);
    assert_eq!(body["tracks"][1]["id"], track_a.id);

    let (status, body) = get(&addr, "/api/v1/playlists/missing/tracks");
    assert_eq!(status, 404);
    assert_eq!(body["error"], "playlist not found");

    let (status, body) = get(&addr, "/api/v1/playlists/..%2Fescape/tracks");
    assert_eq!(status, 404);
    assert_eq!(body["error"], "playlist not found");

    server.stop();
}

#[test]
fn usb_bundle_md5_verifies_export_and_rejects_tamper() {
    let sb = Sandbox::new("parity-usb-md5");
    let audio_path = sb.path("source-audio.bin");
    std::fs::write(&audio_path, b"payload-for-usb-bundle").expect("write source audio");
    let track = make_track(
        &audio_path.to_string_lossy(),
        "Bundle Track",
        "Parity Artist",
        "Parity Album",
    );
    let mut library = Library::default();
    library.tracks.push(track.clone());
    library.playlists.push(Playlist {
        id: "pl-usb".into(),
        name: "USB List".into(),
        track_ids: vec![track.id.clone()],
        auto: None,
    });
    let radio = RadioLibrary::default();
    let bundle = sb.path("bundle");

    let manifest = export_bundle(&bundle, &library, &radio, "desktop-parity").expect("export");
    assert_eq!(manifest.version, BUNDLE_VERSION);
    assert_eq!(manifest.layout_version, BUNDLE_LAYOUT_VERSION);
    assert_eq!(manifest.md5.len(), 32);
    assert_eq!(manifest.md5, manifest_md5(&manifest));
    assert!(manifest.files.contains_key(&track.id));
    let verified = verify_bundle(&bundle).expect("verify exported bundle");
    assert_eq!(verified.md5, manifest.md5);

    let mut imported = Library::default();
    let mut imported_radio = RadioLibrary::default();
    let report = import_bundle(&bundle, &mut imported, &mut imported_radio, "usb-parity")
        .expect("import valid bundle");
    assert_eq!(report.tracks_added, 1);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        imported.track_by_id(&track.id).map(|t| t.title.as_str()),
        Some("Bundle Track")
    );

    let manifest_path = bundle.join(MANIFEST_NAME);
    let original_text = std::fs::read_to_string(&manifest_path).expect("read manifest");

    let mut tampered: Value = serde_json::from_str(&original_text).expect("parse manifest JSON");
    tampered["device_id"] = json!("attacker-device");
    std::fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&tampered).expect("serialize tampered manifest"),
    )
    .expect("write tampered manifest");
    let err = verify_bundle(&bundle).expect_err("tampered manifest rejected");
    assert!(err.contains("md5"), "{err}");
    let err = bundle_status(&bundle).expect_err("status rejects tampered manifest");
    assert!(err.contains("md5"), "{err}");
    assert!(
        import_bundle(
            &bundle,
            &mut Library::default(),
            &mut RadioLibrary::default(),
            "usb"
        )
        .is_err(),
        "import rejects tampered manifest"
    );

    std::fs::write(&manifest_path, &original_text).expect("restore manifest");
    let audio_name = manifest.files.get(&track.id).expect("audio filename");
    let audio_file = bundle.join("audio").join(audio_name);
    let audio_bytes = std::fs::read(&audio_file).expect("read exported audio");
    std::fs::remove_file(&audio_file).expect("remove exported audio");
    let err = verify_bundle(&bundle).expect_err("missing audio rejected by verify_bundle");
    assert!(err.contains("audio/"), "{err}");
    std::fs::write(&audio_file, audio_bytes).expect("restore exported audio");

    let mut legacy: Value = serde_json::from_str(&original_text).expect("parse manifest JSON");
    legacy
        .as_object_mut()
        .expect("manifest object")
        .remove("md5");
    std::fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&legacy).expect("serialize legacy manifest"),
    )
    .expect("write legacy manifest");
    let legacy_manifest = verify_bundle(&bundle).expect("legacy manifest without md5 accepted");
    assert!(legacy_manifest.md5.is_empty());
    let mut legacy_library = Library::default();
    let mut legacy_radio = RadioLibrary::default();
    let legacy_report = import_bundle(&bundle, &mut legacy_library, &mut legacy_radio, "legacy")
        .expect("legacy import accepted");
    assert_eq!(legacy_report.tracks_added, 1);
    assert!(
        legacy_report.errors.is_empty(),
        "{:?}",
        legacy_report.errors
    );
}

struct GainProbe;

impl SoundGiraffePlugin for GainProbe {
    fn wanted_name(&self) -> &'static str {
        "Gain Probe"
    }

    fn run(&mut self, _tracks: &[Track]) -> Result<Vec<String>, String> {
        Ok(vec!["probe ran".into()])
    }

    fn dsp_process(&mut self, samples: &mut [f32], _channels: u16, _sample_rate: u32) {
        for sample in samples {
            *sample *= 0.5;
        }
    }

    fn unload(&mut self) -> Vec<String> {
        vec!["unloaded".into()]
    }
}

#[test]
fn plugin_process_audio_and_unload_hooks() {
    let mut host = PluginHost::new();
    let original = [0.25f32, -0.5, 0.75, -1.0];
    let mut samples = original;
    assert_eq!(host.process_audio(&mut samples, 2, 48_000), 2);
    assert_eq!(
        samples, original,
        "built-ins use the default no-op DSP hook"
    );

    host.set_enabled("Top Rated Report", false);
    assert_eq!(host.process_audio(&mut samples, 2, 48_000), 1);
    host.set_enabled("Top Rated Report", true);

    host.register_rust(Box::new(GainProbe));
    assert_eq!(host.process_audio(&mut samples, 2, 44_100), 3);
    for (after, before) in samples.iter().zip(original.iter()) {
        assert!((after - before * 0.5).abs() < 1e-6);
    }

    host.register_declarative(DeclarativePlugin {
        name: "Declarative Probe".into(),
        action: "stats-json".into(),
        value: String::new(),
        enabled: true,
    });
    let mut mono = [1.0f32, 2.0];
    assert_eq!(host.process_audio(&mut mono, 1, 8_000), 3);
    assert_eq!(mono, [0.5, 1.0], "declarative plugins have no DSP hook");

    let tracks = vec![make_track("/music/one.mp3", "One", "Artist", "Album")];
    let lines = host
        .run_named("Declarative Probe", &tracks)
        .expect("stats-json action runs");
    assert_eq!(lines.len(), 1);
    let stats: Value = serde_json::from_str(
        lines[0]
            .strip_prefix("[Declarative Probe] ")
            .expect("tagged line"),
    )
    .expect("stats-json line");
    assert_eq!(stats["tracks"], 1);
    assert_eq!(stats["artists"], 1);
    assert_eq!(stats["albums"], 1);
    assert_eq!(stats["rated_4_plus"], 0);

    let messages = host.unload_all();
    assert_eq!(messages, vec!["[Gain Probe] unloaded"]);
    assert!(host.info().is_empty());
    assert_eq!(host.process_audio(&mut mono, 1, 8_000), 0);

    #[cfg(unix)]
    {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/libhello.so");
        if path.is_file() {
            let mut host = PluginHost::new();
            let name = host.load_native(&path).expect("load native example plugin");
            assert!(host.unload_native(&name));
            assert!(!host.unload_native(&name));
            assert!(!host.info().iter().any(|info| info.name == name));
        }
    }
}
