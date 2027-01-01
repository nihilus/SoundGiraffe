mod common;

use common::Sandbox;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_soundgiraffe");
const TIMEOUT: Duration = Duration::from_secs(20);

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run_child(cmd: &mut Command, stdin_lines: &[String], timeout: Duration) -> Output {
    let stdin_mode = if stdin_lines.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    };
    let mut child = ChildGuard(
        cmd.stdin(stdin_mode)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn soundgiraffe"),
    );
    if !stdin_lines.is_empty() {
        let mut stdin = child.0.stdin.take().expect("child stdin");
        for line in stdin_lines {
            stdin.write_all(line.as_bytes()).expect("write child stdin");
        }
        drop(stdin);
    }
    let mut stdout = child.0.stdout.take().expect("child stdout");
    let mut stderr = child.0.stderr.take().expect("child stderr");
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.read_to_end(&mut buf).expect("read child stdout");
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stderr.read_to_end(&mut buf).expect("read child stderr");
        buf
    });

    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.0.try_wait().expect("poll soundgiraffe") {
            break status;
        }
        if start.elapsed() >= timeout {
            let _ = child.0.kill();
            let _ = child.0.wait();
            let _ = out_thread.join();
            let _ = err_thread.join();
            panic!("soundgiraffe timed out after {timeout:?}");
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    Output {
        status,
        stdout: out_thread.join().expect("stdout reader"),
        stderr: err_thread.join().expect("stderr reader"),
    }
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

    fn stdout(&self, args: &[&str]) -> String {
        let output = run_child(self.command().args(args), &[], TIMEOUT);
        assert!(
            output.status.success(),
            "soundgiraffe {args:?} failed with {:?}\nstderr: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("UTF-8 stdout")
    }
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
    let mut popm = b"cli-extra\0".to_vec();
    popm.push(196);
    let body: Vec<u8> = [
        text_frame("TIT2", "Savannah Sunset"),
        text_frame("TPE1", "Acacia Quartet"),
        text_frame("TALB", "Plains"),
        text_frame("TYER", "2022"),
        text_frame("TRCK", "2/9"),
        id3_frame("POPM", &popm),
    ]
    .concat();
    let mut out = vec![b'I', b'D', b'3', 3, 0, 0];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out.extend_from_slice(&wav_bytes(8000, 800));
    out
}

#[test]
fn dump_id3_reads_synthetic_v23_wav() {
    let sb = CliSandbox::new("extra-dump-id3");
    let wav = sb.path("tagged.wav");
    std::fs::write(&wav, tagged_wav_bytes()).expect("write tagged WAV");

    let out = sb.stdout(&["--dump-id3", wav.to_str().unwrap()]);
    let tag: serde_json::Value = serde_json::from_str(&out).expect("ID3 JSON");
    assert_eq!(tag["version"], serde_json::json!([3, 0]));
    assert_eq!(tag["title"], "Savannah Sunset");
    assert_eq!(tag["artist"], "Acacia Quartet");
    assert_eq!(tag["album"], "Plains");
    assert_eq!(tag["year"], 2022);
    assert_eq!(tag["track"], 2);
    assert_eq!(tag["rating"], 4);
}

#[test]
fn dump_formats_lists_audio_formats() {
    let sb = CliSandbox::new("extra-dump-formats");
    let out = sb.stdout(&["--dump-formats"]).to_lowercase();
    for ext in ["mp3", "ogg", "flac", "aac", "wav"] {
        assert!(out.contains(ext), "missing {ext} in --dump-formats");
    }
    assert!(out.contains("playable="));
    assert!(out.contains("tags="));
}

#[test]
fn dump_radio_reads_config_dir_library() {
    let sb = CliSandbox::new("extra-dump-radio");
    let defaults: serde_json::Value =
        serde_json::from_str(&sb.stdout(&["--dump-radio"])).expect("default radio JSON");
    assert!(!defaults["stations"].as_array().unwrap().is_empty());
    assert!(!defaults["favorites"].as_array().unwrap().is_empty());

    let custom = serde_json::json!({
        "stations": [{
            "id": "station-extra",
            "name": "Sandboxed FM",
            "url": "https://example.invalid/stream",
            "genre": "Jazz",
            "country": "SE",
            "bitrate": 128,
            "codec": "mp3",
            "homepage": "",
            "favicon": ""
        }],
        "favorites": ["station-extra"]
    });
    std::fs::write(sb.path("radio.json"), custom.to_string()).expect("write radio.json");

    let out: serde_json::Value =
        serde_json::from_str(&sb.stdout(&["--dump-radio"])).expect("custom radio JSON");
    assert_eq!(out["stations"].as_array().unwrap().len(), 1);
    assert_eq!(out["stations"][0]["name"], "Sandboxed FM");
    assert_eq!(out["favorites"], serde_json::json!(["station-extra"]));
}

#[test]
fn list_skins_includes_builtins_and_installed_skin() {
    let sb = CliSandbox::new("extra-list-skins");
    let skins_dir = sb.path("skins");
    std::fs::create_dir_all(&skins_dir).expect("create skins dir");
    let custom = skins_dir.join("custom-demo.sgskin");
    std::fs::write(&custom, r#"{"name":"Custom Demo"}"#).expect("write custom skin");

    let out = sb.stdout(&["--list-skins"]);
    assert!(out.contains("Winamp Classic\tbuilt-in"), "output: {out}");
    assert!(out.contains("Winamp Midnight\tbuilt-in"), "output: {out}");
    assert!(
        out.contains(&format!("custom-demo\t{}", custom.display())),
        "output: {out}"
    );
}

#[test]
fn import_m3u_then_export_xspf_and_pls() {
    let sb = CliSandbox::new("extra-playlist-io");
    let wav = sb.path("clip.wav");
    std::fs::write(&wav, wav_bytes(8000, 800)).expect("write WAV");
    let m3u = sb.path("road_mix.m3u");
    std::fs::write(
        &m3u,
        "#EXTM3U\n#PLAYLIST:Road Mix\n#EXTINF:0,Unknown - clip\nclip.wav\n",
    )
    .expect("write M3U");

    let imported = sb.stdout(&["--import-playlist", m3u.to_str().unwrap()]);
    assert!(
        imported.contains("imported playlist 'Road Mix'") && imported.contains("with 1 track(s)"),
        "unexpected import output: {imported}"
    );

    let xspf_path = sb.path("road_mix.xspf");
    let out = sb.stdout(&[
        "--export-xspf",
        "Road Mix",
        "--out",
        xspf_path.to_str().unwrap(),
    ]);
    assert!(out.contains("wrote"), "unexpected XSPF output: {out}");
    let xspf = std::fs::read_to_string(&xspf_path).expect("read XSPF");
    assert!(xspf.contains("<playlist version=\"1\""));
    assert!(xspf.contains("<title>Road Mix</title>"));
    assert!(xspf.contains(&format!("<location>{}</location>", wav.display())));

    let pls_path = sb.path("road_mix.pls");
    let out = sb.stdout(&[
        "--export-pls",
        "Road Mix",
        "--out",
        pls_path.to_str().unwrap(),
    ]);
    assert!(out.contains("wrote"), "unexpected PLS output: {out}");
    let pls = std::fs::read_to_string(&pls_path).expect("read PLS");
    assert!(pls.starts_with("[playlist]\nNumberOfEntries=1\n"));
    assert!(pls.contains(&format!("File1={}\n", wav.display())));
    assert!(pls.contains("Version=2\n"));
}

#[test]
fn mcp_stdio_handshake_answers_initialize_and_tools_list() {
    let sb = CliSandbox::new("extra-mcp");
    let requests = [
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n".to_string(),
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n".to_string(),
    ];
    let output = run_child(sb.command().arg("--mcp"), &requests, TIMEOUT);
    assert!(
        output.status.success(),
        "--mcp failed with {:?}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 MCP stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "expected two JSON-RPC lines: {stdout}");

    let init: serde_json::Value = serde_json::from_str(lines[0]).expect("initialize JSON");
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "soundgiraffe");
    assert!(init["result"]["protocolVersion"].is_string());

    let list: serde_json::Value = serde_json::from_str(lines[1]).expect("tools/list JSON");
    assert_eq!(list["jsonrpc"], "2.0");
    assert_eq!(list["id"], 2);
    let tools = list["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"library_search"), "tools: {names:?}");
    assert!(names.contains(&"playlist_export"), "tools: {names:?}");
}

#[test]
fn sync_serve_fails_with_exit_3_on_occupied_port() {
    let sb = CliSandbox::new("extra-sync-bind");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind port holder");
    let port = listener.local_addr().expect("listener addr").port();
    let output = run_child(
        sb.command()
            .args(["--sync-serve", "--bind", "127.0.0.1", "--port"])
            .arg(port.to_string()),
        &[],
        TIMEOUT,
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(3), "stderr: {stderr}");
    let addr = format!("127.0.0.1:{port}");
    assert!(
        stderr.contains(&addr),
        "expected bind address in stderr: {stderr}"
    );
    #[cfg(not(windows))]
    assert!(
        stderr.to_lowercase().contains("in use"),
        "expected bind failure message in stderr: {stderr}"
    );
}
