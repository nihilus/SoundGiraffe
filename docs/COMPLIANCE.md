# Compliance audit — SoundGiraffe

Read-only audit of `/home/markus/SoundGiraffe` against the stated requirements.
Snapshot: **2027-01-02 09:18 CET** (`Europe/Stockholm`), based on the single
`Initial commit` with uncommitted Android parity/UI work in the working tree.
The tree is being edited concurrently by another session, so counts are
point-in-time measurements and every number below has a re-runnable command.
This docs refresh updated `docs/PARITY.md`, `docs/FEATURE-MATRIX.md`,
`docs/FEATURE-COVERAGE.md`, `docs/COMPLIANCE.md`,
`docs/ANDROID-SECURITY.md` and `android/README.md`; no source, test, CI,
Android code or GitHub metadata was modified by this docs refresh.

## Summary

| # | Requirement | Status | Core evidence |
| --- | --- | --- | --- |
| 1 | Rust + egui desktop app `SoundGiraffe`, polished Light/Dark/Follow OS themes, Winamp-style skins (`.wsz`/`.zip`/`.sgskin`) with 90s look | **Met** | `Cargo.toml`, `src/app.rs`, `src/theme.rs`, `src/skins.rs`, `src/desktop.rs`, `tools/skins/` |
| 2 | Icons, workflows and basic structures from `~/HexCraft` and `~/DecompilationCraft` | **Met** | `packaging/icons.sh`, `packaging/icons/`, `.github/workflows/build.yml`, `src/settings.rs`, `src/plugins.rs`, `src/web.rs`, `README.md` |
| 3 | GitHub project created with `gh` called `SoundGiraffe` | **Met** | `gh repo view`, `gh api repos/nihilus/SoundGiraffe` |
| 4 | Android app similar in scope to a full music manager, with Android Auto and an APK | **Met** (feature/security gaps, see §4) | `android/app/src/main/`, `android/app/build/outputs/apk/debug/app-debug.apk` |
| 5 | Cross-platform Linux / Windows / macOS | **Met** (no CI run on HEAD, see §5) | `.github/workflows/build.yml`, `src/paths.rs`, `build.rs`, `packaging/`, `docs/CROSS-PLATFORM.md` |
| 6 | Plugin system | **Met** | `src/plugins.rs`, `crates/sg-plugin-api/`, `include/soundgiraffe_plugin.h`, `examples/plugins/`, `docs/PLUGINS.md` |
| 7 | Android sync (Sync v1 + Wi-Fi discovery, USB bundle, Bluetooth peer sync) | **Met** (cleartext/security gaps, see §7) | `src/sync.rs`, `src/usb_sync.rs`, `android/.../data/{SyncClient,PeerWifiSync,UsbSyncManager,BluetoothSync,BluetoothPeerSync,SgplCodec}.kt`, `docs/SYNC.md`, `docs/PEER-SYNC.md` |
| 8 | Cover art & lyrics from web services | **Met** (desktop + Android embedded/remote/LRCLIB synced LRC, see §8) | `src/web.rs`, `android/.../data/LibraryRepository.kt`, `android/.../data/LrcParser.kt`, `android/.../ui/screens/NowPlayingScreen.kt`, `docs/COVER-ART-LYRICS.md`, `tests/cover_lyrics.rs`, `android/.../LrcParserTest.kt` |
| 9 | Web radio | **Met** | `src/radio.rs`, `src/audio.rs` ICY metadata, `android/.../screens/RadioScreen.kt`, `docs/PODCASTS-RADIO.md` |
| 10 | Persistence of settings/playlists on exit and reload | **Met** (now includes `session.rs` and Android queue state) | `src/app.rs` `on_exit`/`save_session`, `src/session.rs`, `src/settings.rs`, `src/library.rs`, `PlaybackService.kt`, `tests/persistence.rs` |
| 11 | Tests out of `./src` and into `./tests` | **Met** — 0 in `src/`, 322 `#[test]` across 58 `tests/*.rs` files | `grep -rc '#\[test\]' src/*.rs`, `grep -rh '#\[test\]' tests/ \| wc -l` |
| 12 | No references to a specific competitor's name anywhere in the repo | **Met in product text; denylist literals in 5 checker scripts** (see §12) | `git grep -a -i -l '<forbidden-name>'`, `gh api repos/nihilus/SoundGiraffe --jq .description` |

Additional capabilities verified in this snapshot (they extend the original
requirements rather than replacing them): **MCP server** (67 tools in
`tools/list`: 58 core tools including `loudness_analyze`, plus 9 Last.fm
tools), **EBU R128 / ReplayGain loudness analysis**, **continuous ICY
`StreamTitle` metadata**, **SGPL v1** playlist format, **Last.fm
scrobbling/discovery**, **DAW/multitrack** editing and offline mixdown,
**6 built-in skins + 6 bundled skin files**, Android embedded + remote
artwork, LRCLIB synced LRC lyrics, SAF playlist import/export, advanced query
and duplicate dialogs, persisted playback queue, RSS podcasts, Last.fm client
with automatic scrobbling/pending queue, multi-`.sgskin` import/sync, SAF
backup/restore, AAC microphone recorder, live AudioFX visualizer, polished
Modern/skins UI with a new professional icon, and **11 static checkers** (all
passing in this refresh; results in the open gaps section).

---

## Detailed findings

### 1. Rust + egui desktop app, themes, 6 skins

- `Cargo.toml`: `name = "soundgiraffe"`, `edition = "2024"`,
  `rust-version = "1.97"`, `[[bin]]` `src/main.rs`, `[lib]` `src/lib.rs`,
  dependencies `eframe = "0.37"`, `rodio = "0.23"`, `lofty = "0.26"`,
  `zip = "2"`, `image = "0.25"`, `libloading = "0.9"`, `ureq = "3"`,
  `rustls = "0.23"`, `serde`/`serde_json`, `flacenc`, `md-5`; `winresource`
  for the Windows icon resource. `src/main.rs` calls `eframe::run_native(...)`.
- Light / Dark / Follow OS: `src/theme.rs` (`apply_theme`, `light_visuals`,
  `dark_visuals`, `ThemePreference::System`), `src/app.rs` theme selector,
  `src/desktop.rs` (`gsettings` OS theme resolution on Linux/BSD); Android
  equivalent `android/.../ui/theme/Skin.kt`.
- **6 skins** (documented built-in looks in `docs/SKINS.md`, recognised in
  `src/app.rs` and `src/skins.rs`): `modern`, `chrome`,
  `winamp-classic` (alias `winamp-90s`), `winamp-midnight`, `xmms`,
  `audacity`. There are also **6 bundled skin files** in `tools/skins/`:
  `soundgiraffe-classic.wsz`, `soundgiraffe-demo.wsz`,
  `soundgiraffe-classic.sgskin`, `soundgiraffe-demo.sgskin`,
  `xmms-90s.sgskin`, `audacity-classic.sgskin`.
- Skin formats: `src/skins.rs` (`SkinPack::load` accepts `.sgskin`/`.json`,
  `.wsz`/`.zip` via `zip::ZipArchive`, and directories; `MAIN.BMP`/`.PNG`
  decode up to 4096×4096), classic deck, 10-band EQ, spectrum/oscilloscope and
  playlist editor in `src/app.rs`, `docs/WINAMP-FEATURES.md`, screenshots
  `docs/screenshots/desktop-modern-dark.png`, `desktop-winamp-classic.png`,
  `desktop-chrome.png`. Generators/inspectors: `tools/make_skin.py`,
  `tools/skin_sanity.py`. Tests: `tests/skins.rs`, `tests/theme.rs`.
- **Caveat**: palette visuals are applied, but there is no full bitmap
  coordinate/region compositing; only `MAIN.BMP` is rendered and `.wsz`/`.zip`
  XML/INI cannot set `dark` (`docs/WORKFLOWS.md`, `tools/skin_sanity.py`).
  Follow OS on Windows/macOS relies on eframe/winit, not
  `src/desktop.rs::system_theme()`.

### 2. Icons, workflows and basic structures from `~/HexCraft` and `~/DecompilationCraft`

- `README.md:7-13` states that the layout, icon pipeline, settings handling,
  plugin host and CI workflow follow `HexCraft` and `DecompilationCraft`.
- `diff -u ~/HexCraft/packaging/icons.sh packaging/icons.sh` differs **only**
  in the two output filenames (`soundgiraffe.ico`, `soundgiraffe.icns`).
  Six raster sizes: `packaging/icons/{16,22,24,32,48,64}.png`; also
  `packaging/linux/soundgiraffe.desktop`, `packaging/macos/bundle.sh`,
  `packaging/macos/soundgiraffe.icns`, `packaging/windows/soundgiraffe.ico`,
  `docs/icon.svg`, `docs/icon.png`, `docs/icon-small.svg`.
- `src/settings.rs` hand-rolled `key\tvalue` format, `src/plugins.rs` plugin
  host, `src/web.rs` bounded rustls/ring HTTPS, `src/theme.rs` theme handling,
  and the four-job `.github/workflows/build.yml` follow the same structures.
- `docs/WORKFLOWS.md` documents desktop/Android workflows; `docs/CLI.md`,
  `docs/INSTALL.md`, `docs/FEATURE-MATRIX.md`, `docs/FEATURE-COVERAGE.md`
  complement them.

### 3. GitHub project created with `gh` called `SoundGiraffe`

- `gh repo view nihilus/SoundGiraffe --json
  nameWithOwner,url,description,isPrivate,createdAt,pushedAt,defaultBranchRef`
  → `nihilus/SoundGiraffe`, public, `main`, created
  `2027-01-01T13:53:56Z`, pushed `2027-01-02T01:04:48Z`, description:
  "Music library manager and player in Rust/egui with an Android companion,
  web radio, skins, plugins and sync" (no forbidden competitor name).
- `git remote -v`: `origin https://github.com/nihilus/SoundGiraffe.git`.
  `gh auth status`: logged in as `nihilus`. Creation *by gh* is inferred from
  the authenticated account owning the repo, not proven from a command log.

### 4. Android app, Android Auto, APK

- Kotlin + Jetpack Compose under `android/` (`com.soundgiraffe.app`,
  `compileSdk = 35`, `minSdk = 26`, `targetSdk = 35`; Media3 1.4.1, Car App
  Library 1.4.0, Compose Material3). **35 Kotlin source files** in
  `android/app/src/main/java/com/soundgiraffe/app/`: **19 data/codec/network
  classes**, **10 UI screens**, `playback/PlaybackService.kt`, `MainActivity`,
  `SoundGiraffeApplication`, `ui/PlayerConnection.kt`, `ui/theme/Skin.kt` and
  `car/SoundGiraffeCarService.kt`. Feature wiring:
  - `NowPlayingScreen` loads embedded art with `MediaMetadataRetriever`, falls
    back to remote artwork through `LibraryRepository.fetchRemoteArtwork`
    (iTunes Search then MusicBrainz + Cover Art Archive; bounded reads/caches),
    fetches LRCLIB lyrics on demand and uses `LrcParser` (`activeLineIndex`) for
    synced-line highlighting, auto-scroll and click-to-seek.
  - `LibraryScreen` imports M3U/M3U8/XSPF/PLS/SGPL playlists via SAF and offers
    M3U/XSPF/SGPL export (`PlaylistCodecs`/`SgplCodec`, 4 MiB cap), switches to
    `QueryParser` advanced filtering for field/comparison/AND queries, and has a
    `DuplicateFinder` dialog that can remove duplicate IDs from playlists.
  - `PlaybackService` persists and restores `playback_queue_state` (media IDs,
    index, position, shuffle/repeat, volume) in SharedPreferences on state
    changes, every 2 s while playing and on destroy; drives the live
    `AudioVisualizer` (AudioFX `Visualizer` FFT/waveform for `SpectrumBars`);
    and runs Last.fm automatic now-playing/scrobble polling plus pending-queue
    flush.
  - `WaveformScreen` opens from the Now Playing Waveform button and decodes
    local `file`/`content` URIs with `WaveformAnalyzer` (`MediaExtractor` /
    `MediaCodec`, bounded to 64 MiB input, 32M samples, 15 s decode and 1024
    buckets) with deterministic synthetic fallback for streams or decode
    failures, plus zoom, ruler, click/drag seek and A–B loop.
  - `PodcastClient` / `PodcastStore` / `PodcastScreen` implement bounded RSS
    subscriptions and episode playback (100 feeds/episodes, 4 MiB feed cap);
    `LastFmClient` / `LastFmStore` / `LastFmScreen` implement signed Last.fm
    requests, pending scrobble queue (cap 100), manual controls and automatic
    now-playing/scrobble/failure queueing in `PlaybackService`.
  - `SettingsScreen` imports palette-only `.sgskin`/`.json` files via SAF
    (256 KiB cap), manages up to 32 custom/synced palettes, exports/imports
    JSON backups via SAF (16 MiB cap), and records microphone AAC `.m4a` audio
    through `RecordingManager` after a runtime `RECORD_AUDIO` request.
  - `Skin.kt` provides 9 modes including polished Modern Light/Dark and shared
    skin-driven Compose components, plus adaptive launcher and notification
    icons; Android Auto uses a text skin banner only (no skin bitmaps).
- Android Auto: `SoundGiraffeCarService.kt` (`CarAppService`,
  `androidx.car.app.category.MEDIA`, 5 `ListTemplate` screens: Home, Library,
  Radio, Now Playing, Settings; `HostValidator.ALLOW_ALL_HOSTS_VALIDATOR`),
  registered in `AndroidManifest.xml` with
  `androidx.car.app.minCarApiLevel = 1` and
  `res/xml/automotive_app_desc.xml` (`<uses name="media" />`). Docs:
  `docs/ANDROID-AUTO.md`, `docs/ANDROID-SETUP.md`.
- APK: `android/app/build/outputs/apk/debug/app-debug.apk` — **22,881,000
  bytes** at refresh, mtime `2027-01-02 09:16`, `file` reports Android package
  (APK); `unzip -l` shows 1233 entries / 68,784,202 bytes including
  `classes*.dex`. `*.apk` is gitignored, so this is a local build artifact
  (rebuild with `./gradlew assembleDebug` after later source edits).
- Android JVM unit tests: **96 `@Test` methods across 12 classes** in
  `android/app/src/test/java/com/soundgiraffe/app/`
  (`BluetoothPeerSyncTest`, `DuplicateFinderTest`, `LastFmClientTest`,
  `LrcParserTest`, `ModelsTest`, `PeerWifiSyncTest`, `PlaylistCodecsTest`,
  `PodcastClientTest`, `QueryParserTest`, `SgplCodecTest`, `SyncClientTest`,
  `UsbSyncManagerTest`); `android/app/build/test-results/testDebugUnitTest/`
  XML now has 12 suites / 96 tests / 0 failures / 0 errors / 0 skipped.
- **Honest gaps**: no Android tag reading/writing (MediaStore columns only,
  no `albumArtist`, track/disc, size or comment), no filesystem walker,
  `.wsz`/`.zip` bitmap skin loading (`.sgskin`/`.json` palette import and
  synced list work), no Android Auto skin bitmaps (text banner only), no
  lyrics.ovh fallback or embedded/`USLT`/`.lrc` lyrics, no gapless playback,
  ReplayGain/EBU R128, preamp, stereo balance, crossfade or FX chain, no
  autoplaylist rule editor, no queue screen/reorder/remove, no ICY metadata,
  no Last.fm auth-token exchange UI, no podcast auto-refresh/download/listened
  state, and no calls from screens to `pushPlayCount`/`deletePlaylist`/
  `pushNowPlaying`, or Android CI job. `WaveformScreen` is a single-track
  decoded-peaks/zoom/seek/A–B view (synthetic fallback) with no multi-lane or
  clip-editing timeline; `MixerConsoleScreen` channel-strip gain/pan/mute/solo
  and normalize/crossfade controls are UI-state only with simulated meters
  while EQ/bass reach `PlaybackService` and `AudioVisualizer` drives the live
  spectrum (`docs/DAW-FEATURES.md:20-30,398-408`). `DuplicateFinder` still
  substitutes `path.length` for file size and only removes duplicates from
  playlists; `PlaylistCodecs.exportPls` is not exposed in the export dialog;
  Android recording is microphone-only AAC `.m4a` (10 min cap, no pause/cancel
  UI); Android backup omits audio, caches, podcast feeds, queue and pending
  scrobbles. Cleartext HTTP and permission hardening remain open
  (`docs/ANDROID-SECURITY.md`, §4).

### 5. Cross-platform Linux / Windows / macOS

- `.github/workflows/build.yml`: `format` (`cargo fmt --check`), `linux`
  (ALSA + X11 dev packages, `cargo clippy --all-targets --locked`,
  `cargo test --locked --all-targets`, `cargo build --locked`), `windows` and
  `macos` (`cargo check --all-targets --locked`); Rust 1.97.1 on all runners;
  `paths-ignore: ['docs/**', '**.md']` skips CI on docs-only pushes.
- Platform-specific code: `src/paths.rs` (XDG / `%APPDATA%` / macOS Application
  Support), `src/audio.rs` (ALSA / WASAPI / CoreAudio via `rodio`/`cpal`),
  `src/plugins.rs` (`std::env::consts::DLL_EXTENSION`), `src/desktop.rs`,
  `build.rs` (`winresource`), `packaging/{linux,macos,windows}/`,
  `tools/check-cross-platform.sh`, `docs/CROSS-PLATFORM.md`.
- **Gap**: `gh run list --limit 10` still shows only one run,
  `53148333815` ("Initial SoundGiraffe README", head `ef14a0c5`, failure),
  from an early commit. **No CI run exists for the current HEAD**, so
  Windows/macOS compilation of the current tree is unproven by CI.
  `tools/check-cross-platform.sh` now reports 0 failures and 0 warnings.

### 6. Plugin system

- `src/plugins.rs`: `ABI_VERSION = 1`,
  `ENTRY_SYMBOL = b"soundgiraffe_plugin_entry\0"`, built-in Rust plugins,
  `DeclarativePlugin`, `PluginHost` (`register_rust`, `register_declarative`,
  `load_native`, `load_manifests`, `run_all`, `run_named`), `libloading`.
- Public API without app sources: `include/soundgiraffe_plugin.h`,
  `crates/sg-plugin-api/`, `examples/plugins/hello.c`, `gain_ladspa.c`,
  `rust-plugin/`, `examples/plugins/build.sh`, compiled `.so` examples.
  Docs: `docs/PLUGINS.md`, `docs/PLUGIN-DEVELOPMENT.md`,
  `docs/PLUGIN-COMPATIBILITY.md`. `./tools/check-plugin-api.sh` passed
  (0 failures) compiling C and Rust examples and checking exported symbols.

### 7. Sync v1: Wi-Fi discovery, USB bundle, Bluetooth peer sync

- **Desktop server** `src/sync.rs`: `API_VERSION = 1`,
  `SYNC_STATE_API_VERSION = 1`, `DISCOVERY_PORT = 4784` (UDP `SG_DISCOVER`
  beacon on LAN binds), `MAX_REQUEST_BYTES = 1 MiB`,
  `MAX_UPLOAD_BYTES = 128 MiB`, `MAX_CONCURRENT = 8`, loopback bind by default,
  bearer-token auth on `/api/v1/*`. Routes include `/api/v1/ping`,
  `/library`, `/sync/state`, `/rating`, `/playcount`, `/playlist`, `/radio`,
  `/nowplaying`, `/skins`, `/files/<track_id>` (GET with `Range`, POST) and
  `/sync/delta` (revision-based last-write-wins merge). Constant-time token
  comparison in `constant_time_eq` (`src/sync.rs:215-225`).
- **Wi-Fi/LAN client** `android/.../SyncClient.kt` (`DISCOVERY_PORT = 4784`,
  `discoverDesktop`, `fetchSyncState`, `pushDelta`, `downloadTrack` with
  `Range` resume, `uploadTrack` with `X-SG-*` headers) + `SyncScreen.kt`.
- **USB/MTP bundle** `src/usb_sync.rs` (`BUNDLE_VERSION = 1`,
  `MANIFEST_NAME = "soundgiraffe-sync.json"`, `export_bundle`, `import_bundle`,
  `bundle_status`, 256 MiB audio / 16 MiB manifest caps) +
  `android/.../UsbSyncManager.kt` and `SgplCodec.kt` (both `VERSION = 1`),
  SAF-based access.
- **Phone-to-phone peer sync** (`docs/PEER-SYNC.md`): `PeerWifiSync.kt`
  (`PEER_PORT = 4785`, `DISCOVERY_PORT = 4786`, `API_VERSION = 1`, 6-character
  pairing code, `/api/v1/sync/state`, `/api/v1/files`, `/api/v1/sync/delta`);
  `BluetoothPeerSync.kt` (`PEER_PROTOCOL_VERSION = 1`, six message types
  `HELLO`/`PLAYLIST`/`TRACK`/`CHUNK`/`DONE`/`ERROR`) over
  `BluetoothSync.kt` (RFCOMM `SPP_UUID`). All peer transports use **SGPL v1**.
  `SyncScreen.kt` orders transports Wi-Fi/LAN (primary), then USB, Bluetooth.
- **SGPL v1** `src/sgpl.rs`: `SGPL_FORMAT = "sgpl"`,
  `SGPL_VERSION = MIN_SUPPORTED_VERSION = MAX_SUPPORTED_VERSION = 1`;
  format supports mixing directives, rule AST, includes; documented in
  `docs/SGPL.md`. `examples/sessions/demo.sgsession` uses
  `soundgiraffe-multitrack` version 1.
- **Static v1 gates**: `python3 tools/check-v1-constants.py` (37 passed,
  0 failed), `python3 tools/check-android-sync.py` (26 passed, 0 failed),
  `python3 tools/check-feature-coverage.py` (46 passed, 0 failed).
- **Honest gaps** (`docs/SYNC.md`, `docs/BLUETOOTH-USB-SYNC.md`,
  `docs/ANDROID-SECURITY.md:367-431`): plain HTTP with bearer token on LAN
  (`android:usesCleartextTraffic="true"`), time+PID-derived desktop token,
  token-free UDP discovery, 6-character peer pairing code, no per-IP rate
  limiting, OS bonding only for Bluetooth SPP with no desktop RFCOMM listener,
  unsigned USB bundles, desktop has no peer listener on 4785/4786, and
  Android merges synced skin palettes (up to 32, first selected) but has no
  `.wsz`/`.zip` bitmaps or bitmap transfer.

### 8. Cover art & lyrics from web services

- `src/web.rs`: `fetch_cover` (iTunes Search API → MusicBrainz + Cover Art
  Archive), `fetch_lyrics` (LRCLIB → lyrics.ovh), `download_image` /
  `store_string` with 12-second timeout, 2 MiB JSON cap, 8 MiB image cap,
  rustls/ring TLS, on-disk cache under `<cache_dir>/{covers,webcovers,lyrics}`.
  Wired into playback (`src/app.rs` setting `fetch_art_and_lyrics`);
  `docs/COVER-ART-LYRICS.md`, `tests/cover_lyrics.rs`, `tests/web.rs`.
- Android: `LibraryRepository.loadEmbeddedArtwork` reads embedded artwork via
  `MediaMetadataRetriever` (8-entry LRU cache, 8 MiB max image); when absent
  and artist/title/album are present, `fetchRemoteArtwork` tries iTunes Search
  (`artworkUrl100` upgraded to `600x600bb`) then MusicBrainz release lookup +
  Cover Art Archive `front-500`, capped at 512 KiB JSON / 4 MiB image / 3
  redirects / 1024 px decode with PNG/JPEG magic checks, an 8-entry memory cache
  and a 32-file `files/covers` cache. `fetchLyrics` queries LRCLIB on demand
  (`syncedLyrics` preferred, `plainLyrics` fallback; 512 KiB response cap,
  8 s/15 s timeouts, 32-entry SharedPreferences cache); `LrcParser` parses
  multi-stamp LRC lines and `NowPlayingScreen` highlights the active line,
  auto-scrolls and seeks on line tap, falling back to plain text for untimed
  lyrics. `LrcParserTest.kt` adds 13 unit tests.
- **Caveat**: Android still has no lyrics.ovh fallback, no embedded/`USLT`/
  `.lrc` sidecar lyric reading, no automatic lyric fetch and no cache TTL;
  desktop has no cache TTL/automatic invalidation (per-track clearing
  functions exist).

### 9. Web radio and podcasts

- `src/radio.rs` (`RadioLibrary`, `default_stations`, Radio Browser API, ICY
  header probe, PLS resolution, `radio.json`), `src/audio.rs`
  (`open_stream` requests `Icy-MetaData: 1`, `IcyMetadataReader` strips inline
  metadata blocks and `parse_stream_title` extracts `StreamTitle` into
  `AudioEngine::stream_title`; `src/app.rs` polls it and updates the radio Now
  Playing title with the station as artist), `src/podcasts.rs` (RSS → radio
  stations), Android `RadioScreen.kt`, `PodcastClient.kt`/`PodcastScreen.kt`
  (bounded 4 MiB RSS fetch/parse, 100 feed and 100 episode caps, Media3 episode
  playback, SharedPreferences subscriptions) and `LastFmClient.kt` /
  `LastFmStore` (in `LastFmClient.kt`) / `LastFmScreen.kt` (signed Last.fm requests, 512 KiB
  response cap, 12 s timeout, pending scrobble queue cap 100, flushed on
  `PlaybackService` start; `PlaybackService` also attaches the live
  `AudioVisualizer` and persists/restores queue state, while `RecordingManager`
  records microphone AAC `.m4a` into `Music/recordings`). Docs
  `docs/PODCASTS-RADIO.md`; tests
  `tests/radio.rs`, `tests/radio_http.rs`, `tests/podcasts.rs`,
  `tests/tagwrite_podcasts_extra.rs`, `android/.../PodcastClientTest.kt`,
  `android/.../LastFmClientTest.kt`.

### 10. Persistence of settings / playlists on exit and reload — **Met**

- `src/app.rs` `eframe::App::on_exit` stops the sync server and saves
  `session::save` (via `save_session()`), settings (`settings.txt`), library
  with static/auto playlists (`library.json`), and radio (`radio.json`).
  Startup calls `crate::session::load(&crate::session::path())` to restore
  view/sort state; `persist_settings`, `persist_library`, `persist_radio` save
  on change. The earlier unwired `src/session.rs` gap is closed. Android
  persists `playback_queue_state` in SharedPreferences on queue/state
  changes, every 2 s while playing and on destroy, and restores/prepares the
  queue on service start (dropping missing items); it also keeps ratings,
  play counts, playlists, radio/favorites, Last.fm config and pending
  scrobbles, podcast subscriptions/refresh timestamps, custom/synced skins,
  lyrics cache and live queue state in the same `soundgiraffe` preferences
  file. `tests/persistence.rs` and `tests/session.rs` cover desktop save/reload.

### 11. Tests out of `./src` and into `./tests` — **Met**

- `grep -rc '#\[test\]' src/*.rs` → **0** across 35 `src/*.rs` files.
- `grep -rh '#\[test\]' tests/ | wc -l` → **322** `#[test]` functions across
  **58** `tests/*.rs` files (plus `tests/common/mod.rs` helpers) at snapshot;
  well above the **57 integration tests** mentioned in the handoff. Earlier
  snapshots were 136 (2027-01-01 19:15 CET), 294 (2027-01-02 01:29 CET), 297
  (2027-01-02 01:45 CET) and 305 (2027-01-02 02:41 CET), reflecting concurrent
  test additions.
- New areas since the earlier audit include `tests/mcp.rs`, `tests/mcp_full.rs`,
  `tests/sgpl.rs`, `tests/sgpl_sync.rs`, `tests/sync_files.rs`,
  `tests/wifi_sync.rs`, `tests/usb_sync.rs`, `tests/lastfm.rs`,
  `tests/multitrack.rs`, `tests/recorder.rs`, `tests/waveform.rs`, `tests/fx.rs`,
  `tests/audio_edit.rs`, `tests/audio_fx_pipeline.rs`, `tests/backup_restore.rs`,
  `tests/bookmarks.rs`, `tests/party.rs`, `tests/undo.rs`, `tests/compat.rs`,
  `tests/thread_safety.rs`, `tests/coverage_gates.rs`, `tests/cli_extra.rs`,
  `tests/replaygain.rs`, `tests/lyrics_highlight.rs`.
- Android JVM unit tests: **96 `@Test` in 12 files** (`BluetoothPeerSyncTest`
  6, `DuplicateFinderTest` 6, `LastFmClientTest` 6, `LrcParserTest` 13,
  `ModelsTest` 3, `PeerWifiSyncTest` 13, `PlaylistCodecsTest` 7,
  `PodcastClientTest` 8, `QueryParserTest` 11, `SgplCodecTest` 8,
  `SyncClientTest` 8, `UsbSyncManagerTest` 7). The
  `android/app/build/test-results/testDebugUnitTest/` XML reports 96 tests,
  0 failures, 0 errors, 0 skipped. **No Android instrumented or UI tests**
  (`android/app/src/androidTest` absent). No emulator or Desktop Head Unit run
  in this audit.

### 12. No references to a specific competitor's name anywhere in the repo

- `git grep -a -i -l '<forbidden-competitor-name>'` returns **5 files**, all
  inside `tools/`: `check-commercial-grade.py`, `check-docs.py`,
  `check-feature-coverage.py`, `check-no-scratch.py`,
  `check-readme-screenshots.py`. Each uses the name only as a **denylist
  string literal** to reject product text; none of `README.md`, `Cargo.toml`,
  `docs/`, `src/`, `tests/`, `android/`, `examples/`, `packaging/` or `.github/`
  contains it.
- `gh api repos/nihilus/SoundGiraffe --jq .description` is **clean** — the
  earlier remote-metadata gap (description naming the competitor) has been
  fixed since the previous audit.
- *Winamp* references are required by the user's spec (Winamp-style skins, 90s
  look). `itunes.apple.com` and `xmlns:itunes` are API/namespace identifiers.

### 13. MCP server, Last.fm, loudness analysis, DAW/multitrack

- **MCP** (`src/mcp.rs`, `--mcp` stdio JSON-RPC 2.0, protocol `2024-11-05`):
  `tools_list()` exposes **67 tools** — **57 core tools** documented in
  `docs/MCP.md`, `loudness_analyze`, and **9 Last.fm tools**. Methods
  `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`,
  `resources/read`; 9 `soundgiraffe://` resources/templates. Tests
  `tests/mcp.rs`, `tests/mcp_full.rs`, `tests/cli_extra.rs`.
  **Gap**: `docs/MCP.md` documents the 57 older core tools but does not yet
  list `loudness_analyze` or the 9 `lastfm_*` tools (the latter are documented
  in `docs/LASTFM.md:§7`).
- **Last.fm** (`src/lastfm.rs`, `docs/LASTFM.md`, `tests/lastfm.rs`): MD5-signed
  `ws.audioscrobbler.com/2.0/` client over the shared bounded rustls/ring
  agent; now-playing, scrobble eligibility and submission, love/unlove,
  `track.getInfo`, `track.getSimilar`, `auth.getSession`; credentials in
  `<config>/lastfm.json` with Unix `0600` permissions and secret redaction in
  errors/logs. Wired into desktop settings (`src/app.rs:3587-3626`) and
  playback hooks (now-playing, scrobble, love) and the 9 MCP tools.
  **Android**: `LastFmClient.kt` implements the same signed/unsigned methods
  with MD5 signatures, 12 s timeout, 512 KiB response cap and secret redaction;
  `LastFmStore` keeps credentials and a 100-entry pending scrobble queue in the
  `soundgiraffe` SharedPreferences; `LastFmScreen` exposes manual
  now-playing/scrobble/love/unlove/track-info/similar + queue/flush controls
  (manual API key/secret/session key, no `auth.getSession` UI);
  `PlaybackService` sends now-playing on track changes, polls every 3 s to
  scrobble eligible tracks, queues failures and flushes pending scrobbles on
  start; `LastFmClientTest.kt` covers the client (6 tests).
  **Gap**: no auth-token exchange UI on Android, no offline scrobble queue or
  retry on desktop, and Android credentials are stored unencrypted in
  SharedPreferences; the cross-platform checker now passes with `#[cfg(unix)]`
  guarded Unix file-permission code.
- **Loudness / ReplayGain analysis** (`src/replaygain.rs`): ITU-R BS.1770 /
  EBU R128 integrated loudness with K-weighting, 400 ms blocks at 75 % overlap,
  -70 LUFS absolute and -10 LU relative gates, sample peak and ReplayGain
  gains (default target -18 LUFS, EBU R128 -23 LUFS, gain clamp ±24 dB,
  32M-sample cap). Exposed as `--analyze-loudness FILE` (JSON) and MCP
  `loudness_analyze` (`track_id` or `path`, optional `target_lufs`); tests
  `tests/replaygain.rs`. **Gap**: analysis only — gain is not applied during
  playback or written to tags/`library.json`.
- **DAW / multitrack**: `src/waveform.rs` (peak envelopes, zoom, timecode,
  dBFS, A–B loop), `src/fx.rs` (`FxChain` compressor, ping-pong delay,
  Schroeder reverb, gain, pan, limiter, meters; applied live in
  `AudioEngine::play_inner` and persisted in `fx.json`), `src/recorder.rs`
  (bounded microphone capture + 16/24-bit WAV/AU and FLAC/Ogg/MP3/AAC encoding;
  GUI `Dialog::Record` selects format, bit depth, sample rate and channels),
  `src/undo.rs` (bounded undo/redo), `src/audio_edit.rs`, `src/multitrack.rs`
  (`SESSION_VERSION = 1`, `.sgsession`, `render_mixdown` offline stereo
  mixdown capped at 10 min / 64 MiB), wired into `src/app.rs`
  `View::Multitrack` and waveform/FX/Record views. Tests
  `tests/{waveform,fx,recorder,undo,audio_edit,audio_fx_pipeline,multitrack}.rs`.
  **Honest gaps** (`docs/DAW-FEATURES.md:§8`, `docs/MULTITRACK.md:§Remaining
  limitations`): no MIDI, no VST/CLAP/AU host, no real-time simultaneous
  multi-track GUI playback (summing is offline only), polled A–B looping,
  no clip fades/automation/per-track FX inserts, no relative-path media bin;
  Android `MixerConsoleScreen` is routed and drives platform EQ/bass while
  channel strips/normalize/crossfade and meters are UI-state/simulated,
  `AudioVisualizer` provides the live spectrum/waveform, `RecordingManager`
  records mic-only AAC `.m4a`, and `WaveformAnalyzer`/`WaveformScreen` decode
  local waveform peaks (synthetic fallback for streams/errors) from Now
  Playing; there is still no Android FX chain, multitrack, offline edit or undo
  implementation.

---

## Open gaps to close

1. **Rust gates not fully re-run in this refresh**: `cargo fmt --check` passes;
   the earlier `tests/coverage_gates.rs` E0107 errors are fixed in source
   (`MixerSource<DummySource>`, `FxChain<DummySource>` type arguments).
   `cargo clippy --all-targets --locked` and `cargo test --locked --all-targets`
   were not executed here, so no green full-suite Rust run is claimed for this
   tree.
2. **No green CI run on current HEAD**: `gh run list --limit 10` has only
   `53148333815`, failed on an early README commit; push HEAD to exercise the
   Linux/Windows/macOS matrix.
3. **Static checkers**: all 11 gates pass in this refresh —
   `check-assets.py` (35/0), `check-commercial-grade.py` (18/0),
   `check-cross-platform.sh` (0 failures), `check-readme-screenshots.py`
   (14/0), `check-docs.py` (77/0), `check-feature-coverage.py` (46/0),
   `check-ci.py` (28/0), `check-v1-constants.py` (37/0),
   `check-android-sync.py` (26/0), `check-no-scratch.py` (3/0),
   `check-plugin-api.sh` (0 failures); `skin_sanity.py` is an inspector with
   diagnostic notes, not a pass/fail gate.
4. **Android security and scope**: cleartext HTTP + `usesCleartextTraffic`,
   weak token generation and pairing code, `ALLOW_ALL_HOSTS_VALIDATOR`,
   unsigned USB bundles, no app-level Bluetooth authentication, plaintext
   SharedPreferences/backup files; no Android tag writing, `.wsz`/`.zip`
   bitmap skin archives or Android Auto skin bitmaps, lyrics.ovh/embedded
   lyrics, gapless playback or FX chain, ICY metadata, Last.fm auth-token
   exchange UI, Android CI job, or instrumented/UI tests
   (`docs/ANDROID-SECURITY.md`, `docs/FEATURE-MATRIX.md`).
5. **Documentation drift**: `docs/MCP.md` omits `loudness_analyze` and the
   9 Last.fm tools; `docs/TESTING.md` and `docs/VERIFICATION.md` still describe
   an older test and checker inventory. This docs refresh updated the Android
   parity/security/coverage documents listed at the top, but those two files
   remain stale and other concurrent work may still drift.
6. **Skin loader limitation**: desktop palette visuals and `MAIN.BMP` only
   with no full bitmap coordinate/region compositing (`docs/WORKFLOWS.md`);
   Android imports palette-only `.sgskin`/`.json` palettes and has no
   `.wsz`/`.zip` loading or Android Auto skin bitmaps.
7. **Loudness analysis is not applied**: `--analyze-loudness` and
   `loudness_analyze` report integrated LUFS / ReplayGain values but playback
   still uses simplified RMS/peak AGC and no tag/ReplayGain field is written.

## Verification commands

```sh
cd /home/markus/SoundGiraffe
gh repo view nihilus/SoundGiraffe --json nameWithOwner,url,description,createdAt,pushedAt
gh run list --limit 10
grep -rc '#\[test\]' src/*.rs | awk -F: '{s+=$2} END {print "src:", s}'
grep -rh '#\[test\]' tests/ | wc -l
grep -rh '@Test' android/app/src/test/ | wc -l
find . -name '*.apk' -printf '%p %s bytes\n'
file android/app/build/outputs/apk/debug/app-debug.apk
git grep -a -i -l '<forbidden-competitor-name>'

cargo fmt --check
cargo clippy --all-targets --locked
cargo test --locked --all-targets

for c in check-assets.py check-docs.py check-commercial-grade.py \
         check-feature-coverage.py check-ci.py check-v1-constants.py \
         check-android-sync.py check-no-scratch.py check-readme-screenshots.py; do
    python3 tools/$c
done
# loudness analysis smoke check:
# cargo run --locked -- --analyze-loudness FILE
./tools/check-cross-platform.sh
./tools/check-plugin-api.sh
python3 tools/skin_sanity.py
```
