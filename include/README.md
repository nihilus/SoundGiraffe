# Plugin headers and API

To build a native plugin for SoundGiraffe you only need the ABI header or the
small Rust API crate — not the application sources.

| Language | Entry point |
| --- | --- |
| C / C++ | `#include "soundgiraffe_plugin.h"` and export `soundgiraffe_plugin_entry` |
| Rust | Add `sg-plugin-api` (`crates/sg-plugin-api`) and call `plugin_entry!` |

The ABI is version 1 and stable across Linux (`.so`), macOS (`.dylib`) and
Windows (`.dll`). See [../docs/PLUGIN-DEVELOPMENT.md](../docs/PLUGIN-DEVELOPMENT.md)
for the field layout, calling convention, platform build commands and safety
rules.

## Quick C example

```sh
cc -std=c11 -shared -fPIC -Iinclude examples/plugins/hello.c -o libhello.so
```

Copy `libhello.so` to `<config>/plugins/` and run:

```sh
soundgiraffe --list-plugins
soundgiraffe --run-plugin "Hello Native"
```

## Quick Rust example

```sh
cd examples/plugins/rust-plugin
cargo build --release
cp target/release/libsg_example_plugin.* ~/.config/soundgiraffe/plugins/
```

## External plugin formats

For LADSPA, Winamp DSP, XMMS, Audacity chains and Nyquist plug-ins, see
[../docs/PLUGIN-COMPATIBILITY.md](../docs/PLUGIN-COMPATIBILITY.md).
