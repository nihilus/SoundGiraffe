use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};
use soundgiraffe::dsp::{Analyser, MixerConfig, MixerSource, SCOPE_SAMPLES, SPECTRUM_BARS};
use soundgiraffe::fx::{CompressorConfig, FxChain, FxConfig, FxMeters};
use std::f32::consts::PI;

const RATE: u32 = 44_100;
const CEILING: f32 = 0.97;

struct PipelineOutput {
    samples: Vec<f32>,
    analyser: Analyser,
    meters: FxMeters,
}

fn sine_with_transient(channels: u16, seconds: f32) -> Vec<f32> {
    let frames = (RATE as f32 * seconds).round() as usize;
    let transient_start = frames * 2 / 5;
    let transient_len = (RATE as f32 * 0.015).round() as usize;
    let mut out = Vec::with_capacity(frames * channels as usize);
    for frame in 0..frames {
        let t = frame as f32 / RATE as f32;
        let transient = if (transient_start..transient_start + transient_len).contains(&frame) {
            let dt = (frame - transient_start) as f32 / RATE as f32;
            0.85 * (-dt / 0.003).exp() * (2.0 * PI * 1500.0 * dt).sin()
        } else {
            0.0
        };
        for ch in 0..channels {
            let freq = if ch % 2 == 0 { 440.0 } else { 554.37 };
            let sine = 0.42 * (2.0 * PI * freq * t).sin();
            out.push((sine + transient).clamp(-0.95, 0.95));
        }
    }
    out
}

fn run_pipeline(
    channels: u16,
    input: Vec<f32>,
    mixer_config: &MixerConfig,
    fx_config: &FxConfig,
) -> PipelineOutput {
    let analyser = Analyser::new();
    let meters = FxMeters::new();
    let src = SamplesBuffer::new(
        ChannelCount::new(channels).unwrap(),
        SampleRate::new(RATE).unwrap(),
        input,
    );
    let mixer = MixerSource::new(src, mixer_config, analyser.clone());
    let chain = FxChain::with_meters(mixer, fx_config, meters.clone());
    assert_eq!(chain.channels().get(), channels);
    assert_eq!(chain.sample_rate().get(), RATE);
    PipelineOutput {
        samples: chain.collect(),
        analyser,
        meters,
    }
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

fn assert_ceiling(samples: &[f32]) {
    assert!(!samples.is_empty());
    for (i, &s) in samples.iter().enumerate() {
        assert!(
            s.is_finite() && (-CEILING..=CEILING).contains(&s),
            "sample {i} outside limiter ceiling: {s}"
        );
    }
}

fn assert_meters_and_analyser(out: &PipelineOutput) {
    let (peak_l, peak_r, rms_l, rms_r) = out.meters.snapshot();
    for (name, value) in [
        ("peak_l", peak_l),
        ("peak_r", peak_r),
        ("rms_l", rms_l),
        ("rms_r", rms_r),
    ] {
        assert!(
            value.is_finite() && value > 0.0,
            "{name} is not positive and finite: {value}"
        );
        assert!(value <= CEILING, "{name} exceeded ceiling: {value}");
    }
    let analyser_peak = out.analyser.peak_level();
    assert!(analyser_peak.is_finite() && analyser_peak > 0.0 && analyser_peak <= 1.0);

    let bands = out.analyser.bands();
    assert_eq!(bands.len(), SPECTRUM_BARS);
    let bands_valid = bands
        .iter()
        .all(|b| b.is_finite() && (0.0..=1.0).contains(b));
    assert!(bands_valid, "analyser spectrum has invalid values");
    assert!(
        bands.iter().any(|&b| b > 0.0),
        "analyser spectrum is silent"
    );

    let waveform = out.analyser.waveform();
    assert_eq!(waveform.len(), SCOPE_SAMPLES);
    let waveform_valid = waveform
        .iter()
        .all(|s| s.is_finite() && (-1.0..=1.0).contains(s));
    assert!(waveform_valid, "analyser waveform has invalid values");
    assert!(
        waveform.iter().any(|&s| s != 0.0),
        "analyser waveform is silent"
    );
}

#[test]
fn stereo_pipeline_honours_limiter_and_populates_meters() {
    let input = sine_with_transient(2, 0.6);
    let mixer = MixerConfig {
        eq_enabled: true,
        eq_bands: MixerConfig::preset("rock").unwrap(),
        preamp_db: 6.0,
        ..MixerConfig::default()
    };
    let fx = FxConfig {
        compressor: CompressorConfig {
            enabled: true,
            ..CompressorConfig::default()
        },
        limiter_enabled: true,
        channel_gain_db: 12.0,
        ..FxConfig::default()
    };
    let out = run_pipeline(2, input.clone(), &mixer, &fx);
    assert_eq!(out.samples.len(), input.len());
    assert_ceiling(&out.samples);
    assert_meters_and_analyser(&out);
}

#[test]
fn compressor_preset_reduces_peak_vs_dry() {
    let input = sine_with_transient(2, 0.6);
    let mixer = MixerConfig::default();
    let dry = run_pipeline(2, input.clone(), &mixer, &FxConfig::preset("Dry").unwrap());
    let compressed = run_pipeline(
        2,
        input,
        &mixer,
        &FxConfig::preset("Broadcast Loudness").unwrap(),
    );
    assert_ceiling(&dry.samples);
    assert_ceiling(&compressed.samples);
    assert_meters_and_analyser(&dry);
    assert_meters_and_analyser(&compressed);
    let dry_peak = peak(&dry.samples);
    let comp_peak = peak(&compressed.samples);
    assert!(
        comp_peak < dry_peak * 0.9,
        "compressor preset did not reduce peaks: dry {dry_peak}, compressed {comp_peak}"
    );
}

#[test]
fn delay_and_reverb_tail_is_bounded_and_decays() {
    let mut input = sine_with_transient(2, 0.25);
    input.extend(vec![0.0; RATE as usize * 2 * 2]);
    let dry_end = (RATE as usize / 4) * 2;
    let mixer = MixerConfig::default();
    let wet = run_pipeline(
        2,
        input.clone(),
        &mixer,
        &FxConfig::preset("Ambient Space").unwrap(),
    );
    assert_eq!(wet.samples.len(), input.len());
    assert_ceiling(&wet.samples);
    assert_meters_and_analyser(&wet);

    let early_start = dry_end + (RATE as usize / 20) * 2;
    let early_end = dry_end + (RATE as usize / 2) * 2;
    let late_start = dry_end + (RATE as usize * 3 / 2) * 2;
    let early_rms = rms(&wet.samples[early_start..early_end]);
    let late_rms = rms(&wet.samples[late_start..]);
    assert!(early_rms > 0.005, "no delay/reverb tail: {early_rms}");
    assert!(
        late_rms < early_rms * 0.5,
        "tail did not decay: early {early_rms}, late {late_rms}"
    );

    let dry = run_pipeline(2, input, &mixer, &FxConfig::preset("Dry").unwrap());
    assert_eq!(peak(&dry.samples[dry_end..]), 0.0);
}

#[test]
fn mono_source_runs_through_the_whole_pipeline() {
    let input = sine_with_transient(1, 0.4);
    let mixer = MixerConfig {
        eq_enabled: true,
        eq_bands: MixerConfig::preset("bass boost").unwrap(),
        ..MixerConfig::default()
    };
    let out = run_pipeline(
        1,
        input.clone(),
        &mixer,
        &FxConfig::preset("Warm Master").unwrap(),
    );
    assert_eq!(out.samples.len(), input.len());
    assert_ceiling(&out.samples);
    assert_meters_and_analyser(&out);
}
