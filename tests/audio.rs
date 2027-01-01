use soundgiraffe::audio::{AudioEngine, MediaSource, PlaybackStatus};
use soundgiraffe::dsp::MixerConfig;
use std::time::Duration;

#[test]
fn engine_initial_state_and_controls() {
    let mut engine = AudioEngine::new();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    assert_eq!(engine.current(), None);
    assert_eq!(engine.volume(), 0.75);
    assert_eq!(engine.position(), Duration::ZERO);
    assert_eq!(engine.duration(), None);
    assert!(engine.is_empty());
    assert_eq!(engine.error(), None);
    assert_eq!(engine.analyser().peak_level(), 0.0);
    assert_eq!(engine.mixer().eq_bands, [0.0; 10]);

    engine.set_volume(2.0);
    assert_eq!(engine.volume(), 1.0);
    engine.set_volume(-1.0);
    assert_eq!(engine.volume(), 0.0);
    engine.set_volume(0.4);
    assert_eq!(engine.volume(), 0.4);

    engine.toggle_pause();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    engine.pause();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    engine.resume();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);
    assert!(!engine.poll());
    assert!(!engine.take_finished());
    engine.stop();
    assert_eq!(engine.status(), PlaybackStatus::Stopped);

    let mut mixer = MixerConfig::default();
    mixer.eq_enabled = true;
    engine.set_mixer(mixer.clone());
    assert!(engine.mixer().eq_enabled);
    assert_eq!(engine.mixer().eq_bands, mixer.eq_bands);
}

#[test]
fn media_source_labels() {
    assert_eq!(MediaSource::File("/tmp/a.mp3".into()).label(), "/tmp/a.mp3");
    assert_eq!(
        MediaSource::Stream("https://example.org/live".into()).label(),
        "https://example.org/live"
    );
}
