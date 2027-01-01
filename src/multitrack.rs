//! Multi-track arrangement sessions and offline stereo mixdown.
//!
//! Sessions are stored as JSON at `<config>/sessions/<name>.sgsession`
//! (format `soundgiraffe-multitrack`, version 1) and written atomically.
//! [`render_mixdown`] decodes every clip on every active track, places it on a
//! sample-accurate stereo timeline and encodes the result through
//! [`crate::recorder::write_audio_with_depth`] in 24-bit PCM by default.

use crate::fx::FxConfig;
use crate::recorder::{PcmBitDepth, RecordFormat, write_audio_with_depth};
use rodio::{ChannelCount, Decoder, SampleRate, Source};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const SESSION_FORMAT: &str = "soundgiraffe-multitrack";
pub const SESSION_VERSION: u32 = 1;
pub const SESSION_EXTENSION: &str = ".sgsession";
const MAX_SESSION_BYTES: u64 = 4 * 1024 * 1024;
const MAX_NAME_LEN: usize = 128;

/// Upper bound on the rendered arrangement length.
pub const MAX_MIXDOWN_MS: u64 = 10 * 60 * 1000;
/// Upper bound on the stereo `f32` mix buffer.
pub const MAX_MIXDOWN_BYTES: usize = 64 * 1024 * 1024;
const MIX_CHANNELS: u16 = 2;
const LIMITER_THRESHOLD: f32 = 0.85;
const LIMITER_CEILING: f32 = 1.0;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// One audio clip on a track lane.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TrackClip {
    pub path: String,
    /// Timeline position of the clip's first sample, in milliseconds.
    pub offset_ms: u64,
    /// Source trim-in relative to the file's start, in milliseconds.
    pub start_ms: u64,
    /// Optional source trim-out relative to the file's start, in milliseconds.
    pub end_ms: Option<u64>,
    pub gain_db: f32,
}

impl Default for TrackClip {
    fn default() -> Self {
        Self {
            path: String::new(),
            offset_ms: 0,
            start_ms: 0,
            end_ms: None,
            gain_db: 0.0,
        }
    }
}

/// A single track in a multitrack arrangement.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TrackLane {
    pub id: String,
    pub name: String,
    pub color: String,
    pub muted: bool,
    pub solo: bool,
    pub gain_db: f32,
    /// -1.0 = hard left, 0.0 = centre, +1.0 = hard right.
    pub pan: f32,
    pub clips: Vec<TrackClip>,
}

impl TrackLane {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            color: "#4f8ef7".to_string(),
            muted: false,
            solo: false,
            gain_db: 0.0,
            pan: 0.0,
            clips: Vec::new(),
        }
    }
}

/// Saved arrangement, including tempo, loop range and master FX settings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MultitrackSession {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub sample_rate: u32,
    pub tempo_bpm: f32,
    pub time_signature: (u8, u8),
    pub loop_start_ms: u64,
    pub loop_end_ms: u64,
    pub tracks: Vec<TrackLane>,
    #[serde(with = "fx_serde")]
    pub master_fx: FxConfig,
}

impl MultitrackSession {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format: SESSION_FORMAT.to_string(),
            version: SESSION_VERSION,
            name: name.into(),
            sample_rate: 44_100,
            tempo_bpm: 120.0,
            time_signature: (4, 4),
            loop_start_ms: 0,
            loop_end_ms: 0,
            tracks: Vec::new(),
            master_fx: FxConfig::default(),
        }
    }

    /// Path of the named session inside `<config>/sessions/`.
    pub fn path_for(name: &str) -> Result<PathBuf, String> {
        if !is_safe_name(name) {
            return Err(format!("invalid session name '{name}'"));
        }
        Ok(crate::paths::file("sessions").join(format!("{name}{SESSION_EXTENSION}")))
    }

    /// Default save path of this session.
    pub fn path(&self) -> Result<PathBuf, String> {
        Self::path_for(&self.name)
    }

    /// Load a session by name from `<config>/sessions/<name>.sgsession`, or
    /// directly from a path if `target` contains a directory component.
    pub fn load(target: impl AsRef<Path>) -> Result<Self, String> {
        let path = resolve_load_path(target.as_ref())?;
        Self::load_path(&path)
    }

    /// Load a session from an explicit path.
    pub fn load_path(path: &Path) -> Result<Self, String> {
        let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.len() > MAX_SESSION_BYTES {
            return Err(format!(
                "{}: session exceeds {MAX_SESSION_BYTES} byte limit",
                path.display()
            ));
        }
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut text = String::new();
        file.take(MAX_SESSION_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let session: Self = serde_json::from_str(&text)
            .map_err(|e| format!("{}: invalid session JSON: {e}", path.display()))?;
        if session.format != SESSION_FORMAT {
            return Err(format!(
                "{}: unexpected session format '{}'",
                path.display(),
                session.format
            ));
        }
        if session.version != SESSION_VERSION {
            return Err(format!(
                "{}: unsupported session version {}",
                path.display(),
                session.version
            ));
        }
        session.validate()?;
        Ok(session)
    }

    /// Save atomically at `<config>/sessions/<name>.sgsession`.
    pub fn save(&self) -> Result<(), String> {
        self.save_path(&self.path()?)
    }

    /// Save atomically at an explicit path.
    pub fn save_path(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize session: {e}"))?;
        atomic_write(path, json.as_bytes())
    }

    fn validate(&self) -> Result<(), String> {
        if self.sample_rate == 0 {
            return Err("session sample_rate must be greater than zero".to_string());
        }
        if !self.tempo_bpm.is_finite() || self.tempo_bpm <= 0.0 {
            return Err("session tempo_bpm must be a positive finite number".to_string());
        }
        if self.time_signature.0 == 0 || self.time_signature.1 == 0 {
            return Err(
                "session time_signature must have positive numerator and denominator".to_string(),
            );
        }
        for track in &self.tracks {
            if !track.gain_db.is_finite() || !track.pan.is_finite() {
                return Err(format!(
                    "track '{}': gain_db and pan must be finite",
                    track.name
                ));
            }
            for clip in &track.clips {
                if !clip.gain_db.is_finite() {
                    return Err(format!(
                        "track '{}' clip '{}': gain_db must be finite",
                        track.name, clip.path
                    ));
                }
            }
        }
        Ok(())
    }

    /// End of the arrangement in milliseconds, taken from the furthest clip.
    pub fn duration_ms(&self) -> u64 {
        let mut end = 0u64;
        for track in &self.tracks {
            for clip in &track.clips {
                let length = clip_duration_ms(clip).unwrap_or(0);
                end = end.max(clip.offset_ms.saturating_add(length));
            }
        }
        end
    }

    /// Tracks that contribute to the mix.
    ///
    /// Mute always wins: muted tracks are silent, and when at least one track
    /// is soloed only non-muted soloed tracks are active.
    pub fn active_tracks(&self) -> Vec<&TrackLane> {
        let any_solo = self.tracks.iter().any(|t| t.solo);
        self.tracks
            .iter()
            .filter(|t| {
                if any_solo {
                    t.solo && !t.muted
                } else {
                    !t.muted
                }
            })
            .collect()
    }
}

/// Summary of a completed mixdown.
#[derive(Clone, Debug, PartialEq)]
pub struct MixdownReport {
    pub path: PathBuf,
    pub frames: usize,
    pub channels: u16,
    pub sample_rate: u32,
    pub duration_ms: u64,
    pub clips_rendered: usize,
    pub peak: f32,
    pub bytes: u64,
}

/// Render the arrangement to an audio file.
///
/// Active clips are decoded with [`crate::audio_edit::decode_samples`], trimmed
/// to `[start_ms, end_ms)`, resampled linearly to `session.sample_rate` when
/// needed and summed into a stereo buffer with clip gain, track gain,
/// constant-power pan and a soft limiter. The master FX chain is applied
/// before limiting. The output format follows `out_path`'s extension
/// (`wav`, `au`, `ogg`, `mp3`, `aac`, `flac`), defaulting to 24-bit WAV.
/// Arrangements longer than 10 minutes or exceeding 64 MiB of mix buffer are
/// rejected.
pub fn render_mixdown(
    session: &MultitrackSession,
    out_path: &Path,
) -> Result<MixdownReport, String> {
    session.validate()?;
    let ext = out_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let format = match RecordFormat::from_extension(ext) {
        Some(format) => format,
        None if ext.is_empty() => RecordFormat::Wav,
        None => {
            return Err(format!(
                "unsupported audio extension '{ext}' for {}",
                out_path.display()
            ));
        }
    };

    let duration_ms = session.duration_ms();
    if duration_ms > MAX_MIXDOWN_MS {
        return Err(format!(
            "arrangement duration {duration_ms} ms exceeds {MAX_MIXDOWN_MS} ms mixdown limit"
        ));
    }
    let frames = ms_to_frames(duration_ms, session.sample_rate);
    let buffer_bytes = frames * MIX_CHANNELS as usize * std::mem::size_of::<f32>();
    if buffer_bytes > MAX_MIXDOWN_BYTES {
        return Err(format!(
            "mix buffer {buffer_bytes} bytes exceeds {MAX_MIXDOWN_BYTES} byte limit"
        ));
    }

    let mut mix = vec![0.0_f32; frames * MIX_CHANNELS as usize];
    let mut clips_rendered = 0usize;
    for track in session.active_tracks() {
        let track_gain = db_to_gain(track.gain_db);
        let (pan_l, pan_r) = pan_gains(track.pan);
        for clip in &track.clips {
            let rendered = mix_clip(
                &mut mix,
                frames,
                session.sample_rate,
                clip,
                track_gain * db_to_gain(clip.gain_db),
                pan_l,
                pan_r,
            )
            .map_err(|e| format!("track '{}' clip '{}': {e}", track.name, clip.path))?;
            if rendered > 0 {
                clips_rendered += 1;
            }
        }
    }

    let buffer = rodio::buffer::SamplesBuffer::new(
        ChannelCount::new(MIX_CHANNELS).expect("mix channels are non-zero"),
        SampleRate::new(session.sample_rate).expect("session sample_rate is validated"),
        mix,
    );
    let chain = crate::fx::FxChain::new(buffer, &session.master_fx);
    let mut mastered: Vec<f32> = chain.collect();
    if mastered.len() < frames * MIX_CHANNELS as usize {
        mastered.resize(frames * MIX_CHANNELS as usize, 0.0);
    }
    let mut peak = 0.0_f32;
    for sample in &mut mastered {
        *sample = soft_limit(*sample);
        peak = peak.max(sample.abs());
    }

    write_audio_with_depth(
        out_path,
        &mastered,
        MIX_CHANNELS,
        session.sample_rate,
        format,
        PcmBitDepth::TwentyFour,
    )?;
    let bytes = fs::metadata(out_path)
        .map_err(|e| format!("{}: {e}", out_path.display()))?
        .len();
    Ok(MixdownReport {
        path: out_path.to_path_buf(),
        frames,
        channels: MIX_CHANNELS,
        sample_rate: session.sample_rate,
        duration_ms,
        clips_rendered,
        peak,
        bytes,
    })
}

fn mix_clip(
    mix: &mut [f32],
    total_frames: usize,
    sample_rate: u32,
    clip: &TrackClip,
    gain: f32,
    pan_l: f32,
    pan_r: f32,
) -> Result<usize, String> {
    let dest_start = ms_to_frames(clip.offset_ms, sample_rate);
    let window_frames = total_frames.saturating_sub(dest_start);
    // Decode at least a small prefix even when the timeline has no room, so
    // missing or undecodable clip sources are always reported.
    let max_samples = if window_frames == 0 {
        1_024
    } else {
        (window_frames.saturating_mul(4) + 4).min(MAX_MIXDOWN_BYTES / 4)
    };
    let (samples, channels, clip_rate) =
        crate::audio_edit::decode_samples(Path::new(&clip.path), max_samples)?;
    if window_frames == 0 {
        return Ok(0);
    }
    let ch = channels as usize;
    let decoded_frames = samples.len() / ch;
    let src_start = ms_to_frames(clip.start_ms, clip_rate).min(decoded_frames);
    let src_end = clip
        .end_ms
        .map(|ms| ms_to_frames(ms, clip_rate))
        .unwrap_or(decoded_frames)
        .min(decoded_frames);
    if src_end <= src_start {
        return Ok(0);
    }
    let src_frames = src_end - src_start;
    let out_frames = if clip_rate == sample_rate {
        src_frames.min(window_frames)
    } else {
        let scaled = (src_frames as f64 * sample_rate as f64 / clip_rate as f64).ceil() as usize;
        scaled.min(window_frames)
    };
    if out_frames == 0 {
        return Ok(0);
    }

    let gain_l = gain * pan_l;
    let gain_r = gain * pan_r;
    let ratio = clip_rate as f64 / sample_rate as f64;
    for frame in 0..out_frames {
        let (left, right) = if clip_rate == sample_rate {
            sample_pair(&samples, (src_start + frame) * ch, ch)
        } else {
            let pos = src_start as f64 + frame as f64 * ratio;
            let idx = pos.floor() as usize;
            if idx >= src_end {
                break;
            }
            let next = (idx + 1).min(src_end - 1);
            let frac = (pos - idx as f64) as f32;
            let (l0, r0) = sample_pair(&samples, idx * ch, ch);
            let (l1, r1) = sample_pair(&samples, next * ch, ch);
            (l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac)
        };
        let out = (dest_start + frame) * MIX_CHANNELS as usize;
        mix[out] += left * gain_l;
        mix[out + 1] += right * gain_r;
    }
    Ok(out_frames)
}

fn sample_pair(samples: &[f32], base: usize, channels: usize) -> (f32, f32) {
    let left = samples[base];
    let right = if channels >= 2 {
        samples[base + 1]
    } else {
        left
    };
    (left, right)
}

fn clip_duration_ms(clip: &TrackClip) -> Option<u64> {
    if let Some(end_ms) = clip.end_ms {
        return Some(end_ms.saturating_sub(clip.start_ms));
    }
    let file = File::open(&clip.path).ok()?;
    let decoder = Decoder::new(BufReader::new(file)).ok()?;
    let duration = decoder.total_duration()?;
    let total_ms = (duration.as_secs_f64() * 1000.0).round() as u64;
    Some(total_ms.saturating_sub(clip.start_ms))
}

fn ms_to_frames(ms: u64, sample_rate: u32) -> usize {
    ((ms as u128 * sample_rate as u128 / 1000).min(usize::MAX as u128)) as usize
}

fn db_to_gain(db: f32) -> f32 {
    10f64.powf(db.clamp(-120.0, 24.0) as f64 / 20.0) as f32
}

/// Constant-power pan law with unity centre gain, matching [`FxConfig`].
fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    if pan == 0.0 {
        return (1.0, 1.0);
    }
    let angle = (pan + 1.0) as f64 * std::f64::consts::FRAC_PI_4;
    (
        (angle.cos() * std::f64::consts::SQRT_2) as f32,
        (angle.sin() * std::f64::consts::SQRT_2) as f32,
    )
}

fn soft_limit(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let abs = sample.abs();
    if abs <= LIMITER_THRESHOLD {
        return sample;
    }
    let headroom = LIMITER_CEILING - LIMITER_THRESHOLD;
    let limited = LIMITER_THRESHOLD + headroom * ((abs - LIMITER_THRESHOLD) / headroom).tanh();
    limited.copysign(sample)
}

/// Serde bridge for [`FxConfig`], whose fields are mirrored here so session
/// files keep the documented nested layout without requiring derives on `fx`.
mod fx_serde {
    use crate::fx::{CompressorConfig, DelayConfig, FxConfig, ReverbConfig};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct StoredCompressor {
        enabled: bool,
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
    }

    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct StoredDelay {
        enabled: bool,
        time_ms: f32,
        feedback: f32,
        mix: f32,
    }

    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct StoredReverb {
        enabled: bool,
        room_size: f32,
        damping: f32,
        mix: f32,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(default)]
    struct StoredFx {
        compressor: StoredCompressor,
        delay: StoredDelay,
        reverb: StoredReverb,
        limiter_enabled: bool,
        channel_gain_db: f32,
        pan: f32,
    }

    impl Default for StoredFx {
        fn default() -> Self {
            Self::from(FxConfig::default())
        }
    }

    impl From<FxConfig> for StoredFx {
        fn from(cfg: FxConfig) -> Self {
            Self {
                compressor: StoredCompressor {
                    enabled: cfg.compressor.enabled,
                    threshold_db: cfg.compressor.threshold_db,
                    ratio: cfg.compressor.ratio,
                    attack_ms: cfg.compressor.attack_ms,
                    release_ms: cfg.compressor.release_ms,
                },
                delay: StoredDelay {
                    enabled: cfg.delay.enabled,
                    time_ms: cfg.delay.time_ms,
                    feedback: cfg.delay.feedback,
                    mix: cfg.delay.mix,
                },
                reverb: StoredReverb {
                    enabled: cfg.reverb.enabled,
                    room_size: cfg.reverb.room_size,
                    damping: cfg.reverb.damping,
                    mix: cfg.reverb.mix,
                },
                limiter_enabled: cfg.limiter_enabled,
                channel_gain_db: cfg.channel_gain_db,
                pan: cfg.pan,
            }
        }
    }

    impl From<StoredFx> for FxConfig {
        fn from(s: StoredFx) -> Self {
            Self {
                compressor: CompressorConfig {
                    enabled: s.compressor.enabled,
                    threshold_db: s.compressor.threshold_db,
                    ratio: s.compressor.ratio,
                    attack_ms: s.compressor.attack_ms,
                    release_ms: s.compressor.release_ms,
                },
                delay: DelayConfig {
                    enabled: s.delay.enabled,
                    time_ms: s.delay.time_ms,
                    feedback: s.delay.feedback,
                    mix: s.delay.mix,
                },
                reverb: ReverbConfig {
                    enabled: s.reverb.enabled,
                    room_size: s.reverb.room_size,
                    damping: s.reverb.damping,
                    mix: s.reverb.mix,
                },
                limiter_enabled: s.limiter_enabled,
                channel_gain_db: s.channel_gain_db,
                pan: s.pan,
            }
        }
    }

    pub fn serialize<S: Serializer>(cfg: &FxConfig, serializer: S) -> Result<S::Ok, S::Error> {
        StoredFx::from(*cfg).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FxConfig, D::Error> {
        Ok(FxConfig::from(StoredFx::deserialize(deserializer)?))
    }
}

fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| !c.is_control() && c != '/' && c != '\\')
}

fn resolve_load_path(target: &Path) -> Result<PathBuf, String> {
    if target.is_absolute() || target.components().count() > 1 {
        return Ok(target.to_path_buf());
    }
    let name = target
        .to_str()
        .ok_or_else(|| "session name must be valid UTF-8".to_string())?;
    let name = name.strip_suffix(SESSION_EXTENSION).unwrap_or(name);
    MultitrackSession::path_for(name)
}

fn temp_path(dest: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = dest.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    dest.with_file_name(format!(".{name}.tmp-{}-{seq}", std::process::id()))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create session directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let tmp = temp_path(path);
    let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    file.write_all(bytes)
        .and_then(|_| file.flush())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    drop(file);
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) if path.exists() => {
            fs::remove_file(path).map_err(|_| format!("{}: {e}", path.display()))?;
            fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(format!("{}: {e}", path.display()))
        }
    }
}
