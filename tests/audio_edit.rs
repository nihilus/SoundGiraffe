use soundgiraffe::audio_edit::{EditOp, apply_chain, apply_edit, decode_samples, render_to_file};
use std::fs;
use std::path::PathBuf;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sg-audio-edit-{tag}-{}", std::process::id()));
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

fn assert_close(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual} (tol {tol})"
    );
}

#[test]
fn fade_in_and_fade_out_envelopes_are_monotonic() {
    let mut fade_in = vec![1.0_f32; 100];
    apply_edit(&mut fade_in, 1, 1000, &EditOp::FadeIn { ms: 50 }).unwrap();
    assert_eq!(fade_in[0], 0.0);
    assert_eq!(fade_in[50], 1.0);
    assert_eq!(fade_in[99], 1.0);
    for pair in fade_in[..50].windows(2) {
        assert!(pair[0] < pair[1], "fade in not increasing: {pair:?}");
    }

    let mut fade_out = vec![1.0_f32; 100];
    apply_edit(&mut fade_out, 1, 1000, &EditOp::FadeOut { ms: 50 }).unwrap();
    assert_eq!(fade_out[49], 1.0);
    assert_eq!(fade_out[99], 0.0);
    for pair in fade_out[50..].windows(2) {
        assert!(pair[0] > pair[1], "fade out not decreasing: {pair:?}");
    }

    let mut stereo = vec![1.0_f32; 20];
    apply_edit(&mut stereo, 2, 1000, &EditOp::FadeIn { ms: 5 }).unwrap();
    assert_eq!(stereo[0], 0.0);
    assert_eq!(stereo[1], 0.0);
    assert_eq!(stereo[8], stereo[9]);
    assert_eq!(stereo[8], 0.8);
}

#[test]
fn normalize_peak_to_target_dbfs() {
    let mut samples = vec![0.25_f32, -0.5, 0.125, -0.25];
    apply_edit(
        &mut samples,
        1,
        44_100,
        &EditOp::Normalize { target_dbfs: -6.0 },
    )
    .unwrap();
    let target = 10f32.powf(-6.0 / 20.0);
    let peak = samples.iter().fold(0.0_f32, |p, &s| p.max(s.abs()));
    assert_close(peak, target, 1e-5);
    assert_close(samples[0], target * 0.5, 1e-5);
    assert_close(samples[2], target * 0.25, 1e-5);

    let mut silence = vec![0.0_f32; 8];
    apply_edit(
        &mut silence,
        2,
        44_100,
        &EditOp::Normalize { target_dbfs: -1.0 },
    )
    .unwrap();
    assert!(silence.iter().all(|&s| s == 0.0));
    assert!(
        apply_edit(
            &mut silence,
            1,
            44_100,
            &EditOp::Normalize {
                target_dbfs: f32::NAN
            },
        )
        .is_err()
    );
}

#[test]
fn reverse_preserves_stereo_frames() {
    let mut samples = vec![0.1_f32, -0.2, 0.3, -0.4, 0.5, -0.6, 0.7, -0.8];
    apply_edit(&mut samples, 2, 44_100, &EditOp::Reverse).unwrap();
    assert_eq!(samples, vec![0.7, -0.8, 0.5, -0.6, 0.3, -0.4, 0.1, -0.2]);

    let mut odd = vec![1.0_f32, 2.0, 3.0, 4.0, 5.0];
    apply_edit(&mut odd, 1, 44_100, &EditOp::Reverse).unwrap();
    assert_eq!(odd, vec![5.0, 4.0, 3.0, 2.0, 1.0]);
}

#[test]
fn trim_is_frame_aligned() {
    let mut samples: Vec<f32> = (0..20).map(|i| i as f32).collect();
    apply_edit(
        &mut samples,
        2,
        1000,
        &EditOp::Trim {
            start_ms: 2,
            end_ms: 5,
        },
    )
    .unwrap();
    assert_eq!(
        samples,
        vec![
            0.0, 0.0, 0.0, 0.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0
        ]
    );
}

#[test]
fn gain_scales_amplitude() {
    let mut samples = vec![0.2_f32, -0.4, 0.8];
    apply_edit(&mut samples, 1, 44_100, &EditOp::Gain { db: 6.0 }).unwrap();
    let factor = 10f32.powf(6.0 / 20.0);
    assert_close(samples[0], 0.2 * factor, 1e-5);
    assert_close(samples[1], -0.4 * factor, 1e-5);
    assert_close(samples[2], 0.8 * factor, 1e-5);

    apply_edit(&mut samples, 1, 44_100, &EditOp::Gain { db: -6.0 }).unwrap();
    assert_close(samples[0], 0.2, 1e-5);
    assert_close(samples[2], 0.8, 1e-5);

    assert!(apply_edit(&mut samples, 1, 44_100, &EditOp::Gain { db: f32::INFINITY }).is_err());
}

#[test]
fn silence_region_zeroes_only_selected_frames() {
    let mut samples = vec![1.0_f32; 20];
    apply_edit(
        &mut samples,
        2,
        1000,
        &EditOp::Silence {
            start_ms: 3,
            end_ms: 6,
        },
    )
    .unwrap();
    for frame in 0..10 {
        let expected = if (3..6).contains(&frame) { 0.0 } else { 1.0 };
        assert_close(samples[frame * 2], expected, 1e-6);
        assert_close(samples[frame * 2 + 1], expected, 1e-6);
    }
}

#[test]
fn invalid_bounds_clamp_and_errors() {
    let mut samples = vec![1.0_f32; 10];

    apply_edit(&mut samples, 1, 1000, &EditOp::FadeIn { ms: u32::MAX }).unwrap();
    assert_eq!(samples[0], 0.0);
    for pair in samples.windows(2) {
        assert!(pair[0] < pair[1]);
    }

    apply_edit(&mut samples, 1, 1000, &EditOp::FadeOut { ms: u32::MAX }).unwrap();
    assert_eq!(samples[9], 0.0);

    let mut clamped = vec![1.0_f32; 10];
    apply_edit(
        &mut clamped,
        1,
        1000,
        &EditOp::Trim {
            start_ms: 7,
            end_ms: u64::MAX,
        },
    )
    .unwrap();
    assert_eq!(&clamped[..7], &[0.0; 7]);
    assert_eq!(&clamped[7..], &[1.0; 3]);

    let mut inverted = vec![1.0_f32; 10];
    apply_edit(
        &mut inverted,
        1,
        1000,
        &EditOp::Trim {
            start_ms: 8,
            end_ms: 2,
        },
    )
    .unwrap();
    assert!(inverted.iter().all(|&s| s == 0.0));

    let mut silence = vec![1.0_f32; 10];
    apply_edit(
        &mut silence,
        1,
        1000,
        &EditOp::Silence {
            start_ms: 8,
            end_ms: 2,
        },
    )
    .unwrap();
    assert_eq!(silence, vec![1.0; 10]);

    assert!(apply_edit(&mut samples, 0, 1000, &EditOp::Reverse).is_err());
    assert!(apply_edit(&mut samples, 1, 0, &EditOp::Reverse).is_err());
    let mut misaligned = vec![1.0_f32; 5];
    assert!(apply_edit(&mut misaligned, 2, 1000, &EditOp::Reverse).is_err());
    let mut chained = vec![1.0_f32; 4];
    assert!(
        apply_chain(
            &mut chained,
            1,
            1000,
            &[
                EditOp::Gain { db: -6.0 },
                EditOp::Silence {
                    start_ms: 0,
                    end_ms: 2,
                },
            ],
        )
        .is_ok()
    );
    assert_eq!(&chained[..2], &[0.0, 0.0]);
    assert_close(chained[2], 10f32.powf(-6.0 / 20.0), 1e-5);
}

#[test]
fn decode_samples_synthetic_wav() {
    let dir = TempDir::new("decode");
    let path = dir.path("stereo.wav");
    let pcm: Vec<i16> = (0..16)
        .map(|i| if i % 2 == 0 { 8000 } else { -4000 })
        .collect();
    fs::write(&path, wav_bytes(8000, 2, &pcm)).unwrap();

    let (samples, channels, sample_rate) = decode_samples(&path, 32_000_000).unwrap();
    assert_eq!(channels, 2);
    assert_eq!(sample_rate, 8000);
    assert_eq!(samples.len(), pcm.len());
    for (i, &raw) in pcm.iter().enumerate() {
        assert_close(samples[i], raw as f32 / 32768.0, 1e-5);
    }

    let (capped, _, _) = decode_samples(&path, 5).unwrap();
    assert_eq!(capped.len(), 4);

    assert!(decode_samples(&dir.path("missing.wav"), 1000).is_err());
}

#[test]
fn render_to_file_round_trip_wav() {
    let dir = TempDir::new("render");
    let path = dir.path("rendered.wav");
    let original = vec![0.0_f32, 0.25, -0.5, 0.75, -0.75, 0.5, -0.25, 0.0];

    let out = render_to_file(&original, 2, 44_100, &path).unwrap();
    assert_eq!(out, path);
    let (decoded, channels, sample_rate) = decode_samples(&path, 32_000_000).unwrap();
    assert_eq!(channels, 2);
    assert_eq!(sample_rate, 44_100);
    assert_eq!(decoded.len(), original.len());
    for (actual, expected) in decoded.iter().zip(original.iter()) {
        assert_close(*actual, *expected, 1e-4);
    }

    assert!(render_to_file(&original, 2, 44_100, &dir.path("out.txt")).is_err());
    assert!(render_to_file(&original, 0, 44_100, &dir.path("bad.wav")).is_err());
}
