//! Post-FX chain for playback: feed-forward compressor, stereo ping-pong delay,
//! Schroeder reverb, channel gain, constant-power pan, brickwall limiter and
//! peak/RMS metering.
//!
//! [`FxChain`] is a `rodio::Source` adapter like [`crate::dsp::MixerSource`]:
//! it emits one sample per input sample, preserves the source's channel count,
//! derives every time constant from the sample rate, and allocates only when
//! constructed or reconfigured, never on the audio thread's sample path.

use rodio::{ChannelCount, SampleRate, Source};
use std::f64::consts::{FRAC_PI_4, SQRT_2};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const KNEE_DB: f64 = 6.0;
const COMP_MAKEUP_FACTOR: f64 = 0.4;
const COMP_MAX_MAKEUP_DB: f64 = 6.0;
/// -0.3 dBFS: leaves headroom for inter-sample peaks and downstream conversion.
const LIMITER_CEILING: f64 = 0.966_050_878_989_813_3;
const LIMITER_KNEE: f64 = LIMITER_CEILING * 0.85;
const DELAY_MAX_MS: f32 = 2000.0;
const DELAY_MAX_FEEDBACK: f32 = 0.95;
const RMS_WINDOW_SECS: f64 = 0.15;
const REVERB_REF_RATE: f64 = 44_100.0;
const COMB_BASE_SAMPLES: [usize; 4] = [1557, 1617, 1491, 1422];
const COMB_SPREAD_SAMPLES: [usize; 4] = [23, 31, 37, 41];
const ALLPASS_BASE_SAMPLES: [usize; 2] = [225, 556];
const ALLPASS_SPREAD_SAMPLES: [usize; 2] = [11, 19];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompressorConfig {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl Default for CompressorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_db: -18.0,
            ratio: 3.0,
            attack_ms: 5.0,
            release_ms: 120.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DelayConfig {
    pub enabled: bool,
    pub time_ms: f32,
    pub feedback: f32,
    pub mix: f32,
}

impl Default for DelayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            time_ms: 250.0,
            feedback: 0.35,
            mix: 0.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbConfig {
    pub enabled: bool,
    pub room_size: f32,
    pub damping: f32,
    pub mix: f32,
}

impl Default for ReverbConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            room_size: 0.5,
            damping: 0.5,
            mix: 0.2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxConfig {
    pub compressor: CompressorConfig,
    pub delay: DelayConfig,
    pub reverb: ReverbConfig,
    pub limiter_enabled: bool,
    pub channel_gain_db: f32,
    pub pan: f32,
}

impl FxConfig {
    pub const PRESET_NAMES: &'static [&'static str] = &[
        "Vocal Polish",
        "Warm Master",
        "Broadcast Loudness",
        "Ambient Space",
        "Dry",
    ];

    /// Resolves a preset name case-insensitively.
    pub fn preset(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "vocal polish" => Some(Self {
                compressor: CompressorConfig {
                    enabled: true,
                    threshold_db: -18.0,
                    ratio: 3.5,
                    attack_ms: 5.0,
                    release_ms: 120.0,
                },
                delay: DelayConfig {
                    enabled: true,
                    time_ms: 180.0,
                    feedback: 0.28,
                    mix: 0.12,
                },
                reverb: ReverbConfig {
                    enabled: true,
                    room_size: 0.35,
                    damping: 0.6,
                    mix: 0.14,
                },
                limiter_enabled: true,
                channel_gain_db: 1.5,
                pan: 0.0,
            }),
            "warm master" => Some(Self {
                compressor: CompressorConfig {
                    enabled: true,
                    threshold_db: -14.0,
                    ratio: 2.0,
                    attack_ms: 20.0,
                    release_ms: 200.0,
                },
                delay: DelayConfig {
                    enabled: false,
                    time_ms: 250.0,
                    feedback: 0.2,
                    mix: 0.0,
                },
                reverb: ReverbConfig {
                    enabled: true,
                    room_size: 0.3,
                    damping: 0.75,
                    mix: 0.06,
                },
                limiter_enabled: true,
                channel_gain_db: 1.0,
                pan: 0.0,
            }),
            "broadcast loudness" => Some(Self {
                compressor: CompressorConfig {
                    enabled: true,
                    threshold_db: -24.0,
                    ratio: 6.0,
                    attack_ms: 3.0,
                    release_ms: 80.0,
                },
                delay: DelayConfig {
                    enabled: false,
                    time_ms: 250.0,
                    feedback: 0.0,
                    mix: 0.0,
                },
                reverb: ReverbConfig {
                    enabled: false,
                    room_size: 0.2,
                    damping: 0.8,
                    mix: 0.0,
                },
                limiter_enabled: true,
                channel_gain_db: 4.0,
                pan: 0.0,
            }),
            "ambient space" => Some(Self {
                compressor: CompressorConfig {
                    enabled: true,
                    threshold_db: -20.0,
                    ratio: 2.0,
                    attack_ms: 15.0,
                    release_ms: 250.0,
                },
                delay: DelayConfig {
                    enabled: true,
                    time_ms: 375.0,
                    feedback: 0.45,
                    mix: 0.28,
                },
                reverb: ReverbConfig {
                    enabled: true,
                    room_size: 0.85,
                    damping: 0.25,
                    mix: 0.45,
                },
                limiter_enabled: true,
                channel_gain_db: 0.0,
                pan: 0.0,
            }),
            "dry" => Some(Self::default()),
            _ => None,
        }
    }

    /// Returns the named preset, or [`FxConfig::default`] if the name is unknown.
    pub fn from_preset(name: &str) -> Self {
        Self::preset(name).unwrap_or_default()
    }
}

/// Automatic make-up gain for a compressor's threshold and ratio.
pub fn compressor_makeup_db(threshold_db: f32, ratio: f32) -> f32 {
    let ratio = ratio.max(1.0) as f64;
    (COMP_MAKEUP_FACTOR * (1.0 - 1.0 / ratio) * (-threshold_db as f64).max(0.0))
        .min(COMP_MAX_MAKEUP_DB) as f32
}

/// Live meter readings shared between the audio thread and the UI.
///
/// Each field stores a non-negative `f32` as IEEE-754 bits in an `AtomicU32`;
/// use the accessor methods (or `f32::from_bits(field.load(Ordering::Relaxed))`)
/// to read levels.
#[derive(Clone, Default)]
pub struct FxMeters {
    pub peak_l: Arc<AtomicU32>,
    pub peak_r: Arc<AtomicU32>,
    pub rms_l: Arc<AtomicU32>,
    pub rms_r: Arc<AtomicU32>,
}

impl FxMeters {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&self) {
        self.peak_l.store(0, Ordering::Relaxed);
        self.peak_r.store(0, Ordering::Relaxed);
        self.rms_l.store(0, Ordering::Relaxed);
        self.rms_r.store(0, Ordering::Relaxed);
    }

    pub fn peak_l(&self) -> f32 {
        f32::from_bits(self.peak_l.load(Ordering::Relaxed))
    }

    pub fn peak_r(&self) -> f32 {
        f32::from_bits(self.peak_r.load(Ordering::Relaxed))
    }

    pub fn rms_l(&self) -> f32 {
        f32::from_bits(self.rms_l.load(Ordering::Relaxed))
    }

    pub fn rms_r(&self) -> f32 {
        f32::from_bits(self.rms_r.load(Ordering::Relaxed))
    }

    /// Returns `(peak_l, peak_r, rms_l, rms_r)`.
    pub fn snapshot(&self) -> (f32, f32, f32, f32) {
        (self.peak_l(), self.peak_r(), self.rms_l(), self.rms_r())
    }
}

struct Compressor {
    gain: f64,
    attack: f64,
    release: f64,
    threshold_db: f64,
    reduction_slope: f64,
    makeup_gain: f64,
}

impl Compressor {
    fn new(cfg: &CompressorConfig, sample_rate: f64) -> Self {
        let attack_s = (cfg.attack_ms as f64 * 0.001).max(0.0001);
        let release_s = (cfg.release_ms as f64 * 0.001).max(0.0001);
        let makeup_db = compressor_makeup_db(cfg.threshold_db, cfg.ratio) as f64;
        let makeup_gain = 10f64.powf(makeup_db / 20.0);
        Self {
            gain: makeup_gain,
            attack: 1.0 - (-1.0 / (sample_rate * attack_s)).exp(),
            release: 1.0 - (-1.0 / (sample_rate * release_s)).exp(),
            threshold_db: cfg.threshold_db as f64,
            reduction_slope: 1.0 - 1.0 / (cfg.ratio as f64).max(1.0),
            makeup_gain,
        }
    }

    fn process(&mut self, frame: &mut [f64]) {
        let level = frame.iter().take(2).fold(0.0_f64, |m, &s| m.max(s.abs()));
        let level_db = 20.0 * level.max(1e-6).log10();
        // Soft knee centred on the threshold, quadratic transition of KNEE_DB.
        let knee_start = self.threshold_db - KNEE_DB * 0.5;
        let over = level_db - knee_start;
        let reduction_db = if over <= 0.0 {
            0.0
        } else if over < KNEE_DB {
            self.reduction_slope * over * over / (2.0 * KNEE_DB)
        } else {
            self.reduction_slope * (level_db - self.threshold_db)
        };
        let target = self.makeup_gain * 10f64.powf(-reduction_db / 20.0);
        let coeff = if target < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain += (target - self.gain) * coeff;
        for s in frame.iter_mut().take(2) {
            *s *= self.gain;
        }
    }
}

struct PingPongDelay {
    buf_l: Box<[f64]>,
    buf_r: Box<[f64]>,
    write: usize,
    delay_samples: usize,
    feedback: f64,
    mix: f64,
}

impl PingPongDelay {
    fn new(cfg: &DelayConfig, sample_rate: f64) -> Self {
        let time_ms = cfg.time_ms.clamp(1.0, DELAY_MAX_MS) as f64;
        let delay_samples = ((time_ms * 0.001 * sample_rate).round() as usize).max(1);
        let len = delay_samples + 1;
        Self {
            buf_l: vec![0.0; len].into_boxed_slice(),
            buf_r: vec![0.0; len].into_boxed_slice(),
            write: 0,
            delay_samples,
            feedback: cfg.feedback.clamp(0.0, DELAY_MAX_FEEDBACK) as f64,
            mix: cfg.mix.clamp(0.0, 1.0) as f64,
        }
    }

    fn process(&mut self, frame: &mut [f64], channels: usize) {
        let len = self.buf_l.len();
        let read = if self.write >= self.delay_samples {
            self.write - self.delay_samples
        } else {
            self.write + len - self.delay_samples
        };
        let dry_wet = 1.0 - self.mix;
        if channels < 2 {
            let tap = self.buf_l[read];
            self.buf_l[self.write] = frame[0] + tap * self.feedback;
            frame[0] = frame[0] * dry_wet + tap * self.mix;
        } else {
            let tap_l = self.buf_l[read];
            let tap_r = self.buf_r[read];
            self.buf_l[self.write] = frame[0] + tap_r * self.feedback;
            self.buf_r[self.write] = frame[1] + tap_l * self.feedback;
            frame[0] = frame[0] * dry_wet + tap_r * self.mix;
            frame[1] = frame[1] * dry_wet + tap_l * self.mix;
        }
        self.write = (self.write + 1) % len;
    }
}

struct Comb {
    buf: Box<[f64]>,
    idx: usize,
    filter_store: f64,
    feedback: f64,
    damp: f64,
}

impl Comb {
    fn new(len: usize, feedback: f64, damp: f64) -> Self {
        Self {
            buf: vec![0.0; len].into_boxed_slice(),
            idx: 0,
            filter_store: 0.0,
            feedback,
            damp,
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let out = self.buf[self.idx];
        let filtered = out * (1.0 - self.damp) + self.filter_store * self.damp;
        self.filter_store = filtered;
        self.buf[self.idx] = input + filtered * self.feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct Allpass {
    buf: Box<[f64]>,
    idx: usize,
    feedback: f64,
}

impl Allpass {
    fn new(len: usize, feedback: f64) -> Self {
        Self {
            buf: vec![0.0; len].into_boxed_slice(),
            idx: 0,
            feedback,
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let delayed = self.buf[self.idx];
        let out = delayed - input * self.feedback;
        self.buf[self.idx] = input + out * self.feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct ReverbChannel {
    combs: [Comb; 4],
    allpass: [Allpass; 2],
}

impl ReverbChannel {
    fn process(&mut self, input: f64) -> f64 {
        let mut sum = 0.0;
        for comb in &mut self.combs {
            sum += comb.process(input);
        }
        let mut out = sum * 0.25;
        for ap in &mut self.allpass {
            out = ap.process(out);
        }
        out
    }
}

struct SchroederReverb {
    left: ReverbChannel,
    right: ReverbChannel,
    mix: f64,
}

impl SchroederReverb {
    fn new(cfg: &ReverbConfig, sample_rate: f64) -> Self {
        let scale = sample_rate / REVERB_REF_RATE;
        let room = cfg.room_size.clamp(0.0, 1.0) as f64;
        let room_scale = 0.7 + 0.6 * room;
        let feedback = 0.72 + 0.23 * room;
        let damp = (0.15 + 0.75 * cfg.damping.clamp(0.0, 1.0) as f64).min(0.95);
        let make_combs = |spread: [usize; 4]| {
            std::array::from_fn(|i| {
                let len = ((COMB_BASE_SAMPLES[i] + spread[i]) as f64 * scale * room_scale)
                    .round()
                    .max(8.0) as usize;
                Comb::new(len, feedback, damp)
            })
        };
        let make_allpass = |spread: [usize; 2]| {
            std::array::from_fn(|i| {
                let len = ((ALLPASS_BASE_SAMPLES[i] + spread[i]) as f64 * scale * room_scale)
                    .round()
                    .max(4.0) as usize;
                Allpass::new(len, 0.5)
            })
        };
        Self {
            left: ReverbChannel {
                combs: make_combs([0; 4]),
                allpass: make_allpass([0; 2]),
            },
            right: ReverbChannel {
                combs: make_combs(COMB_SPREAD_SAMPLES),
                allpass: make_allpass(ALLPASS_SPREAD_SAMPLES),
            },
            mix: cfg.mix.clamp(0.0, 1.0) as f64,
        }
    }

    fn process(&mut self, frame: &mut [f64], channels: usize) {
        let dry_wet = 1.0 - self.mix;
        let wet_l = self.left.process(frame[0]);
        frame[0] = frame[0] * dry_wet + wet_l * self.mix;
        if channels >= 2 {
            let wet_r = self.right.process(frame[1]);
            frame[1] = frame[1] * dry_wet + wet_r * self.mix;
        }
    }
}

/// Soft-knee brickwall limiter with a hard -0.3 dBFS asymptote.
fn brickwall(x: f64) -> f64 {
    let mag = x.abs();
    if !mag.is_finite() {
        return 0.0;
    }
    if mag <= LIMITER_KNEE {
        return x;
    }
    let span = LIMITER_CEILING - LIMITER_KNEE;
    let limited = LIMITER_KNEE + span * ((mag - LIMITER_KNEE) / span).tanh();
    limited.copysign(x)
}

struct FxState {
    compressor: Option<Compressor>,
    delay: Option<PingPongDelay>,
    reverb: Option<SchroederReverb>,
    channel_gain: f64,
    pan_l: f64,
    pan_r: f64,
    limiter_enabled: bool,
    rms_decay: f64,
    rms_l: f64,
    rms_r: f64,
}

impl FxState {
    fn new(cfg: &FxConfig, sample_rate: f64) -> Self {
        let pan = cfg.pan.clamp(-1.0, 1.0) as f64;
        let (pan_l, pan_r) = if pan == 0.0 {
            (1.0, 1.0)
        } else {
            let angle = (pan + 1.0) * FRAC_PI_4;
            (angle.cos() * SQRT_2, angle.sin() * SQRT_2)
        };
        Self {
            compressor: cfg
                .compressor
                .enabled
                .then(|| Compressor::new(&cfg.compressor, sample_rate)),
            delay: cfg
                .delay
                .enabled
                .then(|| PingPongDelay::new(&cfg.delay, sample_rate)),
            reverb: cfg
                .reverb
                .enabled
                .then(|| SchroederReverb::new(&cfg.reverb, sample_rate)),
            channel_gain: 10f64.powf((cfg.channel_gain_db as f64).clamp(-60.0, 24.0) / 20.0),
            pan_l,
            pan_r,
            limiter_enabled: cfg.limiter_enabled,
            rms_decay: (-1.0 / (sample_rate * RMS_WINDOW_SECS)).exp(),
            rms_l: 0.0,
            rms_r: 0.0,
        }
    }

    fn process(&mut self, frame: &mut [f64], meters: &FxMeters) {
        let channels = frame.len();
        if let Some(comp) = &mut self.compressor {
            comp.process(frame);
        }
        if let Some(delay) = &mut self.delay {
            delay.process(frame, channels);
        }
        if let Some(reverb) = &mut self.reverb {
            reverb.process(frame, channels);
        }
        for s in frame.iter_mut() {
            *s *= self.channel_gain;
        }
        if channels >= 2 {
            // Constant-power pan law with unity centre gain.
            frame[0] *= self.pan_l;
            frame[1] *= self.pan_r;
        }
        for s in frame.iter_mut() {
            *s = if self.limiter_enabled {
                brickwall(*s)
            } else {
                s.clamp(-1.0, 1.0)
            };
            if !s.is_finite() {
                *s = 0.0;
            }
        }

        let l = frame[0] as f32;
        meters
            .peak_l
            .fetch_max(l.abs().to_bits(), Ordering::Relaxed);
        let r = if channels >= 2 { frame[1] as f32 } else { l };
        meters
            .peak_r
            .fetch_max(r.abs().to_bits(), Ordering::Relaxed);
        let rms_alpha = 1.0 - self.rms_decay;
        self.rms_l = self.rms_l * self.rms_decay + rms_alpha * (l as f64 * l as f64);
        self.rms_r = self.rms_r * self.rms_decay + rms_alpha * (r as f64 * r as f64);
        meters
            .rms_l
            .store((self.rms_l.sqrt() as f32).to_bits(), Ordering::Relaxed);
        meters
            .rms_r
            .store((self.rms_r.sqrt() as f32).to_bits(), Ordering::Relaxed);
    }
}

/// A `rodio::Source` adapter applying the configured post-FX chain in order:
/// compressor, ping-pong delay, Schroeder reverb, channel gain, pan and limiter.
pub struct FxChain<S> {
    inner: S,
    config: FxConfig,
    state: FxState,
    meters: FxMeters,
    frame: Vec<f64>,
    out_frame: Vec<f32>,
    out_pos: usize,
}

impl<S: Source<Item = f32>> FxChain<S> {
    pub fn new(inner: S, config: &FxConfig) -> Self {
        Self::with_meters(inner, config, FxMeters::new())
    }

    pub fn with_meters(inner: S, config: &FxConfig, meters: FxMeters) -> Self {
        let rate = inner.sample_rate().get().max(1) as f64;
        let channels = inner.channels().get().max(1) as usize;
        Self {
            inner,
            config: *config,
            state: FxState::new(config, rate),
            meters,
            frame: vec![0.0; channels],
            out_frame: vec![0.0; channels],
            out_pos: channels,
        }
    }

    /// Alias for [`FxChain::with_meters`].
    pub fn new_with_meters(inner: S, config: &FxConfig, meters: FxMeters) -> Self {
        Self::with_meters(inner, config, meters)
    }

    pub fn meters(&self) -> FxMeters {
        self.meters.clone()
    }

    pub fn config(&self) -> FxConfig {
        self.config
    }

    /// Reconfigures the chain and rebuilds its time-constant dependent state.
    pub fn set_config(&mut self, config: &FxConfig) {
        let rate = self.inner.sample_rate().get().max(1) as f64;
        self.config = *config;
        self.state = FxState::new(config, rate);
    }

    pub fn reset_meters(&mut self) {
        self.state.rms_l = 0.0;
        self.state.rms_r = 0.0;
        self.meters.reset();
    }
}

impl<S: Source<Item = f32>> Iterator for FxChain<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.out_pos < self.out_frame.len() {
            let sample = self.out_frame[self.out_pos];
            self.out_pos += 1;
            return Some(sample);
        }
        for slot in &mut self.frame {
            *slot = self.inner.next()? as f64;
        }
        self.state.process(&mut self.frame, &self.meters);
        for (out, &sample) in self.out_frame.iter_mut().zip(&self.frame) {
            *out = sample as f32;
        }
        self.out_pos = 1;
        Some(self.out_frame[0])
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let buffered = self.out_frame.len().saturating_sub(self.out_pos);
        let (lo, hi) = self.inner.size_hint();
        (
            lo.saturating_add(buffered),
            hi.map(|h| h.saturating_add(buffered)),
        )
    }
}

impl<S: Source<Item = f32>> Source for FxChain<S> {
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
