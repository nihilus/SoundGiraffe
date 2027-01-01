//! Assertions that every public protocol/format version stays at 1.

use soundgiraffe::{library, multitrack, plugins, sgpl, sync, usb_sync};

const _: () = {
    assert!(sgpl::SGPL_VERSION == 1);
    assert!(sgpl::MIN_SUPPORTED_VERSION == 1);
    assert!(sgpl::MAX_SUPPORTED_VERSION == 1);
    assert!(sync::API_VERSION == 1);
    assert!(usb_sync::BUNDLE_VERSION == 1);
    assert!(multitrack::SESSION_VERSION == 1);
    assert!(library::BACKUP_VERSION == 1);
    assert!(plugins::ABI_VERSION == 1);
};

const _: fn(u32) -> bool = sgpl::is_supported_version;
const _: fn(&str) -> sgpl::SgplPlaylist = sgpl::SgplPlaylist::new;
const _: fn(&sgpl::SgplPlaylist) -> String = sgpl::SgplPlaylist::to_json;
const _: fn(&str) -> Result<sgpl::SgplPlaylist, String> = sgpl::SgplPlaylist::from_json;
const _: fn(String) -> multitrack::MultitrackSession = multitrack::MultitrackSession::new;
const _: fn(&sgpl::SgplPlaylist) -> &u32 = |playlist| &playlist.version;
const _: fn(&multitrack::MultitrackSession) -> &u32 = |session| &session.version;

#[test]
fn version_constants_are_one() {
    assert_eq!(sgpl::SGPL_VERSION, 1);
    assert_eq!(sgpl::MIN_SUPPORTED_VERSION, 1);
    assert_eq!(sgpl::MAX_SUPPORTED_VERSION, 1);
    assert_eq!(sync::API_VERSION, 1);
    assert_eq!(usb_sync::BUNDLE_VERSION, 1);
    assert_eq!(multitrack::SESSION_VERSION, 1);
    assert_eq!(library::BACKUP_VERSION, 1);
    assert_eq!(plugins::ABI_VERSION, 1);

    assert!(sgpl::is_supported_version(1));
    assert!(!sgpl::is_supported_version(2));
    assert!(!sgpl::is_supported_version(0));
}

#[test]
fn constructors_default_to_version_one() {
    let playlist = sgpl::SgplPlaylist::new("x");
    assert_eq!(playlist.version, 1);
    assert_eq!(playlist.format, sgpl::SGPL_FORMAT);

    let session = multitrack::MultitrackSession::new("x");
    assert_eq!(session.version, 1);
}

#[test]
fn sgpl_json_roundtrip_is_version_one() {
    let playlist = sgpl::SgplPlaylist::new("x");
    let json = playlist.to_json();

    let value: serde_json::Value = serde_json::from_str(&json).expect("playlist is valid JSON");
    assert_eq!(value["version"].as_u64(), Some(1));

    let parsed = sgpl::SgplPlaylist::from_json(&json).expect("version 1 playlist parses");
    assert_eq!(parsed.version, 1);
    assert_eq!(parsed.name, "x");
    assert!(parsed.validate().is_ok());
}
