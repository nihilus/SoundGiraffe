//! ITU-R BS.1770 / EBU R128 loudness measurement and ReplayGain-style analysis.
//!
//! Integrated loudness uses K-weighting (shelf pre-filter plus RLB high-pass),
//! 400 ms blocks with 75 % overlap, an absolute gate at -70 LUFS and a relative
//! gate at -10 LU. ReplayGain values follow the Audacity/foobar2000 convention
//! of a loudness target (default -18 LUFS, EBU R128 -23 LUFS) plus a separately
//! reported sample peak.

use crate::audio_edit::decode_samples;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::path::Path;

pub const DEFAULT_TARGET_LUFS: f32 = -18.0;
pub const EBU_R128_TARGET_LUFS: f32 = -23.0;
pub const GAIN_LIMIT_DB: f32 = 24.0;
pub const MAX_ANALYSIS_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_ANALYSIS_SAMPLES: usize = 32_000_000;

const ABSOLUTE_GATE_LUFS: f64 = -70.0;
const RELATIVE_GATE_LU: f64 = -10.0;
const LOUDNESS_OFFSET: f64 = -0.691;
const PEAK_FLOOR_DBFS: f32 = -120.0;
const SHORT_TERM_HOPS: usize = 30;
const SURROUND_WEIGHT: f64 = 1.41;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoudnessReport {
    pub integrated_lufs: Option<f32>,
    pub peak_dbfs: f32,
    pub track_gain_db: Option<f32>,
    pub track_peak: f32,
    pub ebu_gain_db: Option<f32>,
}

struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

struct KWeighting {
    pre_filter: Biquad,
    rlb_high_pass: Biquad,
}

impl KWeighting {
    fn new(sample_rate: f64) -> Self {
        let shelf_f0 = 1681.974450955533;
        let shelf_gain_db = 3.999843853973347;
        let shelf_q = 0.7071752369554196;
        let k = (PI * shelf_f0 / sample_rate).tan();
        let vh = 10f64.powf(shelf_gain_db / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / shelf_q + k * k;
        let pre_filter = Biquad::new(
            (vh + vb * k / shelf_q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / shelf_q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / shelf_q + k * k) / a0,
        );

        let pass_f0 = 38.13547087602444;
        let pass_q = 0.5003270373238773;
        let k = (PI * pass_f0 / sample_rate).tan();
        let a0 = 1.0 + k / pass_q + k * k;
        let rlb_high_pass = Biquad::new(
            1.0,
            -2.0,
            1.0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / pass_q + k * k) / a0,
        );

        Self {
            pre_filter,
            rlb_high_pass,
        }
    }

    fn reset(&mut self) {
        self.pre_filter.reset();
        self.rlb_high_pass.reset();
    }

    fn process(&mut self, x: f64) -> f64 {
        let filtered = self.pre_filter.process(x);
        self.rlb_high_pass.process(filtered)
    }
}

fn block_window(sample_rate: u32) -> Option<(usize, usize)> {
    if sample_rate == 0 {
        return None;
    }
    let hop = ((u64::from(sample_rate) * 100 + 500) / 1_000).max(1) as usize;
    Some((hop * 4, hop))
}

fn channel_weights(channels: usize) -> Vec<f64> {
    match channels {
        0 => Vec::new(),
        1 => vec![1.0],
        2 => vec![1.0, 1.0],
        3 => vec![1.0, 1.0, 1.0],
        4 => vec![1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT],
        5 => vec![1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT],
        _ => {
            let mut weights = vec![1.0; channels];
            weights[3] = 0.0;
            weights[4] = SURROUND_WEIGHT;
            weights[5] = SURROUND_WEIGHT;
            weights
        }
    }
}

fn window_block_powers(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    window_frames: usize,
    hop_frames: usize,
) -> Vec<f64> {
    let ch = channels as usize;
    if ch == 0 || sample_rate == 0 || window_frames == 0 || hop_frames == 0 {
        return Vec::new();
    }
    let frames = samples.len() / ch;
    if frames < window_frames {
        return Vec::new();
    }
    let block_count = (frames - window_frames) / hop_frames + 1;
    let mut powers = vec![0.0f64; block_count];
    let weights = channel_weights(ch);
    let mut filter = KWeighting::new(f64::from(sample_rate));

    for channel in 0..ch {
        let weight = weights[channel];
        if weight == 0.0 {
            continue;
        }
        filter.reset();
        let mut ring = vec![0.0f64; window_frames];
        let mut ring_pos = 0usize;
        let mut window_sum = 0.0f64;
        let mut block = 0usize;
        for frame in 0..frames {
            let raw = samples[frame * ch + channel];
            let input = if raw.is_finite() { f64::from(raw) } else { 0.0 };
            let weighted = filter.process(input);
            let squared = weighted * weighted;
            window_sum += squared - ring[ring_pos];
            ring[ring_pos] = squared;
            ring_pos += 1;
            if ring_pos == window_frames {
                ring_pos = 0;
            }
            if frame + 1 >= window_frames {
                let start = frame + 1 - window_frames;
                if start == block * hop_frames {
                    powers[block] += weight * window_sum / window_frames as f64;
                    block += 1;
                    if block == block_count {
                        break;
                    }
                }
            }
        }
    }
    powers
}

fn block_loudness(power: f64) -> Option<f64> {
    if power > 0.0 && power.is_finite() {
        Some(LOUDNESS_OFFSET + 10.0 * power.log10())
    } else {
        None
    }
}

/// ITU-R BS.1770 integrated loudness in LUFS, or `None` for under 400 ms of audio or silence.
pub fn integrated_lufs(samples: &[f32], channels: u16, sample_rate: u32) -> Option<f32> {
    let (window_frames, hop_frames) = block_window(sample_rate)?;
    let powers = window_block_powers(samples, channels, sample_rate, window_frames, hop_frames);
    if powers.is_empty() {
        return None;
    }

    let mut gated_sum = 0.0f64;
    let mut gated_count = 0usize;
    for power in &powers {
        if let Some(loudness) = block_loudness(*power)
            && loudness > ABSOLUTE_GATE_LUFS
        {
            gated_sum += *power;
            gated_count += 1;
        }
    }
    if gated_count == 0 {
        return None;
    }
    let absolute_mean = gated_sum / gated_count as f64;
    let relative_gate = block_loudness(absolute_mean)? + RELATIVE_GATE_LU;

    let mut final_sum = 0.0f64;
    let mut final_count = 0usize;
    for power in &powers {
        if let Some(loudness) = block_loudness(*power)
            && loudness > ABSOLUTE_GATE_LUFS
            && loudness > relative_gate
        {
            final_sum += *power;
            final_count += 1;
        }
    }
    if final_count == 0 {
        return None;
    }
    block_loudness(final_sum / final_count as f64).map(|value| value as f32)
}

fn max_window_lufs(samples: &[f32], channels: u16, sample_rate: u32, hops: usize) -> Option<f32> {
    let (_, hop_frames) = block_window(sample_rate)?;
    let window_frames = hop_frames.checked_mul(hops)?;
    let powers = window_block_powers(samples, channels, sample_rate, window_frames, hop_frames);
    powers
        .into_iter()
        .filter_map(block_loudness)
        .fold(None, |best, value| match best {
            Some(current) if current >= value => Some(current),
            _ => Some(value),
        })
        .map(|value| value as f32)
}

/// Maximum ungated 400 ms momentary loudness in LUFS, or `None` if unavailable or silent.
pub fn momentary_lufs(samples: &[f32], channels: u16, sample_rate: u32) -> Option<f32> {
    max_window_lufs(samples, channels, sample_rate, 4)
}

/// Maximum ungated 3 s short-term loudness in LUFS, or `None` if unavailable or silent.
pub fn short_term_lufs(samples: &[f32], channels: u16, sample_rate: u32) -> Option<f32> {
    max_window_lufs(samples, channels, sample_rate, SHORT_TERM_HOPS)
}

/// Loudness gain in dB to reach `target_lufs`, clamped to -24..=+24 dB.
pub fn replay_gain_db(lufs: f32, target_lufs: f32) -> f32 {
    if !lufs.is_finite() || !target_lufs.is_finite() {
        return 0.0;
    }
    (target_lufs - lufs).clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
}

/// Integrated loudness to ReplayGain track gain in dB, clamped to ±24 dB.
pub fn integrated_to_replaygain(lufs: f32, target_lufs: f32) -> f32 {
    replay_gain_db(lufs, target_lufs)
}

/// Converts a gain in dB to a linear amplitude multiplier, clamped to ±24 dB.
/// Non-finite values return unity (`1.0`).
pub fn gain_linear(gain_db: f32) -> f32 {
    if !gain_db.is_finite() {
        return 1.0;
    }
    let clamped = gain_db.clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB);
    10f32.powf(clamped / 20.0)
}

fn linear_peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |peak, sample| {
        if sample.is_finite() {
            peak.max(sample.abs())
        } else {
            peak
        }
    })
}

/// Sample peak level in dBFS, floored at -120 dBFS.
pub fn peak_dbfs(samples: &[f32]) -> f32 {
    let peak = linear_peak(samples);
    if peak <= 0.0 {
        return PEAK_FLOOR_DBFS;
    }
    (20.0 * peak.log10()).max(PEAK_FLOOR_DBFS)
}

/// Gain in dB to move a sample peak to `target_peak_dbfs`, clamped to -24..=+24 dB.
pub fn sample_peak_gain_db(peak_dbfs: f32, target_peak_dbfs: f32) -> f32 {
    if !peak_dbfs.is_finite() || !target_peak_dbfs.is_finite() {
        return 0.0;
    }
    (target_peak_dbfs - peak_dbfs).clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
}

/// Analyze interleaved samples and build a ReplayGain report for `target_lufs`.
pub fn analyze_samples(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    target_lufs: f32,
) -> LoudnessReport {
    let integrated = integrated_lufs(samples, channels, sample_rate);
    let peak = linear_peak(samples);
    let track_gain_db = integrated.map(|lufs| replay_gain_db(lufs, target_lufs));
    let ebu_gain_db = integrated.map(|lufs| replay_gain_db(lufs, EBU_R128_TARGET_LUFS));
    LoudnessReport {
        integrated_lufs: integrated,
        peak_dbfs: peak_dbfs(samples),
        track_gain_db,
        track_peak: peak,
        ebu_gain_db,
    }
}

/// Decode `path` through [`decode_samples`] and analyze it, bounded to
/// [`MAX_ANALYSIS_BYTES`] on disk and [`MAX_ANALYSIS_SAMPLES`] decoded samples.
pub fn analyze_file(path: &Path, target_lufs: f32) -> Result<LoudnessReport, String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if metadata.len() > MAX_ANALYSIS_BYTES {
        return Err(format!(
            "{}: file too large ({} bytes, limit {MAX_ANALYSIS_BYTES})",
            path.display(),
            metadata.len()
        ));
    }
    let (samples, channels, sample_rate) = decode_samples(path, MAX_ANALYSIS_SAMPLES)?;
    Ok(analyze_samples(
        &samples,
        channels,
        sample_rate,
        target_lufs,
    ))
}

/// Analyze `path` and return the ReplayGain track gain in dB, or `0.0` when the
/// file has no measurable loudness (silence or shorter than 400 ms).
pub fn track_gain_for_file(path: &Path, target_lufs: f32) -> Result<f32, String> {
    let report = analyze_file(path, target_lufs)?;
    Ok(report.track_gain_db.unwrap_or(0.0))
}

/// Apply `gain_db` in place, sanitizing non-finite samples and hard-limiting to [-1, 1].
pub fn apply_gain(samples: &mut [f32], gain_db: f32) {
    if !gain_db.is_finite() {
        return;
    }
    let gain = 10f64.powf(f64::from(gain_db) / 20.0);
    for sample in samples.iter_mut() {
        if !sample.is_finite() {
            *sample = 0.0;
            continue;
        }
        if *sample == 0.0 {
            *sample = 0.0;
            continue;
        }
        let scaled = f64::from(*sample) * gain;
        let limited = if scaled.is_nan() {
            0.0
        } else {
            scaled.clamp(-1.0, 1.0)
        };
        *sample = limited as f32;
    }
}
