use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};
use soundgiraffe::dsp::{Analyser, MixerConfig, MixerSource, SCOPE_SAMPLES, SPECTRUM_BARS};
use soundgiraffe::settings::Settings;

fn buffer(channels: u16, rate: u32, samples: Vec<f32>) -> SamplesBuffer {
    SamplesBuffer::new(
        ChannelCount::new(channels).unwrap(),
        SampleRate::new(rate).unwrap(),
        samples,
    )
}

#[test]
fn presets_and_from_settings() {
    assert_eq!(MixerConfig::default().eq_bands, [0.0; 10]);
    assert_eq!(MixerConfig::preset("flat"), Some([0.0; 10]));
    assert_eq!(
        MixerConfig::preset("ROCK"),
        Some([5.0, 3.0, -1.0, -2.0, 1.0, 3.0, 5.0, 5.0, 5.0, 4.0])
    );
    assert_eq!(
        MixerConfig::preset("Bass Boost"),
        Some([8.0, 7.0, 5.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
    );
    assert_eq!(MixerConfig::preset("nonexistent"), None);
    for name in MixerConfig::PRESET_NAMES {
        let bands = MixerConfig::preset(name).unwrap_or_else(|| panic!("missing preset {name}"));
        assert!(
            bands
                .iter()
                .all(|g| g.is_finite() && (-12.0..=12.0).contains(g))
        );
    }

    let mut s = Settings::default();
    s.eq_enabled = true;
    s.eq_bands = MixerConfig::preset("jazz").unwrap();
    s.preamp_db = -2.5;
    s.balance = 0.25;
    s.crossfade_secs = 4;
    let cfg = MixerConfig::from_settings(&s);
    assert!(cfg.eq_enabled);
    assert_eq!(cfg.eq_bands, s.eq_bands);
    assert_eq!(cfg.preamp_db, -2.5);
    assert_eq!(cfg.balance, 0.25);
    assert_eq!(cfg.crossfade_secs, 4);
}

#[test]
fn analyser_tracks_levels_from_mixer() {
    let analyser = Analyser::new();
    assert_eq!(analyser.bands().len(), SPECTRUM_BARS);
    assert_eq!(analyser.waveform().len(), SCOPE_SAMPLES);
    assert_eq!(analyser.peak_level(), 0.0);
    assert!(analyser.bands().iter().all(|&b| b == 0.0));

    let src = buffer(1, 1000, vec![0.5f32; 200]);
    let mut mixer = MixerSource::new(src, &MixerConfig::default(), analyser.clone());
    let out: Vec<f32> = (&mut mixer).collect();
    assert_eq!(out.len(), 200);
    assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-5));
    assert!((analyser.peak_level() - 0.5).abs() < 1e-4);
    assert!(analyser.bands().iter().any(|&b| b > 0.0));
    assert_eq!(mixer.channels().get(), 1);
    assert_eq!(mixer.sample_rate().get(), 1000);
}

#[test]
fn balance_preamp_and_crossfade() {
    let stereo = buffer(2, 1000, vec![1.0f32; 40]);
    let mut cfg = MixerConfig::default();
    cfg.balance = -1.0;
    let out: Vec<f32> = MixerSource::new(stereo, &cfg, Analyser::new()).collect();
    assert_eq!(out.len(), 40);
    assert!(out.iter().enumerate().all(|(i, &s)| {
        if i % 2 == 0 {
            (s - 1.0).abs() < 1e-5
        } else {
            s == 0.0
        }
    }));

    let stereo = buffer(2, 1000, vec![1.0f32; 40]);
    cfg.balance = 1.0;
    let out: Vec<f32> = MixerSource::new(stereo, &cfg, Analyser::new()).collect();
    assert!(out.iter().enumerate().all(|(i, &s)| {
        if i % 2 == 0 {
            s == 0.0
        } else {
            (s - 1.0).abs() < 1e-5
        }
    }));

    let cfg = MixerConfig {
        preamp_db: 6.0,
        ..Default::default()
    };
    let out: Vec<f32> =
        MixerSource::new(buffer(1, 1000, vec![0.25f32; 20]), &cfg, Analyser::new()).collect();
    assert!((out[0] - 0.4988).abs() < 0.001);

    let cfg = MixerConfig {
        crossfade_secs: 1,
        ..Default::default()
    };
    let out: Vec<f32> =
        MixerSource::new(buffer(1, 100, vec![1.0f32; 300]), &cfg, Analyser::new()).collect();
    assert_eq!(out.len(), 300);
    assert!((out[0] - 0.01).abs() < 1e-5);
    assert!((out[199] - 1.0).abs() < 1e-5);
    assert!((out[299] - 1.0).abs() < 1e-5);
}
