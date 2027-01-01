# SoundGiraffe performance and memory audit

Read-only audit of `src/` (no source changes). Estimates below are analytical for a
**10,000-track library** with typical metadata (title/artist/album/genre strings,
occasional lyrics, some embedded covers), a 60 fps interactive UI (the app asks
for repaints at least every 250 ms via `ctx.request_repaint_after` at
`src/app.rs:1715`), and 44.1–48 kHz stereo playback. They are order-of-magnitude
projections from the code paths, not benchmark results; `tests/performance.rs`
provides a bounded 200-item harness that prints actual timings.

## Summary of hot spots

| Rank | Hot spot | Location | Work per event | Estimated cost at 10,000 tracks |
| --- | --- | --- | --- | --- |
| 1 | Full-file ID3 read plus Lofty parse plus `.lrc` probe per scanned file | `src/library.rs:214-284`, `src/id3.rs:342-355` | 2+ full file reads per track; full file buffered into RAM | 20,000+ reads; ~40 GB I/O for 4 MB average files; ~60–180 s on SSD, much more on HDD/network |
| 2 | Per-frame full sort with `to_lowercase()` inside the comparator + full `Track` clone of every visible row | `src/app.rs:494-520`, `src/library.rs:424-441` | ~133k comparisons × 2 lowercase `String`s, 10k `Track` clones per frame | ~265k short `String` allocs + several MB cloned **per frame**; ~10–40 ms release, 100+ ms debug |
| 3 | Per-frame 10,000-row egui table with ~10 widgets/row, including 5 star buttons and `format_duration` | `src/app.rs:855-882`, `src/app.rs:886-904` | ~100k widget constructions per frame, no row virtualization | ~30–150 ms/frame; dominates interactive frame time |
| 4 | Six full-library grouping passes per frame in the sidebar | `src/app.rs:604-613`, `src/app.rs:648-655`, `src/library.rs:443-467` | 6 × 10k `String` allocations + 6 `BTreeMap`s per frame | ~60k `String` allocs/frame; ~3–15 ms |
| 5 | Whole-library pretty-JSON rewrite on every play, rating, cover/lyrics update or sync mutation | `src/library.rs:294-303`, `src/app.rs:254-256`, `src/sync.rs:242` | Serialize + write ~4–8 MB and rename | ~40–150 ms per interaction / sync request; stalls UI and audio start |
| 6 | Eager cover decode on the UI thread + unbounded GPU texture cache | `src/app.rs:477-492`, `src/app.rs:876-881` | `fs::read` + image decode + RGBA conversion + `load_texture` per miss | Multi-second stalls while scrolling; up to ~14 GB VRAM for 10k 600×600 covers |
| 7 | Deep-cloning all tracks for plugins and native `CString` marshalling | `src/app.rs:262-267`, `src/plugins.rs:164-192` | 10k `Track` clones + 50k `CString` allocs per plugin run | Several MB copied + ~50 ms–1 s per native plugin |
| 8 | `serde_json::Value` DOM for the sync `/library` response | `src/sync.rs:201-230`, `src/sync.rs:169-175` | ~200k `Value` nodes, then a second full-string copy | ~10–30 MB transient, ~100–300 ms per phone sync |
| 9 | Per-sample DSP work: 10 f64 biquads + hot atomics and `sqrt()` in `Analyser::push` | `src/dsp.rs:222-246`, `src/dsp.rs:112-132` | ~50 FLOPs + ~3 atomic ops + 2 `sqrt` per sample | ~5 MFLOP/s and ~300k atomic ops/s on the audio thread (no heap allocation) |

---

## 1. `src/app.rs` — per-frame allocations, sorting and cloning

`impl eframe::App::ui` (`src/app.rs:1681-1726`) runs the full UI every repaint
(≥ 4 Hz when idle, up to display refresh during interaction):

- `ctx.clone()` (`1683`), `apply_theme` (`1686-1688`), `visuals_for_pack` +
  `ctx.set_visuals_of` (`1691-1694`) and `ui.set_style(ctx.global_style())`
  (`1695`) recompute and install visuals every frame.
- `self.hotkeys(&ctx)` allocates a `Vec<Key>` from input events (`1623-1627`).
- `self.audio.poll()` (`1697`), `self.poll_web()` (`1705`), and
  `if self.dirty { self.persist_library(); }` (`1706-1709`): one fetched cover
  or lyrics result triggers a full library rewrite on the UI thread.
- `ctx.request_repaint_after(Duration::from_millis(250))` (`1715`) keeps the
  whole heavy pipeline running continuously even with no user input.

### `visible_tracks` (`src/app.rs:494-520`) — the biggest per-frame cost

1. `lib.sorted_tracks(self.sort, self.ascending)` (`495-497`) allocates a
   `Vec<&Track>` of length 10,000 and sorts it with a comparator that calls
   `to_lowercase()` on both operands for string keys
   (`src/library.rs:428-431`). Sorting 10,000 items needs ≈ 133k comparisons,
   i.e. **≈ 265,000 temporary `String` allocations on every frame** for Title,
   Artist, Album or Genre sort.
2. `.filter(|t| t.matches(&self.search))` (`498`) calls `Track::matches`
   (`src/library.rs:67-75`), which lowercases the query and **four fields per
   track** → 10,000 + 40,000 `String` allocations when a search is active.
3. `.cloned().collect()` (`499`) deep-clones every surviving `Track` — all
   strings including `lyrics`, `path` and `cover_path`. At ~200–400 bytes of
   heap strings per track that is **2–4 MB copied per frame**, even if only 30
   rows are visible.
4. `NavSelection::Playlist` (`501-511`): for each track it searches
   `lib.playlists` and calls `lib.playlist_track_ids(p)` (`src/library.rs:408-418`),
   which clones the playlist's `Vec<String>` (or re-filters all tracks for an
   autoplaylist). With a 10,000-id playlist this is **10,000 × 10,000 = 1e8
   string comparisons and 10,000 `Vec` clones per frame**.
5. `View::Recent` / `View::TopRated` sort the cloned vector again (`512-518`).

### `track_table` (`src/app.rs:784-884`)

- Calls `visible_tracks` once per frame (`785`).
- Loops over **all** visible tracks (`856-882`) inside
  `egui::ScrollArea::vertical()` with no clipping of off-screen rows. Each row
  builds a checkbox, a `Button` with `RichText`, 4 labels, `format_duration`
  (`873`, allocates a `String`), and `star_rating` (`874`), which creates 5
  `Button::new(RichText::new(...))` widgets (`891-896`). At 10,000 tracks that
  is roughly **100,000 egui widget constructions per frame**.
- `cover_texture(ui.ctx(), t)` is called for every rect-visible row (`876-881`)
  only to warm the cache; see §3.

### `sidebar` (`src/app.rs:604-690`)

- `counts` (`606-612`) calls `lib.artists()`, `lib.albums()` and `lib.genres()`;
  `groups` (`648-655`) calls the same three again. `group_values`
  (`src/library.rs:459-467`) allocates a `String` for **every track** and
  builds a `BTreeMap`, then sorts the distinct keys by `to_lowercase()`.
  That is **6 full passes / 60,000 `String` allocations per frame**.
- `self.library.lock().unwrap().playlists.clone()` (`670`) and
  `pl.id.clone()` (`673`) clone playlist data every frame.

### Other clones on the UI/event path

- `now_playing` and `Track` (including lyrics) are cloned in `now_playing_view`
  (`739-741`, `767`), `bottom_bar` (`963`) and `winamp_main` (`1323`).
- `radio_view` clones `Vec<Station>` and `favorites` every frame (`1114-1122`).
- `winamp_main` builds `rows: Vec<(String, String, String, String)>` for up to
  200 tracks (`1439-1452`) and clones all ids again on click (`1458`).
- `equalizer_panel` slider drags call `apply_mixer` → `persist_settings()` on
  every changed frame (`1018-1031`, `1050-1054`).

**Recommended fixes**

1. Keep a `Library` index (e.g. `HashMap<String, usize>` id → position, plus
   cached case-folded sort keys and cached sidebar groups/counts invalidated on
   scan or mutation). Replace `track_by_id` linear scans (`src/library.rs:309-315`)
   with the index; `import_m3u` (`511`, `516`) and `export_m3u` (`473`) also
   benefit.
2. Use `sort_by_cached_key` with precomputed lowercase/Unicode-folded keys, or
   store a `sort_title`/`sort_artist` field on `Track`, so the comparator does
   zero allocations.
3. Hold the `Arc<Mutex<Library>>` only while building a `Vec<&Track>` view
   (or render under a short lock) and stop cloning all `Track`s per frame;
   consider `Arc<str>` for long fields (`lyrics`, `path`) so any remaining
   `Track` clone is shallow.
4. Hoist the lowercased search query out of `Track::matches` and use
   case-insensitive ASCII scanning without allocating per field; precompute
   playlist membership as a `HashSet<&str>` once per frame.
5. Virtualize `track_table`: compute the visible scroll range (or use
   `egui::ScrollArea::show_rows`) and build widgets only for rows on screen.
6. Cache theme/visuals and only recompute on actual preference or skin change;
   avoid `request_repaint_after(250 ms)` when idle (repaint only on playback,
   analyser activity or user input).

---

## 2. `src/library.rs` — scanning, sorting and saving

### `read_track` (`src/library.rs:214-284`) — dominant scan cost

For each file it performs:

- `std::fs::metadata` (`217`),
- `lofty::read_from_path` (`218`, reads and parses the file),
- `lrc_sidecar` (`187-193`, called at `254`) → `read_to_string("<stem>.lrc")`
  (a failed `open` syscall for nearly every track),
- `crate::id3::read_file` (`255`) → `std::fs::read(path)` at
  `src/id3.rs:343`, which **reads the entire audio file into a `Vec<u8>`**
  just as a fallback for `POPM` ratings and `USLT` lyrics, even for WAV/FLAC
  and even when Lofty already parsed the tag,
- `save_cover` (`195-211`) writes up to 8 MiB of picture data to the cover
  cache on **every rescan** with no content-hash or mtime check.

At 10,000 tracks × 4 MiB average, that is **~40 GB read for ID3 alone**, plus
Lofty's read and up to 10,000 cover-cache writes. On a 500 MB/s SSD the ID3
pass alone is ~80 s; on a network share or HDD it is several minutes. The scan
runs synchronously under the `library` mutex in `SoundGiraffeApp::scan`
(`src/app.rs:269-277`), blocking the UI.

### `scan_folders` (`src/library.rs:319-368`)

- `collect_audio` (`603-629`) calls `symlink_metadata` on every entry (including
  non-audio files) and sorts directory entries at each level; bounded by
  `MAX_SCAN_DEPTH = 12` and `MAX_SCAN_FILES = 100_000`.
- `found` (`325-328`) computes `track_id` (FNV-1a over the path plus `format!`)
  and clones every `PathBuf`.
- `existing` (`329-333`) **deep-clones every `Track` in the library** into a
  `HashMap<String, Track>` solely to pass `Option<&Track>` to `read_track`
  (`337`) and to compute `added` / `updated` / `removed` (`343-354`). At 10k
  tracks that is several MB and 10,000 string allocations per scan.
- `read_track` iterates the `HashMap` (`336`), so I/O order is randomized,
  hurting filesystem read-ahead; the result is sorted by path at `356`.
- Three separate passes over `scanned` for added/updated/removed (`343-354`),
  with `old != *t` comparing all fields including lyrics.
- `self.tracks = scanned` (`357`) replaces the whole vector, so calling
  `scan_folders` with only one folder prunes tracks from all other folders
  (correctness issue worth fixing alongside the performance work).
- Playlist pruning (`358-361`) uses a `BTreeSet<&str>` of all ids; O(n log n),
  acceptable.

### `Library::save` / `load` (`src/library.rs:287-303`)

`save` calls `serde_json::to_string_pretty(self)` (`298`), writes a full
multi-megabyte `String` to a fixed temporary name (`300-301`) and renames
(`302`). At 10,000 tracks (~4–8 MB pretty JSON) this costs roughly 40–150 ms
and is called on **every** track start (`src/app.rs:308`), rating click
(`src/app.rs:902`), scan (`275`), cover/lyrics arrival (`1708`), plugin-run
scan (`276`), and sync-server rating/playcount/playlist write
(`src/sync.rs:242`, `258`, `285`, `298`). The fixed `library.json.tmp` name
also races if the GUI and sync server save concurrently.

### Other `Library` methods

- `sorted_tracks` (`424-441`): see §1 — `to_lowercase()` inside the comparator.
- `artists` / `albums` / `genres` / `group_values` (`443-467`): see §1.
- `playlist_track_ids` (`408-418`): clones the full id list or recomputes an
  autoplaylist on every call; used inside per-track `retain` in `visible_tracks`.
- `export_m3u` (`469-482`) and `import_m3u` (`485-527`): linear `track_by_id`
  lookups per line → O(tracks × lines).

**Recommended fixes**

1. Store `(mtime, size)` per `Track` and skip `lofty`, `id3` and `.lrc` reads
   for unchanged files; only hash or parse metadata when the file changed.
2. Use Lofty's tag as the primary source; read only the ID3 header/frames
   (`POPM`, `USLT`) via bounded reads rather than `std::fs::read(path)` of the
   whole file, and only for files with an ID3v2 header.
3. Probe `.lrc` with a single `metadata`/`try_exists` (or only when lyrics are
   otherwise missing) instead of `read_to_string` per track.
4. Write cover-cache files only when the picture bytes differ from the cached
   file (content hash), and parallelize per-file reads with a bounded worker
   pool (I/O and tag parsing are independent per file).
5. Build `existing: HashMap<String, &Track>` (borrowed, no clones) and scan
   files in sorted order; single-pass diff and index tracks by id. Preserve
   tracks belonging to folders outside the supplied `folders` list if
   `scan_folders` is meant to support single-folder rescans.
6. Debounce/coalesce `Library::save`, use compact JSON for the persisted file
   (pretty only for explicit exports), snapshot + serialize off the UI thread,
   and use a unique temp filename (`library.json.<pid>.tmp`) before rename.

---

## 3. Cover texture caching (`src/app.rs:477-492`)

```text
477: fn cover_texture(&mut self, ctx: &egui::Context, track: &Track) -> Option<TextureHandle>
478:     if let Some(tex) = self.covers.get(&track.id) { return Some(tex.clone()); }
484:     web::cached_cover_exists / track.cover_path
485:     std::fs::read(path)
486:     image::load_from_memory(&bytes).ok()?.to_rgba8()
488:     egui::ColorImage::from_rgba_unmultiplied(...)
489:     ctx.load_texture(format!("cover-{}", track.id), image, ...)
490:     self.covers.insert(track.id.clone(), tex.clone());
```

- `covers: HashMap<String, TextureHandle>` (`src/app.rs:112`) has **no eviction
  or cap**, so 10,000 loaded covers (~1.44 MB RGBA each at 600×600) can hold
  ~14 GB of GPU texture memory.
- On a cache miss, `std::fs::read`, image decoding, `to_rgba8()` and
  `ColorImage` conversion all happen **synchronously on the egui UI thread**.
  A single 600×600 JPEG can take tens of milliseconds; scrolling a list of
  uncached covers stalls the frame repeatedly. Since embedded covers are
  allowed up to 8 MiB (`src/library.rs:198`), decode cost is unbounded.
- `web::cached_cover_exists` (`src/web.rs:98-106`) does 3 `is_file` syscalls on
  every miss; failed/missing covers are not negatively cached, so broken paths
  re-stat and re-read every frame while visible.
- `track_table` (`876-881`) calls `cover_texture` for every rect-visible row
  even though the resulting texture is discarded (`let _ = tex;`), purely to
  warm the cache — this makes scrolling trigger synchronous decodes.

**Recommended fixes**: bound the cache with an LRU (e.g. 128–256 entries) and
call `ctx.forget_texture` on eviction; decode/downscale on a worker thread and
send a `TextureHandle`/`ColorImage` back over `web_tx`; negative-cache failed
paths; check `cover_path` first and skip the three `cached_cover_exists` stats;
remove eager cover loading from `track_table` or make it lazy/off-thread.

---

## 4. Library cloning and plugin marshalling

- `log_plugins` (`src/app.rs:262-267`) deep-clones all 10,000 `Track`s
  (`263`) and passes them to `PluginHost::run_all` (`src/plugins.rs:287-299`).
  Called after every scan (`276`) and on "Run All Plugins" (`1149`).
- `DeclarativePlugin::run` `"filter"` (`src/plugins.rs:68-83`) calls
  `t.matches(&needle)` per track, which lowercases all four fields again even
  though `needle` is already lowercase.
- `NativePlugin::run` (`src/plugins.rs:164-192`) allocates **5 `CString`s per
  track** (50,000 allocations for 10k tracks), builds two `Vec`s of
  `SgTrackView`, and allocates a 64 KiB output buffer per plugin.
- `play_id` (`src/app.rs:297-330`) clones the `Track` (`298`), then calls
  `persist_library()` (`308`) before starting playback.
- `SoundGiraffeApp::init` (`192-198`) and `start_sync_server` (`223-228`) clone
  settings/tokens once at startup — negligible.

**Recommended fixes**: pass `&[Track]` from a short-lived library lock into
`PluginHost::run_all`; reuse a scratch buffer of `CString`s across native
plugin calls (clear and refill rather than reallocating); hoist the lowercase
needle into a case-insensitive contains.

---

## 5. `src/dsp.rs` — per-sample work

`MixerSource::next` (`src/dsp.rs:222-246`) allocates **nothing per sample**,
which is good, but does the following for every `f32`:

- 10 `Biquad::process` calls in `f64` when EQ is enabled (`224-228`, `165-170`):
  ~50 `f64` multiply/add operations per sample. At 44.1 kHz stereo (88,200
  samples/s) that is ~4.4 MFLOP/s; 10 peaking biquads are configured once in
  `MixerSource::new` (`187-216`), so coefficient computation is not per sample.
- `self.inner.channels().get().max(1)` (`230`) is queried on every sample,
  and `self.channel = (self.channel + 1) % channels` (`238`) does an integer
  remainder per sample (avoidable for the common 1- or 2-channel cases).
- `Analyser::push` (`112-132`, called at `244`) per sample: `clamp`,
  `cursor.fetch_add` (atomic RMW), `scope[idx].store` (atomic store), two
  `sqrt()` calls (`118-119`), `spectrum[bar].load` + conditional `store` and
  `saturating_mul/div`, `peak.load` + `f32::to_bits` + `peak.store`. That is
  roughly 3 atomic operations and 2 square roots per sample → ~265k atomic
  ops/s at 44.1 kHz stereo, with cache-line contention against the UI thread
  reading `bands()` / `waveform()` each frame.
- `fade_pos` increment and float division (`239-242`) whenever crossfade > 0.
- `Analyser::waveform` (`99-106`) allocates a `Vec<f32>` of 128 every frame;
  `visualizer` (`src/app.rs:1075-1087`) allocates a second `Vec<Pos2>` of 128.

**Recommended fixes**: cache `channels` in `MixerSource::new` and use a simple
`channel ^= 1` for stereo; consider `f32` biquad state/coefficients (10-band
peaking does not need `f64` for audio); update `filters` in `set_mixer` for
live EQ changes; decimate `Analyser::push` (e.g. every 8th–16th sample) and
precompute a `sqrt` lookup or use `x.abs()` directly for the bar index; return
`[f32; SCOPE_SAMPLES]` instead of a `Vec` from `waveform()`.

---

## 6. `src/audio.rs` — buffering and reader overhead

- `AudioEngine::play` (`src/audio.rs:82-112`) opens a `File`, wraps it in
  `SyncReader(Mutex<Box<dyn Read + Send>>)` (`94-97`, `217-228`) and then
  `BufReader::new(reader)` (`101`) with the default **8 KiB** buffer.
  Every underlying read goes through dynamic dispatch **and a `Mutex` lock**
  (`221-228`), roughly one syscall + lock per 8 KiB (~22/s for 16-bit stereo
  44.1 kHz PCM, more for high-resolution formats or decoder read patterns).
- `AudioEngine::set_mixer` (`190-195`) stores the config for the *next* `play`
  call and calls `player.set_volume(self.volume)` unconditionally; the active
  `MixerSource` is not updated. Combined with `apply_mixer` calling
  `persist_settings()` (`src/app.rs:1050-1054`), dragging an EQ slider writes
  `settings.json` on every changed frame.
- `open_stream` / `resolve_stream_url` (`259-292`) performs blocking HTTP I/O on
  the UI thread when starting a web radio stream (12 s global timeout via
  `src/web.rs:18`), though the stream body itself is then read incrementally
  without buffering (`232-257` comment).

**Recommended fixes**: increase the `BufReader` capacity (64–256 KiB); use a
concrete `File`-backed `Read + Seek` adapter for local files instead of
`Mutex<Box<dyn Read>>` (keep the mutex only for live HTTP streams); move
`open_stream` to a worker thread with a cancellation token; make `set_mixer`
update the running `MixerSource` (via a shared atomic config) and debounce
`persist_settings`.

---

## 7. Sync server and other secondary costs

- `GET /api/v1/library` (`src/sync.rs:201-230`) holds the `library`, `radio`
  and `now_playing` mutexes simultaneously, builds a `serde_json::Value` DOM
  containing all 10,000 tracks (~200,000 `Value` nodes, ~10–30 MB), and then
  `payload.to_string()` (`169-175`) copies it again. It also reloads every
  skin pack (`205-217`) on the same request (`GET /api/v1/skins` at
  `332-347` does the same). **Fix**: serialize `lib` directly with
  `serde_json::to_writer` / `to_string` on a snapshot and cache decoded skin
  packs.
- Every sync-server mutation (`src/sync.rs:242`, `258`, `285`, `298`) calls
  `lib.save()` — the full pretty-JSON rewrite from §2.
- `SyncServer::start` (`src/sync.rs:48-89`) polls `TcpListener::accept` with a
  50 ms sleep (`77`); minor added latency, and a thread per connection capped
  at 8 (`20`, `71`).
- `src/web.rs:65-77` `url_encode` calls `format!("%{b:02X}")` per escaped byte;
  only relevant in URL building, not hot.

---

## Measurement harness

`tests/performance.rs` provides bounded integration tests (each capped at
15 s, with correctness assertions and printed timings) for:

- scanning 200 synthetic WAV files with `Library::scan_folders` (plus a rescan),
- repeated `sorted_tracks` / `Track::matches` over 200 tracks,
- pushing 100,000 samples through `MixerSource` with EQ/preamp/balance/crossfade
  enabled,
- JSON `Library::save` / `Library::load` of a 200-track library.

Each test uses `tests/common::Sandbox` for a unique temporary directory that is
removed on drop, so no user config or cache files are touched. The bounds are
deliberately generous: they catch gross regressions without flaky hard timing
assertions on loaded CI machines.
