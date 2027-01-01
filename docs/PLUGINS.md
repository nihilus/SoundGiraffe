# Plugins

SoundGiraffe has three plugin kinds, all hosted by `src/plugins.rs`:

1. **Built-in Rust plugins** — compiled into the binary.
2. **Declarative `*.sgplugin` manifests** — plain `key=value` files with no native code, portable across Linux, Windows and macOS.
3. **Native shared libraries** — `.so` on Linux, `.dylib` on macOS, `.dll` on Windows, loaded through a versioned C ABI.

Plugins receive a snapshot of the library tracks and return UTF-8 lines of output. The host prefixes each line with `[<plugin name>]` and prints errors as `[<plugin name>] error: ...`.

## Where plugins are loaded from

On startup the host scans these directories in order (see `default_plugin_dirs()`):

1. `<config_dir>/plugins` (see [README](../README.md#data-locations) for `<config_dir>`; override with `SG_CONFIG_DIR`)
2. `<executable directory>/plugins`
3. `./plugins` relative to the working directory

Additional directories can be added with `--plugin-dir DIR` on the CLI or from the GUI's Plugins view ("Load Plugin Directory…"). Manifests are sorted by path before loading. A native plugin's `entry` path is resolved relative to the directory containing its manifest.

## Built-in Rust plugins

Registered by `PluginHost::new()` and always enabled (kind `rust`):

| Name | Behaviour |
| --- | --- |
| `Auto-Tag from Filename` | Finds tracks with empty artist and title whose filename stem contains `Artist - Title`, reports up to five examples and the total count. |
| `Top Rated Report` | Lists up to 10 tracks rated 4 or 5, sorted by rating then title, or `no tracks rated 4 or 5`. |

Rust plugins implement `SoundGiraffePlugin`:

```rust
pub trait SoundGiraffePlugin: Send {
    fn wanted_name(&self) -> &'static str;
    fn version(&self) -> &'static str { "0.1.0" }
    fn init(&mut self) -> Vec<String> { Vec::new() }
    fn run(&mut self, tracks: &[Track]) -> Result<Vec<String>, String>;
}
```

`init()` runs once over enabled Rust plugins; `run()` is invoked by `run_all()` or `run_named()`.

## `*.sgplugin` manifest format

A manifest is a UTF-8 text file with one `key=value` per line. Blank lines and lines starting with `#` are ignored; whitespace around keys and values is trimmed. Repeated keys keep the last value. Unknown keys are ignored.

| Key | Meaning |
| --- | --- |
| `name` | Display name used in logs, `--list-plugins` and `--run-plugin NAME`. Defaults to `unnamed`. |
| `version` | Version shown by `--list-plugins`. Defaults to empty for declarative manifests; native plugins take their version from `SgPluginDescriptor.version`. |
| `kind` | `declarative` or `native`. Any other value logs `unknown kind`. |
| `enabled` | `1`/`true`/`yes`/`on` (default) or `0`/`false` to disable. Applies to both declarative and native manifests. |
| `action` | Declarative only: `filter`, `summary` or `rename-pattern`. |
| `value` | Declarative only: argument for `action`. |
| `entry` | Native only: path to the shared library, relative to the manifest's directory. |

### Declarative actions

| `action` | `value` | Output |
| --- | --- | --- |
| `filter` | case-insensitive substring | `[<name>] N of M tracks match '<value>'` — matches title, artist, album, genre or path via `Track::matches`. |
| `summary` | unused | `[<name>] N tracks, A artists, <duration>, T rated 4+`. |
| `rename-pattern` | `<Artist>/<Album>/<Track> - <Title>`-style template | Up to five example paths produced by `Library::organize_path` (the same templates used by Organize Files). |

Example (`examples/plugins/hello.sgplugin`):

```ini
name=Hello Declarative
kind=declarative
action=summary
value=
enabled=1
```

### Native manifest example

```ini
name=Hello Native
kind=native
entry=libhello_plugin.so
enabled=1
```

Use `hello_plugin.so` on macOS and `hello_plugin.dll` on Windows, matching `std::env::consts::DLL_EXTENSION`. A manifest whose `entry` cannot be loaded produces a `[Plugin] <path>: <error>` message and is skipped.

## Native C ABI (version 1)

`src/plugins.rs` defines `ABI_VERSION = 1`, `ENTRY_SYMBOL = b"soundgiraffe_plugin_entry\0"` and `MAX_PLUGIN_OUTPUT = 64 * 1024`. The host loads the library with `libloading`, resolves `soundgiraffe_plugin_entry`, and checks `abi_version` before calling `run`.

```c
#define ABI_VERSION 1

typedef struct SgTrackView {
    const char *path;   /* NUL-terminated UTF-8 */
    const char *title;
    const char *artist;
    const char *album;
    const char *genre;
    uint8_t rating;     /* 0..=5 */
} SgTrackView;

typedef int (*SgRunFn)(const SgTrackView *tracks,
                       size_t count,
                       uint8_t *out_buf,
                       size_t cap);

typedef struct SgPluginDescriptor {
    uint32_t abi_version;   /* must equal ABI_VERSION (1) */
    const char *name;       /* NUL-terminated UTF-8; NULL -> "unnamed" */
    const char *version;    /* NUL-terminated UTF-8; NULL -> "" */
    SgRunFn run;            /* NULL -> "plugin has no run callback" */
} SgPluginDescriptor;

/* Exported symbol, "C" linkage: */
const SgPluginDescriptor *soundgiraffe_plugin_entry(void);
```

Rules:

- The descriptor and every string it points to must have static lifetime (valid until the library is unloaded).
- `run` receives an array of `count` `SgTrackView` values whose string pointers are valid for the duration of the call. Host-owned string buffers are freed after `run` returns, so do not retain those pointers.
- `out_buf` is a **caller-owned** buffer of `cap` bytes (`MAX_PLUGIN_OUTPUT`, 64 KiB). Write UTF-8 text into it and return the number of bytes written. Return a negative value to signal an error. Never allocate a buffer and return it, and never write more than `cap` bytes — this avoids allocator and CRT mismatches between the host and plugins built with another compiler or toolchain.
- The returned bytes are decoded with `from_utf8_lossy` and split into lines; each line is prefixed with `[<name>]`.
- The ABI is C, so build with C linkage (`extern "C"` in Rust, plain `extern` / C compiler in C). Do not use C++ name mangling for `soundgiraffe_plugin_entry`.

A complete portable example is in [`examples/plugins/hello.c`](../examples/plugins/hello.c) with its native manifest `examples/plugins/hello-native.sgplugin` in the same directory.

### Compiling the C example

Linux:

```sh
cc -std=c11 -fPIC -shared -O2 examples/plugins/hello.c -o examples/plugins/hello_plugin.so
```

macOS:

```sh
cc -std=c11 -fPIC -dynamiclib -O2 examples/plugins/hello.c -o examples/plugins/hello_plugin.dylib
```

Windows (MSVC developer prompt):

```bat
cl /LD /O2 examples\plugins\hello.c /Fe:examples\plugins\hello_plugin.dll
```

Windows (MinGW-w64 / GCC):

```sh
gcc -std=c11 -shared -O2 examples/plugins/hello.c -o examples/plugins/hello_plugin.dll
```

Then copy the corresponding manifest plus built library into `<config_dir>/plugins` (or pass `--plugin-dir examples/plugins`) and run `soundgiraffe --list-plugins examples/plugins`.

## Command line

```sh
soundgiraffe --list-plugins [DIR]
soundgiraffe --run-plugin NAME [FILE] [--plugin-dir DIR]
```

- `--list-plugins` loads manifests from the default directories plus an optional positional `DIR`, prints load messages to stderr and one tab-separated record per plugin (`name<TAB>version<TAB>kind<TAB>enabled`) to stdout.
- `--run-plugin NAME` invokes a single plugin by its name. With a positional `FILE`, that file is read as one track; otherwise the saved library database is used. Load messages and errors go to stderr, plugin output lines to stdout. Exit status is `2` for a missing name and `3` for a failed load or run.
- `--plugin-dir DIR` may be repeated to add extra plugin directories.

## GUI plugin manager

The **Plugins** view lists every loaded plugin with its name, kind and version:

- **Run All Plugins** runs all enabled plugins over the library and appends their lines to the Output pane.
- **Load Native Plugin…** opens a file picker filtered to the platform's `DLL_EXTENSION` and loads the library directly.
- **Load Plugin Directory…** loads all manifests in a chosen folder.
- Each row has an enable checkbox and a **Run** button; the Output pane shows the most recent 80 log lines in reverse order.

Plugin directories can also be listed as `plugin_dir` lines in `settings.txt` so they are loaded on every launch.
