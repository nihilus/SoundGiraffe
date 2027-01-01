mod common;

use common::Sandbox;
use soundgiraffe::library::{AutoPlaylist, Library, Playlist, Track, track_id};
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::sgpl::SgplPlaylist;
use soundgiraffe::usb_sync::{
    BUNDLE_VERSION, MANIFEST_NAME, bundle_status, export_bundle, import_bundle,
};
use std::collections::BTreeSet;
use std::path::Path;

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7f) as u8,
        ((n >> 14) & 0x7f) as u8,
        ((n >> 7) & 0x7f) as u8,
        (n & 0x7f) as u8,
    ]
}

fn id3_frame(id: &str, text: &str) -> Vec<u8> {
    let mut body = vec![0u8]; // UTF-8
    body.extend_from_slice(text.as_bytes());
    let mut out = Vec::with_capacity(10 + body.len());
    out.extend_from_slice(id.as_bytes());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0u8, 0u8]); // ID3v2.3 flags
    out.extend_from_slice(&body);
    out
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

fn tagged_wav(title: &str, artist: &str, album: &str, genre: &str, year: &str) -> Vec<u8> {
    let mut frames = Vec::new();
    frames.extend(id3_frame("TIT2", title));
    frames.extend(id3_frame("TPE1", artist));
    frames.extend(id3_frame("TALB", album));
    frames.extend(id3_frame("TCON", genre));
    frames.extend(id3_frame("TYER", year));
    let mut id3_chunk = b"ID3\x03\x00\x00".to_vec();
    id3_chunk.extend_from_slice(&syncsafe(frames.len()));
    id3_chunk.extend_from_slice(&frames);
    if id3_chunk.len() % 2 != 0 {
        id3_chunk.push(0);
    }
    let pcm = wav_bytes(8000, 800);
    let mut chunks = Vec::new();
    chunks.extend_from_slice(&pcm[12..36]);
    chunks.extend_from_slice(b"id3 ");
    chunks.extend_from_slice(&(id3_chunk.len() as u32).to_le_bytes());
    chunks.extend_from_slice(&id3_chunk);
    chunks.extend_from_slice(&pcm[36..]);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&chunks);
    out
}

struct Fixture {
    sb: Sandbox,
    library: Library,
    radio: RadioLibrary,
    bundle: std::path::PathBuf,
}

fn fixture() -> Fixture {
    let sb = Sandbox::new("usb-sync");
    let music = sb.path("music");
    std::fs::create_dir_all(&music).expect("create music dir");
    std::fs::write(
        music.join("01-neon-sunrise.wav"),
        tagged_wav(
            "Neon Sunrise",
            "Aurora Field",
            "Night Drive",
            "Synth",
            "2021",
        ),
    )
    .expect("write first WAV");
    std::fs::write(
        music.join("02-quiet-harbor.wav"),
        tagged_wav(
            "Quiet Harbor",
            "Aurora Field",
            "Night Drive",
            "Ambient",
            "2023",
        ),
    )
    .expect("write second WAV");

    let mut library = Library::default();
    let report = library.scan_folders(&[music.to_string_lossy().into_owned()]);
    assert_eq!(
        report.added, 2,
        "ID3 tags scanned from WAV files; errors: {:?}",
        report.errors
    );
    library.tracks.sort_by(|a, b| a.title.cmp(&b.title));
    for (index, track) in library.tracks.iter_mut().enumerate() {
        track.rating = 4 + index as u8;
        track.play_count = 3 + index as u32;
        track.lyrics = format!("lyrics-{index}");
        track.comment = format!("comment-{index}");
    }
    let ids: Vec<String> = library.tracks.iter().map(|t| t.id.clone()).collect();
    library.playlists.push(Playlist {
        id: "pl-static".into(),
        name: "Road Trip".into(),
        track_ids: ids,
        auto: None,
    });
    library.playlists.push(Playlist {
        id: "pl-auto".into(),
        name: "Aurora Mix".into(),
        track_ids: Vec::new(),
        auto: Some(AutoPlaylist {
            artist_contains: "Aurora Field".into(),
            min_rating: 4,
            ..AutoPlaylist::default()
        }),
    });
    library.save(&Library::path()).expect("save library");

    let mut radio = RadioLibrary::with_defaults();
    radio.favorites = radio
        .stations
        .iter()
        .take(2)
        .map(|s| s.id.clone())
        .collect();
    let radio_json = serde_json::to_string_pretty(&radio).expect("serialize radio");
    std::fs::write(RadioLibrary::path(), radio_json).expect("save radio");

    let bundle = sb.path("bundle");
    Fixture {
        sb,
        library,
        radio,
        bundle,
    }
}

fn write_manifest(dir: &Path, manifest: &soundgiraffe::usb_sync::UsbManifest) {
    let bytes = serde_json::to_vec_pretty(manifest).expect("serialize manifest");
    std::fs::write(dir.join(MANIFEST_NAME), bytes).expect("write manifest");
}

#[test]
fn export_and_import_round_trip_preserves_metadata_playlists_and_favorites() {
    let f = fixture();
    let manifest =
        export_bundle(&f.bundle, &f.library, &f.radio, "desktop-1").expect("export bundle");

    assert_eq!(manifest.version, BUNDLE_VERSION);
    assert_eq!(manifest.device_id, "desktop-1");
    assert!(manifest.created_ms > 0);
    assert_eq!(manifest.tracks.len(), 2);
    assert_eq!(manifest.files.len(), 2);
    assert_eq!(manifest.playlists.len(), 2);
    assert_eq!(manifest.stations.len(), f.radio.stations.len());
    assert_eq!(
        bundle_status(&f.bundle).expect("bundle status").version,
        BUNDLE_VERSION
    );
    assert_eq!(f.bundle.join("audio").read_dir().unwrap().count(), 2);
    assert_eq!(f.bundle.join("playlists").read_dir().unwrap().count(), 2);

    for (id, name) in &manifest.files {
        assert!(!name.contains('/') && !name.contains('\\') && !name.contains(".."));
        let audio = f.bundle.join("audio").join(name);
        assert!(audio.is_file(), "exported audio for {id}");
        assert!(manifest.tracks.iter().any(|t| &t.id == id));
    }
    let static_sgpl =
        SgplPlaylist::load(f.bundle.join("playlists/pl-static.sgpl")).expect("static sgpl");
    assert_eq!(static_sgpl.version, 1);
    assert_eq!(static_sgpl.name, "Road Trip");
    assert_eq!(
        static_sgpl.metadata.get("source").map(String::as_str),
        Some("usb")
    );
    assert_eq!(
        static_sgpl.metadata.get("device_id").map(String::as_str),
        Some("desktop-1")
    );
    assert_eq!(static_sgpl.entries.len(), 2);
    assert_eq!(static_sgpl.entries[0].notes.as_deref(), Some("comment-0"));
    assert_eq!(
        static_sgpl.entries[0]
            .custom
            .get("lyrics")
            .map(String::as_str),
        Some("lyrics-0")
    );
    let auto_sgpl = SgplPlaylist::load(f.bundle.join("playlists/pl-auto.sgpl")).expect("auto sgpl");
    assert!(auto_sgpl.rules.is_some());
    assert_eq!(auto_sgpl.entries.len(), 2);

    let mut imported = Library::default();
    let mut radio = RadioLibrary::default();
    let report =
        import_bundle(&f.bundle, &mut imported, &mut radio, "usb-device").expect("import bundle");
    assert_eq!(report.tracks_added, 2);
    assert_eq!(report.tracks_updated, 0);
    assert_eq!(report.files_copied, 2);
    assert_eq!(report.playlists_merged, 2);
    assert_eq!(report.stations_merged, f.radio.stations.len());
    assert_eq!(report.conflicts, 0);
    assert!(report.errors.is_empty(), "{:?}", report.errors);

    for expected in &f.library.tracks {
        let got = imported
            .track_by_id(&expected.id)
            .unwrap_or_else(|| panic!("imported track {}", expected.id));
        assert_eq!(got.title, expected.title);
        assert_eq!(got.artist, expected.artist);
        assert_eq!(got.album, expected.album);
        assert_eq!(got.genre, expected.genre);
        assert_eq!(got.year, expected.year);
        assert_eq!(got.duration_ms, expected.duration_ms);
        assert_eq!(got.rating, expected.rating);
        assert_eq!(got.play_count, expected.play_count);
        assert_eq!(got.lyrics, expected.lyrics);
        assert_eq!(got.comment, expected.comment);
        let path = Path::new(&got.path);
        assert!(
            path.starts_with(soundgiraffe::paths::config_dir().join("synced")),
            "{path:?}"
        );
        let exported_name = manifest.files.get(&expected.id).expect("file entry");
        assert_eq!(
            std::fs::read(path).expect("read imported audio"),
            std::fs::read(f.bundle.join("audio").join(exported_name)).expect("read exported audio")
        );
    }

    let static_pl = imported
        .playlists
        .iter()
        .find(|p| p.id == "pl-static")
        .expect("static playlist");
    assert_eq!(static_pl.name, "Road Trip");
    assert_eq!(static_pl.track_ids.len(), 2);
    assert!(static_pl.auto.is_none());
    let auto_pl = imported
        .playlists
        .iter()
        .find(|p| p.id == "pl-auto")
        .expect("auto playlist");
    assert_eq!(auto_pl.name, "Aurora Mix");
    let auto = auto_pl.auto.as_ref().expect("auto rules");
    assert_eq!(auto.artist_contains, "Aurora Field");
    assert_eq!(auto.min_rating, 4);

    assert_eq!(radio.stations, f.radio.stations);
    assert_eq!(
        radio.favorites.iter().cloned().collect::<BTreeSet<_>>(),
        f.radio.favorites.iter().cloned().collect::<BTreeSet<_>>()
    );
    assert_eq!(Library::load(&Library::path()), imported);
    let saved_radio: RadioLibrary =
        serde_json::from_str(&std::fs::read_to_string(RadioLibrary::path()).unwrap()).unwrap();
    assert_eq!(saved_radio, radio);
}

#[test]
fn second_import_is_idempotent_and_resolves_lww_conflicts() {
    let f = fixture();
    export_bundle(&f.bundle, &f.library, &f.radio, "desktop-1").expect("export");
    let mut lib = Library::default();
    let mut radio = RadioLibrary::default();
    let first = import_bundle(&f.bundle, &mut lib, &mut radio, "device-1").expect("first import");
    assert_eq!(first.conflicts, 0);
    assert_eq!(first.playlists_merged, 2);

    let again = import_bundle(&f.bundle, &mut lib, &mut radio, "device-1").expect("second import");
    assert_eq!(again.tracks_added, 0);
    assert_eq!(again.tracks_updated, 0);
    assert_eq!(again.files_copied, 0);
    assert_eq!(again.playlists_merged, 0);
    assert_eq!(again.conflicts, 0);
    assert!(again.errors.is_empty());

    let stored_ms = SgplPlaylist::load(f.sb.path("playlists/pl-static.sgpl"))
        .expect("stored sgpl")
        .modified_ms;
    assert!(stored_ms > 1000);

    let mut stale_sgpl =
        SgplPlaylist::load(f.bundle.join("playlists/pl-static.sgpl")).expect("bundle sgpl");
    stale_sgpl.modified_ms = 1000;
    stale_sgpl.name = "Stale Road Trip".into();
    stale_sgpl
        .save(f.bundle.join("playlists/pl-static.sgpl"))
        .expect("write stale sgpl");
    let mut manifest = bundle_status(&f.bundle).expect("status");
    manifest.revisions.insert("playlist:pl-static".into(), 1000);
    write_manifest(&f.bundle, &manifest);

    let stale = import_bundle(&f.bundle, &mut lib, &mut radio, "device-1").expect("stale import");
    assert!(stale.conflicts >= 1, "stale playlist rejected: {stale:?}");
    assert_eq!(
        lib.playlists
            .iter()
            .find(|p| p.id == "pl-static")
            .expect("static playlist")
            .name,
        "Road Trip",
        "newer local playlist wins"
    );

    let mut fresh_sgpl = stale_sgpl;
    fresh_sgpl.modified_ms = stored_ms + 10_000;
    fresh_sgpl.name = "Updated Road Trip".into();
    fresh_sgpl
        .save(f.bundle.join("playlists/pl-static.sgpl"))
        .expect("write fresh sgpl");
    manifest
        .revisions
        .insert("playlist:pl-static".into(), fresh_sgpl.modified_ms);
    write_manifest(&f.bundle, &manifest);

    let fresh = import_bundle(&f.bundle, &mut lib, &mut radio, "device-1").expect("fresh import");
    assert_eq!(fresh.conflicts, 0);
    assert_eq!(fresh.playlists_merged, 1);
    assert_eq!(
        lib.playlists
            .iter()
            .find(|p| p.id == "pl-static")
            .expect("static playlist")
            .name,
        "Updated Road Trip",
        "newer bundle playlist wins"
    );
}

#[test]
fn missing_file_errors_are_collected_and_reported() {
    let f = fixture();
    let missing_path = f.sb.path("music/gone.wav");
    let missing_id = track_id(&missing_path.to_string_lossy());
    let mut broken = f.library.clone();
    broken.tracks.push(Track {
        id: missing_id.clone(),
        path: missing_path.to_string_lossy().into_owned(),
        title: "Gone".into(),
        ..f.library.tracks[0].clone()
    });

    let err = export_bundle(&f.bundle, &broken, &f.radio, "desktop-1")
        .expect_err("missing audio reported on export");
    assert!(err.contains("gone.wav"), "{err}");
    let manifest = bundle_status(&f.bundle).expect("partial manifest still written");
    assert_eq!(manifest.tracks.len(), 2);
    assert!(!manifest.files.contains_key(&missing_id));

    std::fs::remove_file(
        f.bundle
            .join("audio")
            .join(manifest.files.values().next().unwrap()),
    )
    .expect("delete exported audio");
    let mut lib = Library::default();
    let mut radio = RadioLibrary::default();
    let report = import_bundle(&f.bundle, &mut lib, &mut radio, "device-1")
        .expect("import reports per-file errors");
    assert_eq!(report.tracks_added, 1);
    assert_eq!(report.files_copied, 1);
    assert_eq!(report.errors.len(), 1);
    assert!(report.errors[0].contains("audio/"), "{:?}", report.errors);
}

#[test]
fn path_traversal_in_manifest_is_rejected() {
    let f = fixture();
    export_bundle(&f.bundle, &f.library, &f.radio, "desktop-1").expect("export");
    let original = bundle_status(&f.bundle).expect("status");

    for bad in [
        "../outside.wav",
        "/etc/passwd",
        "sub/nested.wav",
        "..\\windows.wav",
    ] {
        let mut malicious = original.clone();
        let first_id = malicious.files.keys().next().unwrap().clone();
        malicious.files.insert(first_id, bad.to_string());
        write_manifest(&f.bundle, &malicious);
        let err = import_bundle(
            &f.bundle,
            &mut Library::default(),
            &mut RadioLibrary::default(),
            "usb",
        )
        .expect_err("unsafe audio path rejected");
        assert!(err.contains("unsafe"), "{err}");
        assert!(bundle_status(&f.bundle).is_err(), "status rejects {bad}");
    }

    let mut malicious = original;
    malicious.playlists[0].id = "../escape".into();
    write_manifest(&f.bundle, &malicious);
    assert!(
        import_bundle(
            &f.bundle,
            &mut Library::default(),
            &mut RadioLibrary::default(),
            "usb"
        )
        .is_err()
    );
    assert!(bundle_status(&f.bundle).is_err());
}

#[test]
fn unsupported_manifest_version_is_rejected() {
    let f = fixture();
    export_bundle(&f.bundle, &f.library, &f.radio, "desktop-1").expect("export");
    let mut manifest = bundle_status(&f.bundle).expect("status");

    for version in [0, BUNDLE_VERSION + 1, 99] {
        manifest.version = version;
        write_manifest(&f.bundle, &manifest);
        let err = bundle_status(&f.bundle).expect_err("version rejected by status");
        assert!(err.contains("version"), "{err}");
        let err = import_bundle(
            &f.bundle,
            &mut Library::default(),
            &mut RadioLibrary::default(),
            "usb",
        )
        .expect_err("version rejected by import");
        assert!(err.contains("version"), "{err}");
    }
}
