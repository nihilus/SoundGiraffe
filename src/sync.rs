//! Local HTTP sync API for the Android companion app.
//!
//! Loopback-only by default; binding to the LAN happens only when sync is
//! enabled in Settings. Every request (except `/api/v1/ping` without auth,
//! which returns 401) requires `Authorization: Bearer <sync_token>` and has a
//! bounded body and concurrency limit.
//!
//! Sync v1 adds `.sgpl` playlist exchange, bidirectional file transfer and a
//! revision-based delta merge with last-write-wins conflict resolution.
//!
//! On a LAN bind, a UDP beacon on `DISCOVERY_PORT` answers `SG_DISCOVER`
//! probes with the sync port so companion apps can find the server.

use crate::library::{AutoPlaylist, Library, Playlist, Track};
use crate::radio::{RadioLibrary, Station};
use crate::sgpl::{Rule, RuleSet, SGPL_FORMAT, SGPL_VERSION, SgplEntry, SgplPlaylist};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const API_VERSION: u32 = 1;
pub const DISCOVERY_PORT: u16 = 4784;
const SYNC_STATE_API_VERSION: u32 = API_VERSION;
const DISCOVERY_PROBE: &[u8] = b"SG_DISCOVER";
const DISCOVERY_MAX_DATAGRAM: usize = 1024;
const DISCOVERY_POLL: Duration = Duration::from_millis(50);
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const MAX_UPLOAD_BYTES: usize = 128 * 1024 * 1024;
const MAX_CONCURRENT: usize = 8;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_DEVICE_LOG: usize = 200;
pub const RATE_LIMIT_MAX_REQUESTS: usize = 60;
pub const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(10);
const DEFAULT_SEARCH_LIMIT: usize = 50;
const MAX_SEARCH_LIMIT: usize = 100;
const MAX_QUEUE_ITEMS: usize = 10_000;

pub fn discover_beacon_port() -> u16 {
    DISCOVERY_PORT
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NowPlaying {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub playing: bool,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlaybackQueue {
    pub queue: Vec<String>,
    pub queue_pos: usize,
    pub shuffle: bool,
    pub repeat: String,
}

impl Default for PlaybackQueue {
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            queue_pos: 0,
            shuffle: false,
            repeat: "all".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyncState {
    pub library: Arc<Mutex<Library>>,
    pub radio: Arc<Mutex<RadioLibrary>>,
    pub now_playing: Arc<Mutex<NowPlaying>>,
    pub queue: Arc<Mutex<PlaybackQueue>>,
    pub token: String,
    pub library_revision: u64,
    pub playlist_revision: u64,
    pub device_log: Vec<String>,
    pub metadata_timestamps: HashMap<String, u64>,
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            library: Arc::new(Mutex::new(Library::default())),
            radio: Arc::new(Mutex::new(RadioLibrary::default())),
            now_playing: Arc::new(Mutex::new(NowPlaying::default())),
            queue: Arc::new(Mutex::new(PlaybackQueue::default())),
            token: String::new(),
            library_revision: 0,
            playlist_revision: 0,
            device_log: Vec::new(),
            metadata_timestamps: HashMap::new(),
        }
    }
}

/// Sliding-window request limiter enforced per source IP and globally.
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    state: Mutex<RateLimiterState>,
}

#[derive(Default)]
struct RateLimiterState {
    global: VecDeque<Instant>,
    per_ip: HashMap<IpAddr, VecDeque<Instant>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests: max_requests.max(1),
            window,
            state: Mutex::new(RateLimiterState::default()),
        }
    }

    pub fn allow(&self, ip: IpAddr) -> bool {
        self.allow_at(ip, Instant::now())
    }

    pub fn allow_at(&self, ip: IpAddr, now: Instant) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let cutoff = now.checked_sub(self.window);
        state.global.retain(|t| cutoff.is_none_or(|c| *t > c));
        state.per_ip.retain(|_, queue| {
            queue.retain(|t| cutoff.is_none_or(|c| *t > c));
            !queue.is_empty()
        });
        let global_full = state.global.len() >= self.max_requests;
        let ip_full = state
            .per_ip
            .get(&ip)
            .is_some_and(|queue| queue.len() >= self.max_requests);
        if global_full || ip_full {
            return false;
        }
        state.global.push_back(now);
        state.per_ip.entry(ip).or_default().push_back(now);
        true
    }

    pub fn reset(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.global.clear();
        state.per_ip.clear();
    }
}

pub struct SyncServer {
    addr: String,
    stop: Arc<AtomicBool>,
    limiter: Arc<RateLimiter>,
    handle: Option<thread::JoinHandle<()>>,
    discovery_handle: Option<thread::JoinHandle<()>>,
}

impl SyncServer {
    pub fn start(bind: &str, port: u16, state: SyncState) -> Result<Self, String> {
        let addr = format!("{bind}:{port}");
        let listener = TcpListener::bind(&addr).map_err(|e| format!("{addr}: {e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let sync_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let limiter = Arc::new(RateLimiter::new(RATE_LIMIT_MAX_REQUESTS, RATE_LIMIT_WINDOW));
        let connection_limiter = Arc::clone(&limiter);
        let shared = Arc::new(Mutex::new(state));
        let handle = thread::Builder::new()
            .name("sg-sync".to_string())
            .spawn(move || {
                let active = Arc::new(AtomicUsize::new(0));
                while !stop_flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if active.fetch_add(1, Ordering::Relaxed) >= MAX_CONCURRENT {
                                active.fetch_sub(1, Ordering::Relaxed);
                                let _ = stream.shutdown(std::net::Shutdown::Both);
                                continue;
                            }
                            let shared = Arc::clone(&shared);
                            let limiter = Arc::clone(&connection_limiter);
                            let active = Arc::clone(&active);
                            let _ = thread::Builder::new().spawn(move || {
                                handle_connection(stream, &shared, &limiter);
                                active.fetch_sub(1, Ordering::Relaxed);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(50));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let discovery_handle = if is_loopback_bind(bind) {
            None
        } else {
            start_discovery(sync_port, &stop)
        };
        Ok(Self {
            addr,
            stop,
            limiter,
            handle: Some(handle),
            discovery_handle,
        })
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }

    pub fn reset_rate_limit(&self) {
        self.limiter.reset();
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.discovery_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SyncServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn is_loopback_bind(bind: &str) -> bool {
    let host = bind.strip_prefix('[').unwrap_or(bind);
    let host = host.strip_suffix(']').unwrap_or(host);
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn start_discovery(sync_port: u16, stop: &Arc<AtomicBool>) -> Option<thread::JoinHandle<()>> {
    let socket = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)).ok()?;
    socket.set_read_timeout(Some(DISCOVERY_POLL)).ok()?;
    let _ = socket.set_write_timeout(Some(Duration::from_secs(2)));
    let stop = Arc::clone(stop);
    thread::Builder::new()
        .name("sg-discover".to_string())
        .spawn(move || {
            let mut buf = [0u8; DISCOVERY_MAX_DATAGRAM];
            while !stop.load(Ordering::Relaxed) {
                let (len, peer) = match socket.recv_from(&mut buf) {
                    Ok(received) => received,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut =>
                    {
                        continue;
                    }
                    Err(_) => break,
                };
                if len < DISCOVERY_PROBE.len()
                    || !buf[..len]
                        .windows(DISCOVERY_PROBE.len())
                        .any(|w| w == DISCOVERY_PROBE)
                {
                    continue;
                }
                let response = format!(
                    "{{\"app\":\"SoundGiraffe\",\"api_version\":{API_VERSION},\"port\":{sync_port}}}"
                );
                let _ = socket.send_to(response.as_bytes(), peer);
            }
        })
        .ok()
}

fn with_state<T>(shared: &Arc<Mutex<SyncState>>, f: impl FnOnce(&mut SyncState) -> T) -> T {
    let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(unix)]
fn fill_os_entropy(bytes: &mut [u8]) -> bool {
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(bytes))
        .is_ok()
}

#[cfg(not(unix))]
fn fill_os_entropy(_bytes: &mut [u8]) -> bool {
    false
}

static FALLBACK_TOKEN_SEQ: AtomicU64 = AtomicU64::new(0);

/// Generate a fresh sync bearer token from OS entropy.
///
/// On Unix this reads 16 bytes from `/dev/urandom` and renders `sg-` followed
/// by 32 lowercase hex digits. Other platforms (and a failed read) fall back to
/// a time/pid/counter mix; that fallback is not cryptographically secure.
pub fn generate_sync_token() -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0u8; 16];
    if !fill_os_entropy(&mut bytes) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = FALLBACK_TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = u64::from(std::process::id());
        let mut state = (nanos as u64) ^ ((nanos >> 64) as u64) ^ (pid << 32) ^ seq;
        for chunk in bytes.chunks_mut(8) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let le = state.to_le_bytes();
            chunk.copy_from_slice(&le[..chunk.len()]);
        }
    }
    let mut token = String::with_capacity(3 + bytes.len() * 2);
    token.push_str("sg-");
    for byte in bytes {
        token.push(HEX[usize::from(byte >> 4)] as char);
        token.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    token
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn parse_headers(reader: &mut BufReader<TcpStream>) -> (String, Vec<(String, String)>) {
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return (String::new(), Vec::new());
    }
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    (request_line, headers)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn decode_component(raw: &str, plus_as_space: bool) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(byte) = u8::from_str_radix(hex, 16)
            {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        if plus_as_space && bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_header_value(raw: &str) -> String {
    let has_percent = raw.as_bytes().contains(&b'%');
    decode_component(raw, has_percent)
}

fn decoded_header(headers: &[(String, String)], name: &str) -> Option<String> {
    header(headers, name).map(decode_header_value)
}

fn query_value(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_component(key, true) == name {
            return Some(decode_component(value, true));
        }
    }
    None
}

fn safe_segment(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

enum Route {
    Json {
        status: u16,
        value: Value,
        extra: Vec<(String, String)>,
    },
    File {
        status: u16,
        path: PathBuf,
        content_type: &'static str,
        range: Option<(u64, u64)>,
        total: u64,
    },
}

impl Route {
    fn json(status: u16, value: Value) -> Self {
        Self::Json {
            status,
            value,
            extra: Vec::new(),
        }
    }
}

fn write_json(stream: &TcpStream, status: u16, value: &Value) {
    write_json_with_extra(stream, status, value, &[]);
}

fn write_json_with_extra(
    stream: &TcpStream,
    status: u16,
    value: &Value,
    extra: &[(String, String)],
) {
    let body_text = value.to_string();
    let mut response = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n",
        reason(status),
        body_text.len()
    );
    for (k, v) in extra {
        response.push_str(&format!("{k}: {v}\r\n"));
    }
    response.push_str(&format!("Connection: close\r\n\r\n{body_text}"));
    let mut writer = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let _ = writer.write_all(response.as_bytes());
    let _ = writer.flush();
}

fn write_file(
    stream: &TcpStream,
    status: u16,
    path: &Path,
    content_type: &str,
    range: Option<(u64, u64)>,
    total: u64,
) {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => {
            write_json(stream, 404, &json!({"error": "file not found"}));
            return;
        }
    };
    let (start, len) = match range {
        Some((s, e)) => (s, e - s + 1),
        None => (0, total),
    };
    let mut headers = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nAccept-Ranges: bytes\r\nContent-Length: {len}\r\n",
        reason(status)
    );
    if let Some((s, e)) = range {
        headers.push_str(&format!("Content-Range: bytes {s}-{e}/{total}\r\n"));
    }
    headers.push_str("Connection: close\r\n\r\n");

    let mut writer = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let _ = writer.set_write_timeout(Some(STREAM_TIMEOUT));
    if writer.write_all(headers.as_bytes()).is_err() {
        return;
    }
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut remaining = len;
    let mut chunk = [0u8; STREAM_CHUNK_BYTES];
    while remaining > 0 {
        let want = remaining.min(chunk.len() as u64) as usize;
        match file.read(&mut chunk[..want]) {
            Ok(0) => break,
            Ok(n) => {
                if writer.write_all(&chunk[..n]).is_err() {
                    return;
                }
                remaining -= n as u64;
            }
            Err(_) => return,
        }
    }
    let _ = writer.flush();
}

fn handle_connection(stream: TcpStream, shared: &Arc<Mutex<SyncState>>, limiter: &RateLimiter) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let peer_ip = stream
        .peer_addr()
        .map(|addr| addr.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    if !limiter.allow(peer_ip) {
        write_json_with_extra(
            &stream,
            429,
            &json!({"error": "rate limit exceeded"}),
            &[(
                "Retry-After".to_string(),
                RATE_LIMIT_WINDOW.as_secs().max(1).to_string(),
            )],
        );
        return;
    }
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let (request_line, headers) = parse_headers(&mut reader);
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let token = header(&headers, "authorization")
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .unwrap_or("");
    let authorized = with_state(shared, |st| constant_time_eq(token, &st.token));
    if !authorized {
        write_json(&stream, 401, &json!({"error": "unauthorized"}));
        return;
    }

    let path = target.split('?').next().unwrap_or("").to_string();
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let range = header(&headers, "range").map(str::to_string);
    let is_upload = method == "POST" && path.starts_with("/api/v1/files/");
    let declared_length: usize = header(&headers, "content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    if is_upload {
        if header(&headers, "transfer-encoding").is_some() {
            write_json(
                &stream,
                400,
                &json!({"error": "chunked upload unsupported"}),
            );
            return;
        }
        if declared_length > MAX_UPLOAD_BYTES {
            write_json(&stream, 413, &json!({"error": "upload too large"}));
            return;
        }
        let id = path.strip_prefix("/api/v1/files/").unwrap_or("");
        handle_upload(&mut reader, &stream, shared, id, declared_length, &headers);
        return;
    }

    let content_length = declared_length.min(MAX_REQUEST_BYTES);
    let mut body = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }

    let route = dispatch(&method, &path, query, range.as_deref(), &body, shared);
    match route {
        Route::Json {
            status,
            value,
            extra,
        } => write_json_with_extra(&stream, status, &value, &extra),
        Route::File {
            status,
            path,
            content_type,
            range,
            total,
        } => write_file(&stream, status, &path, content_type, range, total),
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

fn skin_palettes() -> Vec<Value> {
    crate::skins::available_skins()
        .into_iter()
        .filter_map(|(name, path)| {
            let pack = if path.as_os_str().is_empty() {
                crate::skins::builtin_pack(if name == "Winamp Midnight" {
                    "winamp-midnight"
                } else {
                    "winamp-classic"
                })
            } else {
                crate::skins::SkinPack::load(&path).ok()?
            };
            serde_json::to_value(&pack.palette).ok()
        })
        .collect()
}

fn skin_entries() -> Vec<Value> {
    crate::skins::available_skins()
        .into_iter()
        .filter_map(|(name, path)| {
            let pack = if path.as_os_str().is_empty() {
                crate::skins::builtin_pack(if name == "Winamp Midnight" {
                    "winamp-midnight"
                } else {
                    "winamp-classic"
                })
            } else {
                crate::skins::SkinPack::load(&path).ok()?
            };
            Some(json!({"name": pack.palette.name, "palette": pack.palette}))
        })
        .collect()
}

fn dispatch(
    method: &str,
    path: &str,
    query: &str,
    range: Option<&str>,
    body: &[u8],
    shared: &Arc<Mutex<SyncState>>,
) -> Route {
    match (method, path) {
        ("GET", "/api/v1/ping") => Route::json(
            200,
            json!({"ok": true, "app": "SoundGiraffe", "api_version": API_VERSION}),
        ),
        ("GET", "/api/v1/library") => with_state(shared, |st| {
            let lib = st.library.lock().unwrap();
            let radio = st.radio.lock().unwrap();
            let now = st.now_playing.lock().unwrap();
            Route::json(
                200,
                json!({
                    "tracks": lib.tracks,
                    "playlists": lib.playlists,
                    "folders": lib.folders,
                    "radio": radio.stations,
                    "radio_favorites": radio.favorites,
                    "now_playing": *now,
                    "skins": skin_palettes(),
                }),
            )
        }),
        ("GET", "/api/v1/sync/state") => Route::json(200, sync_state_payload(shared)),
        ("POST", "/api/v1/rating") => {
            let Ok(v) = serde_json::from_slice::<Value>(body) else {
                return Route::json(400, json!({"error": "bad JSON"}));
            };
            let id = v.get("id").and_then(Value::as_str).unwrap_or("");
            let rating = v.get("rating").and_then(Value::as_u64).unwrap_or(0).min(5) as u8;
            with_state(shared, |st| {
                let mut lib = st.library.lock().unwrap();
                let Some(track) = lib.track_by_id_mut(id) else {
                    return Route::json(404, json!({"error": "track not found"}));
                };
                track.rating = rating;
                let _ = lib.save(&Library::path());
                st.library_revision = st.library_revision.saturating_add(1);
                Route::json(200, json!({"ok": true, "id": id, "rating": rating}))
            })
        }
        ("POST", "/api/v1/playcount") => {
            let Ok(v) = serde_json::from_slice::<Value>(body) else {
                return Route::json(400, json!({"error": "bad JSON"}));
            };
            let id = v.get("id").and_then(Value::as_str).unwrap_or("");
            let delta = v.get("delta").and_then(Value::as_i64).unwrap_or(1).max(0) as u32;
            with_state(shared, |st| {
                let mut lib = st.library.lock().unwrap();
                let Some(track) = lib.track_by_id_mut(id) else {
                    return Route::json(404, json!({"error": "track not found"}));
                };
                track.play_count = track.play_count.saturating_add(delta);
                track.last_played = crate::library::now_secs();
                let count = track.play_count;
                let _ = lib.save(&Library::path());
                st.library_revision = st.library_revision.saturating_add(1);
                Route::json(200, json!({"ok": true, "id": id, "play_count": count}))
            })
        }
        ("POST", "/api/v1/playlist") => {
            let Ok(v) = serde_json::from_slice::<Value>(body) else {
                return Route::json(400, json!({"error": "bad JSON"}));
            };
            let name = v.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if name.is_empty() {
                return Route::json(400, json!({"error": "missing playlist name"}));
            }
            let ids: Vec<String> = v
                .get("track_ids")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            with_state(shared, |st| {
                let mut lib = st.library.lock().unwrap();
                let id = if let Some(existing) = lib
                    .playlists
                    .iter_mut()
                    .find(|p| p.name == name && p.auto.is_none())
                {
                    existing.track_ids = ids.clone();
                    existing.id.clone()
                } else {
                    lib.create_playlist(name, ids.clone())
                };
                let _ = lib.save(&Library::path());
                if let Some(playlist) = lib.playlists.iter().find(|p| p.id == id).cloned() {
                    let _ = save_sgpl(&playlist_to_sgpl(&lib, &playlist));
                }
                st.playlist_revision = st.playlist_revision.saturating_add(1);
                Route::json(
                    200,
                    json!({"ok": true, "id": id, "name": name, "count": ids.len()}),
                )
            })
        }
        ("DELETE", "/api/v1/playlist") => {
            let id = query
                .split('&')
                .find_map(|p| p.strip_prefix("id="))
                .unwrap_or("");
            with_state(shared, |st| {
                let mut lib = st.library.lock().unwrap();
                if !lib.playlists.iter().any(|p| p.id == id) {
                    return Route::json(404, json!({"error": "playlist not found"}));
                }
                lib.delete_playlist(id);
                let _ = lib.save(&Library::path());
                remove_sgpl(id);
                st.metadata_timestamps.remove(&format!("playlist:{id}"));
                st.playlist_revision = st.playlist_revision.saturating_add(1);
                Route::json(200, json!({"ok": true}))
            })
        }
        ("POST", "/api/v1/radio") => {
            let Ok(v) = serde_json::from_slice::<Value>(body) else {
                return Route::json(400, json!({"error": "bad JSON"}));
            };
            let Some(station) = v.get("station") else {
                return Route::json(400, json!({"error": "missing station"}));
            };
            let name = station
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let url = station
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if name.is_empty() || !url.starts_with("http") {
                return Route::json(400, json!({"error": "invalid station"}));
            }
            let mut s = Station::new(
                name,
                url,
                station.get("genre").and_then(Value::as_str).unwrap_or(""),
                station.get("country").and_then(Value::as_str).unwrap_or(""),
            );
            s.id = station
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(&s.id)
                .to_string();
            with_state(shared, |st| {
                let mut radio = st.radio.lock().unwrap();
                radio.add(s.clone());
                let _ = radio.save(&RadioLibrary::path());
                Route::json(200, json!({"ok": true, "station": s}))
            })
        }
        ("POST", "/api/v1/nowplaying") => {
            let Ok(v) = serde_json::from_slice::<NowPlaying>(body) else {
                return Route::json(400, json!({"error": "bad JSON"}));
            };
            with_state(shared, |st| {
                *st.now_playing.lock().unwrap() = v;
            });
            Route::json(200, json!({"ok": true}))
        }
        ("GET", "/api/v1/skins") => Route::json(200, json!({"skins": skin_entries()})),
        ("GET", "/api/v1/queue") => with_state(shared, |st| {
            let queue = st.queue.lock().unwrap();
            Route::json(200, queue_json(&queue))
        }),
        ("POST", "/api/v1/queue") => handle_queue_update(body, shared),
        ("POST", "/api/v1/playback") => handle_playback(body, shared),
        _ if method == "GET" && path == "/api/v1/search" => handle_search(query, shared),
        _ if method == "GET"
            && path.starts_with("/api/v1/playlists/")
            && path.ends_with("/tracks") =>
        {
            let id = path
                .strip_prefix("/api/v1/playlists/")
                .and_then(|rest| rest.strip_suffix("/tracks"))
                .unwrap_or("");
            handle_playlist_tracks(id, shared)
        }
        _ if method == "GET" && path.starts_with("/api/v1/files/") => handle_file_get(
            path.strip_prefix("/api/v1/files/").unwrap_or(""),
            range,
            shared,
        ),
        _ if method == "POST" && path == "/api/v1/sync/delta" => handle_delta(body, shared),
        _ => Route::json(404, json!({"error": "not found"})),
    }
}

fn queue_json(queue: &PlaybackQueue) -> Value {
    json!({
        "queue": queue.queue,
        "queue_pos": queue.queue_pos,
        "shuffle": queue.shuffle,
        "repeat": queue.repeat,
    })
}

fn handle_queue_update(body: &[u8], shared: &Arc<Mutex<SyncState>>) -> Route {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Route::json(400, json!({"error": "bad JSON"}));
    };
    let Some(object) = value.as_object() else {
        return Route::json(400, json!({"error": "bad JSON"}));
    };
    with_state(shared, |st| {
        let mut queue = st.queue.lock().unwrap();
        let mut next = queue.clone();
        if let Some(queue_value) = object.get("queue").or_else(|| object.get("track_ids")) {
            let Some(items) = queue_value.as_array() else {
                return Route::json(400, json!({"error": "invalid queue"}));
            };
            if items.len() > MAX_QUEUE_ITEMS {
                return Route::json(400, json!({"error": "queue too large"}));
            }
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                let Some(id) = item.as_str() else {
                    return Route::json(400, json!({"error": "invalid queue"}));
                };
                ids.push(id.to_string());
            }
            next.queue = ids;
            if !object.contains_key("queue_pos") {
                next.queue_pos = 0;
            }
        }
        if let Some(position) = object.get("queue_pos") {
            let Some(position) = position.as_u64() else {
                return Route::json(400, json!({"error": "invalid queue_pos"}));
            };
            next.queue_pos = position as usize;
        }
        if let Some(shuffle) = object.get("shuffle") {
            let Some(shuffle) = shuffle.as_bool() else {
                return Route::json(400, json!({"error": "invalid shuffle"}));
            };
            next.shuffle = shuffle;
        }
        if let Some(repeat) = object.get("repeat") {
            let Some(repeat) = repeat.as_str() else {
                return Route::json(400, json!({"error": "invalid repeat"}));
            };
            let repeat = repeat.trim().to_ascii_lowercase();
            if !matches!(repeat.as_str(), "off" | "all" | "one") {
                return Route::json(400, json!({"error": "invalid repeat"}));
            }
            next.repeat = repeat;
        }
        if next.queue.is_empty() {
            next.queue_pos = 0;
        } else if next.queue_pos >= next.queue.len() {
            next.queue_pos = next.queue.len() - 1;
        }
        *queue = next;
        let mut payload = queue_json(&queue);
        if let Some(object) = payload.as_object_mut() {
            object.insert("ok".to_string(), json!(true));
        }
        Route::json(200, payload)
    })
}

fn now_playing_for_track(track: &Track) -> NowPlaying {
    NowPlaying {
        track_id: track.id.clone(),
        title: track.display_title().to_string(),
        artist: track.display_artist().to_string(),
        album: track.display_album().to_string(),
        position_ms: 0,
        duration_ms: track.duration_ms,
        playing: true,
        source: "library".to_string(),
    }
}

fn set_now_playing_from_queue(library: &Library, queue: &PlaybackQueue, now: &mut NowPlaying) {
    let Some(id) = queue.queue.get(queue.queue_pos) else {
        return;
    };
    if let Some(track) = library.track_by_id(id) {
        *now = now_playing_for_track(track);
    } else {
        *now = NowPlaying {
            track_id: id.clone(),
            playing: true,
            source: "library".to_string(),
            ..NowPlaying::default()
        };
    }
}

fn handle_playback(body: &[u8], shared: &Arc<Mutex<SyncState>>) -> Route {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Route::json(400, json!({"error": "bad JSON"}));
    };
    let action = value
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if action.is_empty() {
        return Route::json(400, json!({"error": "missing action"}));
    }
    if !matches!(action.as_str(), "play" | "pause" | "next" | "prev") {
        return Route::json(
            400,
            json!({"error": format!("unknown playback action '{action}'")}),
        );
    }
    with_state(shared, |st| {
        let library = st.library.lock().unwrap();
        let mut queue = st.queue.lock().unwrap();
        let mut now = st.now_playing.lock().unwrap();
        match action.as_str() {
            "play" => {
                if let Some(id) = value
                    .get("track_id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.trim().is_empty())
                {
                    let Some(track) = library.track_by_id(id) else {
                        return Route::json(404, json!({"error": "track not found"}));
                    };
                    if let Some(position) = queue.queue.iter().position(|item| item == id) {
                        queue.queue_pos = position;
                    } else {
                        if queue.queue.len() >= MAX_QUEUE_ITEMS {
                            return Route::json(400, json!({"error": "queue too large"}));
                        }
                        queue.queue.push(id.to_string());
                        queue.queue_pos = queue.queue.len() - 1;
                    }
                    *now = now_playing_for_track(track);
                } else {
                    let current = queue.queue.get(queue.queue_pos).cloned();
                    if current.is_some() {
                        set_now_playing_from_queue(&library, &queue, &mut now);
                    } else if !now.track_id.is_empty() {
                        now.playing = true;
                    }
                }
            }
            "pause" => now.playing = false,
            "next" => {
                if queue.queue.is_empty() {
                    now.playing = false;
                } else {
                    if queue.queue_pos >= queue.queue.len() {
                        queue.queue_pos = queue.queue.len() - 1;
                    }
                    let advanced = if queue.queue_pos + 1 < queue.queue.len() {
                        queue.queue_pos += 1;
                        true
                    } else if queue.repeat == "all" || queue.shuffle {
                        queue.queue_pos = 0;
                        true
                    } else {
                        false
                    };
                    if advanced {
                        set_now_playing_from_queue(&library, &queue, &mut now);
                    } else {
                        now.playing = false;
                    }
                }
            }
            "prev" => {
                if queue.queue.is_empty() {
                    now.playing = false;
                } else {
                    if queue.queue_pos >= queue.queue.len() {
                        queue.queue_pos = queue.queue.len() - 1;
                    }
                    if queue.queue_pos > 0 {
                        queue.queue_pos -= 1;
                    } else if queue.repeat == "all" {
                        queue.queue_pos = queue.queue.len() - 1;
                    }
                    set_now_playing_from_queue(&library, &queue, &mut now);
                }
            }
            _ => {}
        }
        Route::json(
            200,
            json!({
                "ok": true,
                "action": action,
                "queue": queue.queue,
                "queue_pos": queue.queue_pos,
                "shuffle": queue.shuffle,
                "repeat": queue.repeat,
                "current": queue.queue.get(queue.queue_pos),
                "status": if now.playing { "playing" } else { "paused" },
                "playing": now.playing,
                "now_playing": *now,
            }),
        )
    })
}

fn handle_search(query: &str, shared: &Arc<Mutex<SyncState>>) -> Route {
    let q = query_value(query, "q")
        .or_else(|| query_value(query, "query"))
        .unwrap_or_default();
    let limit = query_value(query, "limit")
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAX_SEARCH_LIMIT);
    with_state(shared, |st| {
        let library = st.library.lock().unwrap();
        let mut total = 0usize;
        let mut tracks = Vec::new();
        for track in &library.tracks {
            if !track.matches(&q) {
                continue;
            }
            total += 1;
            if tracks.len() < limit {
                tracks.push(track);
            }
        }
        let count = tracks.len();
        let tracks_value = json!(tracks);
        Route::json(
            200,
            json!({
                "query": q,
                "limit": limit,
                "count": count,
                "total": total,
                "tracks": tracks_value,
                "results": tracks_value,
            }),
        )
    })
}

fn handle_playlist_tracks(id: &str, shared: &Arc<Mutex<SyncState>>) -> Route {
    let id = decode_component(id, false);
    if !safe_segment(&id) {
        return Route::json(404, json!({"error": "playlist not found"}));
    }
    with_state(shared, |st| {
        let library = st.library.lock().unwrap();
        let Some(playlist) = library.playlists.iter().find(|p| p.id == id) else {
            return Route::json(404, json!({"error": "playlist not found"}));
        };
        let track_ids = library.playlist_track_ids(playlist);
        let tracks: Vec<&Track> = track_ids
            .iter()
            .filter_map(|track_id| library.track_by_id(track_id))
            .collect();
        Route::json(
            200,
            json!({
                "id": playlist.id,
                "name": playlist.name,
                "track_ids": track_ids,
                "count": tracks.len(),
                "tracks": tracks,
            }),
        )
    })
}

fn playlists_dir() -> PathBuf {
    crate::paths::config_dir().join("playlists")
}

fn playlist_path(id: &str) -> Option<PathBuf> {
    if !safe_segment(id) {
        return None;
    }
    Some(playlists_dir().join(format!("{id}.sgpl")))
}

fn save_sgpl(playlist: &SgplPlaylist) -> Result<(), String> {
    let path = playlist_path(&playlist.id)
        .ok_or_else(|| format!("invalid playlist id: {}", playlist.id))?;
    playlist.save(path)
}

fn load_sgpl(id: &str) -> Option<SgplPlaylist> {
    SgplPlaylist::load(playlist_path(id)?).ok()
}

fn remove_sgpl(id: &str) {
    if let Some(path) = playlist_path(id) {
        let _ = std::fs::remove_file(path);
    }
}

fn enrich_entry(entry: &mut SgplEntry, track: &Track) {
    entry.rating = track.rating;
    entry.play_count = track.play_count;
    if entry.notes.is_none() && !track.comment.is_empty() {
        entry.notes = Some(track.comment.clone());
    }
    if entry.mood.is_none() && !track.genre.is_empty() {
        entry.mood = Some(track.genre.clone());
    }
    if entry.tags.is_empty() && !track.genre.is_empty() {
        entry.tags.push(track.genre.clone());
    }
    if track.year > 0 {
        entry
            .custom
            .entry("year".to_string())
            .or_insert_with(|| track.year.to_string());
    }
    if track.last_played > 0 {
        entry
            .custom
            .entry("last_played".to_string())
            .or_insert_with(|| track.last_played.to_string());
    }
    if !track.lyrics.is_empty() {
        entry
            .custom
            .entry("lyrics".to_string())
            .or_insert_with(|| track.lyrics.clone());
    }
}

fn playlist_to_sgpl(library: &Library, playlist: &Playlist) -> SgplPlaylist {
    let mut sgpl = load_sgpl(&playlist.id)
        .unwrap_or_else(|| SgplPlaylist::from_library_playlist(library, playlist));
    sgpl.format = SGPL_FORMAT.to_string();
    sgpl.version = SGPL_VERSION;
    sgpl.id = playlist.id.clone();
    sgpl.name = playlist.name.clone();
    if let Some(auto) = &playlist.auto {
        if sgpl.rules.is_none() {
            sgpl.rules = Some(RuleSet::from_auto_playlist(auto));
        }
    } else {
        sgpl.rules = None;
    }
    sgpl.entries = library
        .playlist_track_ids(playlist)
        .iter()
        .filter_map(|id| library.track_by_id(id))
        .map(|track| {
            let mut entry = SgplEntry::from_track(track);
            enrich_entry(&mut entry, track);
            entry
        })
        .collect();
    sgpl.metadata
        .insert("source".to_string(), "desktop".to_string());
    if sgpl.modified_ms == 0 {
        sgpl.modified_ms = now_ms();
    }
    if sgpl.created_ms == 0 {
        sgpl.created_ms = sgpl.modified_ms;
    }
    let _ = save_sgpl(&sgpl);
    sgpl
}

fn auto_from_rules(rules: &RuleSet) -> AutoPlaylist {
    fn collect(rule: &Rule, out: &mut Vec<(String, String, String)>) {
        match rule {
            Rule::And { rules } => {
                for r in rules {
                    collect(r, out);
                }
            }
            Rule::Condition { field, op, value } => {
                out.push((field.clone(), op.clone(), value.clone()))
            }
            Rule::Or { .. } | Rule::Not { .. } => {}
        }
    }
    let mut terms = Vec::new();
    if let Some(rule) = &rules.rule {
        collect(rule, &mut terms);
    }
    let mut auto = AutoPlaylist::default();
    for (field, op, value) in terms {
        let value = value.trim();
        let op = op.trim().to_ascii_lowercase();
        match field.to_ascii_lowercase().as_str() {
            "artist" if op == "contains" || op == ":" => auto.artist_contains = value.to_string(),
            "album" if op == "contains" || op == ":" => auto.album_contains = value.to_string(),
            "genre" if op == "contains" || op == ":" => auto.genre_contains = value.to_string(),
            "title" if op == "contains" || op == ":" => auto.title_contains = value.to_string(),
            "rating" if op == ">=" || op == ">" => {
                auto.min_rating = value.parse::<u8>().unwrap_or(0).min(5);
            }
            "year" if op == ">=" || op == ">" => {
                auto.year_from = value.parse::<u32>().unwrap_or(0);
            }
            "year" if op == "<=" || op == "<" => {
                auto.year_to = value.parse::<u32>().unwrap_or(0);
            }
            _ => {}
        }
    }
    auto
}

fn sgpl_to_library_playlist(sgpl: &SgplPlaylist, library: &Library) -> Playlist {
    let auto = sgpl.rules.as_ref().map(auto_from_rules);
    let track_ids = if auto.is_some() {
        Vec::new()
    } else {
        sgpl.track_ids()
            .into_iter()
            .filter(|id| library.track_by_id(id).is_some())
            .collect()
    };
    let name = if sgpl.name.trim().is_empty() {
        "Untitled".to_string()
    } else {
        sgpl.name.trim().to_string()
    };
    Playlist {
        id: sgpl.id.clone(),
        name,
        track_ids,
        auto,
    }
}

fn file_info(track: &Track) -> Value {
    let meta = std::fs::metadata(&track.path).ok();
    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(track.size_bytes);
    let mtime_ms = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let available = meta.is_some_and(|m| m.is_file());
    json!({
        "track_id": track.id,
        "size_bytes": size_bytes,
        "mtime_ms": mtime_ms,
        "available": available,
    })
}

fn sync_state_payload(shared: &Arc<Mutex<SyncState>>) -> Value {
    with_state(shared, |st| sync_state_payload_from_state(st))
}

fn content_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "m4a" | "mp4" | "aac" => "audio/mp4",
        "aiff" | "aif" => "audio/aiff",
        "wma" => "audio/x-ms-wma",
        _ => "application/octet-stream",
    }
}

fn parse_range(range: &str, total: u64) -> Result<Option<(u64, u64)>, u16> {
    let Some(spec) = range.strip_prefix("bytes=") else {
        return Err(400);
    };
    let spec = spec.trim();
    if spec.is_empty() || spec.contains(',') {
        return Err(400);
    }
    let Some((start_text, end_text)) = spec.split_once('-') else {
        return Err(400);
    };
    if start_text.is_empty() {
        let suffix = end_text.parse::<u64>().map_err(|_| 400u16)?;
        if suffix == 0 || total == 0 {
            return Err(416);
        }
        return Ok(Some((total - suffix.min(total), total - 1)));
    }
    let start = start_text.parse::<u64>().map_err(|_| 400u16)?;
    let end = if end_text.is_empty() {
        total.saturating_sub(1)
    } else {
        end_text
            .parse::<u64>()
            .map_err(|_| 400u16)?
            .min(total.saturating_sub(1))
    };
    if total == 0 || start > end || start >= total {
        return Err(416);
    }
    Ok(Some((start, end)))
}

fn handle_file_get(id: &str, range: Option<&str>, shared: &Arc<Mutex<SyncState>>) -> Route {
    if !safe_segment(id) {
        return Route::json(404, json!({"error": "track not found"}));
    }
    let path = with_state(shared, |st| {
        st.library
            .lock()
            .unwrap()
            .track_by_id(id)
            .map(|t| PathBuf::from(&t.path))
    });
    let Some(path) = path else {
        return Route::json(404, json!({"error": "track not found"}));
    };
    let Ok(meta) = std::fs::metadata(&path) else {
        return Route::json(404, json!({"error": "file not found"}));
    };
    if !meta.is_file() {
        return Route::json(404, json!({"error": "file not found"}));
    }
    let total = meta.len();
    let parsed = match range {
        Some(text) => match parse_range(text, total) {
            Ok(parsed) => parsed,
            Err(416) => {
                return Route::Json {
                    status: 416,
                    value: json!({"error": "range not satisfiable"}),
                    extra: vec![("Content-Range".to_string(), format!("bytes */{total}"))],
                };
            }
            Err(status) => return Route::json(status, json!({"error": "invalid range"})),
        },
        None => None,
    };
    let status = if parsed.is_some() { 206 } else { 200 };
    let content_type = content_type_for(&path);
    Route::File {
        status,
        path,
        content_type,
        range: parsed,
        total,
    }
}

struct UploadMetadata {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
    year: u32,
}

fn upload_metadata(headers: &[(String, String)]) -> UploadMetadata {
    let year = decoded_header(headers, "x-sg-year")
        .and_then(|s| {
            let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            digits.get(..4).and_then(|y| y.parse().ok())
        })
        .unwrap_or(0);
    UploadMetadata {
        title: decoded_header(headers, "x-sg-title"),
        artist: decoded_header(headers, "x-sg-artist"),
        album: decoded_header(headers, "x-sg-album"),
        genre: decoded_header(headers, "x-sg-genre"),
        year,
    }
}

fn fallback_track(id: &str, path: &Path, previous: Option<&Track>) -> Track {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(id)
        .to_string();
    Track {
        id: id.to_string(),
        path: path.to_string_lossy().into_owned(),
        title: stem,
        artist: String::new(),
        album_artist: String::new(),
        album: String::new(),
        genre: String::new(),
        year: 0,
        track: 0,
        disc: 1,
        duration_ms: 0,
        size_bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        rating: previous.map(|t| t.rating).unwrap_or(0),
        play_count: previous.map(|t| t.play_count).unwrap_or(0),
        last_played: previous.map(|t| t.last_played).unwrap_or(0),
        lyrics: previous.map(|t| t.lyrics.clone()).unwrap_or_default(),
        comment: previous.map(|t| t.comment.clone()).unwrap_or_default(),
        cover_path: previous.and_then(|t| t.cover_path.clone()),
    }
}

fn handle_upload(
    reader: &mut BufReader<TcpStream>,
    stream: &TcpStream,
    shared: &Arc<Mutex<SyncState>>,
    id: &str,
    content_length: usize,
    headers: &[(String, String)],
) {
    let _ = reader.get_ref().set_read_timeout(Some(STREAM_TIMEOUT));
    let _ = stream.set_write_timeout(Some(STREAM_TIMEOUT));
    if !safe_segment(id) {
        write_json(stream, 400, &json!({"error": "invalid track id"}));
        return;
    }
    let ext = header(headers, "x-sg-ext").unwrap_or("mp3");
    if ext.is_empty() || ext.len() > 8 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        write_json(stream, 400, &json!({"error": "invalid extension"}));
        return;
    }
    let ext = ext.to_ascii_lowercase();
    let dir = crate::paths::config_dir().join("synced");
    if std::fs::create_dir_all(&dir).is_err() {
        write_json(
            stream,
            500,
            &json!({"error": "cannot create synced directory"}),
        );
        return;
    }
    let path = dir.join(format!("{id}.{ext}"));
    let mut file = match File::create(&path) {
        Ok(f) => f,
        Err(_) => {
            write_json(stream, 500, &json!({"error": "cannot create audio file"}));
            return;
        }
    };
    let mut remaining = content_length as u64;
    let mut chunk = [0u8; STREAM_CHUNK_BYTES];
    while remaining > 0 {
        let want = remaining.min(chunk.len() as u64) as usize;
        match reader.read(&mut chunk[..want]) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&chunk[..n]).is_err() {
                    write_json(stream, 500, &json!({"error": "cannot write audio file"}));
                    return;
                }
                remaining -= n as u64;
            }
            Err(_) => {
                write_json(stream, 400, &json!({"error": "incomplete upload"}));
                return;
            }
        }
    }
    if remaining > 0 {
        write_json(stream, 400, &json!({"error": "incomplete upload"}));
        return;
    }
    if file.flush().is_err() {
        write_json(stream, 500, &json!({"error": "cannot flush audio file"}));
        return;
    }
    drop(file);

    let meta = upload_metadata(headers);
    let track = with_state(shared, |st| {
        let mut lib = st.library.lock().unwrap();
        let previous = lib.track_by_id(id).cloned();
        let mut track = crate::library::read_track(&path, previous.as_ref())
            .unwrap_or_else(|_| fallback_track(id, &path, previous.as_ref()));
        track.id = id.to_string();
        track.path = path.to_string_lossy().into_owned();
        if let Some(title) = meta.title.filter(|s| !s.trim().is_empty()) {
            track.title = title.trim().to_string();
        }
        if let Some(artist) = meta.artist.filter(|s| !s.trim().is_empty()) {
            track.artist = artist.trim().to_string();
        }
        if let Some(album) = meta.album.filter(|s| !s.trim().is_empty()) {
            track.album = album.trim().to_string();
        }
        if let Some(genre) = meta.genre.filter(|s| !s.trim().is_empty()) {
            track.genre = genre.trim().to_string();
        }
        if meta.year > 0 {
            track.year = meta.year;
        }
        track.size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if let Some(existing) = lib.track_by_id_mut(id) {
            *existing = track.clone();
        } else {
            lib.tracks.push(track.clone());
        }
        let _ = lib.save(&Library::path());
        st.library_revision = st.library_revision.saturating_add(1);
        track
    });
    write_json(stream, 200, &json!({"ok": true, "track": track}));
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct RatingDelta {
    track_id: String,
    rating: u8,
    modified_ms: u64,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct PlayCountDelta {
    track_id: String,
    delta: u32,
    modified_ms: u64,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct DeltaRequest {
    device_id: String,
    base_library_revision: u64,
    base_playlist_revision: u64,
    modified_ms: u64,
    ratings: Vec<RatingDelta>,
    play_counts: Vec<PlayCountDelta>,
    playlists_upsert: Vec<Value>,
    playlists_delete: Vec<String>,
    stations_upsert: Vec<Value>,
}

impl DeltaRequest {
    fn timestamp(&self) -> u64 {
        if self.modified_ms > 0 {
            self.modified_ms
        } else {
            now_ms()
        }
    }
}

fn station_from_value(v: &Value) -> Option<Station> {
    let name = v.get("name")?.as_str()?.trim();
    let url = v.get("url")?.as_str()?.trim();
    if name.is_empty() || !url.starts_with("http") {
        return None;
    }
    let mut s = Station::new(
        name,
        url,
        v.get("genre").and_then(Value::as_str).unwrap_or(""),
        v.get("country").and_then(Value::as_str).unwrap_or(""),
    );
    if let Some(id) = v.get("id").and_then(Value::as_str)
        && !id.trim().is_empty()
    {
        s.id = id.trim().to_string();
    }
    s.bitrate = v.get("bitrate").and_then(Value::as_u64).unwrap_or(0) as u32;
    s.codec = v
        .get("codec")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    s.homepage = v
        .get("homepage")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    s.favicon = v
        .get("favicon")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(s)
}

fn sgpl_from_value(v: &Value) -> Option<SgplPlaylist> {
    let obj = v.as_object()?;
    let mut normalized = obj.clone();
    normalized
        .entry("format".to_string())
        .or_insert_with(|| json!(SGPL_FORMAT));
    normalized
        .entry("version".to_string())
        .or_insert_with(|| json!(SGPL_VERSION));
    let playlist: SgplPlaylist = serde_json::from_value(Value::Object(normalized)).ok()?;
    if playlist.validate().is_err() || !safe_segment(&playlist.id) {
        return None;
    }
    Some(playlist)
}

fn push_log(logs: &mut Vec<String>, entry: String) {
    logs.push(entry.chars().take(300).collect());
}

fn handle_delta(body: &[u8], shared: &Arc<Mutex<SyncState>>) -> Route {
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        return Route::json(400, json!({"error": "bad JSON"}));
    };
    let Ok(delta) = serde_json::from_value::<DeltaRequest>(v) else {
        return Route::json(400, json!({"error": "bad delta"}));
    };
    let mut upserts = Vec::with_capacity(delta.playlists_upsert.len());
    for item in &delta.playlists_upsert {
        let Some(sgpl) = sgpl_from_value(item) else {
            return Route::json(400, json!({"error": "invalid playlist upsert"}));
        };
        upserts.push(sgpl);
    }
    let mut stations = Vec::with_capacity(delta.stations_upsert.len());
    for item in &delta.stations_upsert {
        let Some(station) = station_from_value(item) else {
            return Route::json(400, json!({"error": "invalid station"}));
        };
        stations.push(station);
    }
    for id in &delta.playlists_delete {
        if !safe_segment(id) {
            return Route::json(400, json!({"error": "invalid playlist delete"}));
        }
    }

    let device_id: String = delta.device_id.chars().take(64).collect();
    let default_ts = delta.timestamp();
    let mut conflicts = 0usize;
    let mut applied = 0usize;
    let mut logs = Vec::new();

    with_state(shared, |st| {
        {
            let mut lib = st.library.lock().unwrap();

            for rating in &delta.ratings {
                let key = format!("rating:{}", rating.track_id);
                let stored = st.metadata_timestamps.get(&key).copied().unwrap_or(0);
                if stored > rating.modified_ms {
                    conflicts += 1;
                    push_log(
                        &mut logs,
                        format!(
                            "{device_id}: conflict rating {} ({} < {stored})",
                            rating.track_id, rating.modified_ms
                        ),
                    );
                    continue;
                }
                if let Some(track) = lib.track_by_id_mut(&rating.track_id) {
                    track.rating = rating.rating.min(5);
                    st.metadata_timestamps.insert(key, rating.modified_ms);
                    applied += 1;
                    push_log(
                        &mut logs,
                        format!(
                            "{device_id}: rating {} -> {}",
                            rating.track_id, track.rating
                        ),
                    );
                }
            }

            for play in &delta.play_counts {
                let key = format!("play_count:{}", play.track_id);
                let stored = st.metadata_timestamps.get(&key).copied().unwrap_or(0);
                if stored > play.modified_ms {
                    conflicts += 1;
                    push_log(
                        &mut logs,
                        format!(
                            "{device_id}: conflict play_count {} ({} < {stored})",
                            play.track_id, play.modified_ms
                        ),
                    );
                    continue;
                }
                if let Some(track) = lib.track_by_id_mut(&play.track_id) {
                    track.play_count = track.play_count.saturating_add(play.delta);
                    track.last_played = crate::library::now_secs();
                    st.metadata_timestamps.insert(key, play.modified_ms);
                    applied += 1;
                    push_log(
                        &mut logs,
                        format!(
                            "{device_id}: play_count {} -> {}",
                            play.track_id, track.play_count
                        ),
                    );
                }
            }

            for sgpl in &upserts {
                let key = format!("playlist:{}", sgpl.id);
                let incoming = if sgpl.modified_ms > 0 {
                    sgpl.modified_ms
                } else {
                    default_ts
                };
                let stored = st.metadata_timestamps.get(&key).copied().unwrap_or(0);
                if stored > incoming {
                    conflicts += 1;
                    push_log(
                        &mut logs,
                        format!("{device_id}: conflict playlist {}", sgpl.id),
                    );
                    continue;
                }
                let playlist = sgpl_to_library_playlist(sgpl, &lib);
                if let Some(existing) = lib.playlists.iter_mut().find(|p| p.id == playlist.id) {
                    *existing = playlist.clone();
                } else {
                    lib.playlists.push(playlist.clone());
                }
                let _ = save_sgpl(sgpl);
                st.metadata_timestamps.insert(key, incoming);
                applied += 1;
                push_log(
                    &mut logs,
                    format!("{device_id}: upsert playlist {}", sgpl.id),
                );
            }

            for id in &delta.playlists_delete {
                let key = format!("playlist:{id}");
                let stored = st.metadata_timestamps.get(&key).copied().unwrap_or(0);
                if stored > default_ts {
                    conflicts += 1;
                    push_log(
                        &mut logs,
                        format!("{device_id}: conflict delete playlist {id}"),
                    );
                    continue;
                }
                if lib.playlists.iter().any(|p| p.id == *id) {
                    lib.delete_playlist(id);
                    remove_sgpl(id);
                    st.metadata_timestamps.remove(&key);
                    applied += 1;
                    push_log(&mut logs, format!("{device_id}: delete playlist {id}"));
                }
            }

            let _ = lib.save(&Library::path());
            for playlist in &lib.playlists {
                let _ = save_sgpl(&playlist_to_sgpl(&lib, playlist));
            }
        }

        {
            let mut radio = st.radio.lock().unwrap();
            for station in &stations {
                let key = format!("station:{}", station.id);
                let stored = st.metadata_timestamps.get(&key).copied().unwrap_or(0);
                if stored > default_ts {
                    conflicts += 1;
                    push_log(
                        &mut logs,
                        format!("{device_id}: conflict station {}", station.id),
                    );
                    continue;
                }
                if let Some(existing) = radio.stations.iter_mut().find(|s| s.id == station.id) {
                    *existing = station.clone();
                } else {
                    radio.add(station.clone());
                }
                st.metadata_timestamps.insert(key, default_ts);
                applied += 1;
                push_log(
                    &mut logs,
                    format!("{device_id}: upsert station {}", station.id),
                );
            }
            let _ = radio.save(&RadioLibrary::path());
        }

        st.library_revision = st.library_revision.saturating_add(1);
        st.playlist_revision = st.playlist_revision.saturating_add(1);
        push_log(
            &mut logs,
            format!(
                "{device_id}: base {}/{} applied {applied} conflicts {conflicts}",
                delta.base_library_revision, delta.base_playlist_revision
            ),
        );
        st.device_log.extend(logs);
        if st.device_log.len() > MAX_DEVICE_LOG {
            let excess = st.device_log.len() - MAX_DEVICE_LOG;
            st.device_log.drain(..excess);
        }
        let payload = sync_state_payload_from_state(st);
        Route::json(
            200,
            json!({
                "ok": true,
                "library_revision": st.library_revision,
                "playlist_revision": st.playlist_revision,
                "conflicts": conflicts,
                "state": payload,
            }),
        )
    })
}

fn sync_state_payload_from_state(st: &SyncState) -> Value {
    let lib = st.library.lock().unwrap();
    let radio = st.radio.lock().unwrap();
    let playlists: Vec<SgplPlaylist> = lib
        .playlists
        .iter()
        .map(|p| playlist_to_sgpl(&lib, p))
        .collect();
    let files: Vec<Value> = lib.tracks.iter().map(file_info).collect();
    json!({
        "api_version": SYNC_STATE_API_VERSION,
        "server_time_ms": now_ms(),
        "library_revision": st.library_revision,
        "playlist_revision": st.playlist_revision,
        "tracks": lib.tracks,
        "playlists": playlists,
        "radio": radio.stations,
        "skins": skin_entries(),
        "files": files,
    })
}
