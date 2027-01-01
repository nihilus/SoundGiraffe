//! Offline PCM edits on decoded interleaved `f32` samples.
//!
//! `decode_samples` reads any format supported by `rodio::Decoder` with file and
//! sample caps; `apply_edit` and `apply_chain` perform Audacity-style edits on
//! channel-aligned frames in place (`Trim` keeps the selected frames in place
//! and silences the rest); `render_to_file` delegates encoding to `recorder`.

use crate::recorder::{RecordFormat, write_audio};
use rodio::{Decoder, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_SAMPLES: usize = 32_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditOp {
    FadeIn { ms: u32 },
    FadeOut { ms: u32 },
    Normalize { target_dbfs: f32 },
    Reverse,
    Trim { start_ms: u64, end_ms: u64 },
    Gain { db: f32 },
    Silence { start_ms: u64, end_ms: u64 },
}

/// Decode `path` into interleaved `f32` samples with its channel count and sample rate.
///
/// Files above 64 MiB are rejected and decoding stops at `max_samples.min(32_000_000)`,
/// rounded down to a whole frame.
pub fn decode_samples(path: &Path, max_samples: usize) -> Result<(Vec<f32>, u16, u32), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{}: file too large ({} bytes, limit {MAX_FILE_BYTES})",
            path.display(),
            meta.len()
        ));
    }
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("{}: cannot decode: {e}", path.display()))?;
    let channels = decoder.channels().get();
    let sample_rate = decoder.sample_rate().get();
    if channels == 0 || sample_rate == 0 {
        return Err(format!(
            "{}: invalid audio stream ({} channels, {sample_rate} Hz)",
            path.display(),
            channels
        ));
    }
    let mut limit = max_samples.min(MAX_TOTAL_SAMPLES);
    limit -= limit % channels as usize;
    let mut samples = Vec::with_capacity(limit);
    for sample in decoder.take(limit) {
        samples.push(sample);
    }
    Ok((samples, channels, sample_rate))
}

fn validate_params(samples: &[f32], channels: u16, sample_rate: u32) -> Result<usize, String> {
    if channels == 0 {
        return Err("audio channels must be greater than zero".to_string());
    }
    if sample_rate == 0 {
        return Err("audio sample rate must be greater than zero".to_string());
    }
    let ch = channels as usize;
    if samples.len() % ch != 0 {
        return Err(format!(
            "sample count {} is not a multiple of {channels} channels",
            samples.len()
        ));
    }
    Ok(samples.len() / ch)
}

fn ms_to_frames(ms: u64, sample_rate: u32) -> usize {
    ((ms as u128 * sample_rate as u128 / 1_000).min(usize::MAX as u128)) as usize
}

/// Apply one offline edit in place, clamping time bounds to the sample length.
pub fn apply_edit(
    samples: &mut [f32],
    channels: u16,
    sample_rate: u32,
    op: &EditOp,
) -> Result<(), String> {
    let frames = validate_params(samples, channels, sample_rate)?;
    let ch = channels as usize;
    for s in samples.iter_mut() {
        if !s.is_finite() {
            *s = 0.0;
        }
    }
    match op {
        EditOp::FadeIn { ms } => {
            let n = ms_to_frames(u64::from(*ms), sample_rate).min(frames);
            for frame in 0..n {
                let gain = frame as f32 / n as f32;
                for s in &mut samples[frame * ch..(frame + 1) * ch] {
                    *s *= gain;
                }
            }
        }
        EditOp::FadeOut { ms } => {
            let n = ms_to_frames(u64::from(*ms), sample_rate).min(frames);
            let start = frames - n;
            for offset in 0..n {
                let gain = (n - 1 - offset) as f32 / n as f32;
                let frame = start + offset;
                for s in &mut samples[frame * ch..(frame + 1) * ch] {
                    *s *= gain;
                }
            }
        }
        EditOp::Normalize { target_dbfs } => {
            if !target_dbfs.is_finite() {
                return Err("normalize target_dbfs must be finite".to_string());
            }
            let peak = samples.iter().fold(0.0_f32, |p, &s| p.max(s.abs()));
            if peak > 0.0 {
                let gain = 10f64.powf(f64::from(*target_dbfs) / 20.0) / f64::from(peak);
                if !gain.is_finite() {
                    return Err("normalize target_dbfs out of range".to_string());
                }
                for s in samples.iter_mut() {
                    *s = (f64::from(*s) * gain) as f32;
                }
            }
        }
        EditOp::Reverse => {
            for frame in 0..frames / 2 {
                let other = frames - 1 - frame;
                for c in 0..ch {
                    samples.swap(frame * ch + c, other * ch + c);
                }
            }
        }
        EditOp::Trim { start_ms, end_ms } => {
            let start = ms_to_frames(*start_ms, sample_rate).min(frames) * ch;
            let end = ms_to_frames(*end_ms, sample_rate).min(frames) * ch;
            samples[..start].fill(0.0);
            samples[end..].fill(0.0);
        }
        EditOp::Gain { db } => {
            if !db.is_finite() {
                return Err("gain db must be finite".to_string());
            }
            let factor = 10f64.powf(f64::from(*db) / 20.0);
            if !factor.is_finite() {
                return Err("gain db out of range".to_string());
            }
            for s in samples.iter_mut() {
                *s = (f64::from(*s) * factor) as f32;
            }
        }
        EditOp::Silence { start_ms, end_ms } => {
            let start = ms_to_frames(*start_ms, sample_rate).min(frames);
            let end = ms_to_frames(*end_ms, sample_rate).min(frames);
            if end > start {
                for s in &mut samples[start * ch..end * ch] {
                    *s = 0.0;
                }
            }
        }
    }
    Ok(())
}

/// Apply a sequence of edits in order.
pub fn apply_chain(
    samples: &mut [f32],
    channels: u16,
    sample_rate: u32,
    ops: &[EditOp],
) -> Result<(), String> {
    validate_params(samples, channels, sample_rate)?;
    for op in ops {
        apply_edit(samples, channels, sample_rate, op)?;
    }
    Ok(())
}

/// Encode `samples` to `path`, selecting the format from its extension
/// (`.wav`, `.au`, `.ogg`, `.mp3`, `.aac` or `.flac`).
pub fn render_to_file(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    path: &Path,
) -> Result<PathBuf, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let format = RecordFormat::from_extension(ext).ok_or_else(|| {
        format!(
            "unsupported audio extension for {}: expected wav, au, ogg, mp3, aac or flac",
            path.display()
        )
    })?;
    write_audio(path, samples, channels, sample_rate, format)
}
