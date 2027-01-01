use soundgiraffe::waveform::{
    LoopRegion, analyze_file, analyze_samples, ms_to_pixel, peak_dbfs, pixel_to_ms, timecode,
};
use std::fs::{self, File};
use std::path::PathBuf;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sg-waveform-{tag}-{}", std::process::id()));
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

#[test]
fn analyze_samples_sine_envelope() {
    let rate = 1000;
    let samples: Vec<f32> = (0..8000)
        .map(|i| (2.0 * std::f32::consts::PI * i as f32 / 1000.0).sin())
        .collect();
    let peaks = analyze_samples(&samples, 8, rate);
    assert_eq!(peaks.sample_rate, rate);
    assert_eq!(peaks.channels, 1);
    assert_eq!(peaks.buckets.len(), 8);
    assert_eq!(peaks.duration_ms, 8000);
    for &(min, max) in &peaks.buckets {
        assert!((min + 1.0).abs() < 1e-4, "min {min}");
        assert!((max - 1.0).abs() < 1e-4, "max {max}");
        assert!(min <= max);
    }
}

#[test]
fn analyze_samples_square_and_edge_cases() {
    let samples: Vec<f32> = (0..400)
        .map(|i| if (i / 25) % 2 == 0 { 0.75 } else { -0.75 })
        .collect();
    let peaks = analyze_samples(&samples, 4, 1000);
    assert_eq!(peaks.buckets, vec![(-0.75, 0.75); 4]);
    assert_eq!(peaks.duration_ms, 400);
    assert_eq!(
        analyze_samples(&samples, 0, 1000).buckets,
        vec![(-0.75, 0.75)]
    );

    let sparse = analyze_samples(&[0.2, -0.4, 0.6], 5, 1000);
    assert_eq!(sparse.buckets.len(), 5);
    assert_eq!(sparse.buckets[0], (0.2, 0.2));
    assert_eq!(sparse.buckets[2], (-0.4, -0.4));
    assert_eq!(sparse.buckets[4], (0.6, 0.6));
    assert_eq!(sparse.buckets[1], (0.0, 0.0));
    assert_eq!(sparse.buckets[3], (0.0, 0.0));
    assert_eq!(sparse.duration_ms, 3);

    assert_eq!(analyze_samples(&[], 3, 8000).buckets, vec![(0.0, 0.0); 3]);
    let with_nan = analyze_samples(&[f32::NAN, 0.25, f32::INFINITY, -0.5], 1, 1000);
    assert_eq!(with_nan.buckets, vec![(-0.5, 0.25)]);
}

#[test]
fn pixel_ms_round_trip_at_zoom_1_and_4() {
    let width = 800.0;
    let duration = 10_000;
    for zoom in [1.0, 4.0] {
        for scroll in [0, 1000] {
            let visible = duration as f64 / zoom as f64;
            let positions = [
                scroll,
                (scroll as f64 + visible * 0.25) as u64,
                (scroll as f64 + visible * 0.5) as u64,
            ];
            for ms in positions {
                let x = ms_to_pixel(ms, width, zoom, scroll, duration);
                assert!((0.0..=width).contains(&x));
                assert_eq!(
                    pixel_to_ms(x, width, zoom, scroll, duration),
                    ms,
                    "zoom {zoom} scroll {scroll} ms {ms}"
                );
            }
        }
    }
    assert_eq!(ms_to_pixel(2500, width, 1.0, 0, duration), 200.0);
    assert_eq!(ms_to_pixel(2500, width, 4.0, 0, duration), 800.0);
    assert_eq!(pixel_to_ms(-50.0, width, 1.0, 0, duration), 0);
    assert_eq!(pixel_to_ms(900.0, width, 1.0, 0, duration), duration);
    assert_eq!(ms_to_pixel(0, width, 4.0, 5000, duration), 0.0);
    assert_eq!(ms_to_pixel(100, width, 0.0, 0, duration), 8.0);
    assert_eq!(ms_to_pixel(100, width, f32::NAN, 0, duration), 8.0);
    assert_eq!(pixel_to_ms(100.0, 0.0, 1.0, 0, duration), 0);
    assert_eq!(pixel_to_ms(100.0, width, 1.0, 0, 0), 0);
}

#[test]
fn loop_region_contains_clamp_and_duration() {
    let loop_region = LoopRegion {
        start_ms: 1000,
        end_ms: 3000,
        enabled: true,
    };
    assert_eq!(loop_region.duration_ms(), 2000);
    assert!(loop_region.contains(1000));
    assert!(loop_region.contains(2999));
    assert!(!loop_region.contains(999));
    assert!(!loop_region.contains(3000));
    assert_eq!(loop_region.clamp(500), 1000);
    assert_eq!(loop_region.clamp(2000), 2000);
    assert_eq!(loop_region.clamp(5000), 3000);

    let disabled = LoopRegion {
        enabled: false,
        ..loop_region
    };
    assert!(!disabled.contains(2000));
    assert_eq!(disabled.clamp(2000), 2000);

    let empty = LoopRegion {
        start_ms: 4000,
        end_ms: 4000,
        enabled: true,
    };
    assert!(!empty.contains(4000));
    assert_eq!(empty.duration_ms(), 0);
    assert_eq!(empty.clamp(1000), 4000);
    let inverted = LoopRegion {
        start_ms: 4000,
        end_ms: 2000,
        enabled: true,
    };
    assert!(!inverted.contains(3000));
    assert_eq!(inverted.duration_ms(), 0);
}

#[test]
fn timecode_bars_beats_ticks_and_clock() {
    assert_eq!(timecode(0, 44_100), "001:1:000  00:00.000");
    assert_eq!(timecode(500, 44_100), "001:2:000  00:00.500");
    assert_eq!(timecode(1250, 48_000), "001:3:240  00:01.250");
    assert_eq!(timecode(2000, 44_100), "002:1:000  00:02.000");
    assert_eq!(timecode(61_234, 44_100), "031:3:224  01:01.234");
    assert_eq!(timecode(1250, 0), "001:3:240  00:01.250");
}

#[test]
fn peak_dbfs_reference_levels() {
    assert_eq!(peak_dbfs(1.0), 0.0);
    assert_eq!(peak_dbfs(-1.0), 0.0);
    assert!((peak_dbfs(0.5) + 6.0206).abs() < 1e-3);
    assert!((peak_dbfs(0.25) + 12.0412).abs() < 1e-3);
    assert!((peak_dbfs(2.0) - 6.0206).abs() < 1e-3);
    assert_eq!(peak_dbfs(0.0), -120.0);
}

#[test]
fn analyze_file_decodes_synthetic_wav() {
    let dir = TempDir::new("file");
    let path = dir.path("square.wav");
    let pcm: Vec<i16> = (0..8000)
        .map(|frame| {
            if (frame / 100) % 2 == 0 {
                16384
            } else {
                -16384
            }
        })
        .collect();
    fs::write(&path, wav_bytes(8000, 1, &pcm)).unwrap();
    let peaks = analyze_file(&path, 8).unwrap();
    assert_eq!(peaks.sample_rate, 8000);
    assert_eq!(peaks.channels, 1);
    assert_eq!(peaks.duration_ms, 1000);
    assert_eq!(peaks.buckets.len(), 8);
    assert_eq!(peaks.buckets, vec![(-0.5, 0.5); 8]);

    let stereo_path = dir.path("stereo.wav");
    let mut stereo_pcm = Vec::with_capacity(8000);
    for frame in 0..4000 {
        let sample = if (frame / 50) % 2 == 0 { 8192 } else { -8192 };
        stereo_pcm.push(sample);
        stereo_pcm.push(sample);
    }
    fs::write(&stereo_path, wav_bytes(8000, 2, &stereo_pcm)).unwrap();
    let stereo = analyze_file(&stereo_path, 4).unwrap();
    assert_eq!(stereo.channels, 2);
    assert_eq!(stereo.duration_ms, 500);
    assert_eq!(stereo.buckets, vec![(-0.25, 0.25); 4]);
}

#[test]
fn analyze_file_rejects_missing_corrupt_and_oversized() {
    let dir = TempDir::new("errors");
    let missing = dir.path("missing.wav");
    assert!(
        analyze_file(&missing, 8)
            .unwrap_err()
            .contains("missing.wav")
    );

    let corrupt = dir.path("corrupt.wav");
    fs::write(&corrupt, b"not an audio file").unwrap();
    assert!(analyze_file(&corrupt, 8).is_err());

    let huge = dir.path("huge.wav");
    let file = File::create(&huge).unwrap();
    file.set_len(128 * 1024 * 1024 + 1).unwrap();
    let err = analyze_file(&huge, 8).unwrap_err();
    assert!(err.contains("too large"), "{err}");
}
