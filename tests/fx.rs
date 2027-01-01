use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};
use soundgiraffe::fx::{
    CompressorConfig, DelayConfig, FxChain, FxConfig, FxMeters, ReverbConfig, compressor_makeup_db,
};
use std::f32::consts::PI;
use std::sync::atomic::Ordering;

const RATE: u32 = 44_100;

fn buffer(channels: u16, rate: u32, samples: Vec<f32>) -> SamplesBuffer {
    SamplesBuffer::new(
        ChannelCount::new(channels).unwrap(),
        SampleRate::new(rate).unwrap(),
        samples,
    )
}

fn run(config: &FxConfig, channels: u16, rate: u32, input: Vec<f32>) -> (Vec<f32>, FxMeters) {
    let meters = FxMeters::new();
    let chain = FxChain::with_meters(buffer(channels, rate, input), config, meters.clone());
    let out = chain.collect();
    (out, meters)
}

fn sine(rate: u32, seconds: f32, amp: f32, freq: f32, channels: usize) -> Vec<f32> {
    let frames = (rate as f32 * seconds).round() as usize;
    let mut out = Vec::with_capacity(frames * channels);
    for i in 0..frames {
        let s = amp * (2.0 * PI * freq * i as f32 / rate as f32).sin();
        for _ in 0..channels {
            out.push(s);
        }
    }
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |m, &s| m.max(s.abs()))
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

fn channel_energy(samples: &[f32], ch: usize, channels: usize) -> f32 {
    samples
        .iter()
        .skip(ch)
        .step_by(channels)
        .map(|s| s * s)
        .sum()
}

fn config_is_finite(cfg: &FxConfig) -> bool {
    [
        cfg.compressor.threshold_db,
        cfg.compressor.ratio,
        cfg.compressor.attack_ms,
        cfg.compressor.release_ms,
        cfg.delay.time_ms,
        cfg.delay.feedback,
        cfg.delay.mix,
        cfg.reverb.room_size,
        cfg.reverb.damping,
        cfg.reverb.mix,
        cfg.channel_gain_db,
        cfg.pan,
    ]
    .iter()
    .all(|v| v.is_finite())
}

#[test]
fn compressor_reduces_loud_peaks() {
    let input = sine(RATE, 0.4, 0.9, 220.0, 1);
    let cfg = FxConfig {
        compressor: CompressorConfig {
            enabled: true,
            threshold_db: -24.0,
            ratio: 12.0,
            attack_ms: 1.0,
            release_ms: 100.0,
        },
        ..FxConfig::default()
    };
    assert!(compressor_makeup_db(-24.0, 12.0) > 0.0);
    let (out, _) = run(&cfg, 1, RATE, input.clone());
    let steady = RATE as usize / 10..;
    let in_peak = peak(&input[steady.clone()]);
    let out_peak = peak(&out[steady]);
    assert!(
        out_peak < in_peak * 0.7,
        "compressor did not reduce peaks: input {in_peak}, output {out_peak}"
    );

    let bypass = FxConfig::default();
    let (out, _) = run(&bypass, 1, RATE, input.clone());
    assert!((peak(&out) - peak(&input)).abs() < 1e-5);
}

#[test]
fn limiter_never_exceeds_ceiling() {
    let cfg = FxConfig {
        limiter_enabled: true,
        channel_gain_db: 24.0,
        ..FxConfig::default()
    };
    for channels in [1u16, 2u16] {
        let mut input = sine(RATE, 0.05, 1.0, 330.0, channels as usize);
        for s in &mut input {
            *s = s.signum();
        }
        let (out, meters) = run(&cfg, channels, RATE, input);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 0.97));
        assert!(peak(&out) > 0.9, "limiter crushed the signal");
        assert!(meters.peak_l() <= 0.97 && meters.peak_r() <= 0.97);
    }
}

#[test]
fn delay_produces_echo_tail() {
    let burst = RATE as usize / 50; // 20 ms
    let tail = RATE as usize; // 1 s of silence
    let mut input = vec![0.0; (burst + tail) * 2];
    for frame in input.chunks_exact_mut(2).take(burst) {
        frame[0] = 0.6;
        frame[1] = 0.6;
    }
    let cfg = FxConfig {
        delay: DelayConfig {
            enabled: true,
            time_ms: 60.0,
            feedback: 0.55,
            mix: 0.7,
        },
        ..FxConfig::default()
    };
    let (out, _) = run(&cfg, 2, RATE, input);
    let after_dry = burst * 2;
    let early = rms(&out[after_dry..after_dry + RATE as usize]);
    let late = rms(&out[after_dry + RATE as usize..]);
    assert!(early > 0.01, "no delay echo tail: {early}");
    assert!(
        late < early * 0.3,
        "delay tail did not decay: {early} -> {late}"
    );

    let dry = FxConfig::default();
    let (clean, _) = run(&dry, 2, RATE, vec![0.0; (burst + tail) * 2]);
    assert_eq!(peak(&clean), 0.0);
}

#[test]
fn delay_ping_pongs_between_channels() {
    let delay_frames = (RATE as f32 * 0.04).round() as usize; // 40 ms
    let mut input = vec![0.0; delay_frames * 4 * 2];
    input[0] = 1.0; // impulse on left only
    let cfg = FxConfig {
        delay: DelayConfig {
            enabled: true,
            time_ms: 40.0,
            feedback: 0.5,
            mix: 1.0,
        },
        ..FxConfig::default()
    };
    let (out, _) = run(&cfg, 2, RATE, input);
    let first = &out[delay_frames * 2..delay_frames * 4];
    let second = &out[delay_frames * 4..delay_frames * 6];
    assert!(
        channel_energy(first, 1, 2) > channel_energy(first, 0, 2) * 20.0,
        "first echo should land on the right channel"
    );
    assert!(
        channel_energy(second, 0, 2) > channel_energy(second, 1, 2) * 20.0,
        "second echo should bounce back to the left channel"
    );
}

#[test]
fn reverb_tail_decays() {
    let burst = RATE as usize / 50; // 20 ms
    let mut input = vec![0.0; burst + RATE as usize * 2];
    input[..burst].fill(0.7);
    let cfg = FxConfig {
        reverb: ReverbConfig {
            enabled: true,
            room_size: 0.7,
            damping: 0.3,
            mix: 0.8,
        },
        ..FxConfig::default()
    };
    let (out, _) = run(&cfg, 1, RATE, input);
    let start = burst;
    let early = rms(&out[start + RATE as usize / 10..start + RATE as usize * 3 / 10]);
    let late = rms(&out[start + RATE as usize..start + RATE as usize * 3 / 2]);
    assert!(early > 0.01, "reverb produced no early tail: {early}");
    assert!(
        late > 1e-6 && late < early * 0.5,
        "reverb tail should decay: early {early}, late {late}"
    );
}

#[test]
fn pan_shifts_energy_between_channels() {
    let input = sine(RATE, 0.1, 0.5, 1000.0, 2);
    let energy = |pan: f32| {
        let cfg = FxConfig {
            pan,
            ..FxConfig::default()
        };
        let (out, _) = run(&cfg, 2, RATE, input.clone());
        (channel_energy(&out, 0, 2), channel_energy(&out, 1, 2))
    };
    let (left_l, left_r) = energy(-1.0);
    let (center_l, center_r) = energy(0.0);
    let (right_l, right_r) = energy(1.0);
    assert!(left_l > left_r * 100.0);
    assert!(right_r > right_l * 100.0);
    assert!(left_l > right_l);
    assert!(right_r > left_r);
    assert!((center_l - center_r).abs() < 1e-6);
    assert!((center_l - left_l / 2.0).abs() < 1e-4);
}

#[test]
fn meters_track_peak_and_rms() {
    let input = vec![0.5, 0.25].repeat(RATE as usize); // 1 s
    let (_, meters) = run(&FxConfig::default(), 2, RATE, input);
    assert!((meters.peak_l() - 0.5).abs() < 1e-4);
    assert!((meters.peak_r() - 0.25).abs() < 1e-4);
    assert!((meters.rms_l() - 0.5).abs() < 0.01);
    assert!((meters.rms_r() - 0.25).abs() < 0.01);
    assert_eq!(
        f32::from_bits(meters.peak_l.load(Ordering::Relaxed)),
        meters.peak_l()
    );
    assert_eq!(
        meters.snapshot(),
        (
            meters.peak_l(),
            meters.peak_r(),
            meters.rms_l(),
            meters.rms_r()
        )
    );
    meters.reset();
    assert_eq!(meters.snapshot(), (0.0, 0.0, 0.0, 0.0));
}

#[test]
fn preset_names_resolve() {
    assert_eq!(
        FxConfig::PRESET_NAMES,
        &[
            "Vocal Polish",
            "Warm Master",
            "Broadcast Loudness",
            "Ambient Space",
            "Dry"
        ]
    );
    for name in FxConfig::PRESET_NAMES {
        let cfg = FxConfig::preset(name).unwrap_or_else(|| panic!("missing preset {name}"));
        assert!(config_is_finite(&cfg));
        assert_eq!(FxConfig::preset(&name.to_ascii_lowercase()), Some(cfg));
    }
    assert_eq!(FxConfig::preset("Dry"), Some(FxConfig::default()));
    assert!(
        FxConfig::preset("Broadcast Loudness")
            .unwrap()
            .compressor
            .enabled
    );
    assert!(FxConfig::preset("Ambient Space").unwrap().reverb.enabled);
    assert!(FxConfig::preset("Vocal Polish").unwrap().delay.enabled);
    assert!(FxConfig::preset("unknown").is_none());
    assert_eq!(FxConfig::from_preset("unknown"), FxConfig::default());
}

#[test]
fn stereo_and_mono_both_work() {
    for name in FxConfig::PRESET_NAMES {
        let cfg = FxConfig::preset(name).unwrap();
        for channels in [1u16, 2u16] {
            let input = sine(RATE, 0.05, 0.6, 440.0, channels as usize);
            let (out, meters) = run(&cfg, channels, RATE, input.clone());
            assert_eq!(out.len(), input.len(), "preset {name}, {channels}ch");
            assert!(out.iter().all(|s| s.is_finite()));
            if cfg.limiter_enabled {
                assert!(out.iter().all(|s| s.abs() <= 0.97));
            }
            assert!(meters.peak_l() > 0.0);
        }
    }

    let input = sine(RATE, 0.05, 0.4, 440.0, 2);
    let (dry_out, _) = run(&FxConfig::preset("Dry").unwrap(), 2, RATE, input.clone());
    assert_eq!(dry_out, input);

    let cfg = FxConfig::preset("Ambient Space").unwrap();
    let src = buffer(2, RATE, sine(RATE, 0.2, 0.5, 440.0, 2));
    let chain = FxChain::new(src, &cfg);
    assert_eq!(chain.channels().get(), 2);
    assert_eq!(chain.sample_rate().get(), RATE);
    assert!(chain.total_duration().is_some());
}

#[test]
fn sample_rate_independent_delay_and_limiter() {
    let cfg = FxConfig {
        delay: DelayConfig {
            enabled: true,
            time_ms: 40.0,
            feedback: 0.4,
            mix: 1.0,
        },
        limiter_enabled: true,
        channel_gain_db: 12.0,
        ..FxConfig::default()
    };
    for rate in [22_050u32, 48_000, 96_000] {
        let delay_frames = (rate as f32 * 0.04).round() as usize;
        let mut input = vec![0.0; delay_frames * 3 * 2];
        input[0] = 0.8;
        let (out, _) = run(&cfg, 2, rate, input);
        assert!(out.iter().all(|s| s.abs() <= 0.97));
        let first = &out[delay_frames * 2..delay_frames * 4];
        let second = &out[delay_frames * 4..delay_frames * 6];
        assert!(
            channel_energy(first, 1, 2) > 0.0,
            "missing echo at {rate} Hz"
        );
        assert!(
            channel_energy(second, 0, 2) > 0.0,
            "missing bounce at {rate} Hz"
        );
        assert!(channel_energy(first, 1, 2) > channel_energy(first, 0, 2));
    }
}

#[test]
fn deterministic_and_reconfigurable() {
    let cfg = FxConfig::preset("Vocal Polish").unwrap();
    let input = sine(22_050, 0.15, 0.5, 220.0, 2);
    let (a, ma) = run(&cfg, 2, 22_050, input.clone());
    let (b, mb) = run(&cfg, 2, 22_050, input.clone());
    assert_eq!(a, b);
    assert_eq!(ma.snapshot(), mb.snapshot());

    let mut chain = FxChain::new(buffer(2, RATE, input.clone()), &FxConfig::default());
    let untouched: Vec<f32> = (&mut chain).collect();
    assert_eq!(untouched, input);

    let mut chain = FxChain::new(buffer(2, RATE, input.clone()), &FxConfig::default());
    chain.set_config(&cfg);
    assert_eq!(chain.config(), cfg);
    let processed: Vec<f32> = chain.collect();
    assert_ne!(processed, input);
    assert!(processed.iter().all(|s| s.abs() <= 0.97));
}
