# External plugin ecosystem compatibility

This document states exactly what SoundGiraffe hosts, probes or parses from
external audio-plugin ecosystems, and what it does **not**. Ecosystem names
below identify compatibility targets only; they are not product branding and
imply no derivation from, or endorsement by, those projects.

The implementation lives in `src/compat.rs` (audio/effect compatibility shims),
`src/plugins.rs` (SoundGiraffe's own plugin host), `src/skins.rs` (skin packs),
`src/fx.rs` (built-in FX presets) and `src/library.rs` (M3U playlists). Avoid
confusing three different levels of support:

| Level | Meaning | Ecosystems |
| --- | --- | --- |
| **Hosted (audio runs)** | Shared library is loaded via `libloading`, descriptors are read, callbacks are invoked on f32 audio | Simplified LADSPA-style C ABI only |
| **Probe / detect only** | Entry point or file signature is recognised; structured metadata may be returned, but no foreign processing callbacks are called | Winamp DSP, XMMS effects, Windows COM/VBScript |
| **Metadata / data import** | Text or archive is parsed and mapped onto SoundGiraffe's own features | Audacity chain XML, Nyquist headers, `.wsz`/`.zip` skins, `.m3u`/`.m3u8` playlists |

At this commit, `src/compat.rs` is a library-level module exercised by
`tests/compat.rs`; there is no CLI flag or GUI action that loads foreign LADSPA,
Winamp DSP, XMMS, Audacity, Nyquist or VBScript files into playback. Audio
playback itself uses the built-in DSP chain (`src/dsp.rs`, `src/fx.rs`), and the
`--list-plugins` / `--run-plugin` CLI hosts only `*.sgplugin` manifests and the
universal C ABI v1 described in [PLUGINS.md](PLUGINS.md).

## Ecosystem summary

| Ecosystem | Support | Key entry point / format | Honest limit |
| --- | --- | --- | --- |
| LADSPA-style | **Hosted** on Linux, macOS, Windows | `ladspa_descriptor(uint64_t)` | Simplified fixed-width C ABI; **not** binary compatible with upstream `ladspa.h` `.so` files |
| Winamp DSP | **Windows-only metadata probe** | `winampDSPGetHeader2` | No DSP hosting; full Winamp 2.x DLLs need Windows or Wine and Winamp's 32-bit x86 DSP ABI |
| XMMS effects | **Linux-only metadata probe** | `get_iplugin_info`, `xmms_plugin_info` | No effect-chain hosting; `xmms_plugin_info` is only checked for presence |
| Audacity chain XML | **Metadata parsing → FX preset** | `<chain>`, `<effect name="...">` | Effect names only; no parameters, no DSP execution |
| Nyquist `.ny` / `.nyq` | **Header metadata → FX preset** | `;nyquist plug-in`, `;name`, `;type`, `;control` | No XLISP/Nyquist interpreter; control values are ignored |
| Windows COM/VBScript | **Detection only** | `.vbs` / `.vbscript`, `Sub OnSong*` text | Execution always fails: requires the Windows COM automation host (`SDB`) on Windows or under Wine |
| Winamp-style skins | **Loaded** | `.wsz` / `.zip` archives | Palette + `MAIN.BMP` visuals; no bitmap coordinate/region compositing |
| M3U playlists | **Imported and exported** | `.m3u` / `.m3u8` (`#EXTM3U`, `#PLAYLIST:`, `#EXTINF:`) | Basic playlist semantics; relative paths resolved against the playlist folder |
| SoundGiraffe `.sgplugin` C ABI v1 | **Hosted** | `soundgiraffe_plugin_entry` | Universal portable ABI; operates on library track snapshots, not the audio stream |

## 1. LADSPA-style ABI (hosted, all three platforms)

`LadspaPlugin::load`, `LadspaPlugin::list`, `LadspaPlugin::info`,
`LadspaPlugin::instantiate` and `LadspaInstance::process` implement a **minimal,
fixed-width LADSPA-style C ABI** for f32 mono audio. The matching C declaration
is [`examples/plugins/gain_ladspa.c`](../examples/plugins/gain_ladspa.c).

Exported symbol:

```c
const LadspaDescriptor *ladspa_descriptor(uint64_t index);
```

Port flags (`LADSPA_PORT_INPUT`/`OUTPUT`/`CONTROL`/`AUDIO` in `src/compat.rs`,
`SG_LADSPA_PORT_*` in the C example): `1` = input, `2` = output, `4` = control,
`8` = audio.

`#[repr(C)]` structs (natural alignment, no packing):

```c
typedef struct LadspaPortDescriptor {
    const char *name;
    const char *description;
    uint32_t port_type;   /* bitmask of 4 (control) or 8 (audio) */
    uint32_t direction;   /* bitmask of 1 (input) or 2 (output) */
    float default_value;
    float lower_bound;
    float upper_bound;
} LadspaPortDescriptor;   /* 40 bytes on 64-bit targets */

typedef struct LadspaDescriptor {
    uint32_t unique_id;
    const char *label;
    const char *name;
    const char *maker;
    const char *copyright;
    uint64_t port_count;
    const LadspaPortDescriptor *const *ports;
    void *(*instantiate)(uint32_t sample_rate, uint64_t unique_id);
    void (*connect_port)(void *handle, uint64_t port, float *location);
    void (*activate)(void *handle);
    void (*run)(void *handle, uint64_t sample_count);
    void (*deactivate)(void *handle);
    void (*cleanup)(void *handle);
} LadspaDescriptor;       /* 104 bytes on 64-bit targets */
```

**Fixed-width ABI, not upstream binary compatibility.** Counts and port indices
are `uint64_t` on every platform, and `instantiate` receives
`(uint32_t sample_rate, uint64_t unique_id)` rather than a descriptor pointer.
Upstream `ladspa.h` instead uses `unsigned long` indices/counts, packed
bitfield arrays for port names, types and range hints, `LADSPA_Properties`, and
passes the `LADSPA_Descriptor *` to `instantiate`. **Third-party `.so` files
built against upstream `ladspa.h` will not load or will mis-read descriptors;**
compile plugins against the layout above. On 32-bit x86, add
`__attribute__((aligned(8)))` to the `uint64_t` fields of `LadspaDescriptor` so
the C layout matches Rust's `#[repr(C)]` alignment; `tests/compat.rs` asserts
the 64-bit struct sizes (`40` and `104` bytes) and a lower bound on 32-bit.

Host behaviour and limits (`src/compat.rs`):

- Scans `ladspa_descriptor(0..256)` (`DESCRIPTOR_SCAN_LIMIT`), stopping at the
  first null; rejects descriptors claiming more than `1024` ports
  (`MAX_LADSPA_PORTS`) or containing null port pointers.
- Requires `instantiate`, `connect_port` and `run` callbacks; `activate`,
  `deactivate` and `cleanup` are optional.
- Connects the **first** audio input port (optional, zero-filled when absent),
  the **first** audio output port (required), and all control input ports.
  Control ports start at `default_value` clamped to `[lower_bound, upper_bound]`
  when `lower_bound < upper_bound`, and can be changed with `set_control` /
  `set_control_index`.
- Processes one f32 sample per frame (mono) in chunks of `4096` frames
  (`SCRATCH_FRAMES`); audio buffers are fixed-size and never reconnected to a
  freed address. Additional audio ports, multi-channel audio, port-range
  hints beyond defaults, and real-time control modulation are not supported.
- Calls `activate` once on the first `process()`, and `deactivate` / `cleanup`
  on `Drop`. `LadspaInstance` is `Send`; its `Arc<Library>` keeps the descriptor
  valid for the instance's lifetime.

`detect_compat` classifies a file containing the string `ladspa_descriptor`
within the first 1 MiB (`MAX_SCAN_BYTES`) as `CompatKind::Ladspa`, regardless of
extension; otherwise `.so` / `.dylib` defaults to `Ladspa` (on Windows `.dll`
defaults to `WinampDsp` unless content hints say otherwise).

## 2. Winamp DSP probe (Windows only)

`probe_winamp_dsp` (compiled under `#[cfg(windows)]`) loads a DLL, resolves
`winampDSPGetHeader2`, and reads `version`, `description` and up to
`MAX_WINAMP_MODULES = 16` module descriptions through this C layout:

```c
typedef struct WinampDspModule {
    const char *description;
} WinampDspModule;

typedef struct WinampDspHeader {
    int version;
    const char *description;
    const WinampDspModule *(*get_module)(int index);
} WinampDspHeader;

const WinampDspHeader *winampDSPGetHeader2(void);
```

This is a **metadata probe, not a DSP host**: no `start`/`stop`/`getsamples`
callbacks are invoked. Full Winamp 2.x DSP DLLs require Windows (or a
Wine/Windows shim) and Winamp's 32-bit x86 DSP ABI, including matching calling
convention and struct packing; a 64-bit build cannot load 32-bit DLLs.
On Linux and macOS the function returns an error naming Windows and Wine, and
`detect_compat` still recognises `.dll` / `winampDSPGetHeader2` strings.

## 3. XMMS effect probe (Linux only)

`probe_xmms_effect` (compiled under `#[cfg(target_os = "linux")]`) loads a
shared object and checks two entry points:

- `get_iplugin_info`: called as `XmmsPluginInfo *()`, reading `name`, `version`
  and `description` (`const char *` fields). A null return is an error.
- `xmms_plugin_info`: only checked for symbol existence. Its return type varies
  across XMMS versions, so it is deliberately **never called** with a guessed
  signature; `name` and `description` are `None`.

This is metadata probing only — there is no XMMS effect-chain host. On Windows
and macOS the function returns an error naming Linux (or a Linux/Wine shim),
while `detect_compat` still recognises `get_iplugin_info` /
`xmms_plugin_info` in file content.

## 4. Audacity chain XML and Nyquist headers → built-in FX presets

`AudacityChain::parse` extracts effect names from `<effect name="...">`
attributes (single or double quotes, case-insensitive attribute lookup, XML
entity decoding for `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`), falling back to
`<effect>...</effect>` text. Chain order is preserved as a `Vec<String>`;
parameters and `<chain ...>` attributes are not applied.

`NyquistHeader::is_valid_header` checks for a `;nyquist plug-in` line;
`NyquistHeader::parse` reads `;name`, `;type` and `;control` header lines. No
Nyquist/XLISP code is executed and `;control` defaults/ranges are not parsed
into values.

`map_effect_to_preset(name)` maps an effect or plug-in name to one of the five
built-in `FxConfig::PRESET_NAMES` (case-insensitive exact match first, then
keyword rules):

| Name contains (or equals) | Built-in preset |
| --- | --- |
| `dry`, `none`, `identity`, `passthrough`, `bypass`, `no effect` | `Dry` |
| `vocal`, `voice`, `de-esser`, `denoise`, `noise reduction`, `equaliz`, `eq ` | `Vocal Polish` |
| `compress`, `limiter`, `loudness`, `normaliz`, `dynamics`, `gate` | `Broadcast Loudness` |
| `reverb`, `ambien`, `echo`, `delay`, `chorus`, `flanger`, `room` | `Ambient Space` |
| `gain`, `volume`, `amplify`, `boost`, `fade`, `warm`, `master` | `Warm Master` |
| anything else | `None` (no mapping) |

Examples verified in `tests/compat.rs`: `Compressor` and `Hard Limiter` →
`Broadcast Loudness`; `Reverb` and `Echo & Delay` → `Ambient Space`; `Gain` and
`sg_gain` → `Warm Master`; `Noise Reduction` → `Vocal Polish`; `Vocal Polish` →
`Vocal Polish`; `Dry` → `Dry`; `unknown-fx-xyz` → `None`. The mapping is a
heuristic name-to-preset approximation, **not** a port or parameter translation.

## 5. Windows COM/VBScript script detection

`detect_compat` returns `CompatKind::WindowsComScript` for `.vbs` /
`.vbscript` extensions or content containing `soundgiraffe_com` or `sub onsong`
(case-insensitive, first 1 MiB). `probe_windows_com_script` **always returns an
error**: these VBScript files are driven by a Windows COM automation object
(`SDB`) and require a Windows COM host (Windows or a Wine/Windows shim). No
VBScript interpreter or COM bridge exists here; only detection is available on
every OS.

## 6. Detection precedence in `detect_compat`

Content hints are checked before extensions, in this order, over at most 1 MiB:

1. `winampdspgetheader2` → `WinampDsp`
2. `get_iplugin_info` / `xmms_plugin_info` → `XmmsEffect`
3. `ladspa_descriptor` → `Ladspa`
4. `;nyquist plug-in` → `Nyquist`
5. Extension: `.ny` / `.nyq` → `Nyquist`; `.xml` → `AudacityChain`;
   `.vbs` / `.vbscript` → `WindowsComScript`; `.dll` → `WinampDsp`;
   `.so` / `.dylib` → `Ladspa`
6. Text fallback: `<effect` or `audacity` → `AudacityChain`; `soundgiraffe_com` or
   `sub onsong` → `WindowsComScript`
7. Otherwise → `Unknown`

Unreadable files are classified by extension alone. `CompatKind::as_str()`
returns `ladspa`, `winamp-dsp`, `xmms-effect`, `audacity-chain`, `nyquist`,
`windows-com-script` or `unknown`.

## 7. Skins and playlists

- **`.wsz` / `.zip` skins** (`src/skins.rs`, see [SKINS.md](SKINS.md)): ZIP
  archives read with the `zip` crate (deflate). Entry names are indexed by
  uppercased basename, so subdirectories are flattened. `skin.xml` /
  `skin.ini` supply `<name>`/`name=` and `author` metadata,
  `<color key="..." value="#RRGGBB"/>` declarations, `#RRGGBB` colours from
  lines containing `lcd`/`display` or `text`/`foreground`, and embedded
  `.sgskin`/`.json` palettes; `.BMP` / `.PNG` bitmaps up to 4096×4096 are
  decoded as RGBA (with `NAME.BMP` falling back to `NAME.PNG`), with
  `MAIN.BMP` drawn at up to 620×180 on the classic deck and `EQMAIN.BMP`,
  `PLAYPAUS.BMP`, `POSBAR.BMP` retained in the pack. The palette starts from
  Chrome, so unknown fields keep their defaults; missing bitmaps do not prevent
  loading. This is **palette + main bitmap support, not full
  Winamp skin coordinate/region compositing**. `.sgskin` / `.json` palettes are
  portable to Android via sync (bitmaps are not transferred).
- **`.m3u` / `.m3u8` playlists** (`src/library.rs`, `src/sgpl.rs`):
  `#EXTM3U`, `#PLAYLIST:` and `#EXTINF:` are read/written; relative track paths
  are resolved against the playlist's folder, and audio files not yet in the
  library are tagged and added. Export is lossy for SoundGiraffe-only playlist
  features (mixing directives, rules, advanced overrides), which live in
  `.sgpl`. See [WORKFLOWS.md](WORKFLOWS.md) and [CLI.md](CLI.md).

## 8. Universal `.sgplugin` C ABI v1 (hosted, all three platforms)

`src/plugins.rs` defines `ABI_VERSION = 1`,
`ENTRY_SYMBOL = b"soundgiraffe_plugin_entry\0"` and
`MAX_PLUGIN_OUTPUT = 64 * 1024`. This is SoundGiraffe's own OS-independent
plugin ABI — **not** a foreign ecosystem shim — and is hosted by the CLI and
GUI. Plugins receive a snapshot of library tracks (`SgTrackView`) and write
UTF-8 lines into a caller-owned 64 KiB buffer; the exported entry is:

```c
const SgPluginDescriptor *soundgiraffe_plugin_entry(void);
```

with `SgPluginDescriptor { uint32_t abi_version; const char *name;
const char *version; int (*run)(const SgTrackView *, size_t, uint8_t *, size_t); }`.
Declarative `*.sgplugin` manifests (`action=filter|summary|rename-pattern`) need
no native code. Full struct layout, calling convention (default C `__cdecl` on
32-bit Windows, never `__stdcall`), error codes and build commands are in
[PLUGINS.md](PLUGINS.md) and [PLUGIN-DEVELOPMENT.md](PLUGIN-DEVELOPMENT.md).

## 9. Per-OS compatibility matrix

| Feature | Linux | macOS | Windows | Notes |
| --- | --- | --- | --- | --- |
| LADSPA-style ABI (`libloading`, `ladspa_descriptor`) | **Yes** (`.so`) | **Yes** (`.dylib`) | **Yes** (`.dll`) | Fixed-width `u64` ABI; align `u64` fields to 8 bytes on 32-bit x86 |
| `detect_compat` (all `CompatKind`s) | **Yes** | **Yes** | **Yes** | Content hints first, then extension; 1 MiB scan cap |
| Winamp DSP `probe_winamp_dsp` | Detect only (error mentions Windows/Wine) | Detect only (error mentions Windows/Wine) | **Probe** on Windows host | Full Winamp 2.x DLLs: Windows/Wine + 32-bit x86 DSP ABI; no processing host |
| XMMS `probe_xmms_effect` | **Probe** | Detect only (error mentions Linux) | Detect only (error mentions Linux) | Metadata only; `xmms_plugin_info` presence check only |
| Audacity chain XML + Nyquist headers + `map_effect_to_preset` | **Yes** | **Yes** | **Yes** | Parsing and heuristic preset mapping only |
| Windows COM/VBScript detection / `probe_windows_com_script` | Detect / error | Detect / error | Detect / error | Execution requires a Windows COM automation host (`SDB`), Windows or Wine |
| `.wsz` / `.zip` skins, `.sgskin` palettes | **Yes** | **Yes** | **Yes** | Palette + `MAIN.BMP`; no region compositing |
| `.m3u` / `.m3u8` import/export | **Yes** | **Yes** | **Yes** | Relative paths resolved against playlist folder |
| `.sgplugin` manifests + native C ABI v1 | **Yes** | **Yes** | **Yes** | `soundgiraffe_plugin_entry`; architecture must match host |

## 10. Concrete build and load commands

Run from the repository root. Build the host with `cargo build --locked`
(`target/debug/soundgiraffe`) or use `cargo run --locked -- <args>`.

### Build the LADSPA-style example

Linux (GCC/Clang):

```sh
cc -std=c11 -fPIC -shared -O2 examples/plugins/gain_ladspa.c -o examples/plugins/libgain_ladspa.so
nm -D examples/plugins/libgain_ladspa.so | grep ladspa_descriptor
```

macOS (Xcode Command Line Tools):

```sh
clang -std=c11 -fPIC -dynamiclib -O2 examples/plugins/gain_ladspa.c -o examples/plugins/libgain_ladspa.dylib
nm -gU examples/plugins/libgain_ladspa.dylib | grep ladspa_descriptor
```

Windows, MinGW-w64 / MSYS:

```sh
gcc -std=c11 -shared -O2 examples/plugins/gain_ladspa.c -o examples/plugins/gain_ladspa.dll
```

Windows, MSVC developer prompt:

```bat
cl /LD /O2 /utf-8 examples\plugins\gain_ladspa.c /Fe:examples\plugins\gain_ladspa.dll
dumpbin /EXPORTS examples\plugins\gain_ladspa.dll | findstr ladspa_descriptor
```

All example libraries (including the `.sgplugin` ABI v1 `hello.c` and Rust
`cdylib`) can also be built and installed to a chosen plugin directory:

```sh
SG_PLUGIN_DIR=/tmp/opencode/sg-local-plugins sh examples/plugins/build.sh
```

`build.sh` writes `libgain_ladspa.<ext>` (or `gain_ladspa.dll` on Windows) into
that directory, but does **not** write a `*.sgplugin` manifest for it: LADSPA
plugins are loaded by `src/compat.rs`, not by `--run-plugin`.

### Load and run through the Rust API (`src/compat.rs`)

```rust,ignore
use soundgiraffe::compat::{AudacityChain, LadspaPlugin, map_effect_to_preset};
use std::path::Path;

let path = Path::new("examples/plugins/libgain_ladspa.so"); // .dylib / .dll on other OSes
for info in LadspaPlugin::list(path)? {
    println!("{}: {} ports", info.label, info.ports.len());
}
let plugin = LadspaPlugin::load(path)?;
let mut inst = plugin.instantiate(0, 44_100)?;  // descriptor index, sample rate
inst.set_control(2, 0.5)?;                      // "Gain" control port
let mut out = vec![0.0_f32; 4096];
inst.process(&vec![0.25_f32; 4096], &mut out);

let chain = AudacityChain::parse(r#"<chain><effect name="Compressor"/></chain>"#);
assert_eq!(map_effect_to_preset(&chain.effects[0]), Some("Broadcast Loudness"));
```

`tests/compat.rs` exercises `detect_compat`, `LadspaPlugin::load/list`,
`LadspaInstance::set_control`/`process`, `AudacityChain::parse`,
`NyquistHeader::parse`, `map_effect_to_preset` and the platform-gated
`probe_*` error messages:

```sh
cargo test --locked --test compat
```

`soundgiraffe::compat` (and this test) requires `pub mod compat;` in
`src/lib.rs`; if the module is not declared there yet, add it before running
the test.

### Load skins, playlists and `.sgplugin` plugins via the CLI/GUI

```sh
# Skins (.wsz/.zip/.sgskin/.json or skin directory)
./target/debug/soundgiraffe --list-skins
./target/debug/soundgiraffe /path/to/skin.wsz

# M3U playlists
./target/debug/soundgiraffe --import-playlist /path/to/list.m3u
./target/debug/soundgiraffe --export-m3u "My Playlist" --out /tmp/opencode/out.m3u

# Universal C ABI v1 plugins (declarative + native manifests)
./target/debug/soundgiraffe --list-plugins --plugin-dir /tmp/opencode/sg-local-plugins
./target/debug/soundgiraffe --plugin-dir /tmp/opencode/sg-local-plugins --run-plugin "Hello Native"
```

In the GUI, **Settings → Skin → Load .wsz / .sgskin…** loads a skin archive,
the classic **PL** window has **Load M3U** / **Save M3U**, and the **Plugins**
view has **Load Plugin Directory…** and **Load Native Plugin…** (ABI v1 only).

## 11. Limitations to keep in mind

- Only the simplified LADSPA-style ABI is hosted; upstream `ladspa.h` binaries
  are not binary compatible and must be rebuilt against the layout in
  `src/compat.rs` / `examples/plugins/gain_ladspa.c`.
- Winamp DSP, XMMS effect, Audacity chain, Nyquist and Windows COM script
  support is detection, metadata probing or name-to-preset mapping — **none of
  those foreign plugin formats execute**.
- Audacity/Nyquist preset mapping is keyword-based and discards control values;
  an unrecognised name returns `None` and is not loaded.
- `.wsz`/`.zip` skin support is palette + `MAIN.BMP`-level; skins relying on
  per-control bitmap coordinates or region masks will not render faithfully.
- Foreign-format loaders are not yet exposed as CLI commands or GUI import
  actions; use the `soundgiraffe::compat` Rust API until they are wired up.
