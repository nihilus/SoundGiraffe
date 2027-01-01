mod common;

use common::Sandbox;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_soundgiraffe");
const TIMEOUT: Duration = Duration::from_secs(30);

struct CliSandbox {
    inner: Sandbox,
}

impl CliSandbox {
    fn new(name: &str) -> Self {
        let mut inner = Sandbox::new(name);
        let settings = inner.path("settings.txt");
        inner.set_var("SG_SETTINGS", &settings);
        Self { inner }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.inner.path(name)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.env("SG_CONFIG_DIR", &self.inner.dir)
            .env("SG_SETTINGS", self.path("settings.txt"))
            .env("XDG_CACHE_HOME", &self.inner.dir);
        cmd
    }

    fn stdout(&self, args: &[&str]) -> String {
        let output = self.command().args(args).run();
        assert!(
            output.status.success(),
            "soundgiraffe {args:?} failed with {:?}\nstdout: {}\nstderr: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("UTF-8 stdout")
    }
}

trait RunWithTimeout {
    fn run(self) -> Output;
}

impl RunWithTimeout for &mut Command {
    fn run(self) -> Output {
        let start = Instant::now();
        let mut child = self
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn soundgiraffe");
        let mut stdout = child.stdout.take().expect("stdout pipe");
        let mut stderr = child.stderr.take().expect("stderr pipe");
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

        let status = loop {
            if let Some(status) = child.try_wait().expect("poll soundgiraffe") {
                break status;
            }
            if start.elapsed() >= TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_thread.join();
                let _ = err_thread.join();
                panic!("soundgiraffe timed out after {TIMEOUT:?}");
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        Output {
            status,
            stdout: out_thread.join().expect("stdout reader"),
            stderr: err_thread.join().expect("stderr reader"),
        }
    }
}

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7F) as u8,
        ((n >> 14) & 0x7F) as u8,
        ((n >> 7) & 0x7F) as u8,
        (n & 0x7F) as u8,
    ]
}

// id3::parse_id3v2 reads v2.3 frame payloads directly after the size field.
fn id3_frame(id: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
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

fn id3v23(frames: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = frames.iter().flatten().copied().collect();
    let mut out = vec![b'I', b'D', b'3', 3, 0, 0];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out
}

/// 16-bit mono PCM WAV with `samples` frames of silence.
fn wav_bytes(sample_rate: u32, samples: u16) -> Vec<u8> {
    let data_len = usize::from(samples) * 2;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    out.resize(out.len() + data_len, 0);
    out
}

fn tagged_wav_bytes() -> Vec<u8> {
    let mut popm = b"cli-test\0".to_vec();
    popm.push(196); // rating 4
    let tag = id3v23(&[
        text_frame("TIT2", "Sunset Drive"),
        text_frame("TPE1", "The Waves"),
        text_frame("TALB", "Horizon"),
        text_frame("TYER", "2021"),
        text_frame("TRCK", "3/12"),
        id3_frame("POPM", &popm),
    ]);
    let mut out = tag;
    out.extend_from_slice(&wav_bytes(8000, 800));
    out
}

fn music_dir(sb: &CliSandbox) -> PathBuf {
    let dir = sb.path("music");
    std::fs::create_dir_all(&dir).expect("create music dir");
    let wav = dir.join("sunset_drive.wav");
    std::fs::write(&wav, wav_bytes(8000, 800)).expect("write WAV");
    dir
}

fn library_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("read library.json"))
        .expect("parse library.json")
}

#[test]
fn help_lists_cli_modes() {
    let sb = CliSandbox::new("help");
    let out = sb.stdout(&["--help"]);
    assert!(out.contains("USAGE:"));
    for flag in [
        "--scan",
        "--dump-library",
        "--dump-formats",
        "--dump-id3",
        "--list-plugins",
        "--run-plugin",
        "--export-m3u",
    ] {
        assert!(out.contains(flag), "missing {flag} in --help");
    }
}

#[test]
fn dump_formats_includes_common_codecs() {
    let sb = CliSandbox::new("formats");
    let out = sb.stdout(&["--dump-formats"]).to_lowercase();
    for ext in ["mp3", "ogg", "flac", "aac", "wav"] {
        assert!(out.contains(ext), "missing {ext} in --dump-formats");
    }
}

#[test]
fn dump_id3_reads_v23_tag_on_wav() {
    let sb = CliSandbox::new("dump-id3");
    let path = sb.path("tagged.wav");
    std::fs::write(&path, tagged_wav_bytes()).expect("write tagged WAV");

    let out = sb.stdout(&["--dump-id3", path.to_str().unwrap()]);
    let tag: serde_json::Value = serde_json::from_str(&out).expect("ID3 JSON");
    assert_eq!(tag["version"], serde_json::json!([3, 0]));
    assert_eq!(tag["title"], "Sunset Drive");
    assert_eq!(tag["artist"], "The Waves");
    assert_eq!(tag["album"], "Horizon");
    assert_eq!(tag["year"], 2021);
    assert_eq!(tag["track"], 3);
    assert_eq!(tag["rating"], 4);
}

#[test]
fn scan_then_dump_library_contains_track() {
    let sb = CliSandbox::new("scan-library");
    let dir = music_dir(&sb);
    let wav = dir.join("sunset_drive.wav");

    let scan = sb.stdout(&["--scan", dir.to_str().unwrap()]);
    assert!(scan.contains("+1 added"), "unexpected scan output: {scan}");

    let dumped = sb.stdout(&["--dump-library"]);
    let lib: serde_json::Value = serde_json::from_str(&dumped).expect("library JSON");
    let tracks = lib["tracks"].as_array().expect("tracks array");
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["path"], wav.to_string_lossy().into_owned());
    assert_eq!(tracks[0]["title"], "sunset_drive");
    assert!(tracks[0]["duration_ms"].as_u64().unwrap() > 0);
    let dir_str = dir.to_string_lossy().into_owned();
    assert!(
        lib["folders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str() == Some(dir_str.as_str()))
    );
}

#[test]
fn list_plugins_includes_builtins() {
    let sb = CliSandbox::new("list-plugins");
    let out = sb.stdout(&["--list-plugins"]);
    assert!(out.contains("Auto-Tag from Filename"));
    assert!(out.contains("Top Rated Report"));
}

#[test]
fn run_plugin_top_rated_report_after_scan() {
    let sb = CliSandbox::new("run-plugin");
    let dir = music_dir(&sb);
    let scan = sb.stdout(&["--scan", dir.to_str().unwrap()]);
    assert!(scan.contains("+1 added"), "unexpected scan output: {scan}");

    let out = sb.stdout(&["--run-plugin", "Top Rated Report"]);
    assert!(out.contains("[Top Rated Report]"));
    assert!(out.contains("no tracks rated 4 or 5"));

    let lib_path = sb.path("library.json");
    let mut lib = library_json(&lib_path);
    lib["tracks"][0]["title"] = serde_json::json!("Sunset Drive");
    lib["tracks"][0]["artist"] = serde_json::json!("The Waves");
    lib["tracks"][0]["rating"] = serde_json::json!(5);
    std::fs::write(&lib_path, serde_json::to_string(&lib).unwrap()).expect("write library.json");

    let out = sb.stdout(&["--run-plugin", "Top Rated Report"]);
    assert!(
        out.contains("[Top Rated Report] The Waves - Sunset Drive (5/5)"),
        "unexpected plugin output: {out}"
    );
}

#[test]
fn export_m3u_writes_playlist_file() {
    let sb = CliSandbox::new("export-m3u");
    let dir = music_dir(&sb);
    let wav = dir.join("sunset_drive.wav");
    let scan = sb.stdout(&["--scan", dir.to_str().unwrap()]);
    assert!(scan.contains("+1 added"), "unexpected scan output: {scan}");

    let lib_path = sb.path("library.json");
    let mut lib = library_json(&lib_path);
    let id = lib["tracks"][0]["id"]
        .as_str()
        .expect("track id")
        .to_string();
    lib["playlists"]
        .as_array_mut()
        .expect("playlists array")
        .push(serde_json::json!({
            "id": "pl-cli-test",
            "name": "Road Trip",
            "track_ids": [id],
            "auto": null
        }));
    std::fs::write(&lib_path, serde_json::to_string(&lib).unwrap()).expect("write library.json");

    let out_path = sb.path("road_trip.m3u");
    let out = sb.stdout(&[
        "--export-m3u",
        "Road Trip",
        "--out",
        out_path.to_str().unwrap(),
    ]);
    assert!(out.contains("wrote"), "unexpected export output: {out}");

    let text = std::fs::read_to_string(&out_path).expect("read exported M3U");
    assert!(text.starts_with("#EXTM3U\n#PLAYLIST:Road Trip\n"));
    assert!(text.contains("#EXTINF:"));
    let wav_str = wav.to_string_lossy().into_owned();
    assert!(text.contains(wav_str.as_str()));
}
