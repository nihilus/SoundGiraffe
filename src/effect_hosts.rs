//! Cross-platform native effect discovery and host framework.
//!
//! [`scan_paths`] walks plugin paths and recognises CLAP files (`.clap`), VST3
//! bundles/directories (`.vst3`), Audio Unit bundles (`.component`, `.au`) and
//! shared libraries (`.so`, `.dylib`, `.dll`). LADSPA descriptors exported
//! through `ladspa_descriptor` are read in full (name, vendor, controls); other
//! formats probe their optional metadata symbols (`clap_entry`,
//! `GetPluginFactory`/`VstPlugInterface`, `AudioComponentGetDescription`) and
//! report metadata from the file path.
//!
//! [`NativeEffect`] hosts LADSPA-style descriptors through
//! [`crate::compat::LadspaPlugin`]. CLAP, VST3 and Audio Unit descriptors load
//! as descriptors only and return an `unsupported_runtime` error because no
//! binary-compatible host ABI is implemented for them. [`EffectRack`] chains
//! loaded LADSPA-style effects, and [`apply_builtin_effect_chain`] applies
//! offline built-in effect names through [`crate::fx`] presets and
//! [`crate::audio_edit`] edits.

use crate::audio_edit::{EditOp, apply_edit};
use crate::compat::{
    LADSPA_PORT_CONTROL, LADSPA_PORT_INPUT, LadspaInstance, LadspaPlugin, map_effect_to_preset,
};
use crate::fx::{FxChain, FxConfig};
use libloading::Library;
use rodio::{ChannelCount, SampleRate, buffer::SamplesBuffer};
use std::collections::HashSet;
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SCAN_ENTRIES: usize = 10_000;
const MAX_SCAN_DEPTH: usize = 4;
const MAX_BUNDLE_DEPTH: usize = 4;
const MAX_LADSPA_DESCRIPTORS: usize = 256;
const MAX_CHANNELS: u16 = 64;

/// Native effect plug-in format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Clap,
    Vst3,
    AudioUnit,
    Ladspa,
}

impl EffectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clap => "clap",
            Self::Vst3 => "vst3",
            Self::AudioUnit => "audio-unit",
            Self::Ladspa => "ladspa",
        }
    }

    pub fn is_hostable(self) -> bool {
        matches!(self, Self::Ladspa)
    }
}

/// One exposed parameter/control of an effect descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamInfo {
    /// Port index inside the underlying plug-in descriptor.
    pub port: usize,
    pub name: String,
    pub default_value: f32,
    pub min_value: f32,
    pub max_value: f32,
}

/// Metadata describing one discovered native effect.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectDescriptor {
    pub kind: EffectKind,
    pub name: String,
    pub vendor: String,
    pub path: PathBuf,
    pub unique_id: String,
    pub params: Vec<ParamInfo>,
}

/// Scans `paths` for native effect plug-ins.
///
/// Directories without a plugin extension are searched recursively (bounded
/// depth and entry count). Missing paths are ignored. Results are sorted by
/// kind, path and unique id so callers get deterministic ordering.
pub fn scan_paths(paths: &[PathBuf]) -> Vec<EffectDescriptor> {
    let mut output = Vec::new();
    let mut budget = MAX_SCAN_ENTRIES;
    let mut visited = HashSet::new();
    for path in paths {
        scan_entry(path, 0, &mut budget, &mut visited, &mut output);
    }
    output.sort_by(|a, b| {
        (a.kind.as_str(), &a.path, &a.unique_id).cmp(&(b.kind.as_str(), &b.path, &b.unique_id))
    });
    output
}

fn scan_entry(
    path: &Path,
    depth: usize,
    budget: &mut usize,
    visited: &mut HashSet<PathBuf>,
    output: &mut Vec<EffectDescriptor>,
) {
    if *budget == 0 || !path.exists() {
        return;
    }
    *budget -= 1;
    let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(key) {
        return;
    }
    let lower_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    if let Some(ext) = lower_ext.as_deref() {
        match ext {
            "clap" if path.is_file() => {
                output.push(descriptor_for_plugin(path, EffectKind::Clap));
                return;
            }
            "vst3" => {
                output.push(descriptor_for_plugin(path, EffectKind::Vst3));
                return;
            }
            "component" | "au" if path.is_dir() || path.is_file() => {
                output.push(descriptor_for_plugin(path, EffectKind::AudioUnit));
                return;
            }
            "so" | "dylib" | "dll" if path.is_file() => {
                scan_shared_library(path, output);
                return;
            }
            _ => {}
        }
    }
    if path.is_dir() {
        if depth >= MAX_SCAN_DEPTH {
            return;
        }
        let Ok(read_dir) = fs::read_dir(path) else {
            return;
        };
        let mut children: Vec<PathBuf> = read_dir
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .collect();
        children.sort();
        for child in children {
            if *budget == 0 {
                break;
            }
            scan_entry(&child, depth + 1, budget, visited, output);
        }
    }
}

fn scan_shared_library(path: &Path, output: &mut Vec<EffectDescriptor>) {
    if let Ok(infos) = LadspaPlugin::list(path)
        && !infos.is_empty()
    {
        for info in infos {
            let params = info
                .ports
                .iter()
                .filter(|port| {
                    port.port_type & LADSPA_PORT_CONTROL != 0
                        && port.direction & LADSPA_PORT_INPUT != 0
                })
                .map(|port| {
                    let default_value = if port.lower_bound < port.upper_bound {
                        port.default_value.clamp(port.lower_bound, port.upper_bound)
                    } else {
                        port.default_value
                    };
                    ParamInfo {
                        port: port.index,
                        name: port.name.clone(),
                        default_value,
                        min_value: port.lower_bound,
                        max_value: port.upper_bound,
                    }
                })
                .collect();
            let name = if info.name.trim().is_empty() {
                info.label
            } else {
                info.name
            };
            output.push(EffectDescriptor {
                kind: EffectKind::Ladspa,
                name,
                vendor: info.maker,
                path: path.to_path_buf(),
                unique_id: info.unique_id.to_string(),
                params,
            });
        }
        return;
    }
    let symbols = probe_effect_symbols(path);
    let kind = if symbols.iter().any(|symbol| symbol == "clap_entry") {
        Some(EffectKind::Clap)
    } else if symbols
        .iter()
        .any(|symbol| symbol == "GetPluginFactory" || symbol == "VstPlugInterface")
    {
        Some(EffectKind::Vst3)
    } else if symbols
        .iter()
        .any(|symbol| symbol == "AudioComponentGetDescription")
    {
        Some(EffectKind::AudioUnit)
    } else {
        None
    };
    if let Some(kind) = kind {
        output.push(descriptor_from_name(path, kind));
    }
}

fn descriptor_for_plugin(path: &Path, kind: EffectKind) -> EffectDescriptor {
    if let Some(binary) = bundle_binary(path) {
        let _symbols = probe_effect_symbols(&binary);
    }
    descriptor_from_name(path, kind)
}

fn descriptor_from_name(path: &Path, kind: EffectKind) -> EffectDescriptor {
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Unnamed Effect")
        .to_string();
    EffectDescriptor {
        kind,
        unique_id: format!("{}:{name}", kind.as_str()),
        name,
        vendor: "Unknown".to_string(),
        path: path.to_path_buf(),
        params: Vec::new(),
    }
}

fn bundle_binary(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if !path.is_dir() {
        return None;
    }
    let mut candidates = Vec::new();
    collect_bundle_files(path, 0, &mut candidates);
    candidates.sort();
    candidates.into_iter().next()
}

fn collect_bundle_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_BUNDLE_DEPTH || out.len() >= 256 {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read_dir
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            collect_bundle_files(&entry, depth + 1, out);
            continue;
        }
        let ext = entry
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        let in_macos = entry
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "MacOS");
        let relevant = matches!(
            ext.as_deref(),
            Some("so" | "dylib" | "dll" | "clap" | "vst3")
        ) || in_macos;
        if relevant {
            out.push(entry);
        }
    }
}

/// Probes optional metadata symbols in a plug-in file or bundle binary using
/// `libloading`. Returns the names of the markers that were found. Never calls
/// plug-in entry points; only symbol lookup is performed.
pub fn probe_effect_symbols(path: &Path) -> Vec<String> {
    let Some(binary) = bundle_binary(path) else {
        return Vec::new();
    };
    let Ok(library) = (unsafe { Library::new(&binary) }) else {
        return Vec::new();
    };
    const MARKERS: &[&str] = &[
        "clap_entry",
        "GetPluginFactory",
        "VstPlugInterface",
        "AudioComponentGetDescription",
        "ladspa_descriptor",
    ];
    let mut found = Vec::new();
    for marker in MARKERS {
        let mut symbol = marker.as_bytes().to_vec();
        symbol.push(0);
        let present = unsafe { library.get::<*const c_void>(symbol.as_slice()) }.is_ok();
        if present {
            found.push((*marker).to_string());
        }
    }
    found
}

fn unsupported_runtime_error(descriptor: &EffectDescriptor) -> String {
    format!(
        "unsupported_runtime: {} effect '{}' ({}) has no native host runtime on this platform",
        descriptor.kind.as_str(),
        descriptor.name,
        descriptor.path.display()
    )
}

/// A loaded native effect instance.
///
/// Only LADSPA-style descriptors are hostable; loading a CLAP, VST3 or Audio
/// Unit descriptor returns an `unsupported_runtime` error without touching the
/// file.
pub struct NativeEffect {
    descriptor: EffectDescriptor,
    instance: Option<LadspaInstance>,
}

impl NativeEffect {
    /// Loads `descriptor` at `sample_rate`.
    pub fn load(descriptor: &EffectDescriptor, sample_rate: u32) -> Result<Self, String> {
        if sample_rate == 0 {
            return Err("sample_rate must be greater than zero".to_string());
        }
        match descriptor.kind {
            EffectKind::Ladspa => {
                let plugin = LadspaPlugin::load(&descriptor.path)?;
                let mut infos = Vec::new();
                for index in 0..MAX_LADSPA_DESCRIPTORS {
                    match plugin.info(index) {
                        Ok(info) => infos.push(info),
                        Err(_) => break,
                    }
                }
                if infos.is_empty() {
                    return Err(format!(
                        "{}: no LADSPA descriptors found",
                        descriptor.path.display()
                    ));
                }
                let index = if !descriptor.unique_id.is_empty() {
                    infos
                        .iter()
                        .find(|info| info.unique_id.to_string() == descriptor.unique_id)
                        .map(|info| info.index)
                } else {
                    None
                }
                .or_else(|| {
                    infos
                        .iter()
                        .find(|info| info.name == descriptor.name || info.label == descriptor.name)
                        .map(|info| info.index)
                })
                .unwrap_or(0);
                let instance = plugin
                    .instantiate(index, sample_rate)
                    .map_err(|e| format!("{}: {e}", descriptor.path.display()))?;
                Ok(Self {
                    descriptor: descriptor.clone(),
                    instance: Some(instance),
                })
            }
            kind => {
                let _ = kind;
                Err(unsupported_runtime_error(descriptor))
            }
        }
    }

    pub fn descriptor(&self) -> &EffectDescriptor {
        &self.descriptor
    }

    pub fn kind(&self) -> EffectKind {
        self.descriptor.kind
    }

    /// Sets an input control port by descriptor port index or control ordinal.
    pub fn set_control(&mut self, port: usize, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("effect control value must be finite".to_string());
        }
        let instance = self
            .instance
            .as_mut()
            .ok_or_else(|| unsupported_runtime_error(&self.descriptor))?;
        instance.set_control(port, value)
    }

    /// Sets an input control port by its control ordinal.
    pub fn set_control_index(&mut self, index: usize, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("effect control value must be finite".to_string());
        }
        let instance = self
            .instance
            .as_mut()
            .ok_or_else(|| unsupported_runtime_error(&self.descriptor))?;
        instance.set_control_index(index, value)
    }

    /// Processes mono `input` into `output`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        if input.len() != output.len() {
            return Err(format!(
                "LADSPA input length {} does not match output length {}",
                input.len(),
                output.len()
            ));
        }
        let instance = self
            .instance
            .as_mut()
            .ok_or_else(|| unsupported_runtime_error(&self.descriptor))?;
        instance.process(input, output);
        Ok(())
    }

    /// Processes mono `samples` in place.
    pub fn process_in_place(&mut self, samples: &mut [f32]) -> Result<(), String> {
        let instance = self
            .instance
            .as_mut()
            .ok_or_else(|| unsupported_runtime_error(&self.descriptor))?;
        let mut output = vec![0.0f32; samples.len()];
        instance.process(samples, &mut output);
        samples.copy_from_slice(&output);
        Ok(())
    }
}

/// A chain of loaded native effects applied in order.
#[derive(Default)]
pub struct EffectRack {
    effects: Vec<NativeEffect>,
}

impl EffectRack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads every descriptor and appends it to the rack.
    pub fn with_descriptors(
        descriptors: &[EffectDescriptor],
        sample_rate: u32,
    ) -> Result<Self, String> {
        let mut rack = Self::new();
        for descriptor in descriptors {
            rack.add_descriptor(descriptor, sample_rate)?;
        }
        Ok(rack)
    }

    /// Loads one descriptor and appends it to the rack.
    pub fn add_descriptor(
        &mut self,
        descriptor: &EffectDescriptor,
        sample_rate: u32,
    ) -> Result<(), String> {
        let effect = NativeEffect::load(descriptor, sample_rate)?;
        self.effects.push(effect);
        Ok(())
    }

    pub fn push(&mut self, effect: NativeEffect) {
        self.effects.push(effect);
    }

    pub fn len(&self) -> usize {
        self.effects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn effects(&self) -> &[NativeEffect] {
        &self.effects
    }

    pub fn effects_mut(&mut self) -> &mut [NativeEffect] {
        &mut self.effects
    }

    pub fn descriptors(&self) -> Vec<&EffectDescriptor> {
        self.effects.iter().map(NativeEffect::descriptor).collect()
    }

    pub fn set_control(&mut self, effect: usize, port: usize, value: f32) -> Result<(), String> {
        let target = self
            .effects
            .get_mut(effect)
            .ok_or_else(|| format!("effect index {effect} out of range"))?;
        target.set_control(port, value)
    }

    /// Processes interleaved `samples` (`channels` channels) through every
    /// effect in order. LADSPA-style effects are mono, so each channel plane
    /// is processed sequentially through the effect instance.
    pub fn process(&mut self, samples: &mut [f32], channels: u16) -> Result<(), String> {
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(format!(
                "effect rack channels must be in 1..={MAX_CHANNELS}, got {channels}"
            ));
        }
        let channels = channels as usize;
        if samples.len() % channels != 0 {
            return Err(format!(
                "sample count {} is not a multiple of {channels} channels",
                samples.len()
            ));
        }
        let frames = samples.len() / channels;
        for effect in &mut self.effects {
            if channels == 1 {
                effect.process_in_place(samples)?;
                continue;
            }
            let mut plane = vec![0.0f32; frames];
            let mut processed = vec![0.0f32; frames];
            for channel in 0..channels {
                for frame in 0..frames {
                    plane[frame] = samples[frame * channels + channel];
                }
                effect.process(&plane, &mut processed)?;
                for frame in 0..frames {
                    samples[frame * channels + channel] = processed[frame];
                }
            }
        }
        Ok(())
    }
}

/// Applies [`FxConfig`] processing to interleaved `samples` through
/// [`crate::fx::FxChain`].
pub fn process_fx_config(
    samples: &mut [f32],
    channels: u16,
    sample_rate: u32,
    config: &FxConfig,
) -> Result<(), String> {
    if channels == 0 || channels > MAX_CHANNELS {
        return Err(format!(
            "audio channels must be in 1..={MAX_CHANNELS}, got {channels}"
        ));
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
    if samples.is_empty() {
        return Ok(());
    }
    let channel_count =
        ChannelCount::new(channels).ok_or_else(|| format!("invalid channel count {channels}"))?;
    let sample_rate_value =
        SampleRate::new(sample_rate).ok_or_else(|| format!("invalid sample rate {sample_rate}"))?;
    let buffer = SamplesBuffer::new(channel_count, sample_rate_value, samples.to_vec());
    let chain = FxChain::new(buffer, config);
    let processed: Vec<f32> = chain.collect();
    if processed.len() != samples.len() {
        return Err(format!(
            "FX chain changed sample count from {} to {}",
            samples.len(),
            processed.len()
        ));
    }
    samples.copy_from_slice(&processed);
    Ok(())
}

/// Built-in offline effect description used by [`apply_builtin_effect_chain`].
#[derive(Clone, Debug, PartialEq)]
pub enum BuiltinEffect {
    /// Named preset from [`FxConfig::PRESET_NAMES`].
    Preset(String),
    Gain {
        db: f32,
    },
    Normalize {
        target_dbfs: f32,
    },
    FadeIn {
        ms: u32,
    },
    FadeOut {
        ms: u32,
    },
    Reverse,
    Trim {
        start_ms: u64,
        end_ms: u64,
    },
    Silence {
        start_ms: u64,
        end_ms: u64,
    },
}

impl BuiltinEffect {
    /// Maps a built-in effect or FX preset name to a concrete effect.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        match lower.as_str() {
            "gain" | "amplify" => Some(Self::Gain { db: 0.0 }),
            "normalize" | "normalise" => Some(Self::Normalize { target_dbfs: -1.0 }),
            "fade in" | "fadein" | "fade-in" => Some(Self::FadeIn { ms: 1_000 }),
            "fade out" | "fadeout" | "fade-out" => Some(Self::FadeOut { ms: 1_000 }),
            "reverse" => Some(Self::Reverse),
            _ => map_effect_to_preset(name).map(|preset| Self::Preset(preset.to_string())),
        }
    }
}

/// Applies a chain of built-in effects to interleaved `samples` in order.
pub fn apply_builtin_effect_chain(
    samples: &mut [f32],
    channels: u16,
    sample_rate: u32,
    chain: &[BuiltinEffect],
) -> Result<(), String> {
    if channels == 0 || channels > MAX_CHANNELS {
        return Err(format!(
            "audio channels must be in 1..={MAX_CHANNELS}, got {channels}"
        ));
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
    for effect in chain {
        match effect {
            BuiltinEffect::Preset(name) => {
                let config = FxConfig::preset(name)
                    .ok_or_else(|| format!("unknown built-in FX preset '{name}'"))?;
                process_fx_config(samples, channels, sample_rate, &config)?;
            }
            other => {
                let op = match other {
                    BuiltinEffect::Gain { db } => EditOp::Gain { db: *db },
                    BuiltinEffect::Normalize { target_dbfs } => EditOp::Normalize {
                        target_dbfs: *target_dbfs,
                    },
                    BuiltinEffect::FadeIn { ms } => EditOp::FadeIn { ms: *ms },
                    BuiltinEffect::FadeOut { ms } => EditOp::FadeOut { ms: *ms },
                    BuiltinEffect::Reverse => EditOp::Reverse,
                    BuiltinEffect::Trim { start_ms, end_ms } => EditOp::Trim {
                        start_ms: *start_ms,
                        end_ms: *end_ms,
                    },
                    BuiltinEffect::Silence { start_ms, end_ms } => EditOp::Silence {
                        start_ms: *start_ms,
                        end_ms: *end_ms,
                    },
                    BuiltinEffect::Preset(_) => unreachable!("preset handled above"),
                };
                apply_edit(samples, channels, sample_rate, &op)?;
            }
        }
    }
    Ok(())
}
