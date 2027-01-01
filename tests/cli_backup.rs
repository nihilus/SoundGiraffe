mod common;

use common::Sandbox;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_soundgiraffe");
const TIMEOUT: Duration = Duration::from_secs(30);
const SYNC_TOKEN: &str = "cli-backup-sync-token-do-not-leak";
const LASTFM_SECRET: &str = "cli-backup-lastfm-secret-do-not-leak";
const TRACK_TITLE: &str = "Sunset Drive";
const TRACK_ARTIST: &str = "The Waves";
const PLAYLIST_NAME: &str = "Road Trip";

struct ChildGuard {
    child: Child,
    finished: bool,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn run_child(cmd: &mut Command) -> Output {
    let mut guard = ChildGuard {
        child: cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn soundgiraffe"),
        finished: false,
    };
    let mut stdout = guard.child.stdout.take().expect("stdout pipe");
    let mut stderr = guard.child.stderr.take().expect("stderr pipe");
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.read_to_end(&mut buf).expect("read stdout");
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stderr.read_to_end(&mut buf).expect("read stderr");
        buf
    });

    let start = Instant::now();
    let status = loop {
        if let Some(status) = guard.child.try_wait().expect("poll soundgiraffe") {
            guard.finished = true;
            break status;
        }
        if start.elapsed() >= TIMEOUT {
            let _ = guard.child.kill();
            let _ = guard.child.wait();
            let _ = out_thread.join();
            let _ = err_thread.join();
            panic!("soundgiraffe timed out after {TIMEOUT:?}");
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    Output {
        status,
        stdout: out_thread.join().expect("stdout reader"),
        stderr: err_thread.join().expect("stderr reader"),
    }
}

fn run_ok(cmd: &mut Command, args: &[&str]) -> String {
    let output = run_child(cmd.args(args));
    assert!(
        output.status.success(),
        "soundgiraffe {args:?} failed with {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 stdout")
}

struct CliSandbox {
    inner: Sandbox,
    settings: PathBuf,
}

impl CliSandbox {
    fn new(name: &str) -> Self {
        let mut inner = Sandbox::new(name);
        let settings = inner.path("settings.txt");
        inner.set_var("SG_SETTINGS", &settings);
        Self { inner, settings }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.inner.path(name)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.env("SG_CONFIG_DIR", &self.inner.dir)
            .env("SG_SETTINGS", &self.settings)
            .env("XDG_CACHE_HOME", &self.inner.dir);
        cmd
    }

    fn fresh_command(&self, name: &str) -> Command {
        let dir = self.path(name);
        std::fs::create_dir_all(&dir).expect("create fresh config dir");
        let mut cmd = self.command();
        cmd.env("SG_CONFIG_DIR", &dir)
            .env("SG_SETTINGS", dir.join("settings.txt"))
            .env("XDG_CACHE_HOME", &dir);
        cmd
    }

    fn stdout(&self, args: &[&str]) -> String {
        run_ok(&mut self.command(), args)
    }
}

fn json_file(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("read JSON file"))
        .expect("parse JSON file")
}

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
    out.extend_from_slice(payload);
    out
}

fn text_frame(id: &str, text: &str) -> Vec<u8> {
    let mut payload = vec![0];
    payload.extend_from_slice(text.as_bytes());
    id3_frame(id, &payload)
}

fn tagged_wav_bytes() -> Vec<u8> {
    let mut popm = b"cli-backup\0".to_vec();
    popm.push(196); // rating 4/5
    let body: Vec<u8> = [
        text_frame("TIT2", TRACK_TITLE),
        text_frame("TPE1", TRACK_ARTIST),
        text_frame("TALB", "Horizon"),
        text_frame("TYER", "2021"),
        text_frame("TRCK", "3/12"),
        id3_frame("POPM", &popm),
    ]
    .concat();

    let samples = 800u16;
    let data_len = usize::from(samples) * 2;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_len as u32).to_le_bytes());
    wav.resize(wav.len() + data_len, 0);

    let mut out = vec![b'I', b'D', b'3', 3, 0, 0];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out.extend_from_slice(&wav);
    out
}

/// Seed one scanned, ID3-tagged WAV, one M3U-imported static playlist,
/// radio state and secret-bearing settings/lastfm files.
fn seed(sb: &CliSandbox) -> PathBuf {
    let music = sb.path("music");
    std::fs::create_dir_all(&music).expect("create music dir");
    let wav = music.join("sunset_drive.wav");
    std::fs::write(&wav, tagged_wav_bytes()).expect("write tagged WAV");

    let scan = sb.stdout(&["--scan", music.to_str().unwrap()]);
    assert!(scan.contains("+1 added"), "unexpected scan output: {scan}");

    let m3u = sb.path("road_trip.m3u");
    std::fs::write(
        &m3u,
        "#EXTM3U\n#PLAYLIST:Road Trip\n#EXTINF:0,The Waves - Sunset Drive\nmusic/sunset_drive.wav\n",
    )
    .expect("write M3U");
    let imported = sb.stdout(&["--import-playlist", m3u.to_str().unwrap()]);
    assert!(
        imported.contains("imported playlist 'Road Trip'") && imported.contains("with 1 track(s)"),
        "unexpected M3U import output: {imported}"
    );

    let settings =
        format!("theme\tdark\nsync_enabled\t1\nsync_port\t4799\nsync_token\t{SYNC_TOKEN}\n");
    std::fs::write(&sb.settings, settings).expect("write settings");
    std::fs::write(
        sb.path("lastfm.json"),
        serde_json::json!({
            "api_key": "cli-backup-lastfm-key",
            "api_secret": LASTFM_SECRET,
            "session_key": "cli-backup-lastfm-session",
            "username": "listener",
            "enabled": true
        })
        .to_string(),
    )
    .expect("write lastfm.json");
    std::fs::write(
        sb.path("radio.json"),
        serde_json::json!({
            "stations": [{
                "id": "station-cli-backup",
                "name": "Sandbox FM",
                "url": "https://example.invalid/stream",
                "genre": "Jazz",
                "country": "SE",
                "bitrate": 128,
                "codec": "mp3",
                "homepage": "",
                "favicon": ""
            }],
            "favorites": ["station-cli-backup"]
        })
        .to_string(),
    )
    .expect("write radio.json");

    let lib = json_file(&sb.path("library.json"));
    let tracks = lib["tracks"].as_array().expect("tracks array");
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["title"], TRACK_TITLE);
    assert_eq!(tracks[0]["artist"], TRACK_ARTIST);
    assert_eq!(tracks[0]["album"], "Horizon");
    assert_eq!(tracks[0]["year"], 2021);
    assert_eq!(tracks[0]["track"], 3);
    assert_eq!(tracks[0]["rating"], 4);
    assert_eq!(tracks[0]["path"], wav.to_string_lossy().into_owned());
    let playlists = lib["playlists"].as_array().expect("playlists array");
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0]["name"], PLAYLIST_NAME);
    assert_eq!(
        playlists[0]["track_ids"],
        serde_json::json!([tracks[0]["id"]])
    );
    wav
}

fn assert_no_secrets_in_dir(dir: &Path) {
    for entry in std::fs::read_dir(dir).expect("read config dir") {
        let path = entry.expect("dir entry").path();
        if path.is_file() {
            let text = std::fs::read_to_string(&path).expect("read config file");
            for secret in [SYNC_TOKEN, LASTFM_SECRET] {
                assert!(
                    !text.contains(secret),
                    "secret leaked into {}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn backup_creates_v1_json_without_secrets_and_restores_into_fresh_config() {
    let sb = CliSandbox::new("backup-cli");
    let wav = seed(&sb);

    let backup_path = sb.path("library-backup.json");
    let out = run_ok(
        &mut sb.command(),
        &["--backup", backup_path.to_str().unwrap()],
    );
    assert!(
        out.contains("wrote backup"),
        "unexpected backup output: {out}"
    );

    let raw = std::fs::read_to_string(&backup_path).expect("read backup");
    let backup: Value = serde_json::from_str(&raw).expect("parse backup JSON");
    assert_eq!(backup["format"], "soundgiraffe-backup");
    assert_eq!(backup["version"], 1);
    assert_eq!(backup["library"]["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(backup["library"]["tracks"][0]["title"], TRACK_TITLE);
    assert_eq!(backup["library"]["tracks"][0]["artist"], TRACK_ARTIST);
    assert_eq!(backup["library"]["tracks"][0]["rating"], 4);
    assert_eq!(
        backup["library"]["tracks"][0]["path"],
        wav.to_string_lossy().into_owned()
    );
    assert_eq!(backup["library"]["playlists"].as_array().unwrap().len(), 1);
    assert_eq!(backup["library"]["playlists"][0]["name"], PLAYLIST_NAME);
    assert_eq!(backup["radio"]["stations"].as_array().unwrap().len(), 1);

    let settings = backup["settings"].as_str().expect("settings included");
    assert!(settings.contains("theme\tdark"));
    assert!(!settings.contains("sync_token"));
    assert!(backup["lastfm"].is_null());
    for secret in [SYNC_TOKEN, LASTFM_SECRET] {
        assert!(!raw.contains(secret), "backup leaked {secret}");
    }

    let restored_dir = sb.path("restored");
    let mut fresh = sb.fresh_command("restored");
    let out = run_ok(&mut fresh, &["--restore", backup_path.to_str().unwrap()]);
    assert!(
        out.contains("restored backup"),
        "unexpected restore output: {out}"
    );

    let restored = json_file(&restored_dir.join("library.json"));
    assert_eq!(restored["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(restored["tracks"][0]["title"], TRACK_TITLE);
    assert_eq!(restored["tracks"][0]["rating"], 4);
    assert_eq!(restored["playlists"].as_array().unwrap().len(), 1);
    assert_eq!(restored["playlists"][0]["name"], PLAYLIST_NAME);
    assert_eq!(
        restored["playlists"][0]["track_ids"],
        backup["library"]["playlists"][0]["track_ids"]
    );
    assert_eq!(
        json_file(&restored_dir.join("radio.json"))["stations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let restored_settings =
        std::fs::read_to_string(restored_dir.join("settings.txt")).expect("restored settings.txt");
    assert!(restored_settings.contains("theme\tdark"));
    assert!(!restored_settings.contains("sync_token"));
    assert!(!restored_dir.join("lastfm.json").exists());
    assert_no_secrets_in_dir(&restored_dir);
}

#[test]
fn usb_export_writes_v1_bundle_and_usb_import_round_trips() {
    let sb = CliSandbox::new("usb-cli");
    let wav = seed(&sb);

    let bundle = sb.path("usb-bundle");
    let out = run_ok(
        &mut sb.command(),
        &["--usb-export", bundle.to_str().unwrap()],
    );
    assert!(
        out.contains("exported USB bundle") && out.contains("0 error(s)"),
        "unexpected USB export output: {out}"
    );

    let manifest = json_file(&bundle.join("soundgiraffe-sync.json"));
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["device_id"], "desktop");
    assert_eq!(manifest["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["playlists"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["stations"].as_array().unwrap().len(), 1);
    let files = manifest["files"].as_object().expect("files map");
    assert_eq!(files.len(), 1);
    let (track_id, rel_name) = files.iter().next().unwrap();
    let audio = bundle.join("audio").join(rel_name.as_str().unwrap());
    assert!(audio.is_file(), "missing copied audio: {}", audio.display());
    assert_eq!(
        std::fs::read(&audio).expect("read copied audio"),
        std::fs::read(&wav).expect("read source WAV")
    );

    let playlist_files: Vec<PathBuf> = std::fs::read_dir(bundle.join("playlists"))
        .expect("read bundle playlists")
        .map(|e| e.expect("playlist entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "sgpl"))
        .collect();
    assert_eq!(playlist_files.len(), 1);
    let sgpl = json_file(&playlist_files[0]);
    assert_eq!(sgpl["format"], "sgpl");
    assert_eq!(sgpl["version"], 1);
    assert_eq!(sgpl["name"], PLAYLIST_NAME);
    assert_eq!(sgpl["entries"].as_array().unwrap().len(), 1);

    let restored_dir = sb.path("usb-restored");
    let mut fresh = sb.fresh_command("usb-restored");
    let out = run_ok(&mut fresh, &["--usb-import", bundle.to_str().unwrap()]);
    assert!(
        out.contains("+1 tracks added")
            && out.contains("1 playlists merged")
            && out.contains("1 stations merged")
            && out.contains("0 error(s)"),
        "unexpected USB import output: {out}"
    );

    let lib = json_file(&restored_dir.join("library.json"));
    assert_eq!(lib["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(lib["tracks"][0]["title"], TRACK_TITLE);
    assert_eq!(lib["tracks"][0]["id"].as_str(), Some(track_id.as_str()));
    assert!(
        lib["tracks"][0]["path"]
            .as_str()
            .unwrap()
            .contains("synced")
    );
    assert_eq!(lib["playlists"].as_array().unwrap().len(), 1);
    assert_eq!(lib["playlists"][0]["name"], PLAYLIST_NAME);
    assert_eq!(
        lib["playlists"][0]["track_ids"],
        serde_json::json!([track_id])
    );
    assert_eq!(
        json_file(&restored_dir.join("radio.json"))["stations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn export_sgpl_writes_v1_and_import_playlist_round_trips() {
    let sb = CliSandbox::new("sgpl-cli");
    seed(&sb);

    let sgpl_path = sb.path("road_trip.sgpl");
    let out = run_ok(
        &mut sb.command(),
        &[
            "--export-sgpl",
            PLAYLIST_NAME,
            "--out",
            sgpl_path.to_str().unwrap(),
        ],
    );
    assert!(
        out.contains("wrote"),
        "unexpected .sgpl export output: {out}"
    );

    let sgpl = json_file(&sgpl_path);
    assert_eq!(sgpl["format"], "sgpl");
    assert_eq!(sgpl["version"], 1);
    assert_eq!(sgpl["name"], PLAYLIST_NAME);
    let entries = sgpl["entries"].as_array().expect("entries array");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["title"], TRACK_TITLE);
    let track_id = entries[0]["track_id"].as_str().expect("entry track_id");
    assert_eq!(
        json_file(&sb.path("library.json"))["tracks"][0]["id"].as_str(),
        Some(track_id)
    );

    let restored_dir = sb.path("sgpl-restored");
    let mut fresh = sb.fresh_command("sgpl-restored");
    let out = run_ok(
        &mut fresh,
        &["--import-playlist", sgpl_path.to_str().unwrap()],
    );
    assert!(
        out.contains("imported playlist 'Road Trip'") && out.contains("with 1 track(s)"),
        "unexpected .sgpl import output: {out}"
    );

    let lib = json_file(&restored_dir.join("library.json"));
    assert_eq!(lib["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(lib["tracks"][0]["title"], TRACK_TITLE);
    assert_eq!(lib["tracks"][0]["artist"], TRACK_ARTIST);
    assert_eq!(lib["tracks"][0]["id"].as_str(), Some(track_id));
    assert_eq!(lib["playlists"].as_array().unwrap().len(), 1);
    assert_eq!(lib["playlists"][0]["name"], PLAYLIST_NAME);
    assert_eq!(
        lib["playlists"][0]["track_ids"],
        serde_json::json!([track_id])
    );
}
