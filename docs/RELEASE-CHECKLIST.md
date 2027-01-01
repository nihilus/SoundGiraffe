# Release checklist

Run every command from the repository root unless stated otherwise. Replace
`X.Y.Z` with the version in `Cargo.toml` (currently `0.1.0`); the Git tag is
`vX.Y.Z`. Each check must pass before tagging.

## 1. Pre-release housekeeping

- [ ] Work on a clean tree; commit or stash unrelated changes, including any
      generated icons, screenshots, skins or documentation (`git status --short`).
- [ ] Confirm `Cargo.lock` is in sync (`cargo metadata --locked >/dev/null`) and
      the Rust toolchain is 1.97 or newer (CI pins 1.97.1).
- [ ] If `docs/icon.svg` or `docs/icon-small.svg` changed, regenerate the
      committed raster icons before running the asset checks (needs Inkscape
      and Python 3):

  ```sh
  sh packaging/icons.sh
  # or: scripts/release.sh --icons   (icons + checks + release build + checksums)
  ```

  This writes `docs/icon.png`, `packaging/macos/icon.png`,
  `packaging/icons/*.png`, `packaging/windows/soundgiraffe.ico` and
  `packaging/macos/soundgiraffe.icns`; commit the regenerated files.
- [ ] If the UI or skins changed, refresh the README screenshots under
      `docs/screenshots/` (`tools/capture_gui.py` for live captures,
      `tools/render_winamp_preview.py` for `desktop-winamp-classic.png`), then
      confirm the four images embedded in `README.md` still resolve and keep the
      sizes enforced by `tools/check-assets.py`:
      `desktop-modern-dark.png` 1440x900, `desktop-winamp-classic.png` 1100x980,
      `android-phone.png` 440x940, `android-auto.png` 1024x640.

## 2. Formatting, lint, tests and build

- [ ] Formatting (fails CI on any diff):

  ```sh
  cargo fmt --check
  ```

- [ ] Linux prerequisites (ALSA for `cpal`/`rodio`, X11 headers for
      `eframe`/`winit`; no `libssl-dev`, TLS is rustls/ring):

  ```sh
  sudo apt-get install -y build-essential pkg-config libasound2-dev \
    libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
  ```

- [ ] Clippy, full test suite and release build:

  ```sh
  cargo clippy --all-targets --locked
  cargo test --locked --all-targets
  cargo build --release --locked
  ```

  `scripts/release.sh` runs all four commands above and prints SHA-256
  checksums of `target/release/soundgiraffe` (and on macOS also runs
  `sh packaging/macos/bundle.sh` and checksums the `.app` contents).
- [ ] On Windows (MSVC) and macOS, run the compile-only gate from
      `.github/workflows/build.yml`:

  ```sh
  cargo check --all-targets --locked
  ```

## 3. Automated gates

All static gates are read-only; the Python checkers use only the standard
library and print `PASS`/`FAIL` per check. See [VERIFICATION.md](VERIFICATION.md)
for what each gate proves, how to interpret a failure, and the full checker
list and suggested order.

- [ ] Assets (README links, screenshots, icons, sample skins, example native
      plugin; read-only, stdlib-only):

  ```sh
  python3 tools/check-assets.py
  ```

- [ ] Cross-platform static audit (read-only):

  ```sh
  ./tools/check-cross-platform.sh
  ```

- [ ] Documentation consistency (relative links, README screenshots, CLI flags
      in `docs/CLI.md` vs `src/main.rs`, required docs
      `docs/FEATURE-MATRIX.md` and `docs/COMPLIANCE.md`, forbidden names):

  ```sh
  python3 tools/check-docs.py
  ```

- [ ] Feature coverage ([`tools/check-feature-coverage.py`](../tools/check-feature-coverage.py):
      implementing files for the four documented feature families, Rust tests
      in `tests/` rather than `src/`, SGPL and Sync API version-1 constants,
      forbidden names):

  ```sh
  python3 tools/check-feature-coverage.py
  ```

- [ ] Version-1 constants ([`tools/check-v1-constants.py`](../tools/check-v1-constants.py):
      Rust, Android and documentation version-1 constants for SGPL, Sync,
      USB bundles and `.sgsession`, plus no stale later-version claims):

  ```sh
  python3 tools/check-v1-constants.py
  ```

- [ ] Android sync consistency ([`tools/check-android-sync.py`](../tools/check-android-sync.py):
      manifest permissions and Car App registration, `SyncClient.kt`, peer
      Wi-Fi/LAN routes, Bluetooth SPP/peer protocol, USB/SGPL codec versions
      and `SyncScreen.kt` transport ordering):

  ```sh
  python3 tools/check-android-sync.py
  ```

- [ ] Public plugin API ([`tools/check-plugin-api.sh`](../tools/check-plugin-api.sh):
      builds the C and Rust example plugins and `crates/sg-plugin-api` in a
      sandbox containing only public API files, and checks exported ABI
      symbols; needs `cc`, `nm`, `cargo` and is ELF/Linux-oriented):

  ```sh
  ./tools/check-plugin-api.sh
  ```

- [ ] CI workflow contract (optional extra gate, if `tools/check-ci.py` is
      present):

  ```sh
  python3 tools/check-ci.py
  ```

## 4. Sample skins and plugins

- [ ] Validate the shipped skin samples under `tools/skins/` (`*.wsz`, `*.sgskin`)
      both mechanically and through the loader's eye:

  ```sh
  python3 tools/skin_sanity.py tools/skins/*
  soundgiraffe --list-skins
  ```

  Regenerate sample skins with `python3 tools/make_skin.py` if needed (see
  `--help` for `--out-dir`, `--stem`, `--name`, `--author`, `--midnight`).
- [ ] Validate the example plugin manifests and native library under
      `examples/plugins/` (`hello.sgplugin`, `hello-native.sgplugin`,
      `libhello.so` on Linux):

  ```sh
  cargo run --locked -- --list-plugins examples/plugins
  cargo test --locked --test native_plugin
  ```

## 5. Android companion app

- [ ] JDK 17 (or 21) and Android SDK Platform 35 + Build-Tools 35.0.0+ installed,
      `android/local.properties` has `sdk.dir`; from `android/`:

  ```sh
  cd android
  ./gradlew testDebugUnitTest assembleDebug
  sha256sum app/build/outputs/apk/debug/app-debug.apk
  ```

  Record the APK SHA-256 in the release notes. Gradle 8.9 fails on JDK 25;
  set `JAVA_HOME` to JDK 17 or 21 if needed. Unit test results are under
  `android/app/build/test-results/testDebugUnitTest/`.

## 6. Tag, push and publish

- [ ] Tag the commit that passed the checks and push branch and tag:

  ```sh
  git tag -a vX.Y.Z -m "SoundGiraffe vX.Y.Z"
  git push origin HEAD:main
  git push origin vX.Y.Z
  ```

- [ ] Create the GitHub release with the existing authenticated `gh` CLI
      (do **not** create a token); attach the built artifacts and their
      checksums:

  ```sh
  gh release create vX.Y.Z \
    target/release/soundgiraffe \
    android/app/build/outputs/apk/debug/app-debug.apk \
    --title "SoundGiraffe vX.Y.Z" --generate-notes
  ```

  Add the macOS `target/SoundGiraffe.app` bundle (or archive) and Windows
  `soundgiraffe.exe` when building on those hosts, plus the recorded SHA-256
  sums in the release notes.
