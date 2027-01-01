# Frequently asked questions

Troubleshooting and how-to answers grounded in the current desktop code (`src/`),
the Android companion (`android/`), and the rest of this documentation. Paths
below use `<config_dir>` and `<cache_dir>` as defined in
[INSTALL.md](INSTALL.md) and [CROSS-PLATFORM.md](CROSS-PLATFORM.md).

- [How do I scan a music library?](#how-do-i-scan-a-music-library)
- [Where are the library, settings, cache, skins and plugins stored?](#where-are-the-library-settings-cache-skins-and-plugins-stored)
- [How do I pair the Android app over LAN?](#how-do-i-pair-the-android-app-over-lan)
- [Why is cover art or lyrics missing?](#why-is-cover-art-or-lyrics-missing)
- [Which audio formats play, and which are metadata-only?](#which-audio-formats-play-and-which-are-metadata-only)
- [What is a .sgpl playlist?](#what-is-a-sgpl-playlist)
- [How do I load a custom skin?](#how-do-i-load-a-custom-skin)
- [How do plugins work and where do I put them?](#how-do-plugins-work-and-where-do-i-put-them)
- [How do I restore a previous window size, queue or view?](#how-do-i-restore-a-previous-window-size-queue-or-view)
- [What DAW-inspired Mixer, FX and Waveform views are available?](#what-daw-inspired-mixer-fx-and-waveform-views-are-available)
- [What formats can the recorder save?](#what-formats-can-the-recorder-save)
- [How do I use the MCP server with an AI assistant?](#how-do-i-use-the-mcp-server-with-an-ai-assistant)
- [Where is the Android Auto DHU setup?](#where-is-the-android-auto-dhu-setup)
- [What do I need on Linux for audio?](#what-do-i-need-on-linux-for-audio)
- [What differs between platforms?](#what-differs-between-platforms)
- [How do I run the tests?](#how-do-i-run-the-tests)

## How do I scan a music library?

In the GUI, click **📂 Add Folder** (or **Settings → Library & Web Services →
Music folders → + Add**), choose a folder and click **Scan Folder**. Passing a
folder on the command line also adds it and scans it: `soundgiraffe
/path/to/music`.

Headlessly, run:

```sh
soundgiraffe --scan /path/to/music /path/to/more/music
soundgiraffe --dump-library        # inspect the saved library as JSON
```

The scan is recursive with a depth limit of 12 and a cap of 100,000 files;
symlinks are skipped. It reads tags with `lofty` for all 27 registered
extensions, extracts embedded cover art (first picture only, up to 8 MiB), and
reads embedded lyrics or a `<stem>.lrc` sidecar. Rescanning refreshes tag
fields while preserving `rating`, `play_count` and `last_played`; previous
`lyrics` and `cover_path` are kept when no tag, sidecar or embedded picture
replaces them, and files that no longer exist are pruned (including from static
playlists). The status line reports `Scan: +<added> added, ~<updated> updated,
-<removed> removed`; per-file errors go to the Output pane in the GUI and to
stderr in `--scan`.

**Settings → Watch music folders (periodic rescan)** rescans every 30 seconds
while nothing is playing, when music folders are configured. See
[WORKFLOWS.md](WORKFLOWS.md#import-a-library), [CLI.md](CLI.md#--scan-dir)
and [FEATURE-MATRIX.md](FEATURE-MATRIX.md#supported-audio-formats).

## Where are the library, settings, cache, skins and plugins stored?

`$SG_CONFIG_DIR` (when non-empty) overrides the config directory on every OS;
`$SG_SETTINGS` overrides the settings file path. Otherwise `src/paths.rs`
resolves:

| Platform | `<config_dir>` | `<cache_dir>` |
| --- | --- | --- |
| Linux / BSD | `$XDG_CONFIG_HOME/soundgiraffe`, else `~/.soundgiraffe` | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` |
| Windows | `%APPDATA%\soundgiraffe`, else `%USERPROFILE%\AppData\Roaming\soundgiraffe` | `%LOCALAPPDATA%\soundgiraffe`, else `%APPDATA%\soundgiraffe`, else `$HOME/.cache/soundgiraffe`, else `<config_dir>/cache` |
| macOS | `~/Library/Application Support/soundgiraffe` (else XDG / `~/.soundgiraffe`) | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` |

There is no `SG_CACHE_DIR` override. Note two practical details: when
`XDG_CONFIG_HOME` is unset on Linux the fallback is `~/.soundgiraffe` (set
`XDG_CONFIG_HOME=~/.config` for a dot-config layout), and macOS uses the XDG
cache layout rather than `~/Library/Caches`.

Under `<config_dir>`:

- `settings.txt` — theme, skin, volume, shuffle, repeat, music folders, sync
  settings, EQ, plugin dirs, `window_w`/`window_h`, and toggles such as
  `fetch_art_and_lyrics`.
- `library.json` — tracks, ratings, play counts, lyrics, `cover_path`, static
  playlists, autoplaylist rules and music folders.
- `radio.json` — web radio stations and favorites; `podcasts.json` — RSS feed
  URLs; `fx.json` — saved Mixer / FX chain configuration.
- `playlists/` — native `.sgpl` playlists (`<id>.sgpl`, version 1; see
  [What is a .sgpl playlist?](#what-is-a-sgpl-playlist)).
- `recordings/` — saved recordings (the GUI writes `recording-<epoch_ms>.<ext>`);
  `synced/` — audio files uploaded from an Android client through
  `/api/v1/files/<track_id>`.
- `skins/` — installed custom skins (`.wsz`/`.zip`/`.sgskin`/`.json` or skin
  directories), selected by the skin combo box and listed by `--list-skins`.
- `plugins/` — `*.sgplugin` manifests and native plugin libraries. The loader
  also searches `<executable directory>/plugins`, `./plugins`, and any
  `--plugin-dir` or `plugin_dir` paths.
- `session.json` — UI state (queue, active view, sort order, panel flags,
  selection and radio filters) restored on reopen; see
  [restoring a session](#how-do-i-restore-a-previous-window-size-queue-or-view).

Under `<cache_dir>` (all files named `<track_id>.<ext>`, where `<track_id>` is
the 16-hex-digit FNV-1a hash of the track path with `\` normalized to `/`):

- `covers/` — embedded tag pictures extracted during scan.
- `webcovers/` — downloaded web artwork (always written with a `.jpg` suffix,
  even for PNG/WebP bytes).
- `lyrics/` — downloaded lyrics text.

See [INSTALL.md](INSTALL.md#configuration-and-data-paths),
[COVER-ART-LYRICS.md](COVER-ART-LYRICS.md#3-cache-locations),
[PLUGINS.md](PLUGINS.md#where-plugins-are-loaded-from) and
[SKINS.md](SKINS.md#installed-skins).

## How do I pair the Android app over LAN?

The desktop sync server is opt-in (`src/sync.rs`, API v1, plain HTTP). In the
GUI open **Settings → Android Sync Server**:

1. Tick **Enable sync server** (off by default). The default port is `4783`.
   When sync is enabled, `Settings::sync_bind_address()` binds `0.0.0.0` for
   LAN access unless a specific bind is configured; use **Apply bind** to
   restart the listener after editing **Bind**. Set the bind explicitly to
   `0.0.0.0` if you want it recorded in `settings.txt`.
2. Click **Generate** for a token, or enter your own. With an empty token,
   `ensure_sync_token()` generates `sg-<16 hex>-<8 hex pid>` once and keeps it
   in `settings.txt` across restarts so paired clients do not lose access.
3. Note the desktop's LAN IP and status line (`Sync listening on
   0.0.0.0:4783`).

Headless equivalent (the CLI binds `127.0.0.1` unless `--bind` is given):

```sh
soundgiraffe --sync-serve --bind 0.0.0.0 --port 4783 --sync-token TOKEN
# prints: SoundGiraffe sync on 0.0.0.0:4783 token=...
```

On the phone, open **Sync** and enter the desktop LAN IP as host, the port and
the exact token. **Sync with desktop** (the v1 flow) calls `GET /api/v1/ping`
and `GET /api/v1/library`, merges synced ratings and play counts into the local
library and stores the first received skin palette as its custom skin;
**Push to desktop** sends ratings, playlists and radio stations back. The
server also accepts play-count and now-playing updates.

**Full Sync (playlists + files + metadata)** is the two-way sync flow:

- `GET /api/v1/sync/state` returns `library_revision` and `playlist_revision`,
  tracks, radio stations, skin palettes, full `.sgpl` playlists (see
  [What is a .sgpl playlist?](#what-is-a-sgpl-playlist)) and a `files` inventory
  of `track_id`, `size_bytes`, `mtime_ms` and `available` per track. Generating
  the state writes `<config_dir>/playlists/<id>.sgpl`.
- `GET /api/v1/files/<track_id>` streams the track's audio with `Range` support;
  `POST /api/v1/files/<track_id>` uploads raw audio (up to 128 MiB, with
  optional `X-SG-Title`/`Artist`/`Album`/`Genre`/`Year`/`Ext` metadata headers)
  into `<config_dir>/synced/` and adds or updates the library track.
- `POST /api/v1/sync/delta` merges ratings, play counts, `.sgpl` playlist
  upserts/deletes and station upserts using last-write-wins timestamps, then
  returns the fresh state and a `conflicts` count.

The Android client downloads available audio into its app music directory and
indexes it with `MediaScannerConnection`, uploads local recordings back, and
pushes pending metadata changes through `/sync/delta`. Skin palettes are
exchanged, but cover images and lyrics are not transferred.

If pairing fails, check:

- Both devices are on the same LAN/Wi-Fi and the desktop firewall allows
  inbound TCP on the sync port.
- The desktop is bound to `0.0.0.0`, not just `127.0.0.1`.
- Every request, including `/ping`, sends `Authorization: Bearer <token>` and
  the token matches exactly (a mismatch returns `401 Unauthorized`).
- Plain HTTP is used, so enable LAN binding only on a trusted network. JSON
  requests are capped at 1 MiB (audio uploads at 128 MiB), 8 concurrent
  connections and 10-second socket timeouts (30 seconds while streaming files).
- `sync_bind = "::"` is accepted by settings but the TCP bind does not bracket
  IPv6 literals; use `0.0.0.0`.

See [SYNC.md](SYNC.md), [WORKFLOWS.md](WORKFLOWS.md#android-pairing-and-sync),
[ANDROID-SETUP.md](ANDROID-SETUP.md) and [CLI.md](CLI.md#--sync-serve---sync-token-token---bind-addr---port-port).

## Why is cover art or lyrics missing?

On Android, the Now Playing screen extracts embedded artwork from the playing
file with `MediaMetadataRetriever` and has a manual **Fetch Lyrics** button
that queries LRCLIB and caches results in `SharedPreferences`. Android has no
web cover lookup, no lyrics.ovh fallback and no synced-line highlight (LRC
timestamps are stripped and lyrics are shown as plain text); cover art and
lyrics are not transferred from the desktop library, so a missing Android cover
or lyrics is expected behavior, not a sync failure.

On desktop, local sources work without a network: embedded tag pictures and
lyrics, plus `<stem>.lrc` sidecars next to the audio file. Web lookups start
only after playback succeeds (`play_id` → `maybe_fetch_art_and_lyrics`), when
**Settings → Library & Web Services → Fetch cover art & lyrics from web
services** is enabled (`fetch_art_and_lyrics=1` in `settings.txt`, the default).
Unchecking it stops web requests but leaves local tags and `.lrc` files
working; the checkbox is saved on exit or when another setting triggers a save,
or set `fetch_art_and_lyrics	0` in `settings.txt` for immediate persistence.

Common causes:

- **Missing search keys.** Cover lookup requires non-empty artist and album;
  lyrics lookup requires non-empty artist and title. Lookup errors are
  discarded silently in `poll_web`, so there is no status message.
- **Providers or network blocked.** Cover lookup tries the configured album
  search and release/cover-archive providers in order; lyrics lookup tries the
  two configured lyrics services in order (exact provider URLs are listed in
  [COVER-ART-LYRICS.md](COVER-ART-LYRICS.md#2-web-providers-desktop-only)).
  Each request has a 12-second timeout, a 2 MiB JSON cap and an 8 MiB image
  cap; a full cover attempt can take ~60 seconds and a lyrics attempt ~24
  seconds on a background thread. TLS uses bundled root certificates, so
  interception with a private CA or a blocked proxy makes all providers fail.
- **Unusable image or display limits.** Only the first embedded picture of
  `primary_tag()` is extracted, pictures over 8 MiB are skipped, downloads must
  have PNG/JPEG/WebP magic bytes, and the Now Playing view rejects images over
  1024×1024 or those it cannot decode (recorded in `missing_covers` for the
  session).
- **Cached values short-circuit lookups.** There is no TTL or automatic
  invalidation. A non-empty `<cache_dir>/lyrics/<track_id>.txt` prevents re-fetch
  even if stale, and web cover files in `<cache_dir>/webcovers/` stop cover
  lookup. Downloaded lyrics are also copied into `library.json`, so clearing
  only the cache file is not enough: use **Fetch Art & Lyrics** (which forces a
  refetch), or clear the track's `lyrics` in `library.json` (or remove the
  entry and rescan) to allow a re-fetch. `covers/` is regenerated from tags on
  the next scan.
- **Lyrics panel hidden.** `show_lyrics` controls the panel in Now Playing, but
  does not disable fetching. When lyrics contain LRC timestamps,
  `web::parse_lrc` parses them and the line matching the current playback
  position (`web::active_lyric_line`) is highlighted in bold accent color;
  untimed lyrics are displayed as plain text.

To clear caches for the current track, use **Fetch Art & Lyrics** in the
desktop Now Playing lyrics card: it calls `web::clear_cover_cache` and
`web::clear_lyrics_cache`, drops the cached texture/`missing_covers` entry, and
forces both lookups even when automatic web fetching is off. To clear
everything, stop the app and remove `<cache_dir>/webcovers` and/or
`<cache_dir>/lyrics` (and clear stored `lyrics` as above). The library helpers
`web::clear_cover_cache` and `web::clear_lyrics_cache` remove per-track files,
but there is no sync endpoint for them. On Android, LRCLIB lyrics are cached in
SharedPreferences (`lyrics_cache`, up to 32 entries, no TTL); clear app data to
reset them. See [COVER-ART-LYRICS.md](COVER-ART-LYRICS.md#6-troubleshooting) and
[WORKFLOWS.md](WORKFLOWS.md#fetch-cover-art-and-lyrics).

## Which audio formats play, and which are metadata-only?

`src/formats.rs` registers 27 extensions; `soundgiraffe --dump-formats` prints
the list with `playable` and `tags` flags. `lofty` reads tags for the 21
tag-readable formats, while `rodio`/symphonia decodes the 10 playable ones:

| Group | Extensions | Behavior |
| --- | --- | --- |
| Playable + tag readable (10) | `mp3`, `ogg`, `oga`, `opus`, `flac`, `m4a`, `mp4`, `aac`, `wav`, `aiff` | Scanned with tags and decoded for playback |
| Tag readable only (11) | `wma`, `mp2`, `wv`, `ape`, `mpc`, `dsf`, `ac3`, `amr`, `caf`, `spx`, `tak` | Scanned and listed with metadata, but playback fails to decode |
| Neither (6) | `mod`, `xm`, `it`, `s3m`, `mid`, `midi` | Recognized by extension only; no tag reading or decoding |

There is no transcoding. Android reads `MediaStore.Audio.Media` (its settings
list eight common extensions) and relies on the device's codecs. See
[FEATURE-MATRIX.md](FEATURE-MATRIX.md#supported-audio-formats) and
[CLI.md](CLI.md#--dump-formats).

## What is a .sgpl playlist?

`.sgpl` (**S**ound**G**iraffe **P**lay**l**ist) is the native UTF-8 JSON playlist
format (`src/sgpl.rs`), stored under `<config_dir>/playlists/<id>.sgpl`. Files
use `"format": "sgpl"` and `"version": 1`: version 1 carries all current fields,
including metadata (`description`, `created_ms`, `modified_ms`, `tags` and a
`metadata` key/value map), playlist-wide `mixing` directives (crossfade,
normalization, EQ preset and 10 bands, master gain, playback rate, repeat mode,
gapless, shuffle seed), dynamic `rules` (nested AND/OR/NOT conditions with
weighted boosts, similarity seeding, deduplication, sorting and a track limit),
`includes`, `tags`, and `entries` with per-track segment, gain, EQ, crossfade,
lyrics/cover and `custom` overrides. Versions above 1 are rejected rather than
silently misread.

Library playlists can be converted with `SgplPlaylist::from_library_playlist`
and exchanged with Android through `/api/v1/sync/state` and `/api/v1/sync/delta`.
Headlessly, export with `--export-sgpl NAME [--out FILE]` and import an `.sgpl`
with `--import-playlist FILE`; passing an `.sgpl` file to the GUI imports it as
a playlist, and MCP provides `playlist_export_sgpl` and `playlist_import`. See
[SGPL.md](SGPL.md),
[SYNC.md](SYNC.md), [MCP.md](MCP.md) and [CLI.md](CLI.md).

## How do I load a custom skin?

Use **Load Skin…** in the top toolbar, or **Settings → Skin → Load .wsz /
.sgskin…**, then **Install & Apply**. That copies the pack into
`<config_dir>/skins`, writes a `<palette name>.sgskin` JSON, sets the active
skin and saves `settings.txt`. Alternatively pass a skin path to the GUI:

```sh
soundgiraffe /path/to/skin.wsz
soundgiraffe /path/to/palette.sgskin
```

Supported inputs:

- **`.wsz` / `.zip` archives**: deflate-compressed only (no bzip2/zstd).
  Entries are indexed by uppercased basename, flattening subdirectories.
  `skin.xml` or `skin.ini` provides name, author and LCD/text colors;
  `.BMP`/`.PNG` bitmaps up to 4096×4096 are decoded (`MAIN.BMP` is drawn at up
  to 620×180 on the classic deck; missing bitmaps do not prevent loading).
  Only palette visuals are applied; there is no bitmap coordinate compositing.
- **`.sgskin` / `.json` palettes**: UTF-8 JSON objects with `name`, `author`,
  `dark`, `chrome`, `panel`, `raised`, `lcd_bg`, `lcd_fg`, `accent`, `text`,
  `bevel_light` and `bevel_dark` (`#RRGGBB` values).
- **Directory skins**: a directory passed to **Load Skin…** or placed in
  `<config_dir>/skins` is scanned non-recursively for the same metadata,
  palettes and bitmaps. The selector lists installed directories and files by
  their stem; `--list-skins` prints installed skins.

Sync shares only the active JSON palette with Android, not archive bitmaps. See
[SKINS.md](SKINS.md#loading-skins), [WORKFLOWS.md](WORKFLOWS.md)
and [KEYBOARD-SHORTCUTS.md](KEYBOARD-SHORTCUTS.md) for classic deck controls.

## How do plugins work and where do I put them?

The host (`src/plugins.rs`) supports three kinds, all receiving a snapshot of
the library tracks and returning UTF-8 lines prefixed with `[<plugin name>]`:

1. **Built-in Rust plugins**, always enabled: `Auto-Tag from Filename` and
   `Top Rated Report`.
2. **Declarative `*.sgplugin` manifests** (`key=value` text): `name`,
   `version`, `kind=declarative`, `enabled`, `action` (`filter`, `summary` or
   `rename-pattern`) and `value`. No native code, portable across OSes.
3. **Native shared libraries** loaded through C ABI v1: `kind=native` with
   `entry` pointing to `.so` (Linux), `.dylib` (macOS) or `.dll` (Windows),
   relative to the manifest directory. The library exports
   `soundgiraffe_plugin_entry` returning a static `SgPluginDescriptor` with
   `abi_version = 1` and a `run` callback that writes UTF-8 into a
   caller-owned 64 KiB buffer.

Drop manifests and native libraries into `<config_dir>/plugins`,
`<executable directory>/plugins`, or `./plugins` (searched in that order), or
add a folder with `--plugin-dir DIR` (repeatable), the GUI's **Load Plugin
Directory…** / **Load Native Plugin…**, or `plugin_dir` lines in
`settings.txt`.

```sh
soundgiraffe --list-plugins
soundgiraffe --plugin-dir ./examples/plugins --run-plugin "Hello Declarative"
```

In the GUI, the **Plugins** view lists loaded plugins with enable checkboxes,
**Run All Plugins**, per-plugin **Run**, and a log pane.

To author a native plugin you need only the ABI v1 header or API crate, not the
application sources:

- **C / C++**: include `include/soundgiraffe_plugin.h` (`sg_track_view`,
  `sg_plugin_descriptor`, `SG_PLUGIN_ABI_VERSION = 1`, `SG_PLUGIN_MAX_OUTPUT =
  65536`, `sg_plugin_emit`) and export `soundgiraffe_plugin_entry`.
- **Rust**: depend on `crates/sg-plugin-api` (`sg-plugin-api`), use the
  `plugin_entry!` macro and `emit_line`, `field` and `track_slice`.

`src/compat.rs` also recognises external audio-plugin ecosystems: a simplified
fixed-width LADSPA-style C ABI is hosted at library level for f32 mono audio
(not binary compatible with upstream `ladspa.h`); Winamp DSP, XMMS effects and
Windows COM/VBScript get entry-point/format detection only, and Audacity chain
XML and Nyquist headers map effect names onto built-in `FxConfig` presets.
Those external formats are not loaded by `--run-plugin` or the GUI plugin view.
See [PLUGINS.md](PLUGINS.md), [PLUGIN-DEVELOPMENT.md](PLUGIN-DEVELOPMENT.md),
[PLUGIN-COMPATIBILITY.md](PLUGIN-COMPATIBILITY.md) and
[CLI.md](CLI.md#--list-plugins-dir).

## How do I restore a previous window size, queue or view?

On relaunch, the desktop app restores:

- **Window size**: `window_w` and `window_h` from `settings.txt` (defaults
  1440×900, clamped to at least 800×600 by `src/main.rs`). The UI writes the
  viewport size back to `settings.txt` whenever it changes.
- **Session state (`<config_dir>/session.json`)**: `SoundGiraffeApp::init` calls
  `session::load` and `save_session` writes `session.json` whenever session
  state changes (and on exit). This restores the playback `queue` and
  `queue_pos`, the active `view` (including `Mixer / FX` and `Waveform`), the
  `sort` key and `ascending` direction, the `show_eq`, `show_playlist` and
  `show_visualizer` panel flags, `selected` tracks, and radio query/tag/favorites
  filters (`src/session.rs`). A missing or malformed file falls back to defaults:
  Tracks view, title sort ascending, empty queue. MCP exposes `session_get` and
  `session_clear` for inspecting or clearing it.
- **Settings**: theme, active skin, volume, shuffle, repeat, EQ bands, preamp,
  balance, crossfade, music folders, sync settings and plugin dirs are loaded
  from `settings.txt` (`$SG_SETTINGS` override).
- **Library state**: `library.json` restores tracks, ratings, play counts,
  playlists, radio stations (`radio.json`) and podcast feeds (`podcasts.json`).
  `on_exit` saves `settings.txt`, `library.json`, `radio.json` and
  `session.json`, and settings are also persisted when changed during the
  session.

To start from a clean session, remove `<config_dir>/session.json` (or call MCP
`session_clear`); to resume a saved playlist, reopen it from the Playlists view
or re-import an exported M3U via `--import-playlist`. See
[WORKFLOWS.md](WORKFLOWS.md#session-state-and-persistence), [MCP.md](MCP.md),
[TESTING.md](TESTING.md#desktop-rust-tests) and
[CLI.md](CLI.md#--import-playlist-file).

## What DAW-inspired Mixer, FX and Waveform views are available?

The Modern UI sidebar has **🎛 Mixer / FX** and **〰 Waveform** views:

- **Mixer / FX** (`src/app.rs` `mixer_fx_view`, persisted in `fx.json`) combines
  the master mixer from `src/dsp.rs` — 10-band EQ, presets, preamp, balance,
  normalization, crossfade and live spectrum/oscilloscope — with the post-FX
  chain from `src/fx.rs`, wired into `AudioEngine` after `MixerSource`. The chain
  applies a soft-knee compressor, stereo ping-pong delay, Schroeder reverb,
  channel gain/pan and a brickwall limiter, with peak/RMS meters and five
  built-in presets.
- **Waveform** (`src/app.rs` `waveform_view`, `src/waveform.rs`) decodes real
  peak envelopes for the current track and offers zoom, a time ruler, playhead,
  click-to-seek, musical timecode and an A–B loop region that is enforced during
  playback.
- Android provides a **Mixer** console destination (`MixerConsoleScreen.kt`)
  and a `WaveformScreen.kt` timeline; some Android channel-strip controls and
  meters are UI state only, and `WaveformScreen.kt` uses simulated peak bars.

Desktop also has bounded undo/redo for library edits under the **↶ Edit** menu
(`src/undo.rs`). See [DAW-FEATURES.md](DAW-FEATURES.md) for the full
implementation map and limits.

## What formats can the recorder save?

`src/recorder.rs` captures from the default input device through `rodio`'s
`recording` feature (enabled by default), bounded to 10 minutes / 512 MiB by
default. It supports:

- **Uncompressed**: `.wav` (RIFF/WAVE) and `.au` (Sun/NeXT) at 16-bit or 24-bit
  signed PCM, encoded and decoded in pure Rust; `.wav` also supports IMA ADPCM
  4-bit and G.711 µ-law/A-law 8-bit compression.
- **Compressed**: `.flac` encoded in pure Rust with `flacenc` at 16-bit;
  `.ogg` (Ogg Vorbis), `.mp3` and `.aac` (ADTS) encoded by piping s16le PCM to
  `ffmpeg` (120-second timeout, output capped at 512 MiB, so `ffmpeg` must be
  installed for those three formats).

The desktop **⏺ Record** dialog lets you choose **Format** (`.wav`, `.au`,
`.flac`, `.ogg`, `.mp3` or `.aac`), **PCM bit depth** (16- or 24-bit; applies
to WAV/AU — FLAC is 16-bit and the ffmpeg formats always receive 16-bit PCM),
**Sample rate** (22,050, 44,100, 48,000 or 96,000 Hz) and **Channels** (mono or
stereo). Defaults are 16-bit 44.1 kHz stereo WAV. It captures the default input
device only (falling back to the device's supported rate/channel count) and
writes `recording-<epoch_ms>.<ext>` to `<config_dir>/recordings/`, then scans
the folder to add the file to the library. See
[DAW-FEATURES.md](DAW-FEATURES.md) and [TESTING.md](TESTING.md#desktop-rust-tests).

## How do I use the MCP server with an AI assistant?

Run `soundgiraffe --mcp` to start a local, bot-free
[Model Context Protocol](https://modelcontextprotocol.io) server over stdio: no
external bot account, cloud service or network listener is required. It speaks
JSON-RPC 2.0 with one message per line on stdin/stdout (diagnostics go to
stderr), uses the normal config directory so edits persist and appear in the
GUI on restart, and reports protocol version `2024-11-05`.

`tools/list` (67 tools) covers library search and stats, playlist
creation/import/export (including `.sgpl`), ratings and tag edits, playback and
queue control, mixer/FX/analyser state, radio and podcasts, skins, plugins,
loudness analysis and `session_get`/`session_clear`. `loudness_analyze` takes a
`track_id` or `path` plus an optional `target_lufs` (default −18) and returns a
JSON report with `integrated_lufs`, `peak_dbfs`, `track_gain_db`, `track_peak`
and `ebu_gain_db`; the CLI equivalent is
`soundgiraffe --analyze-loudness FILE`. The measurement is report-only: no
ReplayGain tag is written and playback gain is not applied automatically
(playback normalization remains the separate simplified RMS/peak AGC).
`resources/list` exposes `soundgiraffe://library`, `playlists`, `radio`,
`mixer`, `now-playing` and `skins`, plus settings, plugins and session
templates. See [MCP.md](MCP.md).

## Where is the Android Auto DHU setup?

Full setup and troubleshooting are in
[ANDROID-AUTO.md](ANDROID-AUTO.md#desktop-head-unit-dhu-setup), with toolchain
prerequisites in [ANDROID-SETUP.md](ANDROID-SETUP.md):

1. Install JDK 17, Android SDK Platform 35, Build-Tools 35.0.0+, Platform-Tools
   (`adb`) and the Desktop Head Unit (DHU) from SDK extras.
2. `cd android && ./gradlew assembleDebug && ./gradlew installDebug` (APK:
   `android/app/build/outputs/apk/debug/app-debug.apk`).
3. Enable Developer Options → **Unknown sources** in Android Auto settings, or
   the debug-signed app will not appear in the car launcher.
4. Run `adb forward tcp:5277 tcp:5277`, start the DHU with `--usb`, and select
   **SoundGiraffe** in the launcher.

The Android Auto guide's troubleshooting table covers missing launcher entries,
DHU connection refusals, media permissions, playback commands and car skin
limitations. Android unit tests and APK assembly are summarized in
[TESTING.md](TESTING.md#android-unit-tests-and-apk-build).

## What do I need on Linux for audio?

Playback uses ALSA through `cpal`/`rodio`, so the ALSA development headers are
required to build as well as an ALSA output device to play. On Debian/Ubuntu:

```sh
sudo apt-get install -y build-essential pkg-config libasound2-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
```

Equivalents: `alsa-lib-devel` + `libxcb-devel` + `libxkbcommon-devel` +
`pkgconf-pkg-config` on Fedora, `alsa-lib` + `libxcb` + `libxkbcommon` +
`pkgconf` on Arch. Rust **1.97 or newer** and a C compiler are also needed
(`ring` compiles C via `cc`). `libssl-dev` is **not** needed (TLS uses rustls),
`gsettings` is optional for Follow OS theme detection, and `ffmpeg` is optional
(for `.ogg`/`.mp3`/`.aac` recorder encoding). See
[INSTALL.md](INSTALL.md#linux) and [TESTING.md](TESTING.md#prerequisites).

## What differs between platforms?

| Concern | Linux / BSD | Windows | macOS |
| --- | --- | --- | --- |
| Config dir | `$XDG_CONFIG_HOME/soundgiraffe`, else `~/.soundgiraffe` | `%APPDATA%\soundgiraffe` | `~/Library/Application Support/soundgiraffe` |
| Cache dir | `$XDG_CACHE_HOME/soundgiraffe`, else `~/.cache/soundgiraffe` | `%LOCALAPPDATA%\soundgiraffe` | `~/.cache/soundgiraffe` (XDG layout) |
| Audio backend | ALSA | WASAPI | CoreAudio |
| Native plugin file | `.so` | `.dll` | `.dylib` |
| Follow OS theme | `gsettings` on GNOME/MATE/Cinnamon | winit | winit |
| Desktop menu entry | `--install-desktop` writes freedesktop icons + `soundgiraffe.desktop` | Unsupported; embedded `.ico` | Unsupported; `.app` bundle with `.icns` |

All code uses `PathBuf`/`join` with no hardcoded home or drive paths; settings
and manifests tolerate CRLF, source files are LF, and `track_id` normalizes
`\` to `/` so IDs are stable across Windows and Unix paths. The sync server
uses plain TCP on every OS (with the IPv6 `::` bind caveat above). CI runs
format, clippy, tests and build on Linux, and a compile check on Windows and
macOS. See [CROSS-PLATFORM.md](CROSS-PLATFORM.md),
[INSTALL.md](INSTALL.md#platform-prerequisites) and
[TESTING.md](TESTING.md#desktop-rust-tests).

## How do I run the tests?

From the repository root (Rust 1.97+, Linux development headers from
[above](#what-do-i-need-on-linux-for-audio)):

```sh
cargo test --locked --all-targets                      # full Rust suite
cargo test --locked --test library                     # one integration test binary
cargo test --locked --test sync_api bearer_token_is_required  # one test
cargo test --locked --test sync_files                        # two-way sync files
cargo test --locked --test recorder                          # recorder formats
cargo fmt --check
cargo clippy --all-targets --locked
cargo build --locked
```

All Rust tests are integration tests in `tests/*.rs` exercising the public
library API and the built binary; `tests/common/mod.rs` provides `Sandbox`,
which isolates `SG_CONFIG_DIR` and `XDG_CACHE_HOME` per test. Loudness
measurement tests live in `tests/replaygain.rs`; cover/lyrics parser and cache
tests are in `tests/cover_lyrics.rs` and `tests/lyrics_highlight.rs`.

Android unit tests and local checkers:

```sh
cd android && ./gradlew testDebugUnitTest   # JUnit 4 JVM unit tests
cd android && ./gradlew assembleDebug       # debug APK
python3 tools/check-assets.py               # read-only asset/link check
./tools/check-cross-platform.sh             # read-only static platform audit
python3 tools/skin_sanity.py                # inspect .wsz/.sgskin files
```

Android tests need JDK 17, Android SDK Platform 35 and Build-Tools 35.0.0+
(the default JDK 25 fails Gradle 8.9; JDK 21 also works). There are no
instrumented device or UI tests in the tree. See [TESTING.md](TESTING.md) for
the suite-by-suite map and the latest verification snapshot, and
[ANDROID-SETUP.md](ANDROID-SETUP.md) for SDK setup.
