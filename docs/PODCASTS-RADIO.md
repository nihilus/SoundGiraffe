# Internet Radio and Podcasts

This document describes the internet radio and podcast features implemented in
the desktop application (`src/radio.rs`, `src/podcasts.rs`, `src/audio.rs`,
`src/app.rs`, `src/web.rs`, `src/sync.rs`) and the Android companion
(`android/app/src/main/java/com/soundgiraffe/app/ui/screens/RadioScreen.kt`,
`ui/PlayerConnection.kt`, `ui/screens/SyncScreen.kt`, `data/LibraryRepository.kt`,
`data/SyncClient.kt`, `playback/PlaybackService.kt`).

## Default station list

### Desktop

`RadioLibrary::with_defaults()` ships 10 HTTPS stations and marks the first 4
as favorites. Duplicate URLs are removed before saving. `Station::new()` sets
`bitrate = 0` and leaves `codec`, `homepage` and `favicon` empty; the station
`id` is the 16-digit hex FNV-1a hash of the normalized stream URL
(`crate::library::track_id`).

| Name | Stream URL | Genre | Country |
| --- | --- | --- | --- |
| SomaFM Groove Salad | `https://ice1.somafm.com/groovesalad-128-mp3` | Ambient / Downtempo | US |
| SomaFM Drone Zone | `https://ice1.somafm.com/dronezone-128-mp3` | Ambient | US |
| SomaFM Indie Pop Rocks | `https://ice1.somafm.com/indiepop-128-mp3` | Indie Pop | US |
| Radio Paradise | `https://stream.radioparadise.com/mp3-192` | Eclectic Rock | US |
| Radio Paradise Mellow | `https://stream.radioparadise.com/mellow-192` | Mellow | US |
| Jazz24 (KNKX) | `https://live.wostreaming.net/direct/knkx-jazz24-ibc1` | Jazz | US |
| BBC Radio 6 Music | `https://stream.live.vc.bbcmedia.co.uk/bbc_6music` | Alternative | GB |
| FIP | `https://icecast.radiofrance.fr/fip-midfi.mp3` | Eclectic | FR |
| NTS Radio 1 | `https://stream-relay-geo.ntslive.net/stream` | Eclectic | GB |
| Classic FM | `https://stream-media.creativez.co.uk/classicfm/classicfmmp3` | Classical | GB |

### Android

`LibraryRepository.defaultStations()` defines 6 default stations rooted at the
same URLs (SomaFM Groove Salad, SomaFM Drone Zone, Radio Paradise, Jazz24, FIP,
NTS Radio 1) with IDs computed by `stableId(url)` (un-padded hex FNV-1a). On
first run the list is written to `SharedPreferences` under the `radio` key.
`RadioStation` has six fields `(id, name, url, genre, country, bitrate)`, of
which only `bitrate` has a default; `defaultStations()` passes four positional
arguments, so the seeded entries do not match the data class definition in
`Models.kt`.

## Local stations and favorites

- **Desktop storage:** `<config_dir>/radio.json`, containing pretty JSON with
  `stations` (`Vec<Station>`) and `favorites` (`Vec<String>` of station IDs).
  `<config_dir>` is `$SG_CONFIG_DIR`, or the platform config dir
  (`~/.config/soundgiraffe` on Linux, `%APPDATA%\soundgiraffe` on Windows,
  `~/Library/Application Support/soundgiraffe` on macOS). A missing or
  malformed file falls back to `RadioLibrary::with_defaults()`.
- **Operations:** `add()` deduplicates by URL; `remove(id)` deletes the station
  and its favorite entry; `toggle_favorite(id)` and `is_favorite(id)` manage
  stars; `station(id)` looks up by ID. Changes are persisted immediately via
  `persist_radio()` and on shutdown.
- **Desktop UI (Web Radio view):** station name and genre/tag inputs,
  **Radio Browser** search, a **Favorites** checkbox, and **+ Add Station**
  (name, HTTP(S) URL, genre). Each row shows star, play/pause, name, genre,
  country, bitrate (when > 0), **Save** (adds a search result to the local
  library) and **✕** (removes). Playing a station sets `NowPlaying` with
  `source = "radio"`, `title` = station name, `artist` = genre or
  `"Web Radio"`, `album` = country, and `duration_ms = 0`. When a non-empty
  live ICY `StreamTitle` arrives, the app replaces `title` with the stream
  title and sets `artist` to the station name.
- **Android UI (`RadioScreen`):** station name and genre/tag text fields,
  **Search**, **All stations** / **Favorites** filter chips, **Add station**
  dialog (name, `http://` or `https://` URL, genre, country; custom ID
  `custom:<8 chars of UUID>`), star toggle, Add for search results, Delete and
  Play per row. Rows display name and a `genre · country · <bitrate> kbps`
  subtitle (bitrate shown only when > 0). Stations and favorites
  (`radio_favorites` string set) are kept in the `soundgiraffe`
  `SharedPreferences` file. Playback goes through `playStation()` →
  `MediaController.setMediaItem()` / `prepare()` / `play()` with a `MediaItem`
  whose URI is the station URL and whose metadata carries name, genre (or
  `"Web Radio"`) and country. The same stations are exposed in the Media3
  browse tree under `radio` and in the Android Auto radio screen.

## Radio Browser directory search

Both clients query `https://de1.api.radio-browser.info/json/stations/search`
with `hidebroken=true`, `order=votes`, `reverse=true` and a `limit`:

| Client | Filters | Limit | Transport |
| --- | --- | --- | --- |
| Desktop `radio::search_directory` | `name`, `tag`, `countrycode` (all URL-encoded) | clamped to 1..=100; GUI passes 40 | shared `ureq` agent, 12 s global timeout, 4 MiB JSON response bound |
| Android `LibraryRepository.radioBrowserSearch` | `name`, `tag` (URL-encoded) | fixed 40 | `HttpURLConnection`, 10 s connect / 15 s read timeout, `User-Agent: SoundGiraffe/0.1` |

Results are ordered by votes descending. `station_from_json()` prefers
`url_resolved` and falls back to `url`; it maps `name`, `tags` → `genre`,
`country`, `bitrate`, `codec`, `homepage` and `favicon`. Android's parser
keeps `id`, `name`, `url` (resolved or raw, `http` prefix required), `genre`,
`country` and `bitrate`. Desktop runs the search on a background thread and
reports the result count or error; Android uses a coroutine with a busy state
and error banner. There is no Radio Browser server discovery or failover, and
the desktop GUI does not expose a country-code field even though the library
function supports it.

## Icecast / Shoutcast ICY metadata probing and live StreamTitle

`radio::probe_stream_metadata(url)` issues a GET through the shared agent and
collects the lowercase header names `icy-name`, `icy-description`, `icy-genre`,
`icy-br` and `content-type`. If none of those are present, it retries once with
`Icy-MetaData: 1`, collects every header starting with `icy-`, and reads at
most 64 bytes of the body so the connection can finish cleanly. The returned
`(name, value)` pairs are sorted alphabetically. The audio body is otherwise
not read, and probed values are not automatically merged into a saved `Station`.
This probing is desktop-only and is a library function that the desktop GUI does
not invoke automatically; Android does not call `probe_stream_metadata`.

Live stream metadata is decoded separately during playback. `audio::open_stream()`
requests `Icy-MetaData: 1`; when the response carries an `icy-metaint` header in
`1..=65536`, the body is wrapped in `IcyMetadataReader`, which strips each inline
metadata block (length byte × 16, capped at `MAX_ICY_METADATA_BYTES` = 65,536
bytes) from the audio bytes and passes the block to `parse_stream_title`. The
parser handles `StreamTitle='…';`, NUL padding, missing/empty titles, and UTF-8
with a Latin-1 byte fallback, and writes the result into the shared
`AudioEngine::stream_title()` slot. `AudioEngine::play()` and `stop()` clear
that slot. On the desktop, the GUI update loop polls `stream_title()` and updates
radio `NowPlaying.title` (and sets `artist` to the station name) whenever a new
non-empty title appears.

## PLS / M3U8 stream URL resolution

- **Desktop `radio::resolve_playlist_url`**: triggered when the URL contains
  `.pls` (case-insensitive). Fetches up to 256 KiB, scans lines for `File1=`,
  and resolves relative targets against the directory of the playlist URL
  (absolute `http*` targets are used as-is). A playlist without `File1=` fails
  with `"PLS playlist contains no File1 entry"`. Non-PLS URLs are returned
  unchanged.
- **Desktop `audio::resolve_stream_url`**: used when opening a stream from
  `MediaSource::Stream`. If the URL contains `.m3u8` or `.pls`, fetches up to
  256 KiB, skips empty lines and `#` comments, takes the first stream URL, and
  resolves relative lines against the playlist URL's directory. Returns
  `"playlist contains no stream URL"` if none is found. This works for
  M3U/M3U8 playlists; it does **not** parse PLS key/value syntax, so a standard
  `.pls` file (`[playlist]`, `File1=…`) is only resolved correctly through
  `radio::resolve_playlist_url`, which `AudioEngine` does not call automatically.
- **Android:** no Kotlin playlist parser; station URLs are passed directly to
  Media3/ExoPlayer (which handles HLS/playlist URIs according to device codecs
  and Media3 configuration).

## Audio formats and playback pipeline

- **Desktop:** `AudioEngine` (`src/audio.rs`) opens each `MediaSource::Stream`
  through `open_stream()`, resolves the playlist URL with
  `resolve_stream_url()`, sends the GET with `Icy-MetaData: 1`, and wraps the
  response body in `IcyMetadataReader` when a valid `icy-metaint` is present
  (otherwise raw) before wrapping it in `SyncReader` (mutex-protected
  `Read + Send`) and `StreamReader` (`Read + Seek`), and feeds
  `BufReader<StreamReader>` to `rodio::Decoder` (symphonia backends).
  Live radio is read incrementally without buffering the whole stream.
  `StreamReader::seek` only accepts `SeekFrom::Current(0)` or
  `SeekFrom::Start(current_position)`; all other seeks return
  `Unsupported`, so seeking within a live stream is not possible and
  `total_duration()` is typically `None` for continuous streams.
  `rodio`/symphonia decodes **MP3, Ogg Vorbis/Opus, FLAC, AAC (ADTS/M4A) and
  WAV**; the format registry (`src/formats.rs`) also lists WMA, MP2, WavPack,
  Monkey's Audio, Musepack, DSD, AC-3, AMR, CAF, Speex, TAK and module/MIDI
  formats as tag-readable but not playable. Playback uses the same `MixerSource`
  chain as local files, so volume, preamp, equalizer, balance and crossfade
  settings apply, and `AudioEngine::poll()` advances the fading outgoing
  player once per GUI frame.
- **Android:** `PlaybackService` uses Media3 `ExoPlayer` in a
  `MediaLibrarySession`; radio stations become playable `MediaItem`s with URI
  and metadata. Android decoding depends on the device's available codecs.
  There is no Kotlin-side equalizer applied to streams through the desktop
  mixer settings; the `Equalizer` and `BassBoost` audio FX are attached to the
  `ExoPlayer` audio session.

## Podcast subscriptions and episode playback

- Subscriptions are stored as a pretty-printed JSON array of RSS feed URLs at
  `<config_dir>/podcasts.json` (`podcasts::feeds_file()`).
  `load_feeds()` returns an empty list for a missing or malformed file;
  `save_feeds()` creates parent directories as needed.
- `fetch_feed(url)` downloads at most 4 MiB (`MAX_FEED_BYTES`), strips a UTF-8
  BOM, and calls `parse_feed()`. The built-in parser has no XML dependency and
  handles `<channel>`, `<item>`, `<enclosure>`, `<title>`, `<pubDate>`,
  `<description>`, `<itunes:duration>`, CDATA sections, XML comments,
  namespaced elements (`itunes:`, `dc:`, `media:`), and named/numeric XML
  entities. Unterminated CDATA, comments or tags return an error.
- A `Feed` contains `title`, `url` (channel `<link>`, falling back to the
  request URL) and `episodes`. Each `Episode` has `title`, `url`, `published`,
  `description` and `duration_ms`. Episode URL priority is `<enclosure url>`
  or `<media:content url>`, then `<link>`, then an `http(s)` `<guid>`.
  `published` comes from `<pubDate>` or `<dc:date>`, `description` from
  `<description>`, `<summary>` or `<itunes:summary>`, and `duration_ms` from
  `<itunes:duration>` or `<duration>` parsed as seconds, `MM:SS` or `HH:MM:SS`.
  Items with neither a title nor a URL are ignored.
- **Desktop UI (Podcasts view):** **+ Add RSS Feed** subscribes by URL
  (requires an `http` prefix; duplicates are skipped); **Remove** deletes a
  subscription; **Refresh Feeds** fetches every subscribed URL and logs the
  feed title and episode count per feed; **Play episodes** fetches the feed,
  converts each episode into a `Station` with `name = episode.title`,
  `url = episode.url`, `genre = "Podcast"`, appends them to the radio library,
  persists `radio.json` and switches to the Web Radio view so the episodes can
  be played with the normal stream player. There is no separate podcast
  player, episode download, offline cache, playback-position memory or
  auto-refresh, and Android has no podcast subscription or episode UI.

## Android sync of radio stations and favorites

The desktop sync server (`src/sync.rs`, API v1) and Android `SyncClient`
exchange radio data over HTTP with `Authorization: Bearer <token>`:

- `GET /api/v1/library` returns `"radio"` (`radio.stations`) and
  `"radio_favorites"` (`radio.favorites`) alongside tracks, playlists, folders,
  now-playing state and skin palettes. `SyncClient.fetchLibrary()` reads the
  six-field `RadioStation` subset (`id`, `name`, `url`, `genre`, `country`,
  `bitrate`) and the favorite ID list. On **Connect** in `SyncScreen`,
  `LibraryRepository.applySyncPayload()` replaces local stations when the
  payload's `radio` is non-empty and replaces `radio_favorites` when
  `radioFavorites` is non-empty; empty arrays leave local data untouched.
  Deletions on one side therefore do not propagate to the other.
- `POST /api/v1/radio` takes
  `{"station": {"id", "name", "url", "genre", "country"}}`. The desktop
  validates a non-empty `name` and a `url` starting with `http` (otherwise
  `400`), preserves the supplied `id` or generates one from the URL,
  deduplicates by URL via `RadioLibrary::add()`, and saves `radio.json`.
- Android pushes stations in three places: `RadioScreen.addStation()` calls
  `SyncClient.pushStation()` automatically when both `sync_host` and
  `sync_token` are configured; `SyncScreen` has a **Stations** button and a
  **Push all** button that call `pushStation()` for every local station.
  Favorite toggles are stored only locally on Android and are **not** pushed
  to the desktop; the desktop pushes `radio_favorites` only as part of the
  `/library` snapshot.

## Limits and timeouts

| Area | Limit / timeout |
| --- | --- |
| Shared desktop HTTP agent (`src/web.rs`) | 12 s global timeout, rustls/ring TLS, `SoundGiraffe/0.1` user agent |
| Radio Browser search (desktop) | 4 MiB response bound; `limit` clamped to 1..=100 (GUI passes 40) |
| Radio Browser search (Android) | 10 s connect, 15 s read; `limit=40`; no response-size bound |
| ICY metadata probe | Shared 12 s agent; first request checks 5 headers, optional retry checks all `icy-*` headers and drains 64 body bytes; no response-body size bound |
| Live stream ICY metadata | `open_stream` sends `Icy-MetaData: 1`; `icy-metaint` accepted only in 1..=65536; each inline metadata block capped at 65,536 bytes (`MAX_ICY_METADATA_BYTES`); stripped from audio before decoding |
| PLS / M3U8 playlist fetch | 256 KiB body bound; first `File1=` / first non-comment URL only |
| Podcast RSS fetch | 4 MiB (`MAX_FEED_BYTES`) |
| Live stream body | Streamed incrementally with no size cap; inline ICY metadata blocks stripped; non-seekable (`SeekFrom::Current(0)` and equal `Start` only) |
| Sync server (`src/sync.rs`) | Bearer token auth, 1 MiB max request body, 8 concurrent connections, 10 s socket read/write timeouts, plain HTTP on LAN when enabled |
| Sync client (`SyncClient.kt`) | 8 s connect, 15 s read, `http://<host>:<port>/api/v1` (default port 4783) |
