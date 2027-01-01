//! Advanced audio mixing: 10-band biquad graphic equaliser, preamp gain,
//! stereo balance, crossfade envelope, optional loudness normalization and a
//! live FFT spectrum / oscilloscope analyser shared with the UI through atomics.
//!
//! The mixer is a `rodio::Source` adapter, so it works identically on ALSA,
//! CoreAudio and WASAPI and for both local files and web-radio streams.

use rodio::{ChannelCount, SampleRate, Source};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

pub const BAND_HZ: [f32; 10] = [
    60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0,
];
pub const SPECTRUM_BARS: usize = 24;
pub const SCOPE_SAMPLES: usize = 128;
pub const FFT_SIZE: usize = 64;

const FFT_HALF: usize = FFT_SIZE / 2;
const SPECTRUM_MIN_HZ: f32 = 40.0;
const SPECTRUM_DECAY_HALF_LIFE_SECS: f32 = 0.25;
const NORM_TARGET_RMS: f32 = 0.18;
const NORM_PEAK_CEILING: f32 = 0.95;
const NORM_MIN_GAIN: f32 = 0.25;
const NORM_MAX_GAIN: f32 = 3.0;
const NORM_FLOOR: f32 = 1e-4;

#[derive(Clone, Debug)]
pub struct MixerConfig {
    pub eq_enabled: bool,
    pub eq_bands: [f32; 10],
    pub preamp_db: f32,
    pub balance: f32,
    pub crossfade_secs: u32,
    pub normalize: bool,
}

impl Default for MixerConfig {
    fn default() -> Self {
        Self {
            eq_enabled: false,
            eq_bands: [0.0; 10],
            preamp_db: 0.0,
            balance: 0.0,
            crossfade_secs: 0,
            normalize: false,
        }
    }
}

impl MixerConfig {
    pub fn from_settings(s: &crate::settings::Settings) -> Self {
        Self {
            eq_enabled: s.eq_enabled,
            eq_bands: s.eq_bands,
            preamp_db: s.preamp_db,
            balance: s.balance,
            crossfade_secs: s.crossfade_secs,
            normalize: s.normalize,
        }
    }

    pub fn preset(name: &str) -> Option<[f32; 10]> {
        match name.to_ascii_lowercase().as_str() {
            "flat" => Some([0.0; 10]),
            "rock" => Some([5.0, 3.0, -1.0, -2.0, 1.0, 3.0, 5.0, 5.0, 5.0, 4.0]),
            "pop" => Some([-1.0, 2.0, 4.0, 5.0, 4.0, 1.0, -1.0, -2.0, -2.0, -1.0]),
            "jazz" => Some([3.0, 2.0, 1.0, 2.0, -1.0, -2.0, 1.0, 3.0, 4.0, 4.0]),
            "classical" => Some([4.0, 3.0, 2.0, 1.0, -1.0, -1.0, 1.0, 3.0, 4.0, 4.0]),
            "bass boost" => Some([8.0, 7.0, 5.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            "vocal" => Some([-2.0, -1.0, 1.0, 4.0, 5.0, 4.0, 2.0, 0.0, -1.0, -2.0]),
            "electronic" => Some([6.0, 4.0, 1.0, 0.0, -1.0, 2.0, 4.0, 5.0, 5.0, 4.0]),
            _ => None,
        }
    }

    pub const PRESET_NAMES: &'static [&'static str] = &[
        "Flat",
        "Rock",
        "Pop",
        "Jazz",
        "Classical",
        "Bass Boost",
        "Vocal",
        "Electronic",
    ];
}

#[derive(Clone, Copy, Default)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    fn mul(self, rhs: Self) -> Self {
        Self {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

struct FftState {
    ring: [f32; FFT_SIZE],
    write: usize,
    pending: usize,
    hann: [f32; FFT_SIZE],
    twiddles: [Complex; FFT_HALF],
    rev: [usize; FFT_SIZE],
    sample_rate: u32,
    decay: f32,
}

impl FftState {
    fn new() -> Self {
        let mut hann = [0.0; FFT_SIZE];
        for (i, w) in hann.iter_mut().enumerate() {
            *w =
                0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
        }
        let mut twiddles = [Complex::default(); FFT_HALF];
        for (k, tw) in twiddles.iter_mut().enumerate() {
            let angle = -2.0 * std::f32::consts::PI * k as f32 / FFT_SIZE as f32;
            *tw = Complex {
                re: angle.cos(),
                im: angle.sin(),
            };
        }
        let bits = FFT_SIZE.trailing_zeros();
        let mut rev = [0; FFT_SIZE];
        for (i, r) in rev.iter_mut().enumerate() {
            *r = (0..bits).fold(0usize, |acc, b| (acc << 1) | ((i >> b) & 1));
        }
        let mut state = Self {
            ring: [0.0; FFT_SIZE],
            write: 0,
            pending: 0,
            hann,
            twiddles,
            rev,
            sample_rate: 44_100,
            decay: 0.996,
        };
        state.set_sample_rate(44_100);
        state
    }

    fn set_sample_rate(&mut self, rate: u32) {
        self.sample_rate = rate.max(1);
        self.decay = (0.5_f32)
            .powf(FFT_SIZE as f32 / (self.sample_rate as f32 * SPECTRUM_DECAY_HALF_LIFE_SECS));
    }

    fn push(&mut self, sample: f32, bars: &[AtomicU32; SPECTRUM_BARS]) {
        self.ring[self.write] = sample;
        self.write = (self.write + 1) % FFT_SIZE;
        self.pending += 1;
        if self.pending < FFT_SIZE {
            return;
        }
        self.pending = 0;
        self.update_bars(bars);
    }

    fn update_bars(&mut self, bars: &[AtomicU32; SPECTRUM_BARS]) {
        let mut buf = [Complex::default(); FFT_SIZE];
        for i in 0..FFT_SIZE {
            let s = self.ring[(self.write + i) % FFT_SIZE];
            buf[self.rev[i]] = Complex {
                re: s * self.hann[i],
                im: 0.0,
            };
        }
        let mut len = 2;
        while len <= FFT_SIZE {
            let half = len / 2;
            let step = FFT_SIZE / len;
            for start in (0..FFT_SIZE).step_by(len) {
                for j in 0..half {
                    let a = buf[start + j];
                    let b = self.twiddles[j * step].mul(buf[start + j + half]);
                    buf[start + j] = Complex {
                        re: a.re + b.re,
                        im: a.im + b.im,
                    };
                    buf[start + j + half] = Complex {
                        re: a.re - b.re,
                        im: a.im - b.im,
                    };
                }
            }
            len *= 2;
        }

        // Hann coherent gain is 0.5 and the forward DFT scales sinusoids by N/2.
        let norm = 4.0 / FFT_SIZE as f32;
        let mut mag = [0.0_f32; FFT_HALF];
        for (k, m) in mag.iter_mut().enumerate() {
            *m = (buf[k].re.hypot(buf[k].im) * norm).clamp(0.0, 1.0);
        }

        let sample_rate = self.sample_rate as f32;
        let nyquist = sample_rate * 0.5;
        let bin_hz = sample_rate / FFT_SIZE as f32;
        let min_hz = SPECTRUM_MIN_HZ.min(nyquist * 0.5);
        let ratio = (nyquist / min_hz).max(1.0);
        for b in 0..SPECTRUM_BARS {
            let f_lo = if b == 0 {
                0.0
            } else {
                min_hz * ratio.powf((b - 1) as f32 / (SPECTRUM_BARS - 1) as f32)
            };
            let f_hi = if b + 1 == SPECTRUM_BARS {
                nyquist
            } else {
                min_hz * ratio.powf(b as f32 / (SPECTRUM_BARS - 1) as f32)
            };
            let lo = ((f_lo / bin_hz).round() as usize).min(FFT_HALF - 1);
            let hi = ((f_hi / bin_hz).round() as usize).clamp(lo + 1, FFT_HALF);
            let peak = (lo..hi).fold(0.0_f32, |acc, k| acc.max(mag[k]));
            let level = peak.sqrt().clamp(0.0, 1.0);
            let prev = bars[b].load(Ordering::Relaxed) as f32 / u16::MAX as f32;
            let smoothed = level.max(prev * self.decay);
            bars[b].store((smoothed * u16::MAX as f32) as u32, Ordering::Relaxed);
        }
    }
}

/// Live visualisation data, updated by the audio thread and read by egui.
#[derive(Clone)]
pub struct Analyser {
    pub spectrum: Arc<[AtomicU32; SPECTRUM_BARS]>,
    pub scope: Arc<[AtomicU32; SCOPE_SAMPLES]>,
    pub peak: Arc<AtomicU32>,
    cursor: Arc<AtomicUsize>,
    fft: Arc<Mutex<FftState>>,
}

impl Default for Analyser {
    fn default() -> Self {
        Self {
            spectrum: Arc::new(std::array::from_fn(|_| AtomicU32::new(0))),
            scope: Arc::new(std::array::from_fn(|_| AtomicU32::new(0))),
            peak: Arc::new(AtomicU32::new(0)),
            cursor: Arc::new(AtomicUsize::new(0)),
            fft: Arc::new(Mutex::new(FftState::new())),
        }
    }
}

impl Analyser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bands(&self) -> [f32; SPECTRUM_BARS] {
        std::array::from_fn(|i| self.spectrum[i].load(Ordering::Relaxed) as f32 / u16::MAX as f32)
    }

    pub fn waveform(&self) -> Vec<f32> {
        (0..SCOPE_SAMPLES)
            .map(|i| {
                let raw = self.scope[i].load(Ordering::Relaxed);
                ((raw & 0xFFFF) as u16 as i16) as f32 / i16::MAX as f32
            })
            .collect()
    }

    pub fn peak_level(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    fn set_sample_rate(&self, rate: u32) {
        if let Ok(mut state) = self.fft.lock() {
            state.set_sample_rate(rate);
        }
    }

    fn push(&self, sample: f32) {
        let q = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16 as u16;
        let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % SCOPE_SAMPLES;
        self.scope[idx].store(u32::from(q), Ordering::Relaxed);

        let mag = sample.abs().clamp(0.0, 1.0);
        let peak_bits = f32::to_bits(mag);
        if peak_bits > self.peak.load(Ordering::Relaxed) {
            self.peak.store(peak_bits, Ordering::Relaxed);
        }

        if let Ok(mut state) = self.fft.lock() {
            state.push(sample, &self.spectrum);
        }
    }
}

/// RBJ Audio EQ Cookbook biquad peaking filter.
#[derive(Clone, Copy, Debug)]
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
    fn peaking(sample_rate: f64, freq: f64, gain_db: f64, q: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let omega = 2.0 * std::f64::consts::PI * freq / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let cos_omega = omega.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos_omega) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos_omega) / a0,
            a2: (1.0 - alpha / a) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Bounded RMS/peak follower for optional loudness normalization.
struct NormFollower {
    rms: f32,
    peak: f32,
    gain: f32,
    rms_alpha: f32,
    peak_decay: f32,
    attack: f32,
    release: f32,
}

impl NormFollower {
    fn new(sample_rate: f64) -> Self {
        Self {
            rms: 0.0,
            peak: 0.0,
            gain: 1.0,
            rms_alpha: (1.0 - (-1.0 / (sample_rate * 0.08)).exp()) as f32,
            peak_decay: (-1.0 / (sample_rate * 0.4)).exp() as f32,
            attack: (1.0 - (-1.0 / (sample_rate * 0.02)).exp()) as f32,
            release: (1.0 - (-1.0 / (sample_rate * 0.35)).exp()) as f32,
        }
    }

    fn process(&mut self, sample: f32) -> f32 {
        let abs = sample.abs();
        self.rms += self.rms_alpha * (abs * abs - self.rms);
        self.peak = abs.max(self.peak * self.peak_decay);
        let target = (NORM_TARGET_RMS / self.rms.sqrt().max(NORM_FLOOR))
            .min(NORM_PEAK_CEILING / self.peak.max(NORM_FLOOR))
            .clamp(NORM_MIN_GAIN, NORM_MAX_GAIN);
        let alpha = if target < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain += (target - self.gain) * alpha;
        sample * self.gain
    }
}

pub struct MixerSource<S> {
    inner: S,
    filters: [Biquad; 10],
    eq_enabled: bool,
    preamp: f32,
    left_gain: f32,
    right_gain: f32,
    normalizer: Option<NormFollower>,
    analyser: Analyser,
    channel: u16,
    fade_in_samples: u32,
    fade_pos: u32,
}

impl<S: Source<Item = f32>> MixerSource<S> {
    pub fn new(inner: S, config: &MixerConfig, analyser: Analyser) -> Self {
        let sample_rate = inner.sample_rate().get() as f64;
        let channels = inner.channels().get().max(1);
        let filters = std::array::from_fn(|i| {
            Biquad::peaking(
                sample_rate,
                BAND_HZ[i] as f64,
                config.eq_bands[i] as f64,
                1.41,
            )
        });
        let preamp = 10f64.powf(config.preamp_db as f64 / 20.0) as f32;
        let balance = config.balance.clamp(-1.0, 1.0);
        let (left_gain, right_gain) = if balance < 0.0 {
            (1.0, 1.0 + balance)
        } else {
            (1.0 - balance, 1.0)
        };
        let fade_in_samples = if config.crossfade_secs > 0 {
            (sample_rate * config.crossfade_secs as f64 * channels as f64) as u32
        } else {
            0
        };
        analyser.set_sample_rate(sample_rate as u32);
        Self {
            inner,
            filters,
            eq_enabled: config.eq_enabled,
            preamp,
            left_gain,
            right_gain,
            normalizer: config.normalize.then(|| NormFollower::new(sample_rate)),
            analyser,
            channel: 0,
            fade_in_samples,
            fade_pos: 0,
        }
    }
}

impl<S: Source<Item = f32>> Iterator for MixerSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let mut x = self.inner.next()? as f64;
        if self.eq_enabled {
            for filter in &mut self.filters {
                x = filter.process(x);
            }
        }
        let mut sample = (x * self.preamp as f64) as f32;
        let channels = self.inner.channels().get().max(1);
        if channels == 2 {
            sample *= if self.channel % 2 == 0 {
                self.left_gain
            } else {
                self.right_gain
            };
        }
        self.channel = (self.channel + 1) % channels;
        if let Some(follower) = &mut self.normalizer {
            sample = follower.process(sample);
        }
        if self.fade_pos < self.fade_in_samples {
            self.fade_pos += 1;
            sample *= self.fade_pos as f32 / self.fade_in_samples as f32;
        }
        let sample = sample.clamp(-1.0, 1.0);
        self.analyser.push(sample);
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S: Source<Item = f32>> Source for MixerSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
}
