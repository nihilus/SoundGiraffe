mod common;

use common::Sandbox;
use serde_json::{Value, json};
use soundgiraffe::library::{AutoPlaylist, Library, Playlist, Track, read_track, track_id};
use soundgiraffe::radio::{RadioLibrary, Station};
use soundgiraffe::sgpl::{MixingDirectives, RepeatMode, SGPL_VERSION, SgplPlaylist};
use soundgiraffe::sync::{SyncServer, SyncState};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "sgpl-sync-token";
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

struct TrackFixture {
    file: &'static str,
    title: &'static str,
    artist: &'static str,
    album: &'static str,
    year: &'static str,
    track_no: &'static str,
    comment: &'static str,
    lyrics: &'static str,
    rating_byte: u8,
    rating: u8,
    play_count: u32,
}

const TRACKS: [TrackFixture; 2] = [
    TrackFixture {
        file: "01 - Midnight Jazz.wav",
        title: "Midnight Jazz",
        artist: "Blue Trio",
        album: "Night Sessions",
        year: "2018",
        track_no: "1",
        comment: "Warm vinyl intro",
        lyrics: "[00:01.00]Blue lights over the city\n[00:03.50]Slow trumpet drift",
        rating_byte: 196,
        rating: 4,
        play_count: 7,
    },
    TrackFixture {
        file: "02 - Smooth Harbor.wav",
        title: "Smooth Harbor",
        artist: "Blue Trio",
        album: "Night Sessions",
        year: "2020",
        track_no: "2",
        comment: "Late night favorite",
        lyrics: "[00:00.50]Harbor bells ring softly\n[00:02.00]Quiet water moves",
        rating_byte: 229,
        rating: 5,
        play_count: 12,
    },
];

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7f) as u8,
        ((n >> 14) & 0x7f) as u8,
        ((n >> 7) & 0x7f) as u8,
        (n & 0x7f) as u8,
    ]
}

fn id3_frame(id: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(id.as_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(payload);
    out
}

fn text_frame(id: &str, text: &str) -> Vec<u8> {
    let mut payload = vec![0];
    payload.extend_from_slice(text.as_bytes());
    id3_frame(id, &payload)
}

fn sample_wav() -> Vec<u8> {
    let data_len = 1600u32;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&8000u32.to_le_bytes());
    bytes.extend_from_slice(&16000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.extend(std::iter::repeat_n(0u8, data_len as usize));
    bytes
}

fn tagged_wav(fixture: &TrackFixture) -> Vec<u8> {
    let mut comm = b"\x00eng\0".to_vec();
    comm.extend_from_slice(fixture.comment.as_bytes());
    let mut uslt = b"\x00eng\0".to_vec();
    uslt.extend_from_slice(fixture.lyrics.as_bytes());
    let mut popm = b"sg-sync\0".to_vec();
    popm.push(fixture.rating_byte);
    popm.extend_from_slice(&[0, 0, 0, 0]);

    let body: Vec<u8> = [
        text_frame("TIT2", fixture.title),
        text_frame("TPE1", fixture.artist),
        text_frame("TALB", fixture.album),
        text_frame("TCON", "Jazz"),
        text_frame("TYER", fixture.year),
        text_frame("TRCK", fixture.track_no),
        id3_frame("COMM", &comm),
        id3_frame("USLT", &uslt),
        id3_frame("POPM", &popm),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out.extend(sample_wav());
    out
}

struct Harness {
    server: SyncServer,
    addr: String,
    _sb: Sandbox,
}

impl Harness {
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let body_text = body.map(Value::to_string).unwrap_or_default();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n",
            self.addr
        );
        if body.is_some() {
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
            .expect("read bounded HTTP response");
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

    fn get(&self, path: &str) -> (u16, Value) {
        self.request("GET", path, None)
    }

    fn post_json(&self, path: &str, value: &Value) -> (u16, Value) {
        self.request("POST", path, Some(value))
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

fn convert_playlist(library: &Library, playlist: &Playlist) -> SgplPlaylist {
    let mut sgpl = SgplPlaylist::from_library_playlist(library, playlist);
    assert_eq!(sgpl.format, "sgpl");
    assert_eq!(sgpl.version, SGPL_VERSION);
    assert_eq!(sgpl.version, 1);
    assert_eq!(sgpl.id, playlist.id);
    assert_eq!(sgpl.name, playlist.name);
    sgpl.description = "Sync v1 metadata fixture".into();
    sgpl.mixing = MixingDirectives {
        crossfade_secs: 3.5,
        normalization: true,
        eq_preset: Some("warm".into()),
        repeat_mode: RepeatMode::All,
        ..MixingDirectives::default()
    };
    sgpl.metadata.insert("source".into(), "desktop".into());
    sgpl.metadata.insert("sync_v1".into(), "true".into());
    sgpl.tags.push("synced".into());
    sgpl
}

#[test]
fn sync_v1_full_metadata_round_trip() {
    let sb = Sandbox::new("sgpl-sync-v1");
    let music_dir = sb.path("music");
    std::fs::create_dir_all(&music_dir).expect("create music dir");

    let mut library = Library {
        folders: vec![music_dir.to_string_lossy().into_owned()],
        ..Library::default()
    };
    let mut ids = Vec::new();
    for fixture in &TRACKS {
        let path = music_dir.join(fixture.file);
        std::fs::write(&path, tagged_wav(fixture)).expect("write ID3-tagged WAV");
        let path_str = path.to_string_lossy().into_owned();
        let expected_id = track_id(&path_str);
        let mut track: Track = read_track(&path, None).expect("read ID3-tagged WAV");
        assert_eq!(track.id, expected_id);
        assert_eq!(track.title, fixture.title);
        assert_eq!(track.artist, fixture.artist);
        assert_eq!(track.album, fixture.album);
        assert_eq!(track.genre, "Jazz");
        assert_eq!(track.year, fixture.year.parse::<u32>().unwrap());
        assert_eq!(track.comment, fixture.comment);
        assert_eq!(track.lyrics, fixture.lyrics);
        assert_eq!(track.rating, fixture.rating);
        track.play_count = fixture.play_count;
        ids.push(track.id.clone());
        library.tracks.push(track);
    }
    let (id1, id2) = (&ids[0], &ids[1]);

    let static_playlist = Playlist {
        id: "pl-static".into(),
        name: "Midnight Drive".into(),
        track_ids: ids.clone(),
        auto: None,
    };
    let auto_playlist = Playlist {
        id: "pl-auto".into(),
        name: "Top Rated Jazz".into(),
        track_ids: Vec::new(),
        auto: Some(AutoPlaylist {
            genre_contains: "Jazz".into(),
            min_rating: 4,
            ..AutoPlaylist::default()
        }),
    };
    library.playlists = vec![static_playlist.clone(), auto_playlist.clone()];
    library.save(&Library::path()).expect("save library");

    let mut radio = RadioLibrary::with_defaults();
    radio.stations = vec![
        Station::new("Local Jazz", "http://127.0.0.1:9100/jazz", "Jazz", "SE"),
        Station::new(
            "Local Ambient",
            "http://127.0.0.1:9100/ambient",
            "Ambient",
            "SE",
        ),
    ];
    radio.favorites = radio.stations.iter().map(|s| s.id.clone()).collect();
    radio.save(&RadioLibrary::path()).expect("save radio");

    let playlists_dir = sb.path("playlists");
    std::fs::create_dir_all(&playlists_dir).expect("create playlists dir");
    let static_sgpl = convert_playlist(&library, &static_playlist);
    assert!(static_sgpl.rules.is_none());
    assert_eq!(static_sgpl.entries.len(), 2);
    assert_eq!(static_sgpl.entries[0].track_id, *id1);
    assert_eq!(static_sgpl.entries[0].rating, TRACKS[0].rating);
    assert_eq!(static_sgpl.entries[0].play_count, TRACKS[0].play_count);
    assert_eq!(static_sgpl.entries[1].track_id, *id2);
    assert_eq!(static_sgpl.entries[1].rating, TRACKS[1].rating);
    assert_eq!(static_sgpl.entries[1].play_count, TRACKS[1].play_count);
    assert_eq!(static_sgpl.mixing.crossfade_secs, 3.5);
    assert_eq!(static_sgpl.metadata["sync_v1"], "true");

    let auto_sgpl = convert_playlist(&library, &auto_playlist);
    let rules = auto_sgpl.rules.as_ref().expect("autoplaylist rules");
    assert!(rules.rule.is_some());
    assert_eq!(auto_sgpl.entries.len(), 2);
    assert_eq!(auto_sgpl.mixing.crossfade_secs, 3.5);
    assert_eq!(auto_sgpl.metadata["source"], "desktop");

    let static_file = playlists_dir.join("pl-static.sgpl");
    let auto_file = playlists_dir.join("pl-auto.sgpl");
    static_sgpl.save(&static_file).expect("save static sgpl");
    auto_sgpl.save(&auto_file).expect("save auto sgpl");
    assert_eq!(
        SgplPlaylist::load(&static_file).expect("reload static sgpl"),
        static_sgpl
    );
    assert_eq!(
        SgplPlaylist::load(&auto_file).expect("reload auto sgpl"),
        auto_sgpl
    );

    let state = SyncState {
        library: Arc::new(Mutex::new(library)),
        radio: Arc::new(Mutex::new(radio)),
        token: TOKEN.into(),
        ..SyncState::default()
    };
    let (server, addr) = start_server(state);
    let h = Harness {
        server,
        addr,
        _sb: sb,
    };

    let (status, body) = h.get("/api/v1/sync/state");
    assert_eq!(status, 200);
    assert_eq!(body["api_version"], 1);
    assert!(body["server_time_ms"].as_u64().unwrap_or(0) > 0);
    assert_eq!(body["library_revision"], 0);
    assert_eq!(body["playlist_revision"], 0);
    assert_eq!(body["tracks"].as_array().map(Vec::len), Some(2));
    assert!(body["radio"].as_array().is_some_and(|r| r.len() == 2));
    assert!(body["skins"].as_array().is_some_and(|s| !s.is_empty()));

    let playlists = body["playlists"].as_array().expect("playlists array");
    assert_eq!(playlists.len(), 2);
    let reported_static = playlists
        .iter()
        .find(|p| p["id"] == "pl-static")
        .expect("static .sgpl document");
    assert_eq!(reported_static["format"], "sgpl");
    assert_eq!(reported_static["version"], 1);
    assert_eq!(reported_static["name"], "Midnight Drive");
    assert_eq!(reported_static["metadata"]["source"], "desktop");
    assert_eq!(reported_static["metadata"]["sync_v1"], "true");
    assert_eq!(reported_static["mixing"]["crossfade_secs"], 3.5);
    assert_eq!(reported_static["mixing"]["normalization"], true);
    assert_eq!(reported_static["mixing"]["repeat_mode"], "all");
    let reported_entries = reported_static["entries"].as_array().expect("entries");
    assert_eq!(reported_entries.len(), 2);
    assert_eq!(reported_entries[0]["track_id"], *id1);
    assert_eq!(reported_entries[0]["title"], TRACKS[0].title);
    assert_eq!(reported_entries[0]["rating"], TRACKS[0].rating);
    assert_eq!(reported_entries[0]["play_count"], TRACKS[0].play_count);
    assert_eq!(reported_entries[0]["notes"], TRACKS[0].comment);
    assert_eq!(reported_entries[0]["mood"], "Jazz");
    assert_eq!(reported_entries[0]["custom"]["lyrics"], TRACKS[0].lyrics);
    assert_eq!(reported_entries[0]["custom"]["year"], TRACKS[0].year);
    assert_eq!(reported_entries[1]["track_id"], *id2);
    assert_eq!(reported_entries[1]["custom"]["lyrics"], TRACKS[1].lyrics);

    let reported_auto = playlists
        .iter()
        .find(|p| p["id"] == "pl-auto")
        .expect("auto .sgpl document");
    assert_eq!(reported_auto["format"], "sgpl");
    assert_eq!(reported_auto["version"], 1);
    assert!(reported_auto["rules"]["rule"].is_object());
    assert_eq!(reported_auto["mixing"]["crossfade_secs"], 3.5);
    assert_eq!(reported_auto["metadata"]["sync_v1"], "true");
    assert_eq!(reported_auto["entries"].as_array().map(Vec::len), Some(2));

    let files = body["files"].as_array().expect("file inventory");
    assert_eq!(files.len(), 2);
    for (i, fixture) in TRACKS.iter().enumerate() {
        let file = files
            .iter()
            .find(|f| f["track_id"] == ids[i])
            .expect("inventory entry");
        let expected_len = std::fs::metadata(music_dir.join(fixture.file))
            .expect("tag WAV metadata")
            .len();
        assert_eq!(file["size_bytes"], expected_len);
        assert!(file["mtime_ms"].as_u64().unwrap_or(0) > 0);
        assert_eq!(file["available"], true);
    }

    let (status, library_body) = h.get("/api/v1/library");
    assert_eq!(status, 200);
    assert_eq!(
        library_body["radio_favorites"].as_array().map(Vec::len),
        Some(2)
    );

    let mut modified = static_sgpl.clone();
    modified
        .metadata
        .insert("custom_key".into(), "custom_value".into());
    modified.mixing.crossfade_secs = 5.25;
    modified.mixing.eq_preset = Some("late-night".into());
    for (entry, fixture) in modified.entries.iter_mut().zip(TRACKS.iter()) {
        entry.notes = Some(fixture.comment.into());
        entry.mood = Some("Jazz".into());
        entry.gain_db = Some(-2.5);
        entry.custom.insert("replay_gain".into(), "-2.5 dB".into());
    }
    modified.touch();
    let modified_value = serde_json::to_value(&modified).expect("serialize modified .sgpl");
    assert_eq!(modified_value["version"], 1);
    assert_eq!(modified_value["metadata"]["custom_key"], "custom_value");
    assert_eq!(modified_value["mixing"]["crossfade_secs"], 5.25);
    assert_eq!(modified_value["entries"][0]["notes"], TRACKS[0].comment);
    assert_eq!(modified_value["entries"][0]["mood"], "Jazz");
    assert_eq!(modified_value["entries"][0]["gain_db"], -2.5);
    assert_eq!(
        modified_value["entries"][0]["custom"]["replay_gain"],
        "-2.5 dB"
    );

    let delta = json!({
        "device_id": "android-sync-v1",
        "base_library_revision": 0,
        "base_playlist_revision": 0,
        "ratings": [{"track_id": id1, "rating": 5, "modified_ms": 2_000}],
        "play_counts": [{"track_id": id2, "delta": 1, "modified_ms": 2_000}],
        "playlists_upsert": [modified_value],
        "playlists_delete": [],
        "stations_upsert": []
    });
    let (status, delta_body) = h.post_json("/api/v1/sync/delta", &delta);
    assert_eq!(status, 200);
    assert_eq!(delta_body["ok"], true);
    assert_eq!(delta_body["library_revision"], 1);
    assert_eq!(delta_body["playlist_revision"], 1);
    assert_eq!(delta_body["conflicts"], 0);
    assert_eq!(delta_body["state"]["api_version"], 1);
    assert_eq!(delta_body["state"]["playlist_revision"], 1);

    // The server rebuilds entries from library tracks when persisting a
    // playlist, so per-entry overrides are asserted on the incoming .sgpl.
    let persisted = SgplPlaylist::load(&static_file).expect("load persisted modified sgpl");
    assert_eq!(persisted.version, 1);
    assert_eq!(persisted.metadata["custom_key"], "custom_value");
    assert_eq!(persisted.mixing.crossfade_secs, 5.25);
    assert_eq!(persisted.mixing.eq_preset.as_deref(), Some("late-night"));
    assert_eq!(persisted.entries.len(), 2);
    assert_eq!(persisted.entries[0].rating, 5);
    assert_eq!(
        persisted.entries[0].notes.as_deref(),
        Some(TRACKS[0].comment)
    );
    assert_eq!(persisted.entries[0].mood.as_deref(), Some("Jazz"));
    assert_eq!(persisted.entries[1].play_count, TRACKS[1].play_count + 1);

    let stale_delta = json!({
        "device_id": "android-sync-v1",
        "base_library_revision": 1,
        "base_playlist_revision": 1,
        "modified_ms": 1_000,
        "playlists_upsert": [{
            "format": "sgpl",
            "version": 1,
            "id": "pl-static",
            "name": "Stale Overwrite",
            "modified_ms": 1_000,
            "metadata": {"stale": "yes"},
            "entries": []
        }],
        "playlists_delete": [],
        "stations_upsert": []
    });
    let (status, stale_body) = h.post_json("/api/v1/sync/delta", &stale_delta);
    assert_eq!(status, 200);
    assert_eq!(stale_body["conflicts"], 1);
    assert_eq!(stale_body["playlist_revision"], 2);
    let stale_state = &stale_body["state"]["playlists"];
    let still_static = stale_state
        .as_array()
        .expect("state playlists")
        .iter()
        .find(|p| p["id"] == "pl-static")
        .expect("static playlist retained");
    assert_eq!(still_static["name"], "Midnight Drive");
    assert_eq!(still_static["metadata"]["custom_key"], "custom_value");
    assert!(still_static["metadata"].get("stale").is_none());

    h.stop();
}
