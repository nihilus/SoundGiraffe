mod common;

use serde_json::{Value, json};
use soundgiraffe::mcp::McpServer;

fn call(server: &mut McpServer, id: i64, method: &str, params: Value) -> Value {
    let req = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    server.handle(&req).expect("JSON-RPC response")
}

fn tool(server: &mut McpServer, id: i64, name: &str, args: Value) -> Value {
    let resp = call(
        server,
        id,
        "tools/call",
        json!({ "name": name, "arguments": args }),
    );
    assert_eq!(resp["jsonrpc"], "2.0");
    assert!(resp.get("error").is_none(), "tool {name} error: {resp}");
    assert_eq!(
        resp["result"]["isError"], false,
        "tool {name} failed: {resp}"
    );
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    serde_json::from_str(text).unwrap_or_else(|e| panic!("bad tool output for {name}: {e}: {text}"))
}

fn sample_wav() -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(40u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&(16u32).to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
    bytes.extend_from_slice(&8000u32.to_le_bytes());
    bytes.extend_from_slice(&16000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(4u32).to_le_bytes());
    bytes.extend_from_slice(&[0u8; 4]);
    bytes
}

fn id3_frame(id: &str, text: &str) -> Vec<u8> {
    let mut body = vec![0u8]; // UTF-8
    body.extend_from_slice(text.as_bytes());
    let mut frame = Vec::new();
    frame.extend_from_slice(id.as_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0u8, 0u8]);
    frame.extend_from_slice(&body);
    frame
}

fn tagged_wav(title: &str, artist: &str, genre: &str, year: &str) -> Vec<u8> {
    let mut frames = Vec::new();
    frames.extend(id3_frame("TIT2", title));
    frames.extend(id3_frame("TPE1", artist));
    frames.extend(id3_frame("TCON", genre));
    frames.extend(id3_frame("TYER", year));
    let size = frames.len();
    let sync = [
        (((size >> 21) & 0x7f) as u8),
        (((size >> 14) & 0x7f) as u8),
        (((size >> 7) & 0x7f) as u8),
        ((size & 0x7f) as u8),
    ];
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&sync);
    out.extend_from_slice(&frames);
    out.extend(sample_wav());
    out
}

fn seed_library(sb: &common::Sandbox) {
    let music = sb.path("music");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::write(
        music.join("01 - Midnight Jazz.wav"),
        tagged_wav("Midnight Jazz", "Blue Trio", "Jazz", "2018"),
    )
    .unwrap();
    std::fs::write(
        music.join("02 - Smooth Jazz.wav"),
        tagged_wav("Smooth Jazz", "Blue Trio", "Jazz", "2020"),
    )
    .unwrap();
    std::fs::write(
        music.join("03 - Rock Anthem.wav"),
        tagged_wav("Rock Anthem", "Red Band", "Rock", "1999"),
    )
    .unwrap();
    std::fs::write(
        music.join("04 - Quiet Piano.wav"),
        tagged_wav("Quiet Piano", "Solo Keys", "Classical", "2022"),
    )
    .unwrap();
    let mut lib = soundgiraffe::library::Library::default();
    let report = lib.scan_folders(&[music.to_string_lossy().into_owned()]);
    assert_eq!(report.added, 4);
    for t in &mut lib.tracks {
        t.rating = if t.title.contains("Jazz") { 5 } else { 2 };
        t.play_count = 3;
    }
    lib.save(&soundgiraffe::library::Library::path()).unwrap();
}

#[test]
fn initialize_and_tools_list() {
    let _sb = common::Sandbox::new("mcp-init");
    let mut server = McpServer::new();
    let init = call(&mut server, 1, "initialize", json!({}));
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["result"]["serverInfo"]["name"], "soundgiraffe");
    assert_eq!(
        init["result"]["capabilities"]["tools"],
        json!({ "listChanged": false })
    );

    let list = call(&mut server, 2, "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "library_search",
        "playlist_create_advanced",
        "mixer_set",
        "mixer_preset",
        "playback_control",
        "radio_search",
        "sync_status",
        "lyrics_get",
        "cover_get",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }

    let resources = call(&mut server, 3, "resources/list", json!({}));
    assert_eq!(
        resources["result"]["resources"].as_array().unwrap().len(),
        6
    );
    let ping = call(&mut server, 4, "ping", json!({}));
    assert_eq!(ping["result"], json!({}));
    let bad = call(&mut server, 5, "nonexistent", json!({}));
    assert_eq!(bad["error"]["code"], -32601);
}

#[test]
fn advanced_playlist_creation_and_library_search() {
    let sb = common::Sandbox::new("mcp-playlist");
    seed_library(&sb);
    let mut server = McpServer::new();

    let stats = tool(&mut server, 1, "library_stats", json!({}));
    assert_eq!(stats["tracks"], 4);
    assert_eq!(stats["top_artists"][0][0], "Blue Trio");

    let search = tool(
        &mut server,
        2,
        "library_search",
        json!({ "query": "rating:>=5", "limit": 10 }),
    );
    assert_eq!(search["count"], 2);

    let pl = tool(
        &mut server,
        3,
        "playlist_create_advanced",
        json!({
            "name": "Jazz Favorites",
            "rules": { "genre_contains": "jazz", "min_rating": 4, "limit": 5, "sort_by": "rating" }
        }),
    );
    assert_eq!(pl["name"], "Jazz Favorites");
    assert_eq!(pl["count"], 2);
    assert_eq!(pl["track_ids"].as_array().unwrap().len(), 2);

    // Similarity scoring using one of the seeded tracks.
    let first_id = pl["track_ids"][0].as_str().unwrap();
    let similar = tool(
        &mut server,
        4,
        "playlist_create_advanced",
        json!({
            "name": "Similar",
            "rules": { "similar_to_track_id": first_id, "boost_genre": 20, "limit": 3 }
        }),
    );
    assert_eq!(similar["count"], 3);
    assert_eq!(similar["track_ids"][0], first_id);

    // Autoplaylist rules persist.
    let auto = tool(
        &mut server,
        5,
        "playlist_create_advanced",
        json!({
            "name": "Auto Jazz",
            "auto": true,
            "rules": { "genre_contains": "jazz", "min_rating": 4 }
        }),
    );
    assert_eq!(auto["auto"], true);
    let lib = soundgiraffe::library::Library::load(&soundgiraffe::library::Library::path());
    assert_eq!(lib.playlists.len(), 3);
    let auto_pl = lib
        .playlists
        .iter()
        .find(|p| p.name == "Auto Jazz")
        .unwrap();
    assert_eq!(lib.playlist_track_ids(auto_pl).len(), 2);

    let exported = tool(
        &mut server,
        6,
        "playlist_export",
        json!({ "id": "Jazz Favorites", "format": "xspf" }),
    );
    assert!(exported["text"].as_str().unwrap().contains("<playlist"));
    let _ = tool(
        &mut server,
        7,
        "playlist_delete",
        json!({ "id": "Similar" }),
    );
    assert_eq!(
        soundgiraffe::library::Library::load(&soundgiraffe::library::Library::path())
            .playlists
            .len(),
        2
    );
}

#[test]
fn mixer_controls_and_status() {
    let _sb = common::Sandbox::new("mcp-mixer");
    let mut server = McpServer::new();
    let state = tool(
        &mut server,
        1,
        "mixer_set",
        json!({
            "eq_enabled": true,
            "eq_bands": [3.0, 2.0, 1.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0],
            "preamp_db": 2.0,
            "balance": -0.25,
            "crossfade_secs": 4,
            "normalize": true,
            "volume": 0.55
        }),
    );
    assert_eq!(state["eq_bands"][9], 4.0);
    assert_eq!(state["crossfade_secs"], 4);
    assert_eq!(state["normalize"], true);
    assert!((state["volume"].as_f64().unwrap() - 0.55).abs() < 1e-5);

    let preset = tool(&mut server, 2, "mixer_preset", json!({ "preset": "Rock" }));
    assert_eq!(preset["eq_bands"][0], 5.0);
    assert_eq!(preset["eq_enabled"], true);

    let bad = call(
        &mut server,
        3,
        "tools/call",
        json!({
            "name": "mixer_set",
            "arguments": { "eq_bands": [0.0] }
        }),
    );
    assert_eq!(bad["result"]["isError"], true);

    let sync = tool(&mut server, 4, "sync_status", json!({}));
    assert_eq!(sync["api_version"], 1);
}

#[test]
fn resources_and_skin_and_plugin_tools() {
    let _sb = common::Sandbox::new("mcp-resources");
    let mut server = McpServer::new();
    let res = call(
        &mut server,
        1,
        "resources/read",
        json!({ "uri": "soundgiraffe://mixer" }),
    );
    let text = res["result"]["contents"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["spectrum_bars"], 24);

    let skins = tool(&mut server, 2, "skin_list", json!({}));
    assert!(skins["available"].as_array().unwrap().len() >= 2);

    let plugins = tool(&mut server, 3, "plugin_list", json!({}));
    assert!(plugins.as_array().unwrap().len() >= 2);
    let report = tool(
        &mut server,
        4,
        "plugin_run",
        json!({ "name": "Top Rated Report" }),
    );
    assert!(report["output"].as_array().is_some());

    let _ = tool(
        &mut server,
        5,
        "podcast_add",
        json!({ "url": "https://example.com/feed.xml" }),
    );
    let feeds = tool(&mut server, 6, "podcast_list", json!({}));
    assert_eq!(feeds.as_array().unwrap().len(), 1);
}

#[test]
fn binary_stdio_mcp_mode() {
    let sb = common::Sandbox::new("mcp-bin");
    use std::io::{BufRead, BufReader, BufWriter, Write};
    use std::process::{Command, Stdio};

    let mut child = Command::new(env!("CARGO_BIN_EXE_soundgiraffe"))
        .arg("--mcp")
        .env("SG_CONFIG_DIR", &sb.dir)
        .env("SG_SETTINGS", sb.path("settings.txt"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn --mcp");

    let mut stdin = BufWriter::new(child.stdin.take().unwrap());
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#
    )
    .unwrap();
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{}}}}"#
    )
    .unwrap();
    stdin.flush().unwrap();
    drop(stdin);

    let stdout = child.stdout.take().unwrap();
    let lines: Vec<String> = BufReader::new(stdout)
        .lines()
        .map_while(Result::ok)
        .collect();
    let status = child.wait().unwrap();
    assert!(status.success());
    assert!(
        lines.len() >= 2,
        "expected 2 JSON-RPC responses, got {lines:?}"
    );
    let init: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "soundgiraffe");
    let tools: Value = serde_json::from_str(&lines[1]).unwrap();
    assert!(tools["result"]["tools"].as_array().unwrap().len() >= 20);
}
