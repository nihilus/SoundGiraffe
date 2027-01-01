use soundgiraffe::audio::{IcyMetadataReader, parse_stream_title};
use std::io::{self, Cursor, Read};
use std::sync::{Arc, Mutex};

fn icy_block(metadata: &str) -> Vec<u8> {
    let bytes = metadata.as_bytes();
    if bytes.is_empty() {
        return vec![0];
    }
    let blocks = bytes.len().div_ceil(16);
    let mut out = vec![blocks as u8];
    out.extend_from_slice(bytes);
    out.resize(1 + blocks * 16, 0);
    out
}

fn audio_chunk(start: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|offset| start.wrapping_add(offset as u8))
        .collect()
}

struct PartialReader {
    inner: Cursor<Vec<u8>>,
    max_read: usize,
}

impl PartialReader {
    fn new(data: Vec<u8>, max_read: usize) -> Self {
        Self {
            inner: Cursor::new(data),
            max_read,
        }
    }
}

impl Read for PartialReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let limit = buf.len().min(self.max_read);
        self.inner.read(&mut buf[..limit])
    }
}

#[test]
fn parse_stream_title_extracts_title() {
    assert_eq!(
        parse_stream_title(b"StreamTitle='Artist - Song';StreamUrl='https://example.test/';"),
        Some("Artist - Song".to_string())
    );
    assert_eq!(
        parse_stream_title(b"StreamTitle='Only Title';"),
        Some("Only Title".to_string())
    );
    assert_eq!(
        parse_stream_title(b"StreamUrl='https://example.test/';StreamTitle='Track';"),
        Some("Track".to_string())
    );
    assert_eq!(
        parse_stream_title(b"StreamTitle='Don't Stop';"),
        Some("Don't Stop".to_string())
    );
}

#[test]
fn parse_stream_title_handles_empty_missing_and_nul_padding() {
    assert_eq!(parse_stream_title(b""), None);
    assert_eq!(parse_stream_title(b"StreamTitle='';"), None);
    assert_eq!(
        parse_stream_title(b"StreamUrl='https://example.test/';"),
        None
    );
    assert_eq!(
        parse_stream_title(b"StreamTitle='Padded';\0\0\0\0\0\0"),
        Some("Padded".to_string())
    );
    assert_eq!(parse_stream_title(b"\0\0\0\0"), None);
}

#[test]
fn parse_stream_title_supports_utf8_and_latin1() {
    assert_eq!(
        parse_stream_title("StreamTitle='Björk - Jóga';".as_bytes()),
        Some("Björk - Jóga".to_string())
    );
    assert_eq!(
        parse_stream_title(b"StreamTitle='Caf\xe9';"),
        Some("Café".to_string())
    );
}

#[test]
fn icy_reader_strips_metadata_with_partial_reads() {
    let metaint = 8;
    let audio_1 = audio_chunk(0, metaint);
    let audio_2 = audio_chunk(32, metaint);
    let audio_3 = audio_chunk(64, 5);
    let mut audio = audio_1.clone();
    audio.extend_from_slice(&audio_2);
    audio.extend_from_slice(&audio_3);

    let mut stream = Vec::new();
    stream.extend_from_slice(&audio_1);
    stream.extend_from_slice(&icy_block(
        "StreamTitle='First Song';StreamUrl='https://one.test/';",
    ));
    stream.extend_from_slice(&audio_2);
    stream.extend_from_slice(&icy_block("StreamTitle='Second Song';"));
    stream.extend_from_slice(&audio_3);

    let sink = Arc::new(Mutex::new(None));
    let mut reader =
        IcyMetadataReader::new(PartialReader::new(stream, 3), metaint, Arc::clone(&sink));
    let mut decoded = Vec::new();
    reader.read_to_end(&mut decoded).unwrap();

    assert_eq!(decoded, audio);
    assert_eq!(sink.lock().unwrap().as_deref(), Some("Second Song"));
}

#[test]
fn icy_reader_updates_sink_as_blocks_are_consumed() {
    let metaint = 8;
    let audio_1 = audio_chunk(10, metaint);
    let audio_2 = audio_chunk(50, metaint);
    let audio_3 = audio_chunk(90, 4);

    let mut stream = Vec::new();
    stream.extend_from_slice(&audio_1);
    stream.extend_from_slice(&icy_block("StreamTitle='Alpha';"));
    stream.extend_from_slice(&audio_2);
    stream.extend_from_slice(&icy_block("StreamTitle='Beta';"));
    stream.extend_from_slice(&audio_3);

    let sink = Arc::new(Mutex::new(None));
    let mut reader =
        IcyMetadataReader::new(PartialReader::new(stream, 2), metaint, Arc::clone(&sink));

    let mut out = Vec::new();
    let mut first = vec![0u8; metaint];
    reader.read_exact(&mut first).unwrap();
    out.extend_from_slice(&first);
    assert_eq!(sink.lock().unwrap().as_deref(), Some("Alpha"));

    let mut second = vec![0u8; metaint];
    reader.read_exact(&mut second).unwrap();
    out.extend_from_slice(&second);
    assert_eq!(sink.lock().unwrap().as_deref(), Some("Beta"));

    let mut rest = Vec::new();
    reader.read_to_end(&mut rest).unwrap();
    out.extend_from_slice(&rest);

    let mut expected = audio_1;
    expected.extend_from_slice(&audio_2);
    expected.extend_from_slice(&audio_3);
    assert_eq!(out, expected);
}

#[test]
fn icy_reader_handles_empty_metadata_and_eof() {
    let metaint = 4;
    let audio_1 = audio_chunk(1, metaint);
    let audio_2 = audio_chunk(21, 2);
    let mut stream = Vec::new();
    stream.extend_from_slice(&audio_1);
    stream.push(0);
    stream.extend_from_slice(&audio_2);

    let sink = Arc::new(Mutex::new(None));
    let mut reader = IcyMetadataReader::new(Cursor::new(stream), metaint, Arc::clone(&sink));
    let mut out = Vec::new();
    reader.read_to_end(&mut out).unwrap();

    let mut expected = audio_1;
    expected.extend_from_slice(&audio_2);
    assert_eq!(out, expected);
    assert_eq!(*sink.lock().unwrap(), None);
}
