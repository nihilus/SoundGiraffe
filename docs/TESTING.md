# Testing

SoundGiraffe keeps all Rust tests in integration test files under `./tests`.
There are **zero `#[cfg(test)]` blocks in `./src`**: the library is exercised
through its public API from external test crates, and the CLI through the built
`soundgiraffe` binary (`env!("CARGO_BIN_EXE_soundgiraffe")`). Each `tests/*.rs`
file is compiled by Cargo as its own integration test binary;
`tests/common/mod.rs` holds shared helpers and is pulled in with `mod common;`.

Android has a separate Kotlin/JVM unit test suite under `android/app/src/test`,
plus two read-only repository checker scripts under `tools/`.

## Desktop Rust tests

### Prerequisites

- Rust 1.97 or newer; CI pins **1.97.1** (`.github/workflows/build.yml`).
- Linux development headers: `libasound2-dev`, `libxcb-render0-dev`,
  `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`, `pkg-config`.
  `libssl-dev` is not needed (`Cargo.lock` uses rustls, not OpenSSL).

### Commands

Run from the repository root:

```sh
cargo test --locked --all-targets   # full Rust suite (lib, bin, all tests/)
cargo test --locked --test library  # one integration test binary
cargo test --locked --test sync_api bearer_token_is_required  # one test

cargo clippy --all-targets --locked # CI reports warnings without failing the job
cargo fmt --check                  # CI fails on formatting diffs
cargo fmt                          # apply rustfmt

cargo build --locked
```

CI matrix (`.github/workflows/build.yml`):

| Job | Commands |
| --- | --- |
| `format` (Ubuntu) | `cargo fmt --check` |
| `linux` (Ubuntu, 30 min) | `cargo clippy --all-targets --locked`, `cargo test --locked --all-targets`, `cargo build --locked` |
| `windows`, `macos` | `cargo check --all-targets --locked` (compile check only; platform-gated native backends are tested on Linux) |

Documentation-only commits skip CI via `paths-ignore: ['docs/**', '**.md']`.

## Integration test suites by area

Paths and settings:

| File | Area and coverage |
| --- | --- |
| `tests/paths.rs` | Config/cache directory resolution, `SG_CONFIG_DIR`, `XDG_CACHE_HOME`, fallback when the override is empty. |
| `tests/settings.rs` | `settings.txt` round-trip of all fields, malformed-line defaults, `SG_SETTINGS` / sync token, sync bind address and EQ bands. |
| `tests/theme.rs` | Skin parsing and metadata, theme preference round-trip, visuals/UI colors, `apply_theme` system/skin resolution. |
| `tests/desktop.rs` | Theme output parsing, theme by desktop, `XDG_DATA_HOME` preference, menu entry and install. |
| `tests/desktop_install.rs` | `--install-desktop` writes themed icons and `soundgiraffe.desktop`, `XDG_DATA_HOME` fallback, theme setting parsing. |

Library and metadata:

| File | Area and coverage |
| --- | --- |
| `tests/library.rs` | Stable `track_id`, folder scan of WAV/MP3/LRC and rescans, ratings/playlists/autoplaylists/M3U, organize path preview and duration. |
| `tests/id3.rs` | ID3v2.2–2.4 frames, unsynchronisation and extended header, malformed tag rejection, ID3v1 and file reading. |
| `tests/formats.rs` | Core format registry lookup (`by_extension`, `for_path`, `extensions`). |
| `tests/formats_all.rs` | Full registry uniqueness and ordering, case/dot tolerance, core and novel formats, `is_audio_file` agreement. |
| `tests/tagwrite.rs` | Tag writing creates/preserves fields, rejects invalid rating and missing file, filename auto-tagging. |
| `tests/cover_lyrics.rs` | LRC timestamp parsing and active line, plain lyrics, URL encoding, image magic detection incl. WebP, cache helpers under `XDG_CACHE_HOME`. |
| `tests/tagwrite_podcasts_extra.rs` | Additional tag-write and filename-pattern cases, additional RSS feed parsing cases, feeds file load/save under `SG_CONFIG_DIR`. |

DSP and playback:

| File | Area and coverage |
| --- | --- |
| `tests/dsp.rs` | EQ presets and `from_settings`, analyser levels from mixer, balance/preamp/crossfade. |
| `tests/audio.rs` | Audio engine initial state and controls, media source labels. |
| `tests/replaygain.rs` | K-weighted integrated loudness scaling (mono/stereo/silence/under-400 ms), momentary and short-term loudness, ReplayGain target and clamp math, sample peak gain, dBFS peak measurement, `apply_gain`, synthetic WAV file analysis. |

Skins and plugins:

| File | Area and coverage |
| --- | --- |
| `tests/skins.rs` | Palette hex/visuals, `.sgskin` JSON load and install, `.wsz`/ZIP XML + bitmap load, skin directory load. |
| `tests/plugins.rs` | `*.sgplugin` manifest and declarative actions, built-in and custom plugin host, default manifest loading. |
| `tests/native_plugin.rs` | Native C ABI v1 plugin loading and execution through `libloading` (test nested in `mod native_abi`). |

Radio, web and podcasts:

| File | Area and coverage |
| --- | --- |
| `tests/radio.rs` | Default stations, radio library favorites and persistence, JSON station parsing. |
| `tests/radio_http.rs` | Local TCP server tests for ICY metadata probing and retry, PLS playlist URL resolution, station JSON with resolved URL. |
| `tests/icy_metadata.rs` | `parse_stream_title` extraction, empty/missing/NUL-padded/UTF-8/Latin-1 metadata, `IcyMetadataReader` stripping blocks under partial reads, sink updates per block, empty metadata and EOF. |
| `tests/web.rs` | LRC stripping, image magic detection, URL encoding, empty lookup inputs fail without network. |
| `tests/podcasts.rs` | RSS feed items/CDATA/entities, malformed and minimal documents, feed URL JSON round-trip. |

Sync HTTP API:

| File | Area and coverage |
| --- | --- |
| `tests/sync_api.rs` | Bearer-token requirement, library/skins/unknown-path responses, rating and playlist updates in the in-memory library. |
| `tests/sync_errors.rs` | 400/401/404 error responses, `nowplaying` shared state, skins JSON array. |

Search, lyrics, performance and CLI:

| File | Area and coverage |
| --- | --- |
| `tests/advanced_features.rs` | `field:value` query parsing, AND term matching, duplicate detection, XSPF/PLS round-trips. |
| `tests/performance.rs` | Budgeted checks: scan 200 synthetic WAV files, sort/search over 200 tracks, 100k DSP samples, 200-track JSON save/load. |
| `tests/cli.rs` | Headless CLI modes (`--help`, `--dump-formats`, `--dump-id3`, `--scan` + `--dump-library`, `--list-plugins`, `--run-plugin`, `--export-m3u`) using `CliSandbox` around `Sandbox` and a 30 s per-command timeout. |

Application state and contract:

| File | Area and coverage |
| --- | --- |
| `tests/session.rs` | `SessionState` JSON round-trip, defaults for missing/corrupt files, sort/view mappings, session path under config dir. |
| `tests/persistence.rs` | Desktop exit-and-reopen restores all state from a sandboxed config dir. |
| `tests/app_contract.rs` | App construction under a sandbox, skin state, scan/persist writes confined to the sandbox, queue/play-count behavior, classic color helpers. |

Additional suites present alongside the list above:

| File | Area and coverage |
| --- | --- |
| `tests/advanced.rs` | Generated demo `.wsz`, skin palette JSON, ID3v2 unsynchronisation edge cases, duration formatting, now-playing JSON, mixer presets, lyrics combinations. |
| `tests/lyrics_highlight.rs` | LRC timestamp/offset/multi-timestamp/malformed cases, active line selection, plain lyrics stripping. |
| `tests/cli_backup.rs` | Binary CLI backup/restore with and without secrets, USB bundle export/import round-trip, SGPL export and playlist import round-trip. |
| `tests/skin_variants.rs` | Six built-in skin variants and labels, theme resolution per variant, sample skins in `tools/skins/`, palette JSON, installed skin lookup by name. |
| `tests/version1_api.rs` | Version 1 assertions and constructor defaults across SGPL, sync API, USB bundle, multitrack session, library backup and plugin ABI. |
| `tests/common/mod.rs` | Shared `Sandbox` and `env_lock` helper (not a test binary). |

### Newer integration test suites

`tests/session.rs`, `tests/persistence.rs` and `tests/lyrics_highlight.rs` are
already in the tables above. The remaining newer suites are grouped by area:

Effects, compatibility and audio processing:

| File | Area and coverage |
| --- | --- |
| `tests/fx.rs` | Compressor peak reduction, limiter ceiling, delay and ping-pong echo, reverb decay, pan, peak/RMS meters, preset names, mono/stereo and sample-rate independence. |
| `tests/audio_fx_pipeline.rs` | Full rodio `FxChain` + `Analyser` pipeline on synthetic audio, limiter ceiling and meters, compressor vs dry peak, delay/reverb tail bounds, mono source. |
| `tests/compat.rs` | Compatibility detection by extension/content, Audacity chain and Nyquist header parsing, effect-to-preset mapping, Unix LADSPA gain plugin loading, ABI struct sizes. |

Editing, multitrack and recording:

| File | Area and coverage |
| --- | --- |
| `tests/audio_edit.rs` | Fade envelopes, peak normalization, stereo reverse, frame-aligned trim, gain, silence region, bound clamping/errors, synthetic WAV decode and render round-trip. |
| `tests/multitrack.rs` | Session save/load, active-track solo/mute rules, mixdown placement/gain/pan/trim/resampling/soft limiter, duration and buffer bounds, missing-clip errors. |
| `tests/recorder.rs` | Recording config, 16/24-bit WAV and AU headers and decode round-trips, size bounds, ffmpeg-gated compressed formats and encoders, malformed input rejection. |
| `tests/waveform.rs` | Peak analysis of synthetic signals, pixel/ms and loop-region mapping, timecode bars/beats/ticks/clock, dBFS reference levels, file decode error cases. |
| `tests/undo.rs` | `UndoManager` undo/redo exact state restoration, redo branch clearing, capacity eviction, zero limit, labels/timestamps, clear and snapshots. |

Playlists and device sync:

| File | Area and coverage |
| --- | --- |
| `tests/sgpl.rs` | SGPL JSON round-trip, version checks, malformed JSON rejection, rule evaluation, weighted boosts/dedupe, seeded shuffle, static/auto playlist conversion, M3U/XSPF/PLS import and export. |
| `tests/sgpl_sync.rs` | Sync v1 full metadata round-trip over a local HTTP server: SGPL playlists, mixing directives, custom metadata, delta revisions and stale-write conflict detection. |
| `tests/sync_files.rs` | Sync state SGPL playlist and file inventory, `/api/v1/sync/file` range streaming and traversal rejection, upload, LWW delta merge, bad-range and bad-delta errors. |
| `tests/wifi_sync.rs` | UDP discovery responses without a token, HTTP sync v1 state/files and revision increments on a loopback server. |
| `tests/usb_sync.rs` | USB manifest export/import round-trip of metadata, playlists and favorites, idempotent second import and LWW conflicts, missing-file reporting, traversal and manifest-version rejection. |

Playback intelligence, metadata and services:

| File | Area and coverage |
| --- | --- |
| `tests/party.rs` | Party-mode scoring (rating, artist repeat gap, genre variety, play count, recency), empty/duplicate fallbacks, history cap/reset, deterministic tie-breaking. |
| `tests/bookmarks.rs` | Absolute time and relative seek parsing, formatting round-trip, bookmark add/list/remove, nearest-before lookup, persistence and oldest-entry cap. |
| `tests/lastfm.rs` | API signature against a known MD5 vector, ordered form encoding, scrobble rules, config round-trip and secret isolation, corrupt-file fallback, missing-credential errors without network. |
| `tests/backup_restore.rs` | Config backup/restore into a fresh sandbox with and without secrets (LastFM key and sync token), invalid version and missing-file rejection. |

MCP, CLI, API surface and concurrency:

| File | Area and coverage |
| --- | --- |
| `tests/mcp.rs` | MCP server initialize and tool list, advanced playlist creation and library search, mixer controls/status, resources/skin/plugin tools, binary `--mcp` stdio mode. |
| `tests/mcp_full.rs` | MCP server tool list and resource templates, scan/folders/duplicates/analyze, settings and skin, queue and playback status, organize preview/dry-run, playlist and SGPL export, analyser/radio/podcast, plugin/session resources, auto-tag writes. |
| `tests/cli_extra.rs` | CLI binary checks: `--dump-id3`, `--dump-formats`, `--dump-radio`, `--list-skins`, M3U import and XSPF/PLS export, `--mcp` stdio handshake, `--sync-serve` exit code 3 on an occupied port. |
| `tests/coverage_gates.rs` | Compile-time `const` signature checks over exported types/constants/functions and 11 sandboxed runtime API tests across the public module surface, with no network access. |
| `tests/thread_safety.rs` | `Send`/`Sync` bounds on shared types, concurrent authenticated sync-server pings over loopback, analyser shared between threads. |

## Android unit tests and APK build

From the repository root (`android/README.md` has the full setup):

```sh
cd android
./gradlew testDebugUnitTest       # JUnit 4 JVM unit tests
./gradlew assembleDebug           # android/app/build/outputs/apk/debug/app-debug.apk
./gradlew installDebug            # device or emulator via adb
```

- Requires **JDK 17** (Android Gradle Plugin 8.7.3), Android SDK Platform 35 and
  Build-Tools 35.0.0+. `android/local.properties` sets `sdk.dir`.
- Unit test sources: `android/app/src/test/java/com/soundgiraffe/app/` — 69
  JUnit 4 tests declared across 9 suites: `BluetoothPeerSyncTest` (6),
  `DuplicateFinderTest` (6), `ModelsTest` (3), `PeerWifiSyncTest` (13),
  `PlaylistCodecsTest` (7), `QueryParserTest` (11), `SgplCodecTest` (8),
  `SyncClientTest` (8) and `UsbSyncManagerTest` (7). Results:
  `android/app/build/test-results/testDebugUnitTest/*.xml` and
  `android/app/build/reports/tests/testDebugUnitTest/index.html`.
- `testInstrumentationRunner` is declared in `android/app/build.gradle.kts`, but
  there are no `android/app/src/androidTest` sources; there are no instrumented
  device tests or UI tests in the tree.
- Android Auto's car UI is exercised manually with the Desktop Head Unit (DHU)
  after `installDebug`; see `android/README.md` and `docs/ANDROID-AUTO.md`.
- Neither the Gradle unit tests nor the checker scripts below are wired into
  `.github/workflows/build.yml`; they are local checks.

## Asset and cross-platform checker scripts

```sh
python3 tools/check-assets.py      # read-only, stdlib-only; exit 1 on failure
./tools/check-cross-platform.sh    # read-only static audit; exit 0 when clean
```

- `tools/check-assets.py` validates README.md local links, screenshot dimensions
  under `docs/screenshots/`, freedesktop/macos/Windows/Android icons, `.wsz` and
  `.sgskin` skins under `tools/skins/`, and `examples/plugins/libhello.so`
  (skipped if absent). Prints a PASS/FAIL line per asset and a summary.
- `tools/check-cross-platform.sh` audits `src/*.rs`, `build.rs`, `Cargo.toml`,
  `Cargo.lock` and `.github/workflows/build.yml` for forbidden platform
  assumptions (hardcoded home/drive paths, `std::os::unix`/`libc::`, Unix
  sockets, hardcoded plugin extensions, OpenSSL/CMake TLS dependencies,
  ungated `gsettings`), required platform gating, LF line endings and the CI
  Linux/Windows/macOS gates.
- `python3 tools/skin_sanity.py` is an additional read-only inspector for
  `.wsz`/`.zip` skins and `.sgskin` palettes (reports loader-ignored metadata).

## Adding a new integration test

1. Create `tests/<area>.rs` (or append a `#[test]` to an existing suite). Keep
   production code free of `#[cfg(test)]`: test through public items from
   `soundgiraffe` and/or the built CLI binary.
2. Start with `mod common; use common::Sandbox;` and create a sandbox per test:

```rust
mod common;

use common::Sandbox;
use soundgiraffe::settings::Settings;

#[test]
fn settings_round_trip_in_isolated_dir() {
    let mut sb = Sandbox::new("my_new_test");
    let path = sb.path("settings.txt");
    sb.set_var("SG_SETTINGS", &path);

    let settings = Settings::default();
    settings.save(&path).expect("save settings");
    let loaded = Settings::load(&path);
    assert_eq!(loaded.sync_port, settings.sync_port);
}
```

`Sandbox` (`tests/common/mod.rs`):

- `Sandbox::new(name)` acquires a process-wide `ENV_LOCK`, creates a unique
  directory `<temp_dir>/soundgiraffe-it-<pid>-<name>-<nanos>`, and sets
  `SG_CONFIG_DIR` and `XDG_CACHE_HOME` to it.
- `path(name)` returns a path inside the sandbox; `set_var(key, value)` and
  `remove_var(key)` record the previous value and mutate the environment under
  the lock.
- `Drop` restores every saved environment variable in reverse order and deletes
  the sandbox directory. Hold the `Sandbox` value for the entire test.
- Environment mutation is serialized inside one test binary; Cargo still runs
  different `tests/*.rs` binaries as separate processes, so a suite that
  spawns the CLI should pass explicit env vars to the child (see `CliSandbox`
  in `tests/cli.rs`).
- For HTTP behavior, bind a local `TcpListener` on an ephemeral port rather
  than using the network (see `tests/sync_api.rs`, `tests/sync_errors.rs`,
  `tests/radio_http.rs`).
- Run `cargo fmt`, then `cargo clippy --all-targets --locked` and
  `cargo test --locked --all-targets` before finishing.

## Verification status

Snapshot taken **2027-01-01 19:08 CET** (`Europe/Stockholm`) while the working
tree was being edited concurrently, before the Android suite grew from 5 to 9
classes (35 to 69 declared tests). These are observed results, not a clean-tree
verdict; re-run the commands above before relying on them, and no pass count is
claimed for the current 69-test Android tree.

| Check | Observed result |
| --- | --- |
| `python3 tools/check-assets.py` | Passed: 32 passed, 0 failed. |
| `./tools/check-cross-platform.sh` | Passed: 0 failure(s), 0 warning(s). |
| `JAVA_HOME=/usr/lib/jvm/java-21-openjdk-amd64 ./gradlew testDebugUnitTest assembleDebug --offline` | `BUILD SUCCESSFUL`; 35 JVM unit tests across 5 classes, 0 failures/errors; `app-debug.apk` produced. With the default JDK 25 (`java 25.0.5.1`), Gradle 8.9 fails immediately — use JDK 17 (documented requirement) or 21. |
| `cargo fmt --check` | Failed: 229 formatting diffs in the working tree. |
| `cargo test --locked --all-targets` | Failed to compile: first E0369 in `tests/persistence.rs` (`SessionState` and `MixerConfig` lack `PartialEq`), then E0433 in `tests/theme.rs:86` (unresolved `egui`), then E0425 in `src` (`classic_colors_from_visuals`). No full Rust test pass is claimed. |
| `cargo clippy --all-targets --locked` | Failed to compile on the same in-progress edits plus E0308/E0382/E0716 in `src/main.rs`; no clean clippy pass is claimed. |

No Android emulator or Desktop Head Unit run was performed; the Android
verification above covers JVM unit tests and debug APK assembly only.
