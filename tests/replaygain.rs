use soundgiraffe::replaygain::{
    DEFAULT_TARGET_LUFS, EBU_R128_TARGET_LUFS, analyze_file, analyze_samples, apply_gain,
    integrated_lufs, momentary_lufs, peak_dbfs, replay_gain_db, sample_peak_gain_db,
    short_term_lufs,
};
use std::f32::consts::PI;
use std::fs;
use std::path::PathBuf;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sg-replaygain-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const RATE: u32 = 48_000;

fn sine(amplitude: f32, seconds: f32, channels: u16) -> Vec<f32> {
    let frames = (seconds * RATE as f32) as usize;
    let mut samples = Vec::with_capacity(frames * channels as usize);
    for frame in 0..frames {
        let value = amplitude * (2.0 * PI * 1_000.0 * frame as f32 / RATE as f32).sin();
        for _ in 0..channels {
            samples.push(value);
        }
    }
    samples
}

fn wav_mono(sample_rate: u32, pcm: &[i16]) -> Vec<u8> {
    let data_len = pcm.len() * 2;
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
    for sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

fn assert_close(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual} (tol {tol})"
    );
}

#[test]
fn mono_sine_loudness_scales_with_level() {
    for (db, expected) in [(0.0, -3.01), (-20.0, -23.01), (-40.0, -43.01)] {
        let amplitude = 10f32.powf(db / 20.0);
        let samples = sine(amplitude, 2.0, 1);
        let lufs = integrated_lufs(&samples, 1, RATE).expect("mono sine should have loudness");
        assert_close(lufs, expected, 1.0);
    }
}

#[test]
fn stereo_identical_channels_add_three_db() {
    let mono = sine(0.5, 2.0, 1);
    let stereo = sine(0.5, 2.0, 2);
    let mono_lufs = integrated_lufs(&mono, 1, RATE).unwrap();
    let stereo_lufs = integrated_lufs(&stereo, 2, RATE).unwrap();
    assert_close(stereo_lufs - mono_lufs, 3.0103, 0.1);
}

#[test]
fn silence_has_no_loudness_and_peak_floor() {
    let silence = vec![0.0f32; 2 * RATE as usize];
    assert_eq!(integrated_lufs(&silence, 1, RATE), None);
    assert_eq!(momentary_lufs(&silence, 1, RATE), None);
    assert_eq!(short_term_lufs(&silence, 1, RATE), None);
    assert_eq!(peak_dbfs(&silence), -120.0);

    let report = analyze_samples(&silence, 1, RATE, DEFAULT_TARGET_LUFS);
    assert_eq!(report.integrated_lufs, None);
    assert_eq!(report.track_gain_db, None);
    assert_eq!(report.ebu_gain_db, None);
    assert_eq!(report.peak_dbfs, -120.0);
    assert_eq!(report.track_peak, 0.0);
}

#[test]
fn audio_shorter_than_400_ms_has_no_loudness() {
    let short = sine(1.0, 0.3, 1);
    assert_eq!(integrated_lufs(&short, 1, RATE), None);
    assert_eq!(momentary_lufs(&short, 1, RATE), None);
    assert!(short_term_lufs(&sine(1.0, 2.0, 1), 1, RATE).is_none());
}

#[test]
fn momentary_and_short_term_loudness() {
    let samples = sine(1.0, 3.2, 1);
    let momentary = momentary_lufs(&samples, 1, RATE).unwrap();
    let short_term = short_term_lufs(&samples, 1, RATE).unwrap();
    assert_close(momentary, -3.01, 1.0);
    assert_close(short_term, -3.01, 1.0);
}

#[test]
fn replay_gain_matches_targets_and_clamps() {
    assert_close(
        replay_gain_db(DEFAULT_TARGET_LUFS, DEFAULT_TARGET_LUFS),
        0.0,
        1e-6,
    );
    assert_close(replay_gain_db(-23.0, EBU_R128_TARGET_LUFS), 0.0, 1e-6);
    assert_close(replay_gain_db(-10.0, -18.0), -8.0, 1e-6);
    assert_close(replay_gain_db(-30.0, -18.0), 12.0, 1e-6);
    assert_close(replay_gain_db(-23.0, -18.0), 5.0, 1e-6);
    assert_close(replay_gain_db(-10.0, -23.0), -13.0, 1e-6);
    assert_close(replay_gain_db(-100.0, -18.0), 24.0, 1e-6);
    assert_close(replay_gain_db(10.0, -18.0), -24.0, 1e-6);
    assert_eq!(replay_gain_db(f32::NAN, -18.0), 0.0);
}

#[test]
fn sample_peak_gain_moves_peak_to_target() {
    assert_close(sample_peak_gain_db(-1.0, -1.0), 0.0, 1e-6);
    assert_close(sample_peak_gain_db(-3.0, -1.0), 2.0, 1e-6);
    assert_close(sample_peak_gain_db(0.0, -1.0), -1.0, 1e-6);
    assert_close(sample_peak_gain_db(-120.0, -1.0), 24.0, 1e-6);
}

#[test]
fn full_scale_sine_report_peaks_and_gains() {
    let samples = sine(1.0, 2.0, 1);
    let report = analyze_samples(&samples, 1, RATE, DEFAULT_TARGET_LUFS);
    let lufs = report.integrated_lufs.unwrap();
    assert_close(lufs, -3.01, 1.0);
    assert_close(report.peak_dbfs, 0.0, 0.01);
    assert_close(report.track_peak, 1.0, 1e-4);
    let track = report.track_gain_db.unwrap();
    let ebu = report.ebu_gain_db.unwrap();
    assert_close(track, replay_gain_db(lufs, DEFAULT_TARGET_LUFS), 1e-6);
    assert_close(ebu, replay_gain_db(lufs, EBU_R128_TARGET_LUFS), 1e-6);
    assert_close(track, -15.0, 1.0);
    assert_close(ebu, -20.0, 1.0);
}

#[test]
fn peak_dbfs_measures_absolute_sample_peak() {
    assert_close(peak_dbfs(&[0.5, -0.5, 0.25]), 20.0 * 0.5f32.log10(), 1e-4);
    assert_close(peak_dbfs(&[-1.0]), 0.0, 1e-6);
    assert_eq!(peak_dbfs(&[]), -120.0);
    assert_eq!(peak_dbfs(&[f32::NAN, f32::INFINITY]), -120.0);
}

#[test]
fn apply_gain_scales_and_limits() {
    let mut samples = vec![0.5_f32, -0.5, 0.0];
    apply_gain(&mut samples, -6.0);
    assert_close(samples[0], 0.5 * 10f32.powf(-6.0 / 20.0), 1e-6);
    assert_close(samples[1], -0.5 * 10f32.powf(-6.0 / 20.0), 1e-6);
    assert_eq!(samples[2], 0.0);

    let mut loud = vec![0.8_f32, -0.8, 0.01, f32::NAN];
    apply_gain(&mut loud, 12.0);
    assert_eq!(loud[0], 1.0);
    assert_eq!(loud[1], -1.0);
    assert!(loud[2] > 0.0 && loud[2] <= 1.0);
    assert_eq!(loud[3], 0.0);

    let mut untouched = vec![0.25_f32, -0.25];
    apply_gain(&mut untouched, f32::NAN);
    assert_eq!(untouched, vec![0.25, -0.25]);
}

#[test]
fn analyze_file_reads_synthetic_wav() {
    let dir = TempDir::new("wav");
    let path = dir.path("sine.wav");
    let sample_rate = 44_100;
    let frames = sample_rate as usize * 2;
    let amplitude = 0.5_f32;
    let pcm: Vec<i16> = (0..frames)
        .map(|frame| {
            let value = amplitude * (2.0 * PI * 1_000.0 * frame as f32 / sample_rate as f32).sin();
            (value * f32::from(i16::MAX)).round() as i16
        })
        .collect();
    fs::write(&path, wav_mono(sample_rate, &pcm)).unwrap();

    let report = analyze_file(&path, DEFAULT_TARGET_LUFS).unwrap();
    let lufs = report.integrated_lufs.expect("wav should have loudness");
    assert_close(lufs, -9.01, 1.0);
    assert_close(report.peak_dbfs, -6.02, 0.05);
    assert_close(report.track_peak, 0.5, 0.001);
    assert_close(
        report.track_gain_db.unwrap(),
        replay_gain_db(lufs, DEFAULT_TARGET_LUFS),
        1e-6,
    );
    assert_close(
        report.ebu_gain_db.unwrap(),
        replay_gain_db(lufs, EBU_R128_TARGET_LUFS),
        1e-6,
    );

    let missing = analyze_file(&dir.path("missing.wav"), DEFAULT_TARGET_LUFS);
    assert!(missing.is_err());
}
