mod common;

use common::Sandbox;
use lofty::file::TaggedFileExt;
use lofty::picture::PictureType;
use lofty::tag::ItemKey;
use soundgiraffe::bookmarks::BookmarkStore;
use soundgiraffe::library::{
    self, BackupOptions, Library, OrganizeItem, Playlist, Track, track_id,
};
use soundgiraffe::paths;
use soundgiraffe::session::{self, SessionState};
use soundgiraffe::tagwrite;
use soundgiraffe::web;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn minimal_wav() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&38u32.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8000u32.to_le_bytes());
    out.extend_from_slice(&16000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

fn synthetic_track(path: &Path, title: &str, artist: &str, album: &str) -> Track {
    let path_text = path.to_string_lossy().into_owned();
    Track {
        id: track_id(&path_text),
        path: path_text,
        title: title.to_string(),
        artist: artist.to_string(),
        album_artist: artist.to_string(),
        album: album.to_string(),
        genre: "Ambient".to_string(),
        year: 2020,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 16,
        rating: 0,
        play_count: 0,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

fn set_mtime_days_ago(path: &Path, days: u64) {
    let old = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

#[test]
fn cache_ttl_honors_env_and_stale_entries_expire() {
    let mut sb = Sandbox::new("parity-cache-ttl");
    sb.remove_var("SG_CACHE_TTL_DAYS");
    let cache = paths::cache_dir();
    let covers = cache.join("webcovers");
    let lyrics = cache.join("lyrics");
    std::fs::create_dir_all(&covers).unwrap();
    std::fs::create_dir_all(&lyrics).unwrap();

    let cover = covers.join("fresh.png");
    std::fs::write(&cover, b"\x89PNG\r\n\x1a\nweb-cover").unwrap();
    assert!(web::cache_is_fresh(
        "fresh",
        "cover",
        Duration::from_secs(3600)
    ));
    assert_eq!(web::cached_cover_exists("fresh"), Some(cover.clone()));
    assert_eq!(web::fetch_cover("fresh", "", "").unwrap(), cover);

    set_mtime_days_ago(&cover, 31);
    assert!(!web::cache_is_fresh(
        "fresh",
        "webcovers",
        Duration::from_secs(30 * 24 * 60 * 60)
    ));
    assert_eq!(web::cached_cover_exists("fresh"), None);
    let err = web::fetch_cover("fresh", "", "").unwrap_err();
    assert!(err.contains("no artist/album"), "{err}");

    sb.set_var("SG_CACHE_TTL_DAYS", "60");
    assert_eq!(web::cached_cover_exists("fresh"), Some(cover.clone()));
    sb.set_var("SG_CACHE_TTL_DAYS", "0");
    assert_eq!(web::cached_cover_exists("fresh"), None);
    web::clear_cover_cache("fresh");
    assert!(!cover.exists());

    sb.remove_var("SG_CACHE_TTL_DAYS");
    let lyric_path = lyrics.join("song.txt");
    std::fs::write(&lyric_path, "[00:01.00]Hello").unwrap();
    assert_eq!(
        web::fetch_lyrics("song", "", "", "", 0).unwrap(),
        "[00:01.00]Hello"
    );
    set_mtime_days_ago(&lyric_path, 31);
    assert!(!web::cache_is_fresh(
        "song",
        "lyrics",
        Duration::from_secs(3600)
    ));
    let err = web::fetch_lyrics("song", "", "", "", 0).unwrap_err();
    assert!(err.contains("artist and title"), "{err}");
    web::clear_lyrics_cache("song");
    assert!(!lyric_path.exists());

    assert!(web::fingerprint_unavailable());
    assert!(web::lookup_recording("", "").is_err());
    assert!(web::lookup_by_fingerprint("abcd", 120, "").is_err());
    assert!(web::lookup_by_fingerprint("", 120, "key").is_err());
    assert_eq!(web::image_extension(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
    assert_eq!(web::image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
    assert_eq!(
        web::image_extension(b"RIFF\x04\x00\x00\x00WEBP"),
        Some("webp")
    );
    assert_eq!(web::image_extension(b"GIF89a"), None);
}

#[test]
fn organize_plan_collisions_sidecars_and_rollback() {
    let sb = Sandbox::new("parity-organize");
    let src_dir = sb.path("music/inbox");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.wav");
    let b = src_dir.join("b.wav");
    let a_lrc = src_dir.join("a.lrc");
    let b_lrc = src_dir.join("b.lrc");
    std::fs::write(&a, b"audio-a").unwrap();
    std::fs::write(&b, b"audio-b").unwrap();
    std::fs::write(&a_lrc, "[00:01.00]A").unwrap();
    std::fs::write(&b_lrc, "[00:02.00]B").unwrap();

    let track_a = synthetic_track(&a, "Same", "Artist", "Album");
    let track_b = synthetic_track(&b, "Same", "Artist", "Album");
    let (id_a, id_b) = (track_a.id.clone(), track_b.id.clone());
    let mut lib = Library {
        tracks: vec![track_a.clone(), track_b.clone()],
        playlists: vec![Playlist {
            id: "pl-1".into(),
            name: "Mixed".into(),
            track_ids: vec![id_a.clone(), id_b.clone()],
            auto: None,
        }],
        folders: Vec::new(),
    };
    let mut bookmarks = BookmarkStore::default();
    bookmarks.add(&id_a, "Intro", 1000);
    bookmarks.add(&id_b, "Verse", 2000);
    bookmarks.save(&BookmarkStore::path()).unwrap();

    let out_root = sb.path("music/out");
    let template = format!("{}/<Artist>/<Album>/<Title>", out_root.display());
    let existing = out_root.join("Artist/Album/Same.wav");
    std::fs::create_dir_all(existing.parent().unwrap()).unwrap();
    std::fs::write(&existing, b"existing").unwrap();

    let plan = lib
        .organize_plan(&template, &[id_a.clone(), id_b.clone()])
        .unwrap();
    assert_eq!(plan.len(), 2);
    let dest_a = out_root.join("Artist/Album/Same (1).wav");
    let dest_b = out_root.join("Artist/Album/Same (2).wav");
    assert_eq!(plan[0].destination, dest_a);
    assert_eq!(plan[1].destination, dest_b);
    assert_eq!(
        plan[0].sidecar,
        Some((a_lrc.clone(), out_root.join("Artist/Album/Same (1).lrc")))
    );
    assert_eq!(
        plan[1].sidecar,
        Some((b_lrc.clone(), out_root.join("Artist/Album/Same (2).lrc")))
    );
    let preview = lib.organize_preview(&template, &[id_a.clone(), id_b.clone()]);
    assert_eq!(preview.len(), 2);
    assert_eq!(preview[0].1, dest_a);
    assert_eq!(preview[1].1, dest_b);

    let report = lib.execute_organize(&plan).unwrap();
    assert_eq!(report.moved, 2);
    assert_eq!(report.sidecars_moved, 2);
    assert_eq!(report.skipped, 0);
    assert!(!a.exists());
    assert!(!b.exists());
    assert!(dest_a.is_file());
    assert!(dest_b.is_file());
    assert!(out_root.join("Artist/Album/Same (1).lrc").is_file());
    assert!(out_root.join("Artist/Album/Same (2).lrc").is_file());
    assert_eq!(std::fs::read(&existing).unwrap(), b"existing");

    let new_id_a = track_id(&dest_a.to_string_lossy());
    let new_id_b = track_id(&dest_b.to_string_lossy());
    assert_eq!(lib.tracks[0].id, new_id_a);
    assert_eq!(lib.tracks[1].id, new_id_b);
    assert_eq!(lib.tracks[0].path, dest_a.to_string_lossy());
    assert_eq!(
        lib.playlists[0].track_ids,
        vec![new_id_a.clone(), new_id_b.clone()]
    );
    let restored_bookmarks = BookmarkStore::load(&BookmarkStore::path());
    assert_eq!(restored_bookmarks.bookmarks[0].track_id, new_id_a);
    assert_eq!(restored_bookmarks.bookmarks[1].track_id, new_id_b);

    let rollback_dir = sb.path("rollback");
    let rollback_src = rollback_dir.join("inbox");
    std::fs::create_dir_all(&rollback_src).unwrap();
    let x = rollback_src.join("x.wav");
    let y = rollback_src.join("y.wav");
    let x_lrc = rollback_src.join("x.lrc");
    std::fs::write(&x, b"audio-x").unwrap();
    std::fs::write(&y, b"audio-y").unwrap();
    std::fs::write(&x_lrc, "[00:03.00]X").unwrap();
    let mut lib2 = Library {
        tracks: vec![
            synthetic_track(&x, "X", "Artist", "Album"),
            synthetic_track(&y, "Y", "Artist", "Album"),
        ],
        ..Default::default()
    };
    let original_x_id = lib2.tracks[0].id.clone();
    let ok_dest = rollback_dir.join("out/x.wav");
    let ok_sidecar = rollback_dir.join("out/x.lrc");
    let blocker = rollback_dir.join("blocker");
    std::fs::write(&blocker, b"not a directory").unwrap();
    let bad_dest = blocker.join("bad.wav");
    let items = vec![
        OrganizeItem {
            source: x.clone(),
            destination: ok_dest.clone(),
            sidecar: Some((x_lrc.clone(), ok_sidecar.clone())),
        },
        OrganizeItem {
            source: y.clone(),
            destination: bad_dest,
            sidecar: None,
        },
    ];
    let err = lib2.execute_organize(&items).unwrap_err();
    assert!(!err.is_empty());
    assert!(x.is_file());
    assert!(x_lrc.is_file());
    assert!(y.is_file());
    assert!(!ok_dest.exists());
    assert!(!ok_sidecar.exists());
    assert_eq!(lib2.tracks[0].id, original_x_id);
    assert_eq!(lib2.tracks[0].path, x.to_string_lossy());
}

#[test]
fn tags_write_cover_lyrics_custom_and_replaygain_on_wav() {
    let sb = Sandbox::new("parity-tags");
    let path = sb.path("song.wav");
    std::fs::write(&path, minimal_wav()).unwrap();

    let png = b"\x89PNG\r\n\x1a\nfake-png-data";
    tagwrite::write_cover(&path, png, "image/png").unwrap();
    let tagged = lofty::read_from_path(&path).unwrap();
    let tag = tagged.primary_tag().unwrap();
    let picture = tag.pictures().first().unwrap();
    assert_eq!(picture.pic_type(), PictureType::CoverFront);
    assert_eq!(
        picture.mime_type().map(|mime| mime.as_str()),
        Some("image/png")
    );
    assert_eq!(picture.data(), png);

    tagwrite::write_lyrics(&path, "[00:01.00]Hello").unwrap();
    let tagged = lofty::read_from_path(&path).unwrap();
    let tag = tagged.primary_tag().unwrap();
    assert_eq!(
        tag.get_string(ItemKey::UnsyncLyrics)
            .or_else(|| tag.get_string(ItemKey::Lyrics)),
        Some("[00:01.00]Hello")
    );
    assert_eq!(tag.pictures().first().unwrap().data(), png);
    let track = library::read_track(&path, None).unwrap();
    assert_eq!(track.lyrics, "[00:01.00]Hello");

    tagwrite::write_custom_tag(&path, "composer", "J. S. Bach").unwrap();
    let tagged = lofty::read_from_path(&path).unwrap();
    assert_eq!(
        tagged.primary_tag().unwrap().get_string(ItemKey::Composer),
        Some("J. S. Bach")
    );
    assert!(tagwrite::write_custom_tag(&path, "definitely-not-a-key", "x").is_err());

    tagwrite::write_replaygain_tags(&path, -6.2, 0.987654, -7.5, 1.0).unwrap();
    let rg = tagwrite::read_replaygain_tags(&path).unwrap();
    assert!((rg.track_gain_db.unwrap() - (-6.2)).abs() < 0.01);
    assert!((rg.track_peak.unwrap() - 0.987654).abs() < 1e-6);
    assert!((rg.album_gain_db.unwrap() - (-7.5)).abs() < 0.01);
    assert!((rg.album_peak.unwrap() - 1.0).abs() < 1e-6);
    let tagged = lofty::read_from_path(&path).unwrap();
    let tag = tagged.primary_tag().unwrap();
    assert_eq!(
        tag.get_string(ItemKey::ReplayGainTrackGain),
        Some("-6.20 dB")
    );
    assert_eq!(
        tag.get_string(ItemKey::ReplayGainTrackPeak),
        Some("0.987654")
    );
    assert_eq!(tag.pictures().first().unwrap().data(), png);
    assert_eq!(
        tag.get_string(ItemKey::UnsyncLyrics)
            .or_else(|| tag.get_string(ItemKey::Lyrics)),
        Some("[00:01.00]Hello")
    );
}

#[test]
fn backup_with_options_roundtrips_sessions_podcasts_audio_and_caches() {
    let sb = Sandbox::new("parity-backup");
    let music = sb.path("music");
    std::fs::create_dir_all(&music).unwrap();
    let audio = music.join("song.wav");
    std::fs::write(&audio, b"RIFF-fake-audio-bytes").unwrap();
    let track = synthetic_track(&audio, "Song", "Artist", "Album");
    let library = Library {
        tracks: vec![track.clone()],
        ..Default::default()
    };
    library.save(&Library::path()).unwrap();
    session::save(&session::path(), &SessionState::default()).unwrap();

    std::fs::write(
        paths::file("podcasts.json"),
        r#"["https://example.invalid/feed"]"#,
    )
    .unwrap();
    std::fs::write(
        paths::file("podcast_state.json"),
        r#"{"last_refresh_ms":1,"listened":[],"downloaded":{}}"#,
    )
    .unwrap();
    let sessions_dir = paths::file("sessions");
    std::fs::create_dir_all(&sessions_dir).unwrap();
    let sgsession = sessions_dir.join("mix.sgsession");
    std::fs::write(&sgsession, br#"{"format":"multitrack"}"#).unwrap();

    let cache_dir = paths::cache_dir();
    let cover = cache_dir.join("webcovers/cover.png");
    std::fs::create_dir_all(cover.parent().unwrap()).unwrap();
    std::fs::write(&cover, b"PNGDATA").unwrap();
    let lyric = cache_dir.join("lyrics/song.txt");
    std::fs::create_dir_all(lyric.parent().unwrap()).unwrap();
    std::fs::write(&lyric, b"[00:01.00]Hi").unwrap();

    let options = BackupOptions {
        include_secrets: false,
        include_audio: true,
        include_caches: true,
        include_sessions: true,
    };
    let backup_path = sb.path("full-backup.json");
    let backup = library::create_backup_with_options(&backup_path, options).unwrap();
    assert!(
        backup
            .assets
            .contains_key(&format!("audio/{}.wav", track.id))
    );
    assert!(backup.assets.contains_key("caches/webcovers/cover.png"));
    assert!(backup.assets.contains_key("caches/lyrics/song.txt"));
    assert_eq!(
        backup.sessions.get("mix.sgsession").map(String::as_str),
        Some(r#"{"format":"multitrack"}"#)
    );
    assert_eq!(
        backup.podcasts.as_deref(),
        Some(r#"["https://example.invalid/feed"]"#)
    );
    assert!(backup.podcast_state.is_some());
    let raw = std::fs::read_to_string(&backup_path).unwrap();
    assert!(raw.contains("audio/"));

    std::fs::remove_file(&audio).unwrap();
    std::fs::remove_file(&cover).unwrap();
    std::fs::remove_file(&sgsession).unwrap();
    library::restore_backup_with_options(&backup_path, options).unwrap();
    assert_eq!(std::fs::read(&audio).unwrap(), b"RIFF-fake-audio-bytes");
    assert_eq!(
        std::fs::read(sb.path("audio").join(format!("{}.wav", track.id))).unwrap(),
        b"RIFF-fake-audio-bytes"
    );
    assert_eq!(std::fs::read(&cover).unwrap(), b"PNGDATA");
    assert_eq!(
        std::fs::read(&sgsession).unwrap().as_slice(),
        br#"{"format":"multitrack"}"#.as_slice()
    );
    assert_eq!(
        std::fs::read_to_string(paths::file("podcasts.json")).unwrap(),
        r#"["https://example.invalid/feed"]"#
    );
    assert_eq!(
        std::fs::read_to_string(paths::file("podcast_state.json")).unwrap(),
        r#"{"last_refresh_ms":1,"listened":[],"downloaded":{}}"#
    );

    let legacy_path = sb.path("legacy-backup.json");
    let legacy = library::create_backup(&legacy_path, false).unwrap();
    assert!(legacy.assets.is_empty());
    assert!(legacy.sessions.is_empty());
    assert!(legacy.podcasts.is_some());
}
