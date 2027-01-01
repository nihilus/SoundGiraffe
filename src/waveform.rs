//! Multi-track waveform timeline analysis: peak envelopes, loop regions,
//! pixel↔time conversion, musical/clock timecode and dBFS peak levels.
//!
//! [`analyze_file`] decodes any format supported by `rodio` into interleaved
//! `f32` samples and reduces them to a fixed number of `(min, max)` buckets for
//! painting a waveform overview. Decoded samples are bounded so a corrupt or
//! huge file cannot exhaust memory while computing the envelope.

use rodio::{Decoder, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_SAMPLES: usize = 16_000_000;
const TICKS_PER_BEAT: u128 = 480;
const BEATS_PER_BAR: u128 = 4;
const BEATS_PER_MINUTE: u128 = 120;
const FALLBACK_SAMPLE_RATE: u32 = 48_000;
const MIN_AMPLITUDE: f32 = 1e-6;
const MIN_ZOOM: f64 = 0.001;

/// Min/max amplitude envelope of a decoded track, one pair per horizontal bucket.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveformPeaks {
    pub sample_rate: u32,
    pub channels: u16,
    pub buckets: Vec<(f32, f32)>,
    pub duration_ms: u64,
}

/// A loop range in milliseconds with half-open containment `[start_ms, end_ms)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoopRegion {
    pub start_ms: u64,
    pub end_ms: u64,
    pub enabled: bool,
}

impl LoopRegion {
    /// Whether playback position `ms` lies inside an enabled, non-empty loop.
    pub fn contains(&self, ms: u64) -> bool {
        self.enabled && self.end_ms > self.start_ms && ms >= self.start_ms && ms < self.end_ms
    }

    /// Constrain `ms` to the region's bounds, independently of `enabled`.
    /// Degenerate ranges collapse to `start_ms`.
    pub fn clamp(&self, ms: u64) -> u64 {
        if self.end_ms <= self.start_ms {
            return self.start_ms;
        }
        ms.clamp(self.start_ms, self.end_ms)
    }

    pub fn duration_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }
}

fn compute_peaks(
    samples: &[f32],
    buckets: usize,
    channels: u16,
    sample_rate: u32,
) -> WaveformPeaks {
    let count = buckets.max(1);
    let total = samples.len();
    let mut mins = vec![f32::INFINITY; count];
    let mut maxs = vec![f32::NEG_INFINITY; count];
    for (i, &sample) in samples.iter().enumerate() {
        if !sample.is_finite() {
            continue;
        }
        let bucket = ((2 * i as u128 + 1) * count as u128 / (2 * total as u128)) as usize;
        mins[bucket] = mins[bucket].min(sample);
        maxs[bucket] = maxs[bucket].max(sample);
    }
    let envelope = mins
        .into_iter()
        .zip(maxs)
        .map(|(min, max)| {
            if min.is_finite() {
                (min, max)
            } else {
                (0.0, 0.0)
            }
        })
        .collect();
    let frames = total / channels.max(1) as usize;
    let duration_ms = (frames as u64).saturating_mul(1000) / sample_rate.max(1) as u64;
    WaveformPeaks {
        sample_rate,
        channels,
        buckets: envelope,
        duration_ms,
    }
}

/// Reduce mono/interleaved `f32` samples to `buckets` `(min, max)` pairs by
/// assigning each sample to its nearest bucket center. An empty input or
/// `buckets == 0` still yields one or more zero-filled buckets.
pub fn analyze_samples(samples: &[f32], buckets: usize, sample_rate: u32) -> WaveformPeaks {
    compute_peaks(samples, buckets, 1, sample_rate)
}

/// Decode `path` with `rodio` and downsample to `buckets` `(min, max)` pairs.
/// Files above 128 MiB are rejected and decoding stops after 16 million samples.
pub fn analyze_file(path: &Path, buckets: usize) -> Result<WaveformPeaks, String> {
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
    let sample_rate = decoder.sample_rate().get();
    let channels = decoder.channels().get();
    let mut samples = Vec::with_capacity((meta.len() as usize / 2).min(MAX_TOTAL_SAMPLES));
    for sample in decoder.take(MAX_TOTAL_SAMPLES) {
        samples.push(sample);
    }
    Ok(compute_peaks(&samples, buckets, channels, sample_rate))
}

fn timeline_zoom(zoom: f32) -> f64 {
    if zoom.is_finite() && zoom > 0.0 {
        (zoom as f64).max(MIN_ZOOM)
    } else {
        1.0
    }
}

/// Map a horizontal timeline pixel `x` to milliseconds, clamped to `[0, duration_ms]`.
/// `zoom` enlarges the timeline so `duration_ms / zoom` milliseconds span `width` pixels.
pub fn pixel_to_ms(x: f32, width: f32, zoom: f32, scroll_ms: u64, duration_ms: u64) -> u64 {
    if width <= 0.0 || duration_ms == 0 {
        return 0;
    }
    let x = (x as f64).clamp(0.0, width as f64);
    let ms = scroll_ms as f64 + (x / width as f64) * (duration_ms as f64 / timeline_zoom(zoom));
    ms.clamp(0.0, duration_ms as f64).round() as u64
}

/// Map millisecond position `ms` to a timeline pixel, clamped to `[0, width]`.
pub fn ms_to_pixel(ms: u64, width: f32, zoom: f32, scroll_ms: u64, duration_ms: u64) -> f32 {
    if width <= 0.0 || duration_ms == 0 {
        return 0.0;
    }
    let px =
        (ms as f64 - scroll_ms as f64) * timeline_zoom(zoom) * width as f64 / duration_ms as f64;
    px.clamp(0.0, width as f64) as f32
}

/// Format `ms` as `bars:beats:ticks  MM:SS.mmm` at 120 BPM in 4/4 with 480
/// ticks per beat (1-based bars and beats, e.g. `001:1:000  00:00.000`).
pub fn timecode(ms: u64, sample_rate: u32) -> String {
    let rate = if sample_rate == 0 {
        FALLBACK_SAMPLE_RATE
    } else {
        sample_rate
    } as u128;
    let samples = ms as u128 * rate / 1000;
    let samples_per_beat = (rate * 60 / BEATS_PER_MINUTE).max(1);
    let total_ticks = samples * TICKS_PER_BEAT / samples_per_beat;
    let ticks = total_ticks % TICKS_PER_BEAT;
    let beats_total = total_ticks / TICKS_PER_BEAT;
    let bar = beats_total / BEATS_PER_BAR + 1;
    let beat = beats_total % BEATS_PER_BAR + 1;
    let minutes = ms / 60_000;
    let seconds = (ms / 1000) % 60;
    let millis = ms % 1000;
    format!("{bar:03}:{beat}:{ticks:03}  {minutes:02}:{seconds:02}.{millis:03}")
}

/// Convert a linear amplitude to dBFS, floored at -120 dBFS for silence.
pub fn peak_dbfs(amplitude: f32) -> f32 {
    20.0 * amplitude.abs().max(MIN_AMPLITUDE).log10()
}
