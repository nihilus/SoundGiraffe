mod common;

use common::Sandbox;
use soundgiraffe::id3::{self, CoverArt};

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7F) as u8,
        ((n >> 14) & 0x7F) as u8,
        ((n >> 7) & 0x7F) as u8,
        (n & 0x7F) as u8,
    ]
}

fn frame(id: &str, payload: &[u8]) -> Vec<u8> {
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
    frame(id, &payload)
}

fn tag24(flags: u8, frames: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = frames.iter().flatten().copied().collect();
    let mut out = vec![b'I', b'D', b'3', 4, 0, flags];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out
}

fn v1_field(out: &mut Vec<u8>, text: &str, len: usize) {
    let n = text.len().min(len);
    out.extend_from_slice(&text.as_bytes()[..n]);
    out.resize(out.len() + len - n, 0);
}

fn tag_v1(title: &str, artist: &str, album: &str, year: &str, comment: &str, genre: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(b"TAG");
    v1_field(&mut out, title, 30);
    v1_field(&mut out, artist, 30);
    v1_field(&mut out, album, 30);
    v1_field(&mut out, year, 4);
    v1_field(&mut out, comment, 30);
    out.push(genre);
    assert_eq!(out.len(), 128);
    out
}

#[test]
fn parse_id3v2_all_frames() {
    let png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
    let mut apic = vec![0];
    apic.extend_from_slice(b"image/png\0");
    apic.extend_from_slice(&[3, 0]);
    apic.extend_from_slice(&png);

    let mut popm = b"user@example.com\0".to_vec();
    popm.push(196); // (196 * 5 + 128) / 255 == 4

    let mut frames = vec![
        text_frame("TIT2", "Sunset Drive"),
        text_frame("TPE1", "The Waves"),
        text_frame("TPE2", "Various Artists"),
        text_frame("TALB", "Horizon"),
        text_frame("TCON", "(17)Eurodance"),
        text_frame("TDRC", "2004-05-01"),
        text_frame("TRCK", "7/12"),
        text_frame("TPOS", "2/2"),
        frame("COMM", b"\x03engHello there"),
        frame("USLT", b"\x00eng[00:01.00]Line one\nLine two"),
        frame("POPM", &popm),
        frame("APIC", &apic),
        frame("TXXX", b"\x00CustomKey\0CustomValue"),
    ];

    let tag = id3::parse_id3v2(&tag24(0, &frames)).unwrap();
    assert_eq!(tag.version, (4, 0));
    assert_eq!(tag.title.as_deref(), Some("Sunset Drive"));
    assert_eq!(tag.artist.as_deref(), Some("The Waves"));
    assert_eq!(tag.album_artist.as_deref(), Some("Various Artists"));
    assert_eq!(tag.album.as_deref(), Some("Horizon"));
    assert_eq!(tag.genre.as_deref(), Some("Rock Eurodance"));
    assert_eq!(tag.year, Some(2004));
    assert_eq!(tag.track, Some(7));
    assert_eq!(tag.disc, Some(2));
    assert_eq!(tag.comment.as_deref(), Some("Hello there"));
    assert_eq!(tag.lyrics.as_deref(), Some("[00:01.00]Line one\nLine two"));
    assert_eq!(tag.rating, Some(4));
    assert_eq!(
        tag.cover,
        Some(CoverArt {
            mime_type: "image/png".into(),
            data: png,
        })
    );
    assert_eq!(
        tag.frames.get("CustomKey").map(String::as_str),
        Some("CustomValue")
    );

    // UTF-16 with BOM
    let mut utf16 = vec![1, 0xFF, 0xFE];
    for unit in "Café".encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    frames.push(frame("TIT2", &utf16));
    let utf_tag = id3::parse_id3v2(&tag24(0, &frames)).unwrap();
    assert_eq!(utf_tag.title.as_deref(), Some("Café"));
}

#[test]
fn parse_id3v2_unsync_and_extended_header() {
    let unsync_frame = frame("TIT2", b"\x00Hi\xFF\x00there");
    let data = tag24(0x02, &[unsync_frame]);
    let tag = id3::parse_id3v2(&data).unwrap();
    assert_eq!(tag.title.as_deref(), Some("Hi\u{FF}there"));

    let ext = syncsafe(10); // size field (4) + 6 bytes of extended header
    let mut body = Vec::new();
    body.extend_from_slice(&ext);
    body.resize(10, 0);
    body.extend_from_slice(&text_frame("TIT2", "After Ext"));
    let mut data = vec![b'I', b'D', b'3', 4, 0, 0x40];
    data.extend_from_slice(&syncsafe(body.len()));
    data.extend_from_slice(&body);
    assert_eq!(
        id3::parse_id3v2(&data).unwrap().title.as_deref(),
        Some("After Ext")
    );
}

#[test]
fn parse_id3v2_rejects_malformed_data() {
    assert!(id3::parse_id3v2(b"ID3").is_err());
    assert!(id3::parse_id3v2(b"MP3\x04\x00\x00\x00\x00\x00\x00").is_err());
    assert!(id3::parse_id3v2(b"ID3\x04\x00\x00\x80\x00\x00\x00").is_err());
    assert!(id3::parse_id3v2(b"ID3\xFF\x00\x00\x00\x00\x00\x00").is_err());
    assert!(id3::parse_id3v2(b"ID3\x04\x00\x00\x00\x00\x00\x7F").is_err());
}

#[test]
fn parse_id3v1_and_read_file() {
    let v1 = tag_v1("Old Song", "Vinyl Band", "First LP", "1988", "Note", 17);
    let tag = id3::parse_id3v1(&v1).unwrap();
    assert_eq!(tag.version, (1, 0));
    assert_eq!(tag.title.as_deref(), Some("Old Song"));
    assert_eq!(tag.artist.as_deref(), Some("Vinyl Band"));
    assert_eq!(tag.album.as_deref(), Some("First LP"));
    assert_eq!(tag.year, Some(1988));
    assert_eq!(tag.comment.as_deref(), Some("Note"));
    assert_eq!(tag.genre.as_deref(), Some("Rock"));
    assert!(id3::parse_id3v1(&v1[..127]).is_err());
    assert!(id3::parse_id3v1(&[0u8; 128]).is_err());

    let sb = Sandbox::new("id3");
    let v2_path = sb.path("v2.mp3");
    std::fs::write(&v2_path, tag24(0, &[text_frame("TIT2", "V2 Title")])).unwrap();
    assert_eq!(
        id3::read_file(&v2_path).unwrap().title.as_deref(),
        Some("V2 Title")
    );

    let v1_path = sb.path("v1.mp3");
    let mut audio_plus_v1 = vec![0xFF, 0xFB, 0x90, 0x00];
    audio_plus_v1.extend_from_slice(&v1);
    std::fs::write(&v1_path, &audio_plus_v1).unwrap();
    assert_eq!(
        id3::read_file(&v1_path).unwrap().title.as_deref(),
        Some("Old Song")
    );

    let bare = sb.path("bare.mp3");
    std::fs::write(&bare, b"no tags here").unwrap();
    assert!(id3::read_file(&bare).is_err());
}
