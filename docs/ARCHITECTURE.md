# Architecture

SoundGiraffe has two independent front ends over a shared sync protocol: a Rust
desktop application (`src/`, binary + library crate) and a Kotlin/Compose Android
companion app (`android/app/src/main/java/com/soundgiraffe/app/`). The desktop
crate is the system of record: it owns the music library, playlists, audio
processing, plugin host and the opt-in local HTTP sync server. The phone owns
MediaStore playback and keeps its ratings, play counts, playlists, radio
stations and audio files aligned with the desktop over Wi-Fi/LAN Sync v1.

Entry points: [src/main.rs](../src/main.rs) selects the eframe GUI by default or
a headless mode (`--scan`, `--mcp`, `--sync-serve`, `--usb-export`, `--backup`,
plugin/playlist/ID3 utilities); [src/lib.rs](../src/lib.rs) declares the 32
public modules shared by the GUI, CLI, MCP server, plugin host and sync server.
Package metadata and the native plugin API crate live in
[Cargo.toml](../Cargo.toml), [crates/sg-plugin-api](../crates/sg-plugin-api/src/lib.rs)
and [include/soundgiraffe_plugin.h](../include/soundgiraffe_plugin.h).

## Rust crate layers

| Layer | Modules | Key public types / API |
| --- | --- | --- |
| Core data, formats & tags | [library.rs](../src/library.rs), [formats.rs](../src/formats.rs), [id3.rs](../src/id3.rs), [tagwrite.rs](../src/tagwrite.rs), [advanced.rs](../src/advanced.rs), [sgpl.rs](../src/sgpl.rs) | `Library`, `Track`, `Playlist`, `AutoPlaylist`, `ScanReport`, `LibraryBackup`, `SortKey`; `AudioFormat`, `FORMATS`; `Id3Tag`, `CoverArt`; `TagEdits`; `QueryTerm`; `SgplPlaylist`, `SgplEntry`, `MixingDirectives`, `Rule`, `RuleSet`, `RepeatMode` |
| Content sources & metadata | [radio.rs](../src/radio.rs), [podcasts.rs](../src/podcasts.rs), [web.rs](../src/web.rs), [party.rs](../src/party.rs) | `Station`, `RadioLibrary`, `search_directory`; `Feed`, `Episode`, `parse_feed`; `agent`, `get_bounded`, `fetch_cover`, `fetch_lyrics`, `parse_lrc`; `PartyConfig`, `PartyState` |
| Audio, DSP, FX, recording, edits & multitrack | [audio.rs](../src/audio.rs), [dsp.rs](../src/dsp.rs), [fx.rs](../src/fx.rs), [recorder.rs](../src/recorder.rs), [audio_edit.rs](../src/audio_edit.rs), [multitrack.rs](../src/multitrack.rs), [waveform.rs](../src/waveform.rs), [undo.rs](../src/undo.rs) | `AudioEngine`, `MediaSource`, `PlaybackStatus`; `MixerConfig`, `Analyser`, `MixerSource<S>`; `FxConfig`, `FxChain<S>`, `FxMeters`; `RecorderConfig`, `Recording`, `RecordFormat`, `PcmBitDepth`; `EditOp`; `MultitrackSession`, `TrackLane`, `TrackClip`, `MixdownReport`; `WaveformPeaks`, `LoopRegion`; `UndoManager<T>` |
| UI, theme & skins | [app.rs](../src/app.rs), [theme.rs](../src/theme.rs), [skins.rs](../src/skins.rs), [desktop.rs](../src/desktop.rs), [settings.rs](../src/settings.rs), [session.rs](../src/session.rs) | `SoundGiraffeApp` (egui/eframe state), `WebResult`; `UiColors`, `Skin`, `ClassicColors`; `SkinPalette`, `SkinPack`; compiled-in `ICON_PNG`; `Settings`; `SessionState` |
| Sync, MCP, plugins & compatibility | [sync.rs](../src/sync.rs), [usb_sync.rs](../src/usb_sync.rs), [mcp.rs](../src/mcp.rs), [plugins.rs](../src/plugins.rs), [compat.rs](../src/compat.rs), [lastfm.rs](../src/lastfm.rs) | `SyncServer`, `SyncState`, `NowPlaying`, `API_VERSION`; `UsbManifest`, `UsbImportReport`; `McpServer`; `PluginHost`, `SoundGiraffePlugin`, `DeclarativePlugin`, `SgPluginDescriptor`, `SgTrackView`, `PluginInfo`; `CompatKind`, `LadspaDescriptor`, `LadspaPlugin`, `AudacityChain`, `NyquistHeader`; `LastFmConfig` |
| Persistence & paths | [paths.rs](../src/paths.rs), [bookmarks.rs](../src/bookmarks.rs) | `config_dir`, `cache_dir`, `file`; `Bookmark`, `BookmarkStore` |

Dependency direction is one-way: `app.rs` composes the other layers; `library.rs`
and `radio.rs` hold the canonical state; `sync.rs`, `mcp.rs` and the CLI call the
same library and playback APIs rather than duplicating workflows. Thread-facing
shared state is wrapped in `Arc<Mutex<...>>` (for example `SyncState.library` and
`SyncState.radio`), while the egui event loop owns `SoundGiraffeApp`.

### Persistence

[paths.rs](../src/paths.rs) resolves `<config_dir>` from `SG_CONFIG_DIR`, then
OS defaults (`$XDG_CONFIG_HOME/soundgiraffe`, `%APPDATA%\soundgiraffe`,
`~/Library/Application Support/soundgiraffe`) and provides `cache_dir()`. Files
under `<config_dir>` are:

- `library.json` (`Library::path`), `radio.json` (`RadioLibrary::path`),
  `podcasts.json`, `bookmarks.json`, `lastfm.json`.
- `playlists/<id>.sgpl` for `.sgpl` v1 playlists ([sgpl.rs](../src/sgpl.rs),
  [SGPL.md](SGPL.md)).
- `settings.txt` (tab/`key=value`, [settings.rs](../src/settings.rs)),
  `session.json` ([session.rs](../src/session.rs)), `fx.json`, `party.json`.
- `sessions/*.sgsession` ([multitrack.rs](../src/multitrack.rs)),
  `skins/*.sgskin` ([skins.rs](../src/skins.rs)),
  `plugins/*.sgplugin` ([plugins.rs](../src/plugins.rs)).
- `synced/<id>.<ext>` for files uploaded through sync; `edited/`, `mixdowns/`
  and `recordings/` for generated audio.

Backup/restore is a versioned JSON snapshot (`BACKUP_FORMAT`, `BACKUP_VERSION`,
`LibraryBackup` in [library.rs](../src/library.rs)).

## Android app layers

Kotlin package `com.soundgiraffe.app`, rooted at
[android/app/src/main/java/com/soundgiraffe/app](../android/app/src/main/java/com/soundgiraffe/app):

| Layer | Files | Types / role |
| --- | --- | --- |
| Application & entry | [SoundGiraffeApplication.kt](../android/app/src/main/java/com/soundgiraffe/app/SoundGiraffeApplication.kt), [MainActivity.kt](../android/app/src/main/java/com/soundgiraffe/app/MainActivity.kt) | `SoundGiraffeApplication` creates the lazy `LibraryRepository`; `MainActivity` handles permissions and hosts the Compose root |
| Data | [Models.kt](../android/app/src/main/java/com/soundgiraffe/app/data/Models.kt), [LibraryRepository.kt](../android/app/src/main/java/com/soundgiraffe/app/data/LibraryRepository.kt), [SyncClient.kt](../android/app/src/main/java/com/soundgiraffe/app/data/SyncClient.kt), [SgplCodec.kt](../android/app/src/main/java/com/soundgiraffe/app/data/SgplCodec.kt), [PlaylistCodecs.kt](../android/app/src/main/java/com/soundgiraffe/app/data/PlaylistCodecs.kt), [QueryParser.kt](../android/app/src/main/java/com/soundgiraffe/app/data/QueryParser.kt), [DuplicateFinder.kt](../android/app/src/main/java/com/soundgiraffe/app/data/DuplicateFinder.kt), [PeerWifiSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/PeerWifiSync.kt), [BluetoothPeerSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/BluetoothPeerSync.kt), [BluetoothSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/BluetoothSync.kt), [UsbSyncManager.kt](../android/app/src/main/java/com/soundgiraffe/app/data/UsbSyncManager.kt) | `Track`, `Playlist`, `RadioStation`, `SkinPalette`, `SkinMode`, `SyncConfig`, `NowPlayingState`; `LibraryRepository` reads MediaStore and stores ratings/play counts/sync state in `SharedPreferences`; `SyncClient` and `discoverDesktop` implement Sync v1; `SgplCodec` (`SgplPlaylist`, `SgplEntry`, `SgplRuleSet`) mirrors the desktop format; peer sync objects handle phone-to-phone and offline transports |
| Playback | [PlaybackService.kt](../android/app/src/main/java/com/soundgiraffe/app/playback/PlaybackService.kt) | `PlaybackService : MediaLibraryService` with `ExoPlayer`, `MediaLibrarySession`, browse tree roots (`ROOT_ID`, `TRACKS_ID`, `PLAYLISTS_ID`, `RADIO_ID`), Android `Equalizer`/`BassBoost` and custom session commands |
| Car | [SoundGiraffeCarService.kt](../android/app/src/main/java/com/soundgiraffe/app/car/SoundGiraffeCarService.kt) | `SoundGiraffeCarService : CarAppService` (MEDIA category), `CarPlayback` shared `MediaController`, `CarHomeScreen` list templates |
| UI | [ui/PlayerConnection.kt](../android/app/src/main/java/com/soundgiraffe/app/ui/PlayerConnection.kt), [ui/theme/Skin.kt](../android/app/src/main/java/com/soundgiraffe/app/ui/theme/Skin.kt), [ui/screens](../android/app/src/main/java/com/soundgiraffe/app/ui/screens) | `PlayerSnapshot`, `rememberMediaController`, `rememberPlayerState`; `SkinTheme` and palette primitives; Compose screens `LibraryScreen`, `NowPlayingScreen`, `EqualizerScreen`, `RadioScreen`, `SettingsScreen`, `SyncScreen`, `WaveformScreen`, `MixerConsoleScreen` |
| Tests | [android/app/src/test/java/com/soundgiraffe/app](../android/app/src/test/java/com/soundgiraffe/app) | JUnit tests for codecs, query/rating/duplicate logic and sync: `SyncClientTest`, `SgplCodecTest`, `PeerWifiSyncTest`, `BluetoothPeerSyncTest`, `UsbSyncManagerTest`, `ModelsTest`, `PlaylistCodecsTest`, `QueryParserTest`, `DuplicateFinderTest` |

UI reads `LibraryRepository` and observes `PlaybackService` through a
`MediaController`; `SyncScreen` triggers `SyncClient` on `Dispatchers.IO` and
calls back into the repository and skin theme on the main thread.

## Wi-Fi Sync v1 data flow (desktop ↔ phone)

Server: [src/sync.rs](../src/sync.rs) (`SyncServer::start`, `SyncState`).
Client: [data/SyncClient.kt](../android/app/src/main/java/com/soundgiraffe/app/data/SyncClient.kt)
and [ui/screens/SyncScreen.kt](../android/app/src/main/java/com/soundgiraffe/app/ui/screens/SyncScreen.kt).
Protocol details and limits are specified in [SYNC.md](SYNC.md); `API_VERSION =
1`, `DISCOVERY_PORT = 4784`, default TCP port `4783`, 1 MiB JSON request cap and
128 MiB upload cap (`MAX_REQUEST_BYTES`, `MAX_UPLOAD_BYTES`).

1. **Discovery (LAN only).** With a non-loopback bind, `SyncServer` starts a
   UDP beacon thread on `4784`. Android's `discoverDesktop` sends a token-free
   `SG_DISCOVER` probe (broadcast or unicast); the desktop replies with
   `{"app":"SoundGiraffe","api_version":1,"port":<sync_port>}` and becomes a
   `DiscoveredDesktop(host, port)`. The token is never sent over UDP; the user
   enters it on the phone from desktop **Settings → Android Sync Server** and
   stores `SyncConfig(host, port, token)`.
2. **Authentication.** Every `/api/v1/*` request carries
   `Authorization: Bearer <sync_token>`, checked in constant time against
   `SyncState.token` (generated once by `ensure_sync_token` in
   [settings.rs](../src/settings.rs)). Failures return `401`; the server enforces
   `MAX_CONCURRENT = 8` and bounded socket timeouts.
3. **Pull.** `GET /api/v1/ping` verifies version, then `GET /api/v1/library`
   returns `tracks`, `playlists`, `folders`, `radio`, `radio_favorites`,
   `now_playing` and `skins`; `SyncClient.fetchLibrary()` turns this into
   `SyncPayload`. Full sync additionally calls `GET /api/v1/sync/state`, which
   returns `api_version`, `server_time_ms`, `library_revision`,
   `playlist_revision`, tracks, `.sgpl` `SgplPlaylist` objects, radio, skin
   palettes and a `files` inventory (`track_id`, `size_bytes`, `mtime_ms`,
   `available`). `GET /api/v1/skins` serves `SkinPalette` entries.
4. **Audio transfer.** For each available file, `SyncClient.downloadTrack` calls
   `GET /api/v1/files/<track_id>` with `Range: bytes=<offset>-` for resume,
   stores the bytes under the app's external music directory and triggers
   `MediaScannerConnection.scanFile`; `<track_id>` is validated as a safe ID and
   never mapped directly to a path. Local recordings go up via
   `POST /api/v1/files/<track_id>` with raw bytes and optional percent-encoded
   `X-SG-Ext` / `X-SG-Title` / `Artist` / `Album` / `Genre` / `Year` headers;
   the desktop writes `<config_dir>/synced/<id>.<ext>`, reads embedded tags via
   `read_track`, saves `library.json` and bumps `library_revision`.
5. **Push & delta merge.** Single-field pushes use `POST /rating`,
   `/playcount`, `/playlist`, `DELETE /playlist?id=`, `/radio` and
   `/nowplaying` (`NowPlaying`). Bidirectional full sync sends
   `POST /api/v1/sync/delta` with `device_id`, base revisions, `modified_ms`,
   `ratings`, `play_counts`, `playlists_upsert` (`.sgpl` objects),
   `playlists_delete` and `stations_upsert`. `SyncState.metadata_timestamps`
   keys `rating:<id>`, `play_count:<id>`, `playlist:<id>` and `station:<id>`;
   the desktop applies a field only when the incoming `modified_ms` is at least
   the stored timestamp (last-write-wins), counts strictly older entries as
   `conflicts`, increments both revisions once, appends to `device_log` and
   returns the fresh `/sync/state` payload.
6. **Local application.** `LibraryRepository.applySyncPayload` writes tracks,
   playlists, radio, favorites and the first received `SkinPalette` into
   MediaStore-backed/preference state; saved revisions and `device_id` anchor the
   next delta. Known client limits are listed in [SYNC.md](SYNC.md).

Offline fallbacks (Bluetooth SPP/PAN and USB bundles) share the same payloads;
see [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) and
[PEER-SYNC.md](PEER-SYNC.md).

## Plugin ABI boundary

[plugins.rs](../src/plugins.rs) (`PluginHost`, `ABI_VERSION = 1`,
`ENTRY_SYMBOL = b"soundgiraffe_plugin_entry\0"`, `MAX_PLUGIN_OUTPUT = 64 KiB`)
defines the boundary. Three plugin kinds converge on `run(&[Track]) ->
Result<Vec<String>, String>`:

- **Built-in Rust**: `SoundGiraffePlugin` trait (`wanted_name`, `version`,
  `init`, `run`) registered with `PluginHost::register_rust`.
- **Declarative**: `*.sgplugin` `key=value` manifests instantiated as
  `DeclarativePlugin` with `filter`, `summary` and `rename-pattern` actions; no
  native code, so they are portable.
- **Native C ABI**: `.so` / `.dylib` / `.dll` loaded with `libloading` and
  `std::env::consts::DLL_EXTENSION`. The plugin exports
  `const sg_plugin_descriptor *soundgiraffe_plugin_entry(void)` with
  `abi_version == 1`, `name`, `version` and a `run` callback. The host checks
  `desc.abi_version`, builds NUL-terminated UTF-8 `SgTrackView` values for each
  `Track` (`path`, `title`, `artist`, `album`, `genre`, `rating: u8`) and passes
  a caller-owned `out_buf` of `MAX_PLUGIN_OUTPUT` bytes. `run` writes UTF-8
  lines into that buffer and returns the byte length or a negative error; the
  host splits lines and prefixes `[<name>]`.

The FFI contract forbids returning pointers into plugin-owned memory and keeps
track views borrowed for the duration of the call, avoiding allocator mismatches
across toolchains. Plugins need only the standalone header
[include/soundgiraffe_plugin.h](../include/soundgiraffe_plugin.h) (`sg_track_view`,
`sg_plugin_descriptor`, `sg_plugin_emit`) or the `#![no_std]` Rust crate
[crates/sg-plugin-api](../crates/sg-plugin-api/src/lib.rs)
(`plugin_entry!`, `emit_line`, `field`, `track_slice`). See
[PLUGINS.md](PLUGINS.md), [PLUGIN-DEVELOPMENT.md](PLUGIN-DEVELOPMENT.md) and
[PLUGIN-COMPATIBILITY.md](PLUGIN-COMPATIBILITY.md) for authoring and for the
separate adapter layer in [compat.rs](../src/compat.rs) (LADSPA, Nyquist,
external DSP/effect formats). The MCP stdio server in
[mcp.rs](../src/mcp.rs) is another consumer of the same library, playback,
skin and plugin APIs; see [MCP.md](MCP.md).
