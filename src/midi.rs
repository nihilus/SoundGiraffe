//! Standard MIDI File (SMF) parsing and offline sine synthesis.
//!
//! [`parse_midi`] reads format 0 and format 1 files from memory with strict
//! bounds (16 MiB input, 100k events). [`render_midi`] renders the parsed
//! note events with a simple polyphonic sine synth, and [`render_to_wav`]
//! writes the mono result through [`crate::recorder::write_audio`].

use crate::recorder::{RecordFormat, write_audio};
use std::path::{Path, PathBuf};

/// Maximum accepted SMF byte length.
pub const MAX_MIDI_BYTES: usize = 16 * 1024 * 1024;
/// Maximum number of events parsed across all tracks.
pub const MAX_MIDI_EVENTS: usize = 100_000;
/// Maximum render duration requested through [`render_midi`].
pub const MAX_RENDER_SECONDS: u32 = 600;
/// Maximum number of `f32` samples produced by [`render_midi`].
pub const MAX_RENDER_SAMPLES: usize = 32_000_000;

const MAX_TRACKS: usize = 1024;
const MAX_VOICES: usize = 64;
const DEFAULT_TEMPO_US: u32 = 500_000;
const ATTACK_SECS: f64 = 0.005;
const DECAY_SECS: f64 = 0.080;
const RELEASE_SECS: f64 = 0.060;
const SUSTAIN_LEVEL: f64 = 0.65;
const VOICE_GAIN: f64 = 0.22;
const RENDER_TAIL_MS: u64 = 500;

/// The musical payload of one MIDI event.
#[derive(Clone, Debug, PartialEq)]
pub enum MidiEventKind {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    ProgramChange {
        channel: u8,
        program: u8,
    },
    Tempo {
        microseconds_per_quarter: u32,
    },
}

/// One parsed event with an absolute timestamp in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiEvent {
    pub tick_ms: u64,
    pub kind: MidiEventKind,
}

/// Events belonging to one `MTrk` chunk.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiTrack {
    pub events: Vec<MidiEvent>,
}

/// Parsed Standard MIDI File.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiFile {
    pub format: u16,
    pub division: u16,
    pub tracks: Vec<MidiTrack>,
    /// All track events merged and sorted by `tick_ms`.
    pub events: Vec<MidiEvent>,
}

impl MidiFile {
    /// Parses an SMF format 0 or 1 file from memory.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        parse_midi(bytes)
    }
}

/// Parses an SMF format 0 or 1 file, merging all track events into
/// [`MidiFile::events`]. Note-on events with velocity zero are reported as
/// [`MidiEventKind::NoteOff`].
pub fn parse_midi(bytes: &[u8]) -> Result<MidiFile, String> {
    if bytes.len() > MAX_MIDI_BYTES {
        return Err(format!(
            "MIDI data too large ({} bytes, limit {MAX_MIDI_BYTES})",
            bytes.len()
        ));
    }
    if bytes.len() < 14 {
        return Err("unexpected end of MIDI data: missing MThd header".to_string());
    }
    if &bytes[0..4] != b"MThd" {
        return Err("invalid SMF header: expected MThd chunk".to_string());
    }
    let header_len = read_u32(bytes, 4)? as usize;
    if header_len < 6 {
        return Err(format!(
            "invalid SMF header length {header_len}: expected at least 6"
        ));
    }
    let header_end = 8usize
        .checked_add(header_len)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| "SMF header chunk exceeds input length".to_string())?;
    let format = read_u16(bytes, 8)?;
    let declared_tracks = read_u16(bytes, 10)? as usize;
    let division = read_u16(bytes, 12)?;
    if format > 1 {
        return Err(format!(
            "unsupported SMF format {format}: expected format 0 or 1"
        ));
    }
    if division & 0x8000 != 0 {
        return Err("SMPTE time division is not supported".to_string());
    }
    if division == 0 {
        return Err("MIDI time division must be non-zero".to_string());
    }
    if declared_tracks == 0 {
        return Err("MIDI header declares zero tracks".to_string());
    }
    if declared_tracks > MAX_TRACKS {
        return Err(format!(
            "MIDI track count {declared_tracks} exceeds limit {MAX_TRACKS}"
        ));
    }
    if format == 0 && declared_tracks != 1 {
        return Err(format!(
            "SMF format 0 must contain exactly one track, header declares {declared_tracks}"
        ));
    }

    let mut pos = header_end;
    let mut raw_tracks: Vec<Vec<RawEvent>> = Vec::with_capacity(declared_tracks);
    let mut event_count = 0usize;
    while pos < bytes.len() {
        if bytes.len() - pos < 8 {
            return Err(format!(
                "truncated MIDI chunk header at byte {pos} ({} trailing bytes)",
                bytes.len() - pos
            ));
        }
        let chunk_type = &bytes[pos..pos + 4];
        let chunk_len = read_u32(bytes, pos + 4)? as usize;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(chunk_len)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| {
                format!(
                    "MIDI chunk {:?} length {chunk_len} exceeds remaining data",
                    String::from_utf8_lossy(chunk_type)
                )
            })?;
        if chunk_type == b"MTrk" {
            let track_index = raw_tracks.len();
            if track_index >= declared_tracks {
                return Err(format!(
                    "MIDI file contains more than the declared {declared_tracks} tracks"
                ));
            }
            let events = parse_track(&bytes[data_start..data_end], track_index, &mut event_count)?;
            raw_tracks.push(events);
        }
        pos = data_end;
    }
    if raw_tracks.len() != declared_tracks {
        return Err(format!(
            "MIDI header declares {declared_tracks} tracks but file contains {}",
            raw_tracks.len()
        ));
    }

    let mut tempo_events: Vec<(u64, u32)> = raw_tracks
        .iter()
        .flatten()
        .filter_map(|event| match event.kind {
            MidiEventKind::Tempo {
                microseconds_per_quarter,
            } => Some((event.tick, microseconds_per_quarter)),
            _ => None,
        })
        .collect();
    tempo_events.sort_by_key(|&(tick, _)| tick);
    let mut tempos: Vec<(u64, u32)> = vec![(0, DEFAULT_TEMPO_US)];
    for (tick, tempo) in tempo_events {
        if let Some(last) = tempos.last_mut()
            && last.0 == tick
        {
            last.1 = tempo;
        } else if tick == 0 {
            tempos[0].1 = tempo;
        } else {
            tempos.push((tick, tempo));
        }
    }

    let mut tracks = Vec::with_capacity(raw_tracks.len());
    let mut events = Vec::new();
    for raw in raw_tracks {
        let mut track_events = Vec::with_capacity(raw.len());
        for event in raw {
            let tick_ms = tick_to_ms(event.tick, division, &tempos);
            let converted = MidiEvent {
                tick_ms,
                kind: event.kind,
            };
            events.push(converted.clone());
            track_events.push(converted);
        }
        tracks.push(MidiTrack {
            events: track_events,
        });
    }
    events.sort_by_key(|event| event.tick_ms);
    Ok(MidiFile {
        format,
        division,
        tracks,
        events,
    })
}

struct RawEvent {
    tick: u64,
    kind: MidiEventKind,
}

fn read_u16(bytes: &[u8], pos: usize) -> Result<u16, String> {
    let slice = bytes
        .get(pos..pos + 2)
        .ok_or_else(|| "unexpected end of MIDI data".to_string())?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], pos: usize) -> Result<u32, String> {
    let slice = bytes
        .get(pos..pos + 4)
        .ok_or_else(|| "unexpected end of MIDI data".to_string())?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_vlq(data: &[u8], pos: &mut usize, what: &str) -> Result<u32, String> {
    let mut value = 0u32;
    for index in 0..4 {
        let byte = *data.get(*pos).ok_or_else(|| format!("truncated {what}"))?;
        *pos += 1;
        value = (value << 7) | u32::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        if index == 3 {
            return Err(format!("{what} exceeds 4 bytes"));
        }
    }
    unreachable!("loop returns or errors")
}

fn next_data_byte(data: &[u8], pos: &mut usize, track_index: usize) -> Result<u8, String> {
    let byte = *data
        .get(*pos)
        .ok_or_else(|| format!("track {track_index}: truncated MIDI event"))?;
    if byte >= 0x80 {
        return Err(format!(
            "track {track_index}: unexpected status byte 0x{byte:02x} where data byte expected"
        ));
    }
    *pos += 1;
    Ok(byte)
}

fn parse_track(
    data: &[u8],
    track_index: usize,
    event_count: &mut usize,
) -> Result<Vec<RawEvent>, String> {
    let mut events = Vec::new();
    let mut pos = 0usize;
    let mut tick = 0u64;
    let mut running: Option<u8> = None;

    while pos < data.len() {
        if *event_count >= MAX_MIDI_EVENTS {
            return Err(format!("MIDI event count exceeds limit {MAX_MIDI_EVENTS}"));
        }
        *event_count += 1;
        let delta = read_vlq(data, &mut pos, "MIDI delta time")?;
        tick = tick
            .checked_add(u64::from(delta))
            .ok_or_else(|| format!("track {track_index}: absolute tick overflow"))?;
        let first = *data
            .get(pos)
            .ok_or_else(|| format!("track {track_index}: unexpected end after delta time"))?;

        let (status, pending) = if first < 0x80 {
            let status = running.ok_or_else(|| {
                format!("track {track_index}: running status without a previous status byte")
            })?;
            pos += 1;
            (status, Some(first))
        } else {
            pos += 1;
            (first, None)
        };

        match status {
            0x80..=0xEF => {
                running = Some(status);
                let data_len = match status & 0xF0 {
                    0xC0 | 0xD0 => 1,
                    _ => 2,
                };
                let mut payload = [0u8; 2];
                for index in 0..data_len {
                    payload[index] = if index == 0 {
                        match pending {
                            Some(byte) => byte,
                            None => next_data_byte(data, &mut pos, track_index)?,
                        }
                    } else {
                        next_data_byte(data, &mut pos, track_index)?
                    };
                }
                let channel = status & 0x0F;
                let kind = match status & 0xF0 {
                    0x80 => Some(MidiEventKind::NoteOff {
                        channel,
                        note: payload[0],
                        velocity: payload[1],
                    }),
                    0x90 => Some(if payload[1] == 0 {
                        MidiEventKind::NoteOff {
                            channel,
                            note: payload[0],
                            velocity: 0,
                        }
                    } else {
                        MidiEventKind::NoteOn {
                            channel,
                            note: payload[0],
                            velocity: payload[1],
                        }
                    }),
                    0xB0 => Some(MidiEventKind::ControlChange {
                        channel,
                        controller: payload[0],
                        value: payload[1],
                    }),
                    0xC0 => Some(MidiEventKind::ProgramChange {
                        channel,
                        program: payload[0],
                    }),
                    _ => None,
                };
                if let Some(kind) = kind {
                    events.push(RawEvent { tick, kind });
                }
            }
            0xFF => {
                running = None;
                let meta_type = *data
                    .get(pos)
                    .ok_or_else(|| format!("track {track_index}: truncated meta event"))?;
                pos += 1;
                let len = read_vlq(data, &mut pos, "meta event length")? as usize;
                let data_start = pos;
                let data_end = data_start
                    .checked_add(len)
                    .filter(|&end| end <= data.len())
                    .ok_or_else(|| {
                        format!("track {track_index}: meta event length {len} exceeds track data")
                    })?;
                if meta_type == 0x51 {
                    if len != 3 {
                        return Err(format!(
                            "track {track_index}: tempo meta event has length {len}, expected 3"
                        ));
                    }
                    let tempo = (u32::from(data[data_start]) << 16)
                        | (u32::from(data[data_start + 1]) << 8)
                        | u32::from(data[data_start + 2]);
                    if tempo == 0 {
                        return Err(format!(
                            "track {track_index}: tempo meta event has zero microseconds per quarter"
                        ));
                    }
                    events.push(RawEvent {
                        tick,
                        kind: MidiEventKind::Tempo {
                            microseconds_per_quarter: tempo,
                        },
                    });
                }
                pos = data_end;
                if meta_type == 0x2F {
                    break;
                }
            }
            0xF0 | 0xF7 => {
                running = None;
                let len = read_vlq(data, &mut pos, "sysex event length")? as usize;
                let end = pos
                    .checked_add(len)
                    .filter(|&end| end <= data.len())
                    .ok_or_else(|| {
                        format!("track {track_index}: sysex event length {len} exceeds track data")
                    })?;
                pos = end;
            }
            0xF1..=0xF6 => {
                running = None;
                let skip = match status {
                    0xF1 | 0xF3 => 1,
                    0xF2 => 2,
                    _ => 0,
                };
                let end = pos
                    .checked_add(skip)
                    .filter(|&end| end <= data.len())
                    .ok_or_else(|| format!("track {track_index}: truncated system event"))?;
                pos = end;
            }
            0xF8..=0xFE => {}
            _ => {
                return Err(format!(
                    "track {track_index}: unsupported MIDI status byte 0x{status:02x}"
                ));
            }
        }
    }
    Ok(events)
}

fn tick_to_ms(tick: u64, division: u16, tempos: &[(u64, u32)]) -> u64 {
    let division = f64::from(division) * 1000.0;
    let mut elapsed_ms = 0.0f64;
    for (index, &(start_tick, tempo)) in tempos.iter().enumerate() {
        if tick <= start_tick {
            break;
        }
        let next_tick = tempos
            .get(index + 1)
            .map(|&(next, _)| next)
            .unwrap_or(u64::MAX);
        let end_tick = tick.min(next_tick);
        if end_tick > start_tick {
            elapsed_ms += (end_tick - start_tick) as f64 * f64::from(tempo) / division;
        }
        if tick <= next_tick {
            break;
        }
    }
    if !elapsed_ms.is_finite() || elapsed_ms < 0.0 {
        u64::MAX
    } else {
        elapsed_ms.round().min(u64::MAX as f64) as u64
    }
}

fn ms_to_frames(ms: u64, sample_rate: u32) -> usize {
    let frames = u128::from(ms) * u128::from(sample_rate) / 1000;
    frames.min(usize::MAX as u128) as usize
}

struct Voice {
    channel: u8,
    note: u8,
    phase: f64,
    step: f64,
    amp: f64,
    age: u64,
    released: bool,
    release_age: u64,
    release_level: f64,
}

impl Voice {
    fn new(channel: u8, note: u8, velocity: u8, sample_rate: f64) -> Self {
        let frequency = 440.0 * 2.0f64.powf((f64::from(note) - 69.0) / 12.0);
        Self {
            channel,
            note,
            phase: 0.0,
            step: std::f64::consts::TAU * frequency / sample_rate,
            amp: VOICE_GAIN * (f64::from(velocity) / 127.0),
            age: 0,
            released: false,
            release_age: 0,
            release_level: 0.0,
        }
    }

    fn base_envelope(&self, attack: f64, decay: f64) -> f64 {
        let age = self.age as f64;
        if age <= attack {
            age / attack
        } else if age <= attack + decay {
            1.0 - (1.0 - SUSTAIN_LEVEL) * ((age - attack) / decay)
        } else {
            SUSTAIN_LEVEL
        }
    }

    fn envelope(&self, attack: f64, decay: f64, release: f64) -> f64 {
        if self.released {
            let remaining = 1.0 - (self.release_age as f64 / release).min(1.0);
            self.release_level * remaining.max(0.0)
        } else {
            self.base_envelope(attack, decay)
        }
    }

    fn begin_release(&mut self, attack: f64, decay: f64) {
        if !self.released {
            self.release_level = self.base_envelope(attack, decay);
            self.released = true;
            self.release_age = 0;
        }
    }
}

enum SynthEvent {
    Off { channel: u8, note: u8 },
    On { channel: u8, note: u8, velocity: u8 },
}

/// Renders `midi` to mono `f32` samples at `sample_rate`.
///
/// Notes play through a simple sine synth with a short attack/decay/sustain
/// envelope and a linear release. Rendering is capped to 600 seconds and
/// 32 million samples; non-finite or out-of-range values are clamped.
pub fn render_midi(midi: &MidiFile, sample_rate: u32, max_seconds: u32) -> Vec<f32> {
    if sample_rate == 0 || max_seconds == 0 {
        return Vec::new();
    }
    let rate = f64::from(sample_rate);
    let max_ms = u64::from(max_seconds.min(MAX_RENDER_SECONDS)) * 1000;
    let max_frames = (u128::from(max_seconds.min(MAX_RENDER_SECONDS)) * u128::from(sample_rate))
        .min(MAX_RENDER_SAMPLES as u128) as usize;

    let mut events: Vec<(usize, u8, SynthEvent)> = Vec::new();
    for event in &midi.events {
        match event.kind {
            MidiEventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let frame = ms_to_frames(event.tick_ms, sample_rate);
                let (priority, synth) = if velocity == 0 {
                    (0, SynthEvent::Off { channel, note })
                } else {
                    (
                        1,
                        SynthEvent::On {
                            channel,
                            note,
                            velocity,
                        },
                    )
                };
                events.push((frame, priority, synth));
            }
            MidiEventKind::NoteOff { channel, note, .. } => {
                let frame = ms_to_frames(event.tick_ms, sample_rate);
                events.push((frame, 0, SynthEvent::Off { channel, note }));
            }
            _ => {}
        }
    }
    if events.is_empty() {
        return Vec::new();
    }
    events.sort_by_key(|&(frame, priority, _)| (frame, priority));

    let last_ms = midi.events.last().map(|event| event.tick_ms).unwrap_or(0);
    let render_ms = last_ms.saturating_add(RENDER_TAIL_MS).min(max_ms);
    let frames = ms_to_frames(render_ms, sample_rate).min(max_frames);
    if frames == 0 {
        return Vec::new();
    }

    let attack = (ATTACK_SECS * rate).max(1.0);
    let decay = (DECAY_SECS * rate).max(1.0);
    let release = (RELEASE_SECS * rate).max(1.0);

    let mut out = vec![0.0f32; frames];
    let mut voices: Vec<Voice> = Vec::new();
    let mut cursor = 0usize;
    for (frame, sample) in out.iter_mut().enumerate() {
        while cursor < events.len() && events[cursor].0 <= frame {
            match events[cursor].2 {
                SynthEvent::Off { channel, note } => {
                    if let Some(voice) = voices.iter_mut().find(|voice| {
                        voice.channel == channel && voice.note == note && !voice.released
                    }) {
                        voice.begin_release(attack, decay);
                    }
                }
                SynthEvent::On {
                    channel,
                    note,
                    velocity,
                } => {
                    voices.retain(|voice| {
                        !(voice.channel == channel && voice.note == note && !voice.released)
                    });
                    if voices.len() >= MAX_VOICES {
                        if let Some(position) = voices.iter().position(|voice| voice.released) {
                            voices.remove(position);
                        } else {
                            voices.remove(0);
                        }
                    }
                    voices.push(Voice::new(channel, note, velocity, rate));
                }
            }
            cursor += 1;
        }
        if !voices.is_empty() {
            let mut sum = 0.0f64;
            for voice in &mut voices {
                let envelope = voice.envelope(attack, decay, release);
                let wave = voice.phase.sin() + 0.25 * (2.0 * voice.phase).sin();
                sum += voice.amp * envelope * wave / 1.25;
                voice.phase = (voice.phase + voice.step) % std::f64::consts::TAU;
                voice.age += 1;
                if voice.released {
                    voice.release_age += 1;
                }
            }
            *sample = (sum as f32).clamp(-1.0, 1.0);
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        voices.retain(|voice| !(voice.released && voice.release_age as f64 >= release));
    }
    out
}

/// Renders `midi` and writes it as a mono 16-bit PCM WAV file at `path`.
pub fn render_to_wav(
    path: &Path,
    midi: &MidiFile,
    sample_rate: u32,
    max_seconds: u32,
) -> Result<PathBuf, String> {
    if sample_rate == 0 {
        return Err("sample_rate must be greater than zero".to_string());
    }
    let samples = render_midi(midi, sample_rate, max_seconds);
    write_audio(path, &samples, 1, sample_rate, RecordFormat::Wav)
}
