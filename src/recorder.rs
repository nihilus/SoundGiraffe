//! Bounded audio recording and encoding.
//!
//! Uncompressed formats (16-bit or 24-bit signed PCM) are encoded and decoded
//! in pure Rust: RIFF/WAVE (`.wav`) and Sun/NeXT AU (`.au`). WAV compression
//! (IMA ADPCM 4-bit, G.711 µ-law and A-law 8-bit) is also encoded and decoded
//! in pure Rust. FLAC (`.flac`) is
//! encoded in pure Rust with `flacenc`. Ogg Vorbis (`.ogg`), MP3 (`.mp3`) and
//! ADTS AAC (`.aac`) are encoded by invoking `ffmpeg` with piped s16le PCM.
//! Uses `rodio::microphone::MicrophoneBuilder` together with `rodio::Source`
//! (`take_duration`) for default-input capture. Microphone support requires the
//! `recording` feature of `rodio`, which is enabled by `rodio`'s default
//! features (`rodio = { version = "0.23", features = ["recording"] }`).

use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use rodio::{ChannelCount, SampleRate, Source};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_MAX_SECONDS: u32 = 600;
const DEFAULT_SAMPLE_RATE: u32 = 44_100;
const DEFAULT_CHANNELS: u16 = 2;
const MAX_AUDIO_BYTES: u64 = 512 * 1024 * 1024;
const WAV_HEADER_BYTES: usize = 44;
const AU_HEADER_BYTES: usize = 24;
const AU_MAGIC: u32 = 0x1ADF_BEA7;
const AU_UNKNOWN_SIZE: u32 = u32::MAX;
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(120);
const FFMPEG_POLL_INTERVAL: Duration = Duration::from_millis(20);
const FFMPEG_STDERR_LIMIT: usize = 64 * 1024;
const PCM_WRITE_CHUNK_BYTES: usize = 8_192;
const ADPCM_SAMPLES_PER_BLOCK: usize = 64;
const ADPCM_FRAMES_PER_BLOCK: usize = ADPCM_SAMPLES_PER_BLOCK + 1;
const ADPCM_HEADER_BYTES_PER_CHANNEL: usize = 4;
const ADPCM_DATA_BYTES_PER_CHANNEL: usize = 32;
const ADPCM_BLOCK_BYTES_PER_CHANNEL: usize =
    ADPCM_HEADER_BYTES_PER_CHANNEL + ADPCM_DATA_BYTES_PER_CHANNEL;
const ADPCM_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const ADPCM_INDEX_TABLE: [i8; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const G711_SEGMENT_ENDS: [i32; 8] = [0xFF, 0x1FF, 0x3FF, 0x7FF, 0xFFF, 0x1FFF, 0x3FFF, 0x7FFF];
const RECORDING_FEATURE_HINT: &str = "recording requires the rodio `recording` feature \
     (enabled by rodio's default features; if rodio is declared with \
     default-features = false, add features = [\"recording\"] to the rodio dependency)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PcmBitDepth {
    #[default]
    Sixteen,
    TwentyFour,
}

impl PcmBitDepth {
    pub fn wav_bit_depth(self) -> u16 {
        match self {
            Self::Sixteen => 16,
            Self::TwentyFour => 24,
        }
    }

    pub fn au_encoding(self) -> u32 {
        match self {
            Self::Sixteen => 3,
            Self::TwentyFour => 4,
        }
    }

    fn bytes_per_sample(self) -> usize {
        (self.wav_bit_depth() / 8) as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordFormat {
    #[default]
    Wav,
    Au,
    Ogg,
    Mp3,
    Aac,
    Flac,
}

impl RecordFormat {
    pub const ALL: [Self; 6] = [
        Self::Wav,
        Self::Au,
        Self::Ogg,
        Self::Mp3,
        Self::Aac,
        Self::Flac,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Au => "au",
            Self::Ogg => "ogg",
            Self::Mp3 => "mp3",
            Self::Aac => "aac",
            Self::Flac => "flac",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Wav => "audio/wav",
            Self::Au => "audio/basic",
            Self::Ogg => "audio/ogg",
            Self::Mp3 => "audio/mpeg",
            Self::Aac => "audio/aac",
            Self::Flac => "audio/flac",
        }
    }

    pub fn is_compressed(self) -> bool {
        !matches!(self, Self::Wav | Self::Au)
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "wav" | "wave" => Some(Self::Wav),
            "au" | "snd" => Some(Self::Au),
            "ogg" | "oga" => Some(Self::Ogg),
            "mp3" => Some(Self::Mp3),
            "aac" => Some(Self::Aac),
            "flac" => Some(Self::Flac),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WavCompression {
    #[default]
    Pcm16,
    AdpcmIma,
    Mulaw,
    Alaw,
}

impl WavCompression {
    pub fn extension(self) -> &'static str {
        "wav"
    }

    pub fn bits_per_sample(self) -> u16 {
        match self {
            Self::Pcm16 => 16,
            Self::AdpcmIma => 4,
            Self::Mulaw | Self::Alaw => 8,
        }
    }

    pub fn compression_ratio_estimate(self) -> f32 {
        match self {
            Self::Pcm16 => 1.0,
            Self::AdpcmIma => 4.0,
            Self::Mulaw | Self::Alaw => 2.0,
        }
    }

    fn format_tag(self) -> u16 {
        match self {
            Self::Pcm16 => 0x0001,
            Self::AdpcmIma => 0x0011,
            Self::Mulaw => 0x0007,
            Self::Alaw => 0x0006,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecorderConfig {
    pub max_seconds: u32,
    pub sample_rate: u32,
    pub channels: u16,
    pub format: RecordFormat,
    pub bit_depth: PcmBitDepth,
    pub compression: WavCompression,
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            max_seconds: DEFAULT_MAX_SECONDS,
            sample_rate: DEFAULT_SAMPLE_RATE,
            channels: DEFAULT_CHANNELS,
            format: RecordFormat::Wav,
            bit_depth: PcmBitDepth::Sixteen,
            compression: WavCompression::Pcm16,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl Recording {
    pub fn duration_ms(&self) -> u64 {
        if self.sample_rate == 0 || self.channels == 0 {
            return 0;
        }
        let frames = self.samples.len() as u128 / self.channels as u128;
        (frames * 1000 / self.sample_rate as u128) as u64
    }

    pub fn peak(&self) -> f32 {
        self.samples.iter().map(|s| s.abs()).fold(0.0f32, f32::max)
    }
}

fn sample_to_pcm16(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    let clamped = sample.clamp(-1.0, 1.0);
    let scaled = if clamped < 0.0 {
        clamped * 32768.0
    } else {
        clamped * 32767.0
    };
    scaled.round() as i16
}

fn sample_to_pcm24(sample: f32) -> i32 {
    if !sample.is_finite() {
        return 0;
    }
    let clamped = sample.clamp(-1.0, 1.0);
    let scaled = if clamped < 0.0 {
        clamped * 8_388_608.0
    } else {
        clamped * 8_388_607.0
    };
    scaled.round() as i32
}

fn write_le_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_le_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_be_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn write_le_s24(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes()[..3]);
}

fn write_be_s24(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_be_bytes()[1..4]);
}

fn le_u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn le_u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn be_u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn sign_extend_24(raw: u32) -> i32 {
    (raw << 8) as i32 >> 8
}

fn le_s24_at(bytes: &[u8], offset: usize) -> i32 {
    let raw = u32::from(bytes[offset])
        | (u32::from(bytes[offset + 1]) << 8)
        | (u32::from(bytes[offset + 2]) << 16);
    sign_extend_24(raw)
}

fn be_s24_at(bytes: &[u8], offset: usize) -> i32 {
    let raw = (u32::from(bytes[offset]) << 16)
        | (u32::from(bytes[offset + 1]) << 8)
        | u32::from(bytes[offset + 2]);
    sign_extend_24(raw)
}

fn validate_params(samples: &[f32], channels: u16, sample_rate: u32) -> Result<(), String> {
    if channels == 0 {
        return Err("audio channels must be greater than zero".to_string());
    }
    if sample_rate == 0 {
        return Err("audio sample rate must be greater than zero".to_string());
    }
    if samples.len() % channels as usize != 0 {
        return Err(format!(
            "sample count {} is not a multiple of {channels} channels",
            samples.len()
        ));
    }
    Ok(())
}

fn check_audio_limit(total_bytes: u64, format: RecordFormat) -> Result<(), String> {
    if total_bytes > MAX_AUDIO_BYTES {
        return Err(format!(
            "{format:?} size {total_bytes} bytes exceeds the 512 MiB recording limit"
        ));
    }
    Ok(())
}

/// Returns whether `bytes` begins with the magic bytes expected for `format`.
pub fn is_valid_magic(bytes: &[u8], format: RecordFormat) -> bool {
    match format {
        RecordFormat::Wav => {
            bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
        }
        RecordFormat::Au => bytes.len() >= 4 && be_u32_at(bytes, 0) == AU_MAGIC,
        RecordFormat::Ogg => bytes.len() >= 4 && &bytes[0..4] == b"OggS",
        RecordFormat::Mp3 => {
            bytes.len() >= 3
                && (&bytes[0..3] == b"ID3" || (bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0))
        }
        RecordFormat::Aac => bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xF6) == 0xF0,
        RecordFormat::Flac => bytes.len() >= 4 && &bytes[0..4] == b"fLaC",
    }
}

fn encode_wav_data(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    depth: PcmBitDepth,
) -> Result<Vec<u8>, String> {
    validate_params(samples, channels, sample_rate)?;
    let bytes_per_sample = depth.bytes_per_sample();
    let block_align = channels as u64 * bytes_per_sample as u64;
    if block_align > u16::MAX as u64 {
        return Err("WAV channel count is too large for a 16-bit block align".to_string());
    }
    let byte_rate = sample_rate as u64 * block_align;
    if byte_rate > u32::MAX as u64 {
        return Err("WAV byte rate exceeds u32".to_string());
    }
    let data_bytes = samples.len() as u64 * bytes_per_sample as u64;
    let total_bytes = WAV_HEADER_BYTES as u64 + data_bytes;
    check_audio_limit(total_bytes, RecordFormat::Wav)?;
    if data_bytes > u32::MAX as u64 {
        return Err("WAV data chunk exceeds u32".to_string());
    }

    let mut out = Vec::with_capacity(total_bytes as usize);
    out.extend_from_slice(b"RIFF");
    write_le_u32(&mut out, (total_bytes - 8) as u32);
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    write_le_u32(&mut out, 16);
    write_le_u16(&mut out, 1);
    write_le_u16(&mut out, channels);
    write_le_u32(&mut out, sample_rate);
    write_le_u32(&mut out, byte_rate as u32);
    write_le_u16(&mut out, block_align as u16);
    write_le_u16(&mut out, depth.wav_bit_depth());
    out.extend_from_slice(b"data");
    write_le_u32(&mut out, data_bytes as u32);

    match depth {
        PcmBitDepth::Sixteen => {
            for &sample in samples {
                write_le_u16(&mut out, sample_to_pcm16(sample) as u16);
            }
        }
        PcmBitDepth::TwentyFour => {
            for &sample in samples {
                write_le_s24(&mut out, sample_to_pcm24(sample));
            }
        }
    }
    Ok(out)
}

/// Decodes a 16-bit or 24-bit signed PCM RIFF/WAVE into `(samples, channels, sample_rate)`.
pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u16, u32), String> {
    if bytes.len() < WAV_HEADER_BYTES || !is_valid_magic(bytes, RecordFormat::Wav) {
        return Err("not a RIFF/WAVE file".to_string());
    }
    let end = (le_u32_at(bytes, 4) as u64 + 8).min(bytes.len() as u64) as usize;
    if end < WAV_HEADER_BYTES || le_u32_at(bytes, 4) as u64 + 8 > bytes.len() as u64 {
        return Err("truncated RIFF/WAVE data".to_string());
    }

    let mut offset = 12usize;
    let mut fmt = None;
    let mut data = None;
    while offset + 8 <= end {
        let id = &bytes[offset..offset + 4];
        let size = le_u32_at(bytes, offset + 4) as usize;
        let chunk_start = offset + 8;
        let chunk_end = chunk_start.saturating_add(size);
        if chunk_end > end {
            return Err("truncated WAV chunk".to_string());
        }
        match id {
            b"fmt " => {
                if size < 16 {
                    return Err("WAV fmt chunk is too short".to_string());
                }
                fmt = Some((
                    le_u16_at(bytes, chunk_start),
                    le_u16_at(bytes, chunk_start + 2),
                    le_u32_at(bytes, chunk_start + 4),
                    le_u32_at(bytes, chunk_start + 8),
                    le_u16_at(bytes, chunk_start + 12),
                    le_u16_at(bytes, chunk_start + 14),
                ));
            }
            b"data" => data = Some(&bytes[chunk_start..chunk_end]),
            _ => {}
        }
        offset = chunk_end.saturating_add(size & 1);
    }

    let (tag, channels, sample_rate, byte_rate, block_align, bits) =
        fmt.ok_or_else(|| "WAV fmt chunk is missing".to_string())?;
    let data = data.ok_or_else(|| "WAV data chunk is missing".to_string())?;
    if tag != 1 {
        return Err(format!("unsupported WAV format tag {tag:#06x}"));
    }
    let depth = match bits {
        16 => PcmBitDepth::Sixteen,
        24 => PcmBitDepth::TwentyFour,
        _ => return Err(format!("unsupported WAV bit depth {bits}")),
    };
    if channels == 0 {
        return Err("WAV channels must be greater than zero".to_string());
    }
    if sample_rate == 0 {
        return Err("WAV sample rate must be greater than zero".to_string());
    }
    let expected_align = channels as u64 * depth.bytes_per_sample() as u64;
    if expected_align > u16::MAX as u64 || block_align as u64 != expected_align {
        return Err(format!(
            "WAV block align {block_align} does not match expected {expected_align}"
        ));
    }
    if byte_rate as u64 != sample_rate as u64 * block_align as u64 {
        return Err("WAV byte rate does not match sample rate and block align".to_string());
    }
    if data.len() % block_align as usize != 0 {
        return Err("truncated PCM frame".to_string());
    }

    let mut samples = Vec::with_capacity(data.len() / depth.bytes_per_sample());
    match depth {
        PcmBitDepth::Sixteen => {
            for chunk in data.chunks_exact(2) {
                samples.push(i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0);
            }
        }
        PcmBitDepth::TwentyFour => {
            for chunk in data.chunks_exact(3) {
                samples.push(le_s24_at(chunk, 0) as f32 / 8_388_608.0);
            }
        }
    }
    Ok((samples, channels, sample_rate))
}

fn expected_compressed_block_align(
    compression: WavCompression,
    channels: u16,
) -> Result<u32, String> {
    let align = match compression {
        WavCompression::Pcm16 => channels as u32 * 2,
        WavCompression::AdpcmIma => channels as u32 * ADPCM_BLOCK_BYTES_PER_CHANNEL as u32,
        WavCompression::Mulaw | WavCompression::Alaw => channels as u32,
    };
    if align > u16::MAX as u32 {
        return Err("WAV channel count is too large for a 16-bit block align".to_string());
    }
    Ok(align)
}

fn linear_to_ulaw(sample: i16) -> u8 {
    let (value, mask) = if sample < 0 {
        (0x84 - sample as i32, 0x7F)
    } else {
        (sample as i32 + 0x84, 0xFF)
    };
    let value = value.min(0x7FFF);
    let segment = G711_SEGMENT_ENDS
        .iter()
        .position(|&end| value <= end)
        .unwrap_or(G711_SEGMENT_ENDS.len() - 1);
    let bits = (((segment as i32) << 4) | ((value >> (segment + 3)) & 0x0F)) as u8;
    bits ^ mask
}

fn ulaw_to_linear(byte: u8) -> i16 {
    let bits = !byte;
    let magnitude = (((bits & 0x0F) as i32) << 3) + 0x84;
    let magnitude = magnitude << ((bits & 0x70) >> 4);
    if bits & 0x80 != 0 {
        (0x84 - magnitude) as i16
    } else {
        (magnitude - 0x84) as i16
    }
}

fn linear_to_alaw(sample: i16) -> u8 {
    let (sign, magnitude) = if sample < 0 {
        (0, -(sample as i32))
    } else {
        (0x80, sample as i32)
    };
    let magnitude = magnitude.min(0x7FFF) >> 3;
    let segment = if magnitude < 0x20 {
        0
    } else if magnitude < 0x40 {
        1
    } else if magnitude < 0x80 {
        2
    } else if magnitude < 0x100 {
        3
    } else if magnitude < 0x200 {
        4
    } else if magnitude < 0x400 {
        5
    } else if magnitude < 0x800 {
        6
    } else {
        7
    };
    let quant = (magnitude >> segment.max(1)) & 0x0F;
    (sign | (segment << 4) | quant) as u8 ^ 0x55
}

fn alaw_to_linear(byte: u8) -> i16 {
    let bits = byte ^ 0x55;
    let quant = (bits & 0x0F) as i32;
    let segment = (bits >> 4) & 0x07;
    let magnitude = match segment {
        0 => (quant << 4) + 8,
        1 => (quant << 4) + 0x108,
        _ => ((quant << 4) + 0x108) << (segment - 1),
    };
    if bits & 0x80 != 0 {
        magnitude as i16
    } else {
        (-magnitude) as i16
    }
}

fn decode_adpcm_nibble(nibble: u8, state: &mut (i32, usize)) -> i16 {
    let nibble = nibble & 0x0F;
    let step = ADPCM_STEP_TABLE[state.1];
    let mut diff = ((2 * (nibble & 7) as i32 + 1) * step) >> 3;
    if nibble & 8 != 0 {
        diff = -diff;
    }
    let predictor = (state.0 + diff).clamp(-32768, 32767);
    let index = (state.1 as i32 + ADPCM_INDEX_TABLE[nibble as usize] as i32)
        .clamp(0, ADPCM_STEP_TABLE.len() as i32 - 1) as usize;
    *state = (predictor, index);
    predictor as i16
}

fn encode_adpcm_nibble(sample: i16, state: &mut (i32, usize)) -> u8 {
    let step = ADPCM_STEP_TABLE[state.1];
    let diff = sample as i32 - state.0;
    let sign = if diff < 0 { 8u8 } else { 0u8 };
    let magnitude = diff.unsigned_abs().min(32767) as i32;
    let mut best_magnitude = 0;
    let mut best_delta = i32::MAX;
    for candidate in 0..8i32 {
        let delta = ((((2 * candidate + 1) * step) >> 3) - magnitude).abs();
        if delta < best_delta {
            best_delta = delta;
            best_magnitude = candidate;
        }
    }
    let nibble = sign | best_magnitude as u8;
    decode_adpcm_nibble(nibble, state);
    nibble
}

fn initial_adpcm_step_index(
    samples: &[f32],
    start: usize,
    frames: usize,
    channels: usize,
    ch: usize,
) -> u8 {
    let lookahead = frames.min(ADPCM_FRAMES_PER_BLOCK).min(16);
    let mut max_diff = 0i32;
    for t in 1..lookahead {
        let prev = sample_to_pcm16(samples[(start + t - 1) * channels + ch]) as i32;
        let next = sample_to_pcm16(samples[(start + t) * channels + ch]) as i32;
        max_diff = max_diff.max((next - prev).abs());
    }
    let target = max_diff / 2;
    let mut best_index = 0usize;
    let mut best_delta = i32::MAX;
    for (index, &step) in ADPCM_STEP_TABLE.iter().enumerate() {
        let delta = (step - target).abs();
        if delta < best_delta {
            best_delta = delta;
            best_index = index;
        }
    }
    best_index as u8
}

fn encode_adpcm_ima(samples: &[f32], channels: usize, out: &mut Vec<u8>) {
    let frames = samples.len() / channels;
    let data_bytes = channels * ADPCM_DATA_BYTES_PER_CHANNEL;
    for start in (0..frames).step_by(ADPCM_FRAMES_PER_BLOCK) {
        let mut states = Vec::with_capacity(channels);
        for ch in 0..channels {
            let predictor = sample_to_pcm16(samples[start * channels + ch]);
            let step_index = initial_adpcm_step_index(samples, start, frames - start, channels, ch);
            states.push((predictor as i32, step_index as usize));
            write_le_u16(out, predictor as u16);
            out.push(step_index);
            out.push(0);
        }
        let mut data = vec![0u8; data_bytes];
        for group in 0..ADPCM_SAMPLES_PER_BLOCK / 8 {
            for ch in 0..channels {
                let base = group * channels * 4 + ch * 4;
                for m in 0..8 {
                    let frame = start + 1 + group * 8 + m;
                    let pcm = if frame < frames {
                        sample_to_pcm16(samples[frame * channels + ch])
                    } else {
                        0
                    };
                    let nibble = encode_adpcm_nibble(pcm, &mut states[ch]);
                    if m % 2 == 0 {
                        data[base + m / 2] = nibble;
                    } else {
                        data[base + m / 2] |= nibble << 4;
                    }
                }
            }
        }
        out.extend_from_slice(&data);
    }
}

/// Decodes one IMA ADPCM WAV block (64 codes per channel plus a header predictor sample)
/// into interleaved `f32` samples appended to `out`.
pub fn decode_adpcm_block(block: &[u8], channels: u16, out: &mut Vec<f32>) -> Result<(), String> {
    if channels == 0 {
        return Err("ADPCM channels must be greater than zero".to_string());
    }
    let block_align = channels as usize * ADPCM_BLOCK_BYTES_PER_CHANNEL;
    if block.len() != block_align {
        return Err(format!(
            "ADPCM block size {} does not match expected {block_align} bytes",
            block.len()
        ));
    }
    let channels = channels as usize;
    let mut states = Vec::with_capacity(channels);
    for ch in 0..channels {
        let header = ch * ADPCM_HEADER_BYTES_PER_CHANNEL;
        let predictor = i16::from_le_bytes([block[header], block[header + 1]]);
        let step_index = (block[header + 2] as usize).min(ADPCM_STEP_TABLE.len() - 1);
        states.push((predictor as i32, step_index));
        out.push(predictor as f32 / 32768.0);
    }
    let data = &block[channels * ADPCM_HEADER_BYTES_PER_CHANNEL..];
    let mut group_samples = vec![0.0f32; channels * 8];
    for group in 0..ADPCM_SAMPLES_PER_BLOCK / 8 {
        for ch in 0..channels {
            let base = group * channels * 4 + ch * 4;
            for m in 0..8 {
                let byte = data[base + m / 2];
                let nibble = if m % 2 == 0 { byte & 0x0F } else { byte >> 4 };
                let predictor = decode_adpcm_nibble(nibble, &mut states[ch]);
                group_samples[m * channels + ch] = predictor as f32 / 32768.0;
            }
        }
        out.extend_from_slice(&group_samples);
    }
    Ok(())
}

/// Encodes interleaved `f32` samples in `[-1.0, 1.0]` as a compressed RIFF/WAVE file.
pub fn encode_wav_compressed(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    compression: WavCompression,
) -> Result<Vec<u8>, String> {
    validate_params(samples, channels, sample_rate)?;
    let block_align = expected_compressed_block_align(compression, channels)?;
    let byte_rate = sample_rate as u64 * block_align as u64;
    if byte_rate > u32::MAX as u64 {
        return Err("WAV byte rate exceeds u32".to_string());
    }
    let frames = (samples.len() / channels as usize) as u64;
    let data_bytes = match compression {
        WavCompression::AdpcmIma => {
            frames.div_ceil(ADPCM_FRAMES_PER_BLOCK as u64) * (block_align as u64)
        }
        WavCompression::Pcm16 | WavCompression::Mulaw | WavCompression::Alaw => {
            samples.len() as u64 * (compression.bits_per_sample() / 8) as u64
        }
    };
    let total_bytes = WAV_HEADER_BYTES as u64 + data_bytes;
    check_audio_limit(total_bytes, RecordFormat::Wav)?;
    if data_bytes > u32::MAX as u64 {
        return Err("WAV data chunk exceeds u32".to_string());
    }

    let mut out = Vec::with_capacity(total_bytes as usize);
    out.extend_from_slice(b"RIFF");
    write_le_u32(&mut out, (total_bytes - 8) as u32);
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    write_le_u32(&mut out, 16);
    write_le_u16(&mut out, compression.format_tag());
    write_le_u16(&mut out, channels);
    write_le_u32(&mut out, sample_rate);
    write_le_u32(&mut out, byte_rate as u32);
    write_le_u16(&mut out, block_align as u16);
    write_le_u16(&mut out, compression.bits_per_sample());
    out.extend_from_slice(b"data");
    write_le_u32(&mut out, data_bytes as u32);

    match compression {
        WavCompression::Pcm16 => {
            for &sample in samples {
                write_le_u16(&mut out, sample_to_pcm16(sample) as u16);
            }
        }
        WavCompression::AdpcmIma => encode_adpcm_ima(samples, channels as usize, &mut out),
        WavCompression::Mulaw => {
            for &sample in samples {
                out.push(linear_to_ulaw(sample_to_pcm16(sample)));
            }
        }
        WavCompression::Alaw => {
            for &sample in samples {
                out.push(linear_to_alaw(sample_to_pcm16(sample)));
            }
        }
    }
    Ok(out)
}

/// Decodes a PCM16, IMA ADPCM, G.711 µ-law or G.711 A-law WAV into interleaved `f32` samples.
pub fn decode_wav_compressed(bytes: &[u8]) -> Result<(Vec<f32>, u16, u32), String> {
    if bytes.len() < WAV_HEADER_BYTES || !is_valid_magic(bytes, RecordFormat::Wav) {
        return Err("not a RIFF/WAVE file".to_string());
    }
    let riff_size = le_u32_at(bytes, 4) as u64;
    let end = (riff_size + 8).min(bytes.len() as u64) as usize;
    if end < WAV_HEADER_BYTES || riff_size + 8 > bytes.len() as u64 {
        return Err("truncated RIFF/WAVE data".to_string());
    }

    let mut offset = 12usize;
    let mut fmt = None;
    let mut data = None;
    while offset + 8 <= end {
        let id = &bytes[offset..offset + 4];
        let size = le_u32_at(bytes, offset + 4) as usize;
        let chunk_start = offset + 8;
        let chunk_end = chunk_start.saturating_add(size);
        if chunk_end > end {
            return Err("truncated WAV chunk".to_string());
        }
        match id {
            b"fmt " => {
                if size < 16 {
                    return Err("WAV fmt chunk is too short".to_string());
                }
                fmt = Some((
                    le_u16_at(bytes, chunk_start),
                    le_u16_at(bytes, chunk_start + 2),
                    le_u32_at(bytes, chunk_start + 4),
                    le_u32_at(bytes, chunk_start + 8),
                    le_u16_at(bytes, chunk_start + 12),
                    le_u16_at(bytes, chunk_start + 14),
                ));
            }
            b"data" => data = Some(&bytes[chunk_start..chunk_end]),
            _ => {}
        }
        offset = chunk_end.saturating_add(size & 1);
    }

    let (tag, channels, sample_rate, byte_rate, block_align, bits) =
        fmt.ok_or_else(|| "WAV fmt chunk is missing".to_string())?;
    let data = data.ok_or_else(|| "WAV data chunk is missing".to_string())?;
    let compression = match (tag, bits) {
        (0x0001, 16) => WavCompression::Pcm16,
        (0x0011, 4) => WavCompression::AdpcmIma,
        (0x0007, 8) => WavCompression::Mulaw,
        (0x0006, 8) => WavCompression::Alaw,
        _ => {
            return Err(format!(
                "unsupported WAV format tag {tag:#06x} ({bits}-bit)"
            ));
        }
    };
    if channels == 0 {
        return Err("WAV channels must be greater than zero".to_string());
    }
    if sample_rate == 0 {
        return Err("WAV sample rate must be greater than zero".to_string());
    }
    if byte_rate as u64 != sample_rate as u64 * block_align as u64 {
        return Err("WAV byte rate does not match sample rate and block align".to_string());
    }
    let expected_align = expected_compressed_block_align(compression, channels)?;
    if block_align as u32 != expected_align {
        return Err(format!(
            "WAV block align {block_align} does not match expected {expected_align}"
        ));
    }

    let mut samples = Vec::new();
    match compression {
        WavCompression::Pcm16 => {
            if data.len() % block_align as usize != 0 {
                return Err("truncated PCM16 frame".to_string());
            }
            for chunk in data.chunks_exact(2) {
                samples.push(i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0);
            }
        }
        WavCompression::Mulaw => {
            for &byte in data {
                samples.push(ulaw_to_linear(byte) as f32 / 32768.0);
            }
        }
        WavCompression::Alaw => {
            for &byte in data {
                samples.push(alaw_to_linear(byte) as f32 / 32768.0);
            }
        }
        WavCompression::AdpcmIma => {
            if data.len() % block_align as usize != 0 {
                return Err("truncated IMA ADPCM block".to_string());
            }
            for block in data.chunks_exact(block_align as usize) {
                decode_adpcm_block(block, channels, &mut samples)?;
            }
        }
    }
    Ok((samples, channels, sample_rate))
}

/// Encodes `samples` as a compressed WAV file at `path`, creating parent directories.
pub fn write_wav_compressed(
    path: &Path,
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    compression: WavCompression,
) -> Result<PathBuf, String> {
    let bytes = encode_wav_compressed(samples, channels, sample_rate, compression)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("failed to create audio directory {}: {e}", parent.display())
            })?;
        }
    }
    fs::write(path, &bytes)
        .map_err(|e| format!("failed to write audio file {}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

fn encode_au_data(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    depth: PcmBitDepth,
) -> Result<Vec<u8>, String> {
    validate_params(samples, channels, sample_rate)?;
    let bytes_per_sample = depth.bytes_per_sample();
    let data_bytes = samples.len() as u64 * bytes_per_sample as u64;
    let total_bytes = AU_HEADER_BYTES as u64 + data_bytes;
    check_audio_limit(total_bytes, RecordFormat::Au)?;
    if data_bytes > u32::MAX as u64 {
        return Err("AU data size exceeds u32".to_string());
    }

    let mut out = Vec::with_capacity(total_bytes as usize);
    write_be_u32(&mut out, AU_MAGIC);
    write_be_u32(&mut out, AU_HEADER_BYTES as u32);
    write_be_u32(&mut out, data_bytes as u32);
    write_be_u32(&mut out, depth.au_encoding());
    write_be_u32(&mut out, sample_rate);
    write_be_u32(&mut out, channels as u32);

    match depth {
        PcmBitDepth::Sixteen => {
            for &sample in samples {
                out.extend_from_slice(&sample_to_pcm16(sample).to_be_bytes());
            }
        }
        PcmBitDepth::TwentyFour => {
            for &sample in samples {
                write_be_s24(&mut out, sample_to_pcm24(sample));
            }
        }
    }
    Ok(out)
}

/// Decodes a Sun/NeXT AU 16-bit or 24-bit big-endian PCM file.
pub fn decode_au(bytes: &[u8]) -> Result<(Vec<f32>, u16, u32), String> {
    if bytes.len() < AU_HEADER_BYTES || !is_valid_magic(bytes, RecordFormat::Au) {
        return Err("not a Sun/NeXT AU file".to_string());
    }
    let data_offset = be_u32_at(bytes, 4) as usize;
    let data_size = be_u32_at(bytes, 8);
    let encoding = be_u32_at(bytes, 12);
    let sample_rate = be_u32_at(bytes, 16);
    let channels = be_u32_at(bytes, 20);
    let depth = match encoding {
        3 => PcmBitDepth::Sixteen,
        4 => PcmBitDepth::TwentyFour,
        _ => return Err(format!("unsupported AU encoding {encoding}")),
    };
    if channels == 0 || channels > u16::MAX as u32 {
        return Err("AU channel count is out of range".to_string());
    }
    if sample_rate == 0 {
        return Err("AU sample rate must be greater than zero".to_string());
    }
    if data_offset < AU_HEADER_BYTES || data_offset > bytes.len() {
        return Err("AU data offset is invalid".to_string());
    }
    let end = if data_size == AU_UNKNOWN_SIZE {
        bytes.len()
    } else {
        let end = data_offset.saturating_add(data_size as usize);
        if end > bytes.len() {
            return Err("truncated AU data".to_string());
        }
        end
    };
    let data = &bytes[data_offset..end];
    let bytes_per_sample = depth.bytes_per_sample();
    let channels = channels as usize;
    if data.len() % (channels * bytes_per_sample) != 0 {
        return Err("truncated AU PCM frame".to_string());
    }

    let mut samples = Vec::with_capacity(data.len() / bytes_per_sample);
    match depth {
        PcmBitDepth::Sixteen => {
            for chunk in data.chunks_exact(2) {
                samples.push(i16::from_be_bytes([chunk[0], chunk[1]]) as f32 / 32768.0);
            }
        }
        PcmBitDepth::TwentyFour => {
            for chunk in data.chunks_exact(3) {
                samples.push(be_s24_at(chunk, 0) as f32 / 8_388_608.0);
            }
        }
    }
    Ok((samples, channels as u16, sample_rate))
}

fn encode_flac_data(samples: &[f32], channels: u16, sample_rate: u32) -> Result<Vec<u8>, String> {
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| format!("FLAC encoder configuration error: {e}"))?;
    let mut pcm: Vec<i32> = samples.iter().map(|&s| sample_to_pcm16(s) as i32).collect();
    let block_samples = config.block_size * channels as usize;
    let remainder = pcm.len() % block_samples;
    if remainder != 0 {
        pcm.resize(pcm.len() + block_samples - remainder, 0);
    }
    let source =
        flacenc::source::MemSource::from_samples(&pcm, channels as usize, 16, sample_rate as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| format!("FLAC encoding failed: {e}"))?;
    let mut sink = ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| format!("FLAC stream serialization failed: {e}"))?;
    Ok(sink.into_inner())
}

struct FfmpegSpec {
    codec: &'static str,
    muxer: &'static str,
    encoder_name: &'static str,
}

fn ffmpeg_spec(format: RecordFormat) -> Option<FfmpegSpec> {
    match format {
        RecordFormat::Ogg => Some(FfmpegSpec {
            codec: "libvorbis",
            muxer: "ogg",
            encoder_name: "libvorbis",
        }),
        RecordFormat::Mp3 => Some(FfmpegSpec {
            codec: "libmp3lame",
            muxer: "mp3",
            encoder_name: "libmp3lame",
        }),
        RecordFormat::Aac => Some(FfmpegSpec {
            codec: "aac",
            muxer: "adts",
            encoder_name: "aac",
        }),
        _ => None,
    }
}

struct TempOutput {
    dir: PathBuf,
    file: PathBuf,
}

impl TempOutput {
    fn new(format: RecordFormat) -> Result<Self, String> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "soundgiraffe-encode-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir)
            .map_err(|e| format!("failed to create temporary encoding directory: {e}"))?;
        Ok(Self {
            file: dir.join(format!("output.{}", format.extension())),
            dir,
        })
    }
}

impl Drop for TempOutput {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn encode_with_ffmpeg(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    format: RecordFormat,
) -> Result<Vec<u8>, String> {
    let spec = ffmpeg_spec(format).ok_or_else(|| format!("{format:?} is not an ffmpeg format"))?;
    let temp = TempOutput::new(format)?;
    let pcm: Vec<i16> = samples.iter().map(|&s| sample_to_pcm16(s)).collect();

    let mut child = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "s16le",
            "-ar",
            &sample_rate.to_string(),
            "-ac",
            &channels.to_string(),
            "-i",
            "pipe:0",
            "-c:a",
            spec.codec,
            "-f",
            spec.muxer,
        ])
        .arg(&temp.file)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "{format:?} encoding requires ffmpeg with the {encoder} encoder \
                 (install ffmpeg with {encoder} enabled): {e}",
                encoder = spec.encoder_name
            )
        })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| format!("failed to open ffmpeg stdin for {format:?} encoding"))?;
    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        let mut buf = [0u8; PCM_WRITE_CHUNK_BYTES];
        for chunk in pcm.chunks(buf.len() / 2) {
            for (i, &sample) in chunk.iter().enumerate() {
                buf[i * 2..i * 2 + 2].copy_from_slice(&sample.to_le_bytes());
            }
            stdin.write_all(&buf[..chunk.len() * 2])?;
        }
        stdin.flush()
    });

    let mut stderr_pipe = child.stderr.take();
    let stderr_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        if let Some(stderr) = stderr_pipe.as_mut() {
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let take = (FFMPEG_STDERR_LIMIT - buf.len()).min(n);
                        buf.extend_from_slice(&chunk[..take]);
                        if buf.len() >= FFMPEG_STDERR_LIMIT {
                            break;
                        }
                    }
                }
            }
        }
        buf
    });

    let deadline = Instant::now() + FFMPEG_TIMEOUT;
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("failed to wait for ffmpeg ({format:?}): {e}"))?
        {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            let _ = stderr_reader.join();
            return Err(format!(
                "{format:?} encoding timed out after {} seconds",
                FFMPEG_TIMEOUT.as_secs()
            ));
        }
        if let Ok(meta) = fs::metadata(&temp.file) {
            if meta.len() > MAX_AUDIO_BYTES {
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                let _ = stderr_reader.join();
                return Err(format!(
                    "{format:?} encoding exceeded the 512 MiB output limit"
                ));
            }
        }
        std::thread::sleep(FFMPEG_POLL_INTERVAL);
    };
    let write_result = writer.join().unwrap_or(Ok(()));
    let stderr = stderr_reader.join().unwrap_or_default();

    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr);
        let detail = detail.trim();
        return Err(format!(
            "ffmpeg {encoder} encoding failed (status {status}): {detail}",
            encoder = spec.encoder_name,
            detail = if detail.is_empty() {
                "no diagnostic output"
            } else {
                detail
            }
        ));
    }
    if let Err(e) = write_result {
        return Err(format!("failed to pipe PCM to ffmpeg ({format:?}): {e}"));
    }

    let meta = fs::metadata(&temp.file)
        .map_err(|e| format!("{format:?} encoder produced no output file: {e}"))?;
    if meta.len() == 0 {
        return Err(format!("{format:?} encoder produced an empty output"));
    }
    if meta.len() > MAX_AUDIO_BYTES {
        return Err(format!(
            "{format:?} encoding exceeded the 512 MiB output limit"
        ));
    }
    let bytes = fs::read(&temp.file)
        .map_err(|e| format!("failed to read encoded {format:?} output: {e}"))?;
    if !is_valid_magic(&bytes, format) {
        return Err(format!(
            "{format:?} encoder produced output with invalid magic bytes"
        ));
    }
    Ok(bytes)
}

/// Encodes interleaved `f32` samples in `[-1.0, 1.0]` in 16-bit PCM.
pub fn encode_audio(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    format: RecordFormat,
) -> Result<Vec<u8>, String> {
    encode_audio_with_depth(samples, channels, sample_rate, format, PcmBitDepth::Sixteen)
}

/// Encodes interleaved `f32` samples in `[-1.0, 1.0]` with the given PCM bit depth.
///
/// `depth` applies to the uncompressed `.wav` and `.au` formats; compressed
/// formats always receive 16-bit PCM as their encoder input.
pub fn encode_audio_with_depth(
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    format: RecordFormat,
    depth: PcmBitDepth,
) -> Result<Vec<u8>, String> {
    validate_params(samples, channels, sample_rate)?;
    match format {
        RecordFormat::Wav => encode_wav_data(samples, channels, sample_rate, depth),
        RecordFormat::Au => encode_au_data(samples, channels, sample_rate, depth),
        RecordFormat::Flac => encode_flac_data(samples, channels, sample_rate),
        RecordFormat::Ogg | RecordFormat::Mp3 | RecordFormat::Aac => {
            encode_with_ffmpeg(samples, channels, sample_rate, format)
        }
    }
}

/// Encodes `samples` at `path`, creating parent directories.
pub fn write_audio(
    path: &Path,
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    format: RecordFormat,
) -> Result<PathBuf, String> {
    write_audio_with_depth(
        path,
        samples,
        channels,
        sample_rate,
        format,
        PcmBitDepth::Sixteen,
    )
}

/// Encodes `samples` at `path` with the given PCM bit depth, creating parent directories.
pub fn write_audio_with_depth(
    path: &Path,
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
    format: RecordFormat,
    depth: PcmBitDepth,
) -> Result<PathBuf, String> {
    let bytes = encode_audio_with_depth(samples, channels, sample_rate, format, depth)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!("failed to create audio directory {}: {e}", parent.display())
            })?;
        }
    }
    fs::write(path, &bytes)
        .map_err(|e| format!("failed to write audio file {}: {e}", path.display()))?;
    Ok(path.to_path_buf())
}

/// Encodes interleaved `f32` samples in `[-1.0, 1.0]` as a 16-bit PCM WAV file.
pub fn encode_wav(samples: &[f32], channels: u16, sample_rate: u32) -> Result<Vec<u8>, String> {
    encode_audio(samples, channels, sample_rate, RecordFormat::Wav)
}

/// Encodes `samples` as a 16-bit PCM WAV file at `path`, creating parent directories.
pub fn write_wav(
    path: &Path,
    samples: &[f32],
    channels: u16,
    sample_rate: u32,
) -> Result<PathBuf, String> {
    write_audio(path, samples, channels, sample_rate, RecordFormat::Wav)
}

/// Records up to `config.max_seconds` from the system's default input device.
pub fn record_default_input(config: &RecorderConfig) -> Result<Recording, String> {
    if config.max_seconds == 0 {
        return Err("recording max_seconds must be greater than zero".to_string());
    }
    let requested_rate = SampleRate::new(config.sample_rate)
        .ok_or_else(|| "recording sample_rate must be greater than zero".to_string())?;
    let requested_channels = ChannelCount::new(config.channels)
        .ok_or_else(|| "recording channels must be greater than zero".to_string())?;

    let builder = rodio::microphone::MicrophoneBuilder::new()
        .default_device()
        .map_err(|e| {
            format!("failed to open the default input device: {e}; {RECORDING_FEATURE_HINT}")
        })?
        .default_config()
        .map_err(|e| format!("failed to read the default input configuration: {e}"))?;
    let builder = match builder.try_sample_rate(requested_rate) {
        Ok(configured) => configured,
        Err(_) => builder,
    };
    let builder = match builder.try_channels(requested_channels) {
        Ok(configured) => configured,
        Err(_) => builder,
    };

    let mic = builder
        .open_stream()
        .map_err(|e| format!("failed to start the microphone stream: {e}"))?;
    let sample_rate = mic.config().sample_rate.get();
    let channels = mic.config().channel_count.get();

    let bytes_per_sample = if config.format.is_compressed() {
        2
    } else {
        config.bit_depth.bytes_per_sample()
    } as u64;
    let frame_cap =
        if config.format == RecordFormat::Wav && config.compression != WavCompression::Pcm16 {
            let align = channels as u64
                * match config.compression {
                    WavCompression::AdpcmIma => ADPCM_BLOCK_BYTES_PER_CHANNEL as u64,
                    WavCompression::Mulaw | WavCompression::Alaw | WavCompression::Pcm16 => 1,
                };
            let blocks = (MAX_AUDIO_BYTES - WAV_HEADER_BYTES as u64) / align;
            if config.compression == WavCompression::AdpcmIma {
                blocks * ADPCM_FRAMES_PER_BLOCK as u64
            } else {
                blocks
            }
        } else {
            let bytes_per_frame = (channels as u64 * bytes_per_sample).max(1);
            (MAX_AUDIO_BYTES - WAV_HEADER_BYTES as u64) / bytes_per_frame
        };
    let max_samples = ((config.max_seconds as u128) * (sample_rate as u128) * (channels as u128))
        .min(frame_cap as u128 * channels as u128) as usize;
    let duration = Duration::from_secs(config.max_seconds as u64);
    let mut samples = Vec::new();
    for sample in mic.take_duration(duration).take(max_samples) {
        samples.push(sample);
    }

    Ok(Recording {
        samples,
        sample_rate,
        channels,
    })
}
