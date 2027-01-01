use soundgiraffe::library::track_id;
use soundgiraffe::radio::{probe_stream_metadata, resolve_playlist_url, station_from_json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(5);
const IO_TIMEOUT: Duration = Duration::from_secs(2);

struct MockServer {
    addr: String,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockServer {
    fn start<F>(max_requests: usize, handler: F) -> Self
    where
        F: Fn(&str) -> String + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
        listener.set_nonblocking(true).expect("set nonblocking");
        let addr = listener.local_addr().expect("listener address").to_string();
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&shutdown);
        let thread = thread::spawn(move || {
            let mut handled = 0;
            while handled < max_requests && !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                        let request = read_request_head(&mut stream);
                        let response = handler(&request);
                        let _ = stream.write_all(response.as_bytes());
                        let _ = stream.flush();
                        handled += 1;
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(POLL_INTERVAL);
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            shutdown,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn read_request_head(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn request_path(request: &str) -> &str {
    request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
}

fn http_response(headers: &[(&str, &str)], body: &str) -> String {
    let mut out = String::from("HTTP/1.1 200 OK\r\n");
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("Connection: close\r\n");
    out.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    out
}

#[test]
fn probe_stream_metadata_reads_icy_headers() {
    let server = MockServer::start(1, |request| {
        assert_eq!(request_path(request), "/stream");
        http_response(
            &[
                ("icy-name", "Local Test Radio"),
                ("icy-genre", "Jazz & Blues"),
                ("icy-br", "192"),
                ("Content-Type", "audio/mpeg"),
            ],
            "audio payload",
        )
    });

    let metadata = probe_stream_metadata(&server.url("/stream")).expect("probe local stream");
    assert_eq!(
        metadata,
        vec![
            ("content-type".to_string(), "audio/mpeg".to_string()),
            ("icy-br".to_string(), "192".to_string()),
            ("icy-genre".to_string(), "Jazz & Blues".to_string()),
            ("icy-name".to_string(), "Local Test Radio".to_string()),
        ]
    );
}

#[test]
fn probe_stream_metadata_retries_with_icy_metadata_header() {
    let server = MockServer::start(2, |request| {
        if request.to_ascii_lowercase().contains("icy-metadata: 1") {
            http_response(
                &[
                    ("icy-name", "Meta Radio"),
                    ("icy-genre", "Ambient"),
                    ("icy-br", "128"),
                ],
                "audio payload",
            )
        } else {
            http_response(&[("Server", "mock-radio")], "")
        }
    });

    let metadata = probe_stream_metadata(&server.url("/icy-only")).expect("probe icy-only stream");
    assert_eq!(
        metadata,
        vec![
            ("icy-br".to_string(), "128".to_string()),
            ("icy-genre".to_string(), "Ambient".to_string()),
            ("icy-name".to_string(), "Meta Radio".to_string()),
        ]
    );
}

#[test]
fn resolve_playlist_url_fetches_local_pls() {
    let server = MockServer::start(3, |request| match request_path(request) {
        "/relative.pls" => http_response(
            &[("Content-Type", "audio/x-scpls")],
            "[playlist]\nNumberOfEntries=1\nFile1=live/stream.mp3\nTitle1=Local Stream\nLength1=-1\n",
        ),
        "/absolute.pls" => http_response(
            &[("Content-Type", "audio/x-scpls")],
            &format!(
                "[playlist]\nFile1=http://{}/direct.mp3\n",
                request_host(request)
            ),
        ),
        "/empty.pls" => http_response(
            &[("Content-Type", "audio/x-scpls")],
            "[playlist]\nNumberOfEntries=0\n",
        ),
        other => panic!("unexpected request path: {other}"),
    });

    assert_eq!(
        resolve_playlist_url(&server.url("/relative.pls")).expect("resolve relative PLS"),
        server.url("/live/stream.mp3")
    );
    assert_eq!(
        resolve_playlist_url(&server.url("/absolute.pls")).expect("resolve absolute PLS"),
        server.url("/direct.mp3")
    );
    assert_eq!(
        resolve_playlist_url(&server.url("/empty.pls")),
        Err("PLS playlist contains no File1 entry".to_string())
    );
    assert_eq!(
        resolve_playlist_url(&server.url("/live.mp3")).expect("non-PLS URL unchanged"),
        server.url("/live.mp3")
    );
}

fn request_host(request: &str) -> String {
    request
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.eq_ignore_ascii_case("host")).then_some(value.trim().to_string())
        })
        .unwrap_or_else(|| "127.0.0.1:0".to_string())
}

#[test]
fn station_from_json_prefers_resolved_url_and_keeps_metadata() {
    let value = serde_json::json!({
        "name": "Loopback FM",
        "url": "http://fallback.invalid/stream",
        "url_resolved": "http://127.0.0.1:8000/stream",
        "tags": "Jazz,Blues",
        "country": "SE",
        "bitrate": 192,
        "codec": "MP3",
        "homepage": "http://127.0.0.1:8000",
        "favicon": "http://127.0.0.1:8000/favicon.png"
    });
    let station = station_from_json(&value);
    assert_eq!(station.name, "Loopback FM");
    assert_eq!(station.url, "http://127.0.0.1:8000/stream");
    assert_eq!(station.id, track_id("http://127.0.0.1:8000/stream"));
    assert_eq!(station.genre, "Jazz,Blues");
    assert_eq!(station.country, "SE");
    assert_eq!(station.bitrate, 192);
    assert_eq!(station.codec, "MP3");
    assert_eq!(station.homepage, "http://127.0.0.1:8000");
    assert_eq!(station.favicon, "http://127.0.0.1:8000/favicon.png");

    let fallback = station_from_json(&serde_json::json!({
        "name": "Fallback FM",
        "url": "http://fallback.invalid/stream",
        "url_resolved": "",
        "tags": "Ambient",
        "country": "NO",
        "bitrate": 128
    }));
    assert_eq!(fallback.url, "http://fallback.invalid/stream");
    assert_eq!(fallback.id, track_id("http://fallback.invalid/stream"));
    assert_eq!(fallback.genre, "Ambient");
    assert_eq!(fallback.country, "NO");
    assert_eq!(fallback.bitrate, 128);
    assert!(fallback.codec.is_empty());
}
