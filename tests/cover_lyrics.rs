mod common;

use common::Sandbox;
use soundgiraffe::library;
use soundgiraffe::paths;
use soundgiraffe::web;
use std::time::{Duration, SystemTime};

#[test]
fn parse_lrc_timestamps_and_active_line() {
    let lrc = concat!(
        "\u{FEFF}[ar:Test Artist]\n",
        "[00:01.20]First line\n",
        "[00:03][00:05.5]Second line\n",
        "[01:02.345]Third line\n",
        "Plain line\n",
    );
    let lines = web::parse_lrc(lrc);
    assert_eq!(
        lines,
        vec![
            (1200, "First line".to_string()),
            (3000, "Second line".to_string()),
            (5500, "Second line".to_string()),
            (62_345, "Third line".to_string()),
        ]
    );

    assert_eq!(web::active_lyric_line(&lines, 0), None);
    assert_eq!(web::active_lyric_line(&lines, 1199), None);
    assert_eq!(web::active_lyric_line(&lines, 1200), Some(0));
    assert_eq!(web::active_lyric_line(&lines, 2999), Some(0));
    assert_eq!(web::active_lyric_line(&lines, 3000), Some(1));
    assert_eq!(web::active_lyric_line(&lines, 5500), Some(2));
    assert_eq!(web::active_lyric_line(&lines, 100_000), Some(3));
    assert_eq!(web::active_lyric_line(&[], 5000), None);

    let unsorted = "[00:10.00]Late\n[00:02.00]Early\n[01:00:00.0]Hour\n";
    assert_eq!(
        web::parse_lrc(unsorted),
        vec![
            (2000, "Early".to_string()),
            (10_000, "Late".to_string()),
            (3_600_000, "Hour".to_string()),
        ]
    );
}

#[test]
fn plain_lyrics_keeps_text_without_timestamps() {
    let lrc = concat!(
        "\u{FEFF}[ar:Test Artist]\n",
        "[00:01.20]First line\n",
        "[00:03.00][00:05.00]Second line\n",
        "\n",
        "Plain line\n",
    );
    assert_eq!(
        web::plain_lyrics(lrc),
        "First line\nSecond line\nPlain line"
    );
    assert_eq!(web::plain_lyrics(""), "");
    assert!(web::parse_lrc("plain lyrics without timestamps").is_empty());
}

#[test]
fn url_encode_unicode() {
    assert_eq!(web::url_encode(""), "");
    assert_eq!(web::url_encode("Café 東京"), "Caf%C3%A9+%E6%9D%B1%E4%BA%AC");
    assert_eq!(web::url_encode("a-b_c.d~09AZaz"), "a-b_c.d~09AZaz");
    assert_eq!(web::url_encode("a/b&c=d?e"), "a%2Fb%26c%3Dd%3Fe");
}

#[test]
fn image_magic_detection_includes_webp() {
    assert!(web::looks_like_image(&[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0
    ]));
    assert!(web::looks_like_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
    assert!(web::looks_like_image(b"RIFF\x20\x00\x00\x00WEBPVP8 "));
    assert!(!web::looks_like_image(b"RIFF\x20\x00\x00\x00AVI WEBP"));
    assert!(!web::looks_like_image(b"RIFFWEBP"));
    assert!(!web::looks_like_image(&[0xFF, 0xD8]));
    assert!(!web::looks_like_image(b"GIF89a"));
    assert!(!web::looks_like_image(&[]));
}

#[test]
fn cache_read_and_clear_helpers_use_temp_cache_home() {
    let sb = Sandbox::new("cover-lyrics-cache");
    let cache = sb.path("soundgiraffe");
    assert_eq!(paths::cache_dir(), cache);
    let covers = cache.join("webcovers");
    let lyrics = cache.join("lyrics");
    std::fs::create_dir_all(&covers).unwrap();
    std::fs::create_dir_all(&lyrics).unwrap();

    std::fs::write(covers.join("first.webp"), b"RIFF\x04\x00\x00\x00WEBP").unwrap();
    assert_eq!(
        web::cached_cover_exists("first"),
        Some(covers.join("first.webp"))
    );
    assert_eq!(
        web::fetch_cover("first", "", "").unwrap(),
        covers.join("first.webp")
    );
    web::clear_cover_cache("first");
    assert_eq!(web::cached_cover_exists("first"), None);

    std::fs::write(covers.join("second.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    assert_eq!(
        web::fetch_cover("second", "", "").unwrap(),
        covers.join("second.png")
    );
    web::clear_cover_cache("second");
    assert_eq!(web::cached_cover_exists("second"), None);

    std::fs::write(lyrics.join("first.txt"), "[00:01.00]Hello").unwrap();
    assert_eq!(
        web::fetch_lyrics("first", "", "", "", 0).unwrap(),
        "[00:01.00]Hello"
    );
    web::clear_lyrics_cache("first");
    assert!(web::fetch_lyrics("first", "", "", "", 0).is_err());
}

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7F) as u8,
        ((n >> 14) & 0x7F) as u8,
        ((n >> 7) & 0x7F) as u8,
        (n & 0x7F) as u8,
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

fn mp3_with_art_and_uslt(cover: &[u8], lyrics: &str) -> Vec<u8> {
    let mut apic = vec![0];
    apic.extend_from_slice(b"image/webp\0");
    apic.push(3);
    apic.extend_from_slice(b"cover.webp\0");
    apic.extend_from_slice(cover);
    let mut uslt = vec![0];
    uslt.extend_from_slice(b"eng\0");
    uslt.extend_from_slice(lyrics.as_bytes());
    let mut title = vec![0];
    title.extend_from_slice(b"Title\0");
    let body: Vec<u8> = id3_frame("TIT2", &title)
        .into_iter()
        .chain(id3_frame("APIC", &apic))
        .chain(id3_frame("USLT", &uslt))
        .collect();
    let mut out = vec![b'I', b'D', b'3', 3, 0, 0];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    let mut mpeg = vec![0u8; 417];
    mpeg[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    for _ in 0..4 {
        out.extend_from_slice(&mpeg);
    }
    out
}

#[test]
fn webp_cover_is_cached_once_and_bom_lrc_wins_over_plain_tag() {
    let sb = Sandbox::new("cover-webp-lrc");
    let dir = sb.path("music");
    std::fs::create_dir_all(&dir).unwrap();
    let mp3 = dir.join("song.mp3");
    let lrc = dir.join("song.lrc");
    let cover = b"RIFF\x10\x00\x00\x00WEBPVP8 fake-webp-bytes";
    let tag_lyrics = "A much longer plain tag lyric without any timestamps at all";
    std::fs::write(&mp3, mp3_with_art_and_uslt(cover, tag_lyrics)).unwrap();
    std::fs::write(
        &lrc,
        "\u{FEFF}[ar:Artist]\n[00:01.20]Synced one\n[00:02.50]Synced two\n",
    )
    .unwrap();

    let first = library::read_track(&mp3, None).unwrap();
    let path = std::fs::canonicalize(first.cover_path.as_deref().unwrap()).unwrap();
    assert!(path.to_string_lossy().ends_with(".webp"), "{path:?}");
    assert_eq!(std::fs::read(&path).unwrap(), cover);
    assert!(
        first.lyrics.contains("[00:01.20]Synced one"),
        "{}",
        first.lyrics
    );
    assert!(!first.lyrics.starts_with('\u{FEFF}'));

    let old = SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    std::fs::write(&mp3, mp3_with_art_and_uslt(cover, tag_lyrics)).unwrap();

    let second = library::read_track(&mp3, None).unwrap();
    assert_eq!(second.cover_path, first.cover_path);
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        old,
        "cached cover was rewritten on rescan"
    );
}
