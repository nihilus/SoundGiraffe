mod common;

use common::Sandbox;
use soundgiraffe::audio_edit::decode_samples;
use soundgiraffe::fx::FxConfig;
use soundgiraffe::multitrack::{
    MAX_MIXDOWN_BYTES, MAX_MIXDOWN_MS, MultitrackSession, SESSION_FORMAT, SESSION_VERSION,
    TrackClip, TrackLane, render_mixdown,
};
use std::fs;
use std::path::{Path, PathBuf};

fn wav_bytes(sample_rate: u32, channels: u16, pcm: &[i16]) -> Vec<u8> {
    let data_len = pcm.len() * 2;
    let block_align = channels * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * block_align as u32).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

fn write_wav(path: &Path, sample_rate: u32, channels: u16, pcm: &[i16]) -> PathBuf {
    fs::write(path, wav_bytes(sample_rate, channels, pcm)).unwrap();
    path.to_path_buf()
}

fn assert_close(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual} (tol {tol})"
    );
}

fn clip(path: &Path, offset_ms: u64, gain_db: f32) -> TrackClip {
    TrackClip {
        path: path.display().to_string(),
        offset_ms,
        start_ms: 0,
        end_ms: None,
        gain_db,
    }
}

#[test]
fn session_save_load_round_trip() {
    let sb = Sandbox::new("multitrack-save");
    let mut session = MultitrackSession::new("Studio Take");
    assert_eq!(session.format, SESSION_FORMAT);
    assert_eq!(session.version, SESSION_VERSION);
    assert_eq!(session.sample_rate, 44_100);
    assert_eq!(session.tempo_bpm, 120.0);
    assert_eq!(session.time_signature, (4, 4));
    session.loop_start_ms = 1_000;
    session.loop_end_ms = 8_000;
    session.master_fx = FxConfig::preset("Warm Master").unwrap();

    let mut lead = TrackLane::new("t1", "Lead");
    lead.color = "#ff8800".to_string();
    lead.gain_db = -2.5;
    lead.pan = 0.25;
    lead.clips.push(TrackClip {
        path: "/audio/lead.wav".to_string(),
        offset_ms: 500,
        start_ms: 100,
        end_ms: Some(2_400),
        gain_db: -3.0,
    });
    let mut drums = TrackLane::new("t2", "Drums");
    drums.muted = true;
    drums.solo = true;
    drums.gain_db = 1.0;
    drums.pan = -0.5;
    drums
        .clips
        .push(clip(Path::new("/audio/drums.wav"), 0, 0.0));
    session.tracks.push(lead);
    session.tracks.push(drums);

    let expected_path = sb.path("sessions/Studio Take.sgsession");
    session.save().unwrap();
    assert_eq!(session.path().unwrap(), expected_path);
    assert!(expected_path.is_file());

    assert_eq!(MultitrackSession::load("Studio Take").unwrap(), session);
    assert_eq!(
        MultitrackSession::load("Studio Take.sgsession").unwrap(),
        session
    );
    assert_eq!(MultitrackSession::load(&expected_path).unwrap(), session);
    assert_eq!(
        MultitrackSession::load_path(&expected_path).unwrap(),
        session
    );

    let mut bad = session.clone();
    bad.version = SESSION_VERSION + 1;
    let bad_path = sb.path("sessions/future.sgsession");
    bad.save_path(&bad_path).unwrap();
    let err = MultitrackSession::load_path(&bad_path).unwrap_err();
    assert!(err.contains("version"), "{err}");

    let mut bad_format = session.clone();
    bad_format.format = "other-app".to_string();
    let bad_format_path = sb.path("sessions/other.sgsession");
    bad_format.save_path(&bad_format_path).unwrap();
    let err = MultitrackSession::load_path(&bad_format_path).unwrap_err();
    assert!(err.contains("format"), "{err}");

    let mut bad_name = session.clone();
    bad_name.name = "../escape".to_string();
    assert!(bad_name.save().is_err());
}

#[test]
fn active_tracks_solo_mute_rules() {
    let mut session = MultitrackSession::new("Rules");
    session.tracks.push(TrackLane::new("a", "A"));
    let mut b = TrackLane::new("b", "B");
    b.muted = true;
    session.tracks.push(b);
    let mut c = TrackLane::new("c", "C");
    c.solo = true;
    session.tracks.push(c);
    let mut d = TrackLane::new("d", "D");
    d.solo = true;
    d.muted = true;
    session.tracks.push(d);

    let names: Vec<&str> = session
        .active_tracks()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names, vec!["C"]);

    session.tracks[0].solo = true;
    let names: Vec<&str> = session
        .active_tracks()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names, vec!["A", "C"]);

    session.tracks[2].solo = false;
    let names: Vec<&str> = session
        .active_tracks()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names, vec!["A"]);
}

#[test]
fn render_mixdown_places_clips_and_applies_gain_pan() {
    let sb = Sandbox::new("multitrack-mix");
    let mono_path = write_wav(
        &sb.path("mono.wav"),
        8_000,
        1,
        &vec![16_384; 24], // 3 ms of 0.5
    );
    let stereo_path = write_wav(
        &sb.path("stereo.wav"),
        8_000,
        2,
        &[8_192_i16, -4_096].repeat(16), // 2 ms of L=0.25, R=-0.125
    );

    let mut session = MultitrackSession::new("Placement");
    session.sample_rate = 8_000;

    let mut mono_track = TrackLane::new("t1", "Mono");
    mono_track.gain_db = -3.0;
    mono_track.pan = -1.0;
    mono_track.clips.push(TrackClip {
        gain_db: -3.0,
        ..clip(&mono_path, 10, 0.0)
    });
    session.tracks.push(mono_track);

    let mut stereo_track = TrackLane::new("t2", "Stereo");
    stereo_track.gain_db = 0.0;
    stereo_track.pan = 1.0;
    stereo_track.clips.push(TrackClip {
        gain_db: 6.0,
        ..clip(&stereo_path, 20, 0.0)
    });
    session.tracks.push(stereo_track);

    assert_eq!(session.duration_ms(), 22);
    let out_path = sb.path("mix.wav");
    let report = render_mixdown(&session, &out_path).unwrap();
    assert_eq!(report.path, out_path);
    assert_eq!(report.frames, 176);
    assert_eq!(report.channels, 2);
    assert_eq!(report.sample_rate, 8_000);
    assert_eq!(report.duration_ms, 22);
    assert_eq!(report.clips_rendered, 2);
    assert!(report.bytes > 44);

    let bytes = fs::read(&out_path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 24);

    let (mixed, channels, rate) = decode_samples(&out_path, 32_000_000).unwrap();
    assert_eq!(channels, 2);
    assert_eq!(rate, 8_000);
    assert_eq!(mixed.len(), 176 * 2);

    let sqrt2 = std::f32::consts::SQRT_2;
    let expected_l = 0.5 * 10f32.powf(-6.0 / 20.0) * sqrt2;
    let expected_r = -0.125 * 10f32.powf(6.0 / 20.0) * sqrt2;
    assert_close(report.peak, expected_l, 1e-4);
    for frame in 0..176 {
        let (l, r) = (mixed[frame * 2], mixed[frame * 2 + 1]);
        if (80..104).contains(&frame) {
            assert_close(l, expected_l, 1e-4);
            assert_close(r, 0.0, 1e-5);
        } else if (160..176).contains(&frame) {
            assert_close(l, 0.0, 1e-5);
            assert_close(r, expected_r, 1e-4);
        } else {
            assert_close(l, 0.0, 1e-5);
            assert_close(r, 0.0, 1e-5);
        }
    }
}

#[test]
fn render_mixdown_trim_resamples_mono_to_centre() {
    let sb = Sandbox::new("multitrack-trim");
    let src = write_wav(&sb.path("constant.wav"), 8_000, 1, &vec![8_192; 16]);

    let mut session = MultitrackSession::new("Trim");
    session.sample_rate = 16_000;
    let mut track = TrackLane::new("t1", "Constant");
    track.clips.push(TrackClip {
        path: src.display().to_string(),
        offset_ms: 5,
        start_ms: 0,
        end_ms: Some(1),
        gain_db: 0.0,
    });
    session.tracks.push(track);
    assert_eq!(session.duration_ms(), 6);

    let out_path = sb.path("trim.wav");
    let report = render_mixdown(&session, &out_path).unwrap();
    assert_eq!(report.frames, 96);
    let (mixed, channels, rate) = decode_samples(&out_path, 32_000_000).unwrap();
    assert_eq!((channels, rate), (2, 16_000));
    for frame in 0..96 {
        let (l, r) = (mixed[frame * 2], mixed[frame * 2 + 1]);
        if (80..96).contains(&frame) {
            assert_close(l, 0.25, 1e-4);
            assert_close(r, 0.25, 1e-4);
        } else {
            assert_close(l, 0.0, 1e-5);
            assert_close(r, 0.0, 1e-5);
        }
    }
}

#[test]
fn render_mixdown_mute_solo_and_soft_limiter() {
    let sb = Sandbox::new("multitrack-limiter");
    let hot = write_wav(&sb.path("hot.wav"), 8_000, 1, &vec![16_384; 8]);
    let quiet = write_wav(&sb.path("quiet.wav"), 8_000, 1, &vec![-16_384; 8]);

    let mut session = MultitrackSession::new("Levels");
    session.sample_rate = 8_000;
    let mut a = TrackLane::new("a", "Hot");
    a.gain_db = 12.0;
    a.clips.push(clip(&hot, 0, 0.0));
    let mut b = TrackLane::new("b", "Quiet");
    b.clips.push(clip(&quiet, 0, 0.0));
    session.tracks.push(a);
    session.tracks.push(b);

    let out_path = sb.path("hot-mix.wav");
    let report = render_mixdown(&session, &out_path).unwrap();
    assert!(
        report.peak > 0.85 && report.peak <= 1.0,
        "peak {}",
        report.peak
    );
    let (mixed, _, _) = decode_samples(&out_path, 32_000_000).unwrap();
    assert_close(mixed[0], report.peak, 1e-4);

    session.tracks[0].muted = true;
    render_mixdown(&session, &out_path).unwrap();
    let (mixed, _, _) = decode_samples(&out_path, 32_000_000).unwrap();
    assert_close(mixed[0], -0.5, 1e-4);
    assert_close(mixed[1], -0.5, 1e-4);

    session.tracks[0].muted = false;
    session.tracks[1].solo = true;
    render_mixdown(&session, &out_path).unwrap();
    let (mixed, _, _) = decode_samples(&out_path, 32_000_000).unwrap();
    assert_close(mixed[0], -0.5, 1e-4);
    assert_close(mixed[1], -0.5, 1e-4);
}

#[test]
fn render_mixdown_enforces_duration_and_buffer_bounds() {
    let sb = Sandbox::new("multitrack-bounds");
    let mut session = MultitrackSession::new("Too Long");
    session.sample_rate = 8_000;
    let mut track = TrackLane::new("t1", "Long");
    track.clips.push(TrackClip {
        path: sb.path("unused.wav").display().to_string(),
        offset_ms: MAX_MIXDOWN_MS + 1,
        start_ms: 0,
        end_ms: Some(1),
        gain_db: 0.0,
    });
    session.tracks.push(track);
    let err = render_mixdown(&session, &sb.path("long.wav")).unwrap_err();
    assert!(err.contains("duration"), "{err}");
    assert!(err.contains(&MAX_MIXDOWN_MS.to_string()), "{err}");

    let mut heavy = MultitrackSession::new("Too Big");
    heavy.sample_rate = 44_100;
    let mut track = TrackLane::new("t1", "Heavy");
    track.clips.push(TrackClip {
        path: sb.path("unused.wav").display().to_string(),
        offset_ms: 400_000,
        start_ms: 0,
        end_ms: Some(1),
        gain_db: 0.0,
    });
    heavy.tracks.push(track);
    let err = render_mixdown(&heavy, &sb.path("heavy.wav")).unwrap_err();
    assert!(err.contains("limit"), "{err}");
    assert!(err.contains(&MAX_MIXDOWN_BYTES.to_string()), "{err}");
    assert!(!sb.path("heavy.wav").exists());
}

#[test]
fn render_mixdown_reports_missing_clip() {
    let sb = Sandbox::new("multitrack-missing");
    let missing = sb.path("does-not-exist.wav");
    let mut session = MultitrackSession::new("Missing");
    session.sample_rate = 8_000;
    let mut track = TrackLane::new("t1", "Vocal");
    track.clips.push(clip(&missing, 0, 0.0));
    session.tracks.push(track);

    let err = render_mixdown(&session, &sb.path("out.wav")).unwrap_err();
    assert!(err.contains("Vocal"), "{err}");
    assert!(err.contains("does-not-exist.wav"), "{err}");
    assert!(!sb.path("out.wav").exists());
}
