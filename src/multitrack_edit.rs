//! Non-destructive multitrack timeline edits and fade-aware mixdown.
//!
//! This module wraps [`MultitrackSession`] and [`TrackClip`] with index-based
//! timeline operations (`move_clip`, `trim_clip`, `split_clip`,
//! `set_clip_gain`) and a [`TimelineEdit`] list for batch editing.
//!
//! [`TrackClip`] has no fade fields, so fade-in/fade-out settings live in
//! [`ClipFade`] entries keyed by `(track, clip)` and are applied while
//! rendering through [`render_mixdown_with_fades`] or
//! [`render_mixdown_with_edits`]. [`apply_timeline_edits`] validates and
//! applies structural edits; `SetFade` entries are validated but only take
//! effect through the render helpers.

use crate::fx::FxChain;
use crate::multitrack::{
    MAX_MIXDOWN_BYTES, MAX_MIXDOWN_MS, MixdownReport, MultitrackSession, TrackClip,
};
use crate::recorder::{PcmBitDepth, RecordFormat, write_audio_with_depth};
use rodio::{ChannelCount, Decoder, SampleRate, Source};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

const MIX_CHANNELS: u16 = 2;
const LIMITER_THRESHOLD: f32 = 0.85;
const LIMITER_CEILING: f32 = 1.0;

/// One non-destructive timeline edit.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineEdit {
    MoveClip {
        track: usize,
        clip: usize,
        offset_ms: u64,
    },
    TrimClip {
        track: usize,
        clip: usize,
        start_ms: u64,
        end_ms: Option<u64>,
    },
    SplitClip {
        track: usize,
        clip: usize,
        at_ms: u64,
    },
    SetClipGain {
        track: usize,
        clip: usize,
        gain_db: f32,
    },
    SetFade {
        track: usize,
        clip: usize,
        fade_in_ms: u32,
        fade_out_ms: u32,
    },
}

/// Fade-in/fade-out envelope for one clip, identified by post-edit indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipFade {
    pub track: usize,
    pub clip: usize,
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
}

fn validate_session(session: &MultitrackSession) -> Result<(), String> {
    if session.sample_rate == 0 {
        return Err("session sample_rate must be greater than zero".to_string());
    }
    if !session.tempo_bpm.is_finite() || session.tempo_bpm <= 0.0 {
        return Err("session tempo_bpm must be a positive finite number".to_string());
    }
    if session.time_signature.0 == 0 || session.time_signature.1 == 0 {
        return Err(
            "session time_signature must have positive numerator and denominator".to_string(),
        );
    }
    for track in &session.tracks {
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

fn clip_at(session: &MultitrackSession, track: usize, clip: usize) -> Result<&TrackClip, String> {
    let track_count = session.tracks.len();
    let lane = session
        .tracks
        .get(track)
        .ok_or_else(|| format!("track index {track} out of range ({track_count} tracks)"))?;
    let clip_count = lane.clips.len();
    lane.clips.get(clip).ok_or_else(|| {
        format!("track {track}: clip index {clip} out of range ({clip_count} clips)")
    })
}

fn clip_at_mut(
    session: &mut MultitrackSession,
    track: usize,
    clip: usize,
) -> Result<&mut TrackClip, String> {
    let track_count = session.tracks.len();
    let lane = session
        .tracks
        .get_mut(track)
        .ok_or_else(|| format!("track index {track} out of range ({track_count} tracks)"))?;
    let clip_count = lane.clips.len();
    lane.clips.get_mut(clip).ok_or_else(|| {
        format!("track {track}: clip index {clip} out of range ({clip_count} clips)")
    })
}

/// Moves clip `clip` on `track` to timeline position `offset_ms`.
pub fn move_clip(
    session: &mut MultitrackSession,
    track: usize,
    clip: usize,
    offset_ms: u64,
) -> Result<(), String> {
    let target = clip_at_mut(session, track, clip)?;
    target.offset_ms = offset_ms;
    Ok(())
}

/// Sets the source trim range (`start_ms`, optional `end_ms`) of a clip.
pub fn trim_clip(
    session: &mut MultitrackSession,
    track: usize,
    clip: usize,
    start_ms: u64,
    end_ms: Option<u64>,
) -> Result<(), String> {
    if let Some(end_ms) = end_ms
        && end_ms <= start_ms
    {
        return Err(format!(
            "trim end_ms {end_ms} must be greater than start_ms {start_ms}"
        ));
    }
    let target = clip_at_mut(session, track, clip)?;
    target.start_ms = start_ms;
    target.end_ms = end_ms;
    Ok(())
}

/// Sets the linear gain (in dB) of a clip.
pub fn set_clip_gain(
    session: &mut MultitrackSession,
    track: usize,
    clip: usize,
    gain_db: f32,
) -> Result<(), String> {
    if !gain_db.is_finite() {
        return Err("clip gain_db must be finite".to_string());
    }
    let target = clip_at_mut(session, track, clip)?;
    target.gain_db = gain_db;
    Ok(())
}

fn media_duration_ms(path: &Path) -> Result<u64, String> {
    if let Ok(file) = File::open(path)
        && let Ok(decoder) = Decoder::new(BufReader::new(file))
        && let Some(duration) = decoder.total_duration()
    {
        return Ok((duration.as_secs_f64() * 1000.0).round() as u64);
    }
    let (samples, channels, rate) = crate::audio_edit::decode_samples(path, usize::MAX)?;
    if channels == 0 || rate == 0 {
        return Err(format!("{}: invalid audio stream", path.display()));
    }
    let frames = samples.len() / channels as usize;
    Ok((frames as u64).saturating_mul(1000) / u64::from(rate))
}

fn clip_length_ms(clip: &TrackClip) -> Result<u64, String> {
    if let Some(end_ms) = clip.end_ms {
        if end_ms <= clip.start_ms {
            return Err(format!(
                "clip '{}': end_ms {end_ms} must be greater than start_ms {}",
                clip.path, clip.start_ms
            ));
        }
        return Ok(end_ms - clip.start_ms);
    }
    let total_ms = media_duration_ms(Path::new(&clip.path))?;
    if total_ms <= clip.start_ms {
        return Err(format!(
            "clip '{}': start_ms {} is beyond media duration {total_ms} ms",
            clip.path, clip.start_ms
        ));
    }
    Ok(total_ms - clip.start_ms)
}

/// Splits clip `clip` on `track` at timeline time `at_ms`, inserting the
/// right-hand part directly after the original clip. Fails when `at_ms` is not
/// strictly inside the clip.
pub fn split_clip(
    session: &mut MultitrackSession,
    track: usize,
    clip: usize,
    at_ms: u64,
) -> Result<(), String> {
    let original = clip_at(session, track, clip)?.clone();
    if at_ms <= original.offset_ms {
        return Err(format!(
            "split point {at_ms} ms is at or before clip start {} ms",
            original.offset_ms
        ));
    }
    let length_ms = clip_length_ms(&original)?;
    let relative = at_ms - original.offset_ms;
    if relative >= length_ms {
        let end_ms = original.offset_ms.saturating_add(length_ms);
        return Err(format!(
            "split point {at_ms} ms is at or after clip end {end_ms} ms"
        ));
    }
    let right_offset = original
        .offset_ms
        .checked_add(relative)
        .ok_or_else(|| "clip offset overflow while splitting".to_string())?;
    let left_end = original
        .start_ms
        .checked_add(relative)
        .ok_or_else(|| "clip source position overflow while splitting".to_string())?;
    let mut right = original.clone();
    right.offset_ms = right_offset;
    right.start_ms = left_end;
    let lane = session
        .tracks
        .get_mut(track)
        .ok_or_else(|| format!("track index {track} out of range"))?;
    if clip >= lane.clips.len() {
        return Err(format!("track {track}: clip index {clip} out of range"));
    }
    lane.clips[clip].end_ms = Some(left_end);
    lane.clips.insert(clip + 1, right);
    Ok(())
}

fn apply_edits_with_fades_map(
    session: &mut MultitrackSession,
    edits: &[TimelineEdit],
) -> Result<BTreeMap<(usize, usize), (u32, u32)>, String> {
    let mut fades: BTreeMap<(usize, usize), (u32, u32)> = BTreeMap::new();
    for edit in edits {
        match edit {
            TimelineEdit::MoveClip {
                track,
                clip,
                offset_ms,
            } => move_clip(session, *track, *clip, *offset_ms)?,
            TimelineEdit::TrimClip {
                track,
                clip,
                start_ms,
                end_ms,
            } => trim_clip(session, *track, *clip, *start_ms, *end_ms)?,
            TimelineEdit::SetClipGain {
                track,
                clip,
                gain_db,
            } => set_clip_gain(session, *track, *clip, *gain_db)?,
            TimelineEdit::SetFade {
                track,
                clip,
                fade_in_ms,
                fade_out_ms,
            } => {
                clip_at(session, *track, *clip)?;
                if *fade_in_ms == 0 && *fade_out_ms == 0 {
                    fades.remove(&(*track, *clip));
                } else {
                    fades.insert((*track, *clip), (*fade_in_ms, *fade_out_ms));
                }
            }
            TimelineEdit::SplitClip { track, clip, at_ms } => {
                split_clip(session, *track, *clip, *at_ms)?;
                let mut updated = BTreeMap::new();
                for ((fade_track, fade_clip), (fade_in_ms, fade_out_ms)) in
                    std::mem::take(&mut fades)
                {
                    if fade_track == *track && fade_clip > *clip {
                        updated.insert((fade_track, fade_clip + 1), (fade_in_ms, fade_out_ms));
                    } else if fade_track == *track && fade_clip == *clip {
                        updated.insert((fade_track, fade_clip), (fade_in_ms, 0));
                        updated.insert((fade_track, fade_clip + 1), (0, fade_out_ms));
                    } else {
                        updated.insert((fade_track, fade_clip), (fade_in_ms, fade_out_ms));
                    }
                }
                fades = updated;
            }
        }
    }
    Ok(fades)
}

/// Applies `edits` in order and returns the resulting fade table for the
/// post-edit clip indices. Fade entries follow splits: the left part keeps the
/// fade-in, the right part keeps the fade-out.
pub fn apply_timeline_edits_with_fades(
    session: &mut MultitrackSession,
    edits: &[TimelineEdit],
) -> Result<Vec<ClipFade>, String> {
    let fades = apply_edits_with_fades_map(session, edits)?;
    Ok(fades
        .into_iter()
        .map(|((track, clip), (fade_in_ms, fade_out_ms))| ClipFade {
            track,
            clip,
            fade_in_ms,
            fade_out_ms,
        })
        .collect())
}

/// Applies structural timeline edits in order. `SetFade` entries are validated
/// but, because [`TrackClip`] has no fade fields, their envelopes are only
/// rendered via [`render_mixdown_with_edits`] or
/// [`apply_timeline_edits_with_fades`].
pub fn apply_timeline_edits(
    session: &mut MultitrackSession,
    edits: &[TimelineEdit],
) -> Result<(), String> {
    apply_edits_with_fades_map(session, edits).map(|_| ())
}

fn ms_to_frames(ms: u64, sample_rate: u32) -> usize {
    ((ms as u128 * sample_rate as u128 / 1000).min(usize::MAX as u128)) as usize
}

fn db_to_gain(db: f32) -> f32 {
    10f64.powf(db.clamp(-120.0, 24.0) as f64 / 20.0) as f32
}

fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    if pan == 0.0 {
        return (1.0, 1.0);
    }
    let angle = f64::from(pan + 1.0) * std::f64::consts::FRAC_PI_4;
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

fn sample_pair(samples: &[f32], base: usize, channels: usize) -> (f32, f32) {
    let left = samples[base];
    let right = if channels >= 2 {
        samples[base + 1]
    } else {
        left
    };
    (left, right)
}

#[allow(clippy::too_many_arguments)]
fn mix_clip(
    mix: &mut [f32],
    total_frames: usize,
    sample_rate: u32,
    clip: &TrackClip,
    gain: f32,
    pan_l: f32,
    pan_r: f32,
    fade_in_ms: u32,
    fade_out_ms: u32,
) -> Result<usize, String> {
    let dest_start = ms_to_frames(clip.offset_ms, sample_rate);
    let window_frames = total_frames.saturating_sub(dest_start);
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

    let fade_in_frames = ms_to_frames(u64::from(fade_in_ms), sample_rate).min(out_frames);
    let fade_out_frames = ms_to_frames(u64::from(fade_out_ms), sample_rate).min(out_frames);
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
        let mut envelope = 1.0f32;
        if fade_in_frames > 0 && frame < fade_in_frames {
            envelope *= frame as f32 / fade_in_frames as f32;
        }
        if fade_out_frames > 0 && frame >= out_frames - fade_out_frames {
            let offset = frame - (out_frames - fade_out_frames);
            envelope *= (fade_out_frames - 1 - offset) as f32 / fade_out_frames as f32;
        }
        let out = (dest_start + frame) * MIX_CHANNELS as usize;
        mix[out] += left * gain_l * envelope;
        mix[out + 1] += right * gain_r * envelope;
    }
    Ok(out_frames)
}

fn render_mixdown_internal(
    session: &MultitrackSession,
    fades: &BTreeMap<(usize, usize), (u32, u32)>,
    out_path: &Path,
) -> Result<MixdownReport, String> {
    validate_session(session)?;
    let ext = out_path
        .extension()
        .and_then(|ext| ext.to_str())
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

    let mut mix = vec![0.0f32; frames * MIX_CHANNELS as usize];
    let mut clips_rendered = 0usize;
    let any_solo = session.tracks.iter().any(|track| track.solo);
    for (track_index, track) in session.tracks.iter().enumerate() {
        let active = if any_solo {
            track.solo && !track.muted
        } else {
            !track.muted
        };
        if !active {
            continue;
        }
        let track_gain = db_to_gain(track.gain_db);
        let (pan_l, pan_r) = pan_gains(track.pan);
        for (clip_index, clip) in track.clips.iter().enumerate() {
            let (fade_in_ms, fade_out_ms) = fades
                .get(&(track_index, clip_index))
                .copied()
                .unwrap_or((0, 0));
            let rendered = mix_clip(
                &mut mix,
                frames,
                session.sample_rate,
                clip,
                track_gain * db_to_gain(clip.gain_db),
                pan_l,
                pan_r,
                fade_in_ms,
                fade_out_ms,
            )
            .map_err(|error| format!("track '{}' clip '{}': {error}", track.name, clip.path))?;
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
    let chain = FxChain::new(buffer, &session.master_fx);
    let mut mastered: Vec<f32> = chain.collect();
    if mastered.len() < frames * MIX_CHANNELS as usize {
        mastered.resize(frames * MIX_CHANNELS as usize, 0.0);
    }
    let mut peak = 0.0f32;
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
        .map_err(|error| format!("{}: {error}", out_path.display()))?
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

/// Renders `session` to `out_path` with the supplied clip fades (indices refer
/// to the unedited session).
pub fn render_mixdown_with_fades(
    session: &MultitrackSession,
    fades: &[ClipFade],
    out_path: &Path,
) -> Result<MixdownReport, String> {
    let mut map = BTreeMap::new();
    for fade in fades {
        clip_at(session, fade.track, fade.clip)?;
        if fade.fade_in_ms > 0 || fade.fade_out_ms > 0 {
            map.insert((fade.track, fade.clip), (fade.fade_in_ms, fade.fade_out_ms));
        }
    }
    render_mixdown_internal(session, &map, out_path)
}

/// Clones `session`, applies `edits` in order and renders the resulting
/// arrangement (including any `SetFade` envelopes) to `out_path`.
pub fn render_mixdown_with_edits(
    session: &MultitrackSession,
    edits: &[TimelineEdit],
    out_path: &Path,
) -> Result<MixdownReport, String> {
    let mut edited = session.clone();
    let fades = apply_edits_with_fades_map(&mut edited, edits)?;
    render_mixdown_internal(&edited, &fades, out_path)
}
