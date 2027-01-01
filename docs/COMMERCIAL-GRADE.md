# Commercial-grade quality audit — SoundGiraffe

Read-only audit of the desktop (Rust/egui) and Android (Kotlin/Compose) code in
`/home/markus/SoundGiraffe`. This refresh updated only `docs/FEATURE-MATRIX.md`,
`docs/COMPLIANCE.md` and `docs/COMMERCIAL-GRADE.md`; no source, test, CI,
manifest or other documentation file was modified by this refresh.

- **Snapshot:** 2027-01-02 08:30 CET (`Europe/Stockholm`), working tree at the
  single `Initial commit` (267 tracked files at refresh). Counts are
  point-in-time; re-run the verification commands at the end to confirm exact
  lines on a later tree.
- **Method:** direct reading of `src/*.rs`, `android/app/src/main/**`,
  `android/app/build.gradle.kts`, `android/app/src/main/AndroidManifest.xml`,
  `Cargo.toml`, `LICENSE`, `.github/workflows/build.yml`, `tools/check-*.{py,sh}`
  and the `tests/` and `android/app/src/test/` trees. Static and analytical only:
  the 11 static checkers and `cargo fmt --check` were run in this refresh;
  `cargo test`, `cargo clippy` and `./gradlew test` were **not** executed; no
  runtime benchmark or hardware measurement is claimed.

## Executive scorecard

| Area | Assessment | Strongest evidence | Main remaining gap |
| --- | --- | --- | --- |
| Bounded input sizes / timeouts | Good | `src/web.rs:16-18,47`, `src/sync.rs:27-31,338-339,370-379`, `src/library.rs:646-675`, `src/id3.rs:341-350`, `src/audio.rs` ICY caps, `src/replaygain.rs` sample cap, `SyncClient.kt:125-126` | Unbounded HTTP header lines `src/sync.rs:165-181`; unbounded Android `readText()` `SyncClient.kt`, `LibraryRepository.kt` radio search |
| Error handling / panic discipline | Mixed | Panic-free parsers `src/id3.rs`, `src/podcasts.rs`, `src/web.rs`; `unwrap_or_else` poison recovery `src/sync.rs:141-144` | 78 `.unwrap()` in `src/app.rs`, 66 in `src/mcp.rs`, 15 in `src/sync.rs`; 2 `expect()` in `src/audio.rs:132-133` |
| Thread safety | Good | `Arc<Mutex<...>>` shared state, atomics `src/dsp.rs:226-292`, `src/fx.rs:233-236`, connection cap `src/sync.rs:96-106`, background web fetches `src/app.rs:428-459` | Poisonable inner mutexes; fixed temp file races GUI/sync saves `src/library.rs:502-510`; `Mutex<FftState>` locked per audio sample `src/dsp.rs:288` |
| Persistence / atomicity / recovery | Partial | `Library::save` write-tmp+rename `src/library.rs:502-510`; compact JSON; session load/save wired `src/app.rs` (`init`, `save_session`, `on_exit`); Android prefs flush `MainActivity.kt:62-65`; queue state persisted `PlaybackService.kt` | Only `library.json` (+ backup restore) is atomic; settings/session/radio/podcasts/fx/party direct-write; JSON load failures silently discard data; upload leaves partial files `src/sync.rs` |
| Memory / performance | Good (with hot spots) | Cover cache capped at 128 + 1024 px + negative cache `src/app.rs:603-640`; Android artwork cache 8 entries/8 MiB, lyrics cache 32 entries/512 KiB; 64-pt FFT `src/dsp.rs:17,161-222`; ID3 256 KiB probe `src/id3.rs:341-350`; compact JSON | No row virtualization `src/app.rs`; per-frame `rows` clones + 3 grouping passes; `Track::matches` lowercases 4 fields/track `src/library.rs:67-75`; `GET /library` Value DOM `src/sync.rs:469-485`; ID3 fallback can read whole file |
| Cross-platform | Good | `src/paths.rs`, `src/desktop.rs`, `build.rs`, `Cargo.toml:28-29`, `.github/workflows/build.yml:28-140`, `tools/check-cross-platform.sh` | No green CI run on current HEAD; Windows/macOS compile-only, no runtime tests; IPv6 `"::"` bind unbracketed `src/sync.rs:81-82`; `~/.soundgiraffe` vs XDG doc mismatch `src/paths.rs:4,44-45` |
| Audio correctness | Mixed | 10-band biquad EQ, normalization, balance, crossfade, atomics `src/dsp.rs`; live `FxChain` with soft-knee limiter, meters and EBU R128/ReplayGain analysis (`src/fx.rs`, `src/audio.rs`, `src/replaygain.rs`) | `MixerSource` hard-clamps ±1 before `FxChain` and `FxConfig::default()` leaves the limiter off; EQ bands above Nyquist unclamped `src/dsp.rs:14,392`; wall-clock crossfade; `set_mixer`/`set_fx` restart source; loudness analysis not applied to playback |
| Tests / CI | Good (with gaps) | 322 Rust tests in `tests/` (58 files), 0 in `src/`, 83 Kotlin `@Test` (11 classes); 11 static checkers pass; `tools/check-ci.py`, `tools/check-cross-platform.sh`; 4 CI jobs pinned to Rust 1.97.1 | Clippy warnings non-fatal `.github/workflows/build.yml:83-86`; no Android job; no green CI on current HEAD (`gh run list` only shows failed `53148333815`) |
| Security | Mixed | Constant-time token compare `src/sync.rs:153-163`; loopback default `src/settings.rs:54,209-217`, `src/main.rs:417-421`; rustls+ring `src/web.rs:23-35`; safe upload segment `src/sync.rs:219-225,959-974` | Plain HTTP LAN sync + `usesCleartextTraffic="true"` `AndroidManifest.xml:25`; weak token entropy `src/settings.rs:237-248`; `HostValidator.ALLOW_ALL_HOSTS_VALIDATOR` `SoundGiraffeCarService.kt:42`; native plugins unsandboxed |
| Licensing | Partial | Dual MIT OR Apache-2.0 `Cargo.toml:7`, full texts `LICENSE:1-232`, `README.md:143` | No `NOTICE`/third-party attribution manifest or per-file SPDX headers; APK build strips `META-INF/AL2.0,LGPL2.1` `android/app/build.gradle.kts:41-45` |

---

## 1. Bounded input sizes and timeouts

**Strengths**

- Desktop HTTP uses one shared `ureq::Agent` with a 12-second global timeout and
  hard response caps: 2 MiB JSON and 8 MiB images, enforced with
  `.take(limit + 1)` and a length check (`src/web.rs:16-18,23-35,38-54,190`).
  TLS is explicitly rustls with webpki roots (`Cargo.toml:28-29`).
- Every bounded web caller picks an explicit cap: Radio Browser 4 MiB and
  `limit.clamp(1, 100)` (`src/radio.rs:121-141`), podcast RSS 4 MiB
  (`src/podcasts.rs:12,36-39`), playlist resolution 256 KiB
  (`src/audio.rs:340-359`, `src/radio.rs:196-214`).
- Sync server limits: 1 MiB normal request body, 128 MiB upload, 8 concurrent
  connections, 10 s read/write socket timeouts, 30 s streaming timeout, 64 KiB
  stream chunks (`src/sync.rs:27-31,96-106,338-339,370-379`). File uploads reject
  chunked encoding and cap `Content-Length` with HTTP 413 (`src/sync.rs:365-376`).
- Upload/download path segments are validated against an allowlist (`safe_segment`,
  1..=128 ASCII alphanumeric/`-`/`_`) and the extension is alphanumeric ≤8 chars,
  preventing path traversal into `<config_dir>/synced` (`src/sync.rs:219-225,
  951-974`); downloads only serve paths from the library (`src/sync.rs:852-865`).
- Library scanning is bounded to depth 12 and 100,000 files, skips symlinks, and
  sorts directory entries (`src/library.rs:646-675`). Embedded cover extraction is
  capped at 8 MiB (`src/library.rs:187,236-241`). Settings validation clamps
  volume, EQ bands ±12 dB, preamp ±12 dB, balance ±1, crossfade ≤12 s and
  `sync_port > 0` (`src/settings.rs:92-150`).
- ID3 parsing checks every size and offset with `checked_add` and bounds checks
  (`src/id3.rs:34-45,132-205,312-339`); `read_file` probes at most
  `HEADER_PROBE_BYTES = 256 * 1024` leading bytes plus a 128-byte ID3v1 tail
  (`src/id3.rs:341-386`).
- ICY metadata handling clamps `icy-metaint` to 1..=65,536 and each inline
  metadata block to 65,536 bytes (`src/audio.rs`); loudness analysis decodes at
  most `MAX_ANALYSIS_SAMPLES = 32_000_000` samples (`src/replaygain.rs:22`).
- Android sync client sets 8 s connect / 15 s read timeouts and truncates error
  bodies to 200 characters (`SyncClient.kt`); Radio Browser search sets
  10 s / 15 s and `limit=40` (`LibraryRepository.kt`). Android artwork loading
  caps files at 8 MiB, LRCLIB lyrics responses at 512 KiB and playlist files at
  4 MiB (`LibraryRepository.kt`, `LibraryScreen.kt`). Android podcast feeds are
  capped at 4 MiB with 100-feed/episode limits (`PodcastClient.kt`), Last.fm
  responses at 512 KiB with a 12 s timeout, and pending scrobbles at 100
  entries (`LastFmClient.kt`).

**Gaps and recommendations**

1. **Unbounded HTTP header parsing (`src/sync.rs:165-181`):** `parse_headers`
   calls `read_line()` into fresh `String`s with no cap on line length or header
   count. The 10 s socket timeout limits duration but not bytes allocated within
   that window. *Fix:* use `BufRead::read_line` on a `.take(MAX_HEADER_BYTES)`
   reader (e.g. 8 KiB total) or read with `read_until` into a reusable capped
   buffer, and cap header count (e.g. 32).
2. **Unbounded Android response reads (`SyncClient.kt`,
   `LibraryRepository.kt::radioBrowserSearch`):** several `readText()` calls
   (sync state/library, radio search) have no byte cap, so a misconfigured or
   hostile endpoint can OOM the app despite the read timeout. (Lyrics and
   playlist reads now use bounded streams.) *Fix:* stream into a bounded buffer
   (e.g. 16 MiB for `/library`, 4 MiB for Radio Browser) before constructing
   `JSONObject`/`JSONArray`.
3. **ID3 oversized-tag fallback is not capped (`src/id3.rs:357-373`):** when a
   syncsafe size exceeds the 256 KiB probe, `head.resize((10 + size).min(meta.len()),
   0)` can allocate and read the entire file (up to ~256 MiB from syncsafe). The
   documented O(1) bound holds for normal files only. *Fix:* set an explicit
   `MAX_ID3_TAG_BYTES` (e.g. 8 MiB) before resizing, and treat `meta.len() as usize`
   with `try_into()` on 32-bit targets.
4. **`MAX_UPLOAD_BYTES` (128 MiB) is trusted via `Content-Length` and streamed to
   disk before content inspection (`src/sync.rs:365-376,951-1009`):** fine for a
   LAN, but no per-client rate limit or total synced-directory quota exists.
   *Fix:* add a quota on `<config_dir>/synced` and reject non-audio extensions.

## 2. Error handling and panic discipline

**Strengths**

- The self-contained parsers return `Result` with descriptive errors and no
  `unwrap()`/`expect()`/`panic!`: `src/id3.rs`, `src/podcasts.rs` (unterminated
  CDATA/comment/tag → `Err`, `src/podcasts.rs:74-95`), `src/web.rs`,
  `src/session.rs`, `src/settings.rs`, `src/undo.rs`, `src/dsp.rs`, `src/fx.rs`,
  `src/waveform.rs`, `src/recorder.rs`. Non-finite audio samples are explicitly
  zeroed in `src/fx.rs:580-582` and skipped in `src/waveform.rs`.
- Sync server outer state recovers from a poisoned mutex with
  `unwrap_or_else(|e| e.into_inner())` (`src/sync.rs:141-144`), and transport
  failures return early rather than unwinding (`src/sync.rs:337-355`).
- Playback failures are surfaced as `Err(String)`, stored in `AudioEngine::error`
  and logged in the GUI instead of crashing (`src/audio.rs:90-103,137-145`,
  `src/app.rs:342-346,365-369`).
- `NativePlugin::run` clamps the plugin return length to the 64 KiB caller-owned
  buffer and converts negative returns to `Err` (`src/plugins.rs:18,184-191`).

**Gaps and recommendations**

1. **Mutex `.unwrap()` in hot and server paths:** `src/app.rs` has 78,
   `src/mcp.rs` 66, and `src/sync.rs` 15 `.unwrap()` calls. A single panic while
   holding any `Arc<Mutex<Library>>` poisons it for every subsequent GUI/sync
   request. *Fix:* centralise lock access in a helper like `with_state` that
   uses `unwrap_or_else(|e| e.into_inner())` (with a logged warning), or
   `try_lock` plus a 400/503 response in the sync server; apply the same helper
   to `st.library`, `st.radio` and `st.now_playing`.
2. **Two `expect()` calls in `AudioEngine::play_inner` (`src/audio.rs:132-133`):**
   guarded by `self.sink.is_some() && self.player.is_some()`, so unreachable
   today, but a future state change turns them into a panic on the playback
   path. *Fix:* use `if let (Some(old_sink), Some(old_player)) =
   (self.sink.replace(sink), self.player.replace(player))` and fall back to the
   non-crossfade branch.
3. **Persistence errors ignored:** `let _ = self.settings.save(...)`,
   `let _ = lib.save(...)`, `let _ = radio.save(...)` throughout
   `src/app.rs:371-377,2971-2977`, `src/sync.rs:500,519,553,575,616`, and
   `src/main.rs:397,409`. A full disk or permission error can silently lose user
   ratings/playlists while the UI reports success. *Fix:* surface save errors in
   `self.status`/`self.log` and return HTTP 500 on failed sync mutations.
4. **Android JSON parsing without `try/catch`:** `JSONArray(text)` on corrupted
   preferences (`LibraryRepository.kt` `playlists()`/`radioStations()`) or
   network data (`LibraryRepository.kt::radioBrowserSearch`,
   `SyncClient.kt`) still throws an uncaught `JSONException`; lyrics and
   custom-skin reads now use `try/catch`. *Fix:* wrap all preference and
   response JSON decoding in `runCatching` with defaults or a user-visible
   error.

## 3. Thread safety and concurrency

**Strengths**

- Shared state is `Arc<Mutex<Library>>`, `Arc<Mutex<RadioLibrary>>` and
  `Arc<Mutex<NowPlaying>>` (`src/app.rs:96-98`, `src/sync.rs:47-56`,
  `src/mcp.rs:26-37`); GUI lock scopes around `visible_tracks` and `track_table`
  are short (`src/app.rs:641-673,1029-1046`).
- Audio visualisation is lock-free on the UI read side: `Analyser` exposes
  `Arc<[AtomicU32; 24]>`, `Arc<[AtomicU32; 128]>` and `Arc<AtomicU32>` for
  spectrum, scope and peak (`src/dsp.rs:226-292`), and `FxMeters` uses four
  `AtomicU32` with `fetch_max` on bit-cast floats (`src/fx.rs:232-268,586-593`).
- `SyncServer` uses a nonblocking listener, `AtomicBool` stop flag, `AtomicUsize`
  active-connection counter and `JoinHandle` join on `stop()`/`Drop`
  (`src/sync.rs:73-139`). Web lookups run on detached worker threads feeding an
  `mpsc` channel drained on the UI thread (`src/app.rs:428-493`).
- Android keeps blocking sync/network work on `Dispatchers.IO`
  (`SyncScreen.kt`, `LastFmScreen.kt`, `PodcastScreen.kt`) and releases Media3
  effects/session/player while cancelling persistence/scrobble/flush coroutine
  jobs in `onDestroy` (`PlaybackService.kt`).

**Gaps and recommendations**

1. **Per-sample mutex in the audio thread (`src/dsp.rs:232,277-291`):**
   `Analyser::push` takes `Arc<Mutex<FftState>>` on *every* `f32` sample, about
   88,200 lock/unlock cycles/s at 44.1 kHz stereo. FFT work itself is cheap, but
   the lock is a real-time-thread hazard and can contend with UI reads.
   *Fix:* decimate `push` (e.g. every 8th–16th sample), or move the FFT to a
   lock-free ring forming whole 64-sample blocks consumed by a separate
   visualisation thread; avoid `Mutex` in the per-sample path.
2. **Fixed save temp name races GUI and sync threads:** `Library::save` always
   writes `library.json.tmp` then renames (`src/library.rs:502-510`), while
   both the GUI (`src/app.rs`) and sync worker threads (`src/sync.rs`) can call
   it concurrently with the same library mutex held by *different* processes or
   before taking the lock in one path. *Fix:* use a unique temp path
   (`library.json.<pid>.<counter>.tmp`) and keep a single writer or debounced
   save queue.
3. **Sync server blocking I/O on small thread pool:** capped at 8 threads
   (`src/sync.rs:29,96-106`) with 10 s timeouts, so 8 slow clients occupy all
   workers. Acceptable for a LAN pairing server; for commercial exposure move to
   an async runtime or raise the cap with a read-header timeout.

## 4. Persistence, atomicity, and recovery

**Strengths**

- `Library::save` serialises compact JSON, creates parent directories, writes a
  `.tmp` file and atomically renames on the same filesystem
  (`src/library.rs:502-510`); `session::save` uses compact JSON
  (`src/session.rs:56-63`), and bookmarks/`.sgpl`/backup files also save through
  a temp file plus rename.
- Session state (queue, position, view, sort, selection, radio filters, EQ/VIS
  flags) is genuinely wired: loaded in `SoundGiraffeApp::init`, saved on state
  change and queue changes, and on exit via `save_session()`/`on_exit()`.
  Settings, library and radio are saved on exit. Android `PlaybackService`
  additionally persists `playback_queue_state` in SharedPreferences and
  restores/prepares the queue on service start.
- Settings load tolerates unknown keys and malformed values by falling back to
  defaults (`src/settings.rs:70-163`); library, radio, session and podcast feeds
  degrade gracefully on missing or corrupt files (`src/library.rs:330-335`,
  `src/radio.rs:49-54`, `src/session.rs:49-54`, `src/podcasts.rs:302-308`).
- Android flushes `SharedPreferences` on `onPause` (`MainActivity.kt:62-65`),
  stores ratings/play counts/playlists/radio/sync config in private prefs
  (`LibraryRepository.kt:82-189`), and loads local tracks from MediaStore rather
  than duplicating file metadata (`LibraryRepository.kt:19-69`).

**Gaps and recommendations**

1. **Only `library.json` (plus backups/bookmarks/`.sgpl`) has atomic replace:**
   `Settings::save` (`src/settings.rs`), `session::save` (`src/session.rs`),
   `RadioLibrary::save` (`src/radio.rs`), `podcasts::save_feeds`
   (`src/podcasts.rs`) and `fx.json`/`party.json` (`src/app.rs`) use plain
   `std::fs::write`, so a crash mid-write truncates the config file. *Fix:*
   factor one shared `atomic_write(path, bytes)` helper (unique `.tmp` + `sync_all`
   + rename) and use it for all persisted files.
2. **Corruption recovery silent and destructive:** `Library::load`,
   `RadioLibrary::load`, `SessionState::load` and `Settings::load` return
   defaults on parse failure without retaining the bad file or notifying the
   user; a one-time truncation can look like an empty library. *Fix:* on parse
   error, rename the bad file to `<name>.corrupt.<timestamp>`, log/notify, and
   fall back to defaults or a last-known-good backup.
3. **File upload is non-atomic (`src/sync.rs:951-1009`):** `File::create` truncates
   the destination immediately; an incomplete upload or write error leaves a
   truncated file on disk and may clobber an existing track. *Fix:* stream into
   `<id>.<ext>.part`, fsync, rename on success, and remove `.part` on every error
   path; verify bytes written equal `content_length` (already checked at
   `src/sync.rs:1001-1004`).
4. **Sync mutation save errors ignored** (see §2.3) and Android `apply()` is
   asynchronous; `flush()` only runs on `onPause`, so a process kill can lose the
   last preference write, including Last.fm credentials and queued scrobbles
   (`LibraryRepository.kt`, `LastFmClient.kt::LastFmStore`,
   `MainActivity.kt:62-65`).

## 5. Memory footprint and performance

**Strengths**

- **Cover cache bound:** `SoundGiraffeApp::covers` is capped at 128 textures,
  calls `ctx.forget_image` on eviction, rejects images > 1024×1024, and
  `missing_covers` negative-caches failed paths (`src/app.rs:158,603-640`).
  This removes the previously unbounded GPU texture growth.
- **FFT cost:** `FFT_SIZE = 64` with precomputed Hann window, twiddles and bit
  reversal (`src/dsp.rs:14-19,97-148`), iterative radix-2 (192 butterflies per
  64 samples ≈ 3 butterflies/sample), stack-allocated buffers and zero heap
  allocations in `update_bars` (`src/dsp.rs:161-222`). The 24 spectrum bars and
  128 scope samples are stored in fixed atomics (`src/dsp.rs:15-17,226-245`).
- **ID3 probe bound:** 256 KiB leading window + 128-byte tail
  (`src/id3.rs:341-350,375-384`), with checked frame sizes (`src/id3.rs:144,192-196`).
- **Compact JSON:** `Library::save` uses `serde_json::to_string` (`src/library.rs:341`,
  not pretty-printed) and `session::save` likewise (`src/session.rs:60`).
  `visible_tracks` returns `Vec<&Track>` instead of cloning every `Track` per
  frame (`src/app.rs:641`), `sorted_tracks` uses `sort_by_cached_key`
  (`src/library.rs:469-487`), playlist membership is computed once per frame
  (`src/app.rs:642-649`), and sidebar grouping runs once per frame
  (`src/app.rs:697-713`).
- Bounded DSP structures: 10 fixed `Biquad`s, optional `NormFollower`, fixed
  `fade_pos`, no per-sample heap allocation (`src/dsp.rs:332-458`); bounded
  `UndoManager` with eviction at `DEFAULT_LIMIT = 100` (`src/undo.rs:11,47-58`);
  waveform analysis capped at 128 MiB / 16,000,000 samples (`src/waveform.rs:14-15`);
  WAV encoding capped at 512 MiB (`src/recorder.rs`); loudness analysis capped at
  32,000,000 samples (`src/replaygain.rs`); ICY metadata blocks capped at
  65,536 bytes (`src/audio.rs`).
- Android bounds: embedded artwork cache is an 8-entry LRU with 8 MiB image
  cap, LRCLIB lyrics responses are capped at 512 KiB with a 32-entry
  SharedPreferences cache, playlist import/export is capped at 4 MiB
  (`LibraryRepository.kt`, `LibraryScreen.kt`), podcast feeds are bounded at
  4 MiB with 100 feeds and 100 displayed episodes (`PodcastClient.kt`,
  `PodcastScreen.kt`), and Last.fm responses/pending queue are capped at
  512 KiB / 100 entries (`LastFmClient.kt`).

**Gaps and recommendations**

1. **No row virtualization in the track table:** `track_table` clones 8 string
   fields into `Row` for *every* visible track on *every* frame and renders all
   rows inside `egui::ScrollArea::vertical()` (`src/app.rs:1018-1046,1154-1175`).
   At 10,000 tracks that is 10k `Row` allocations and ~100k widget constructions
   per repaint, with repaint requested every 250 ms even when idle
   (`src/app.rs:2955`). *Fix:* use `ScrollArea::show_rows` and build `Row` only
   for the visible range; cache lowercased sort/search keys on `Track`.
2. **Search and grouping still allocate per track:** `Track::matches` lowercases
   the query and all four metadata fields per track (`src/library.rs:67-75`),
   and `group_values` allocates a `String` for every track three times per frame
   (`src/app.rs:697-713`, `src/library.rs:505-513`). *Fix:* hoist the lowercase
   query, use ASCII case-insensitive `eq_ignore_ascii_case`/manual scan, and
   cache sidebar groups invalidated on library mutation.
3. **Eager cover decode on the UI thread:** `cover_texture` does
   `std::fs::read` + `image::load_from_memory` + `to_rgba8` synchronously on the
   egui thread, with `HashMap::keys().next()` eviction rather than true LRU
   (`src/app.rs:603-640`). *Fix:* decode/downscale on a worker and insert the
   `ColorImage` through the `web_tx` channel; track insertion order for LRU.
4. **Sync `/library` builds a `serde_json::Value` DOM** while holding library,
   radio and now-playing locks and reloading every skin pack
   (`src/sync.rs:469-485,416-454`). *Fix:* serialise from a short-lived snapshot
   with `serde_json::to_writer` and cache skin palettes.
5. **Full library save on each interaction:** play-start, star rating, web result
   and sync mutation each call `Library::save` (`src/app.rs:372,1193`,
   `src/sync.rs:500`). *Fix:* debounce/coalesce saves and move serialisation off
   the UI thread.
6. **Android repeated MediaStore queries:** `PlaybackService` calls
   `repo.loadLocalTracks()` inside `onGetChildren`, `onGetItem`, `onSearch`,
   `onGetSearchResult`, `restoreSavedQueue` and `resolveMediaItem`
   (`PlaybackService.kt`), each scanning the full library plus per-track
   SharedPreferences lookups (`LibraryRepository.kt:loadLocalTracks`). *Fix:*
   load once and cache with a content-observer invalidation, or use indexed
   MediaStore queries.

## 6. Cross-platform support (Linux / Windows / macOS)

**Strengths**

- Config/cache resolution uses `SG_CONFIG_DIR` / `SG_SETTINGS` overrides and
  platform-specific branches: `%APPDATA%`/`%LOCALAPPDATA%` on Windows,
  `~/Library/Application Support` on macOS, XDG/home on Linux
  (`src/paths.rs:11-73`, `src/settings.rs:228-233`). Only `src/lastfm.rs:11`
  uses a `#[cfg(unix)]`-guarded `std::os::unix::fs` import; no `libc::`,
  hardcoded `/home/` or `C:\Users\` paths appear in `src/`.
- Audio backend comes from `rodio`/`cpal` (ALSA / WASAPI / CoreAudio)
  (`src/audio.rs:1-8,83-88`, `Cargo.toml:21`). Native plugins use
  `libloading` + `std::env::consts::DLL_EXTENSION` (`src/plugins.rs:441-443`).
  OS theme detection (`gsettings`) is gated away from Windows/macOS
  (`src/desktop.rs`), `--install-desktop` returns `Unsupported` there
  (`src/main.rs:451-469`), and `build.rs` embeds the Windows `.ico` only when
  `CARGO_CFG_TARGET_OS=windows`.
- TLS avoids OpenSSL/CMake/aws-lc-rs via `rustls` + `ring`
  (`Cargo.toml:28-29`, `src/web.rs:23-35`), asserted by
  `tools/check-cross-platform.sh:137-170`.
- CI defines `format`, `linux`, `windows` and `macos` jobs, all on Rust 1.97.1,
  with Linux `cargo test --locked --all-targets` and `cargo build --locked`, and
  Windows/macOS `cargo check --all-targets --locked`
  (`.github/workflows/build.yml:28-140`). `tools/check-ci.py` and
  `tools/check-cross-platform.sh` provide repeatable static gates.

**Gaps and recommendations**

1. **No green CI on current HEAD:** `gh run list --limit 3` shows only one run,
   `53148333815` ("Initial SoundGiraffe README", conclusion `failure` in all four
   jobs). Windows/macOS compilation of the current tree is therefore unverified
   by CI; compile-only jobs also do not run tests on those platforms. *Fix:*
   push current HEAD and require a green 4-job CI before release; add
   `cargo test --locked --all-targets` to Windows/macOS where feasible.
2. **IPv6 sync bind is malformed:** `format!("{bind}:{port}")` does not bracket
   IPv6 literals, while `settings.rs:210` accepts `"::"` as a valid bind value
   (`src/sync.rs:80-82`, `src/settings.rs:209-217`). *Fix:* bracket when
   `bind.contains(':') && !bind.starts_with('[')`, or use `SocketAddr` parsing.
3. **Linux config-dir documentation mismatch:** `src/paths.rs:4` documents
   `$XDG_CONFIG_HOME/soundgiraffe` or `~/.config/soundgiraffe`, but
   `src/paths.rs:44-45` falls back to `~/.soundgiraffe`. macOS cache uses
   `~/.cache/soundgiraffe` instead of `~/Library/Caches/soundgiraffe`
   (`src/paths.rs:60-73`). *Fix:* align code and docs (`~/.config/soundgiraffe`
   on Linux, `~/Library/Caches/soundgiraffe` on macOS).

## 7. Audio correctness (clipping/limiter, sample rates, crossfade, live mixer)

**Strengths**

- `MixerSource` is a `rodio::Source` adapter preserving the decoder's channel
  count and sample rate (`src/dsp.rs:460-476`), so 44.1/48 kHz and other decoder
  rates pass through without forced resampling; `FftState::set_sample_rate`
  adapts the spectrum decay and bin mapping to the actual rate
  (`src/dsp.rs:143-148,198-221`).
- 10-band RBJ peaking EQ with f64 coefficients computed once at construction,
  preamp gain, stereo balance, optional RMS/peak loudness normalisation bounded
  by `NORM_TARGET_RMS = 0.18`, `NORM_PEAK_CEILING = 0.95` and gain clamp
  `[0.25, 3.0]` (`src/dsp.rs:14-26,294-371,388-421`).
- Crossfade maintains a separate outgoing `FadingOut` sink/player kept alive
  until its wall-clock fade duration elapses, and scales its volume by
  `self.volume * remaining` (`src/audio.rs:15-23,112-130,263-278`); incoming
  tracks have a matching fade-in (`src/dsp.rs:401-405,446-449`).
- `StreamReader` implements `Seek` for live HTTP radio by allowing only
  `Current(0)` / `Start(pos)` at the current position and returning
  `Unsupported` otherwise, so symphonia can decode incremental streams without
  buffering (`src/audio.rs:298-338`); `open_stream` requests `Icy-MetaData: 1`
  and `IcyMetadataReader` strips bounded inline metadata blocks, extracting
  `StreamTitle` into a shared slot for live Now Playing updates.
- `AudioEngine::play_inner` now appends `FxChain` after `MixerSource`, so the
  configured post-FX chain (compressor, ping-pong delay, Schroeder reverb,
  channel gain/pan, limiter, peak/RMS meters) runs in the live playback path
  and `set_fx` updates it (`src/audio.rs:102-125,290-327`, `src/fx.rs`).
- A proper soft-knee brickwall limiter with a -0.3 dBFS asymptote (`-0.3 dBFS`,
  `LIMITER_CEILING ≈ 0.966`), non-finite guard, constant-power pan, compressor,
  delay, reverb and peak/RMS meters exists in `src/fx.rs:20-21,496-508,555-594`.
- `src/replaygain.rs` implements ITU-R BS.1770 / EBU R128 integrated loudness
  (K-weighting, 400 ms blocks at 75 % overlap, -70 LUFS absolute and -10 LU
  relative gates), sample peak, ReplayGain track/EBU gains and a 32M-sample
  analysis cap, covered by `tests/replaygain.rs`; it is exposed through
  `--analyze-loudness` and MCP `loudness_analyze`.

**Gaps and recommendations**

1. **Active chain still clamps before the limiter and defaults it off:**
   `AudioEngine::play_inner` now appends `FxChain`, but `MixerSource::next`
   still hard-clamps at ±1.0 before it (`src/dsp.rs:450`), `FxChain` falls back
   to `clamp(-1.0, 1.0)` when `limiter_enabled` is false, and
   `FxConfig::default()` leaves `limiter_enabled = false`; high EQ gain, +12 dB
   preamp or normalization can therefore still hard-clip. *Fix:* enable the
   limiter in the default config, remove/reorder the pre-FX clamp, and treat
   the post-FX brickwall as the only clipping stage.
2. **EQ bands above Nyquist are not guarded:** `BAND_HZ` includes 16 kHz
   (`src/dsp.rs:14`) and `Biquad::peaking` is called unconditionally with the
   decoder rate (`src/dsp.rs:397-403`). At low sample rates (e.g. 22.05 kHz or
   8 kHz) `omega = 2π·f/fs` exceeds π and `alpha = sin(omega)/(2q)` can become
   negative, which can yield invalid/unstable coefficients. *Fix:* skip or clamp
   bands with `freq >= 0.95 * sample_rate / 2` in `MixerSource::new`.
3. **Crossfade is wall-clock and sample-count mismatched:** outgoing fade uses
   `Instant::elapsed()` updated only from `poll()` / `set_volume()`
   (`src/audio.rs`), while incoming fade-in is sample-counted
   using `crossfade_secs * channels` (`src/dsp.rs:401-405`). Under buffer
   underruns or slow UI frames these drifts; the fade-in also applies to the
   *first* track played whenever `crossfade_secs > 0`, even with no outgoing
   track. *Fix:* drive both envelopes from an atomic sample position or
   configure fade-in only when a crossfade actually overlaps; add a test for
   sample-rate/channel combinations and abrupt stream end.
4. **Live EQ/FX changes restart the source:** `AudioEngine::set_mixer` and
   `set_fx` restart playback from the saved position (`src/audio.rs:258-327`),
   which fails to seek on non-seekable radio streams and runs on every EQ
   slider or FX control change (`src/app.rs`). *Fix:* share `MixerConfig`/`FxConfig`
   via atomic snapshots read by the source pipeline so changes update live
   without a restart.
5. **Android EQ is device-dependent and preset values are in millibels, not dB:**
   `PlaybackService` uses `android.media.audiofx.Equalizer` with a try/catch
   around creation, clamps band levels to the device's `bandLevelRange`, and
   releases effects in `onDestroy`; `EqualizerScreen` offers 5 presets while
   `PlaybackService`/`MixerConsoleScreen` handle 8 preset names and persist
   mixer EQ/bass preferences. Channel-strip gain/pan/mute/solo, normalize and
   crossfade controls are UI-state only, and no limiter or crossfade exists on
   Android (ExoPlayer handles decoding). *Fix:* document that the 10-band
   presets are approximate on devices with fewer bands and add playback tests on
   a real device.
6. **ReplayGain / EBU R128 analysis is not applied:** `src/replaygain.rs`
   measures integrated LUFS, peak and gains, but playback still uses simplified
   RMS/peak AGC and neither tags nor `.sgpl` mix directives consume the result.
   *Fix:* persist per-track/album gain and apply it through the mixer or SGPL
   normalization pipeline.

## 8. Tests and CI

**Strengths**

- 322 `#[test]` functions across 58 `tests/*.rs` files (plus
  `tests/common/mod.rs`), **0 in `src/`** (honouring the "tests out of
  `./src`" requirement), plus 83 `@Test` methods in 11
  `android/app/src/test/java/` classes (including `LastFmClientTest` and
  `PodcastClientTest`). Coverage spans audio, DSP, FX, ID3, library,
  persistence, sync API/errors, skins, themes, plugins (including native C
  ABI), web/cover/lyrics, radio/podcasts, MCP, loudness analysis, Last.fm,
  performance and newer modules (`tests/fx.rs`, `tests/sgpl.rs`,
  `tests/recorder.rs`, `tests/waveform.rs`, `tests/undo.rs`,
  `tests/replaygain.rs`, `tests/lyrics_highlight.rs`).
- CI workflow (`.github/workflows/build.yml:1-140`) has least-privilege
  `permissions: contents: read`, `persist-credentials: false`, `concurrency`
  cancellation, a 30-minute per-job timeout, locked dependency commands
  (`--locked`), pinned Rust 1.97.1 and `cargo fmt --check`.
- Static CI contract checks `tools/check-ci.py` and `tools/check-cross-platform.sh`
  cover job presence, required commands, Linux dev packages, forbidden platform
  assumptions and LF line endings; all 11 static checkers passed in this refresh.
- `docs/TESTING.md`, `docs/PERFORMANCE.md` and `docs/RELEASE-CHECKLIST.md`
  document test scope and release steps; `tests/performance.rs` provides a
  bounded timing harness.

**Gaps and recommendations**

1. **No green CI on current HEAD** (§6.1); only a failed early-commit run exists.
2. **Clippy warnings do not fail CI** (`.github/workflows/build.yml:83-86`,
   comment explicitly allows new clippy releases to leave the job green), and
   Windows/macOS jobs are `cargo check` only. *Fix:* use `-D warnings` on Linux
   once the current warning count is zero, and run tests on Windows/macOS.
3. **No Android CI job:** `./gradlew test` and `assembleDebug` are not exercised
   by `.github/workflows/build.yml`; the checked-in `app-debug.apk` is a local
   build artifact. *Fix:* add an `ubuntu-latest` Android job with JDK 17 and
   Android SDK, running `./gradlew test assembleDebug`.
4. **No sanitizer/fuzz jobs or hardware audio CI:** parsers (`id3`, `podcasts`,
   `sync` HTTP framing) are tested with unit cases but not fuzzed; audio output
   is not tested on ALSA/WASAPI/CoreAudio devices. *Fix:* add `cargo fuzz`
   targets for `parse_id3v2`, `parse_feed` and sync request parsing, and a
   documented manual audio matrix per OS.

## 9. Security

**Strengths**

- **Constant-time bearer comparison:** `constant_time_eq` XOR-accumulates all
  bytes with no early byte-by-byte exit (`src/sync.rs:153-163`), applied before
  dispatch on every endpoint including `/ping` (`src/sync.rs:348-355`).
- **Loopback default:** `Settings::default()` sets `sync_enabled = false`,
  `sync_bind = "127.0.0.1"`, port 4783 (`src/settings.rs:52-55`);
  `sync_bind_address()` binds LAN `0.0.0.0` only when sync is enabled
  (`src/settings.rs:209-217`), and headless `--sync-serve` defaults explicitly
  to `127.0.0.1` unless `--bind` is passed (`src/main.rs:417-421`).
- **TLS:** desktop outbound HTTPS uses `ureq` 3 + `rustls` 0.23 with the `ring`
  crypto provider and `webpki-roots` (`Cargo.toml:28-29`, `src/web.rs:23-35`);
  no OpenSSL or native-tls dependency (`tools/check-cross-platform.sh:143`).
- **Upload isolation:** `safe_segment` + extension allowlist + reject chunked
  encoding + 413 size cap (`src/sync.rs:219-225,365-376,959-974`).
- Android uses private-mode `SharedPreferences` (`LibraryRepository.kt:16-17`,
  `LastFmClient.kt`, `PodcastClient.kt`), hides sync/Last.fm secrets with
  `PasswordVisualTransformation`, redacts Last.fm API secrets/session keys from
  status/error text, caps Last.fm responses at 512 KiB, and uses
  `PendingIntent.FLAG_IMMUTABLE` (`PlaybackService.kt`).

**Gaps and recommendations**

1. **Plain HTTP for LAN sync, with cleartext allowed app-wide:** `SyncClient.kt:14`
   builds `http://...`, `docs/SYNC.md:29` acknowledges no TLS, and
   `AndroidManifest.xml:25` sets `android:usesCleartextTraffic="true"` globally.
   A bearer token and media files therefore traverse the LAN unencrypted.
   *Fix:* add a `network_security_config.xml` restricting cleartext to loopback
   and user-configured local IPs, and consider TLS with a self-signed cert
   pinned/trusted during pairing for LAN sync.
2. **Weak generated sync token:** `ensure_sync_token` builds
   `sg-<SystemTime::now().as_nanos():016x>-<pid:08x>`
   (`src/settings.rs:237-248`). Time + PID are not cryptographically random and
   are partially observable; combined with plain HTTP this weakens LAN auth.
   *Fix:* generate ≥128 bits from `getrandom`/OS CSPRNG and enforce a minimum
   token length server-side.
3. **Token length side channel:** `constant_time_eq` returns early if byte lengths
   differ (`src/sync.rs:155-157`). Usually negligible for fixed-format tokens,
   but if a user sets a custom token its length is disclosed. *Fix:* hash both
   sides with a fixed-length keyed digest or compare padded fixed-size arrays.
4. **Unbounded header parsing and poisonable inner locks** (§1.1, §2.1), plus
   `POST /api/v1/radio` accepting any `url.starts_with("http")`
   (`src/sync.rs:599,1114`) — including `http://` plaintext and malformed `httpfoo` URLs —
   which is then passed to a decoder. *Fix:* parse with a URL library, require
   `http`/`https` scheme with a host, and reject credentials in URLs.
5. **Native plugin host executes arbitrary shared libraries** from
   `<config_dir>/plugins`, `<exe dir>/plugins`, `./plugins` and user-specified
   directories with no signature/allowlist or sandbox (`src/plugins.rs:114-193,
   419-439`). That is inherent to a plugin system, but must be documented as a
   trust boundary. *Fix:* gate native plugin loading behind explicit user
   confirmation per library and show the loaded path in the UI.
6. **Android Auto host validation:** `SoundGiraffeCarService.kt:42` returns
   `HostValidator.ALLOW_ALL_HOSTS_VALIDATOR`, which is a development setting;
   production apps should restrict to known trusted automotive hosts. *Fix:*
   replace with `HostValidator.Builder(...).allowHosts(...)` for release builds.
7. **Android exported services:** `PlaybackService` and `SoundGiraffeCarService`
   are `android:exported="true"` (`AndroidManifest.xml:47-68`), required for
   Media3/Car App integration, but no custom permission guards custom commands
   (`PlaybackService.kt`). *Fix:* validate calling package/uid in
   `onCustomCommand` and restrict `android.permission.RECORD_AUDIO` usage to an
   actually implemented recording flow (currently declared at
   `AndroidManifest.xml:12` with no corresponding Android capture code).
8. **Android Last.fm credentials at rest:** API key, API secret and session
   key are stored as plain SharedPreferences strings loaded/saved with
   `apply()` (`LastFmClient.kt::LastFmStore`), unlike the desktop's `0600`
   `lastfm.json`. *Fix:* use `androidx.security:security-crypto` or Keystore
   wrapping and commit credential changes with `commit()`.

## 10. Licensing

**Strengths**

- `Cargo.toml:7` declares `license = "MIT OR Apache-2.0"` and `LICENSE:1-232`
  contains the complete MIT and Apache-2.0 texts; `README.md:143` states the
  dual licence. The project's own code is therefore clearly licensed.
- `android/app/build.gradle.kts:48-78` lists third-party dependencies with pinned
  versions (Media3 1.4.1, Compose BOM 2024.10.01, Car App Library 1.4.0,
  coroutines 1.9.0, org.json 20240303).

**Gaps and recommendations**

1. **No `NOTICE` file or third-party attribution manifest**, and Rust source files
   carry no SPDX headers. Apache-2.0 §4(b) requires modified files to carry
   prominent change notices, and downstream redistributors need a single place
   to find dependency licences (crates, Android AARs, bundled `.sgplugin` examples).
   *Fix:* add `NOTICE` (or `docs/THIRD-PARTY-LICENSES.md`) listing runtime
   dependencies and their licences generated from `cargo metadata` and Gradle
   dependencies, and add `// SPDX-License-Identifier: MIT OR Apache-2.0` to
   source headers.
2. **Android release packaging strips licence resources:**
   `android/app/build.gradle.kts:41-45` excludes `/META-INF/{AL2.0,LGPL2.1}`
   from the APK, which can remove required Apache-2.0 notices from bundled
   libraries; `isMinifyEnabled = false` at line 22 also ships unused dependency
   classes. *Fix:* keep licence resources in the APK (or aggregate them into a
   `res/raw/licenses` / NOTICE screen) and enable R8 with a kept-rules file for
   release builds.
3. **No contributor/licence gate in CI:** add a check (e.g. `cargo deny check
   licenses` plus an SPDX-header check) to prevent accidental GPL/AGPL or
   unknown-licence dependencies from entering releases.

---

## Prioritised recommendations

**P0 — before any commercial release**

1. Enable the limiter in `FxConfig::default()`, remove/reorder the pre-FX
   `MixerSource` clamp, and clamp EQ bands above Nyquist (`src/audio.rs:102-125`,
   `src/dsp.rs:14,397-403,450`, `src/fx.rs:498-508`).
2. Replace `SystemTime`+PID sync tokens with a CSPRNG and restrict Android
   cleartext traffic (`src/settings.rs:237-248`, `SyncClient.kt:14`,
   `AndroidManifest.xml:25`).
3. Make all persistence atomic with a shared `atomic_write`, preserve/rename
   corrupt files, and propagate save errors to UI/HTTP 500
   (`src/library.rs:502-510`, `src/settings.rs`, `src/session.rs`, `src/radio.rs`,
   `src/podcasts.rs`, `src/app.rs` fx/party, `src/sync.rs`).
4. Get a green 4-job CI run on current HEAD and add an Android CI job
   (`.github/workflows/build.yml`, `gh run list`).

**P1 — quality and scalability**

5. Cap sync HTTP request/header lines and Android `readText()` buffers
   (`src/sync.rs`, `SyncClient.kt`, `LibraryRepository.kt::radioBrowserSearch`).
6. Replace `.unwrap()` on shared mutexes with a poison-recovering helper, and
   remove the two `expect()` calls in `src/audio.rs:132-133`.
7. Virtualise `track_table` with `show_rows`, hoist search lowercasing and cache
   sidebar groups (`src/app.rs`, `src/library.rs:67-75`).
8. Move the per-sample `Mutex<FftState>` off the audio thread; decimate or use a
   lock-free block ring (`src/dsp.rs:232,288`).
9. Add a `NOTICE`/third-party licence manifest, SPDX headers and keep Android
   Apache-2.0 META-INF notices (`android/app/build.gradle.kts:41-45`).

**P2 — hardening and polish**

10. Replace `HostValidator.ALLOW_ALL_HOSTS_VALIDATOR` in release builds, validate
    radio URL schemes in sync, and gate native plugin loading behind explicit
    user confirmation (`SoundGiraffeCarService.kt:42`, `src/sync.rs`,
    `src/plugins.rs:419-439`).
11. Bracket IPv6 sync bind addresses and align Linux/macOS cache/config paths
    with docs (`src/sync.rs:92-94`, `src/paths.rs:4,44-45,60-73`).
12. Make file uploads atomic (`.part` + rename + cleanup) and add a synced
    directory quota (`src/sync.rs`).
13. Add fuzz targets for `parse_id3v2`, `parse_feed` and sync request framing,
    plus a manual audio test matrix on Linux/Windows/macOS.
14. Apply measured ReplayGain/EBU R128 gain during playback (and persist it in
    tags/`library.json`) instead of leaving `src/replaygain.rs` analysis-only.
15. Protect Android Last.fm credentials with Keystore/EncryptedSharedPreferences
    instead of plain SharedPreferences (`LastFmClient.kt::LastFmStore`).

## Verification commands

```sh
cd /home/markus/SoundGiraffe
date '+%Y-%m-%d %H:%M %Z'; git status --short
grep -c 'unwrap()\|expect(\|panic!' src/*.rs | sort -t: -k2 -nr
grep -rc '#\[test\]' src/*.rs | awk -F: '{s+=$2} END {print "src:", s}'
grep -rh '#\[test\]' tests/ | wc -l
grep -rh '@Test' android/app/src/test/ | wc -l
gh run list --limit 5
python3 tools/check-ci.py
./tools/check-cross-platform.sh
# 11 static checkers and cargo fmt --check passed in this refresh;
cargo test --locked --all-targets   # not run in this read-only audit
(cd android && ./gradlew test)      # not run in this read-only audit
```
