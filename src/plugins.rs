//! Cross-platform plugin host for SoundGiraffe, following the structure of
//! `DecompilationCraft/src/plugins`: built-in Rust plugins, `*.sgplugin`
//! manifests, and native shared libraries behind a stable C ABI.
//!
//! Native plugins use `libloading` and `std::env::consts::DLL_EXTENSION`, so the
//! same host code loads `.so` on Linux, `.dylib` on macOS and `.dll` on Windows.
//! The C ABI writes results into a caller-owned buffer to avoid allocator
//! mismatches between the host and a plugin built with another toolchain.

use crate::library::Track;
use libloading::{Library, Symbol};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::{Path, PathBuf};

pub const ABI_VERSION: u32 = 1;
pub const ENTRY_SYMBOL: &[u8] = b"soundgiraffe_plugin_entry\0";
pub const MAX_PLUGIN_OUTPUT: usize = 64 * 1024;

/// View of a track passed to native plugins (all strings NUL-terminated UTF-8).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SgTrackView {
    pub path: *const c_char,
    pub title: *const c_char,
    pub artist: *const c_char,
    pub album: *const c_char,
    pub genre: *const c_char,
    pub rating: u8,
}

/// Descriptor exported by a native plugin.
#[repr(C)]
pub struct SgPluginDescriptor {
    pub abi_version: u32,
    pub name: *const c_char,
    pub version: *const c_char,
    /// Fills `out_buf` with UTF-8 lines and returns the byte length, or a
    /// negative value on error. `cap` is `out_buf.len()`.
    pub run: Option<
        unsafe extern "C" fn(
            tracks: *const SgTrackView,
            count: usize,
            out_buf: *mut u8,
            cap: usize,
        ) -> c_int,
    >,
}

/// Safe Rust plugin interface.
///
/// `dsp_process` and `unload` are extensions of the Rust plugin API; the
/// native C ABI (`SgPluginDescriptor`, `ABI_VERSION = 1`) is unchanged and
/// remains metadata-report only.
pub trait SoundGiraffePlugin: Send {
    fn wanted_name(&self) -> &'static str;
    fn version(&self) -> &'static str {
        "0.1.0"
    }
    fn init(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn run(&mut self, tracks: &[Track]) -> Result<Vec<String>, String>;
    /// Process interleaved `f32` samples in place. `channels` is the channel
    /// count and `sample_rate` the rate in Hz.
    fn dsp_process(&mut self, _samples: &mut [f32], _channels: u16, _sample_rate: u32) {}
    /// Release resources when the plugin host unloads this plugin. Returned
    /// lines are tagged with the plugin name by [`PluginHost::unload_all`].
    fn unload(&mut self) -> Vec<String> {
        Vec::new()
    }
}

/// Declarative plugin described by a `*.sgplugin` manifest; needs no native
/// library and therefore works unchanged on every platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclarativePlugin {
    pub name: String,
    pub action: String,
    pub value: String,
    pub enabled: bool,
}

impl DeclarativePlugin {
    pub fn run(&self, tracks: &[Track]) -> Result<Vec<String>, String> {
        match self.action.as_str() {
            "filter" => {
                let needle = self.value.to_lowercase();
                let count = tracks.iter().filter(|t| t.matches(&needle)).count();
                Ok(vec![format!(
                    "[{}] {} of {} tracks match '{}'",
                    self.name,
                    count,
                    tracks.len(),
                    self.value
                )])
            }
            "summary" => {
                let artists: std::collections::BTreeSet<&str> =
                    tracks.iter().map(|t| t.display_artist()).collect();
                let duration: u64 = tracks.iter().map(|t| t.duration_ms).sum();
                let top: Vec<&Track> = tracks.iter().filter(|t| t.rating >= 4).collect();
                Ok(vec![format!(
                    "[{}] {} tracks, {} artists, {}, {} rated 4+",
                    self.name,
                    tracks.len(),
                    artists.len(),
                    crate::library::format_duration(duration),
                    top.len()
                )])
            }
            "rename-pattern" => {
                let examples: Vec<String> = tracks
                    .iter()
                    .take(5)
                    .map(|t| crate::library::Library::organize_path(&self.value, t))
                    .collect();
                Ok(examples)
            }
            "stats-json" => {
                let artists: std::collections::BTreeSet<&str> =
                    tracks.iter().map(|t| t.display_artist()).collect();
                let albums: std::collections::BTreeSet<&str> =
                    tracks.iter().map(|t| t.display_album()).collect();
                let total_duration_ms: u64 = tracks.iter().map(|t| t.duration_ms).sum();
                let rated_4_plus = tracks.iter().filter(|t| t.rating >= 4).count();
                Ok(vec![
                    serde_json::json!({
                        "name": self.name,
                        "tracks": tracks.len(),
                        "artists": artists.len(),
                        "albums": albums.len(),
                        "total_duration_ms": total_duration_ms,
                        "rated_4_plus": rated_4_plus,
                    })
                    .to_string(),
                ])
            }
            "cover-check" => {
                let missing = tracks
                    .iter()
                    .filter(|t| t.cover_path.as_deref().is_none_or(|p| p.trim().is_empty()))
                    .count();
                Ok(vec![format!(
                    "[{}] {} of {} tracks missing cover art",
                    self.name,
                    missing,
                    tracks.len()
                )])
            }
            other => Err(format!("unknown declarative action '{other}'")),
        }
    }
}

struct NativePlugin {
    name: String,
    version: String,
    _library: Library,
    descriptor_ptr: *const SgPluginDescriptor,
}

// SAFETY: the loaded library stays alive in `_library`, and the descriptor is
// static for the lifetime of the library.
unsafe impl Send for NativePlugin {}

impl NativePlugin {
    unsafe fn load(path: &Path) -> Result<Self, String> {
        let library =
            unsafe { Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
        let entry: Symbol<unsafe extern "C" fn() -> *const SgPluginDescriptor> =
            unsafe { library.get(ENTRY_SYMBOL) }.map_err(|e| {
                format!(
                    "{}: missing {}: {e}",
                    path.display(),
                    String::from_utf8_lossy(&ENTRY_SYMBOL[..ENTRY_SYMBOL.len() - 1])
                )
            })?;
        let ptr = unsafe { entry() };
        if ptr.is_null() {
            return Err(format!("{}: plugin entry returned null", path.display()));
        }
        let desc = unsafe { &*ptr };
        if desc.abi_version != ABI_VERSION {
            return Err(format!(
                "{}: ABI version {} (expected {})",
                path.display(),
                desc.abi_version,
                ABI_VERSION
            ));
        }
        let name = if desc.name.is_null() {
            "unnamed".to_string()
        } else {
            unsafe { CStr::from_ptr(desc.name) }
                .to_string_lossy()
                .into_owned()
        };
        let version = if desc.version.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(desc.version) }
                .to_string_lossy()
                .into_owned()
        };
        Ok(Self {
            name,
            version,
            _library: library,
            descriptor_ptr: ptr,
        })
    }

    fn run(&self, tracks: &[Track]) -> Result<Vec<String>, String> {
        let desc = unsafe { &*self.descriptor_ptr };
        let run = desc.run.ok_or("plugin has no run callback")?;
        let views: Vec<(Vec<CString>, SgTrackView)> = tracks
            .iter()
            .map(|t| {
                let fields = [&t.path, &t.title, &t.artist, &t.album, &t.genre].map(|s| {
                    CString::new(s.as_str()).unwrap_or_else(|_| CString::new("").unwrap())
                });
                let view = SgTrackView {
                    path: fields[0].as_ptr(),
                    title: fields[1].as_ptr(),
                    artist: fields[2].as_ptr(),
                    album: fields[3].as_ptr(),
                    genre: fields[4].as_ptr(),
                    rating: t.rating,
                };
                (fields.to_vec(), view)
            })
            .collect();
        let raw: Vec<SgTrackView> = views.iter().map(|(_, v)| *v).collect();
        let mut buf = vec![0u8; MAX_PLUGIN_OUTPUT];
        let written = unsafe { run(raw.as_ptr(), raw.len(), buf.as_mut_ptr(), buf.len()) };
        if written < 0 {
            return Err(format!("native plugin '{}' returned {written}", self.name));
        }
        let len = (written as usize).min(buf.len());
        let text = String::from_utf8_lossy(&buf[..len]).into_owned();
        Ok(text.lines().map(str::to_string).collect())
    }
}

enum Loaded {
    Rust(Box<dyn SoundGiraffePlugin>),
    Declarative(DeclarativePlugin),
    Native(NativePlugin),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    pub kind: String,
    pub enabled: bool,
}

pub struct PluginHost {
    records: Vec<(PluginInfo, Loaded)>,
}

impl Default for PluginHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginHost {
    pub fn new() -> Self {
        let mut host = Self {
            records: Vec::new(),
        };
        host.register_rust(Box::new(AutoTagFromFilename));
        host.register_rust(Box::new(TopRatedReport));
        host
    }

    pub fn register_rust(&mut self, plugin: Box<dyn SoundGiraffePlugin>) {
        let info = PluginInfo {
            name: plugin.wanted_name().to_string(),
            version: plugin.version().to_string(),
            kind: "rust".to_string(),
            enabled: true,
        };
        self.records.push((info, Loaded::Rust(plugin)));
    }

    pub fn register_declarative(&mut self, plugin: DeclarativePlugin) {
        let info = PluginInfo {
            name: plugin.name.clone(),
            version: "1".to_string(),
            kind: "declarative".to_string(),
            enabled: plugin.enabled,
        };
        self.records.push((info, Loaded::Declarative(plugin)));
    }

    pub fn load_native(&mut self, path: &Path) -> Result<String, String> {
        let plugin = unsafe { NativePlugin::load(path)? };
        let info = PluginInfo {
            name: plugin.name.clone(),
            version: plugin.version.clone(),
            kind: "native".to_string(),
            enabled: true,
        };
        self.records.push((info, Loaded::Native(plugin)));
        Ok(self.records.last().unwrap().0.name.clone())
    }

    /// Release a loaded native plugin by name, dropping its shared library.
    /// Returns `true` when a native plugin with that name was removed.
    pub fn unload_native(&mut self, name: &str) -> bool {
        let Some(index) = self
            .records
            .iter()
            .position(|(info, loaded)| info.name == name && matches!(loaded, Loaded::Native(_)))
        else {
            return false;
        };
        self.records.remove(index);
        true
    }

    pub fn info(&self) -> Vec<PluginInfo> {
        self.records.iter().map(|(i, _)| i.clone()).collect()
    }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) {
        for (info, _) in &mut self.records {
            if info.name == name {
                info.enabled = enabled;
            }
        }
    }

    pub fn init_all(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for (info, loaded) in &mut self.records {
            if !info.enabled {
                continue;
            }
            if let Loaded::Rust(p) = loaded {
                out.extend(p.init().into_iter().map(|m| format!("[{}] {m}", info.name)));
            }
        }
        out
    }

    /// Run the DSP hook of every enabled Rust plugin over interleaved `samples`
    /// in registration order. Returns how many plugins processed the buffer.
    /// Declarative and native C ABI plugins have no DSP hook.
    pub fn process_audio(&mut self, samples: &mut [f32], channels: u16, sample_rate: u32) -> usize {
        let mut processed = 0;
        for (info, loaded) in &mut self.records {
            if !info.enabled {
                continue;
            }
            if let Loaded::Rust(plugin) = loaded {
                plugin.dsp_process(samples, channels, sample_rate);
                processed += 1;
            }
        }
        processed
    }

    /// Run every loaded Rust plugin's unload hook, drop all plugins (and any
    /// loaded native libraries), and return the collected, tagged log lines.
    pub fn unload_all(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for (info, loaded) in &mut self.records {
            if let Loaded::Rust(plugin) = loaded {
                for line in plugin.unload() {
                    out.push(format!("[{}] {line}", info.name));
                }
            }
        }
        self.records.clear();
        out
    }

    /// Run every enabled plugin over `tracks`, collecting their log lines.
    pub fn run_all(&mut self, tracks: &[Track]) -> Vec<String> {
        let mut out = Vec::new();
        for (info, loaded) in &mut self.records {
            if !info.enabled {
                continue;
            }
            let result = match loaded {
                Loaded::Rust(p) => p.run(tracks),
                Loaded::Declarative(p) => p.run(tracks),
                Loaded::Native(p) => p.run(tracks),
            };
            match result {
                Ok(lines) => {
                    for line in lines {
                        out.push(format!("[{}] {line}", info.name));
                    }
                }
                Err(e) => out.push(format!("[{}] error: {e}", info.name)),
            }
        }
        out
    }

    pub fn run_named(&mut self, name: &str, tracks: &[Track]) -> Result<Vec<String>, String> {
        let Some((info, loaded)) = self.records.iter_mut().find(|(i, _)| i.name == name) else {
            return Err(format!("unknown plugin '{name}'"));
        };
        let result = match loaded {
            Loaded::Rust(p) => p.run(tracks),
            Loaded::Declarative(p) => p.run(tracks),
            Loaded::Native(p) => p.run(tracks),
        };
        result.map(|lines| {
            lines
                .into_iter()
                .map(|l| format!("[{}] {l}", info.name))
                .collect()
        })
    }

    /// Load `*.sgplugin` manifests from `dir`. Both declarative and native
    /// manifests are supported, with `entry` resolved relative to `dir`.
    pub fn load_manifests(&mut self, dir: &Path) -> Vec<String> {
        let mut msgs = Vec::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return msgs;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.extension().is_none_or(|e| e != "sgplugin") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let m = parse_manifest(&text);
            let name = m
                .get("name")
                .cloned()
                .unwrap_or_else(|| "unnamed".to_string());
            let enabled = m.get("enabled").is_none_or(|v| v != "false" && v != "0");
            match m.get("kind").map(String::as_str) {
                Some("native") => {
                    if let Some(entry) = m.get("entry") {
                        let full = dir.join(entry);
                        match self.load_native(&full) {
                            Ok(loaded) => {
                                self.set_enabled(&loaded, enabled);
                                msgs.push(format!(
                                    "[Plugin] loaded {loaded} from {}",
                                    path.display()
                                ));
                            }
                            Err(e) => msgs.push(format!("[Plugin] {}: {e}", path.display())),
                        }
                    }
                }
                Some("declarative") => {
                    let plugin = DeclarativePlugin {
                        name,
                        action: m.get("action").cloned().unwrap_or_default(),
                        value: m.get("value").cloned().unwrap_or_default(),
                        enabled,
                    };
                    let label = plugin.name.clone();
                    self.register_declarative(plugin);
                    msgs.push(format!(
                        "[Plugin] registered {label} from {}",
                        path.display()
                    ));
                }
                _ => msgs.push(format!("[Plugin] unknown kind in {}", path.display())),
            }
        }
        msgs
    }

    pub fn list_manifests(dir: &Path) -> Vec<PluginInfo> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        let mut out = Vec::new();
        for path in paths {
            if path.extension().is_none_or(|e| e != "sgplugin") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let m = parse_manifest(&text);
            out.push(PluginInfo {
                name: m.get("name").cloned().unwrap_or_default(),
                version: m.get("version").cloned().unwrap_or_default(),
                kind: m.get("kind").cloned().unwrap_or_default(),
                enabled: m.get("enabled").is_none_or(|v| v != "false" && v != "0"),
            });
        }
        out
    }
}

pub fn parse_manifest(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

pub fn default_plugin_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![crate::paths::config_dir().join("plugins")];
    if let Some(exe) = std::env::current_exe().ok()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.join("plugins"));
    }
    dirs.push(PathBuf::from("plugins"));
    dirs
}

pub fn load_defaults(host: &mut PluginHost, extra: &[String]) -> Vec<String> {
    let mut msgs = Vec::new();
    for dir in default_plugin_dirs() {
        msgs.extend(host.load_manifests(&dir));
    }
    for dir in extra {
        msgs.extend(host.load_manifests(Path::new(dir)));
    }
    msgs
}

pub fn native_library_name(base: &str) -> String {
    format!("{}.{}", base, std::env::consts::DLL_EXTENSION)
}

struct AutoTagFromFilename;

impl SoundGiraffePlugin for AutoTagFromFilename {
    fn wanted_name(&self) -> &'static str {
        "Auto-Tag from Filename"
    }

    fn run(&mut self, tracks: &[Track]) -> Result<Vec<String>, String> {
        let mut examples = Vec::new();
        let mut fixed = 0;
        for t in tracks {
            let stem = Path::new(&t.path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if t.artist.is_empty()
                && t.title.is_empty()
                && let Some((artist, title)) = stem.split_once(" - ")
            {
                fixed += 1;
                if examples.len() < 5 {
                    examples.push(format!(
                        "would split '{}' into artist '{}' / title '{}'",
                        stem, artist, title
                    ));
                }
            }
        }
        examples.push(format!("{fixed} filenames contain 'Artist - Title'"));
        Ok(examples)
    }
}

struct TopRatedReport;

impl SoundGiraffePlugin for TopRatedReport {
    fn wanted_name(&self) -> &'static str {
        "Top Rated Report"
    }

    fn run(&mut self, tracks: &[Track]) -> Result<Vec<String>, String> {
        let mut top: Vec<&Track> = tracks.iter().filter(|t| t.rating >= 4).collect();
        top.sort_by(|a, b| {
            b.rating
                .cmp(&a.rating)
                .then(a.display_title().cmp(b.display_title()))
        });
        let lines: Vec<String> = top
            .iter()
            .take(10)
            .map(|t| {
                format!(
                    "{} - {} ({}/5)",
                    t.display_artist(),
                    t.display_title(),
                    t.rating
                )
            })
            .collect();
        if lines.is_empty() {
            Ok(vec!["no tracks rated 4 or 5".to_string()])
        } else {
            Ok(lines)
        }
    }
}
