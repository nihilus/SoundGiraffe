use soundgiraffe::audacity_exec::{execute_chain, execute_nyquist};
use soundgiraffe::audio_edit::decode_samples;
use soundgiraffe::effect_hosts::{
    BuiltinEffect, EffectDescriptor, EffectKind, EffectRack, NativeEffect,
    apply_builtin_effect_chain, scan_paths,
};
use soundgiraffe::midi::{
    MAX_MIDI_BYTES, MidiEventKind, MidiFile, parse_midi, render_midi, render_to_wav,
};
use soundgiraffe::multitrack::{MultitrackSession, TrackClip, TrackLane};
use soundgiraffe::multitrack_edit::{
    ClipFade, TimelineEdit, apply_timeline_edits, apply_timeline_edits_with_fades, move_clip,
    render_mixdown_with_edits, render_mixdown_with_fades, set_clip_gain, split_clip, trim_clip,
};
use soundgiraffe::recorder::{RecordFormat, write_audio};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "soundgiraffe-parity-{tag}-{}-{seq}",
            std::process::id()
        ));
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

fn assert_close(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual} (tol {tol})"
    );
}

// ---------------------------------------------------------------- MIDI tests

fn push_vlq(out: &mut Vec<u8>, mut value: u32) {
    let mut bytes = [0u8; 4];
    let mut len = 0usize;
    bytes[len] = (value & 0x7F) as u8;
    len += 1;
    value >>= 7;
    while value > 0 {
        bytes[len] = ((value & 0x7F) as u8) | 0x80;
        len += 1;
        value >>= 7;
    }
    for index in (0..len).rev() {
        out.push(bytes[index]);
    }
}

fn smf_header(format: u16, track_count: u16, division: u16) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&format.to_be_bytes());
    out.extend_from_slice(&track_count.to_be_bytes());
    out.extend_from_slice(&division.to_be_bytes());
    out
}

fn track_chunk(events: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(events.len() as u32).to_be_bytes());
    out.extend_from_slice(events);
    out
}

fn format0_fixture() -> Vec<u8> {
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]);
    track.extend_from_slice(&[0x00, 0xC0, 0x05]);
    track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
    push_vlq(&mut track, 480);
    track.extend_from_slice(&[0x80, 0x3C, 0x40]);
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut out = smf_header(0, 1, 480);
    out.extend_from_slice(&track_chunk(&track));
    out
}

#[test]
fn parses_format0_smf_with_tempo_and_notes() {
    let midi = parse_midi(&format0_fixture()).unwrap();
    assert_eq!(midi.format, 0);
    assert_eq!(midi.division, 480);
    assert_eq!(midi.tracks.len(), 1);
    assert_eq!(midi.events.len(), 4);
    assert!(matches!(
        midi.events[0].kind,
        MidiEventKind::Tempo {
            microseconds_per_quarter: 500_000
        }
    ));
    assert_eq!(midi.events[0].tick_ms, 0);
    assert!(matches!(
        midi.events[1].kind,
        MidiEventKind::ProgramChange {
            channel: 0,
            program: 5
        }
    ));
    let note_on = midi
        .events
        .iter()
        .find(|event| matches!(event.kind, MidiEventKind::NoteOn { .. }))
        .unwrap();
    assert_eq!(note_on.tick_ms, 0);
    assert!(matches!(
        note_on.kind,
        MidiEventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100
        }
    ));
    let note_off = midi
        .events
        .iter()
        .find(|event| matches!(event.kind, MidiEventKind::NoteOff { .. }))
        .unwrap();
    assert_eq!(note_off.tick_ms, 500);
    assert!(matches!(
        note_off.kind,
        MidiEventKind::NoteOff {
            channel: 0,
            note: 60,
            velocity: 64
        }
    ));
}

#[test]
fn parses_format1_running_status_and_velocity_zero_note_off() {
    let mut track0 = Vec::new();
    track0.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]);
    track0.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut track1 = Vec::new();
    track1.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
    push_vlq(&mut track1, 300);
    track1.extend_from_slice(&[0x3C, 0x00]);
    track1.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut bytes = smf_header(1, 2, 480);
    bytes.extend_from_slice(&track_chunk(&track0));
    bytes.extend_from_slice(&track_chunk(&track1));

    let midi = MidiFile::parse(&bytes).unwrap();
    assert_eq!(midi.format, 1);
    assert_eq!(midi.tracks.len(), 2);
    let off = midi
        .events
        .iter()
        .find(|event| matches!(event.kind, MidiEventKind::NoteOff { .. }))
        .unwrap();
    assert_eq!(off.tick_ms, 313);
    assert!(matches!(
        off.kind,
        MidiEventKind::NoteOff {
            channel: 0,
            note: 60,
            velocity: 0
        }
    ));
}

#[test]
fn midi_parser_rejects_malformed_and_oversized_input() {
    assert!(parse_midi(b"not a midi file").is_err());

    let mut bad_format = smf_header(2, 1, 480);
    bad_format.extend_from_slice(&track_chunk(&[0x00, 0xFF, 0x2F, 0x00]));
    let err = parse_midi(&bad_format).unwrap_err();
    assert!(err.contains("format"), "{err}");

    let mut smpte = smf_header(0, 1, 0xE728);
    smpte.extend_from_slice(&track_chunk(&[0x00, 0xFF, 0x2F, 0x00]));
    assert!(parse_midi(&smpte).unwrap_err().contains("SMPTE"));

    let mut truncated = format0_fixture();
    truncated.truncate(truncated.len() - 3);
    assert!(parse_midi(&truncated).is_err());

    let huge = vec![0u8; MAX_MIDI_BYTES + 1];
    let err = parse_midi(&huge).unwrap_err();
    assert!(err.contains("too large"), "{err}");

    let mut bad_vlq_track = vec![0xFF, 0xFF, 0xFF, 0xFF, 0x7F];
    bad_vlq_track.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    let mut bad_vlq = smf_header(0, 1, 480);
    bad_vlq.extend_from_slice(&track_chunk(&bad_vlq_track));
    let err = parse_midi(&bad_vlq).unwrap_err();
    assert!(err.contains("4 bytes"), "{err}");
}

#[test]
fn renders_midi_and_writes_wav() {
    let midi = parse_midi(&format0_fixture()).unwrap();
    let samples = render_midi(&midi, 8_000, 2);
    assert!(!samples.is_empty());
    assert!(samples.len() <= 8_000 * 2);
    assert!(samples.iter().all(|sample| sample.is_finite()));
    assert!(samples.iter().all(|sample| sample.abs() <= 1.0));
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert!(peak > 0.02, "expected audible synthesis, peak={peak}");

    let bounded = render_midi(&midi, 8_000, 0);
    assert!(bounded.is_empty());

    let dir = TempDir::new("midi-wav");
    let path = dir.path("render.wav");
    let written = render_to_wav(&path, &midi, 8_000, 2).unwrap();
    assert_eq!(written, path);
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"RIFF"));
    assert!(bytes.len() > 44);
    let (decoded, channels, rate) = decode_samples(&path, usize::MAX).unwrap();
    assert_eq!(channels, 1);
    assert_eq!(rate, 8_000);
    assert_eq!(decoded.len(), samples.len());

    assert!(render_to_wav(&path, &midi, 0, 2).is_err());
}

#[test]
fn render_midi_bounds_duration_and_handles_empty_midi() {
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0x90, 0x45, 0x7F]);
    push_vlq(&mut track, 200_000);
    track.extend_from_slice(&[0x80, 0x45, 0x40]);
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut bytes = smf_header(0, 1, 480);
    bytes.extend_from_slice(&track_chunk(&track));
    let midi = parse_midi(&bytes).unwrap();
    let samples = render_midi(&midi, 1_000, 1);
    assert_eq!(samples.len(), 1_000);

    let empty = MidiFile {
        format: 0,
        division: 480,
        tracks: Vec::new(),
        events: Vec::new(),
    };
    assert!(render_midi(&empty, 8_000, 2).is_empty());
}

// --------------------------------------------------------- effect host tests

#[cfg(unix)]
#[test]
fn scans_and_hosts_ladspa_gain_plugin() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/libgain_ladspa.so");
    if !path.exists() {
        return;
    }
    let descriptors = scan_paths(&[path.clone()]);
    assert_eq!(descriptors.len(), 1);
    let descriptor = &descriptors[0];
    assert_eq!(descriptor.kind, EffectKind::Ladspa);
    assert!(descriptor.name.contains("Gain"), "{:?}", descriptor.name);
    assert_eq!(descriptor.vendor, "SoundGiraffe");
    assert_eq!(descriptor.unique_id, "9999");
    assert_eq!(descriptor.path, path);
    assert_eq!(descriptor.params.len(), 1);
    let param = &descriptor.params[0];
    assert_eq!(param.name, "Gain");
    assert_eq!(param.port, 2);
    assert_close(param.default_value, 1.0, 1e-6);
    assert_close(param.min_value, 0.0, 1e-6);
    assert_close(param.max_value, 2.0, 1e-6);

    let mut effect = NativeEffect::load(descriptor, 44_100).unwrap();
    effect.set_control(2, 0.5).unwrap();
    let mut samples = [1.0f32, -0.5, 0.25];
    effect.process_in_place(&mut samples).unwrap();
    assert_close(samples[0], 0.5, 1e-6);
    assert_close(samples[1], -0.25, 1e-6);
    assert_close(samples[2], 0.125, 1e-6);
    assert!(effect.set_control(2, f32::NAN).is_err());

    let mut rack = EffectRack::with_descriptors(&descriptors, 44_100).unwrap();
    assert_eq!(rack.len(), 1);
    rack.set_control(0, 2, 2.0).unwrap();
    let mut stereo = [0.25f32, -0.25, 0.5, -0.5];
    rack.process(&mut stereo, 2).unwrap();
    assert_close(stereo[0], 0.5, 1e-6);
    assert_close(stereo[1], -0.5, 1e-6);
    assert_close(stereo[2], 1.0, 1e-6);
    assert_close(stereo[3], -1.0, 1e-6);
    assert!(rack.process(&mut stereo[..3], 2).is_err());
}

#[test]
fn scans_bundle_descriptors_and_errors_cleanly_for_fake_files() {
    let dir = TempDir::new("scan");
    let clap = dir.path("FakeSynth.clap");
    fs::write(&clap, b"not a shared library").unwrap();
    let vst3 = dir.path("FakeVst.vst3");
    fs::create_dir_all(vst3.join("Contents/x86_64-linux")).unwrap();
    fs::write(vst3.join("Contents/x86_64-linux/plugin.so"), b"broken").unwrap();
    let au = dir.path("FakeUnit.component");
    fs::create_dir_all(&au).unwrap();
    let plain = dir.path("not-a-plugin.so");
    fs::write(&plain, b"plain shared object").unwrap();

    let descriptors = scan_paths(&[dir.0.clone(), dir.path("missing.clap")]);
    assert_eq!(descriptors.len(), 3, "{descriptors:?}");
    let clap_desc = descriptors
        .iter()
        .find(|descriptor| descriptor.kind == EffectKind::Clap)
        .unwrap();
    assert_eq!(clap_desc.name, "FakeSynth");
    assert_eq!(clap_desc.path, clap);
    assert!(!clap_desc.unique_id.is_empty());
    let vst_desc = descriptors
        .iter()
        .find(|descriptor| descriptor.kind == EffectKind::Vst3)
        .unwrap();
    assert_eq!(vst_desc.name, "FakeVst");
    let au_desc = descriptors
        .iter()
        .find(|descriptor| descriptor.kind == EffectKind::AudioUnit)
        .unwrap();
    assert_eq!(au_desc.name, "FakeUnit");

    let index = descriptors
        .iter()
        .position(|descriptor| descriptor.kind == EffectKind::Clap)
        .unwrap();
    let err = NativeEffect::load(&descriptors[index], 44_100)
        .err()
        .expect("CLAP must fail cleanly");
    assert!(err.contains("unsupported_runtime"), "{err}");

    let fake_ladspa = EffectDescriptor {
        kind: EffectKind::Ladspa,
        name: "Broken".to_string(),
        vendor: "Nobody".to_string(),
        path: plain,
        unique_id: "1".to_string(),
        params: Vec::new(),
    };
    let err = NativeEffect::load(&fake_ladspa, 44_100)
        .err()
        .expect("fake LADSPA must fail cleanly");
    assert!(!err.is_empty());
}

#[test]
fn builtin_effect_chain_applies_edits_and_presets() {
    let mut samples = vec![0.25f32, -0.5, 0.125, -0.25];
    apply_builtin_effect_chain(
        &mut samples,
        1,
        44_100,
        &[
            BuiltinEffect::Normalize { target_dbfs: -6.0 },
            BuiltinEffect::Reverse,
        ],
    )
    .unwrap();
    let target = 10f32.powf(-6.0 / 20.0);
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert_close(peak, target, 1e-5);
    assert_close(samples[0], -target * 0.5, 1e-5);
    assert_close(samples[1], target * 0.25, 1e-5);

    let mut stereo = vec![1.0f32; 16];
    apply_builtin_effect_chain(
        &mut stereo,
        2,
        44_100,
        &[BuiltinEffect::Preset("Dry".to_string())],
    )
    .unwrap();
    assert!(stereo.iter().all(|sample| (*sample - 1.0).abs() < 1e-6));
    assert!(
        apply_builtin_effect_chain(
            &mut stereo,
            2,
            44_100,
            &[BuiltinEffect::Preset("No Such Preset".to_string())],
        )
        .is_err()
    );
    assert_eq!(
        BuiltinEffect::from_name("Reverse"),
        Some(BuiltinEffect::Reverse)
    );
    assert!(matches!(
        BuiltinEffect::from_name("Ambient Space"),
        Some(BuiltinEffect::Preset(name)) if name == "Ambient Space"
    ));
}

// ----------------------------------------------------- Audacity chain tests

#[test]
fn audacity_chain_applies_edits_and_fx_presets() {
    let mut reverse = vec![0.1f32, 0.2, 0.3, 0.4];
    let applied = execute_chain(
        &mut reverse,
        1,
        1_000,
        r#"<chain><effect name="Reverse"/></chain>"#,
    )
    .unwrap();
    assert_eq!(applied, vec!["Reverse"]);
    assert_close(reverse[0], 0.4, 1e-6);
    assert_close(reverse[3], 0.1, 1e-6);

    let mut normalized = vec![0.25f32, -0.5, 0.125, -0.25];
    let applied = execute_chain(
        &mut normalized,
        1,
        1_000,
        r#"<chain><effect name="Normalize"><param name="Peak Level (dB)" value="-6.0"/></effect></chain>"#,
    )
    .unwrap();
    assert_eq!(applied, vec!["Normalize"]);
    let target = 10f32.powf(-6.0 / 20.0);
    let peak = normalized
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert_close(peak, target, 1e-5);
    assert_close(normalized[1], -target, 1e-5);

    let mut faded = vec![1.0f32; 8];
    let applied = execute_chain(
        &mut faded,
        1,
        1_000,
        r#"<chain><effect name="Fade In"><param name="Duration" value="4"/></effect><effect name="Reverse"/></chain>"#,
    )
    .unwrap();
    assert_eq!(applied, vec!["Fade In", "Reverse"]);
    let expected = [1.0f32, 1.0, 1.0, 1.0, 0.75, 0.5, 0.25, 0.0];
    for (index, (&actual, &want)) in faded.iter().zip(&expected).enumerate() {
        assert_close(actual, want, 1e-5);
        assert!(actual.is_finite(), "index {index}");
    }

    let mut preset = vec![0.2f32, -0.1, 0.05, -0.05, 0.0, 0.0, 0.0, 0.0];
    let original_len = preset.len();
    let applied = execute_chain(
        &mut preset,
        1,
        8_000,
        r#"<chain><effect name="Ambient Space"/></chain>"#,
    )
    .unwrap();
    assert_eq!(applied, vec!["Ambient Space"]);
    assert_eq!(preset.len(), original_len);
    assert!(preset.iter().all(|sample| sample.is_finite()));
    assert!(preset.iter().all(|sample| sample.abs() <= 1.0));
}

#[test]
fn audacity_chain_rejects_unsupported_effect_without_mutating_samples() {
    let mut samples = vec![0.1f32, 0.2, 0.3];
    let before = samples.clone();
    let err = execute_chain(
        &mut samples,
        1,
        44_100,
        r#"<chain><effect name="Reverse"/><effect name="Definitely Not An Effect"/></chain>"#,
    )
    .unwrap_err();
    assert!(err.contains("unsupported Audacity chain effect"), "{err}");
    assert_eq!(samples, before);
    assert!(execute_chain(&mut samples, 0, 44_100, "<chain/>").is_err());
}

#[test]
fn audacity_chain_supports_gain_silence_and_trim() {
    let mut samples = vec![0.5f32; 8];
    execute_chain(
        &mut samples,
        1,
        1_000,
        r#"<chain><effect name="Gain"><param name="Gain" value="-6.0206"/></effect></chain>"#,
    )
    .unwrap();
    for sample in &samples {
        assert_close(*sample, 0.25, 1e-4);
    }

    let mut silenced = vec![0.5f32; 8];
    execute_chain(
        &mut silenced,
        1,
        1_000,
        r#"<chain><effect name="Silence"><param name="Start" value="2"/><param name="End" value="4"/></effect></chain>"#,
    )
    .unwrap();
    assert_close(silenced[1], 0.5, 1e-6);
    assert_close(silenced[2], 0.0, 1e-6);
    assert_close(silenced[3], 0.0, 1e-6);
    assert_close(silenced[4], 0.5, 1e-6);

    let mut trimmed = vec![0.5f32; 8];
    execute_chain(
        &mut trimmed,
        1,
        1_000,
        r#"<chain><effect name="Trim"><param name="Start" value="1"/><param name="End" value="3"/></effect></chain>"#,
    )
    .unwrap();
    assert_close(trimmed[0], 0.0, 1e-6);
    assert_close(trimmed[1], 0.5, 1e-6);
    assert_close(trimmed[2], 0.5, 1e-6);
    assert_close(trimmed[3], 0.0, 1e-6);
}

// ---------------------------------------------------------- Nyquist tests

#[test]
fn nyquist_control_declarations_and_osc_mult_are_bounded() {
    let script = r#"
;nyquist plug-in
;name Test Tone
;control freq "Frequency" real 440 20 2000
;control amp "Amplitude" real 0.5 0.0 1.0
(mult (osc freq) amp)
"#;
    let mut controls = BTreeMap::new();
    controls.insert("freq".to_string(), 440.0);
    controls.insert("amp".to_string(), 0.25);
    let output = execute_nyquist(script, 1_000, 8_000, &controls).unwrap();
    assert_eq!(output.len(), 8_000);
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output.iter().all(|sample| sample.abs() <= 1.0));
    let peak = output
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert!(peak > 0.2 && peak <= 0.26, "unexpected peak {peak}");

    let defaults = execute_nyquist(script, 500, 8_000, &BTreeMap::new()).unwrap();
    assert_eq!(defaults.len(), 4_000);
    let default_peak = defaults
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert!(default_peak > 0.4 && default_peak <= 0.51, "{default_peak}");
}

#[test]
fn nyquist_supports_sum_prod_scale_clip_and_s_rest() {
    let script = r#"
;nyquist plug-in
(scale (sum (osc 440) (osc 880)) 0.25)
"#;
    let output = execute_nyquist(script, 100, 8_000, &BTreeMap::new()).unwrap();
    assert_eq!(output.len(), 800);
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output.iter().all(|sample| sample.abs() <= 0.51));

    let clipped =
        execute_nyquist("(clip (mult (osc 220) 4))", 100, 8_000, &BTreeMap::new()).unwrap();
    assert_eq!(clipped.len(), 800);
    assert!(clipped.iter().all(|sample| sample.abs() <= 1.0 + 1e-6));
    assert!(clipped.iter().any(|sample| sample.abs() > 0.5));

    let product = execute_nyquist("(prod (osc 220) 0.5 0.5)", 50, 8_000, &BTreeMap::new()).unwrap();
    assert_eq!(product.len(), 400);
    assert!(product.iter().all(|sample| sample.abs() <= 0.26));

    let rest = execute_nyquist("(s-rest)", 20, 1_000, &BTreeMap::new()).unwrap();
    assert_eq!(rest.len(), 20);
    assert!(rest.iter().all(|&sample| sample == 0.0));

    let short = execute_nyquist("(s-rest 0.01)", 100, 1_000, &BTreeMap::new()).unwrap();
    assert_eq!(short.len(), 10);
}

#[test]
fn nyquist_rejects_invalid_scripts_and_unbounded_durations() {
    assert!(execute_nyquist("(osc 440)", 600_001, 8_000, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("(osc 440)", 100, 0, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("(unknown 1 2)", 100, 8_000, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("(mult (osc 440) missing)", 100, 8_000, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("", 100, 8_000, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("(osc 440", 100, 8_000, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("42", 100, 8_000, &BTreeMap::new()).is_err());
    assert!(execute_nyquist("(s-rest 5.0)", 100, 8_000, &BTreeMap::new()).is_err());
    let mut controls = BTreeMap::new();
    controls.insert("bad".to_string(), f32::NAN);
    assert!(execute_nyquist("(osc 440)", 100, 8_000, &controls).is_err());
}

// ----------------------------------------------------- multitrack edit tests

fn write_tone(path: &Path, sample_rate: u32, duration_ms: u32) {
    let frames = (sample_rate as u64 * u64::from(duration_ms) / 1000) as usize;
    let samples = vec![0.5f32; frames];
    write_audio(path, &samples, 1, sample_rate, RecordFormat::Wav).unwrap();
}

#[test]
fn timeline_move_trim_split_gain_and_session_roundtrip() {
    let dir = TempDir::new("timeline");
    let wav = dir.path("tone.wav");
    write_tone(&wav, 8_000, 1_000);

    let mut session = MultitrackSession::new("Edit Session");
    session.sample_rate = 8_000;
    let mut lane = TrackLane::new("t1", "Tone");
    lane.clips.push(TrackClip {
        path: wav.display().to_string(),
        offset_ms: 100,
        start_ms: 100,
        end_ms: Some(900),
        gain_db: 0.0,
    });
    session.tracks.push(lane);

    move_clip(&mut session, 0, 0, 200).unwrap();
    trim_clip(&mut session, 0, 0, 100, Some(900)).unwrap();
    set_clip_gain(&mut session, 0, 0, -3.0).unwrap();
    split_clip(&mut session, 0, 0, 600).unwrap();

    assert_eq!(session.tracks[0].clips.len(), 2);
    let left = &session.tracks[0].clips[0];
    assert_eq!(left.offset_ms, 200);
    assert_eq!(left.start_ms, 100);
    assert_eq!(left.end_ms, Some(500));
    assert_eq!(left.gain_db, -3.0);
    let right = &session.tracks[0].clips[1];
    assert_eq!(right.offset_ms, 600);
    assert_eq!(right.start_ms, 500);
    assert_eq!(right.end_ms, Some(900));
    assert_eq!(right.gain_db, -3.0);
    assert_eq!(session.duration_ms(), 1_000);

    // Save/load roundtrip keeps the split arrangement.
    let session_path = dir.path("edit.sgsession");
    session.save_path(&session_path).unwrap();
    let loaded = MultitrackSession::load_path(&session_path).unwrap();
    assert_eq!(loaded, session);

    // Batch edits on a fresh copy.
    let mut batch = MultitrackSession::new("Batch");
    batch.sample_rate = 8_000;
    let mut lane = TrackLane::new("t1", "Tone");
    lane.clips.push(TrackClip {
        path: wav.display().to_string(),
        offset_ms: 0,
        start_ms: 0,
        end_ms: Some(800),
        gain_db: 0.0,
    });
    batch.tracks.push(lane);
    let edits = vec![
        TimelineEdit::MoveClip {
            track: 0,
            clip: 0,
            offset_ms: 100,
        },
        TimelineEdit::TrimClip {
            track: 0,
            clip: 0,
            start_ms: 50,
            end_ms: Some(750),
        },
        TimelineEdit::SetClipGain {
            track: 0,
            clip: 0,
            gain_db: -1.5,
        },
        TimelineEdit::SplitClip {
            track: 0,
            clip: 0,
            at_ms: 450,
        },
        TimelineEdit::SetFade {
            track: 0,
            clip: 0,
            fade_in_ms: 20,
            fade_out_ms: 0,
        },
        TimelineEdit::SetFade {
            track: 0,
            clip: 1,
            fade_in_ms: 0,
            fade_out_ms: 30,
        },
    ];
    let fades = apply_timeline_edits_with_fades(&mut batch, &edits).unwrap();
    assert_eq!(batch.tracks[0].clips.len(), 2);
    assert_eq!(
        fades,
        vec![
            ClipFade {
                track: 0,
                clip: 0,
                fade_in_ms: 20,
                fade_out_ms: 0,
            },
            ClipFade {
                track: 0,
                clip: 1,
                fade_in_ms: 0,
                fade_out_ms: 30,
            },
        ]
    );
    assert_eq!(batch.tracks[0].clips[0].offset_ms, 100);
    assert_eq!(batch.tracks[0].clips[0].end_ms, Some(400));
    assert_eq!(batch.tracks[0].clips[1].offset_ms, 450);
    assert_eq!(batch.tracks[0].clips[1].start_ms, 400);
    assert_eq!(batch.tracks[0].clips[1].end_ms, Some(750));
}

#[test]
fn timeline_ops_report_clean_errors() {
    let dir = TempDir::new("timeline-errors");
    let wav = dir.path("tone.wav");
    write_tone(&wav, 8_000, 500);

    let mut session = MultitrackSession::new("Errors");
    session.sample_rate = 8_000;
    let mut lane = TrackLane::new("t1", "Tone");
    lane.clips.push(TrackClip {
        path: wav.display().to_string(),
        offset_ms: 100,
        start_ms: 0,
        end_ms: Some(500),
        gain_db: 0.0,
    });
    session.tracks.push(lane);

    assert!(move_clip(&mut session, 1, 0, 0).is_err());
    assert!(move_clip(&mut session, 0, 3, 0).is_err());
    assert!(trim_clip(&mut session, 0, 0, 200, Some(100)).is_err());
    assert!(set_clip_gain(&mut session, 0, 0, f32::INFINITY).is_err());
    assert!(split_clip(&mut session, 0, 0, 50).is_err());
    assert!(split_clip(&mut session, 0, 0, 600).is_err());
    assert!(
        apply_timeline_edits(
            &mut session,
            &[TimelineEdit::MoveClip {
                track: 0,
                clip: 99,
                offset_ms: 0,
            }]
        )
        .is_err()
    );
    assert_eq!(session.tracks[0].clips.len(), 1);
}

#[test]
fn render_mixdown_with_fades_and_edits_applies_envelopes() {
    let dir = TempDir::new("mixdown");
    let wav = dir.path("tone.wav");
    write_tone(&wav, 8_000, 1_000);

    let mut session = MultitrackSession::new("Fade Mix");
    session.sample_rate = 8_000;
    let mut lane = TrackLane::new("t1", "Tone");
    lane.clips.push(TrackClip {
        path: wav.display().to_string(),
        offset_ms: 0,
        start_ms: 0,
        end_ms: Some(800),
        gain_db: 0.0,
    });
    session.tracks.push(lane);

    let edits = vec![TimelineEdit::SetFade {
        track: 0,
        clip: 0,
        fade_in_ms: 100,
        fade_out_ms: 100,
    }];
    let out = dir.path("faded.wav");
    let report = render_mixdown_with_edits(&session, &edits, &out).unwrap();
    assert_eq!(report.frames, 6_400);
    assert_eq!(report.channels, 2);
    assert_eq!(report.sample_rate, 8_000);
    assert_eq!(report.duration_ms, 800);
    assert_eq!(report.clips_rendered, 1);
    assert!(report.peak > 0.3 && report.peak <= 1.0);
    assert_eq!(report.bytes, fs::metadata(&out).unwrap().len());

    let (samples, channels, rate) = decode_samples(&out, usize::MAX).unwrap();
    assert_eq!(channels, 2);
    assert_eq!(rate, 8_000);
    assert_eq!(samples.len(), 6_400 * 2);
    assert!(samples.iter().all(|sample| sample.is_finite()));
    let first = samples[0].abs();
    let middle = samples[3_200 * 2].abs();
    let last = samples[(6_399) * 2].abs();
    assert!(first < 0.02, "first sample should be faded in, got {first}");
    assert!(
        middle > 0.3,
        "middle should be near full level, got {middle}"
    );
    assert!(last < 0.02, "last sample should be faded out, got {last}");

    let out2 = dir.path("faded-direct.wav");
    let direct_report = render_mixdown_with_fades(
        &session,
        &[ClipFade {
            track: 0,
            clip: 0,
            fade_in_ms: 100,
            fade_out_ms: 100,
        }],
        &out2,
    )
    .unwrap();
    assert_eq!(direct_report.frames, 6_400);
    assert!(
        render_mixdown_with_fades(
            &session,
            &[ClipFade {
                track: 0,
                clip: 9,
                fade_in_ms: 10,
                fade_out_ms: 10,
            }],
            &out2,
        )
        .is_err()
    );
}
