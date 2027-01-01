#[path = "../src/queue.rs"]
mod queue;

use queue::{Queue, RepeatMode};
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate};
use soundgiraffe::audio::{AudioEngine, MediaSource, PlaybackStatus};
use soundgiraffe::dsp::{Analyser, MixerConfig, MixerSource};
use soundgiraffe::replaygain::{
    DEFAULT_TARGET_LUFS, GAIN_LIMIT_DB, MAX_ANALYSIS_BYTES, analyze_file, gain_linear,
    integrated_to_replaygain, replay_gain_db, track_gain_for_file,
};
use std::f32::consts::PI;
use std::fs::{self, File};
use std::path::PathBuf;

fn assert_close(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual} (tol {tol})"
    );
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn mono_buffer(samples: Vec<f32>) -> SamplesBuffer {
    SamplesBuffer::new(
        ChannelCount::new(1).unwrap(),
        SampleRate::new(44_100).unwrap(),
        samples,
    )
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("sg-parity-audio-{tag}-{}", std::process::id()));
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

fn wav_mono(sample_rate: u32, pcm: &[i16]) -> Vec<u8> {
    let data_len = pcm.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[test]
fn queue_navigation_and_repeat_modes() {
    let mut queue = Queue::new();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert_eq!(queue.position(), 0);
    assert_eq!(queue.current(), None);
    assert_eq!(queue.repeat(), RepeatMode::Off);
    assert_eq!(queue.repeat_mode(), RepeatMode::Off);
    assert_eq!(RepeatMode::from_str("off").as_str(), "off");
    assert_eq!(RepeatMode::from_str("all").cycle(), RepeatMode::One);
    assert_eq!(RepeatMode::from_str("bogus"), RepeatMode::Off);
    assert!(!queue.shuffle());
    assert_eq!(queue.next(false), None);
    assert_eq!(queue.previous(), None);

    queue.set(["a", "b", "c"], 5);
    assert_eq!(queue.position(), 2);
    assert_eq!(queue.current(), Some("c"));

    queue.set(["a", "b", "c"], 1);
    assert_eq!(queue.current(), Some("b"));
    assert_eq!(queue.next(true), Some("c"));
    assert_eq!(queue.next(false), None);
    assert_eq!(queue.current(), Some("c"));
    assert_eq!(queue.previous(), Some("b"));
    assert_eq!(queue.previous(), Some("a"));
    assert_eq!(queue.previous(), Some("a"));

    queue.set(["a", "b", "c"], 0);
    queue.set_repeat(RepeatMode::One);
    assert_eq!(queue.next(false), Some("a"));
    assert_eq!(queue.next(true), Some("b"));
    assert_eq!(queue.next(false), Some("b"));
    assert_eq!(queue.next(true), Some("c"));
    assert_eq!(queue.next(true), None);

    queue.set_repeat(RepeatMode::All);
    queue.set(["a", "b", "c"], 2);
    assert_eq!(queue.next(true), Some("a"));

    queue.set(Vec::<String>::new(), 99);
    assert_eq!(queue.position(), 0);
    assert_eq!(queue.current(), None);
    assert_eq!(queue.next(false), None);
    assert_eq!(queue.previous(), None);
}

#[test]
fn queue_reorder_remove_and_insert_next_preserve_current() {
    let mut queue = Queue::new();
    queue.set(strings(&["a", "b", "c", "d"]), 2);
    assert_eq!(queue.current(), Some("c"));

    assert!(queue.reorder(0, 3));
    assert_eq!(queue.ids(), strings(&["b", "c", "d", "a"]).as_slice());
    assert_eq!(queue.current(), Some("c"));
    assert_eq!(queue.position(), 1);

    assert!(queue.reorder(3, 0));
    assert_eq!(queue.ids(), strings(&["a", "b", "c", "d"]).as_slice());
    assert_eq!(queue.current(), Some("c"));
    assert_eq!(queue.position(), 2);
    assert!(!queue.reorder(0, 9));
    assert!(!queue.reorder(4, 0));

    assert_eq!(queue.insert_next("x"), 3);
    assert_eq!(queue.ids(), strings(&["a", "b", "c", "x", "d"]).as_slice());
    assert_eq!(queue.current(), Some("c"));

    assert!(queue.remove("b"));
    assert_eq!(queue.ids(), strings(&["a", "c", "x", "d"]).as_slice());
    assert_eq!(queue.current(), Some("c"));
    assert_eq!(queue.position(), 1);

    assert!(queue.remove("c"));
    assert_eq!(queue.ids(), strings(&["a", "x", "d"]).as_slice());
    assert_eq!(queue.current(), Some("x"));
    assert_eq!(queue.position(), 1);
    assert!(!queue.remove("missing"));

    queue.set(strings(&["a", "b"]), 1);
    assert!(queue.remove("b"));
    assert_eq!(queue.current(), Some("a"));

    let mut empty = Queue::new();
    assert_eq!(empty.insert_next("first"), 0);
    assert_eq!(empty.current(), Some("first"));
    empty.clear();
    assert!(empty.is_empty());
    assert_eq!(empty.current(), None);
}

#[test]
fn queue_shuffle_is_deterministic_and_keeps_current() {
    let ids: Vec<String> = (0..10).map(|index| format!("t{index}")).collect();
    let mut queue = Queue::new();
    queue.set(ids.clone(), 2);
    queue.shuffle_remaining(42);

    assert_eq!(queue.current(), Some("t2"));
    assert_eq!(queue.position(), 2);
    assert_eq!(&queue.ids()[..3], &ids[..3]);
    let mut remaining = queue.ids()[3..].to_vec();
    let mut original_remaining = ids[3..].to_vec();
    remaining.sort();
    original_remaining.sort();
    assert_eq!(remaining, original_remaining);

    let mut again = Queue::new();
    again.set(ids, 2);
    again.shuffle_remaining(42);
    assert_eq!(again.ids(), queue.ids());

    assert!(!queue.shuffle());
    assert!(queue.toggle_shuffle());
    assert!(queue.shuffle());
    assert_eq!(queue.current(), Some("t2"));
    assert!(!queue.toggle_shuffle());
    assert!(!queue.shuffle());
}

#[test]
fn queue_snapshot_restore_and_legacy_aliases() {
    let mut queue = Queue::new();
    queue.set(["a", "b", "c", "d"], 1);
    queue.set_repeat(RepeatMode::One);
    queue.shuffle_remaining(7);

    let snapshot = queue.snapshot();
    let restored = Queue::restore(&snapshot).unwrap();
    assert_eq!(restored, queue);
    assert_eq!(restored.current(), Some("b"));
    assert_eq!(restored.repeat(), RepeatMode::One);

    assert!(Queue::restore("{not json").is_err());

    let clamped =
        Queue::restore(r#"{"ids":["x","y"],"position":99,"shuffle":true,"repeat":"all"}"#).unwrap();
    assert_eq!(clamped.position(), 1);
    assert_eq!(clamped.current(), Some("y"));
    assert!(clamped.shuffle());
    assert_eq!(clamped.repeat(), RepeatMode::All);

    let legacy =
        Queue::restore(r#"{"queue":["a","b"],"queue_pos":1,"shuffle":false,"repeat":"one"}"#)
            .unwrap();
    assert_eq!(legacy.ids(), strings(&["a", "b"]).as_slice());
    assert_eq!(legacy.current(), Some("b"));
    assert_eq!(legacy.repeat(), RepeatMode::One);

    let mut target = Queue::new();
    target.restore_into(&snapshot).unwrap();
    assert_eq!(target, queue);
}

#[test]
fn replaygain_gain_linear_and_clamp() {
    assert_close(gain_linear(0.0), 1.0, 1e-6);
    assert_close(gain_linear(6.0), 1.995_262_4, 1e-4);
    assert_close(gain_linear(-6.0), 0.501_187_2, 1e-4);
    let max = 10f32.powf(GAIN_LIMIT_DB / 20.0);
    let min = 10f32.powf(-GAIN_LIMIT_DB / 20.0);
    assert_close(gain_linear(GAIN_LIMIT_DB), max, 1e-6);
    assert_close(gain_linear(-GAIN_LIMIT_DB), min, 1e-6);
    assert_close(gain_linear(100.0), max, 1e-6);
    assert_close(gain_linear(-100.0), min, 1e-6);
    assert_eq!(gain_linear(f32::NAN), 1.0);
    assert_eq!(gain_linear(f32::INFINITY), 1.0);

    assert_close(integrated_to_replaygain(-10.0, -18.0), -8.0, 1e-6);
    assert_close(integrated_to_replaygain(-30.0, -18.0), 12.0, 1e-6);
    assert_close(integrated_to_replaygain(-100.0, -18.0), 24.0, 1e-6);
    assert_close(
        integrated_to_replaygain(-10.0, -23.0),
        replay_gain_db(-10.0, -23.0),
        1e-6,
    );
}

#[test]
fn replaygain_track_gain_file_and_bounds() {
    let dir = TempDir::new("replaygain");
    let sample_rate = 48_000;
    let pitch = 1_000.0;
    let pcm: Vec<i16> = (0..sample_rate)
        .map(|frame| {
            let value = 0.5 * (2.0 * PI * pitch * frame as f32 / sample_rate as f32).sin();
            (value * f32::from(i16::MAX)).round() as i16
        })
        .collect();
    let wav = dir.path("sine.wav");
    fs::write(&wav, wav_mono(sample_rate, &pcm)).unwrap();

    let gain = track_gain_for_file(&wav, DEFAULT_TARGET_LUFS).unwrap();
    let report = analyze_file(&wav, DEFAULT_TARGET_LUFS).unwrap();
    let lufs = report.integrated_lufs.expect("sine has loudness");
    assert_close(gain, replay_gain_db(lufs, DEFAULT_TARGET_LUFS), 1e-6);
    assert_close(gain, report.track_gain_db.unwrap(), 1e-6);

    assert!(track_gain_for_file(&dir.path("missing.wav"), DEFAULT_TARGET_LUFS).is_err());

    let huge = dir.path("huge.wav");
    let file = File::create(&huge).unwrap();
    file.set_len(MAX_ANALYSIS_BYTES + 1).unwrap();
    drop(file);
    let error = analyze_file(&huge, DEFAULT_TARGET_LUFS).unwrap_err();
    assert!(error.contains("too large"), "{error}");
    assert!(track_gain_for_file(&huge, DEFAULT_TARGET_LUFS).is_err());
}

#[test]
fn audio_engine_without_device_state_and_replaygain() {
    let mut engine = AudioEngine::new();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    assert_eq!(engine.current(), None);
    assert!(engine.is_empty());
    assert_eq!(engine.gapless_pending(), 0);
    assert!(engine.gapless_enabled());
    assert_eq!(engine.replaygain_gain_db(), 0.0);
    assert_close(engine.replaygain_gain_linear(), 1.0, 1e-6);
    assert!(!engine.take_playback_ended());
    assert!(!engine.take_finished());

    let error = engine
        .append_gapless(MediaSource::File("/nonexistent/parity-audio.mp3".into()))
        .unwrap_err();
    assert!(error.contains("no active player"), "{error}");
    assert_eq!(engine.error(), Some("no active player"));
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    assert_eq!(engine.current(), None);

    engine.set_replaygain_gain_db(100.0);
    assert_eq!(engine.replaygain_gain_db(), 24.0);
    engine.set_replaygain_gain_db(-100.0);
    assert_eq!(engine.replaygain_gain_db(), -24.0);
    engine.set_replaygain_gain_db(f32::NAN);
    assert_eq!(engine.replaygain_gain_db(), 0.0);
    engine.set_replaygain_gain_db(6.0);
    assert_eq!(engine.replaygain_gain_db(), 6.0);
    assert_close(engine.replaygain_gain_linear(), gain_linear(6.0), 1e-6);

    engine.set_volume(0.5);
    assert_eq!(engine.volume(), 0.5);
    engine.set_volume(2.0);
    assert_eq!(engine.volume(), 1.0);

    engine.set_gapless(false);
    assert!(!engine.gapless_enabled());
    engine.set_gapless(true);
    assert!(engine.gapless_enabled());

    engine.pause();
    engine.resume();
    engine.toggle_pause();
    engine.stop();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    assert!(!engine.poll());
    assert!(!engine.take_playback_ended());
}

#[test]
fn mixer_source_default_balance_and_clamp_unchanged() {
    let source = mono_buffer(vec![0.25; 16]);
    let output: Vec<f32> =
        MixerSource::new(source, &MixerConfig::default(), Analyser::new()).collect();
    assert_eq!(output.len(), 16);
    assert!(output.iter().all(|sample| (sample - 0.25).abs() < 1e-6));

    let source = mono_buffer(vec![0.5; 8]);
    let config = MixerConfig {
        preamp_db: 24.0,
        ..MixerConfig::default()
    };
    let output: Vec<f32> = MixerSource::new(source, &config, Analyser::new()).collect();
    assert!(output.iter().all(|sample| *sample == 1.0));

    let source = mono_buffer(vec![-2.0, 2.0, 0.0, 0.5]);
    let output: Vec<f32> =
        MixerSource::new(source, &MixerConfig::default(), Analyser::new()).collect();
    assert_eq!(output, vec![-1.0, 1.0, 0.0, 0.5]);
}
