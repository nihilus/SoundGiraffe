# Cross-platform audit (Linux, Windows, macOS)

Read-only audit of `src/`, `build.rs` and `.github/workflows/build.yml`. No
source, test, Android, manifest or workflow files were changed. Line references
are to the tree audited here (Rust 1.97, `eframe` 0.37, `rodio` 0.23, `ureq` 3,
`rustls` 0.23, `libloading` 0.9).

## Platform mapping

| Concern | Linux / BSD | Windows | macOS | Source |
| --- | --- | --- | --- | --- |
| Config dir (`SG_CONFIG_DIR` overrides all) | `$XDG_CONFIG_HOME/soundgiraffe`, else `$HOME/.soundgiraffe` | `%APPDATA%\soundgiraffe`, else `%USERPROFILE%\AppData\Roaming\soundgiraffe` | `~/Library/Application Support/soundgiraffe` when `HOME` is set (else XDG / `~/.soundgiraffe`) | `src/paths.rs:11-48` |
| Cache dir | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` | `%LOCALAPPDATA%\soundgiraffe`, else `%APPDATA%\soundgiraffe`, else `<config_dir>/cache` | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` | `src/paths.rs:60-73` |
| Settings file | `<config_dir>/settings.txt`, or `SG_SETTINGS` | same | same | `src/settings.rs:224-229` |
| Library / radio / plugin manifests | `<config_dir>/library.json`, `radio.json`, `plugins/`, plus `<exe dir>/plugins` and `./plugins` | same | same | `src/library.rs:305`, `src/radio.rs:46`, `src/plugins.rs:419-439` |
| Covers and web cache | `<cache_dir>/covers`, `<cache_dir>/webcovers`, `<cache_dir>/lyrics` | same | same | `src/library.rs:201`, `src/web.rs:79-95` |
| Audio backend (`rodio`/`cpal`) | ALSA (`alsa-sys`) | WASAPI (`windows`) | CoreAudio (`coreaudio-rs`) | `src/audio.rs:1-8`, `Cargo.lock:839` |
| Native plugin extension | `.so` | `.dll` | `.dylib` | `src/plugins.rs:441-443`, `src/app.rs:1151` |
| Native plugin loader | `libloading` + `std::env::consts::DLL_EXTENSION`, C ABI v1, caller-owned output buffer | same | same | `src/plugins.rs:114-193` |
| System theme (Follow OS) | `XDG_CURRENT_DESKTOP` + `gsettings` (`org.gnome.desktop.interface`, MATE, Cinnamon) | `None` (early `cfg!(any(windows, target_os = "macos"))` return) | `None` (same gate) | `src/desktop.rs:27-50`, `src/main.rs:361` |
| Desktop menu / icons | `--install-desktop` writes freedesktop icons + `soundgiraffe.desktop` into `XDG_DATA_HOME` or `~/.local/share` | unsupported (`ErrorKind::Unsupported`); `.ico` embedded by `build.rs` | unsupported; icon from `packaging/macos/icon.png` for the window and `packaging/macos/soundgiraffe.icns` for the `.app` bundle | `src/main.rs:318-336`, `src/desktop.rs:65-111`, `build.rs`, `packaging/macos/bundle.sh` |
| Window icon bytes | `packaging/icons/64.png` | `packaging/icons/64.png` | `#[cfg(target_os = "macos")]` `packaging/macos/icon.png` | `src/main.rs:338-343` |
| TLS / HTTPS | `ureq` 3 + `rustls` 0.23 with `ring` provider, `webpki-roots` | same (no OpenSSL, no CMake, no `aws-lc-rs`) | same | `Cargo.toml:28-29`, `src/web.rs:22-36`, `Cargo.lock:3339-3445` |
| Sync HTTP server | `std::net::TcpListener` on `{bind}:{port}` | same | same | `src/sync.rs:48-89` |

All filesystem paths use `std::path::PathBuf`/`join`; no `std::os::unix`,
`std::os::windows`, `libc::`, `std::env::home_dir` or hardcoded `/home/`,
`/Users/`, or `C:\Users\` paths appear in `src/`.

## Runtime prerequisites and build notes

- **Rust**: 1.97 or newer (`rust-version = "1.97"` in `Cargo.toml`, edition 2024).
  CI pins 1.97.1 on all three runners.
- **Linux**: `libasound2-dev` for ALSA and the X11/XCB/kbcommon development
  libraries for `eframe`/`winit`: `libxcb-render0-dev`, `libxcb-shape0-dev`,
  `libxcb-xfixes0-dev`, `libxkbcommon-dev`, plus `pkg-config`. `libssl-dev` is
  deliberately not needed (`Cargo.lock` has no OpenSSL/native-tls).
  `gsettings` (GLib) is used only for Follow OS theme detection; if absent,
  `system_theme()` returns `None` and the app still starts.
- **Windows**: a MSVC or MinGW C compiler is required because `ring` compiles C
  code via `cc` (no CMake). `build.rs` embeds `packaging/windows/soundgiraffe.ico`
  with `winresource` only when `CARGO_CFG_TARGET_OS=windows`; a missing
  `windres`/resource compiler produces `cargo::warning` and does not fail the
  build.
- **macOS**: Xcode/clang command-line tools for `ring` and CoreAudio frameworks
  (no extra Homebrew packages). `packaging/macos/bundle.sh` wraps the release
  binary in `SoundGiraffe.app` with `soundgiraffe.icns`.
- **Sync server**: `Settings::default()` uses port `4783` and `sync_bind =
  "127.0.0.1"`. `sync_bind_address()` binds `0.0.0.0` when sync is enabled in
  settings, otherwise loopback. The CLI `--sync-serve` binds `127.0.0.1` unless
  `--bind ADDR` is passed explicitly (`src/main.rs:274-309`). Requests need
  `Authorization: Bearer <sync_token>`; `--sync-serve` generates a token if none
  is set. No Unix sockets, signal-specific libc calls or Unix file permissions
  are used.
- **Line endings and separators**: all `src/*.rs`, `build.rs` and the workflow
  file are LF. Settings and manifests are read with `.lines()` (tolerates CRLF)
  and written with `\n`. `src/sync.rs` uses `\r\n` for HTTP request/response
  framing (RFC 9112, independent of host OS). `src/library.rs:139` normalises
  backslashes to `/` when hashing `track_id`, so track IDs remain stable between
  Windows and Unix paths; `src/library.rs:579` builds an organize destination as
  `"{parent}/{stem}.{ext}"`, which Windows file APIs accept. Slash-joined
  relative paths in `src/desktop.rs:71,87` are freedesktop-specific and only
  reachable through the Linux/BSD-gated `--install-desktop`.

## Findings from the read-only audit

These are observations in the audited code; none were modified.

1. **Linux default config dir mismatch**: `src/paths.rs:3-7` and `README.md:89`
   document `$XDG_CONFIG_HOME/soundgiraffe` or `~/.config/soundgiraffe`, but
   `src/paths.rs:44-45` falls back to `~/.soundgiraffe` when `XDG_CONFIG_HOME`
   is unset. Decide whether to update the code or the docs.
2. **macOS cache location**: `cache_dir()` uses `XDG_CACHE_HOME` or
   `~/.cache/soundgiraffe` on macOS, not `~/Library/Caches/soundgiraffe`.
   Coverage is functional (cover/lyrics caching works), just not native macOS
   convention.
3. **IPv6 sync bind**: `src/sync.rs:50` formats `"{bind}:{port}"` without
   bracketing IPv6 literals, while `src/settings.rs:206` accepts `"::"` as a
   `sync_bind` value. `127.0.0.1`, `0.0.0.0` and hostnames work; `"::"` will
   fail `TcpListener::bind`.
4. **C compiler requirement via `ring`**: no CMake/`aws-lc-rs`/OpenSSL, but
   every platform still needs a working C compiler for `ring`'s `cc` build.

## How to verify each OS

Run from the repository root. Substitute the platform's binary path
(`target/release/soundgiraffe.exe` on Windows).

### Linux

```sh
sudo apt-get install -y libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev pkg-config
cargo clippy --all-targets --locked
cargo test --locked --all-targets
cargo build --locked
SG_CONFIG_DIR=/tmp/sg-check ./target/debug/soundgiraffe --dump-formats
SG_CONFIG_DIR=/tmp/sg-check ./target/debug/soundgiraffe --scan /path/to/music
SG_CONFIG_DIR=/tmp/sg-check ./target/debug/soundgiraffe --sync-serve --bind 127.0.0.1 --port 4783
./target/debug/soundgiraffe --install-desktop   # writes to XDG_DATA_HOME or ~/.local/share
```

Check theme detection with `XDG_CURRENT_DESKTOP=GNOME gsettings get
org.gnome.desktop.interface color-scheme`, and playback with a local audio
file via `--play` (needs an ALSA output device).

### Windows

```powershell
cargo check --all-targets --locked
cargo test --locked --all-targets
cargo build --locked
$env:SG_CONFIG_DIR = "$env:TEMP\sg-check"
.\target\debug\soundgiraffe.exe --dump-formats
.\target\debug\soundgiraffe.exe --scan C:\path\to\music
.\target\debug\soundgiraffe.exe --sync-serve --bind 127.0.0.1 --port 4783
```

Verify `%APPDATA%\soundgiraffe\settings.txt` and
`%LOCALAPPDATA%\soundgiraffe` (with `SG_CONFIG_DIR` unset), the Explorer icon
from `soundgiraffe.ico`, native `.dll` plugin loading, and WASAPI playback.
Compiling with a cross toolchain from Linux only checks compilation; `build.rs`
warns if the Windows resource compiler is unavailable.

### macOS

```sh
cargo check --all-targets --locked
cargo test --locked --all-targets
cargo build --release --locked
sh packaging/macos/bundle.sh
SG_CONFIG_DIR=/tmp/sg-check ./target/release/soundgiraffe --dump-formats
SG_CONFIG_DIR=/tmp/sg-check ./target/release/soundgiraffe --sync-serve --bind 127.0.0.1 --port 4783
```

Verify `~/Library/Application Support/soundgiraffe`, the `.app` Dock/Finder
icon, native `.dylib` plugin loading, and CoreAudio playback from the bundle.
`--install-desktop` is expected to return `Unsupported` on Windows and macOS.

### Static gate

```sh
./tools/check-cross-platform.sh
```

Greps `src/`, `build.rs`, `Cargo.toml`, `Cargo.lock` and
`.github/workflows/build.yml` for forbidden platform assumptions and verifies
the expected platform gates and CI dependencies are present. Exit status 0
means no failures.
