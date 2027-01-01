# Installing and building SoundGiraffe

Rust **1.97 or newer** (edition 2024, `rust-version = "1.97"` in `Cargo.toml`).
Every platform also needs a working C compiler: `ring` compiles C code through
`cc` (no CMake, no OpenSSL). `clippy` and `rustfmt` are needed only for
`scripts/release.sh` and development checks:

```sh
rustup component add rustfmt clippy
```

## Platform prerequisites

### Linux

| Distribution | Packages |
| --- | --- |
| Debian / Ubuntu | `sudo apt-get install -y build-essential pkg-config libasound2-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev` |
| Fedora | `sudo dnf install -y gcc pkgconf-pkg-config alsa-lib-devel libxcb-devel libxkbcommon-devel` |
| Arch | `sudo pacman -S --needed base-devel pkgconf alsa-lib libxcb libxkbcommon` |

`libasound2-dev` / `alsa-lib-devel` / `alsa-lib` provides ALSA for `cpal`/`rodio`
playback; the XCB and xkbcommon headers are required by `eframe`/`winit` on X11.
`libssl-dev` is **not** needed (TLS uses `rustls` with `ring`). `gsettings`
(GLib) is optional: Follow OS theme detection uses it on GNOME, MATE and
Cinnamon, and falls back to the built-in theme when it is absent.

### Windows

- Install Rust with the **MSVC** toolchain: `rustup default stable-x86_64-pc-windows-msvc`.
- Install **Visual Studio Build Tools** with *Desktop development with C++*
  (MSVC C compiler and **Windows SDK**). `ring` needs the C compiler; there is
  no CMake dependency. MinGW-w64 also works as an alternative toolchain.
- `build.rs` embeds `packaging/windows/soundgiraffe.ico` into the executable via
  `winresource` on Windows targets. If no resource compiler (`rc.exe` /
  `windres`) is available, the build prints a warning and continues; only the
  Explorer icon is then missing. Regenerate the `.ico` with
  `sh packaging/icons.sh` after editing `docs/icon.svg` (needs Inkscape and
  Python 3).

### macOS

- Install Xcode Command Line Tools: `xcode-select --install` (clang, SDK
  frameworks including CoreAudio, and the C compiler for `ring`).
- Homebrew `pkg-config` is useful for native crate builds:
  `brew install pkg-config`.
- To produce a Finder/Dock `.app` bundle with `packaging/macos/soundgiraffe.icns`,
  run `sh packaging/macos/bundle.sh` after the release build (see below).

## Building and installing

From a source checkout:

```sh
cargo build --release --locked
cargo test --locked --all-targets
./target/release/soundgiraffe --scan /path/to/music    # Windows: .\target\release\soundgiraffe.exe
```

Running `scripts/release.sh` performs the full check, test, build and checksum
sequence (`scripts/release.sh --icons` also regenerates the committed icons
before building).

Install the binary into Cargo's bin directory (`~/.cargo/bin`, or
`%USERPROFILE%\.cargo\bin` on Windows):

```sh
cargo install --path .
```

Prebuilt releases can also be installed directly from crates.io (once published)
or from Git:

```sh
cargo install soundgiraffe
cargo install --git https://github.com/markus/SoundGiraffe
```

Both `cargo install` forms build the binary only; desktop integration is a
separate step.

### Desktop integration

Linux/BSD:

```sh
cargo install --path .
soundgiraffe --install-desktop
```

`--install-desktop` writes `applications/soundgiraffe.desktop` and themed PNG
icons into `$XDG_DATA_HOME` or `~/.local/share`, pointing `Exec=` at the
currently running executable. Put that executable on `PATH` (as `cargo install`
does) before installing the menu entry. On Windows and macOS the flag returns
`Unsupported`; use the embedded `.ico` or the `.app` bundle instead.

macOS `.app` bundle:

```sh
cargo build --release --locked
sh packaging/macos/bundle.sh
# produces target/SoundGiraffe.app, with soundgiraffe.icns in Contents/Resources
```

Windows icon embedding happens automatically in `build.rs` when targeting
Windows; the `.ico` lives in `packaging/windows/soundgiraffe.ico`.

### Android APK

The Android companion app is a separate Kotlin/Gradle project in `android/`.
Install the JDK 17 and Android SDK prerequisites and build the APK as described
in [docs/ANDROID-SETUP.md](ANDROID-SETUP.md) (also summarised in
[android/README.md](../android/README.md)):

```sh
yes | sdkmanager --licenses
cd android
./gradlew assembleDebug
# APK: android/app/build/outputs/apk/debug/app-debug.apk
```

## Plugins and skins

| Item | Location |
| --- | --- |
| Plugins (all platforms) | `<config_dir>/plugins`, `<executable directory>/plugins`, `./plugins`, plus `--plugin-dir DIR` |
| Installed skins | `<config_dir>/skins` |

Native plugins use `.so` on Linux, `.dll` on Windows and `.dylib` on macOS;
declarative plugins use `*.sgplugin` manifests. See [docs/PLUGINS.md](PLUGINS.md)
for the manifest and C ABI details, and [docs/SKINS.md](SKINS.md) for
`.wsz`/`.zip`, directory and `.sgskin` skins (GUI **Load Skin…**, or pass a skin
path on the command line).

## Configuration and data paths

`SG_CONFIG_DIR` overrides the config directory on every OS; `SG_SETTINGS`
overrides the settings file path. Otherwise:

| Platform | Config directory | Cache directory |
| --- | --- | --- |
| Linux / BSD | `$XDG_CONFIG_HOME/soundgiraffe`, else `~/.soundgiraffe` | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` |
| Windows | `%APPDATA%\soundgiraffe`, else `%USERPROFILE%\AppData\Roaming\soundgiraffe` | `%LOCALAPPDATA%\soundgiraffe`, else `%APPDATA%\soundgiraffe`, else `<config_dir>/cache` |
| macOS | `~/Library/Application Support/soundgiraffe` when `HOME` is set (else XDG / `~/.soundgiraffe`) | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` |

Note: when `XDG_CONFIG_HOME` is unset on Linux, `src/paths.rs` falls back to
`~/.soundgiraffe` (not `~/.config/soundgiraffe`); set `XDG_CONFIG_HOME=~/.config`
to use the XDG dot-config layout.

Files under `<config_dir>`: `settings.txt`, `library.json`, `radio.json`,
`plugins/`, `skins/`. Covers, web covers and lyrics are cached under
`<cache_dir>/covers`, `<cache_dir>/webcovers` and `<cache_dir>/lyrics`.
