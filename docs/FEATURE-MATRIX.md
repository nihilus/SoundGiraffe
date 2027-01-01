# Feature Matrix

This matrix records what is actually implemented in the two SoundGiraffe
clients: the desktop application (Rust, `egui`/`eframe`, crate version 0.1.0)
and the Android companion (Kotlin, Jetpack Compose, version 0.1.0). It is
derived from `src/`, `crates/sg-plugin-api/`, `include/`,
`android/app/src/main/java/`, `Cargo.toml` and `android/app/build.gradle.kts`.

**Legend:** **Yes** = implemented, **Partial** = implemented with the limits
described below, **No** = not implemented in that client. "No" means the
feature is absent from the source, not merely unfinished.

## Overview

| Feature | Desktop (Rust / egui) | Android (Kotlin / Compose) | Notes |
| --- | --- | --- | --- |
| Library scan | Yes | Partial | Desktop recursive folder scan with added/updated/removed report; Android reads MediaStore on demand, no filesystem walker or background rescan |
| Metadata / tags | Yes | Partial | Desktop `lofty` tag reader + own ID3 reader; Android only MediaStore columns (no album artist, track/disc, size, comment) |
| ID3 parser | Yes | No | Read-only ID3v1 and ID3v2.2–2.4 (`src/id3.rs`); tag writing uses `lofty` via `src/tagwrite.rs` |
| Tag writing | Yes | No | Desktop Edit Tags dialog writes title, artist, album, genre, year, track, rating (`POPM`) and comment; filename auto-tagging derives title, artist and track number only |
| Cover art | Yes | Partial | Desktop embedded APIC extraction/caching + album art webservices (MusicBrainz / Cover Art Archive); Android loads embedded artwork from the playing file via `MediaMetadataRetriever` (8-entry cache, 8 MiB cap) and, when absent and artist/album/title are known, falls back to iTunes Search then MusicBrainz + Cover Art Archive `front-500` (512 KiB JSON / 4 MiB image caps, 3 redirects, image magic check, 1024 px decode, 8-entry memory and 32-file disk cache; no cache TTL/refresh UI) |
| Lyrics | Yes | Partial | Embedded / `.lrc` / `USLT` + LRCLIB and lyrics.ovh lookups; desktop highlights the active LRC line during playback; Android fetches LRCLIB on demand via Fetch Lyrics (`syncedLyrics` preferred, `plainLyrics` fallback; 32-entry SharedPreferences cache), parses LRC with `LrcParser` (multiple stamps, sorted, active index) and highlights/auto-scrolls the active line with click-to-seek, falling back to plain text; no lyrics.ovh fallback, no embedded/USLT/`.lrc` sidecars, no automatic fetch |
| Web radio | Yes | Yes | Stream playback, favorites, custom stations; desktop also probes ICY headers and decodes continuous `StreamTitle` metadata live in Now Playing |
| Radio Browser directory | Yes | Yes | Both query `de1.api.radio-browser.info`; desktop adds country filter, Android search by name/tag |
| Podcast RSS subscriptions | Yes | Yes | Desktop RSS 2.0 feed subscriptions, manual refresh and episode playback as Web Radio stations; Android `PodcastScreen` manages up to 100 feeds (SharedPreferences), fetches/parses RSS with a 4 MiB cap, shows up to 100 episodes and plays them through Media3; no automatic refresh, download/cache or listened state in either client |
| Playlists: static | Yes | Yes | Desktop create/delete/edit membership plus `.sgpl` v1 export/import and `<config>/playlists/*.sgpl` persistence; Android create/delete/play local playlists, `.sgpl` codec for sync bundles, SAF import of M3U/M3U8/XSPF/PLS/SGPL and export dialog for M3U/XSPF/SGPL (4 MiB cap; PLS encoder exists but is not in the dialog) |
| Playlists: autoplaylist | Yes | No | Rule-based dynamic playlists on desktop (also convertible to `.sgpl` rule trees); Android displays the `auto` flag from sync and evaluates synced `.sgpl` rules during sync (`SgplCodec.evaluateRules`), but has no rule editor |
| M3U / M3U8 / XSPF / PLS | Yes (partial GUI) | Yes | Desktop GUI M3U import/export + XSPF/PLS export; `--import-playlist` and `--export-m3u`/`--export-xspf`/`--export-pls`/`--export-sgpl` cover all formats; `.m3u8`/`.pls` stream URL resolution; Android LibraryScreen SAF import detects M3U/M3U8, XSPF, PLS and SGPL, export offers M3U, XSPF and SGPL via `PlaylistCodecs`/`SgplCodec` (4 MiB cap; `exportPls` is tested but not exposed in the dialog) |
| Playback queue | Yes | Partial | Desktop ordered queue with shuffle/repeat, restored from `session.json`; Android persists media IDs (tracks/radio), current index, position, shuffle/repeat and volume in SharedPreferences on state changes, every 2 s while playing and on destroy, restoring/preparing on service start and dropping missing items; no queue screen or reorder/remove |
| Ratings | Yes | Yes | 5-star UI in both; desktop also imports and writes POPM; synced over the API |
| Play count / last played | Yes | Partial | Desktop increments on play and stores `last_played`; Android counts plays locally but never calls `pushPlayCount` |
| Search | Yes | Yes | Desktop and Android fall back to case-insensitive substring over title, artist, album, genre; Android switches to `QueryParser` field/comparison/AND filtering when the query has `:`, `<`, `>` or `AND`, and has a Find Duplicates dialog backed by `DuplicateFinder` |
| Sort | Yes | Yes | Desktop 9 sort keys + direction; Android cycles 5 sort modes (Title, Artist, Album, Year, Rating) |
| Equalizer (10-band) | Yes | Yes | Same 10 frequencies (60 Hz–16 kHz), ±12 dB; desktop 8 presets with live rebuild, Android EqualizerScreen 5 presets + bass boost (not persisted), MixerConsole/PlaybackService 8 preset names; MixerConsole persists EQ/bass settings and re-sends them on attach; effects attached once in `onCreate()` |
| Preamp | Yes | No | Desktop ±12 dB (`MixerConfig`) |
| EBU R128 / ReplayGain loudness analysis | Yes (analysis only) | No | `src/replaygain.rs` (ITU-R BS.1770 integrated LUFS, peak, track/EBU gain), `--analyze-loudness FILE`, MCP `loudness_analyze`; gain is not applied during playback |
| Stereo balance | Yes | No | Desktop −1..+1 on stereo samples |
| Crossfade | Yes | No | Desktop overlapping outgoing fade-out + incoming fade-in (0–12 s); not decoder-level gapless |
| Spectrum / oscilloscope | Yes | Partial | Desktop 64-point Hann-window FFT into 24 log-spaced bars + 128-sample waveform; Android `AudioVisualizer` attaches `android.media.audiofx.Visualizer` to the ExoPlayer audio session for a live 24-band spectrum and waveform overlay in `SpectrumBars` (animated fallback when inactive); `WaveformScreen` shows decoded local peaks (synthetic fallback) and there is no dedicated oscilloscope screen |
| Classic skins (`.wsz`/`.zip`/`.sgskin`) | Yes | Partial | Desktop archive/directory/JSON palette loader; Android imports/selects `.sgskin`/`.json` palettes via SAF (256 KiB cap, up to 32 stored in a synced/imported list alongside sync-received palettes) but has no `.wsz`/`.zip` bitmap skin loading and no Android Auto skin bitmaps |
| Themes (Light / Dark / Follow OS) | Yes | Yes | Desktop resolves OS theme via `gsettings` on Linux/BSD; Android offers 9 modes (Follow OS, Modern Light/Dark, Chrome, Winamp Classic, Winamp Midnight, XMMS, Audacity, Custom) with polished Modern/skins styling, shared skin-driven Compose components and a custom launcher/notification icon |
| Hotkeys | Yes | No | Desktop-only window-local keyboard shortcuts (transport, seek, volume, bookmarks, jump-to-time, undo/redo, window toggles, Add Files) |
| File organize | Yes | No | Preview + move/rename on desktop only |
| Plugins (built-in / declarative / native C ABI) | Yes | No | Desktop-only plugin host, with a C header and `#![no_std]` Rust API crate for authors |
| Last.fm scrobbling / love / similar | Yes (partial GUI) | Yes (partial GUI) | Desktop client for now-playing, scrobble, love/unlove, track info and similar tracks (GUI covers scrobble/now-playing/love); Android `LastFmClient`/`LastFmStore` + `LastFmScreen` (manual now-playing/scrobble/love/unlove/info/similar, 100-entry pending scrobble queue with flush) and `PlaybackService` automatic now-playing/scrobble with failed-scrobble queueing; no `auth.getSession` UI flow on either client |
| MCP AI server | Yes | No | Desktop-only stdio JSON-RPC 2.0 server (`soundgiraffe --mcp`) with tools and resources |
| `.sgpl` v1 playlists with metadata | Yes | Partial | Desktop native format with mixing directives, rule AST, includes, tags and per-entry overrides; Android `.sgpl` codec supports a reduced field set for sync/peer/USB transport and LibraryScreen import/export |
| Sync v1 Wi-Fi discovery | Yes (server) | Yes (client) | Token-free UDP 4784 beacon on LAN binds + Android "Find Desktop on Wi-Fi" |
| Sync v1 audio / delta exchange | Yes (server) | Yes (client) | `.sgpl` playlists, bidirectional `/files/<id>` transfer with `Range` resume, `/sync/state` and `/sync/delta` last-write-wins merges |
| USB/MTP folder bundle (v1) | Yes | Yes | Plain-folder `soundgiraffe-sync.json` + `audio/` + `playlists/*.sgpl` export/import on both clients |
| Backup / restore | Yes (CLI) | Yes (partial) | Desktop `--backup`/`--restore` JSON (CLI only); Android Settings SAF Export/Import Backup JSON v1 (16 MiB cap, playlists/radio/custom skins/ratings/plays/optional Last.fm config; UI omits secrets and merges); audio, caches, podcast feeds, queue and sessions are not included |
| Phone-to-peer sync (Wi-Fi, Bluetooth SPP, USB/OTG) | No | Yes | Android-only phone ↔ phone transports (UDP 4786 / TCP 4785, Bluetooth RFCOMM v1, USB bundle); desktop has no peer listener |
| DAW multitrack `.sgsession` / mixdown | Yes | No | Desktop-only timeline lanes, clips, master FX and offline stereo mixdown |
| Offline audio edits | Yes | No | Desktop-only fade, normalize, reverse, trim, gain and silence on decoded PCM |
| Waveform timeline / post-FX chain / undo-redo | Yes | Partial | Desktop waveform peaks and A–B loop, live `FxChain` post-FX (compressor/delay/reverb/limiter/meters) and bounded library undo/redo; Android has a routed `WaveformScreen` with `WaveformAnalyzer` decoded local peaks (synthetic fallback), zoom, ruler, seek and A–B loop, MixerConsole drives platform EQ/bass boost while channel-strip controls/meters are UI-state only, and there is no post-FX chain or undo-redo |
| Recorder (ogg/mp3/aac/flac/wav/au, 16/24-bit) | Yes | Partial | Desktop encoding supports 6 formats and 16/24-bit PCM; GUI selects format, bit depth, sample rate (22.05–96 kHz) and mono/stereo; default input only, FLAC 16-bit, Ogg/MP3/AAC via `ffmpeg`; Android Settings records microphone audio with MediaRecorder to AAC `.m4a` (128 kb/s, 44.1 kHz stereo, 10 min cap) after runtime `RECORD_AUDIO`, saving under `Music/recordings`, with no format/rate/pause/cancel controls |
| Party / auto-DJ | Yes | No | Desktop-only rated, play-count-balanced continuous playback on queue exhaustion |
| Bookmarks / Jump to Time | Yes | No | Desktop-only named track bookmarks and absolute/relative time seeking |
| Android Auto Car App + Media3 browse tree | No | Yes | `CarAppService` with `ListTemplate` screens and `MediaLibraryService` browse tree |
| Supported audio formats | 27 listed, 10 playable | 8 listed by MediaStore | See format table below; Android decoding depends on device codecs |
| Desktop integration | Yes | N/A | `.desktop` entry, freedesktop icons, compiled-in Windows/macOS icons |

## Library, metadata and tags

### Desktop
- `Library::scan_folders` (`src/library.rs`) walks configured folders
  recursively (`MAX_SCAN_DEPTH = 12`, `MAX_SCAN_FILES = 100_000`), skips
  symlinks, sorts paths and reports `added`, `updated`, `removed` and `errors`.
  Removed paths are pruned from playlist membership. State is saved as pretty
  JSON at `<config_dir>/library.json` using a `.tmp` + rename write.
- `read_track` uses `lofty::read_from_path` for title, artist, album artist,
  album, genre, year, track/disc numbers, embedded lyrics, comment, duration
  and cover art. Embedded covers up to 8 MiB are cached in
  `<cache_dir>/covers/<track_id>.{png,webp,jpg}`.
- Track IDs are 64-bit FNV-1a hashes of the path with `\` normalized to `/`.
- `<stem>.lrc` sidecars are read from the same directory; `crate::id3` supplies
  `USLT` lyrics and `POPM` ratings that `lofty` does not expose directly.
- On rescan, existing `play_count`, `last_played`, `rating`, `lyrics` and
  `cover_path` are preserved. Rating edits in the track table are stored in
  `library.json` only; the Edit Tags dialog writes title, artist, album, genre,
  year, track, `POPM` rating and comment through `src/tagwrite.rs` (`lofty`),
  while ♻ Auto-Tag derives title, artist and track number from filenames;
  existing cover art and lyrics are left intact.
- Views: Now Playing, Tracks, Artists, Albums, Genres, Recent, Top Rated,
  Playlists, Autoplaylists, Web Radio, Podcasts, Plugins and Settings. In a
  classic skin the sidebar is replaced by the player deck, optional equalizer
  window, visualizer window and playlist window.
- Session state (`<config_dir>/session.json`, `src/session.rs`) restores the
  queue and position, active view, sort key and direction, EQ/playlist/
  visualizer window visibility, track selection and radio search/favorites
  filters. `settings.txt` stores `window_w` / `window_h` for the startup window
  size and the EQ/radio/skin settings; `on_exit` saves settings, library, radio
  and session state.

### Android
- `LibraryRepository` (`android/app/src/main/java/com/soundgiraffe/app/data/LibraryRepository.kt`)
  queries `MediaStore.Audio.Media.EXTERNAL_CONTENT_URI` with
  `IS_MUSIC != 0` for `_ID`, `TITLE`, `ARTIST`, `ALBUM`, `GENRE` (if the column
  exists, otherwise empty), `YEAR`, `DURATION` and `DATA`, sorted by title.
  There is no tag-reading library, no `albumArtist`, track/disc number, file
  size or comment field, no file watcher and no automatic rescan; `LibraryScreen`
  reloads on composition and `PlaybackService` reloads on browse/search.
- Ratings (`rating:<id>`), play counts (`plays:<id>`), playlists, radio
  stations/favorites, sync config, skin choice/custom/synced skin list, Last.fm
  config/pending scrobbles, podcast feed URLs/refresh timestamps, lyrics cache
  and playback queue state live in one `SharedPreferences` file named
  `soundgiraffe`; there is no Room/SQLite store.
- `stableId(path)` computes an un-padded hex FNV-1a over the MediaStore `DATA`
  path, while desktop `track_id` formats the same hash as 16 hex digits; IDs
  match only when both clients use identical paths and formatting.

### ID3 parser (`src/id3.rs`)
Read-only, bounds-checked parser complementing `lofty`:

| Item | Support |
| --- | --- |
| Versions | ID3v1 (`TAG` footer), ID3v2.2, 2.3 and 2.4 |
| Header | 10-byte header, syncsafe size, extended header flag `0x40`, footer flag `0x10` |
| Text encodings | Latin-1 (`0`), UTF-16 with BOM / LE (`1`), UTF-16BE (`2`), UTF-8 (`3`) |
| Frames | `TIT2`/`TT2`, `TPE1`/`TP1`, `TPE2`/`TP2`, `TALB`/`TAL`, `TCON`/`TCO`, `TYER`/`TYE`/`TDRC`/`TDAT`, `TRCK`/`TRK`, `TPOS`/`TPA`, `COMM`/`COM`, `USLT`/`ULT`, `POPM`, `APIC`/`PIC`, `TXXX`/`TXX`, and other `T*` frames |
| Genre | Expands `(N)` numeric genres using the 80 standard ID3v1 genre names |
| Rating | `POPM` byte mapped to 0–5 stars via `((b * 5 + 128) / 255)` |
| Cover | `APIC`/`PIC` MIME type and image bytes |

Limits: unsynchronisation is applied only for v2.4 when the header flag
`0x02` is set; the extended header size is used directly without the v2.3
size-field adjustment; genre expansion covers only the 80 ID3v1 entries; the
whole file is read into memory when checking for tags. This parser is
read-only; tag writing uses `lofty` through `src/tagwrite.rs`.

### Cover art and lyrics webservices (desktop `src/web.rs`; Android embedded/remote/LRCLIB)
- One `ureq` agent with rustls, a 12 s timeout, and bounded reads (2 MiB JSON,
  8 MiB image).
- Cover art: album artwork search (`entity=album`, `artworkUrl100` upgraded to
  `600x600bb`), falling back to MusicBrainz release lookup + Cover Art Archive
  `front-500`. PNG/JPEG magic bytes are checked and the image is cached at
  `<cache_dir>/webcovers/<track_id>.jpg`.
- Lyrics: LRCLIB (`syncedLyrics` preferred) falling back to `lyrics.ovh`,
  cached at `<cache_dir>/lyrics/<track_id>.txt`. On desktop `web::parse_lrc`
  parses LRC timestamps (including multiple timestamps per line) and
  `web::active_lyric_line` highlights the current line during playback; untimed
  lyrics fall back to plain display. `[offset:…]` tags are ignored.
- Downloads happen on background threads during playback when
  `fetch_art_and_lyrics` is on and the track lacks an embedded cover or lyrics.
  There is no cache TTL or invalidation.
- Android (`LibraryRepository`, `LrcParser`, `NowPlayingScreen`) loads embedded
  artwork with `MediaMetadataRetriever` (8-entry LRU cache, 8 MiB cap). When
  embedded art is missing and artist/title/album are non-blank, it falls back to
  remote artwork: iTunes Search (`artworkUrl100` upgraded to `600x600bb`), then
  MusicBrainz release lookup + Cover Art Archive `front-500`. Requests are
  bounded (512 KiB JSON, 4 MiB image, 3 redirects, PNG/JPEG magic check,
  8192 px source/1024 px decode limits, 8-entry memory cache, 32-file
  `files/covers` disk cache). Fetch Lyrics queries LRCLIB on demand
  (`syncedLyrics` preferred, `plainLyrics` fallback; 512 KiB response cap,
  8 s/15 s timeouts, 32-entry SharedPreferences cache). `LrcParser.parse` reads
  multi-stamp LRC lines and sorts them; `activeLineIndex` drives active-line
  highlighting and auto-scroll, and tapping a line seeks to its timestamp, while
  untimed lyrics fall back to plain text. There is no lyrics.ovh fallback, no
  embedded/`USLT`/`.lrc` sidecar lyric reading, no automatic lyric fetch and no
  cache TTL on Android.

## Playlists, queue, ratings and search

- **Static playlists**: desktop `create_playlist`, `delete_playlist`,
  `create_autoplaylist`, `export_m3u` (`#EXTM3U`, `#PLAYLIST`, `#EXTINF`, path),
  `import_m3u` (relative path resolution, importing unknown audio files),
  `export_xspf` / `export_pls` (GUI **XSPF / PLS…** export and
  `--export-xspf` / `--export-pls`), and `parse_xspf` / `parse_pls` via
  `--import-playlist`; GUI dialogs for new playlists and M3U import/export,
  XSPF/PLS export (extension selects XSPF or PLS), and `.m3u`/`.m3u8`/`.sgpl`
  launch-argument import; XSPF/PLS/SGPL import and SGPL export are CLI/MCP
  only.   Android creates local playlists (`pl:<8-char UUID>`), lets a track be
  added to a playlist from the track row, plays a playlist in order and deletes
  playlists locally; LibraryScreen **Import Playlist** uses a SAF picker for
  M3U/M3U8, XSPF, PLS and SGPL (detected by extension, MIME or content; 4 MiB
  cap, references resolved by id/path/URI/title/filename, unresolved entries
  skipped) and **Export Playlist** offers M3U, XSPF and SGPL (4 MiB cap).
  `PlaylistCodecs.exportPls` exists and is tested but is not offered in the
  dialog, and Android never calls `SyncClient.deletePlaylist`.
- **Autoplaylists**: desktop `AutoPlaylist` matches all filled-in rules —
  artist/album/genre/title substrings, `min_rating` 0–5 and
  `year_from`/`year_to` (0 disables a bound) — evaluated dynamically on read.
  Android displays the `auto` flag and evaluates synced `.sgpl` rules during sync via `SgplCodec.evaluateRules`, but has no rule editor.
- **Queue**: desktop `queue: Vec<String>` + `queue_pos` (restored from
  `session.json`), repeat off/all/one, shuffle, previous restarts a track after
  3 s, add-selection-to-queue and clear queue. Android uses ExoPlayer's
  `MediaItem` list via `playTracks()` and persists `playback_queue_state`
  (media IDs for tracks/radio, current index, position, shuffle/repeat, volume)
  in SharedPreferences, restoring and preparing it on service start while
  dropping missing items; there is no queue screen or reorder/remove UI.
- **Ratings / play count**: 5-star `StarRating` control in both clients;
  clicking the active star clears the rating to 0. Desktop `play_id` increments
  `play_count` and sets `last_played` on play; Android `recordPlay` increments
  the local count on play start (not completion). Android checks ratings only
  when pulling the library (`ratingOf(id) == 0 && t.rating > 0`) and does not
  import play counts; `SyncClient.pushPlayCount`, `deletePlaylist` and
  `pushNowPlaying` exist but are never called from any screen.
- **Search / sort / duplicates**: both clients keep case-insensitive
  substring search over title, artist, album and genre. Desktop `SortKey` has 9
  keys (Title, Artist, Album, Genre, Year, Rating, Duration, PlayCount, Path)
  with ascending/descending column headers; Android cycles 5 sort modes
  (Title, Artist, Album, Year descending, Rating descending), has `"Starred"`
  and per-genre filter chips, and 5 tabs (Tracks, Artists, Albums, Genres,
  Playlists) with group drill-down. Android LibraryScreen switches to
  `QueryParser` advanced filtering when the query contains `:`, `<`, `>` or the
  `AND` keyword: field:value, quoted values, plain text and `>=`/`<=`/`>`/`<`/`=`
  comparisons over title/artist/album/genre/path/uri/id and rating/year/
  playcount/duration, with AND semantics only. **Find Duplicates** opens a
  dialog from `DuplicateFinder` (normalized artist/title or duration +
  `path.length` substitute) that lists all groups and can remove duplicate IDs
  from local playlists. `PlaybackService.onSearch` / `onGetSearchResult` /
  `onPlayFromSearch` still use 4-field substring matching for Media3 and voice
  search.

## Audio, DSP and visualizer

- **Desktop** `AudioEngine` uses `rodio`/`cpal` with
  `DeviceSinkBuilder::open_default_sink()` (ALSA on Linux, CoreAudio on macOS,
  WASAPI on Windows) for files and HTTP streams; `.m3u8`/`.pls` URLs have their
  first non-comment URL line resolved before streaming. `open_stream` requests
  `Icy-MetaData: 1`; when `icy-metaint` is present (clamped 1–65,536) the body
  is wrapped in `IcyMetadataReader`, which strips inline metadata blocks (max
  65,536 bytes each), extracts `StreamTitle` via `parse_stream_title`, and
  exposes the latest title through `AudioEngine::stream_title()`. The GUI polls
  it and updates the Now Playing title for radio with the station name as
  artist. Live streams cannot seek.
- **Desktop** `MixerSource` applies 10 cascaded RBJ peaking biquads
  (`Q = 1.41`) at `60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000`
  Hz (`-12..+12` dB each), preamp (`-12..+12` dB), stereo balance (`-1..+1`),
  crossfade (`0..12` s) and final clamping. Eight presets: Flat, Rock, Pop,
  Jazz, Classical, Bass Boost, Vocal, Electronic; plus an AUTO toggle.
  `crossfade_secs` (0–12 s) overlaps an outgoing `FadingOut` sink fading out
  with the incoming `MixerSource` fading in. `AudioEngine::play_inner` then
  wraps the mixer in a post-FX `FxChain` (compressor, ping-pong delay,
  Schroeder reverb, channel gain/pan, optional brickwall limiter, meters;
  `FxConfig` persisted in `fx.json`), and `set_mixer` / `set_fx` restart the
  current source at its saved position and pause state so changes take effect.
  **Limits:** no decoder-level gapless transition; `MixerSource` still
  hard-clamps before the post-FX chain and `FxConfig::default()` has the
  limiter disabled; EBU R128/ReplayGain analysis is available (`replaygain.rs`,
  `--analyze-loudness`, MCP `loudness_analyze`) but the computed gain is not
  applied to playback; no output-device selection.
- **Android** `PlaybackService` uses Media3 `ExoPlayer` +
  `MediaLibrarySession`. `EqualizerScreen` exposes the same 10 bands
  (`±12` dB, sent as `level_mb = db * 100`), 5 presets (Flat, Rock, Pop, Jazz,
  Bass Boost) and a bass boost slider (0–1000), while `MixerConsoleScreen`
  exposes 8 presets, persistent bands/bass/normalize/crossfade/volume/strip
  settings and simulated meters; EQ/bass controls reach `PlaybackService` in
  `onCustomCommand` via `android.media.audiofx.Equalizer` and `BassBoost`.
  Effects are attached once in `onCreate()` (optional, wrapped in `try/catch`)
  and released in `onDestroy()`; they are not re-attached if the audio session
  ID changes. EqualizerScreen bands are not persisted; MixerConsole persists
  bands, preset, bass boost, master volume, strip settings, normalize and
  crossfade preferences, re-sending EQ/bass on controller attach. Channel-strip
  gain/pan/mute/solo, normalize and crossfade remain UI-state only (not applied
  to playback) and its meters are simulated. **Preamp, stereo balance, FX
  chain and crossfade are absent on Android.**
- **Spectrum / oscilloscope**: desktop `Analyser` runs a 64-point radix-2 FFT
  with a Hann window over live audio samples, grouping bins into 24 log-spaced
  bars (peak per band, `sqrt` scaling, 0.25 s decay half-life), alongside a
  128-sample waveform ring buffer and peak meter painted into an LCD panel.
  Android `AudioVisualizer` attaches `android.media.audiofx.Visualizer` to the
  active ExoPlayer audio session (1024-point capture, 24 log-spaced 40 Hz–16 kHz
  bands with attack/decay smoothing, waveform up to 1024 samples);
  `PlaybackService` attaches on ready/playing and detaches on destroy, and
  `SpectrumBars` polls it every 50 ms for a live spectrum plus waveform overlay,
  falling back to animated sinusoidal envelopes when no live session exists.
  `WaveformScreen` decodes local files with `WaveformAnalyzer` (bounded,
  synthetic fallback) and is opened from Now Playing; `RECORD_AUDIO` is used by
  the audio recorder, not the visualizer. `tools/demo_library.py` generates a small
  synthetic tagged WAV library for trying out desktop playback and scanning.

## Web radio and Radio Browser

- **Desktop** `RadioLibrary` (`<config_dir>/radio.json`) ships 10 default HTTPS
  stations with 4 favorites; custom stations (name, HTTP(S) URL, genre) can be
  added, removed and starred. `search_directory` queries
  `https://de1.api.radio-browser.info` (`hidebroken=true`, `order=votes`,
  `reverse=true`, limit 1–100) by name, tag and country code, preferring
  `url_resolved`. There is no server discovery/failover.
  `IcyMetadataReader` / `parse_stream_title` decode continuous `StreamTitle`
  metadata into `AudioEngine::stream_title()` when `icy-metaint` is present,
  and the GUI updates the radio Now Playing title with the station as artist;
  `probe_stream_metadata` still reads static ICY HTTP headers (`icy-name`,
  `icy-genre`, `icy-br`, etc.). `.pls` URLs are resolved via `File1=`.
- **Android** `RadioScreen` has name/tag search fields, Favorites/All chips,
  custom station dialog, star/delete/Add/Play rows and calls
  `LibraryRepository.radioBrowserSearch` (same endpoint, limit 40, name and
  tag only, `User-Agent: SoundGiraffe/0.1`, 10 s connect / 15 s read timeout).
  It seeds 6 default stations (stable IDs, genre and country fields set) and
  pushes newly added stations to the desktop sync server when host and token
  are configured. Android has no ICY header probing or continuous `StreamTitle`
  decoding.

## Skins, themes and hotkeys

- **Desktop** `SkinPack::load` accepts `.wsz` / `.zip` archives, skin
  directories and `.sgskin` / `.json` palettes; installed packs live in
  `<config_dir>/skins`. Built-in palettes are **Winamp Classic** (light chrome,
  green LCD) and a dark midnight variant. ZIP archives decode `.BMP`/`.PNG`
  bitmaps up to 4096x4096 and read `SKIN.XML`/`SKIN.INI` with a line-oriented
  heuristic for name, author, LCD and text colors. Only palette visuals are
  applied — there is no bitmap coordinate/region compositing, and the `zip`
  crate is built with `deflate` only (no bzip2/zstd skins).
- **Android** `Skin.kt` provides `SkinTheme` with 9 selectable modes: Follow OS
  (`MODERN`), Modern Light, Modern Dark, Chrome, Winamp Classic, Winamp
  Midnight, XMMS, Audacity, and Custom; `SkinPalette` mirrors the desktop
  `.sgskin` JSON palette fields, and the Modern/skins visual design shares
  skin-driven Compose components (LCD panel, bevel buttons, rounded/squared
  shapes) with custom adaptive launcher and notification icons. `.wsz`/`.zip`
  bitmap skin loading is absent on Android and Android Auto shows only a text
  skin banner with no bitmaps; `SettingsScreen` imports palette-only
  `.sgskin`/`.json` files through SAF (256 KiB cap), stores up to
  `MAX_CUSTOM_SKINS = 32` named palettes in SharedPreferences with a
  selectable synced/imported list, and sync payload palettes merge all entries
  with the first set active.
- **Desktop theme preference** (`Follow OS`, `Dark`, `Light`) resolves via
  `gsettings` on Linux/BSD: GNOME `color-scheme`, MATE and X-Cinnamon
  `gtk-theme`, recognizing `dark` plus `BlackMATE` / `HighContrastInverse`.
  On Windows and macOS it returns `None`. Classic palettes override the
  preference (Winamp Classic forces Light, midnight forces Dark).
- **Desktop hotkeys** (`SoundGiraffeApp::hotkeys` in `src/app.rs`, ignored
  whenever any egui widget has focus; fresh key presses only, window-local
  egui input with no global OS registration or remappable map):

| Key | Action |
| --- | --- |
| `Space`, `X` | Play / pause |
| `Z` | Previous track (restarts current track after 3 s) |
| `B` | Next track |
| `C` | Pause |
| `V` | Stop |
| `Left` / `Right` | Seek −5 s / +5 s |
| `Shift+Left` / `Shift+Right` | Seek −30 s / +30 s |
| `Alt+Left` / `Alt+Right` | Seek −60 s / +60 s |
| `Up` / `Down` | Volume +5% / −5% (persisted) |
| `L` | Add Files dialog |
| `J` | Bookmarks dialog |
| `Alt+E` | Toggle equalizer |
| `Alt+P` | Toggle playlist window |
| `Alt+D` | Toggle visualizer |
| `Alt+G` | Jump to Time dialog |
| `Ctrl+Z` | Undo last library change |
| `Ctrl+Y`, `Ctrl+Shift+Z` | Redo library change |

Modifier branches are exclusive in order (`Alt`, then `Ctrl`, then plain);
plain keys do not exclude `Shift`. Undo/redo covers library snapshots only,
not playback, audio edits or multitrack sessions. There are no key handlers on
Android.

## File organize and plugins (desktop only)

- **Organize Files**: template supports `<Artist>`, `<AlbumArtist>`, `<Album>`,
  `<Title>`, `<Track>` (zero-padded 2 digits), `<Year>`, `<Genre>`, `<Disc>`;
  default `<Artist>/<Album>/<Track> - <Title>`. Characters outside ASCII
  alphanumeric, space, `-`, `_` and `.` become `_`. The dialog previews
  source → destination before `Execute Move / Rename` calls `std::fs::rename`
  and updates `track.path` / `track.id`. Collisions with an existing destination
  are skipped silently; `.lrc` sidecars and cover caches are not moved, and
  there is no rollback on partial failure.
- **Plugin host** (`src/plugins.rs`): C ABI v1, entry symbol
  `soundgiraffe_plugin_entry`, 64 KiB caller-owned output buffer.
  - Built-in Rust plugins `AutoTagFromFilename` (reports filename patterns;
    does not modify tags) and `TopRatedReport` (top 10 tracks rated ≥ 4).
  - Declarative `.sgplugin` manifests with actions `filter`, `summary` and
    `rename-pattern` (preview only).
  - Native shared libraries (`.so`, `.dylib`, `.dll`) exposing
    `SgPluginDescriptor` (`abi_version`, `name`, `version`, `run`) and receiving
    `SgTrackView` (path, title, artist, album, genre, rating).
  - Plugins can be enabled/disabled and run individually or in bulk from the
    GUI or via `--list-plugins` / `--run-plugin`. No unload hook or
    event/capability API.
  - Authoring aid: `include/soundgiraffe_plugin.h` defines
    `SG_PLUGIN_ABI_VERSION = 1`, `SG_PLUGIN_MAX_OUTPUT = 65536`,
    `sg_track_view`, `sg_plugin_descriptor`, `soundgiraffe_plugin_entry` and
    the bounded `sg_plugin_emit` helper. `crates/sg-plugin-api` is a
    `#![no_std]` Rust crate with matching `#[repr(C)]` types,
    `ABI_VERSION = 1`, `MAX_PLUGIN_OUTPUT`, the `plugin_entry!` macro and
    `emit_line` / `field` / `track_slice` helpers. Example C and Rust plugins
    live under `examples/plugins/`.

## Sync v1: desktop ↔ Android Wi-Fi discovery, USB bundles and phone-to-peer sync

### Sync v1 HTTP API and Wi-Fi discovery

`src/sync.rs` provides an opt-in local HTTP/1.1 server (API v1, default port
`4783`, default bind `127.0.0.1`, bearer-token auth on **every** endpoint,
constant-time token comparison, 1 MiB JSON request cap, 128 MiB upload cap,
8 concurrent connections). `Settings::sync_bind_address()` binds `0.0.0.0`
when sync is enabled unless the configured bind is already a wildcard.
`SyncClient.kt` is the Android client (`HttpURLConnection`, 8 s connect /
15 s read for JSON, 60 s stream timeout, `http://<host>:<port>/api/v1`).
On a LAN bind, `start_discovery` also opens a token-free UDP beacon on
`DISCOVERY_PORT = 4784`: probes containing `SG_DISCOVER` receive
`{"app":"SoundGiraffe","api_version":1,"port":<sync_port>}`. Android's
`discoverDesktop()` broadcasts (or unicasts) `SG_DISCOVER` on UDP 4784 and
**Find Desktop on Wi-Fi** fills in host and port; the sync token is still
entered manually. No beacon runs on loopback-only binds.

| Method & path | Purpose | Android client |
| --- | --- | --- |
| `GET /api/v1/ping` | Version / liveness check | `ping()` |
| `GET /api/v1/library` | Tracks, playlists, folders, radio + favorites, now playing, skin palettes | `fetchLibrary()` |
| `POST /api/v1/rating` | Set track rating (0–5), save `library.json` | `pushRating()` |
| `POST /api/v1/playcount` | Increment play count, update `last_played` | `pushPlayCount()` defined, never called |
| `POST /api/v1/playlist` | Create or update a static playlist; also saves `<config>/playlists/<id>.sgpl` | `pushPlaylist()` |
| `DELETE /api/v1/playlist?id=…` | Delete a playlist and its `.sgpl` file | `deletePlaylist()` defined, never called |
| `POST /api/v1/radio` | Add a web radio station | `pushStation()` |
| `POST /api/v1/nowplaying` | Push now-playing status (in memory only) | `pushNowPlaying()` defined, never called |
| `GET /api/v1/skins` | List installed skin names and palettes | Not called by Android |
| `GET /api/v1/sync/state` | Full state snapshot with library/playlist revisions and timestamps | `fetchSyncState()` |
| `POST /api/v1/sync/delta` | Revision-based metadata/rating/playlist/station merge (last-write-wins) | `pushDelta()` |
| `GET /api/v1/files/<track_id>` | Download audio with `Range` resume (206 / 416) | `downloadTrack()` |
| `POST /api/v1/files/<track_id>` | Upload audio with `X-SG-*` metadata headers | `uploadTrack()` |

`SyncScreen` stores host/port/token, finds desktops over Wi-Fi, runs the full
sync (playlists + files + metadata) through `/sync/state`, `/sync/delta` and
`/files/<id>`, and also offers manual pulls/pushes.
Known limitations: plain HTTP only (no TLS), no keep-alive or chunked bodies;
`/library` returns `skins` as raw palette objects while `SyncClient.fetchLibrary`
expects `{"palette": ...}` wrappers (full sync uses `/sync/state` and `/skins`,
which return wrapped entries, so custom palettes arrive there; `/library` falls
back to empty palettes); `stableId` hex padding
differs from desktop `track_id`; no endpoints for playback control, queue,
search or M3U transfer; `/skins` returns palette data only, not bitmap assets.
`pushPlayCount`, `deletePlaylist` and `pushNowPlaying` remain uncalled from any
Android screen.

### USB / MTP folder bundle (`src/usb_sync.rs`, `UsbSyncManager.kt`)

A version 1 bundle is a plain directory (`<root>/SoundGiraffe/` on Android)
containing `soundgiraffe-sync.json` (`UsbManifest`: version, device id,
millisecond `revisions`, tracks, `.sgpl` playlists, radio stations and
`files` map), `audio/<safe-filename>` payloads and
`playlists/<safe-id>.sgpl`. Desktop exports/imports with the **↔ USB Bundle**
dialog or `--usb-export DIR` / `--usb-import DIR`; Android has matching
export/import in its Sync screen. Imports merge with last-write-wins millisecond
revisions and bounded copying (256 MiB per audio file, 16 MiB manifest,
4 MiB playlist), reject path traversal and symlinks, and collect per-item errors
instead of aborting the whole import.

### Phone-to-peer sync (Android only)

The Android Sync screen offers phone ↔ phone sync without a desktop:

- **Wi-Fi / LAN peer** (`PeerWifiSync.kt`): TCP `4785` + UDP `4786`
  (`SG_PEER_DISCOVER`), Sync v1 HTTP/1.1 with a 6-character pairing code,
  `.sgpl` v1 playlists, `/sync/state`, `/sync/delta`, `/files/<id>` and
  last-write-wins merges (128 MiB per track, 8 concurrent connections).
- **Bluetooth SPP** (`BluetoothPeerSync.kt` on `BluetoothSync.kt`): RFCOMM
  newline-delimited UTF-8 JSON envelopes `{v,type,device,payload}` v1 with
  `HELLO` / `PLAYLIST` / `TRACK` / `CHUNK` / `DONE` / `ERROR` messages,
  Base64 audio chunks (16 KiB default), OS Bluetooth pairing/bonding for
  auth, 1 MiB line and 512 MiB session caps, and lock-step request/response
  so one socket has no concurrent writers. `BLUETOOTH_CONNECT` and
  `BLUETOOTH_SCAN` are declared in the manifest.
- **USB / OTG bundle** (`UsbSyncManager.kt` with `SgplCodec.kt`): same
  version 1 folder layout as desktop USB bundles.

All three phone-to-peer transports share `.sgpl` v1 playlists and LWW merges
but keep separate state stores and wire formats. The desktop has no peer-mode
listener on `4785`/`4786` and no Bluetooth SPP listener; PC ↔ phone over
Bluetooth PAN simply carries the unchanged Sync v1 HTTP API.

## Android Auto Car App and Media3 browse tree

- `SoundGiraffeCarService : CarAppService` declares the `MEDIA` category in
  `automotive_app_desc.xml` and uses `HostValidator.ALLOW_ALL_HOSTS_VALIDATOR`.
  `CarHomeScreen` uses `ListTemplate` rows for Browse music, Web radio, Now
  playing and Settings; `CarLibraryScreen` lists up to 100 local tracks;
  `CarRadioScreen` lists stations with favorite toggles; `CarNowPlayingScreen`
  has Play/Pause/Prev/Next rows; `CarSettingsScreen` offers 8 EQ presets and a
  skin cycle control. Only `ListTemplate` is used (no `PlaybackTemplate` or
  `GridTemplate`); `CarPlayback.release()` is called on the session's
  `Lifecycle.Event.ON_DESTROY`.
- `PlaybackService : MediaLibraryService` (`Media3 1.4.1`) exposes the browse
  tree `root` → `tracks` (all local tracks), `playlists` (browsable
  `playlist:<id>` nodes with matching tracks) and `radio` (radio stations) via
  `onGetLibraryRoot`, `onGetChildren`, `onGetItem`, `onSearch`,
  `onGetSearchResult`, `onPlayFromMediaId`, `onPlayFromSearch` and
  `onCustomCommand`. It also persists/restores queue state, runs Last.fm
  now-playing/scrobble/pending-flush work and attaches the live
  `AudioVisualizer`; it relies on Media3's default notification provider; no
  custom notification actions are defined in Kotlin. The Car App uses a text
  skin banner only (no skin bitmaps, cover art or lyrics).

## Supported audio formats

Desktop registry `src/formats.rs` (27 extensions; `lofty` reads tags for the
21 tag-readable ones, `rodio`/symphonia decodes the 10 playable ones):

| Playable + tag readable (10) | Tag readable only (11) | Neither (6) |
| --- | --- | --- |
| `mp3`, `ogg`, `oga`, `opus`, `flac`, `m4a`, `mp4`, `aac`, `wav`, `aiff` | `wma`, `mp2`, `wv`, `ape`, `mpc`, `dsf`, `ac3`, `amr`, `caf`, `spx`, `tak` | `mod`, `xm`, `it`, `s3m`, `mid`, `midi` |

Android `SettingsScreen.SUPPORTED_FORMATS` lists `.mp3`, `.flac`, `.ogg`,
`.opus`, `.m4a`, `.aac`, `.wav`, `.wma`; `loadLocalTracks()` does not filter by
extension but relies on `MediaStore.Audio.Media.IS_MUSIC != 0`, and decoding
depends on the device's Media3/ExoPlayer codecs. There is no transcoding in
either client.

## Desktop integration and headless modes

- `--install-desktop` writes seven freedesktop hicolor PNG icons (16–512 px)
  and `applications/soundgiraffe.desktop` under `$XDG_DATA_HOME` or
  `~/.local/share`; Windows and macOS use compiled-in `.ico` / `.icns`
  resources and `packaging/icons/64.png` as the window icon. Android ships
  adaptive launcher icons (`mipmap-*`, `ic_launcher_foreground/background`) and
  status notification icons (`drawable-*/ic_stat_soundgiraffe.png`).
- Config path: `$SG_CONFIG_DIR`, else `%APPDATA%\soundgiraffe` (Windows),
  `~/Library/Application Support/soundgiraffe` (macOS),
  `$XDG_CONFIG_HOME/soundgiraffe` (Linux/BSD), with `~/.soundgiraffe` fallback.
  `$SG_SETTINGS` overrides `settings.txt`. Cache path:
  `$XDG_CACHE_HOME/soundgiraffe`, `%LOCALAPPDATA%\soundgiraffe` or
  `~/.cache/soundgiraffe`.
- Headless CLI flags: `--scan DIR…`, `--dump-library`, `--dump-formats`,
  `--dump-id3 FILE`, `--analyze-loudness FILE`, `--dump-radio`, `--list-skins`,
  `--list-plugins [DIR]`, `--run-plugin NAME [FILE]`,
  `--export-m3u NAME [--out FILE]`, `--export-xspf NAME [--out FILE]`,
  `--export-pls NAME [--out FILE]`, `--export-sgpl NAME [--out FILE]`,
  `--import-playlist FILE`,
  `--usb-export DIR`, `--usb-import DIR`, `--backup FILE [--include-secrets]`,
  `--restore FILE`, `--play FILE`,
  `--sync-serve [--sync-token TOKEN] [--bind ADDR] [--port PORT]`, `--mcp`,
  `--help`. Passing a file or folder without a flag opens the GUI with it
  loaded or scanned; `.m3u`/`.m3u8` and `.sgpl` files open as playlists and
  skin files load as skins.

## Last.fm scrobbling and discovery (desktop + Android)

- `src/lastfm.rs` talks to `https://ws.audioscrobbler.com/2.0/` over the shared
  bounded rustls agent (`crate::web::agent()`, 2 MiB response cap). Signed
  requests add `api_sig` = lowercase MD5 of sorted `key + value` pairs plus the
  shared secret. `LastFmConfig` (api_key, api_secret, session_key, username,
  enabled) lives in `<config>/lastfm.json` with `0600` permissions on Unix.
- Signed methods: `track.updateNowPlaying`, `track.scrobble`,
  `track.love`, `track.unlove` and `auth.getSession` (exchanges an approved
  auth token for a Mobile session key). Unsigned lookups needing only an API
  key: `track.getInfo` and `track.getSimilar`.
- `should_scrobble(position_ms, duration_ms)` applies the Last.fm rule:
  duration ≥ 30 s and (position ≥ half the duration or ≥ 4 minutes).
- GUI (`src/app.rs`): Settings fields for the credentials, now-playing update
  on play start, automatic scrobble once eligible (library tracks only, not
  web radio), a **♥ Love** button in Now Playing, and up to 4 concurrent
  background jobs (`MAX_LASTFM_JOBS`) with secret redaction in status/log text.
- Android (`LastFmClient.kt`, `LastFmScreen.kt`, `PlaybackService.kt`): the same
  signed methods over `HttpURLConnection` (12 s timeout, 512 KiB response cap,
  MD5 signature, secret redaction), config and pending scrobbles in the
  `soundgiraffe` SharedPreferences; `LastFmScreen` exposes manual
  now-playing/scrobble/love/unlove/track-info/similar, credential fields
  (manual session key, no auth-token exchange UI), Queue Scrobble and Flush
  Pending; `PlaybackService` sends now-playing on track change and polls
  every 3 s to scrobble eligible tracks, queueing failures into a capped
  100-entry pending list and flushing it on service start.
- MCP tools: `lastfm_status`, `lastfm_configure`, `lastfm_auth_session`,
  `lastfm_now_playing`, `lastfm_scrobble` (returns eligibility when `timestamp`
  is omitted), `lastfm_love`, `lastfm_unlove`, `lastfm_track_info` and
  `lastfm_similar`.
- **Gaps:** desktop `track.getInfo` / `track.getSimilar` and `auth.getToken`
  are not wired into the GUI (client/MCP layer only), desktop has no offline
  scrobble queue/retry, and Android has no `auth.getSession` token-exchange
  UI flow and stores Last.fm credentials in plain SharedPreferences.

## MCP AI server (desktop only)

- `src/mcp.rs` + `soundgiraffe --mcp` implement a stdio MCP server: one
  JSON-RPC 2.0 message per line on stdin/stdout, all diagnostics on stderr,
  protocol version `2024-11-05`, advertising `tools` (`listChanged: false`)
  and `resources` (`subscribe: false`). Methods: `initialize`, `ping`,
  `tools/list`, `tools/call`, `resources/list`, `resources/read`;
  `notifications/*` receive no response.
- 67 tools cover library search/stats/scan/duplicates/analyze, track metadata,
  ratings, lyrics, auto-tagging and file organize (preview or execute),
  playlist create/list/delete/add/remove/import/export (including `.sgpl`),
  advanced rule-based playlists, playback control, queue, mixer/EQ/presets/
  analyser, radio search/stations/probe, podcasts, skins, plugins, session
  state, sync status, EBU R128/ReplayGain loudness analysis
  (`loudness_analyze`) and the Last.fm tools above.
- 6 resources (`soundgiraffe://library`, `playlists`, `radio`, `mixer`,
  `now-playing`, `skins`) and 3 templates (`settings`, `plugins`, `session`).
- State lives in the normal config directory, so changes are visible in the GUI
  on restart. **Gaps:** stdio transport only (no HTTP/SSE or auth), no tools
  for multitrack, recorder, offline edits, bookmarks or party mode, and no
  Android support.

## `.sgpl` v1 playlists with metadata

- `src/sgpl.rs` defines the native UTF-8 JSON playlist format
  (`format: "sgpl"`, `version: 1`; `"SoundGiraffe Playlist"` is also accepted
  on read). Only version 1 is supported; unknown versions are rejected.
  `SgplPlaylist::save` writes atomically via `.sgpl.tmp` + rename under
  `<config>/playlists/`.
- Top-level metadata: `id`, `name`, `description`, `created_ms`, `modified_ms`,
  `tags`, `includes`, arbitrary `metadata` key/values, `mixing` and `rules`.
  - `MixingDirectives`: `crossfade_secs`, `normalization`, `eq_preset`,
    `eq_bands` (10), `master_gain_db`, `playback_rate`, `shuffle_seed`,
    `repeat_mode`, `gapless`.
  - `RuleSet`: nested `and` / `or` / `not` / condition `Rule` tree over track
    fields, weighted `RuleBoost`s, `similar_to_track_id` + `similarity_weight`,
    `dedupe_by_artist` / `dedupe_by_album`, deterministic `shuffle` + seed,
    `limit`, `sort_by` and `sort_ascending`. `evaluate` runs filter → scoring →
    sort → dedupe → shuffle → limit. `RuleSet::from_auto_playlist` translates
    legacy library autoplaylists.
  - `SgplEntry` carries track metadata plus `start_ms` / `end_ms`, `gain_db`,
    `eq_preset`, `crossfade_override_secs`, `lyrics_override`,
    `cover_override`, `notes`, `mood`, `tags` and `custom` key/values.
- Entry points: `--export-sgpl NAME [--out FILE]`, `--import-playlist FILE`
  (M3U/M3U8/XSPF/PLS/`.sgpl`), opening a `.sgpl` file in the GUI, MCP
  `playlist_export_sgpl` / `playlist_import`, Android LibraryScreen playlist
  import/export (via `SgplCodec`), and `.sgpl` files inside sync v1 and USB
  bundles. `SgplPlaylist` also provides lossy `export_m3u` /
  `export_xspf` / `export_pls` and `import_m3u` / `import_xspf` / `import_pls`
  conversions.
- Android `SgplCodec.kt` reads/writes version 1 playlists with a reduced
  schema: 5 `SgplMixing` fields, flat `match` + `rules` (field/op/value) with
  `limit`/`shuffle`, and a subset of entry overrides. Sync/USB/peer code
  normalizes `format` to `"sgpl"` on the wire.
- **Gaps:** `includes` are stored but not resolved by `load` or `evaluate`
  (the caller must compose them); mixing directives and per-entry overrides
  are metadata and are not applied by desktop playback; M3U/XSPF/PLS exports
  discard rules, mixing and overrides; Android does not round-trip the full
  nested rule AST or all entry fields.

## DAW workflows: multitrack, waveform, FX, offline edits and recorder

- **Multitrack (`src/multitrack.rs`, `src/app.rs` `View::Multitrack`):**
  sessions are JSON (`format: "soundgiraffe-multitrack"`, version 1,
  `<config>/sessions/<name>.sgsession`, 4 MiB cap, atomic write) with
  `sample_rate`, `tempo_bpm`, `time_signature`, loop range, `TrackLane`s
  (mute/solo, gain, pan, color, clips) and `master_fx: FxConfig`. Each
  `TrackClip` has `path`, `offset_ms`, `start_ms`, `end_ms` and `gain_db`;
  mute wins over solo in `active_tracks()`. `render_mixdown` decodes active
  clips, trims and linearly resamples them, sums a stereo timeline with clip/
  track gain and constant-power pan, runs the master `FxChain`, soft-limits,
  and writes 24-bit PCM by default to `.wav`, `.au`, `.ogg`, `.mp3`, `.aac`
  or `.flac` (caps: 10 min, 64 MiB mix buffer). Mixdowns land in
  `<config>/mixdowns/` and are scanned into the library.
- **Waveform and post-FX (`src/waveform.rs`, `src/fx.rs`, `src/audio.rs`):**
  desktop waveform view paints real `(min, max)` peak envelopes from
  `analyze_file` (128 MiB / 16M sample caps) with zoom, ruler, click-to-seek
  and A–B loop. `FxChain` adds feed-forward compressor, stereo ping-pong
  delay, Schroeder reverb, gain, pan, brickwall limiter and peak/RMS meters,
  persisted in `fx.json`, applied live in `AudioEngine::play_inner` and driven
  from `View::Mixer/FX`. `UndoManager<Library>`
  (`src/undo.rs`) keeps 100 labelled library snapshots (ratings, playlists,
  organize, tag edits) with `Ctrl+Z` / `Ctrl+Y`.
- **Offline PCM edits (`src/audio_edit.rs`, `src/app.rs` "✎ Edit Audio"):**
  `decode_samples` (64 MiB / 32M sample caps) plus `EditOp::{FadeIn,
  FadeOut, Normalize, Reverse, Trim, Gain, Silence}` via `apply_edit` /
  `apply_chain` and `render_to_file`. `Trim` keeps the selected frames in
  place and silences everything outside them (it does not shorten the file).
  The GUI dialog writes `<config>/edited/` and rescans the folder into the
  library, bounded to 64 MiB.
- **Recorder (`src/recorder.rs`, `src/app.rs` `Dialog::Record`):**
  `RecordFormat::{Wav, Au, Ogg, Mp3, Aac, Flac}` and
  `PcmBitDepth::{Sixteen, TwentyFour}`. WAV PCM 16/24-bit, WAV IMA ADPCM and
  G.711 µ-law/A-law, and AU 16/24-bit are pure Rust; FLAC uses `flacenc`;
  Ogg Vorbis, MP3 and ADTS AAC invoke `ffmpeg` with piped s16le PCM
  (120 s timeout). `record_default_input` uses rodio's default input,
  defaulting to 600 s / 44.1 kHz / 2 ch with a 512 MiB cap. The GUI capture
  dialog selects format (WAV/AU/OGG/MP3/AAC/FLAC), PCM bit depth (16/24-bit,
  WAV/AU), sample rate (22.05/44.1/48/96 kHz) and channels (mono/stereo),
  writes via `write_audio_with_depth`, saves to `<config>/recordings/` and
  adds the file to the library; FLAC output is 16-bit and compressed formats
  receive 16-bit PCM.
- **Gaps:** mixdown is offline only (no real-time multitrack playback,
  automation or MIDI); no VST/LV2 hosting (`src/compat.rs` only offers a
  simplified LADSPA-style shim and metadata probes for other plugin
  ecosystems); recording uses the default input with no device choice,
  pause/stop/cancel or stream recording; Ogg/MP3/AAC encoding requires an
  external `ffmpeg` and FLAC is 16-bit; undo/redo covers library snapshots
  only, not audio edits or sessions; Android has a `WaveformScreen` backed by
  `WaveformAnalyzer` (decoded local peaks with synthetic fallback, opened from
  Now Playing) and Mixer console screens with UI-only strips/meters (EQ/bass
  reach PlaybackService, live spectrum comes from `AudioVisualizer`) plus a
  microphone-only AAC `.m4a` recorder via `RecordingManager`, but no multitrack,
  offline edit, MIDI or undo implementation and no Android FX chain.

## Party / auto-DJ, bookmarks and jump-to-time (desktop only)

- **Party / auto-DJ (`src/party.rs`, party.json):** on queue exhaustion,
  `PartyState::next_track` scores eligible library tracks on rating,
  play-count balance, recency, recent artist repetition and genre variety
  with a deterministic mood offset from `now_ms` and a history hash, breaking
  exact ties on the lexicographically smallest id. `PartyConfig` persists
  `enabled`, `min_rating`, `max_repeat_artist_gap`, `genre_variety`,
  `prefer_less_played`, `avoid_recent_ms` and `history_limit` (default 50;
  hard cap 4096). `record_play` runs when a track starts; the history itself
  is in-memory only. Settings and a toolbar toggle control it.
- **Bookmarks and Jump to Time (`src/bookmarks.rs`, bookmarks.json):**
  named per-track positions (`id`, `track_id`, `label`, `position_ms`,
  `created_ms`), capped at `MAX_BOOKMARKS = 500` with oldest-first eviction
  and atomic `.json.tmp` + rename writes. `parse_time` accepts `SS`,
  `MM:SS[.mmm]` and `HH:MM:SS[.mmm]`; `parse_seek` adds relative offsets such
  as `+30s`, `-15s`, `-1:30`, `+1.5s`, `-250ms`, `+2m` and `+1h`. The `J`
  dialog adds, jumps to and deletes bookmarks for the current track; `Alt+G`
  opens Jump to Time with absolute or relative input.
- **Gaps:** no Android support, no sync/USB transfer of bookmarks or party
  history, and party history is lost on restart.

## Not yet implemented

- **Desktop and Android**: DLNA/UPnP media serving or rendering; decoder-level
  gapless playback; applying ReplayGain / EBU R128 loudness gain during
  playback (analysis exists via `--analyze-loudness` and MCP
  `loudness_analyze`); output-device selection; transcoding; direct editing of
  `APIC`/`USLT` frames (`src/tagwrite.rs` preserves existing cover art and
  lyrics but does not modify them).
- **Desktop**: playback of the 15 registered "novel" formats (`wv`, `ape`,
  `mpc`, `dsf`, `ac3`, `amr`, `caf`, `spx`, `tak`, `mod`, `xm`, `it`, `s3m`,
  `mid`, `midi` — nine tag-readable only, six neither playable nor
  tag-readable) plus `wma` and `mp2` (tag-readable only); XSPF/PLS/SGPL import
  and SGPL export in GUI dialogs (CLI/MCP cover them; launching with an
  `.m3u`/`.m3u8`/`.sgpl` file imports it); HLS variant selection; Radio
  Browser server discovery/failover; cover/lyrics cache TTL and invalidation;
  automatic podcast feed refresh, episode download/caching and listened-state
  tracking; collision-safe file organization with sidecar moves and rollback;
  plugin unload/shutdown and event hooks; Last.fm similar/track lookups and
  `auth.getToken` in the GUI, plus offline scrobble queuing/retry; MCP over
  HTTP/SSE or with authentication, and MCP tools for multitrack, recorder,
  offline edits, bookmarks and party mode; resolving `.sgpl` `includes` and
  applying `.sgpl` mixing directives / per-entry overrides during playback;
  real-time multitrack playback; a desktop Bluetooth SPP peer listener; sync
  over TLS, playback/queue control endpoints, skin bitmap transfer,
  keep-alive/chunked bodies and rate limiting beyond the connection cap. The
  built-in `AutoTagFromFilename` and declarative `rename-pattern` plugins still
  only report/preview changes; file tag writing is done by the Edit Tags
  dialog and ♻ Auto-Tag.
- **Android**: tag reading/writing (MediaStore columns only, no `albumArtist`,
  track/disc, size or comment), filesystem scan/walker, `.wsz`/`.zip` bitmap
  skin loading (`.sgskin`/`.json` palette import and synced list work;
  Android Auto has no skin bitmaps), lyrics.ovh/embedded/`USLT`/`.lrc`
  sidecar lyrics (LRCLIB synced LRC with active-line highlight, auto-scroll
  and click-to-seek works; no lyrics.ovh fallback or automatic fetch),
  autoplaylist rule editor, queue screen and reorder/remove (queue persistence
  works), preamp, stereo balance, crossfade, gapless playback, ReplayGain/EBU
  R128 loudness, FX chain (compressor/limiter/delay/reverb), live loudness
  normalization, real mixer meters, global hotkeys, file organize, plugin
  host, desktop integration, full `.sgpl` rule AST and mixing directives,
  `auth.getSession`/`auth.getToken` UI flow for Last.fm, MCP AI server,
  multitrack `.sgsession` / mixdown, offline audio edits, party/auto-DJ,
  bookmarks/jump-to-time, undo/redo, ICY metadata/`StreamTitle`, sleep timer,
  podcast auto-refresh/download/listened state, Android Auto playlist browser /
  cover art / lyrics / sync controls / bitmap skins, and calling the
  implemented `pushPlayCount`, `deletePlaylist` and `pushNowPlaying` sync
  methods. Further Android limits: `DuplicateFinder` uses `path.length` as a
  size substitute and only removes duplicates from playlists; `exportPls` is
  not exposed in the export dialog; `WaveformScreen` decodes local files with
  `WaveformAnalyzer` (64 MiB input / 32M samples / 15 s decode caps, synthetic
  fallback for streams or errors) but has no multi-lane or clip-editing
  timeline; recording is microphone-only AAC `.m4a` (10 min cap, no
  pause/cancel UI); Android backup omits audio, caches, podcast feeds, queue and
  pending scrobbles; `MixerConsoleScreen` strips/normalize/crossfade are
  persisted UI state only. Android unit tests (`android/app/src/test/java/com/soundgiraffe/
  app/`, **96 `@Test` methods in 12 classes** including `LrcParserTest`; the
  unit-test XML results show 96 tests, 0 failures) and a debug APK
  (`./gradlew assembleDebug`) are built, but CI currently covers the Rust
  desktop matrix only.

## Extras beyond a classic music manager

- **Podcasts and streams**: HTTP/HTTPS stream playback with `.m3u8`/`.pls` URL
  resolution, static ICY header probing and continuous `StreamTitle` decoding
  into live Now Playing; desktop RSS 2.0 feed subscriptions in
  `<config_dir>/podcasts.json` with manual refresh and episode playback as
  Web Radio `Podcast` stations, plus Android `PodcastScreen`/`PodcastClient`
  feed management and episode playback (4 MiB feed cap, 100 feeds/episodes;
  no local episode caching, download or listened state).
- **Radio Browser**: live directory search by station name, genre/tag and
  (desktop) country, with favorites and one-click saving into the local radio
  library.
- **Plugin ABI**: a versioned C ABI (`ABI_VERSION = 1`) for native plugins
  alongside built-in Rust plugins and declarative `.sgplugin` manifests, with
  `include/soundgiraffe_plugin.h` and the `crates/sg-plugin-api` Rust crate.
- **Android sync**: a bearer-token local Sync v1 HTTP server with UDP 4784
  discovery, `.sgpl` playlists, file transfer with `Range` resume and LWW
  delta merges, plus USB/MTP folder bundles and Android-only phone-to-peer
  Wi-Fi / Bluetooth SPP / USB transports.
- **Android Auto**: a Car App library service and a Media3 browse tree for
  in-car browsing and playback.
- **Last.fm, loudness analysis and MCP**: desktop and Android scrobbling,
  love/unlove, now-playing and similar-track lookups over the Last.fm API
  (Android adds a capped pending-scrobble queue and automatic flush); EBU
  R128/ReplayGain analysis (`--analyze-loudness`, MCP `loudness_analyze`); and
  a stdio MCP server exposing 67 tools and 9 resources to AI assistants.
- **Native playlists and DAW workflows**: `.sgpl` v1 playlists with mixing and
  rule metadata; `.sgsession` multitrack arrangements with offline stereo
  mixdown, waveform timeline, post-FX chain, offline PCM edits and 6-format
  recording.
- **Party mode and bookmarks**: deterministic rating/play-count-balanced
  auto-DJ, named track bookmarks and absolute/relative jump-to-time.
