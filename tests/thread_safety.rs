mod common;

use common::Sandbox;
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate};
use serde_json::Value;
use soundgiraffe::audio::AudioEngine;
use soundgiraffe::dsp::{Analyser, MixerConfig, MixerSource};
use soundgiraffe::library::Library;
use soundgiraffe::plugins::PluginHost;
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::sync::{NowPlaying, SyncServer, SyncState};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::Duration;

const TOKEN: &str = "thread-safety-token";
const PING_THREADS: usize = 4;
const SAMPLES_PER_THREAD: usize = 4096;
const MAX_RESPONSE_BYTES: u64 = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

fn assert_send<T: Send>() {}
fn assert_sync<T: Sync>() {}

#[test]
fn shared_types_have_expected_thread_bounds() {
    assert_send::<SyncState>();
    assert_sync::<SyncState>();
    assert_send::<NowPlaying>();
    assert_sync::<NowPlaying>();
    assert_send::<Analyser>();
    assert_sync::<Analyser>();
    assert_send::<PluginHost>();
    assert_send::<AudioEngine>();
    assert_send::<Arc<Mutex<Library>>>();
    assert_sync::<Arc<Mutex<Library>>>();
}

fn start_loopback_server(state: SyncState) -> (SyncServer, String) {
    for _ in 0..10 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = listener.local_addr().expect("ephemeral address").port();
        drop(listener);
        if let Ok(server) = SyncServer::start("127.0.0.1", port, state.clone()) {
            let addr = server.addr().to_string();
            return (server, addr);
        }
    }
    panic!("could not bind a loopback sync server");
}

fn ping(addr: &str, token: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).expect("connect to loopback sync server");
    stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    let request = format!(
        "GET /api/v1/ping HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .expect("send ping request");

    let mut raw = Vec::new();
    (&mut stream)
        .take(MAX_RESPONSE_BYTES)
        .read_to_end(&mut raw)
        .expect("read ping response");
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response headers");
    let head = std::str::from_utf8(&raw[..head_end]).expect("UTF-8 response headers");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .expect("HTTP status code");
    let body = serde_json::from_slice(&raw[head_end + 4..]).expect("JSON response body");
    (status, body)
}

#[test]
fn sync_server_handles_concurrent_authenticated_pings() {
    let _sb = Sandbox::new("thread-safety-sync");
    let state = SyncState {
        library: Arc::new(Mutex::new(Library::default())),
        radio: Arc::new(Mutex::new(RadioLibrary::with_defaults())),
        now_playing: Arc::new(Mutex::new(NowPlaying::default())),
        token: TOKEN.into(),
        ..SyncState::default()
    };
    let (mut server, addr) = start_loopback_server(state);
    let barrier = Arc::new(Barrier::new(PING_THREADS));
    let mut handles = Vec::new();
    for _ in 0..PING_THREADS {
        let addr = addr.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let (status, body) = ping(&addr, TOKEN);
            assert_eq!(status, 200);
            assert_eq!(body["ok"], true);
            assert_eq!(body["api_version"], 1);
        }));
    }
    for handle in handles {
        handle.join().expect("ping thread panicked");
    }

    server.stop();
    let socket_addr: SocketAddr = addr.parse().expect("server address");
    assert!(
        TcpStream::connect_timeout(&socket_addr, IO_TIMEOUT).is_err(),
        "loopback listener closed after stop"
    );
}

#[test]
fn analyser_shared_between_threads_stays_finite() {
    let analyser = Analyser::new();
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let analyser = analyser.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            let samples = vec![0.5f32; SAMPLES_PER_THREAD];
            let source = SamplesBuffer::new(
                ChannelCount::new(1).unwrap(),
                SampleRate::new(44_100).unwrap(),
                samples,
            );
            let mixer = MixerSource::new(source, &MixerConfig::default(), analyser);
            barrier.wait();
            let output: Vec<f32> = mixer.collect();
            assert_eq!(output.len(), SAMPLES_PER_THREAD);
        }));
    }
    for handle in handles {
        handle.join().expect("analyser producer thread panicked");
    }

    assert!(analyser.bands().iter().all(|b| b.is_finite()));
    assert!(analyser.waveform().iter().all(|s| s.is_finite()));
    assert!(analyser.peak_level().is_finite());
}
