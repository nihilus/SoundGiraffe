//! Compatibility shims for external audio plugin ecosystems.
//!
//! Only the formats implemented here are actually hosted:
//!
//! - **LADSPA-style C ABI** (`ladspa_descriptor`, f32 samples): loaded through
//!   `libloading` on every platform, with a fixed-width C struct layout
//!   documented below. This is a simplified LADSPA ABI — upstream `ladspa.h`
//!   splits port metadata into packed bitfield arrays and passes the descriptor
//!   to `instantiate`, so third-party upstream `.so` files are not binary
//!   compatible. See `examples/plugins/gain_ladspa.c` for the matching C ABI.
//! - **Audacity chain XML** and **Nyquist plug-in headers**: metadata parsing
//!   only, mapped onto the built-in [`crate::fx::FxConfig`] presets.
//! - **Winamp DSP / XMMS effect**: entry-point probing and structured metadata,
//!   never a full DSP host. Winamp DSP requires Windows (or Wine/Windows shim)
//!   and XMMS 1.x effects require Linux.
//! - **Windows COM/VBScript**: detected by extension/content, but execution
//!   requires a Windows COM automation host (Wine/Windows).

use libloading::{Library, Symbol};
#[cfg(windows)]
use std::ffi::c_int;
use std::ffi::{CStr, c_char, c_void};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Port type bit flags (matching the LADSPA port-type/direction convention).
pub const LADSPA_PORT_INPUT: u32 = 1;
pub const LADSPA_PORT_OUTPUT: u32 = 2;
pub const LADSPA_PORT_CONTROL: u32 = 4;
pub const LADSPA_PORT_AUDIO: u32 = 8;

const DESCRIPTOR_SCAN_LIMIT: usize = 256;
const MAX_LADSPA_PORTS: usize = 1024;
/// Fixed-size connected buffers avoid re-connecting a port to a freed address.
const SCRATCH_FRAMES: usize = 4096;
const MAX_SCAN_BYTES: u64 = 1024 * 1024;
#[cfg(windows)]
const MAX_WINAMP_MODULES: usize = 16;

/// External plugin ecosystem recognised by [`detect_compat`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompatKind {
    Ladspa,
    WinampDsp,
    XmmsEffect,
    AudacityChain,
    Nyquist,
    WindowsComScript,
    Unknown,
}

impl CompatKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ladspa => "ladspa",
            Self::WinampDsp => "winamp-dsp",
            Self::XmmsEffect => "xmms-effect",
            Self::AudacityChain => "audacity-chain",
            Self::Nyquist => "nyquist",
            Self::WindowsComScript => "windows-com-script",
            Self::Unknown => "unknown",
        }
    }
}

fn scan_bytes(path: &Path) -> Vec<u8> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    let _ = file.by_ref().take(MAX_SCAN_BYTES).read_to_end(&mut buf);
    buf
}

/// Identifies an external plugin by file extension and content/symbol hints.
/// Unreadable files are classified from their extension alone.
pub fn detect_compat(path: &Path) -> CompatKind {
    let text = String::from_utf8_lossy(&scan_bytes(path)).to_ascii_lowercase();
    if text.contains("winampdspgetheader2") {
        return CompatKind::WinampDsp;
    }
    if text.contains("get_iplugin_info") || text.contains("xmms_plugin_info") {
        return CompatKind::XmmsEffect;
    }
    if text.contains("ladspa_descriptor") {
        return CompatKind::Ladspa;
    }
    if text.contains(";nyquist plug-in") {
        return CompatKind::Nyquist;
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("ny" | "nyq") => CompatKind::Nyquist,
        Some("xml") => CompatKind::AudacityChain,
        Some("vbs" | "vbscript") => CompatKind::WindowsComScript,
        Some("dll") => CompatKind::WinampDsp,
        Some("so" | "dylib") => CompatKind::Ladspa,
        _ => {
            if text.contains("<effect") || text.contains("audacity") {
                CompatKind::AudacityChain
            } else if text.contains("soundgiraffe_com") || text.contains("sub onsong") {
                CompatKind::WindowsComScript
            } else {
                CompatKind::Unknown
            }
        }
    }
}

/// Per-port metadata for the simplified LADSPA C ABI.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LadspaPortDescriptor {
    pub name: *const c_char,
    pub description: *const c_char,
    pub port_type: u32,
    pub direction: u32,
    pub default_value: f32,
    pub lower_bound: f32,
    pub upper_bound: f32,
}

/// Descriptor exported by `ladspa_descriptor(uint64_t index)`.
///
/// `instantiate(sample_rate, unique_id)` receives the host sample rate and the
/// descriptor's `unique_id` widened to `u64`; `run(handle, sample_count)` and
/// `connect_port(handle, port_index, location)` use `u64` counts on all targets.
/// On 32-bit x86, C compilers must align the `u64` fields to 8 bytes to match
/// Rust's `#[repr(C)]` layout (`__attribute__((aligned(8)))`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct LadspaDescriptor {
    pub unique_id: u32,
    pub label: *const c_char,
    pub name: *const c_char,
    pub maker: *const c_char,
    pub copyright: *const c_char,
    pub port_count: u64,
    pub ports: *const *const LadspaPortDescriptor,
    pub instantiate: Option<extern "C" fn(u32, u64) -> *mut c_void>,
    pub connect_port: Option<extern "C" fn(*mut c_void, u64, *mut f32)>,
    pub activate: Option<extern "C" fn(*mut c_void)>,
    pub run: Option<extern "C" fn(*mut c_void, u64)>,
    pub deactivate: Option<extern "C" fn(*mut c_void)>,
    pub cleanup: Option<extern "C" fn(*mut c_void)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LadspaPortInfo {
    pub index: usize,
    pub name: String,
    pub description: String,
    pub port_type: u32,
    pub direction: u32,
    pub default_value: f32,
    pub lower_bound: f32,
    pub upper_bound: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LadspaInfo {
    pub index: usize,
    pub unique_id: u32,
    pub label: String,
    pub name: String,
    pub maker: String,
    pub copyright: String,
    pub ports: Vec<LadspaPortInfo>,
}

fn read_c_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

fn is_audio(port: &LadspaPortInfo) -> bool {
    port.port_type & LADSPA_PORT_AUDIO != 0
}

fn is_control(port: &LadspaPortInfo) -> bool {
    port.port_type & LADSPA_PORT_CONTROL != 0
}

fn is_input(port: &LadspaPortInfo) -> bool {
    port.direction & LADSPA_PORT_INPUT != 0
}

fn is_output(port: &LadspaPortInfo) -> bool {
    port.direction & LADSPA_PORT_OUTPUT != 0
}

fn descriptor_at(library: &Library, index: usize) -> Result<*const LadspaDescriptor, String> {
    let entry: Symbol<unsafe extern "C" fn(u64) -> *const LadspaDescriptor> = unsafe {
        library
            .get(b"ladspa_descriptor\0")
            .map_err(|e| format!("missing ladspa_descriptor symbol: {e}"))?
    };
    let ptr = unsafe { entry(index as u64) };
    if ptr.is_null() {
        Err(format!("no LADSPA descriptor at index {index}"))
    } else {
        Ok(ptr)
    }
}

fn info_from_descriptor(index: usize, ptr: *const LadspaDescriptor) -> Result<LadspaInfo, String> {
    let desc = unsafe { &*ptr };
    let port_count = desc.port_count as usize;
    if port_count > MAX_LADSPA_PORTS {
        return Err(format!("descriptor {index} claims {port_count} ports"));
    }
    if port_count > 0 && desc.ports.is_null() {
        return Err(format!("descriptor {index} has a null port table"));
    }
    let mut ports = Vec::with_capacity(port_count);
    for i in 0..port_count {
        let port_ptr = unsafe { *desc.ports.add(i) };
        if port_ptr.is_null() {
            return Err(format!("descriptor {index} has a null port at index {i}"));
        }
        let port = unsafe { &*port_ptr };
        ports.push(LadspaPortInfo {
            index: i,
            name: read_c_string(port.name),
            description: read_c_string(port.description),
            port_type: port.port_type,
            direction: port.direction,
            default_value: port.default_value,
            lower_bound: port.lower_bound,
            upper_bound: port.upper_bound,
        });
    }
    Ok(LadspaInfo {
        index,
        unique_id: desc.unique_id,
        label: read_c_string(desc.label),
        name: read_c_string(desc.name),
        maker: read_c_string(desc.maker),
        copyright: read_c_string(desc.copyright),
        ports,
    })
}

/// Loaded LADSPA-style shared library.
pub struct LadspaPlugin {
    library: Arc<Library>,
}

impl LadspaPlugin {
    pub fn load(path: &Path) -> Result<Self, String> {
        let library =
            unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
        descriptor_at(&library, 0).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self {
            library: Arc::new(library),
        })
    }

    /// Lists every descriptor exported by `path` (indices 0.. until null).
    pub fn list(path: &Path) -> Result<Vec<LadspaInfo>, String> {
        let library =
            unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
        let mut out = Vec::new();
        for index in 0..DESCRIPTOR_SCAN_LIMIT {
            match descriptor_at(&library, index) {
                Ok(ptr) => out.push(info_from_descriptor(index, ptr)?),
                Err(_) if index == 0 => {
                    return Err(format!("{}: no LADSPA descriptors", path.display()));
                }
                Err(_) => break,
            }
        }
        Ok(out)
    }

    pub fn info(&self, index: usize) -> Result<LadspaInfo, String> {
        let ptr = descriptor_at(&self.library, index)?;
        info_from_descriptor(index, ptr)
    }

    /// Instantiates descriptor `index` at `sample_rate` and connects its ports.
    pub fn instantiate(&self, index: usize, sample_rate: u32) -> Result<LadspaInstance, String> {
        let ptr = descriptor_at(&self.library, index)?;
        let info = info_from_descriptor(index, ptr)?;
        let desc = unsafe { &*ptr };
        let instantiate = desc
            .instantiate
            .ok_or_else(|| format!("descriptor {index} has no instantiate callback"))?;
        let connect_port = desc
            .connect_port
            .ok_or_else(|| format!("descriptor {index} has no connect_port callback"))?;
        if desc.run.is_none() {
            return Err(format!("descriptor {index} has no run callback"));
        }
        let input_port = info
            .ports
            .iter()
            .find(|p| is_audio(p) && is_input(p))
            .map(|p| p.index);
        let output_port = info
            .ports
            .iter()
            .find(|p| is_audio(p) && is_output(p))
            .map(|p| p.index)
            .ok_or_else(|| format!("descriptor {index} has no audio output port"))?;
        let control_ports: Vec<usize> = info
            .ports
            .iter()
            .filter(|p| is_control(p) && is_input(p))
            .map(|p| p.index)
            .collect();
        let controls: Vec<f32> = info
            .ports
            .iter()
            .filter(|p| is_control(p) && is_input(p))
            .map(|p| {
                if p.lower_bound < p.upper_bound {
                    p.default_value.clamp(p.lower_bound, p.upper_bound)
                } else {
                    p.default_value
                }
            })
            .collect();

        let handle = instantiate(sample_rate, desc.unique_id as u64);
        if handle.is_null() {
            return Err(format!("descriptor {index} failed to instantiate"));
        }
        let mut instance = LadspaInstance {
            _library: Arc::clone(&self.library),
            descriptor: ptr,
            handle,
            input_port,
            output_port,
            control_ports,
            controls,
            audio_in: vec![0.0; SCRATCH_FRAMES],
            audio_out: vec![0.0; SCRATCH_FRAMES],
            active: false,
        };
        for (i, &port) in instance.control_ports.iter().enumerate() {
            let location = unsafe { instance.controls.as_mut_ptr().add(i) };
            connect_port(handle, port as u64, location);
        }
        connect_port(handle, output_port as u64, instance.audio_out.as_mut_ptr());
        if let Some(port) = input_port {
            connect_port(handle, port as u64, instance.audio_in.as_mut_ptr());
        }
        Ok(instance)
    }
}

/// A live LADSPA-style plugin instance; owns its C handle and keeps the
/// shared library loaded for as long as it exists.
pub struct LadspaInstance {
    _library: Arc<Library>,
    descriptor: *const LadspaDescriptor,
    handle: *mut c_void,
    input_port: Option<usize>,
    output_port: usize,
    control_ports: Vec<usize>,
    controls: Vec<f32>,
    audio_in: Vec<f32>,
    audio_out: Vec<f32>,
    active: bool,
}

// SAFETY: `Arc<Library>` keeps the descriptor static, and the C handle is owned
// exclusively by this instance and only touched through `&mut self`.
unsafe impl Send for LadspaInstance {}

impl LadspaInstance {
    pub fn input_port(&self) -> Option<usize> {
        self.input_port
    }

    pub fn output_port(&self) -> usize {
        self.output_port
    }

    pub fn control_ports(&self) -> &[usize] {
        &self.control_ports
    }

    /// Sets an input control port by descriptor port index or control ordinal.
    pub fn set_control(&mut self, port: usize, value: f32) -> Result<(), String> {
        let pos = self
            .control_ports
            .iter()
            .position(|&p| p == port)
            .or_else(|| (port < self.control_ports.len()).then_some(port))
            .ok_or_else(|| format!("port {port} is not an input control port"))?;
        self.controls[pos] = value;
        Ok(())
    }

    /// Sets a control port by its ordinal among input control ports.
    pub fn set_control_index(&mut self, index: usize, value: f32) -> Result<(), String> {
        let port = *self
            .control_ports
            .get(index)
            .ok_or_else(|| format!("control index {index} out of range"))?;
        self.set_control(port, value)
    }

    pub fn control(&self, port: usize) -> Option<f32> {
        self.control_ports
            .iter()
            .position(|&p| p == port)
            .and_then(|pos| self.controls.get(pos).copied())
    }

    /// Processes `input` into `output`, one f32 sample per frame (mono).
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let frames = input.len().min(output.len());
        if frames == 0 {
            return;
        }
        let desc = unsafe { &*self.descriptor };
        let run = match desc.run {
            Some(run) => run,
            None => return,
        };
        if !self.active {
            if let Some(activate) = desc.activate {
                activate(self.handle);
            }
            self.active = true;
        }
        for offset in (0..frames).step_by(SCRATCH_FRAMES) {
            let count = (frames - offset).min(SCRATCH_FRAMES);
            if self.input_port.is_some() {
                self.audio_in[..count].copy_from_slice(&input[offset..offset + count]);
            } else {
                self.audio_in[..count].fill(0.0);
            }
            run(self.handle, count as u64);
            output[offset..offset + count].copy_from_slice(&self.audio_out[..count]);
        }
    }
}

impl Drop for LadspaInstance {
    fn drop(&mut self) {
        let desc = unsafe { &*self.descriptor };
        if self.active
            && let Some(deactivate) = desc.deactivate
        {
            deactivate(self.handle);
        }
        if let Some(cleanup) = desc.cleanup {
            cleanup(self.handle);
        }
        self.handle = std::ptr::null_mut();
    }
}

/// Audacity chain XML metadata (`<chain>`, `<effect name="...">`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudacityChain {
    pub effects: Vec<String>,
}

fn decode_xml_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if rest.starts_with('&')
            && let Some(end) = rest.find(';')
        {
            let entity = &rest[..=end];
            let replacement = match entity {
                "&amp;" => Some("&"),
                "&lt;" => Some("<"),
                "&gt;" => Some(">"),
                "&quot;" => Some("\""),
                "&apos;" => Some("'"),
                _ => None,
            };
            if let Some(value) = replacement {
                out.push_str(value);
                rest = &rest[end + 1..];
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

impl AudacityChain {
    /// Extracts effect names from `<effect name="...">` attributes, falling
    /// back to `<effect>...</effect>` text when the attribute is absent.
    pub fn parse(xml: &str) -> Self {
        let mut effects = Vec::new();
        let bytes = xml.as_bytes();
        let mut pos = 0;
        while let Some(rel) = xml[pos..].find("<effect") {
            let start = pos + rel;
            let after = start + "<effect".len();
            if !bytes
                .get(after)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'/' || *b == b'>')
            {
                pos = after;
                continue;
            }
            let mut cursor = after;
            let mut quoted = false;
            let mut self_closing = false;
            while cursor < bytes.len() {
                let b = bytes[cursor];
                if b == b'"' || b == b'\'' {
                    quoted = !quoted;
                } else if !quoted && b == b'/' && bytes.get(cursor + 1) == Some(&b'>') {
                    self_closing = true;
                    break;
                } else if !quoted && b == b'>' {
                    break;
                }
                cursor += 1;
            }
            let tag = &xml[after..cursor.min(bytes.len())];
            let name = find_attribute(tag, "name").map(|v| decode_xml_entities(&v));
            let mut text = String::new();
            if !self_closing && cursor < bytes.len() {
                let content_start = cursor + 1;
                if let Some(rel_end) = xml[content_start..].find("</effect>") {
                    text = decode_xml_entities(xml[content_start..content_start + rel_end].trim());
                    pos = content_start + rel_end + "</effect>".len();
                } else {
                    pos = cursor + 1;
                }
            } else {
                pos = (cursor + 1).min(bytes.len());
            }
            let effect = name.filter(|s| !s.is_empty()).unwrap_or(text);
            if !effect.is_empty() {
                effects.push(effect);
            }
        }
        Self { effects }
    }
}

fn find_attribute(tag: &str, wanted: &str) -> Option<String> {
    let lower_tag = tag.to_ascii_lowercase();
    let wanted = wanted.to_ascii_lowercase();
    let mut rest = tag;
    let mut lower_rest = lower_tag.as_str();
    while let Some(idx) = lower_rest.find(&wanted) {
        let before = &lower_rest[..idx];
        let after_key = idx + wanted.len();
        if !before.is_empty()
            && !before
                .as_bytes()
                .last()
                .is_some_and(u8::is_ascii_whitespace)
        {
            rest = &rest[after_key..];
            lower_rest = &lower_rest[after_key..];
            continue;
        }
        let after = rest[after_key..].trim_start();
        let lower_after = lower_rest[after_key..].trim_start();
        if !after.starts_with('=') {
            rest = after;
            lower_rest = lower_after;
            continue;
        }
        let value = after[1..].trim_start();
        let Some(quote) = value.as_bytes().first().copied() else {
            return None;
        };
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let inner = &value[1..];
        let Some(end) = inner.find(quote as char) else {
            return None;
        };
        return Some(inner[..end].to_string());
    }
    None
}

/// Nyquist plug-in `;nyquist plug-in` header metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NyquistHeader {
    pub name: String,
    pub ty: String,
    pub controls: Vec<String>,
}

impl NyquistHeader {
    pub fn is_valid_header(text: &str) -> bool {
        text.lines()
            .any(|line| line.trim().eq_ignore_ascii_case(";nyquist plug-in"))
    }

    /// Parses `;name`, `;type` and `;control` header lines.
    pub fn parse(text: &str) -> Self {
        let mut header = Self::default();
        for line in text.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix(';') else {
                continue;
            };
            let rest = rest.trim_start();
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("name")
                && lower[4..].starts_with(|c: char| c.is_whitespace() || c == ':')
            {
                let value = rest[4..].trim().trim_start_matches(':').trim();
                header.name = value.trim_matches('"').trim().to_string();
            } else if lower.starts_with("type")
                && lower[4..].starts_with(|c: char| c.is_whitespace() || c == ':')
            {
                header.ty = rest[4..].trim().trim_start_matches(':').trim().to_string();
            } else if lower.starts_with("control")
                && lower[7..].starts_with(|c: char| c.is_whitespace() || c == ':')
            {
                let value = rest[7..].trim().trim_start_matches(':').trim();
                if !value.is_empty() {
                    header.controls.push(value.to_string());
                }
            }
        }
        header
    }
}

/// Maps an external effect or plug-in name to a built-in [`crate::fx::FxConfig`]
/// preset name. Returns `None` when no reasonable mapping exists.
pub fn map_effect_to_preset(name: &str) -> Option<&'static str> {
    let presets = crate::fx::FxConfig::PRESET_NAMES;
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    for preset in presets {
        if lower == preset.to_ascii_lowercase() {
            return Some(*preset);
        }
    }
    let key: &str = match lower.as_str() {
        "dry" | "none" | "identity" | "passthrough" | "bypass" | "no effect" => "Dry",
        _ if lower.contains("vocal")
            || lower.contains("voice")
            || lower.contains("de-esser")
            || lower.contains("denoise")
            || lower.contains("noise reduction")
            || lower.contains("equaliz")
            || lower.contains("eq ") =>
        {
            "Vocal Polish"
        }
        _ if lower.contains("compress")
            || lower.contains("limiter")
            || lower.contains("loudness")
            || lower.contains("normaliz")
            || lower.contains("dynamics")
            || lower.contains("gate") =>
        {
            "Broadcast Loudness"
        }
        _ if lower.contains("reverb")
            || lower.contains("ambien")
            || lower.contains("echo")
            || lower.contains("delay")
            || lower.contains("chorus")
            || lower.contains("flanger")
            || lower.contains("room") =>
        {
            "Ambient Space"
        }
        _ if lower.contains("gain")
            || lower.contains("volume")
            || lower.contains("amplify")
            || lower.contains("boost")
            || lower.contains("fade")
            || lower.contains("warm")
            || lower.contains("master") =>
        {
            "Warm Master"
        }
        _ => return None,
    };
    presets.iter().copied().find(|p| *p == key)
}

/// Metadata returned by [`probe_winamp_dsp`] on Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinampDspInfo {
    pub path: PathBuf,
    pub version: u32,
    pub description: String,
    pub modules: Vec<String>,
}

#[cfg(windows)]
#[repr(C)]
struct WinampDspModule {
    description: *const c_char,
}

#[cfg(windows)]
#[repr(C)]
struct WinampDspHeader {
    version: c_int,
    description: *const c_char,
    get_module: Option<extern "C" fn(c_int) -> *const WinampDspModule>,
}

/// Probes a Winamp DSP DLL's `winampDSPGetHeader2` entry point for metadata.
/// This does not host Winamp DSP processing; full Winamp DLL support requires
/// Windows (or a Wine/Windows shim) and Winamp's 32-bit x86 DSP ABI.
#[cfg(windows)]
pub fn probe_winamp_dsp(path: &Path) -> Result<WinampDspInfo, String> {
    let library = unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
    let entry: Symbol<unsafe extern "C" fn() -> *const WinampDspHeader> = unsafe {
        library
            .get(b"winampDSPGetHeader2\0")
            .map_err(|e| format!("{}: missing winampDSPGetHeader2: {e}", path.display()))?
    };
    let header_ptr = unsafe { entry() };
    if header_ptr.is_null() {
        return Err(format!(
            "{}: winampDSPGetHeader2 returned null",
            path.display()
        ));
    }
    let header = unsafe { &*header_ptr };
    let mut modules = Vec::new();
    if let Some(get_module) = header.get_module {
        for i in 0..MAX_WINAMP_MODULES {
            let module_ptr = get_module(i as c_int);
            if module_ptr.is_null() {
                break;
            }
            let description = read_c_string(unsafe { (*module_ptr).description });
            if description.is_empty() {
                break;
            }
            modules.push(description);
        }
    }
    Ok(WinampDspInfo {
        path: path.to_path_buf(),
        version: header.version as u32,
        description: read_c_string(header.description),
        modules,
    })
}

#[cfg(not(windows))]
pub fn probe_winamp_dsp(path: &Path) -> Result<WinampDspInfo, String> {
    Err(format!(
        "Winamp DSP '{}' requires Windows or a Wine/Windows shim; only detection is available on this platform",
        path.display()
    ))
}

/// Metadata returned by [`probe_xmms_effect`] on Linux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmmsEffectInfo {
    pub path: PathBuf,
    pub entry_symbol: String,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[repr(C)]
struct XmmsPluginInfo {
    name: *const c_char,
    version: *const c_char,
    description: *const c_char,
}

/// Probes an XMMS effect shared object's `get_iplugin_info` or
/// `xmms_plugin_info` entry point. This is metadata probing only, not an XMMS
/// effect-chain host.
#[cfg(target_os = "linux")]
pub fn probe_xmms_effect(path: &Path) -> Result<XmmsEffectInfo, String> {
    let library = unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
    if let Ok(entry) = unsafe {
        library.get::<unsafe extern "C" fn() -> *const XmmsPluginInfo>(b"get_iplugin_info\0")
    } {
        let info_ptr = unsafe { entry() };
        if info_ptr.is_null() {
            return Err(format!(
                "{}: get_iplugin_info returned null",
                path.display()
            ));
        }
        let info = unsafe { &*info_ptr };
        return Ok(XmmsEffectInfo {
            path: path.to_path_buf(),
            entry_symbol: "get_iplugin_info".to_string(),
            name: Some(read_c_string(info.name)).filter(|s| !s.is_empty()),
            description: Some(read_c_string(info.description)).filter(|s| !s.is_empty()),
        });
    }
    // `xmms_plugin_info`'s return type varies across XMMS versions, so only
    // report that the entry point exists rather than calling it with a guessed
    // signature.
    if unsafe { library.get::<*const c_void>(b"xmms_plugin_info\0") }.is_ok() {
        return Ok(XmmsEffectInfo {
            path: path.to_path_buf(),
            entry_symbol: "xmms_plugin_info".to_string(),
            name: None,
            description: None,
        });
    }
    Err(format!(
        "{}: missing XMMS effect entry points (get_iplugin_info / xmms_plugin_info)",
        path.display()
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn probe_xmms_effect(path: &Path) -> Result<XmmsEffectInfo, String> {
    Err(format!(
        "XMMS effect '{}' requires Linux or a Linux/Wine shim; only detection is available on this platform",
        path.display()
    ))
}

/// Windows COM scripts are VBScript files driven by Windows COM hosts's Windows COM
/// automation object (`SDB`); no COM host is implemented here.
pub fn probe_windows_com_script(path: &Path) -> Result<(), String> {
    Err(format!(
        "Windows COM script '{}' requires a Windows COM automation host (Wine/Windows) (Wine/Windows shim); SoundGiraffe only detects these scripts",
        path.display()
    ))
}
