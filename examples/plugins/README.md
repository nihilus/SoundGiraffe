# Example plugins

- `hello.c` — native SoundGiraffe ABI v1 plugin in C (`soundgiraffe_plugin_entry`).
- `rust-plugin/` — standalone Rust `cdylib` crate implementing the same ABI v1.
- `gain_ladspa.c` — simplified LADSPA-style mono gain DSP (`ladspa_descriptor`),
  loaded by the audio compat host, **not** by `--run-plugin`.
- `hello.sgplugin`, `hello-native.sgplugin` — declarative and native manifests.

Native ABI v1 plugins receive a snapshot of library tracks and write UTF-8 lines
into a caller-owned 64 KiB buffer; see
[docs/PLUGIN-DEVELOPMENT.md](../../docs/PLUGIN-DEVELOPMENT.md) for the exact
`#[repr(C)]` structs, error codes and safety rules.

## Build all examples

From the repository root (works on Linux, macOS and Windows MSYS/MinGW):

```sh
sh examples/plugins/build.sh
```

It detects the OS (`.so` / `.dylib` / `.dll`) and C compiler (`CC`, `cc`,
`clang`, `gcc`, `cl`), builds `hello.c` and `gain_ladspa.c`, builds the Rust
`cdylib` if `cargo` is available, writes matching native manifests, copies the
results into the plugin directory, and prints the exact `--list-plugins` and
`--run-plugin` commands to verify them.

The destination is `${SG_PLUGIN_DIR:-$HOME/.config/soundgiraffe/plugins}` on
Linux/macOS and `%APPDATA%\soundgiraffe\plugins` on Windows. Override it for a
local test:

```sh
SG_PLUGIN_DIR=/tmp/opencode/sg-local-plugins sh examples/plugins/build.sh
```

### Manual builds

| Platform | C example | Rust example | LADSPA example |
| --- | --- | --- | --- |
| Linux | `cc -std=c11 -fPIC -shared -O2 hello.c -o hello_plugin.so` | `cd rust-plugin && cargo build --release` | `cc -std=c11 -fPIC -shared -O2 gain_ladspa.c -o libgain_ladspa.so` |
| macOS | `clang -std=c11 -fPIC -dynamiclib -O2 hello.c -o hello_plugin.dylib` | `cd rust-plugin && cargo build --release` | `clang -std=c11 -fPIC -dynamiclib -O2 gain_ladspa.c -o libgain_ladspa.dylib` |
| Windows (MinGW) | `gcc -std=c11 -shared -O2 hello.c -o hello_plugin.dll` | `cd rust-plugin && cargo build --release` | `gcc -std=c11 -shared -O2 gain_ladspa.c -o gain_ladspa.dll` |
| Windows (MSVC prompt) | `cl /LD /O2 /utf-8 hello.c /Fe:hello_plugin.dll` | `cd rust-plugin && cargo build --release` | `cl /LD /O2 /utf-8 gain_ladspa.c /Fe:gain_ladspa.dll` |

Rust's release artifact is `rust-plugin/target/release/librust_example.so` (or
`.dylib`, or `rust_example.dll` on Windows). Copy it beside a manifest with
`entry=rust_example.<ext>`. Put `hello_plugin.<ext>` beside
`hello-native.sgplugin` (adjust `entry=` for your platform).

Once available in the desktop binary, `--build-plugin` does the compile and
optional load/run in one step:

```sh
soundgiraffe --build-plugin examples/plugins/hello.c --run
soundgiraffe --build-plugin examples/plugins/rust-plugin --run
```

## Run and hot-load

Headless verification (put `--plugin-dir` **before** `--run-plugin`):

```sh
soundgiraffe --list-plugins --plugin-dir "$SG_PLUGIN_DIR"
soundgiraffe --plugin-dir "$SG_PLUGIN_DIR" --run-plugin "Hello Native"
soundgiraffe --plugin-dir "$SG_PLUGIN_DIR" --run-plugin "Rust Example" /path/to/track.mp3
```

In the GUI, open the **Plugins** view: it lists loaded plugins with checkboxes
and **Run** / **Run All Plugins** buttons. **Load Plugin Directory…** hot-loads
every `*.sgplugin` in a folder; **Load Native Plugin…** loads a `.so` / `.dylib`
/ `.dll` directly without a manifest. Rebuilding a library and using **Load
Native Plugin…** again picks up the new build without restarting. `--plugin-dir
DIR` on the GUI command line (repeatable) loads a folder at startup.

## Troubleshooting symbol export

The host looks up the unmangled C symbol `soundgiraffe_plugin_entry` (or
`ladspa_descriptor` for LADSPA). Check it on the built library:

```sh
nm -D hello_plugin.so | grep soundgiraffe_plugin_entry             # Linux
nm -gU hello_plugin.dylib | grep soundgiraffe_plugin_entry         # macOS
dumpbin /EXPORTS hello_plugin.dll | findstr soundgiraffe_plugin_entry  # Windows
```

| Symptom | Fix |
| --- | --- |
| `missing soundgiraffe_plugin_entry` | Missing `SG_EXPORT` / `#[no_mangle]`, C++ mangling, hidden visibility, or wrong extension/architecture (32-bit library in a 64-bit host) |
| `ABI version N (expected 1)` | Set `abi_version = 1`; keep `#[repr(C)]` field order unchanged |
| `plugin has no run callback` | `descriptor.run` is `NULL` |
| `native plugin '...' returned -1 / -2` | Bad arguments (`cap == 0`, null `tracks`) or output exceeded the 64 KiB buffer |
| Rust crate builds but no cdylib | `crate-type = ["cdylib"]` in `Cargo.toml`; copy the `.so` / `.dylib` / `.dll`, not `.rlib` |
| MSVC 32-bit load/crash | Use default `__cdecl`; never pass `/Gz` (`__stdcall`) |
