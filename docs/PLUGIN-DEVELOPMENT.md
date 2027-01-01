# Developing SoundGiraffe plugins

Practical guide for extending SoundGiraffe with declarative `*.sgplugin`
manifests and native C/C++ or Rust shared libraries. For the feature overview
and the built-in Rust plugin trait, see [PLUGINS.md](PLUGINS.md). For external
plugin formats (LADSPA, Winamp DSP, XMMS, Audacity chains, Nyquist), see
`docs/PLUGIN-COMPATIBILITY.md`.

Native plugins need **only the ABI v1 header or the small Rust API crate** —
you do not need the SoundGiraffe application sources to compile a plugin:

| Language | API entry point | Complete example |
| --- | --- | --- |
| C / C++ | [`include/soundgiraffe_plugin.h`](../include/soundgiraffe_plugin.h) | [`examples/plugins/hello.c`](../examples/plugins/hello.c) |
| Rust | [`crates/sg-plugin-api`](../crates/sg-plugin-api/Cargo.toml) (`plugin_entry!` macro) | [`examples/plugins/rust-plugin`](../examples/plugins/rust-plugin/Cargo.toml) |

The same entry points are summarised in [`include/README.md`](../include/README.md),
and [`examples/plugins/build.sh`](../examples/plugins/build.sh) builds all the
example plugins for the current platform.

## Choose a plugin kind

| Kind | Deliverable | Use when |
| --- | --- | --- |
| Declarative | one `*.sgplugin` file | Filtering, library summaries, rename previews; no native code, identical on all platforms |
| Native | `*.sgplugin` + `.so` / `.dylib` / `.dll` | Custom logic over the track snapshot, compiled in C, C++ or Rust (or any language with a C ABI) |

Both kinds receive a snapshot of the library tracks and emit UTF-8 lines. The
host prefixes each line with `[<name>]` and formats failures as
`[<name>] error: ...`, so **do not** prefix output lines yourself.

Other, non-ABI-v1 plugin formats are documented in
`docs/PLUGIN-COMPATIBILITY.md`.

## Declarative manifests

A `*.sgplugin` file is UTF-8 text with one `key=value` per line. Blank lines and
lines beginning with `#` are ignored; whitespace around keys and values is
trimmed; repeated keys keep the last value; lines without `=` and unknown keys
are ignored. CRLF is tolerated.

| Key | Meaning |
| --- | --- |
| `name` | Display name used in logs, `--list-plugins` and `--run-plugin NAME`. Defaults to `unnamed`. |
| `kind` | `declarative` or `native`. Anything else logs `unknown kind` and is not loaded. |
| `enabled` | Omitted or any value other than `0` / `false` enables the plugin; exact `0` or `false` disables it. |
| `action` | Declarative only: `filter`, `summary`, `rename-pattern`. |
| `value` | Declarative only: argument for `action`. |
| `entry` | Native only: library path relative to the directory containing the manifest. |
| `version` | Informational for declarative manifests; native plugins take their version from `SgPluginDescriptor.version`. |

Declarative actions:

| `action` | `value` | Output |
| --- | --- | --- |
| `filter` | case-insensitive substring | `[<name>] N of M tracks match '<value>'` over title, artist, album, genre and path |
| `summary` | unused | `[<name>] N tracks, A artists, <duration>, T rated 4+` |
| `rename-pattern` | template such as `<Artist>/<Album>/<Track> - <Title>` | up to five example paths from `Library::organize_path` |

Example (`examples/plugins/hello.sgplugin` pattern):

```ini
# Library summary, portable across Linux, macOS and Windows
name=Library Summary
kind=declarative
action=summary
value=
enabled=1
```

## Native plugin APIs (header-only / API-only)

### C and C++: `include/soundgiraffe_plugin.h`

The header is self-contained and defines `SG_PLUGIN_ABI_VERSION` (`1u`),
`SG_PLUGIN_MAX_OUTPUT` (`65536u`), `SG_EXPORT`, `sg_track_view`,
`sg_plugin_run_fn`, `sg_plugin_descriptor`, the `soundgiraffe_plugin_entry`
prototype, and the bounded line writer `sg_plugin_emit()`. It wraps its
declarations in `extern "C"` for C++ and needs no other SoundGiraffe files.

```c
#include "soundgiraffe_plugin.h"

static int my_run(const sg_track_view *tracks, size_t count,
                  uint8_t *out_buf, size_t cap)
{
    size_t used = 0;
    if (!sg_plugin_emit(out_buf, cap, &used, "hello from my plugin")) {
        return -2;
    }
    return (int)used;
}

static const sg_plugin_descriptor descriptor = {
    SG_PLUGIN_ABI_VERSION,
    "My Plugin",
    "0.1.0",
    my_run,
};

SG_EXPORT const sg_plugin_descriptor *soundgiraffe_plugin_entry(void)
{
    return &descriptor;
}
```

`sg_plugin_emit(buf, cap, &offset, line)` returns `1` on success and `0` if the
buffer has no room for another line, NUL-terminating on success. It truncates a
line to the remaining space rather than reporting overflow, so check truncation
and UTF-8 character boundaries yourself and return a negative `int` when the
output does not fit.

Compile from the repository root with `-Iinclude`, for example:

```sh
cc -std=c11 -fPIC -shared -O2 -Iinclude my_plugin.c -o my_plugin.so
```

[`examples/plugins/hello.c`](../examples/plugins/hello.c) is a complete,
single-file C implementation of the same ABI v1. It declares equivalent
`SgTrackView` / `SgPluginDescriptor` typedefs and its own `SG_EXPORT` macro
instead of including the header, so it also builds without an include path;
its manifest is
[`examples/plugins/hello-native.sgplugin`](../examples/plugins/hello-native.sgplugin).

### Rust: `crates/sg-plugin-api`

`sg-plugin-api` is a `#![no_std]` crate exporting `ABI_VERSION` (`1`),
`MAX_PLUGIN_OUTPUT` (`65536`), `#[repr(C)]` `SgTrackView` and
`SgPluginDescriptor`, `SgPluginRunFn`, the `plugin_entry!` macro, and the
helpers `emit_line()`, `field()` and `track_slice()`. Add it as a path
dependency of a `cdylib` crate:

```toml
[lib]
name = "rust_example"
crate-type = ["cdylib"]

[dependencies]
sg-plugin-api = { path = "../../../crates/sg-plugin-api" }
```

```rust
use std::ffi::c_int;
use sg_plugin_api::{emit_line, plugin_entry, track_slice, SgTrackView};

unsafe extern "C" fn my_run(
    tracks: *const SgTrackView,
    count: usize,
    out_buf: *mut u8,
    cap: usize,
) -> c_int {
    if out_buf.is_null() || cap == 0 || (count > 0 && tracks.is_null()) {
        return -1;
    }
    let rated = unsafe { track_slice(tracks, count) }
        .iter()
        .filter(|t| t.rating >= 4)
        .count();
    let out = unsafe { std::slice::from_raw_parts_mut(out_buf, cap) };
    let mut used = unsafe { emit_line(out, 0, "hello from my Rust plugin") };
    let summary = format!("{count} track(s), {rated} rated 4+");
    used = unsafe { emit_line(out, used, &summary) };
    used as c_int
}

plugin_entry!(b"My Plugin\0", b"0.1.0\0", my_run);
```

`plugin_entry!(NAME, VERSION, RUN)` takes NUL-terminated byte string literals
and defines a `static SG_DESCRIPTOR` with `abi_version = ABI_VERSION`,
`run: Some(RUN)`, and `#[no_mangle] pub extern "C" fn soundgiraffe_plugin_entry()`.
`RUN` must match `SgPluginRunFn` (`unsafe extern "C" fn` returning `c_int`).
`emit_line(buf, offset, line)` is bounded by `buf.len()` and returns the new
byte offset; like `sg_plugin_emit()` it truncates by bytes, so check the
returned offset and UTF-8 boundaries and return a negative `c_int` on overflow.
`field(ptr)` reads a borrowed track field as `&str` (empty on `NULL` or invalid
UTF-8), and `track_slice(tracks, count)` builds a slice for the duration of
`run`.

[`examples/plugins/rust-plugin`](../examples/plugins/rust-plugin/Cargo.toml) is
a standalone `cdylib` crate (`sg-example-plugin`, library name `rust_example`)
that implements ABI v1 directly with its own `#[repr(C)]` structs and
`#[no_mangle]` entry symbol. It needs only its own `Cargo.toml` and
[`src/lib.rs`](../examples/plugins/rust-plugin/src/lib.rs); new Rust plugins can
use `sg-plugin-api` and `plugin_entry!` instead of repeating those definitions.

### Build all examples: `examples/plugins/build.sh`

From the repository root (Linux, macOS and Windows MSYS/MinGW):

```sh
sh examples/plugins/build.sh
```

The script detects the OS extension (`.so`, `.dylib`, `.dll`) and C compiler
(`CC`, `cc`, `clang`, `gcc`, `cl`), compiles `hello.c` and `gain_ladspa.c`,
builds the Rust `cdylib` if `cargo` is available, writes matching native
manifests, copies the results into the plugin directory, and prints the
`--list-plugins` and `--run-plugin` commands for verification. Override its
defaults with `CC` (C compiler), `SG_BUILD_DIR` (build output, default
`examples/plugins/build`) and `SG_PLUGIN_DIR` (installation directory, default
`$HOME/.config/soundgiraffe/plugins` on Linux/macOS or
`%APPDATA%\soundgiraffe\plugins` on Windows). See
[`examples/plugins/README.md`](../examples/plugins/README.md) for more details;
the `gain_ladspa.c` example is an external audio format, covered in
`docs/PLUGIN-COMPATIBILITY.md`.

## Native ABI version 1

Defined in `src/plugins.rs` (`ABI_VERSION = 1`, `ENTRY_SYMBOL =
"soundgiraffe_plugin_entry"` and `MAX_PLUGIN_OUTPUT = 64 * 1024`, 65536 bytes),
and exposed to plugin authors by
[`include/soundgiraffe_plugin.h`](../include/soundgiraffe_plugin.h)
(`SG_PLUGIN_ABI_VERSION`, `SG_PLUGIN_MAX_OUTPUT`) and
[`crates/sg-plugin-api`](../crates/sg-plugin-api/src/lib.rs) (`ABI_VERSION`,
`MAX_PLUGIN_OUTPUT`). The host loads the shared library with `libloading`,
resolves the entry symbol and checks `abi_version` before calling `run`.

### Struct layout

Both structs are `#[repr(C)]` in Rust; declare the same field order in C using
`<stdint.h>` and `<stddef.h>` (see `examples/plugins/hello.c`, or include
`include/soundgiraffe_plugin.h` which provides `sg_track_view`,
`sg_plugin_descriptor` and `sg_plugin_run_fn` with the identical layout). Do not
reorder, pack or insert fields — changing the layout requires a new
`abi_version`.

```c
#define SG_ABI_VERSION 1

typedef struct SgTrackView {
    const char *path;   /* NUL-terminated UTF-8 */
    const char *title;
    const char *artist;
    const char *album;
    const char *genre;
    uint8_t rating;     /* 0..=5 */
} SgTrackView;

typedef int (*SgRunFn)(const SgTrackView *tracks, size_t count,
                       uint8_t *out_buf, size_t cap);

typedef struct SgPluginDescriptor {
    uint32_t abi_version;   /* must be 1 */
    const char *name;       /* NUL-terminated UTF-8; NULL -> "unnamed" */
    const char *version;    /* NUL-terminated UTF-8; NULL -> "" */
    SgRunFn run;            /* NULL -> "plugin has no run callback" */
} SgPluginDescriptor;
```

| Struct | Field | C type | Rust type | Notes |
| --- | --- | --- | --- | --- |
| `SgPluginDescriptor` | `abi_version` | `uint32_t` | `u32` | offset 0; compared against `1` |
| | `name` | `const char *` | `*const c_char` | static NUL-terminated UTF-8, or `NULL` |
| | `version` | `const char *` | `*const c_char` | static NUL-terminated UTF-8, or `NULL` |
| | `run` | `SgRunFn` | `Option<unsafe extern "C" fn(...) -> c_int>` | plain C function pointer; `NULL` disables execution |
| `SgTrackView` | `path`, `title`, `artist`, `album`, `genre` | `const char *` | `*const c_char` | NUL-terminated UTF-8, valid during the `run` call |
| | `rating` | `uint8_t` | `u8` | 0..=5; trailing padding is compiler-chosen |

Natural C layout and alignment (no packing):

| Target pointer width | `SgPluginDescriptor` | `SgTrackView` |
| --- | --- | --- |
| 64-bit | 32 bytes, align 8 (`run` at offset 24) | 48 bytes, align 8 (`rating` at offset 40) |
| 32-bit | 16 bytes, align 4 (`run` at offset 12) | 24 bytes, align 4 (`rating` at offset 20) |

`size_t` is pointer-width; the callback's return type is a 32-bit signed
`int` (`c_int`) on all supported targets. Rust's `Option<extern "C" fn>` has
the same representation as a non-null C function pointer, so a plain `SgRunFn`
in C matches it exactly.

### Entry symbol

```c
#if defined(_WIN32)
#define SG_EXPORT __declspec(dllexport)
#else
#define SG_EXPORT __attribute__((visibility("default")))
#endif

SG_EXPORT const SgPluginDescriptor *soundgiraffe_plugin_entry(void);
```

`include/soundgiraffe_plugin.h` provides this `SG_EXPORT` macro and prototype;
`plugin_entry!` in `crates/sg-plugin-api` emits the `#[no_mangle]` Rust
equivalent. The host calls `unsafe extern "C" fn() -> *const SgPluginDescriptor`:
no arguments, C linkage, returning a pointer to a **static** descriptor whose
`name`, `version` and `run` remain valid until the library is unloaded. A
stack-local descriptor or a `NULL` return is rejected. `desc.run` may be `NULL`
(the library loads, but running it fails); the descriptor pointer itself must
be non-NULL.

### Calling convention and library format

Rust declares the entry and `run` with `extern "C"`, so the plugin must use the
platform's default C calling convention (no C++ name mangling, no `__stdcall`).

| Platform | Extension | Build | Calling convention |
| --- | --- | --- | --- |
| Linux (x86_64, aarch64) | `.so` | `cc -fPIC -shared` | SysV AMD64 / AAPCS64 C ABI |
| macOS (x86_64, arm64) | `.dylib` | `clang -fPIC -dynamiclib` | SysV AMD64 / AAPCS64 C ABI |
| Windows x64 | `.dll` | `cl /LD` | Microsoft x64 C ABI |
| Windows x86 | `.dll` | `cl /LD` | `__cdecl` (the `cl` default; Rust `extern "C"` is `cdecl`, **not** `stdcall`) |

Do not pass `/Gz` or declare the entry/`run` as `__stdcall` on 32-bit Windows;
that would mismatch `extern "C"` and corrupt the stack. Build the plugin for the
same architecture as the SoundGiraffe executable (a 32-bit DLL cannot load into
a 64-bit host).

### The `run` callback and the caller-owned 64 KiB buffer

```c
int my_run(const SgTrackView *tracks, size_t count,
           uint8_t *out_buf, size_t cap);
```

- `tracks` points to `count` contiguous `SgTrackView` values. The array and
  every string pointer in it belong to the host and are valid only until `run`
  returns; handle `count == 0` and guard `count > 0 && tracks == NULL` as in
  `examples/plugins/hello.c`. Host-owned strings are never `NULL` (interior NUL
  bytes are replaced with empty strings), but the `char *` fields are not
  writable.
- `out_buf` is allocated and owned by the **host**, `cap` bytes long (65536 for
  ABI v1). Write UTF-8 lines into it and return the number of bytes written
  (`0`..=`cap`). NUL termination is not required; the host uses the returned
  length, not `strlen`. Check `cap` on every write and return a negative `int`
  if the output does not fit. `sg_plugin_emit()` in the C header and
  `sg_plugin_api::emit_line()` in the Rust crate are bounded helpers for this
  buffer.
- The host decodes `out_buf[0..written]` with `from_utf8_lossy` (invalid UTF-8
  becomes U+FFFD), splits into lines, and prefixes each with `[<name>] `.
  Keep each line valid UTF-8; do not split a multibyte character at the buffer
  limit.
- Never return a pointer to a plugin-allocated buffer and never free `out_buf`
  or `tracks`: allocator and C runtime differences between host and plugin are
  exactly what this buffer design avoids.

`examples/plugins/hello.c` shows the safe pattern with `append_line()` using
`snprintf(out + *used, cap - *used, ...)` and checking `n < 0 || (size_t)n >=
cap - *used` before advancing `*used`.

### Error codes and host diagnostics

ABI v1 has **no named negative error-code enum**: any negative `int` returned
by `run` means failure, and the host reports the exact value as
`native plugin '<name>' returned <N>`. Plugins may therefore use their own
negative codes for debugging, for example:

| Return | Suggested meaning |
| --- | --- |
| `0` or positive `<= cap` | success; number of UTF-8 bytes written |
| `-1` | invalid arguments (`cap == 0`, `count > 0 && tracks == NULL`) |
| `-2` | output exceeds `cap` |
| `-3` | plugin-internal failure |

Host-reported errors follow these conditions (`src/plugins.rs`):

| Condition | Message / effect |
| --- | --- |
| Entry symbol missing | `<path>: missing soundgiraffe_plugin_entry: ...`; plugin skipped |
| Entry returns `NULL` | `<path>: plugin entry returned null`; plugin skipped |
| `abi_version != 1` | `<path>: ABI version <N> (expected 1)`; plugin skipped |
| `desc.run == NULL` | loads successfully; running reports `plugin has no run callback` |
| `run` returns `< 0` | `native plugin '<name>' returned <N>`; output discarded |
| `run` returns `> cap` | silently clamped to `cap` bytes (avoid this; check bounds) |
| Manifest `entry` cannot be loaded | `[Plugin] <manifest path>: <error>`; plugin skipped |

CLI exit statuses for `--run-plugin`: `0` success, `2` missing `--run-plugin
NAME` (usage error), `3` failed load/run or unreadable `FILE`. `--list-plugins`
returns `0` and prints `[Plugin] ...` load messages for any manifest that failed.

## Manual build commands

Run from the repository root. Replace `hello.c` and `hello_plugin.*` with your
own source and output name, and match the `entry` key in your `.sgplugin` file.
For the automated cross-platform path, use
[`examples/plugins/build.sh`](../examples/plugins/build.sh) as described above.

### C / C++

Include `include/soundgiraffe_plugin.h` with `-Iinclude` (or `/Iinclude` on
MSVC). `examples/plugins/hello.c` is self-contained, so the `-I` flag is
optional for that example.

Linux (GCC / Clang):

```sh
cc -std=c11 -fPIC -shared -O2 -Wall -Wextra -Iinclude \
   examples/plugins/hello.c -o examples/plugins/hello_plugin.so
# or: clang -std=c11 -fPIC -shared -O2 ...
```

macOS (Xcode Command Line Tools):

```sh
clang -std=c11 -fPIC -dynamiclib -O2 -Wall -Wextra -Iinclude \
      examples/plugins/hello.c -o examples/plugins/hello_plugin.dylib
```

Windows, MSVC developer prompt (default `__cdecl`; do not use `/Gz`):

```bat
cl /LD /O2 /W4 /Iinclude examples\plugins\hello.c /Fe:examples\plugins\hello_plugin.dll
```

Windows, MinGW-w64 / GCC:

```sh
gcc -std=c11 -shared -O2 -Wall -Wextra -Iinclude \
    examples/plugins/hello.c -o examples/plugins/hello_plugin.dll
```

For a non-ASCII source literal on MSVC, add `/utf-8` so string literals are
encoded as UTF-8. Optionally add `-fvisibility=hidden` on Linux/macOS so only
`SG_EXPORT`-annotated symbols are exported. Confirm the symbol is exported:

```sh
nm -D examples/plugins/hello_plugin.so | grep soundgiraffe_plugin_entry  # Linux
nm -gU examples/plugins/hello_plugin.dylib | grep soundgiraffe_plugin_entry  # macOS
dumpbin /EXPORTS examples\plugins\hello_plugin.dll | findstr soundgiraffe_plugin_entry  # Windows
```

### Rust

From `examples/plugins/rust-plugin` (or any `cdylib` crate that depends on
`crates/sg-plugin-api`):

```sh
cd examples/plugins/rust-plugin
cargo build --release
```

The artifact is `target/release/librust_example.so` on Linux,
`target/release/librust_example.dylib` on macOS, or
`target/release/rust_example.dll` on Windows. Copy it beside a native manifest
with `entry=rust_example.<ext>` (or use
[`examples/plugins/build.sh`](../examples/plugins/build.sh) to do this for you).

## Installing into `<config>/plugins`

On startup the host scans, in order:

1. `<config_dir>/plugins`
2. `<executable directory>/plugins`
3. `./plugins` (relative to the working directory)

`SG_CONFIG_DIR` overrides `<config_dir>` on every OS; otherwise it is
`$XDG_CONFIG_HOME/soundgiraffe` (falling back to `~/.soundgiraffe` when
`XDG_CONFIG_HOME` is unset), `%APPDATA%\soundgiraffe` on Windows, and
`~/Library/Application Support/soundgiraffe` on macOS. See
[INSTALL.md](INSTALL.md#configuration-and-data-paths) and
[README.md](../README.md#data-locations).

Manifests are sorted by path before loading, and a native manifest's `entry` is
resolved relative to the directory containing the manifest. Put the library
beside its manifest:

```sh
mkdir -p "$HOME/.soundgiraffe/plugins"
cp examples/plugins/hello_plugin.so "$HOME/.soundgiraffe/plugins/"
cp examples/plugins/hello-native.sgplugin "$HOME/.soundgiraffe/plugins/"
```

Edit `entry=` in the copied manifest to the library built for your OS
(`hello_plugin.so`, `hello_plugin.dylib` or `hello_plugin.dll`). During
development you can skip installation and point the host at the example folder:

```sh
soundgiraffe --plugin-dir examples/plugins   # GUI launch with that folder loaded
```

`--plugin-dir DIR` may be repeated; GUI users can also add `plugin_dir` lines
to `settings.txt`, use **Load Plugin Directory…**, or load a single shared
library directly with **Load Native Plugin…** (which reads the descriptor
without a manifest).

## Debugging with `--list-plugins` and `--run-plugin`

Build the desktop binary first (`cargo build` produces
`target/debug/soundgiraffe`; `cargo run -- <args>` works too). Native plugins
themselves do not need that build — only a host to load them.

List discovered plugins, versions, kinds and enabled state:

```sh
./target/debug/soundgiraffe --list-plugins --plugin-dir examples/plugins
```

`--list-plugins` prints `[Plugin] ...` load/diagnostic messages first, then one
tab-separated record per loaded plugin: `name<TAB>version<TAB>kind<TAB>enabled`.
A missing symbol, ABI mismatch or bad manifest path shows up in the load
messages while the command still exits `0`. Pass extra directories with
`--plugin-dir DIR` (the CLI parser uses `--plugin-dir` rather than a trailing
positional directory for these flags).

Run one plugin headlessly, either over the saved library database or over a
single audio file:

```sh
./target/debug/soundgiraffe --plugin-dir examples/plugins --run-plugin "Hello Native"
./target/debug/soundgiraffe --plugin-dir examples/plugins --run-plugin "Hello Native" /path/to/track.mp3
./target/debug/soundgiraffe --plugin-dir examples/plugins --run-plugin "Rust Example"
```

Put `--plugin-dir` **before** `--run-plugin NAME`: the `--run-plugin` parser
treats the first non-flag argument after `NAME` as a `FILE`, so a following
`--plugin-dir DIR` would be mistaken for that file. Load messages and errors go
to stderr, plugin output lines to stdout. For `examples/plugins/hello.c` over a
three-track library with two tracks rated 4+, the output is:

```text
[Hello Native] hello from the native C plugin
[Hello Native] 3 track(s), 2 rated 4+
```

| Symptom | Likely cause |
| --- | --- |
| `missing soundgiraffe_plugin_entry` | Wrong export macro, hidden visibility, C++ mangling, or wrong extension/architecture |
| `ABI version N (expected 1)` | `abi_version` not set to `1`, or struct layout from a different ABI draft |
| `plugin entry returned null` | Entry returned `NULL` or pointer to freed/stack memory |
| `plugin has no run callback` | `descriptor.run` is `NULL` |
| `native plugin '...' returned -N` | `run` hit its own argument or bounds check (see error codes above) |
| Truncated or garbled lines | Output exceeded 64 KiB, invalid UTF-8, or `snprintf` truncation unchecked |
| Crash on load or first call | Calling convention mismatch (`__stdcall`), 32/64-bit mismatch, or missing runtime DLL |

In the GUI, the **Plugins** view lists loaded plugins with checkboxes and
**Run** buttons, and **Run All Plugins** appends output to the Output pane.

## Cross-platform ABI safety checklist

- [ ] Build from [`include/soundgiraffe_plugin.h`](../include/soundgiraffe_plugin.h)
      or [`crates/sg-plugin-api`](../crates/sg-plugin-api/Cargo.toml) — no
      SoundGiraffe application sources are required.
- [ ] Export **only** `soundgiraffe_plugin_entry` with C linkage
      (`SG_EXPORT` / `__declspec(dllexport)` on Windows,
      `__attribute__((visibility("default")))` on Linux/macOS, or
      `plugin_entry!` in Rust); no C++ mangling, no `__stdcall` / `/Gz`.
- [ ] Return a `static const SgPluginDescriptor` with `abi_version = 1`,
      static `name`/`version` strings and a non-NULL `run` function pointer.
- [ ] Match `#[repr(C)]` field order and types exactly: `uint32_t`, `const
      char *`, `SgRunFn` (function pointer), `uint8_t`, `size_t`, `int`. Never
      pack or reorder the structs; check the size/alignment table above on both
      32-bit and 64-bit builds.
- [ ] **No CRT heap allocations returned to the host**: never return a
      `malloc`/`new`/`CoTaskMemAlloc` buffer, and never `free`/`delete`/`HeapFree`
      `out_buf` or anything in `tracks`. Host and plugin may use different C
      runtimes; allocate and free only plugin-private memory within `run`.
- [ ] Treat all `SgTrackView` pointers and strings as **borrowed for the
      duration of `run` only**; copy any values needed afterward.
- [ ] **UTF-8 strings everywhere**: descriptor `name`/`version`, all track
      fields and all output bytes. Do not rely on the Windows ANSI code page;
      use `/utf-8` with MSVC for non-ASCII literals. The host decodes invalid
      UTF-8 lossily, and each output line must stay valid UTF-8.
- [ ] Respect the **caller-owned 64 KiB output buffer**: bound every write by
      `cap`, check truncation from `snprintf`, `sg_plugin_emit()` or
      `emit_line()`, never write past `cap`, return the byte count (not a NUL
      terminator) or a negative error code.
- [ ] **Alignment**: `out_buf` is `uint8_t`-aligned only — do not cast it to a
      type requiring stricter alignment or use unaligned SIMD stores; the host's
      `SgTrackView` array is naturally pointer-aligned, so no packed loads.
- [ ] Avoid unsynchronized mutable global state: `run` can be invoked repeatedly
      (GUI Run All, per-row Run, `--run-plugin`) and there is no native `init`
      hook.
- [ ] Ship the platform's extension (`.so`, `.dylib`, `.dll`) matching the
      manifest `entry`, built for the host's architecture, and verify export
      plus load with `--list-plugins` and `--run-plugin` on each target OS.

## Other plugin formats

Native ABI v1 plugins are the only shared libraries loaded by `--run-plugin`.
LADSPA, Winamp DSP, XMMS, Audacity chains and Nyquist plug-ins follow their own
formats and loading paths; see `docs/PLUGIN-COMPATIBILITY.md`.
