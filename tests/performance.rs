mod common;

use common::Sandbox;
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};
use soundgiraffe::dsp::{Analyser, MixerConfig, MixerSource, SCOPE_SAMPLES, SPECTRUM_BARS};
use soundgiraffe::library::{Library, Playlist, SortKey, Track, track_id};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const COUNT: usize = 200;
const BUDGET: Duration = Duration::from_secs(15);

fn check_budget(label: &str, elapsed: Duration) {
    println!("[perf] {label}: {elapsed:?}");
    assert!(
        elapsed < BUDGET,
        "{label} took {elapsed:?}, exceeding the {}-second budget",
        BUDGET.as_secs()
    );
}

/// 16-bit mono PCM WAV with `samples` frames of silence.
fn wav_bytes(sample_rate: u32, samples: u16) -> Vec<u8> {
    let data_len = usize::from(samples) * 2;
    let mut out = Vec::with_capacity(44 + data_len);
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

fn make_library(count: usize) -> Library {
    let artists = [
        "Aurora Field",
        "Blue Heron",
        "Cobalt Sky",
        "Delta V",
        "Echo Ridge",
    ];
    let genres = ["Rock", "Jazz", "Electronic", "Classical", "Pop"];
    let mut tracks = Vec::with_capacity(count);
    for i in 0..count {
        let path = format!("/music/{:02}/track_{i:03}.wav", i % 10);
        tracks.push(Track {
            id: track_id(&path),
            path,
            title: format!("Title {i:03}"),
            artist: artists[i % artists.len()].to_string(),
            album_artist: String::new(),
            album: format!("Album {:02}", i / 20),
            genre: genres[i % genres.len()].to_string(),
            year: 1990 + (i % 35) as u32,
            track: (i % 12 + 1) as u32,
            disc: 1,
            duration_ms: 30_000 + (i as u64) * 100,
            size_bytes: 1024,
            rating: (i % 6) as u8,
            play_count: (i % 17) as u32,
            last_played: if i % 3 == 0 {
                1_700_000_000 + i as u64
            } else {
                0
            },
            lyrics: String::new(),
            comment: String::new(),
            cover_path: None,
        });
    }
    let ids: Vec<String> = tracks.iter().take(50).map(|t| t.id.clone()).collect();
    Library {
        tracks,
        playlists: vec![Playlist {
            id: "pl-perf".to_string(),
            name: "Test Mix".to_string(),
            track_ids: ids,
            auto: None,
        }],
        folders: vec!["/music".to_string()],
    }
}

#[test]
fn scan_200_synthetic_wav_files() {
    let sb = Sandbox::new("perf-scan");
    let root = sb.path("music");
    let wav = wav_bytes(8_000, 800);
    for i in 0..COUNT {
        let dir = root.join(format!("artist_{:02}", i % 10));
        std::fs::create_dir_all(&dir).expect("create artist dir");
        std::fs::write(dir.join(format!("track_{i:03}.wav")), &wav).expect("write WAV");
    }
    let folder = root.to_string_lossy().into_owned();
    let mut lib = Library::default();

    let start = Instant::now();
    let report = lib.scan_folders(&[folder.clone()]);
    check_budget("scan 200 WAV files", start.elapsed());

    assert_eq!(report.added, COUNT);
    assert_eq!(report.updated, 0);
    assert_eq!(report.removed, 0);
    assert!(report.errors.is_empty(), "scan errors: {:?}", report.errors);
    assert_eq!(lib.tracks.len(), COUNT);
    let ids: HashSet<&str> = lib.tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), COUNT, "track ids must be unique");
    assert!(
        lib.tracks
            .iter()
            .all(|t| t.path.ends_with(".wav") && t.duration_ms > 0)
    );
    assert!(
        lib.tracks.windows(2).all(|w| w[0].path <= w[1].path),
        "scan results sorted by path"
    );

    let start = Instant::now();
    let rescan = lib.scan_folders(&[folder]);
    check_budget("rescan 200 WAV files", start.elapsed());
    assert_eq!(rescan.added, 0);
    assert_eq!(rescan.updated, 0);
    assert_eq!(rescan.removed, 0);
    assert_eq!(lib.tracks.len(), COUNT);
}

#[test]
fn repeated_sorted_tracks_and_search_over_200_tracks() {
    let _sb = Sandbox::new("perf-sort");
    let lib = make_library(COUNT);
    assert_eq!(lib.tracks.len(), COUNT);

    let keys = [
        SortKey::Title,
        SortKey::Artist,
        SortKey::Album,
        SortKey::Genre,
        SortKey::Year,
        SortKey::Rating,
        SortKey::Duration,
        SortKey::PlayCount,
        SortKey::Path,
    ];

    let start = Instant::now();
    for _ in 0..10 {
        for &key in &keys {
            for &ascending in &[true, false] {
                let sorted = lib.sorted_tracks(key, ascending);
                assert_eq!(sorted.len(), COUNT);
            }
        }
    }
    let titles = lib.sorted_tracks(SortKey::Title, true);
    assert_eq!(titles.first().unwrap().display_title(), "Title 000");
    assert_eq!(titles.last().unwrap().display_title(), "Title 199");
    check_budget("180 sorts over 200 tracks", start.elapsed());

    let queries = [
        "",
        "rock",
        "Aurora Field",
        "Album 05",
        "Title 1",
        "no-such-track",
    ];
    let start = Instant::now();
    for _ in 0..20 {
        for &query in &queries {
            let matches: Vec<&Track> = lib
                .sorted_tracks(SortKey::Title, true)
                .into_iter()
                .filter(|t| t.matches(query))
                .collect();
            if query.is_empty() {
                assert_eq!(matches.len(), COUNT);
            } else if query == "no-such-track" {
                assert!(matches.is_empty());
            } else {
                assert!(!matches.is_empty(), "expected matches for '{query}'");
            }
        }
    }
    check_budget("120 sorted search passes over 200 tracks", start.elapsed());
}

#[test]
fn dsp_100k_samples_through_mixer_source() {
    let samples: Vec<f32> = (0..100_000)
        .map(|i| 0.35 * (i as f32 * 0.017).sin())
        .collect();
    let src = SamplesBuffer::new(
        ChannelCount::new(2).unwrap(),
        SampleRate::new(44_100).unwrap(),
        samples,
    );
    let cfg = MixerConfig {
        eq_enabled: true,
        eq_bands: MixerConfig::preset("rock").unwrap(),
        preamp_db: -3.0,
        balance: 0.2,
        crossfade_secs: 1,
        ..MixerConfig::default()
    };
    let analyser = Analyser::new();
    let mixer = MixerSource::new(src, &cfg, analyser.clone());
    assert_eq!(mixer.channels().get(), 2);
    assert_eq!(mixer.sample_rate().get(), 44_100);

    let start = Instant::now();
    let out: Vec<f32> = mixer.collect();
    check_budget("100k samples through MixerSource", start.elapsed());

    assert_eq!(out.len(), 100_000);
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(out.iter().any(|s| s.abs() > 0.001));
    assert!(analyser.peak_level() > 0.0);
    assert_eq!(analyser.bands().len(), SPECTRUM_BARS);
    assert_eq!(analyser.waveform().len(), SCOPE_SAMPLES);
    assert!(analyser.bands().iter().any(|&b| b > 0.0));
    assert!(analyser.waveform().iter().any(|&s| s.abs() > 0.001));
}

#[test]
fn json_save_load_200_track_library() {
    let sb = Sandbox::new("perf-json");
    let lib = make_library(COUNT);
    let path = sb.path("library.json");

    let start = Instant::now();
    lib.save(&path).expect("save library");
    check_budget("save 200-track library JSON", start.elapsed());
    assert!(path.is_file());

    let start = Instant::now();
    let loaded = Library::load(&path);
    check_budget("load 200-track library JSON", start.elapsed());
    assert_eq!(loaded, lib);
    assert_eq!(loaded.tracks.len(), COUNT);

    let start = Instant::now();
    for _ in 0..4 {
        lib.save(&path).expect("save library");
        assert_eq!(Library::load(&path), lib);
    }
    check_budget("4 additional save/load cycles", start.elapsed());
}
