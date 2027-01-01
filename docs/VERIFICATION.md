# Verification gates

A factual guide to the checks available in this repository: what each one proves,
what its output means, and how to interpret a failure. It does **not** report pass
counts or a green/red status for the current tree — run the commands yourself and
record the date, commit, toolchain and observed output alongside the result.

Run commands from the repository root unless stated otherwise. See
[TESTING.md](TESTING.md) for the integration-test map,
[RELEASE-CHECKLIST.md](RELEASE-CHECKLIST.md) for the release sequence, and
[COMPLIANCE.md](COMPLIANCE.md) / [COMMERCIAL-GRADE.md](COMMERCIAL-GRADE.md) for
the underlying audit findings.

## Prerequisites

- Rust **1.97 or newer**; CI pins 1.97.1 and [Cargo.toml](../Cargo.toml) sets
  `rust-version = "1.97"`.
- Linux development headers for `cpal`/`rodio` and `eframe`/`winit`:
  `build-essential pkg-config libasound2-dev libxcb-render0-dev
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`. `libssl-dev` is not
  needed: TLS uses rustls with ring.
- Python 3 (standard library only) for the `tools/check-*.py` and
  `tools/skin_sanity.py` checkers.
- For Android: JDK 17, Android SDK Platform 35, Build-Tools 35.0.0+ and
  `android/local.properties` with `sdk.dir` (see [../android/README.md](../android/README.md)
  and [ANDROID-SETUP.md](ANDROID-SETUP.md)).

The CI matrix lives in [../.github/workflows/build.yml](../.github/workflows/build.yml):
`format` (Ubuntu), `linux` (Ubuntu, clippy + tests + debug build),
`windows` and `macos` (compile check only). Documentation-only commits skip CI
via `paths-ignore: ['docs/**', '**.md']`, so a green status on a docs commit says
nothing about code. The Python/shell checkers, the plugin-API check and the
Android build are local checks, not CI jobs.

## 1. Rust toolchain gates

| Command | Proves | Exit status in CI |
| --- | --- | --- |
| `cargo fmt --check` | All Rust sources match `rustfmt`; no diff | Fails the `format` job on any diff |
| `cargo clippy --all-targets --locked` | All targets compile and pass lints; `Cargo.lock` needs no update | Warnings are reported but **do not fail** the job; compile errors do |
| `cargo test --locked --all-targets` | Library, binary and every `tests/*.rs` integration binary compile and all assertions pass | Fails the `linux` job |
| `cargo build --release --locked` | Release-profile binary links cleanly (`opt-level = 2`, thin LTO, stripped) | Not in CI (CI runs `cargo build --locked` debug on Linux and `cargo check --all-targets --locked` on Windows/macOS) |

`--locked` makes Cargo fail if `Cargo.lock` would change; `--all-targets`
includes lib, bin, tests, examples and benches. All Rust tests live in `tests/`
as separate integration binaries, with shared `Sandbox` / `env_lock` helpers in
`tests/common/mod.rs`; there are no `#[cfg(test)]` blocks in `src/`. HTTP tests
bind local ephemeral TCP ports rather than using the internet.

**Interpreting failures**

- `cargo fmt --check`: lists file diffs. Apply `cargo fmt`, then review what
  changed; this is purely mechanical.
- `cargo clippy --all-targets --locked`: compiler errors block the build; lint
  warnings are hygiene debt (see [COMMERCIAL-GRADE.md](COMMERCIAL-GRADE.md)).
  A clean exit with warnings is not a clean lint report. `scripts/release.sh`
  also runs clippy without `-D warnings`, so warnings are non-fatal there too.
- `cargo test --locked --all-targets`: read the first compiler error before
  test failures — compile errors in one integration binary stop that build
  before tests run. Test failures carry the `tests/<area>.rs` file and line;
  rerun one binary with `cargo test --locked --test <name>` or one test by name
  filter. Isolated config/cache directories are used by `Sandbox`, so a failure
  under `tests/cli.rs`, `tests/persistence.rs` or `tests/app_contract.rs` can
  also indicate leaked environment variables or leftover sandbox state;
  `tests/performance.rs` has timing budgets sensitive to a loaded machine.
- `cargo build --release --locked`: link errors or missing system headers
  usually point to an incomplete Linux prerequisite list above. The artifact is
  `target/release/soundgiraffe` (or `.exe` on Windows).
- Windows/macOS portability: run `cargo check --all-targets --locked` on those
  hosts. A platform-gated backend that fails there is not caught by the Linux
  test run.

## 2. `scripts/release.sh`

```sh
scripts/release.sh            # --icons also regenerates and checksums icons
```

Under `set -eu` it runs, in order: `cargo fmt --check`,
`cargo clippy --all-targets --locked`, `cargo test --locked --all-targets`,
`cargo build --release --locked`, then prints SHA-256 checksums of
`target/release/soundgiraffe` (or `target/release/soundgiraffe.exe`). On macOS it
also runs `sh packaging/macos/bundle.sh` and checksums the `.app` binary,
`.icns` and `Info.plist`. With `--icons` it first runs
`sh packaging/icons.sh` and checksums the regenerated raster icons.

**Interpreting failures:** it stops at the first failing cargo command, so the
failure has the same meaning as in section 1. Checksums are printed only after
all cargo gates succeed. The script does not run the Python/shell checkers,
the plugin-API check or the Android build.

## 3. Static repository checkers

All are read-only and stdlib-only. The Python checkers print `PASS`/`FAIL` per
check plus `Summary: N passed, N failed` and exit 1 on any failure; the shell
checkers print `PASS`/`FAIL` and a failure (and warning) count and exit 1 when
there are failures.

### `python3 tools/check-assets.py`

Validates binary and referenced assets:

- `README.md` local Markdown links (external, `mailto:` and `#` anchors are
  skipped); at least one local link must exist.
- Screenshots under `docs/screenshots/`, with exact dimensions for
  `desktop-modern-dark.png` (1440x900), `desktop-winamp-classic.png`
  (1100x980), `android-phone.png` (440x940) and `android-auto.png` (1024x640);
  PNG chunks are checked for signature, IHDR, IEND and CRC.
- PNG icons: `docs/icon.png` (512x512), `packaging/macos/icon.png`
  (1024x1024), `packaging/icons/*.png` for the size set
  `{16, 22, 24, 32, 48, 64}` with each file's dimensions matching its stem, and
  `android/app/src/main/res/mipmap-*/ic_launcher.png`.
- `packaging/windows/soundgiraffe.ico` (at least 7 embedded PNG/BMP images),
  `packaging/macos/soundgiraffe.icns` (chunks), `docs/icon*.svg` (`<svg>` root).
- `tools/skins/*.wsz` (intact ZIP, parseable `skin.xml`, at least one BMP/PNG
  with valid headers) and `tools/skins/*.sgskin` (12 palette keys, `dark`
  boolean, `#RRGGBB` colour values).
- `examples/plugins/libhello.so` (ELF header), printed as `SKIP` when absent.

**Failure interpretation:** a `FAIL` line names the asset and the reason
(missing link target, wrong dimensions, bad CRC, missing palette key, corrupt
ZIP). Regenerate icons with `sh packaging/icons.sh` when SVG sources changed;
regenerate sample skins with `python3 tools/make_skin.py`; build example native
plugins with `examples/plugins/build.sh` if you want `libhello.so` checked
rather than skipped. A `SKIP` line is not a failure.

### `./tools/check-cross-platform.sh`

Read-only `grep` audit of `src/*.rs`, `build.rs`, `Cargo.toml`, `Cargo.lock`
and `.github/workflows/build.yml`. It forbids hardcoded `/home/` or `/Users/`
paths, Windows drive/user paths, `std::os::(unix|windows)` or `libc::` calls,
Unix socket APIs, hardcoded `.so`/`.dylib`/`.dll` string literals in code
(comment mentions are allowed), `cmake`/`aws-lc-rs`/`native-tls`/`openssl-sys`
dependencies, and ungated `gsettings` outside `src/desktop.rs`'s
Windows/macOS early return. It also requires the expected platform-gating
tokens in `paths.rs`, `settings.rs`, `main.rs`, `build.rs`, `plugins.rs`,
`app.rs`, `web.rs`, `audio.rs`, `sync.rs` and `Cargo.lock`, LF line endings in
`src/*.rs`, `build.rs` and CI, plus the Linux ALSA/X11 dev packages, Windows
and macOS runners, toolchain 1.97.1 and two `cargo check --all-targets --locked`
commands in CI. See [CROSS-PLATFORM.md](CROSS-PLATFORM.md).

**Failure interpretation:** `FAIL` lines print the offending `file:line` hits
or the list of missing expected tokens. A new OS-specific API, hardcoded path,
or build dependency will be caught here before it breaks the Windows/macOS
compile job. Removing or renaming a required symbol can fail the "expected
integration" checks even if the code works; verify whether the gate or the code
is stale. The warning counter in the script is always 0.

### `python3 tools/check-docs.py`

Checks the documentation surface:

- Every relative Markdown link in `README.md` and `docs/*.md` resolves on disk
  (external URLs, `mailto:`, `tel:`, `data:` and same-page `#` links are skipped).
- Every image embedded in `README.md` exists and is a valid PNG.
- Every `--flag` token in [CLI.md](CLI.md) appears in `src/main.rs`.
- Required docs [FEATURE-MATRIX.md](FEATURE-MATRIX.md) and
  [COMPLIANCE.md](COMPLIANCE.md) exist.
- No forbidden competitor name appears in `README.md`, `Cargo.toml`,
  `docs/*.md`, `src/` or `android/` (skipping `.gradle`, `.kotlin`, `build`
  directories and binary/media extensions).

**Failure interpretation:** the failing check names the doc file and the missing
link target, flag or `file:line` brand hit. A broken link usually follows a
rename or move; a CLI flag failure means either `docs/CLI.md` documents a flag
that no longer exists or `src/main.rs` gained a flag that needs documenting.
Brand hits are checked case-insensitively and block release; rewrite the
wording rather than suppressing the check. External URLs are **not** fetched,
so this gate proves local link resolution, not remote availability.

### `python3 tools/check-commercial-grade.py`

Eight static sections covering source hygiene and runtime bounds:

1. No `#[cfg(test)]` or `#[test]` in `src/`.
2. No forbidden competitor name in product text sources.
3. Bounded HTTP in `src/web.rs` and `src/audio.rs`: `web::agent` has a global
   timeout, `web::get_bounded` enforces a byte limit, no ad-hoc HTTP clients
   outside `web::agent`, and every `.call()` uses the shared agent with a bound
   or a bounded stream.
4. Sync server hardening in `src/sync.rs`: constant-time bearer-token
   comparison, `MAX_REQUEST_BYTES` body cap and `MAX_CONCURRENT` cap.
5. Bounded caches, queues and library scan: cover-texture cache cap with
   eviction in `src/app.rs`, queue/log cap or `mpsc::sync_channel`, and
   `MAX_SCAN_DEPTH`, `MAX_SCAN_FILES` and `MAX_*_BYTES` enforced in
   `src/library.rs`.
6. CI OS jobs: `linux` on ubuntu, `windows` on windows, `macos` on macos.
7. At least 25 `*.rs` integration-test files under `tests/`.
8. `docs/COMMERCIAL-GRADE.md` exists.

**Failure interpretation:** these are regex/source-shape checks over named
functions and constants. A failure can be a real hardening regression (an
unbounded request, a growing cache, a non-constant-time token comparison) or a
false alarm caused by renaming a function/constant or moving code; inspect the
cited `file:line` before deciding. It does not execute the network or sync code.

### `python3 tools/check-feature-coverage.py`

Checks that documented feature families map to real, non-empty implementing
files (Library/tags, Playback/FX, Skins/UI, Extensibility/sync, including
Android Kotlin files and two PNG screenshots), that Rust tests live in `tests/`
rather than `src/`, that the version-1 constants agree with their specs, and
that no forbidden competitor name appears in product text sources. Version-1
checks are:

- `src/sgpl.rs`: `SGPL_FORMAT: &str = "sgpl"` and `SGPL_VERSION`,
  `MIN_SUPPORTED_VERSION`, `MAX_SUPPORTED_VERSION` all `u32 = 1`.
- `src/sync.rs`: `API_VERSION: u32 = 1`, `SYNC_STATE_API_VERSION: u32` equal to
  `API_VERSION` or `1`, and `/api/v1/` routes present.

**Failure interpretation:** a missing or empty file means a claimed feature has
no implementation at the expected path; a version failure means code drifted
from the version-1 formats documented in [SGPL.md](SGPL.md),
[SYNC.md](SYNC.md), [MULTITRACK.md](MULTITRACK.md) and
[BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md). Its version checks cover only
`src/sgpl.rs` and `src/sync.rs`; the wider Rust, Android and documentation
version-1 audit lives in `python3 tools/check-v1-constants.py` below.

### `python3 tools/check-ci.py`

Parses [../.github/workflows/build.yml](../.github/workflows/build.yml) with a
small stdlib YAML-subset parser and checks the CI contract: `push`,
`pull_request` and `workflow_dispatch` triggers, `permissions.contents: read`,
a `concurrency` group, jobs `format`, `linux`, `windows`, `macos` on their
expected runners, `toolchain: 1.97.1` in every job, the required cargo commands
per job (`fmt --check`; `clippy --all-targets --locked`,
`test --locked --all-targets`, `build --locked`; two
`check --all-targets --locked`), and `libasound2-dev` plus X11 `-dev` packages
in the Linux apt step.

**Failure interpretation:** a parse error means the workflow used YAML syntax
outside the small supported subset (mappings, sequences, block scalars, inline
lists, comments); otherwise a `FAIL` line identifies the dropped or changed
job, runner, toolchain, command or dev package. This validates the workflow
file's shape, not GitHub's execution of it.

### `python3 tools/check-v1-constants.py`

Audits version-1 consistency across Rust, Android and documentation:

- Rust constants: `SGPL_VERSION`, `MIN_SUPPORTED_VERSION` and
  `MAX_SUPPORTED_VERSION` in `src/sgpl.rs`, `API_VERSION` and
  `SYNC_STATE_API_VERSION` in `src/sync.rs` (with no `"api_version": 2`),
  `BUNDLE_VERSION` in `src/usb_sync.rs`, and `SESSION_VERSION`, the
  `.sgsession` extension and version enforcement in `src/multitrack.rs`.
- Version-1 statements in [SGPL.md](SGPL.md), [SYNC.md](SYNC.md),
  [MULTITRACK.md](MULTITRACK.md) and [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md).
- Android constants: `VERSION` in `SgplCodec.kt` and `UsbSyncManager.kt`,
  `PEER_PROTOCOL_VERSION` in `BluetoothPeerSync.kt`, the `UsbManifest.version`
  default and the peer wire version check.
- No stale sync-API version-2 claims in `docs/` and `src/` text files, and no
  stale version-2 sync/SGPL claims in the four version docs.

**Failure interpretation:** `FAIL` lines name the `file` and constant (with the
value found), the documentation pattern not matched, or `file:line` hits from
the stale-version scan. A mismatch means code or docs drifted from the version-1
formats in [SGPL.md](SGPL.md), [SYNC.md](SYNC.md), [MULTITRACK.md](MULTITRACK.md),
[BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) and the Android peer protocol in
[PEER-SYNC.md](PEER-SYNC.md). This is a source-shape check; it does not run
Rust or Android tests.

### `python3 tools/check-android-sync.py`

Static gate verifying the Android sync implementation matches desktop Sync v1:

1. `AndroidManifest.xml`: required permissions (`INTERNET`,
   `ACCESS_NETWORK_STATE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`,
   `BLUETOOTH_CONNECT`, `BLUETOOTH_SCAN`) and the `CarAppService` `MEDIA`
   category.
2. `SyncClient.kt`: `DISCOVERY_PORT = 4784`, `discoverDesktop` /
   `fetchSyncState` / `pushDelta`, `Range` resume in `downloadTrack`, and
   `X-SG-*` metadata headers in `uploadTrack`.
3. `PeerWifiSync.kt`: `PEER_PORT = 4785`, `DISCOVERY_PORT = 4786`, and the
   `/api/v1/sync/state`, `/api/v1/files` and `/api/v1/sync/delta` routes.
4. Bluetooth: `SPP_UUID` in `BluetoothSync.kt`,
   `PEER_PROTOCOL_VERSION = 1` and the six `PeerMessageType` values
   (`HELLO`, `PLAYLIST`, `TRACK`, `CHUNK`, `DONE`, `ERROR`) in
   `BluetoothPeerSync.kt`.
5. `UsbSyncManager.kt` and `SgplCodec.kt`: `BUNDLE_DIR = "SoundGiraffe"`,
   `MANIFEST = "soundgiraffe-sync.json"` and `VERSION = 1` in both files.
6. `SyncScreen.kt`: the primary Wi-Fi/LAN section before the peer section, and
   the `PeerTransport` order `WIFI`, `USB`, `BLUETOOTH` with its
   `when (peerTransport)` dispatch.

**Failure interpretation:** `FAIL` lines name the missing permission, constant,
route, function or transport ordering. This gate checks declarations and
structure, not runtime behaviour or security guarantees; pair it with the
Android JVM unit tests in section 4, [PEER-SYNC.md](PEER-SYNC.md) for the
phone-to-phone protocol and [ANDROID-SECURITY.md](ANDROID-SECURITY.md) for the
permission and threat model.

### `./tools/check-plugin-api.sh`

Proves third-party plugin authors can build against the public API without app
sources. The script copies only `include/soundgiraffe_plugin.h`,
`crates/sg-plugin-api`, `examples/plugins/hello.c`,
`examples/plugins/gain_ladspa.c` and `examples/plugins/rust-plugin/` into a
temporary sandbox (and removes it on exit), then:

- Confirms the sandbox has no `src/`, `Cargo.toml` or `build.rs`.
- Compiles `hello.c` and `gain_ladspa.c` with
  `cc -std=c11 -Wall -Wextra -shared -fPIC -Iinclude`.
- Builds `rust-plugin` with `cargo build --release` and checks
  `crates/sg-plugin-api` with `cargo check`.
- Uses `nm -D --defined-only` to verify `soundgiraffe_plugin_entry` in the C
  and Rust shared libraries and `ladspa_descriptor` in the LADSPA library.

**Failure interpretation:** a compile or export failure means the public header
or crate depends on private app sources, lacks a needed dependency, or no
longer exports the ABI symbol. Requires `cc`, `nm` and `cargo` (with cached
crates or network access). `nm -D` is an ELF/Linux tool; on macOS an export
check can fail for tooling reasons even when the symbol exists — see
[PLUGIN-DEVELOPMENT.md](PLUGIN-DEVELOPMENT.md).

### `python3 tools/skin_sanity.py [paths...]`

A read-only inspector, defaulting to `tools/skins/*`. It mirrors
`src/skins.rs::parse_skin_metadata` and `load_zip` and prints the palette and
bitmap entries as the loader sees them, flagging metadata the loader ignores:
`<color key=...>` declarations, unknown JSON keys, embedded `.sgskin`/`.json`
files inside a `.wsz`, invalid hex colours (`[INVALID HEX -> Color32::GRAY]`),
unreadable or >4096px bitmaps, and the fact that only `MAIN.BMP` is rendered
and `.wsz`/`.zip` XML/INI cannot set `dark`.

**Failure interpretation:** exit 1 means a corrupt ZIP/JSON, an unreadable file
or no skin files found. Diagnostic notes about ignored metadata are *not*
failures; they explain why a skin looks different from its source metadata.
Pair with `soundgiraffe --list-skins` to check the desktop loader's own view,
and see [SKINS.md](SKINS.md).

## 4. Android gates

### JDK 17 Gradle build and JVM unit tests

```sh
cd android
JAVA_HOME=/path/to/jdk17 ./gradlew assembleDebug testDebugUnitTest
```

Android Gradle Plugin 8.7.3 requires **JDK 17** (JDK 21 also works with Gradle
8.9 in this tree; the default JDK 25 causes Gradle 8.9 to fail immediately).
Requires Android SDK Platform 35, Build-Tools 35.0.0+, `sdk.dir` in
`android/local.properties` (or `ANDROID_HOME`/`ANDROID_SDK_ROOT`) and accepted
SDK licences.

This proves the Kotlin sources compile, the JUnit 4 JVM unit tests under
`android/app/src/test/java/com/soundgiraffe/app/` pass, and
`android/app/build/outputs/apk/debug/app-debug.apk` is produced. Results are
written to `android/app/build/test-results/testDebugUnitTest/*.xml` and
`android/app/build/reports/tests/testDebugUnitTest/index.html`. There are no
`android/app/src/androidTest` instrumented or UI tests; Android Auto car UI is
checked manually with the Desktop Head Unit after `installDebug` (see
[ANDROID-AUTO.md](ANDROID-AUTO.md) and [../android/README.md](../android/README.md)).

**Failure interpretation:** an immediate Gradle launch failure points to the
wrong JDK; SDK/licence/platform errors point to the local Android SDK setup;
a `FAILED` task with test XML details names the failing Kotlin test and
assertion. This gate is local, not wired into `.github/workflows/build.yml`.
The `SyncClientTest`, `SgplCodecTest`, `UsbSyncManagerTest`,
`BluetoothPeerSyncTest` and `PeerWifiSyncTest` cases are described in
[PEER-SYNC.md](PEER-SYNC.md) and [SYNC.md](SYNC.md); what these unit tests and
the static gates do **not** prove about runtime permissions, cleartext traffic
or secret storage is documented in [ANDROID-SECURITY.md](ANDROID-SECURITY.md).

### `./tools/test_sync_emulator.sh [apk]` — optional, CPU intensive

An end-to-end diagnostic smoke test of the Android app talking to the desktop
`--sync-serve`. Requires a writable `/dev/kvm`, about 7 GB free disk,
`ANDROID_HOME` (defaults to `/home/markus/Android/Sdk`), `curl`, a built
`target/debug/soundgiraffe`, and defaults the APK to
`android/app/build/outputs/apk/debug/app-debug.apk`. It installs the emulator
and `system-images;android-35;google_apis;x86_64`, creates AVD `sg_sync_test`
under `/tmp/opencode/avd-sg_sync_test`, starts an isolated desktop sync server
on port 4783 with token `sg-emulator-test-token` and `SG_CONFIG_DIR`
`/tmp/opencode/sg-sync-config`, boots a headless AVD with KVM and
`swiftshader_indirect`, requests `/api/v1/ping` with the bearer token from both
host (`curl`) and emulator (`toybox nc`), installs the APK, writes its
`shared_prefs` to point at the host server, launches `MainActivity` and prints
filtered `logcat`. A trap kills the server and emulator on exit.

**Failure interpretation:** "No writable /dev/kvm" means no hardware
acceleration; sdkmanager/avdmanager errors usually mean missing licences or
disk space; a hang before "Boot completed" means the AVD never set
`sys.boot_completed` (SwiftShader is slow); an HTTP 401 means token mismatch,
and a connection error means the host IP from `hostname -I` is unreachable from
the emulator. This is a smoke test that prints responses and logcat for human
inspection rather than an assertion suite — read the two ping responses and the
logcat output, and stop the emulator and server when finished. See
[BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) and [SYNC.md](SYNC.md).

## 5. GitHub repository gate: `gh repo view`

```sh
gh repo view
gh repo view nihilus/SoundGiraffe --json nameWithOwner,url,description,isPrivate,createdAt,pushedAt,defaultBranchRef
gh run list --limit 10
gh auth status
```

Proves the authenticated `gh` CLI resolves the working directory's `origin`
remote to a real GitHub repository and reports its metadata (owner/name, URL,
description, visibility, creation/push times, default branch). `gh run list`
shows GitHub Actions run history; [COMPLIANCE.md](COMPLIANCE.md) uses this gate
for its repository-existence requirement.

**Failure interpretation:** "not logged in to any GitHub hosts" requires `gh auth
login` with existing authorized credentials (never create a token just to run a
check); a wrong repository name means `git remote -v` does not point where
expected. `gh repo view` is **not** a build or test gate: a green check does
not imply CI passed. Note that the *remote* description can still contain a
forbidden competitor name even when every in-repo checker passes; that is a
remote metadata gap fixed with `gh repo edit --description ...`, not by editing
a tracked file (see [COMPLIANCE.md](COMPLIANCE.md), section 12).

## Suggested order

1. `cargo fmt --check` → `cargo clippy --all-targets --locked` →
   `cargo test --locked --all-targets` → `cargo build --release --locked`
   (or simply `scripts/release.sh`).
2. `python3 tools/check-assets.py`, `./tools/check-cross-platform.sh`,
   `python3 tools/check-docs.py`, `python3 tools/check-commercial-grade.py`,
   `python3 tools/check-feature-coverage.py`, `python3 tools/check-v1-constants.py`,
   `python3 tools/check-android-sync.py`, `python3 tools/check-ci.py`,
   `./tools/check-plugin-api.sh`, `python3 tools/skin_sanity.py`.
3. `(cd android && JAVA_HOME=/path/to/jdk17 ./gradlew assembleDebug testDebugUnitTest)`;
   optionally `./tools/test_sync_emulator.sh` when `/dev/kvm` is available.
4. `gh repo view` for remote repository identity and CI run history.
