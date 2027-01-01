use soundgiraffe::compat::{
    AudacityChain, CompatKind, LadspaDescriptor, LadspaInstance, LadspaPlugin,
    LadspaPortDescriptor, NyquistHeader, detect_compat, map_effect_to_preset, probe_winamp_dsp,
    probe_windows_com_script, probe_xmms_effect,
};
use soundgiraffe::fx::FxConfig;
use std::path::{Path, PathBuf};

#[cfg(unix)]
fn gain_library() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/libgain_ladspa.so")
}

fn scratch_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soundgiraffe-compat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn write_scratch(name: &str, content: &str) -> PathBuf {
    let path = scratch_path(name);
    std::fs::write(&path, content).unwrap();
    path
}

#[test]
fn detects_compat_by_extension_and_content() {
    let dll = write_scratch("probe.dll", "");
    let so = write_scratch("probe.so", "");
    let ny = write_scratch("probe.ny", "");
    let xml = write_scratch("probe.xml", "");
    let vbs = write_scratch("probe.vbs", "");
    let unknown = write_scratch("probe.txt", "plain text");

    assert_eq!(detect_compat(&dll), CompatKind::WinampDsp);
    assert_eq!(detect_compat(&so), CompatKind::Ladspa);
    assert_eq!(detect_compat(&ny), CompatKind::Nyquist);
    assert_eq!(detect_compat(&xml), CompatKind::AudacityChain);
    assert_eq!(detect_compat(&vbs), CompatKind::WindowsComScript);
    assert_eq!(detect_compat(&unknown), CompatKind::Unknown);
    assert_eq!(CompatKind::Ladspa.as_str(), "ladspa");

    let xmms = write_scratch("xmms.so", "symbol table: get_iplugin_info\0");
    assert_eq!(detect_compat(&xmms), CompatKind::XmmsEffect);
    let winamp = write_scratch("dsp.dll", "winampDSPGetHeader2\0");
    assert_eq!(detect_compat(&winamp), CompatKind::WinampDsp);
    let ladspa = write_scratch("gain.dll", "ladspa_descriptor\0");
    assert_eq!(detect_compat(&ladspa), CompatKind::Ladspa);
    let nyquist = write_scratch("plugin.txt", ";nyquist plug-in\n;type process\n");
    assert_eq!(detect_compat(&nyquist), CompatKind::Nyquist);
    let script = write_scratch("script.txt", "Sub OnSongChange(ByVal song)\nEnd Sub\n");
    assert_eq!(detect_compat(&script), CompatKind::WindowsComScript);
    let chain = write_scratch("chain.dat", "<chain><effect name=\"Reverb\"/></chain>");
    assert_eq!(detect_compat(&chain), CompatKind::AudacityChain);

    #[cfg(unix)]
    assert_eq!(detect_compat(&gain_library()), CompatKind::Ladspa);
}

#[test]
fn parses_audacity_chain_effects() {
    let chain = AudacityChain::parse(
        r#"<chain name="mastering">
            <effect name="Compressor"/>
            <effect name="Echo &amp; Delay">ignored body</effect>
            <effect>
                Reverb
            </effect>
            <effects><effect name='Warm Master'/></effects>
            <effect/>
        </chain>"#,
    );
    assert_eq!(
        chain.effects,
        vec!["Compressor", "Echo & Delay", "Reverb", "Warm Master"]
    );
    assert_eq!(
        AudacityChain::parse("<chain></chain>").effects,
        Vec::<String>::new()
    );
}

#[test]
fn parses_nyquist_headers() {
    let text = ";nyquist plug-in\n\
                ;version 4\n\
                ;type process\n\
                ;name \"Gentle Reverb\"\n\
                ;control decay \"Decay time\" float \"seconds\" 2 0 10\n\
                ;control mix \"Wet mix\" float \"\" 0.5 0 1\n";
    assert!(NyquistHeader::is_valid_header(text));
    let header = NyquistHeader::parse(text);
    assert_eq!(header.name, "Gentle Reverb");
    assert_eq!(header.ty, "process");
    assert_eq!(header.controls.len(), 2);
    assert!(header.controls[0].starts_with("decay \"Decay time\""));
    assert!(header.controls[1].contains("0.5 0 1"));

    let generator = ";nyquist plug-in\n;type generate\n;name \"Tone\"\n";
    let header = NyquistHeader::parse(generator);
    assert_eq!(header.name, "Tone");
    assert_eq!(header.ty, "generate");
    assert!(header.controls.is_empty());
}

#[test]
fn maps_effects_to_builtin_presets() {
    assert_eq!(
        map_effect_to_preset("Compressor"),
        Some("Broadcast Loudness")
    );
    assert_eq!(
        map_effect_to_preset("Hard Limiter"),
        Some("Broadcast Loudness")
    );
    assert_eq!(map_effect_to_preset("Reverb"), Some("Ambient Space"));
    assert_eq!(map_effect_to_preset("Echo & Delay"), Some("Ambient Space"));
    assert_eq!(map_effect_to_preset("Gain"), Some("Warm Master"));
    assert_eq!(map_effect_to_preset("sg_gain"), Some("Warm Master"));
    assert_eq!(
        map_effect_to_preset("Noise Reduction"),
        Some("Vocal Polish")
    );
    assert_eq!(map_effect_to_preset("Dry"), Some("Dry"));
    assert_eq!(map_effect_to_preset("Vocal Polish"), Some("Vocal Polish"));
    assert_eq!(map_effect_to_preset("unknown-fx-xyz"), None);
    assert_eq!(map_effect_to_preset(""), None);

    for name in [
        "Compressor",
        "Reverb",
        "Gain",
        "Noise Reduction",
        "Dry",
        "Vocal Polish",
    ] {
        let preset = map_effect_to_preset(name).unwrap();
        assert!(FxConfig::PRESET_NAMES.contains(&preset));
        assert!(FxConfig::preset(preset).is_some());
    }
}

#[cfg(unix)]
#[test]
fn lists_and_runs_ladspa_gain_plugin() {
    fn assert_send<T: Send>() {}
    assert_send::<LadspaInstance>();

    let path = gain_library();
    let infos = LadspaPlugin::list(&path).expect("libgain_ladspa.so descriptors");
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].index, 0);
    assert_eq!(infos[0].unique_id, 9999);
    assert_eq!(infos[0].label, "sg_gain");
    assert_eq!(infos[0].name, "SoundGiraffe Mono Gain");
    assert_eq!(infos[0].ports.len(), 3);
    assert_eq!(infos[0].ports[0].name, "Input");
    assert_eq!(infos[0].ports[1].name, "Output");
    assert_eq!(infos[0].ports[2].name, "Gain");
    assert_eq!(infos[0].ports[2].default_value, 1.0);

    let plugin = LadspaPlugin::load(&path).unwrap();
    assert_eq!(plugin.info(0).unwrap(), infos[0]);
    assert!(plugin.info(1).is_err());
    assert!(plugin.instantiate(1, 44_100).is_err());

    let mut instance = plugin.instantiate(0, 44_100).unwrap();
    assert_eq!(instance.input_port(), Some(0));
    assert_eq!(instance.output_port(), 1);
    assert_eq!(instance.control_ports(), &[2]);
    assert_eq!(instance.control(2), Some(1.0));
    assert!(instance.set_control(1, 0.5).is_err());
    instance.set_control(2, 0.5).unwrap();
    assert_eq!(instance.control(2), Some(0.5));
    instance.set_control(0, 0.5).unwrap();
    assert_eq!(instance.control(2), Some(0.5));

    let input = [0.25_f32, -0.5, 1.0, 0.0, -1.0];
    let mut output = [0.0_f32; 5];
    instance.process(&input, &mut output);
    for (i, (&got, &src)) in output.iter().zip(&input).enumerate() {
        assert!((got - src * 0.5).abs() < 1e-6, "sample {i}: {got}");
    }

    instance.set_control_index(0, 0.25).unwrap();
    let mut output = [0.0_f32; 5];
    instance.process(&input, &mut output);
    for (i, (&got, &src)) in output.iter().zip(&input).enumerate() {
        assert!((got - src * 0.25).abs() < 1e-6, "sample {i}: {got}");
    }
    assert!(instance.set_control_index(1, 0.5).is_err());

    // More frames than the internal scratch buffer, exercising chunked run().
    let long_input: Vec<f32> = (0..9000).map(|i| (i % 7) as f32 * 0.1 - 0.3).collect();
    let expected: Vec<f32> = long_input.iter().map(|s| s * 0.25).collect();
    let mut long_output = vec![0.0_f32; long_input.len()];
    let long_output = std::thread::spawn(move || {
        instance.process(&long_input, &mut long_output);
        long_output
    })
    .join()
    .unwrap();
    for (i, (&got, &want)) in long_output.iter().zip(&expected).enumerate() {
        assert!((got - want).abs() < 1e-5, "sample {i}: {got} != {want}");
    }

    let input = [0.8_f32, -0.4];
    let mut output = [0.0_f32; 2];
    let mut instance = plugin.instantiate(0, 44_100).unwrap();
    instance.set_control(2, 0.5).unwrap();
    instance.process(&input, &mut output);
    assert!((output[0] - 0.4).abs() < 1e-6);
    assert!((output[1] + 0.2).abs() < 1e-6);
}

#[test]
fn platform_gated_loader_messages() {
    #[cfg(not(windows))]
    {
        let err = probe_winamp_dsp(Path::new("missing.dll")).unwrap_err();
        assert!(err.contains("Windows"), "{err}");
        assert!(err.contains("Wine"), "{err}");
    }
    #[cfg(windows)]
    {
        let err = probe_winamp_dsp(Path::new("missing.dll")).unwrap_err();
        assert!(err.contains("missing.dll"), "{err}");
    }

    #[cfg(not(target_os = "linux"))]
    {
        let err = probe_xmms_effect(Path::new("effect.so")).unwrap_err();
        assert!(err.contains("Linux"), "{err}");
    }
    #[cfg(target_os = "linux")]
    {
        let err = probe_xmms_effect(&gain_library()).unwrap_err();
        assert!(err.contains("get_iplugin_info"), "{err}");
        assert!(err.contains("xmms_plugin_info"), "{err}");
    }

    let err = probe_windows_com_script(Path::new("script.vbs")).unwrap_err();
    assert!(err.contains("COM"), "{err}");
    assert!(err.contains("Wine"), "{err}");
}

#[test]
fn abi_struct_sizes_are_sane() {
    use std::mem::size_of;
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(size_of::<LadspaPortDescriptor>(), 40);
        assert_eq!(size_of::<LadspaDescriptor>(), 104);
    }
    #[cfg(target_pointer_width = "32")]
    {
        assert!(size_of::<LadspaPortDescriptor>() >= 28);
        assert!(size_of::<LadspaDescriptor>() >= 48);
    }
}
