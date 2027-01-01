# Cover art and lyrics

How SoundGiraffe obtains, caches and displays album art and lyrics on desktop and
Android. Line references are to the tree containing this document.

**Scope summary:** on desktop, tag extraction, `.lrc` sidecars, web lookups,
caching and lyrics display are implemented, and the Now Playing view highlights
the active timed lyric line. Android extracts embedded artwork from the playing
file and has an on-demand **Fetch Lyrics** button that queries LRCLIB and caches
the result in `SharedPreferences`; it has no web cover lookup, no lyrics.ovh
fallback and no synced-line highlight (LRC timestamps are stripped for plain
display).

## 1. Local sources (desktop)

Track identity for every cache file is `library::track_id`
(`src/library.rs:303-311`): the FNV-1a 64-bit hash of the track's path string
after replacing `\` with `/`, formatted as 16 lowercase hex digits. This keeps
IDs stable across Windows and Unix path separators.

### Embedded pictures: `lofty` + `src/id3.rs`

`library::read_track` (`src/library.rs:423-492`) parses the audio file with
`lofty::read_from_path`, takes `tagged.primary_tag()`, and passes it to
`save_cover` (`src/library.rs:401-420`):

- Uses `tag.pictures().first()` only; further pictures in the tag are ignored.
- Rejects empty data and data larger than `MAX_COVER_BYTES = 8 * 1024 * 1024`
  (8 MiB, `src/library.rs:352`).
- `cover_extension` (`src/library.rs:386-399`) chooses the extension from
  `picture.mime_type()` first (`image/png` → `png`, `image/webp` → `webp`),
  then from magic bytes (PNG signature → `png`, `RIFF` + `WEBP` at bytes
  8..12 → `webp`), otherwise `jpg`.
- Writes the raw bytes to `<cache_dir>/covers/<track_id>.<ext>` and stores that
  path in `Track.cover_path`. On rescan it skips the write when a cached file of
  the same non-zero length already exists (`src/library.rs:410-416`); this is a
  size check, not a content hash. If no picture is found,
  `previous.cover_path` is preserved (`src/library.rs:490`).

`src/id3.rs` is a self-contained ID3v1 / ID3v2.2–2.4 parser that complements
`lofty` with direct access to `APIC`/`PIC`, `USLT`, `POPM` and raw frames:

- `id3::read_file` (`src/id3.rs:426-468`) reads at most the leading
  `HEADER_PROBE_BYTES = 256 * 1024` bytes plus the trailing 128 bytes, so
  scanning stays O(1) in file size. If the header's syncsafe size says the
  ID3v2 tag is larger than the probe, it re-reads up to `10 + size` bytes so
  large embedded artwork is not truncated. ID3v2 is preferred; ID3v1
  (`parse_id3v1`, `src/id3.rs:390-419`) is the fallback and has no cover or
  lyrics fields.
- `parse_id3v2` (`src/id3.rs:206-275`) and `apply_frame` (`src/id3.rs:277-369`)
  handle `APIC` (v2.3/v2.4: NUL-terminated MIME string) and `PIC` (v2.2:
  3-byte MIME string), skip the picture-type byte and the encoding-dependent
  description terminator (2 bytes for UTF-16 encodings `1`/`2`, 1 byte
  otherwise), and store `CoverArt { mime_type, data }` in `Id3Tag.cover`
  (`src/id3.rs:29-32`, `316-349`).
- `library::read_track` calls `crate::id3::read_file` only for `USLT` lyrics
  and `POPM` ratings (`src/library.rs:467-469`); embedded covers come from
  `lofty`, not from `Id3Tag.cover`.

### Embedded lyrics and `.lrc` sidecars

`library::read_track` resolves `Track.lyrics` (`src/library.rs:454`,
`466-468`, `486-488`):

1. `lofty` `ItemKey::Lyrics`, then `ItemKey::UnsyncLyrics` (via `first_string`,
   which trims whitespace), falling back to `src/id3.rs` `USLT` / `ULT` text
   (`apply_frame`, `src/id3.rs:297-306`), which decodes the frame's text
   encoding and strips leading NULs.
2. `library::lrc_sidecar` (`src/library.rs:354-364`): `<stem>.lrc` in the same
   directory as the audio file, read with `std::fs::read`, decoded with
   `String::from_utf8_lossy` and stripped of a leading UTF-8 BOM (`\u{FEFF}`);
   a missing file yields an empty string.
3. `library::choose_lyrics(tag_lyrics, &sidecar)` (`src/library.rs:366-384`)
   returns `Option<String>`: an empty sidecar yields the tag; no tag yields
   the sidecar; when both are present, the sidecar wins if it is synced
   (`web::parse_lrc(sidecar).len() >= 2`) and the tag is not, or if
   `sidecar.len() >= tag.len()`; otherwise the tag wins. "Synced" here means at
   least two timestamped lines were parsed by `web::parse_lrc` (§5).
4. If neither tag nor sidecar yields lyrics, `previous.lyrics` from the
   existing `Track` is kept (`src/library.rs:486-488`); a web-fetched or
   otherwise stored lyric is not wiped by a rescan that finds no local source.

`scan_folders` (`src/library.rs:527-578`) applies this resolution to every
audio file found by `collect_audio` (`src/library.rs:843-867`, depth ≤ 12,
≤ 100,000 files, symlinks skipped). Sidecars are read but never moved by
`organize_preview`.

### Display of local and downloaded art (desktop)

`app::cover_texture` (`src/app.rs:1492-1532`) is called from
`app::now_playing_view` (`src/app.rs:2003-2022`):

- When `track.cover_path` is `Some`, `web::cached_cover_exists(&track.id)` is
  tried first, then `track.cover_path` itself; the bytes are decoded with
  `image::load_from_memory` and converted to RGBA.
- Images wider or taller than 1024 px are rejected, as are unreadable or
  undecodable files; the track ID is added to `missing_covers`
  (`src/app.rs:1503-1515`) so the UI does not retry every frame. `poll_web`
  removes the ID from `missing_covers` when a new cover arrives
  (`src/app.rs:1441`).
- Textures are keyed `cover-<track_id>` and cached in `covers`
  (`src/app.rs:1518-1530`), capped at 128 entries; eviction calls
  `ctx.forget_image` to bound VRAM (~20 MB).
- The cover is drawn at `max_size(140.0)` in the Now Playing card; when absent,
  a 🦒 placeholder label is drawn instead. The track table has no cover column.

## 2. Web providers (desktop only)

All HTTP goes through `src/web.rs` using a shared `OnceLock<ureq::Agent>` from
`web::agent` (`src/web.rs:23-37`) configured with `rustls` + `ring`
(no OpenSSL), `timeout_global(Some(REQUEST_TIMEOUT))` and
`USER_AGENT = "SoundGiraffe/0.1 (https://github.com/nihilus/SoundGiraffe)"`
(`src/web.rs:15`). `web::url_encode` (`src/web.rs:63-75`) keeps RFC 3986
unreserved bytes, encodes spaces as `+`, and percent-encodes other UTF-8 bytes
in uppercase hex.

### Cover art: `web::fetch_cover` (`src/web.rs:122-187`)

Before any network access it calls `cached_cover_exists(track_id)`
(`src/web.rs:97-106`), which probes `<cache_dir>/webcovers/<id>.jpg`, `.png`
and `.webp`. It then builds `term = url_encode(&format!("{artist} {album}").trim())`
and returns `Err("no artist/album to search")` if empty, then tries these
providers in order:

| Order | Provider | Request | Field used |
| --- | --- | --- | --- |
| 1 | iTunes Search API | `https://itunes.apple.com/search?term={term}&entity=album&limit=1` | `results[0].artworkUrl100`, with `100x100bb` replaced by `600x600bb` |
| 2 | MusicBrainz + Cover Art Archive (release) | `https://musicbrainz.org/ws/2/release/?query=release:{url_encode(album)}%20AND%20artist:{url_encode(artist)}&fmt=json&limit=1`, then `https://coverartarchive.org/release/{mbid}/front-500` | `releases[0].id` → front-500 image |
| 3 | Cover Art Archive (release group) | `https://coverartarchive.org/release-group/{rgid}/front-500` | `releases[0].release-group.id` when no release image succeeded |

`web::download_image` (`src/web.rs:189-199`) fetches the image via
`get_bounded(url, MAX_IMAGE_BYTES)` and validates magic bytes with
`web::looks_like_image` (`src/web.rs:201-205`) — PNG signature, JPEG
`FF D8 FF`, or `RIFF` + `WEBP` at bytes 8..12 — before writing it to
`<cache_dir>/webcovers/<track_id>.jpg`. There is no `Content-Type` check and
the filename extension is always `jpg` even when the bytes are PNG or WebP;
GIF and HTML error pages are rejected. Errors from all attempts are collected
and joined with `"; "` in the returned `Err`.

### Lyrics: `web::fetch_lyrics` (`src/web.rs:208-269`)

It first returns `<cache_dir>/lyrics/<track_id>.txt` via `cached_string`
(`src/web.rs:83-86`) if the file is non-empty after trimming. It requires
non-empty `artist` and `title`, otherwise returns
`Err("artist and title are needed to look up lyrics")` without network access.
Then:

| Order | Provider | Request | Field used |
| --- | --- | --- | --- |
| 1 | LRCLIB | `https://lrclib.net/api/get?artist_name={artist}&track_name={title}`, plus `&album_name={album}` when album is non-empty and `&duration={duration_secs}` when > 0 | `syncedLyrics`, else `plainLyrics` |
| 2 | lyrics.ovh | `https://api.lyrics.ovh/v1/{artist}/{title}` | `lyrics` |

The first non-empty text is cached verbatim with `store_string`
(`src/web.rs:88-95`) and returned; failures are joined with `"; "`. `duration_secs`
is passed from `maybe_fetch_art_and_lyrics` as
`(track.duration_ms / 1000) as u32` (`src/app.rs:1398`).

### Bounded requests

Defined at `src/web.rs:16-18` and enforced by `web::get_bounded`
(`src/web.rs:39-51`), which reads `limit + 1` bytes and fails with
`"{url}: response exceeds {limit} bytes"` when the body is too large:

| Constant | Value | Applies to |
| --- | --- | --- |
| `REQUEST_TIMEOUT` | 12 s (`timeout_global`) | Every request from the shared agent |
| `MAX_JSON_BYTES` | 2 MiB (`2 * 1024 * 1024`) | `get_json` / `get_json_bounded` (`src/web.rs:53-61`) |
| `MAX_IMAGE_BYTES` | 8 MiB (`8 * 1024 * 1024`) | `download_image` |

A worst-case cover lookup is up to five sequential requests (iTunes JSON +
image, MusicBrainz JSON, Cover Art Archive release image, Cover Art Archive
release-group image), i.e. up to ~60 s of timeout budget; a lyrics lookup is
up to two requests (~24 s). Because each lookup runs on its own thread (see
§4), neither blocks the UI or audio thread.

## 3. Cache locations

`paths::cache_dir` (`src/paths.rs:60-73`) resolves the base directory. There is
no `SG_CACHE_DIR` override; `SG_CONFIG_DIR` overrides config only, and affects
the cache only via the last-resort `<config_dir>/cache` fallback.

| Platform | Base cache dir | Source |
| --- | --- | --- |
| Linux / BSD | `$XDG_CACHE_HOME/soundgiraffe`, else `$HOME/.cache/soundgiraffe` | `src/paths.rs:60-73` |
| Windows | `%LOCALAPPDATA%\soundgiraffe`, else `%APPDATA%\soundgiraffe`, else `$HOME/.cache/soundgiraffe`, else `<config_dir>/cache` | `src/paths.rs:61-72` |
| macOS | `$XDG_CACHE_HOME/soundgiraffe`, else `$HOME/.cache/soundgiraffe`, else `<config_dir>/cache` | `src/paths.rs:60-72` |
| Any, when no base env var is set | `<config_dir>/cache` | `src/paths.rs:71` |

**macOS caveat:** `~/Library/Caches/soundgiraffe` is **not** used on macOS.
`cache_dir()` treats macOS like the XDG platforms, so the native location is
`~/.cache/soundgiraffe` unless `XDG_CACHE_HOME` is set. See
`docs/CROSS-PLATFORM.md` ("macOS cache location").

Subdirectories under `<cache_dir>` (all keyed by `<track_id>`, from
`web::cache_path` at `src/web.rs:77-81` and `library::save_cover` at
`src/library.rs:408-409`):

| Subdir | Files | Written by |
| --- | --- | --- |
| `covers/` | `<track_id>.{png,webp,jpg}` — embedded tag pictures | `library::save_cover` (`src/library.rs:408-418`) |
| `webcovers/` | `<track_id>.{jpg,png,webp}` — downloaded web art (`fetch_cover` always writes `.jpg`, even for PNG/WebP bytes) | `web::download_image` |
| `lyrics/` | `<track_id>.txt` — downloaded lyrics text | `web::store_string` |

There is no TTL, no automatic invalidation and no disk-size bound; per-track
cache removal is available through `web::clear_cover_cache` and
`web::clear_lyrics_cache` (§6), and the desktop **Fetch Art & Lyrics** button
calls them before re-fetching. `store_string` ignores write errors; `save_cover`
returns `None` on write failure; `download_image` returns `Err` on write
failure, which `fetch_cover` collects while trying the next provider.

## 4. Fetch trigger and the Offline / Fetch toggle

`app::play_id` (`src/app.rs:1200`) calls `app::maybe_fetch_art_and_lyrics`
(`src/app.rs:1368-1406`) only after `audio.play(MediaSource::File(...))`
succeeds (`src/app.rs:1236`):

- With `force == false`, if `!self.settings.fetch_art_and_lyrics`, it returns
  immediately (offline behaviour for web services; local tags, `.lrc` sidecars
  and already-cached files still work).
- With `force == true` (the **Fetch Art & Lyrics** button), it clears the
  track's web cover and lyrics cache files, drops `missing_covers` and the
  cached cover texture, and bypasses the `fetch_art_and_lyrics` toggle so both
  lookups are attempted again (`src/app.rs:1369-1377`).
- Cover lookup is spawned when `force` is set, or when `track.cover_path` is
  `None`/points to a missing file **and**
  `web::cached_cover_exists(&track.id).is_none()`.
- Lyrics lookup is spawned when `force` is set or when
  `track.lyrics.trim().is_empty()`.
- Each lookup runs in `std::thread::spawn` and sends `WebResult::Cover(id,
  Result<PathBuf, String>)` or `WebResult::Lyrics(id, Result<String, String>)`
  (`src/app.rs:265-272`) on `web_tx`. `app::poll_web` (`src/app.rs:1427-1450`),
  called once per frame in `update` (`src/app.rs:5945`), applies `Ok` results
  to the `Library`, sets `dirty` so `persist_library()` writes `library.json`,
  and on cover success drops the GPU texture and `missing_covers` entry
  (`src/app.rs:1435-1442`). `Err` results are discarded silently
  (`WebResult::Cover(_, Err(_)) => {}`, `WebResult::Lyrics(_, Err(_)) => {}`;
  `src/app.rs:1443`, `1450`); no error is written to `status` or `log`.

### Settings UI

`app::settings_view` (`src/app.rs:3430-3436`), in the "Library & Web Services"
card:

- **Fetch cover art & lyrics from web services** → `settings.fetch_art_and_lyrics`
  (default `true`, `src/settings.rs:50`). Unchecking this is the offline
  switch: no automatic web provider is contacted, and local embedded/`lrc` data
  continues to work. The per-track **Fetch Art & Lyrics** button still forces a
  lookup.
- **Show lyrics panel** → `settings.show_lyrics` (default `true`,
  `src/settings.rs:49`), controlling the lyrics card in `now_playing_view`
  (`src/app.rs:2083-2123`, including the **Fetch Art & Lyrics** button). It
  does not disable automatic fetching.

There is no separate "Offline" mode and no per-provider toggle. Settings live
in `<config_dir>/settings.txt` (or `$SG_SETTINGS`; `settings::path_from_env`,
`src/settings.rs:231-236`) with keys `fetch_art_and_lyrics` and `show_lyrics`
(`src/settings.rs:108-109`, `184-185`). Note that the fetch checkbox is not
wrapped in `.changed() { self.persist_settings(); }`, so toggling it is saved
on exit (`app::on_exit`, `src/app.rs:5984`) or when another setting triggers a
save; setting `fetch_art_and_lyrics	0` in `settings.txt` makes offline
behaviour persistent immediately.

### Android

The Android client has local embedded artwork and on-demand LRCLIB lyrics, but
no web cover lookup, no lyrics.ovh fallback, no automatic lyric fetch and no
synced-line highlight:

- `android/app/src/main/java/com/soundgiraffe/app/data/LibraryRepository.kt`
  builds its track list from `MediaStore.Audio.Media` (`loadLocalTracks`,
  `:123-173`), and `applySyncPayload` (`:336-347`) merges ratings, playlists,
  radio, favorites and the first skin palette from sync.
- Artwork: `loadEmbeddedArtwork` (`:30-52`) uses
  `MediaMetadataRetriever.embeddedPicture` on the current track's content URI,
  rejects empty payloads or payloads over `MAX_ARTWORK_BYTES` (8 MiB, `:390`),
  decodes with `BitmapFactory`, and caches up to `ARTWORK_CACHE_CAP = 8`
  decoded bitmaps in an access-ordered `LinkedHashMap` keyed by URI. There is
  no fallback to web artwork and no display of desktop `cover_path`.
- Lyrics: `fetchLyrics` (`:54-86`) requires non-empty artist and title, uses a
  `SharedPreferences` cache keyed by lowercased `artist|title` (JSON under
  `lyrics_cache`, capped at `LYRICS_CACHE_CAP = 32` entries, `:101-121`,
  `:392`), and requests
  `https://lrclib.net/api/get?artist_name=…&track_name=…` with optional
  `album_name` and `duration`. It uses an 8 s connect / 15 s read timeout,
  reads at most `MAX_LYRICS_RESPONSE_BYTES` (512 KiB, `:391`), and takes
  `syncedLyrics` or else `plainLyrics`. Failures return `null`; there is no
  lyrics.ovh fallback and the cache has no TTL.
- `GET /api/v1/library` (`src/sync.rs`) serialises full desktop `Track`
  objects including `lyrics` and `cover_path`, but
  `android/app/src/main/java/com/soundgiraffe/app/data/SyncClient.kt:107-123`
  maps only `id`, `title`, `artist`, `album`, `genre`, `year`, `duration_ms`,
  `rating`, `play_count` and `path`; `cover_path` points at a desktop file and
  `lyrics` is ignored, so neither is transferred by sync.
- `android/app/src/main/java/com/soundgiraffe/app/ui/screens/NowPlayingScreen.kt`
  loads embedded art in a `produceState` (`:96-105`) and shows it in a 180 dp
  frame or a music-note placeholder (`:135-162`). The `LYRICS` card (`:250-327`)
  has a **Fetch Lyrics** button (`:265-292`) that calls `fetchLyrics`; while
  loading it shows "Searching LRCLIB…", on failure "No lyrics found for this
  track.", with no track "Start playing a track to see lyrics here.", and
  otherwise "No lyrics loaded for “<title>”. Tap Fetch Lyrics to search
  LRCLIB." Fetched lyrics are stripped of LRC tags/timestamps by
  `stripLrcTimestamps` (`:67-72`) and shown as plain text with no timed line
  highlight. Lyrics state resets on track change (`:114-118`). The LCD title
  panel (`LcdTitlePanel`, `:331-339`) shows title, artist and album.
- `android/app/src/main/java/com/soundgiraffe/app/data/Models.kt:3-15`, `65-74`:
  neither `Track` nor `NowPlayingState` has a lyrics or cover field; artwork and
  lyrics are loaded from the current URI/metadata and kept in screen or
  repository state.

## 5. LRC timestamp parsing and active line highlight

`src/web.rs` provides two ways to consume LRC text (both strip a leading UTF-8
BOM `\u{FEFF}`):

- `web::plain_lyrics` (`src/web.rs:272-288`) strips every leading `[...]` block
  per line — metadata tags such as `[ar:...]` / `[ti:...]` and timestamps such
  as `[00:01.20]`, including multiple tags on one line like
  `[00:03.00][00:05.00]Second line` — drops empty lines and joins the rest with
  `\n`. Untimed plain lines are kept.
- `web::parse_lrc` (`src/web.rs:328-353`) returns `Vec<(u64, String)>` of
  `(timestamp_ms, text)` pairs sorted by timestamp. For each line it repeatedly
  strips leading `[...]` tags and passes each tag to `parse_lrc_timestamp`
  (`src/web.rs:297-325`): `[mm:ss.xx]` or `[hh:mm:ss.xxx]` with ASCII-digit
  fields, 0–3 fractional digits (scaled to milliseconds by `10^(3 - len)`),
  combined with saturating arithmetic to milliseconds. Non-numeric tags
  (`[ar:...]`, `[offset:...]`) are ignored; a line with multiple valid
  timestamps emits one `(ms, text)` entry per timestamp; lines without a valid
  timestamp or with empty text emit nothing. `tests/cover_lyrics.rs` and
  `tests/lyrics_highlight.rs` cover BOMs, `[hh:mm:ss.xxx]`, multi-stamp lines,
  unsorted input and plain text.
- `web::active_lyric_line(lines: &[(u64, String)], position_ms: u64) ->
  Option<usize>` (`src/web.rs:356-369`) returns the index of the last entry
  whose timestamp is `<= position_ms`, breaking timestamp ties by the higher
  index, or `None` if no line has started yet.

`library::choose_lyrics` (`src/library.rs:366-384`) uses
`parse_lrc(...).len() >= 2` as its "synced lyrics" test when choosing between
an embedded tag and a `.lrc` sidecar.

**UI status:** `app::now_playing_view` (`src/app.rs:2083-2123`) calls
`web::parse_lrc` on `track.lyrics` and highlights the line returned by
`web::active_lyric_line(&lines, np.position_ms)` in bold accent colour; lines
without timestamps fall back to `web::plain_lyrics(&lyrics)` in plain text.
The card has a **Fetch Art & Lyrics** button and an empty-state message
pointing to automatic fetching and that button, wrapped in a `ScrollArea` with
`max_height(360.0)`; it does not auto-scroll to the active line. Android strips
LRC timestamps for plain display and does not implement synced highlighting.

## 6. Troubleshooting

| Symptom | Cause and check |
| --- | --- |
| No cover on a track | Check `Track.cover_path` in `<config_dir>/library.json` and whether that file exists; `cover_texture` (`src/app.rs:1492-1532`) rejects unreadable/undecodable images and images over 1024×1024 and records the ID in `missing_covers` for the session. `save_cover` skips pictures > 8 MiB; `download_image` accepts only PNG/JPEG/WebP magic bytes. Missing artist/album makes `fetch_cover` fail with `"no artist/album to search"`. Use **Fetch Art & Lyrics** in Now Playing to clear the web cache and retry. |
| No lyrics on a track | `fetch_lyrics` requires non-empty artist and title. Embedded `USLT`/`lofty` lyrics, `<stem>.lrc` (via `choose_lyrics`) and cached `<cache_dir>/lyrics/<id>.txt` take precedence; a non-empty cached file short-circuits the lookup even if stale. Lyrics panel visibility is controlled by `show_lyrics` (`src/app.rs:2083`). Use **Fetch Art & Lyrics** (inside the lyrics card) to clear the cached lyrics and refetch. |
| Network blocked / offline | Desktop lookups fail silently: `poll_web` discards `Err` results (`src/app.rs:1443`, `1450`), and each provider can wait up to 12 s. With no network, a cover attempt can spend up to ~60 s and a lyrics attempt up to ~24 s on background threads. Uncheck "Fetch cover art & lyrics from web services" (or set `fetch_art_and_lyrics	0` in `settings.txt`) to stop automatic attempts; local tags and `.lrc` files still work. **Fetch Art & Lyrics** still forces a fetch even when that toggle is unchecked. `ureq` uses the bundled `webpki-roots` trust store (`rustls-webpki-roots` in `Cargo.toml`), so TLS interception with a private CA or a blocked proxy can make all providers fail. Android only contacts LRCLIB after the user presses **Fetch Lyrics** (8 s connect / 15 s read timeout); a failure shows "No lyrics found for this track." |
| Android shows music-note placeholder and no lyrics | Expected when the file has no embedded picture (Android has no web cover lookup) and no lyrics have been fetched yet: the `LYRICS` card stays empty until **Fetch Lyrics** is tapped, which searches LRCLIB by artist/title and caches results in `SharedPreferences`. There is no automatic fetch, no lyrics.ovh fallback and no synced-line highlight; failed lookups show "No lyrics found for this track." |
| Stale or wrong downloaded art/lyrics | There is no TTL or automatic invalidation while `<cache_dir>/webcovers/<id>.*` or `<cache_dir>/lyrics/<id>.txt` exists; downloaded lyrics are also copied into `Track.lyrics` in `library.json`. Use **Fetch Art & Lyrics** or the cache-clearing API below, or remove the cache files. |

### Clearing the cache

`src/web.rs` exposes two per-track cache-clearing helpers (used by
`tests/cover_lyrics.rs::cache_read_and_clear_helpers_use_temp_cache_home`):

- `web::clear_cover_cache(track_id)` (`src/web.rs:109-113`) removes
  `<cache_dir>/webcovers/<track_id>.{jpg,png,webp}`.
- `web::clear_lyrics_cache(track_id)` (`src/web.rs:116-118`) removes
  `<cache_dir>/lyrics/<track_id>.txt`.

Both return `()` and ignore `std::fs::remove_file` errors, so a missing file is
not an error. The desktop Now Playing lyrics card has a **Fetch Art & Lyrics**
button that calls `maybe_fetch_art_and_lyrics(track, true)`
(`src/app.rs:2087-2091`), which invokes both helpers for the current track,
drops the cached texture/`missing_covers` entry, and forces both lookups even
when automatic fetching is off. The sync HTTP API (`/api/v1/*` in
`src/sync.rs`) has no cache-clearing endpoint. After a clear, the next
`play_id` → `maybe_fetch_art_and_lyrics` will re-fetch the cover (if
`Track.cover_path` is missing/unreadable) or lyrics (if `Track.lyrics` is
empty).

To clear everything at once, stop the app and remove the cache directories
directly under `<cache_dir>`:

```sh
# Linux / BSD (or macOS with default XDG layout)
rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/soundgiraffe/webcovers" \
       "${XDG_CACHE_HOME:-$HOME/.cache}/soundgiraffe/lyrics"

# Windows (PowerShell)
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\soundgiraffe\webcovers", `
                            "$env:LOCALAPPDATA\soundgiraffe\lyrics"
```

- Deleting only `webcovers/` forces `web::fetch_cover` to query the providers
  on the next play. `covers/` holds extracted embedded pictures, which
  `library::scan_folders` / `save_cover` regenerate from the tags on the next
  scan; remove `covers/` only if extracted art is corrupted.
- Deleting `lyrics/` alone is not enough if `library.json` still contains
  `Track.lyrics`: `maybe_fetch_art_and_lyrics` only fetches automatically when
  `track.lyrics.trim().is_empty()`. Use **Fetch Art & Lyrics** to clear the
  cache and force a refetch, or clear the `lyrics` field in
  `<config_dir>/library.json` (or remove the entry and rescan, noting that
  embedded tags and `.lrc` sidecars will then repopulate it).
- Android has no cache-clear UI. Its LRCLIB results live in the app's
  `soundgiraffe` `SharedPreferences` under `lyrics_cache`; clear app data or
  remove that preference key to reset it.
- A successful `WebResult::Cover` clears `missing_covers` and drops the cached
  GPU texture for that track; because `missing_covers` is in-memory only,
  restarting the app also resets it.
