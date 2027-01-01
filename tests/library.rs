mod common;

use common::Sandbox;
use soundgiraffe::library::{
    AutoPlaylist, Library, SortKey, Track, format_duration, is_audio_file, track_id,
};
use std::path::Path;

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

fn text_frame(id: &str, text: &str) -> Vec<u8> {
    let mut payload = vec![0];
    payload.extend_from_slice(text.as_bytes());
    id3_frame(id, &payload)
}

fn id3v23(frames: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = frames.iter().flatten().copied().collect();
    let mut out = vec![b'I', b'D', b'3', 3, 0, 0];
    out.extend_from_slice(&syncsafe(body.len()));
    out.extend_from_slice(&body);
    out
}

/// 16-bit mono PCM WAV with `samples` frames of silence.
fn wav_bytes(sample_rate: u32, samples: u16) -> Vec<u8> {
    let data_len = usize::from(samples) * 2;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    out.resize(out.len() + data_len, 0);
    out
}

/// ID3v2.3 tag plus four MPEG-1 Layer III 128 kbps / 44.1 kHz frames.
fn mp3_bytes() -> Vec<u8> {
    let mut popm = b"listener\0".to_vec();
    popm.push(196); // rating 4
    let tag = id3v23(&[
        text_frame("TIT2", "Neon Sunrise"),
        text_frame("TPE1", "Aurora Field"),
        text_frame("TALB", "Night Drive"),
        text_frame("TYER", "2021"),
        text_frame("TRCK", "3/12"),
        id3_frame("POPM", &popm),
    ]);
    let mut out = tag;
    let mut mpeg_frame = vec![0u8; 417];
    mpeg_frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    for _ in 0..4 {
        out.extend_from_slice(&mpeg_frame);
    }
    out
}

fn synthetic_track(
    path: &str,
    title: &str,
    artist: &str,
    album: &str,
    genre: &str,
    year: u32,
    rating: u8,
    duration_ms: u64,
) -> Track {
    Track {
        id: track_id(path),
        path: path.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album_artist: String::new(),
        album: album.to_string(),
        genre: genre.to_string(),
        year,
        track: 0,
        disc: 1,
        duration_ms,
        size_bytes: 0,
        rating,
        play_count: 0,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

#[test]
fn track_id_is_stable_and_normalised() {
    let a = track_id("C:\\Music\\Artist\\Song.mp3");
    let b = track_id("C:/Music/Artist/Song.mp3");
    assert_eq!(a, b);
    assert_eq!(a.len(), 16);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(track_id("/a.mp3"), track_id("/b.mp3"));
    assert_eq!(track_id("/same.mp3"), track_id("/same.mp3"));
}

#[test]
fn scan_folders_handles_wav_mp3_lrc_and_rescans() {
    let sb = Sandbox::new("library-scan");
    let root = sb.path("music");
    let nested = root.join("nested");
    std::fs::create_dir_all(&nested).unwrap();

    let mp3_path = nested.join("Neon.mp3");
    let mp3_data = mp3_bytes();
    std::fs::write(&mp3_path, &mp3_data).unwrap();

    let wav_path = root.join("quiet_loop.wav");
    let wav_data = wav_bytes(8000, 800); // 100 ms
    std::fs::write(&wav_path, &wav_data).unwrap();
    std::fs::write(
        root.join("quiet_loop.lrc"),
        "[00:01.00]Hello\n[00:02.00]World\n",
    )
    .unwrap();
    let txt = root.join("notes.txt");
    std::fs::write(&txt, "not audio").unwrap();

    assert!(is_audio_file(&mp3_path));
    assert!(is_audio_file(&wav_path));
    assert!(!is_audio_file(&txt));

    let mut lib = Library::default();
    let report = lib.scan_folders(&[root.to_string_lossy().into_owned()]);
    assert_eq!(report.added, 2, "{:?}", report.errors);
    assert_eq!(report.updated, 0);
    assert_eq!(report.removed, 0);
    assert!(report.errors.is_empty());
    assert_eq!(lib.tracks.len(), 2);
    assert_eq!(lib.folders, vec![root.to_string_lossy().into_owned()]);

    let mp3_id = track_id(&mp3_path.to_string_lossy());
    let wav_id = track_id(&wav_path.to_string_lossy());
    let mp3 = lib.track_by_id(&mp3_id).unwrap();
    assert_eq!(mp3.id, mp3_id);
    assert_eq!(mp3.path, mp3_path.to_string_lossy());
    assert_eq!(mp3.title, "Neon Sunrise");
    assert_eq!(mp3.artist, "Aurora Field");
    assert_eq!(mp3.album, "Night Drive");
    assert_eq!(mp3.year, 2021);
    assert_eq!(mp3.track, 3);
    assert_eq!(mp3.disc, 1);
    assert_eq!(mp3.size_bytes, mp3_data.len() as u64);
    assert!(mp3.duration_ms > 0);
    assert_eq!(mp3.rating, 4); // imported from POPM
    assert_eq!(mp3.play_count, 0);

    let wav = lib.track_by_id(&wav_id).unwrap();
    assert_eq!(wav.title, "quiet_loop");
    assert_eq!(wav.display_title(), "quiet_loop");
    assert_eq!(wav.display_artist(), "Unknown artist");
    assert_eq!(wav.display_album(), "Unknown album");
    assert!((90..=110).contains(&wav.duration_ms), "{}", wav.duration_ms);
    assert_eq!(wav.size_bytes, wav_data.len() as u64);
    assert!(wav.lyrics.contains("[00:01.00]Hello"));

    if let Some(t) = lib.track_by_id_mut(&mp3_id) {
        t.rating = 5;
        t.play_count = 9;
        t.last_played = 12345;
        t.lyrics = "custom lyrics".into();
    }
    let again = lib.scan_folders(&[root.to_string_lossy().into_owned()]);
    assert_eq!((again.added, again.updated, again.removed), (0, 0, 0));
    let mp3 = lib.track_by_id(&mp3_id).unwrap();
    assert_eq!(mp3.rating, 5);
    assert_eq!(mp3.play_count, 9);
    assert_eq!(mp3.last_played, 12345);
    assert_eq!(mp3.lyrics, "custom lyrics");

    std::fs::remove_file(&wav_path).unwrap();
    let pruned = lib.scan_folders(&[root.to_string_lossy().into_owned()]);
    assert_eq!(pruned.removed, 1);
    assert_eq!(lib.tracks.len(), 1);
    assert!(lib.track_by_id(&wav_id).is_none());

    let root_s = root.to_string_lossy().into_owned();
    lib.remove_folder(&root_s);
    assert_eq!(lib.tracks.len(), 0);
    assert!(lib.folders.is_empty());

    let nested_s = nested.to_string_lossy().into_owned();
    assert_eq!(lib.add_folder(&nested_s).added, 1);
    assert_eq!(lib.folders, vec![nested_s.clone()]);
    assert_eq!(lib.remove_folder(&nested_s).removed, 1);
}

#[test]
fn ratings_playlists_autoplaylists_and_m3u() {
    let sb = Sandbox::new("library-playlists");
    let dir = sb.path("tracks");
    let p1 = dir.join("Aurora - Sun.mp3").to_string_lossy().into_owned();
    let p2 = dir.join("Boreal - Ice.wav").to_string_lossy().into_owned();
    let p3 = dir.join("Cinder - Ash.flac").to_string_lossy().into_owned();
    std::fs::create_dir_all(&dir).unwrap();

    let mut lib = Library {
        tracks: vec![
            synthetic_track(
                &p1,
                "Sun",
                "Aurora Field",
                "Daylight",
                "Ambient",
                2021,
                5,
                125_000,
            ),
            synthetic_track(&p2, "Ice", "Boreal", "Winter", "Jazz", 1998, 3, 240_000),
            synthetic_track(&p3, "Ash", "Cinder", "Embers", "Rock", 2015, 4, 180_000),
        ],
        ..Default::default()
    };
    let (id1, id2, id3) = (track_id(&p1), track_id(&p2), track_id(&p3));

    let rules = AutoPlaylist {
        artist_contains: "aur".into(),
        album_contains: "day".into(),
        genre_contains: "amb".into(),
        title_contains: "su".into(),
        min_rating: 4,
        year_from: 2000,
        year_to: 2025,
    };
    assert!(rules.matches(&lib.tracks[0]));
    assert!(!rules.matches(&lib.tracks[1]));
    let broad = AutoPlaylist {
        min_rating: 4,
        ..Default::default()
    };
    assert!(broad.matches(&lib.tracks[0]));
    assert!(!broad.matches(&lib.tracks[1]));
    assert!(broad.matches(&lib.tracks[2]));

    let pl_id = lib.create_playlist("Road Trip", vec![id1.clone(), id2.clone()]);
    assert!(pl_id.starts_with("pl-"));
    let pl = lib.playlists.iter().find(|p| p.id == pl_id).unwrap();
    assert_eq!(pl.name, "Road Trip");
    assert_eq!(lib.playlist_track_ids(pl), vec![id1.clone(), id2.clone()]);

    let ap_id = lib.create_autoplaylist("Top Rated", rules);
    assert!(ap_id.starts_with("ap-"));
    let ap = lib.playlists.iter().find(|p| p.id == ap_id).unwrap();
    assert_eq!(lib.playlist_track_ids(ap), vec![id1.clone()]);

    let m3u = lib.export_m3u(&[id1.clone(), id2.clone()], "Road Trip");
    assert!(m3u.starts_with("#EXTM3U\n#PLAYLIST:Road Trip\n"));
    assert!(m3u.contains("#EXTINF:125,Aurora Field - Sun\n"));
    assert!(m3u.contains(&p1));
    assert!(m3u.contains(&p2));

    let (name, imported) = lib.import_m3u(&m3u, &dir);
    assert_eq!(name, "Road Trip");
    assert_eq!(imported, vec![id1.clone(), id2.clone()]);
    assert_eq!(lib.tracks.len(), 3);

    let relative = format!("#EXTM3U\n#PLAYLIST:Relative\n{}\n", "Cinder - Ash.flac");
    let (name, ids) = lib.import_m3u(&relative, &dir);
    assert_eq!(name, "Relative");
    assert_eq!(ids, vec![id3.clone()]);

    lib.delete_playlist(&pl_id);
    assert!(!lib.playlists.iter().any(|p| p.id == pl_id));
    assert_eq!(lib.playlists.len(), 1);

    let save_path = sb.path("library.json");
    lib.save(&save_path).unwrap();
    assert_eq!(Library::load(&save_path), lib);
    assert_eq!(Library::path(), sb.path("library.json"));
    assert_eq!(Library::load(&sb.path("missing.json")), Library::default());
    std::fs::write(sb.path("broken.json"), "not json").unwrap();
    assert_eq!(Library::load(&sb.path("broken.json")), Library::default());
}

#[test]
fn organize_path_preview_sorting_and_duration() {
    let track = Track {
        id: "abc".into(),
        path: "/music/source/Hells Bells.mp3".into(),
        title: "Hells Bells".into(),
        artist: "AC/DC: The Band".into(),
        album_artist: "AC/DC".into(),
        album: "Back? in Black".into(),
        genre: "Hard Rock".into(),
        year: 1980,
        track: 3,
        disc: 1,
        duration_ms: 312_000,
        size_bytes: 100,
        rating: 5,
        play_count: 7,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    };
    let template = "<Artist>/<Album>/<Track> - <Title>";
    assert_eq!(
        Library::organize_path(template, &track),
        "AC_DC_ The Band/Back_ in Black/03 - Hells Bells"
    );
    assert_eq!(
        Library::organize_path("<AlbumArtist>/<Year>/<Genre>/<Disc>/<Title>", &track),
        "AC_DC/1980/Hard Rock/1/Hells Bells"
    );

    let lib = Library {
        tracks: vec![
            track.clone(),
            synthetic_track("/music/other/Z.mp3", "Zebra", "", "", "", 1999, 0, 60_000),
        ],
        ..Default::default()
    };
    let pairs = lib.organize_preview(template, &["abc".into(), "missing".into()]);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].0, Path::new(&track.path));
    assert_eq!(
        pairs[0].1,
        Path::new("AC_DC_ The Band/Back_ in Black/03 - Hells Bells.mp3")
    );

    assert_eq!(lib.artists(), vec!["AC/DC: The Band", "Unknown artist"]);
    assert_eq!(lib.albums(), vec!["Back? in Black", "Unknown album"]);
    assert_eq!(lib.genres(), vec!["Hard Rock", "Unknown genre"]);
    assert_eq!(lib.sorted_tracks(SortKey::Year, true)[0].year, 1999);
    assert_eq!(lib.sorted_tracks(SortKey::Year, false)[0].year, 1980);
    assert_eq!(
        lib.sorted_tracks(SortKey::Title, true)[0].display_title(),
        "Hells Bells"
    );
    assert_eq!(lib.sorted_tracks(SortKey::Rating, false)[0].rating, 5);
    assert_eq!(format_duration(0), "0:00");
    assert_eq!(format_duration(65_000), "1:05");
    assert_eq!(format_duration(3_661_000), "1:01:01");
}
