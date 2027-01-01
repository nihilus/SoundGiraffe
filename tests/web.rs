mod common;

use common::Sandbox;
use soundgiraffe::web;

#[test]
fn plain_lyrics_strips_lrc_tags() {
    let lrc = concat!(
        "[ar:Test Artist]\n",
        "[ti:Test Title]\n",
        "[00:01.20]First line\n",
        "[00:03.00][00:05.00]Second line\n",
        "\n",
        "Plain line\n",
        "   \n",
    );
    assert_eq!(
        web::plain_lyrics(lrc),
        "First line\nSecond line\nPlain line"
    );
    assert_eq!(web::plain_lyrics(""), "");
    assert_eq!(web::plain_lyrics("[00:01.00]\n"), "");
}

#[test]
fn image_magic_detection() {
    assert!(web::looks_like_image(&[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0
    ]));
    assert!(web::looks_like_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
    assert!(!web::looks_like_image(&[0xFF, 0xD8]));
    assert!(!web::looks_like_image(b"GIF89a"));
    assert!(!web::looks_like_image(&[]));
}

#[test]
fn url_encode() {
    assert_eq!(web::url_encode(""), "");
    assert_eq!(web::url_encode("Hello World"), "Hello+World");
    assert_eq!(web::url_encode("a-b_c.d~09AZaz"), "a-b_c.d~09AZaz");
    assert_eq!(web::url_encode("a/b&c=d?e"), "a%2Fb%26c%3Dd%3Fe");
    assert_eq!(web::url_encode("Café"), "Caf%C3%A9");
}

#[test]
fn empty_lookup_inputs_fail_without_network() {
    let _sb = Sandbox::new("web");
    let err = web::fetch_cover("id", "  ", "").unwrap_err();
    assert!(err.contains("no artist/album"), "{err}");
    let err = web::fetch_lyrics("id", "", "Title", "", 0).unwrap_err();
    assert!(err.contains("artist and title"), "{err}");
}
