mod common;

use serde_json::{Value, json};
use soundgiraffe::mcp::McpServer;
use std::path::{Path, PathBuf};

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

fn resource(server: &mut McpServer, uri: &str) -> Value {
    let resp = call(server, 999, "resources/read", json!({ "uri": uri }));
    assert!(resp.get("error").is_none(), "resource {uri} error: {resp}");
    let text = resp["result"]["contents"][0]["text"]
        .as_str()
        .unwrap_or("{}");
    serde_json::from_str(text).unwrap_or_else(|e| panic!("bad resource {uri}: {e}: {text}"))
}

fn sandbox(name: &str) -> common::Sandbox {
    let mut sb = common::Sandbox::new(name);
    sb.set_var("SG_SETTINGS", sb.path("settings.txt"));
    sb
}

fn sample_wav() -> Vec<u8> {
    let data_len = 1600u32;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&(16u32).to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
    bytes.extend_from_slice(&8000u32.to_le_bytes());
    bytes.extend_from_slice(&16000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.extend(std::iter::repeat_n(0u8, data_len as usize));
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

fn tagged_wav(
    title: &str,
    artist: &str,
    album: &str,
    genre: &str,
    year: &str,
    track: &str,
) -> Vec<u8> {
    let mut frames = Vec::new();
    frames.extend(id3_frame("TIT2", title));
    frames.extend(id3_frame("TPE1", artist));
    frames.extend(id3_frame("TALB", album));
    frames.extend(id3_frame("TCON", genre));
    frames.extend(id3_frame("TYER", year));
    frames.extend(id3_frame("TRCK", track));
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

fn scan_music(sb: &common::Sandbox) -> Vec<String> {
    let music = sb.path("music");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::write(
        music.join("01 - Blue Trio - Midnight Jazz.wav"),
        tagged_wav(
            "Midnight Jazz",
            "Blue Trio",
            "Night Sessions",
            "Jazz",
            "2018",
            "1",
        ),
    )
    .unwrap();
    std::fs::write(
        music.join("02 - Red Band - Rock Anthem.wav"),
        tagged_wav("Rock Anthem", "Red Band", "Loud", "Rock", "1999", "2"),
    )
    .unwrap();
    std::fs::write(
        music.join("03 - Solo Keys - Quiet Piano.wav"),
        tagged_wav(
            "Quiet Piano",
            "Solo Keys",
            "Still",
            "Classical",
            "2022",
            "3",
        ),
    )
    .unwrap();
    let mut server = McpServer::new();
    let report = tool(
        &mut server,
        1,
        "library_scan",
        json!({ "folders": [music.to_string_lossy()] }),
    );
    assert_eq!(report["added"], 3);
    let mut lib = soundgiraffe::library::Library::load(&soundgiraffe::library::Library::path());
    lib.tracks.sort_by(|a, b| a.path.cmp(&b.path));
    lib.save(&soundgiraffe::library::Library::path()).unwrap();
    lib.tracks.into_iter().map(|t| t.id).collect()
}

#[test]
fn tools_list_and_resource_templates() {
    let _sb = sandbox("mcp-full-list");
    let mut server = McpServer::new();
    let list = call(&mut server, 1, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in [
        "library_scan",
        "library_folders_get",
        "library_folders_set",
        "library_duplicates",
        "library_analyze",
        "track_get",
        "track_set_lyrics",
        "track_auto_tag",
        "track_organize_preview",
        "track_organize_execute",
        "playlist_create",
        "playlist_add_tracks",
        "playlist_remove_tracks",
        "playlist_import",
        "playlist_export_sgpl",
        "playback_next",
        "playback_prev",
        "queue_get",
        "playback_status",
        "mixer_analyser",
        "settings_get",
        "settings_set",
        "radio_probe",
        "radio_remove",
        "podcast_fetch",
        "podcast_remove",
        "skin_load",
        "skin_palette_get",
        "plugin_load_native",
        "plugin_load_manifests",
        "session_get",
        "session_clear",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
    for entry in tools {
        let schema = &entry["inputSchema"];
        assert_eq!(schema["type"], "object", "bad schema for {}", entry["name"]);
        assert!(schema.get("properties").is_some());
    }

    let resources = call(&mut server, 2, "resources/list", json!({}));
    assert_eq!(
        resources["result"]["resources"].as_array().unwrap().len(),
        6
    );
    let templates: Vec<&str> = resources["result"]["resourceTemplates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["uriTemplate"].as_str().unwrap())
        .collect();
    for uri in [
        "soundgiraffe://settings",
        "soundgiraffe://plugins",
        "soundgiraffe://session",
    ] {
        assert!(templates.contains(&uri), "missing resource template {uri}");
    }
}

#[test]
fn library_scan_folders_duplicates_and_analyze() {
    let sb = sandbox("mcp-full-library");
    let ids = scan_music(&sb);
    let mut server = McpServer::new();

    let folders = tool(&mut server, 1, "library_folders_get", json!({}));
    assert_eq!(folders["folders"].as_array().unwrap().len(), 1);

    let track = tool(&mut server, 2, "track_get", json!({ "track_id": ids[0] }));
    assert_eq!(track["title"], "Midnight Jazz");
    assert_eq!(track["artist"], "Blue Trio");

    let lyrics = tool(
        &mut server,
        3,
        "track_set_lyrics",
        json!({
            "track_id": ids[0], "lyrics": "[00:01.00]Hello world"
        }),
    );
    assert!(lyrics["length"].as_u64().unwrap() > 0);
    let cached = tool(&mut server, 4, "lyrics_get", json!({ "track_id": ids[0] }));
    assert_eq!(cached["lyrics"], "[00:01.00]Hello world");
    assert_eq!(cached["synced"].as_array().unwrap().len(), 1);

    let analyze = tool(
        &mut server,
        5,
        "library_analyze",
        json!({ "query": "genre:Jazz", "limit": 10 }),
    );
    assert_eq!(analyze["count"], 1);
    assert_eq!(analyze["total_tracks"], 3);
    assert_eq!(analyze["stats"]["tracks"], 1);
    assert_eq!(analyze["stats"]["top_artists"][0][0], "Blue Trio");

    let dup = tool(&mut server, 6, "library_duplicates", json!({}));
    assert_eq!(dup["group_count"], 0);

    let music = sb.path("music");
    std::fs::write(
        music.join("04 - Blue Trio - Midnight Jazz.wav"),
        tagged_wav(
            "Midnight Jazz",
            "Blue Trio",
            "Night Sessions",
            "Jazz",
            "2018",
            "1",
        ),
    )
    .unwrap();
    let rescan = tool(&mut server, 7, "library_scan", json!({ "rescan": true }));
    assert_eq!(rescan["added"], 1);
    assert_eq!(rescan["tracks"], 4);
    let dup = tool(&mut server, 8, "library_duplicates", json!({}));
    assert_eq!(dup["group_count"], 1);
    assert_eq!(dup["duplicate_tracks"], 2);
    assert_eq!(dup["groups"][0].as_array().unwrap().len(), 2);

    let folders_set = tool(
        &mut server,
        9,
        "library_folders_set",
        json!({
            "folders": [music.to_string_lossy()]
        }),
    );
    assert_eq!(folders_set["tracks"], 4);
}

#[test]
fn settings_get_set_skin_and_settings_resource() {
    let sb = sandbox("mcp-full-settings");
    let mut server = McpServer::new();

    let initial = tool(&mut server, 1, "settings_get", json!({}));
    assert_eq!(initial["theme"], "system");
    assert_eq!(initial["show_lyrics"], true);

    let updated = tool(
        &mut server,
        2,
        "settings_set",
        json!({
            "theme": "dark",
            "skin": "Winamp Midnight",
            "fetch_art_and_lyrics": false,
            "show_lyrics": false,
            "organize_pattern": "<Artist>/<Title>",
            "sync_enabled": true,
            "sync_port": 4999,
            "sync_bind": "127.0.0.1",
            "sync_token": "secret-token"
        }),
    );
    assert_eq!(updated["theme"], "dark");
    assert_eq!(updated["show_lyrics"], false);
    assert_eq!(updated["fetch_art_and_lyrics"], false);
    assert_eq!(updated["organize_pattern"], "<Artist>/<Title>");
    assert_eq!(updated["sync_enabled"], true);
    assert_eq!(updated["sync_port"], 4999);
    assert_eq!(updated["sync_token"], "secret-token");

    let reloaded = tool(&mut server, 3, "settings_get", json!({}));
    assert_eq!(reloaded["theme"], "dark");
    assert_eq!(reloaded["sync_bind_address"], "0.0.0.0");

    let res = resource(&mut server, "soundgiraffe://settings");
    assert_eq!(res["theme"], "dark");
    assert_eq!(res["organize_pattern"], "<Artist>/<Title>");

    let palette_path = sb.path("custom.sgskin");
    std::fs::write(
        &palette_path,
        json!({
            "name": "Test Palette", "author": "Unit", "dark": true,
            "chrome": "#112233", "panel": "#223344", "raised": "#334455",
            "lcd_bg": "#001100", "lcd_fg": "#00ff00", "accent": "#ff00ff",
            "text": "#ffffff", "bevel_light": "#888888", "bevel_dark": "#000000"
        })
        .to_string(),
    )
    .unwrap();
    let loaded = tool(
        &mut server,
        4,
        "skin_load",
        json!({ "path": palette_path.to_string_lossy() }),
    );
    assert_eq!(loaded["name"], "Test Palette");
    let palette = tool(
        &mut server,
        5,
        "skin_palette_get",
        json!({ "name": "Test Palette" }),
    );
    assert_eq!(palette["accent"], "#ff00ff");
    assert_eq!(
        tool(&mut server, 6, "settings_get", json!({}))["skin"],
        "Test Palette"
    );
}

#[test]
fn queue_get_next_prev_and_playback_status() {
    let sb = sandbox("mcp-full-queue");
    let ids = scan_music(&sb);
    let mut server = McpServer::new();

    let empty = tool(&mut server, 1, "queue_get", json!({}));
    assert_eq!(empty["count"], 0);
    assert_eq!(empty["repeat"], "all");
    let empty_next = tool(&mut server, 2, "playback_next", json!({}));
    assert_eq!(empty_next["changed"], false);

    let queued = tool(&mut server, 3, "queue_set", json!({ "track_ids": ids }));
    assert_eq!(queued["queued"], 3);
    assert_eq!(queued["queue_pos"], 0);

    let q = tool(&mut server, 4, "queue_get", json!({}));
    assert_eq!(q["count"], 3);
    assert_eq!(q["current"], ids[0]);

    let status = tool(&mut server, 5, "playback_status", json!({}));
    assert_eq!(status["current_track_id"], ids[0]);
    assert_eq!(status["now_playing"]["track_id"], ids[0]);

    let next = tool(&mut server, 6, "playback_next", json!({}));
    assert_eq!(next["changed"], true);
    assert_eq!(next["queue_pos"], 1);
    assert_eq!(next["current_track_id"], ids[1]);
    assert_eq!(next["now_playing"]["track_id"], ids[1]);

    let next2 = tool(
        &mut server,
        7,
        "playback_control",
        json!({ "action": "next" }),
    );
    assert_eq!(next2["queue_pos"], 2);
    assert_eq!(next2["current_track_id"], ids[2]);

    let wrap = tool(&mut server, 8, "playback_next", json!({}));
    assert_eq!(wrap["queue_pos"], 0);
    assert_eq!(wrap["current_track_id"], ids[0]);

    let prev_wrap = tool(&mut server, 9, "playback_prev", json!({}));
    assert_eq!(prev_wrap["queue_pos"], 2);
    assert_eq!(prev_wrap["current_track_id"], ids[2]);

    let prev = tool(
        &mut server,
        10,
        "playback_control",
        json!({ "action": "prev" }),
    );
    assert_eq!(prev["queue_pos"], 1);
    assert_eq!(prev["current_track_id"], ids[1]);
}

#[test]
fn track_organize_preview_and_dry_run() {
    let sb = sandbox("mcp-full-organize");
    let ids = scan_music(&sb);
    let mut server = McpServer::new();
    let music = sb.path("music");
    let pattern = format!("{}/<Artist>/<Album>/<Track> - <Title>", music.display());

    let preview = tool(
        &mut server,
        1,
        "track_organize_preview",
        json!({
            "track_ids": [ids[0]], "pattern": pattern
        }),
    );
    assert_eq!(preview["count"], 1);
    let dest = PathBuf::from(preview["moves"][0]["destination"].as_str().unwrap());
    assert_eq!(
        dest,
        music.join("Blue Trio/Night Sessions/01 - Midnight Jazz.wav")
    );
    assert!(Path::new(preview["moves"][0]["source"].as_str().unwrap()).is_file());
    assert_eq!(preview["dry_run"], true);

    let dry = tool(
        &mut server,
        2,
        "track_organize_execute",
        json!({
            "track_ids": [ids[0]], "pattern": pattern
        }),
    );
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["moves"].as_array().unwrap().len(), 1);
    assert!(Path::new(preview["moves"][0]["source"].as_str().unwrap()).is_file());

    let executed = tool(
        &mut server,
        3,
        "track_organize_execute",
        json!({
            "track_ids": [ids[0]], "pattern": pattern, "dry_run": false
        }),
    );
    assert_eq!(executed["dry_run"], false);
    assert_eq!(executed["moved"], 1);
    assert!(
        dest.is_file(),
        "destination should exist: {}",
        dest.display()
    );
    assert!(!Path::new(preview["moves"][0]["source"].as_str().unwrap()).exists());
    let lib = soundgiraffe::library::Library::load(&soundgiraffe::library::Library::path());
    assert_eq!(lib.tracks.len(), 3);
    assert!(lib.tracks.iter().any(|t| t.path == dest.to_string_lossy()));
}

#[test]
fn playlist_add_remove_import_and_sgpl_export() {
    let sb = sandbox("mcp-full-playlists");
    let ids = scan_music(&sb);
    let mut server = McpServer::new();
    let music = sb.path("music");

    let created = tool(
        &mut server,
        1,
        "playlist_create",
        json!({
            "name": "Starter", "track_ids": [ids[0]]
        }),
    );
    let pl_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["count"], 1);

    let added = tool(
        &mut server,
        2,
        "playlist_add_tracks",
        json!({
            "id": pl_id, "track_ids": [ids[0], ids[1]]
        }),
    );
    assert_eq!(added["added"], 1);
    assert_eq!(added["count"], 2);

    let removed = tool(
        &mut server,
        3,
        "playlist_remove_tracks",
        json!({
            "id": pl_id, "track_ids": [ids[1]]
        }),
    );
    assert_eq!(removed["removed"], 1);
    assert_eq!(removed["track_ids"], json!([ids[0]]));

    let exported = tool(
        &mut server,
        4,
        "playlist_export_sgpl",
        json!({ "id": pl_id }),
    );
    assert_eq!(exported["format"], "sgpl");
    let doc: Value = serde_json::from_str(exported["text"].as_str().unwrap()).unwrap();
    assert_eq!(doc["format"], "sgpl");
    assert_eq!(doc["version"], 2);
    assert_eq!(doc["entries"].as_array().unwrap().len(), 1);

    let sgpl_path = sb.path("exported.sgpl");
    std::fs::write(&sgpl_path, exported["text"].as_str().unwrap()).unwrap();
    let imported = tool(
        &mut server,
        5,
        "playlist_import",
        json!({
            "path": sgpl_path.to_string_lossy()
        }),
    );
    assert_eq!(imported["format"], "sgpl");
    assert_eq!(imported["count"], 1);

    let m3u = sb.path("mix.m3u");
    std::fs::write(&m3u, "#EXTM3U\n#PLAYLIST:M3U Mix\n#EXTINF:0,Artist - Title\n01 - Blue Trio - Midnight Jazz.wav\n").unwrap();
    let imported_m3u = tool(
        &mut server,
        6,
        "playlist_import",
        json!({ "path": m3u.to_string_lossy() }),
    );
    assert_eq!(imported_m3u["name"], "M3U Mix");
    assert_eq!(imported_m3u["count"], 1);

    let pls = sb.path("mix.pls");
    std::fs::write(
        &pls,
        format!(
            "[playlist]\nNumberOfEntries=1\nFile1={}\nVersion=2\n",
            music.join("02 - Red Band - Rock Anthem.wav").display()
        ),
    )
    .unwrap();
    let imported_pls = tool(
        &mut server,
        7,
        "playlist_import",
        json!({ "path": pls.to_string_lossy() }),
    );
    assert_eq!(imported_pls["count"], 1);

    let xspf = sb.path("mix.xspf");
    std::fs::write(&xspf, format!(
        "<?xml version=\"1.0\"?><playlist version=\"1\"><title>XSPF Mix</title><trackList><track><location>{}</location></track></trackList></playlist>",
        music.join("03 - Solo Keys - Quiet Piano.wav").display()
    )).unwrap();
    let imported_xspf = tool(
        &mut server,
        8,
        "playlist_import",
        json!({ "path": xspf.to_string_lossy() }),
    );
    assert_eq!(imported_xspf["name"], "XSPF Mix");
    assert_eq!(imported_xspf["count"], 1);
}

#[test]
fn analyser_radio_and_podcast_tools() {
    let _sb = sandbox("mcp-full-analyser");
    let mut server = McpServer::new();

    let analyser = tool(&mut server, 1, "mixer_analyser", json!({}));
    assert_eq!(analyser["bands"].as_array().unwrap().len(), 24);
    assert_eq!(analyser["waveform"].as_array().unwrap().len(), 128);
    let peak = analyser["peak_level"].as_f64().unwrap();
    assert!((0.0..=1.0).contains(&peak));

    let station = tool(
        &mut server,
        2,
        "radio_add",
        json!({
            "name": "Test Stream",
            "url": "https://example.invalid/stream.mp3",
            "genre": "Test",
            "country": "ZZ"
        }),
    );
    let sid = station["id"].as_str().unwrap().to_string();
    let listed = tool(&mut server, 3, "radio_list", json!({}));
    assert!(
        listed["stations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == sid)
    );

    let fav = tool(
        &mut server,
        4,
        "radio_favorite",
        json!({ "station_id": sid }),
    );
    assert!(fav["favorites"].as_array().unwrap().contains(&json!(sid)));
    let unfav = tool(
        &mut server,
        5,
        "radio_favorite",
        json!({ "station_id": sid }),
    );
    assert!(!unfav["favorites"].as_array().unwrap().contains(&json!(sid)));

    let removed = tool(&mut server, 6, "radio_remove", json!({ "station_id": sid }));
    assert!(
        removed["stations"].as_u64().unwrap() < listed["stations"].as_array().unwrap().len() as u64
    );
    let after = tool(&mut server, 7, "radio_list", json!({}));
    assert!(
        !after["stations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == sid)
    );

    let feed_url = "https://example.invalid/podcast.xml";
    let _ = tool(&mut server, 8, "podcast_add", json!({ "url": feed_url }));
    let feeds = tool(&mut server, 9, "podcast_list", json!({}));
    assert_eq!(feeds.as_array().unwrap().len(), 1);
    let removed_feed = tool(
        &mut server,
        10,
        "podcast_remove",
        json!({ "url": feed_url }),
    );
    assert_eq!(removed_feed["removed_count"], 1);
    assert_eq!(
        tool(&mut server, 11, "podcast_list", json!({}))
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn plugin_manifests_and_session_resources() {
    let sb = sandbox("mcp-full-plugins-session");
    let mut server = McpServer::new();

    let dir = sb.path("plugins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("summary.sgplugin"),
        "kind=declarative\nname=Test Summary\nversion=2\naction=summary\nenabled=true\n",
    )
    .unwrap();
    let loaded = tool(
        &mut server,
        1,
        "plugin_load_manifests",
        json!({
            "dir": dir.to_string_lossy()
        }),
    );
    assert!(
        loaded["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m.as_str().unwrap().contains("Test Summary"))
    );
    let report = tool(
        &mut server,
        2,
        "plugin_run",
        json!({ "name": "Test Summary" }),
    );
    assert!(
        report["output"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().contains("[Test Summary]"))
    );

    let bad_native = call(
        &mut server,
        3,
        "tools/call",
        json!({
            "name": "plugin_load_native",
            "arguments": { "path": sb.path("not_a_plugin.so") }
        }),
    );
    assert_eq!(bad_native["result"]["isError"], true);

    let plugins_res = resource(&mut server, "soundgiraffe://plugins");
    assert!(
        plugins_res
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Test Summary")
    );

    let initial = tool(&mut server, 4, "session_get", json!({}));
    assert_eq!(initial["exists"], false);
    assert_eq!(initial["view"], "tracks");

    let session_path = soundgiraffe::session::path();
    std::fs::write(
        &session_path,
        json!({
            "queue": ["t1", "t2"], "queue_pos": 1, "view": "playlists",
            "sort": "artist", "ascending": false, "show_eq": true,
            "show_playlist": true, "show_visualizer": false,
            "selected": ["t2"], "radio_query": "", "radio_tag": "",
            "radio_only_favorites": false
        })
        .to_string(),
    )
    .unwrap();
    let session = tool(&mut server, 5, "session_get", json!({}));
    assert_eq!(session["exists"], true);
    assert_eq!(session["queue"], json!(["t1", "t2"]));
    assert_eq!(session["queue_pos"], 1);
    assert_eq!(session["view"], "playlists");
    let session_res = resource(&mut server, "soundgiraffe://session");
    assert_eq!(session_res["queue"], json!(["t1", "t2"]));
    assert_eq!(session_res["view"], "playlists");

    let cleared = tool(&mut server, 6, "session_clear", json!({}));
    assert_eq!(cleared["cleared"], true);
    assert_eq!(cleared["existed"], true);
    assert!(!session_path.exists());
    assert_eq!(
        tool(&mut server, 7, "session_get", json!({}))["exists"],
        false
    );
}

#[test]
fn track_auto_tag_writes_metadata() {
    let sb = sandbox("mcp-full-autotag");
    let music = sb.path("music");
    std::fs::create_dir_all(&music).unwrap();
    let path = music.join("03 - Auto Artist - Auto Title.wav");
    std::fs::write(&path, sample_wav()).unwrap();
    let mut server = McpServer::new();
    let scan = tool(
        &mut server,
        1,
        "library_scan",
        json!({ "folders": [music.to_string_lossy()] }),
    );
    assert_eq!(scan["added"], 1);
    let lib = soundgiraffe::library::Library::load(&soundgiraffe::library::Library::path());
    let id = lib.tracks[0].id.clone();

    let tagged = tool(
        &mut server,
        2,
        "track_auto_tag",
        json!({ "track_ids": [id] }),
    );
    assert_eq!(tagged["updated"], 1);
    assert_eq!(tagged["results"][0]["edits"]["artist"], "Auto Artist");
    assert_eq!(tagged["results"][0]["edits"]["title"], "Auto Title");
    assert_eq!(tagged["results"][0]["edits"]["track"], 3);
    let track = tool(&mut server, 3, "track_get", json!({ "track_id": id }));
    assert_eq!(track["artist"], "Auto Artist");
    assert_eq!(track["title"], "Auto Title");
}
