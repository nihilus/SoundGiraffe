# Desktop ↔ Android sync

The desktop application can run an opt-in local HTTP server (`src/sync.rs`). The
entire HTTP API is Sync v1 (`API_VERSION = 1`, `SYNC_STATE_API_VERSION = 1`,
reported as `api_version: 1` by `GET /api/v1/ping`, `GET /api/v1/sync/state` and
the UDP discovery beacon), served under `/api/v1/*`. It lets the Android
companion app pull the library, playlists, radio stations, now-playing state and
skin palettes, and push ratings, play counts, playlist edits and radio stations
back. Sync v1 also adds `.sgpl` playlist exchange, bidirectional audio file
transfer (`/api/v1/files/<track_id>`), a full state snapshot
(`/api/v1/sync/state`), and a revision-based delta merge with last-write-wins
(LWW) conflict resolution (`/api/v1/sync/delta`).

## Wi-Fi is the recommended sync transport

**Wi-Fi/LAN is the primary and fastest transport.** With the desktop and Android
phone on the same network, the HTTP API on TCP port `4783` (default) carries the
full Sync v1 workflow: audio streaming and download/upload with `Range` resume,
`.sgpl` playlists, skins, radio stations, and bidirectional delta merges. Use
Wi-Fi/LAN for normal sync; the offline transports below are slower fallbacks.

**Discovery uses a token-free UDP beacon on port `4784`.** On a LAN bind, the
desktop listens for discovery probes on UDP `4784` (`DISCOVERY_PORT`) and replies
with `{"app":"SoundGiraffe","api_version":1,"port":<sync_port>}`, so **Find
Desktop on Wi-Fi** can fill in the host IP and port automatically. The
beacon never broadcasts the sync token: enter the token on Android (copied from
desktop **Settings → Android Sync Server**) and Android sends it as
`Authorization: Bearer <token>` on every HTTP request. The beacon runs only on
LAN binds, not loopback-only binds; allow UDP `4784` on the local network for
discovery, or enter host, port and token manually.

**Offline fallbacks.** Without a shared Wi-Fi/LAN, use USB folder bundles
(export/import a sync folder on a USB drive or shared storage), Bluetooth PAN
(IP connectivity carrying the same HTTP API), or Bluetooth SPP (RFCOMM
newline-delimited JSON with the same sync payloads). See
[BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) for the setup and limits of these
offline transports.

## Enabling the server

In the desktop GUI, open **Settings → Android Sync Server**:

- **Enable sync server**: starts/stops the server (off by default).
- **Port**: default `4783`.
- **Bind**: `127.0.0.1` by default, or `0.0.0.0` / `::` to allow LAN clients. `Settings::sync_bind_address()` returns the configured wildcard bind as-is; otherwise it returns `0.0.0.0` when sync is enabled and `127.0.0.1` when disabled. Changing the port or bind restarts the server.
- **Token**: password field with a **Generate** button. If sync is enabled with an empty token, `ensure_sync_token()` generates `sg-<16 hex>-<8 hex pid>` once and keeps it across restarts so paired clients do not lose access.

Headless server:

```sh
soundgiraffe --sync-serve --sync-token TOKEN [--bind 0.0.0.0] [--port 4783]
```

`--sync-serve` binds to `127.0.0.1` unless `--bind` is given, generates a token if none is configured or supplied, and prints `SoundGiraffe sync on <addr> token=<token>`. It runs until terminated.

The same settings are stored in `<config_dir>/settings.txt` as `sync_enabled`, `sync_port`, `sync_bind` and `sync_token`.

## Authentication and transport

- Every request — including `GET /api/v1/ping` — requires `Authorization: Bearer <sync_token>` (lowercase `bearer ` is also accepted). A missing or wrong token returns `401 Unauthorized` with `{"error": "unauthorized"}`. Tokens are compared in constant time.
- JSON responses use `application/json; charset=utf-8`, audio responses use the file's content type, and all responses send `Connection: close`. Status codes: `200`, `206`, `400`, `401`, `404`, `413`, `416`, `500`.
- JSON/metadata requests are limited to 1 MiB (`MAX_REQUEST_BYTES`); audio uploads to `/api/v1/files/<track_id>` are bounded at 128 MiB (`MAX_UPLOAD_BYTES`). The server allows 8 concurrent connections and uses 10-second socket read/write timeouts (30 seconds while streaming file bodies).
- The server speaks plain HTTP on the local network, so only enable LAN binding on a trusted network and keep the token private. Mutations write back to the library/radio files under `<config_dir>` and to audio files under `<config_dir>/synced`.

## Endpoints

All paths are prefixed with `/api/v1` and every endpoint below is Sync v1 (`api_version: 1`), including `/api/v1/sync/state`, `/api/v1/files/<track_id>` and `/api/v1/sync/delta`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/ping` | Health check: `{"ok": true, "app": "SoundGiraffe", "api_version": 1}` |
| `GET` | `/library` | Full v1 sync snapshot |
| `POST` | `/rating` | Set a track's rating |
| `POST` | `/playcount` | Increment a track's play count |
| `POST` | `/playlist` | Create or replace a static playlist |
| `DELETE` | `/playlist?id=<id>` | Delete a playlist |
| `POST` | `/radio` | Add or update a radio station |
| `POST` | `/nowplaying` | Push playback state |
| `GET` | `/skins` | List available skin palettes |
| `GET` | `/sync/state` | Sync v1 state snapshot (revisions, `.sgpl` playlists, file inventory) |
| `GET` | `/files/<track_id>` | Stream a library track's audio, with `Range` support |
| `POST` | `/files/<track_id>` | Upload audio and add/update the library track |
| `POST` | `/sync/delta` | LWW delta merge and fresh state |

### `GET /library`

Returns a single JSON object:

```json
{
  "tracks": [ /* Library tracks, including id, path, title, artist, album, genre,
                 year, duration_ms, rating, play_count, last_played, ... */ ],
  "playlists": [ /* id, name, track_ids, auto */ ],
  "folders": [ /* configured music folders */ ],
  "radio": [ /* id, name, url, genre, country, bitrate */ ],
  "radio_favorites": [ /* station ids */ ],
  "now_playing": { /* NowPlaying object, see below */ },
  "skins": [ /* SkinPalette objects */ ]
}
```

### `POST /rating`

Body: `{"id": "<track id>", "rating": 0..5}` (values above 5 are clamped to 5). Response: `{"ok": true, "id": "...", "rating": N}`. Unknown track id → `404`.

### `POST /playcount`

Body: `{"id": "<track id>", "delta": <non-negative int>}` (`delta` defaults to `1`); also updates `last_played`. Response: `{"ok": true, "id": "...", "play_count": N}`. Unknown track id → `404`.

### `POST /playlist`

Body: `{"name": "<name>", "track_ids": ["<id>", ...]}`. Updates an existing static playlist with the same name, or creates a new one. Autoplaylists are never overwritten. Response: `{"ok": true, "id": "...", "name": "...", "count": N}`. Empty name → `400`. Also writes the matching `<id>.sgpl` file and increments `playlist_revision`.

### `DELETE /playlist?id=<id>`

Deletes the playlist with the given `id`, removes `<id>.sgpl` and its metadata timestamp, and increments `playlist_revision`. Response: `{"ok": true}`. Unknown id → `404`.

### `POST /radio`

Body: `{"station": {"id": "...", "name": "...", "url": "http...", "genre": "...", "country": "..."}}`. `name` must be non-empty and `url` must start with `http`; `id` is optional (generated when omitted). Response: `{"ok": true, "station": {...}}`. Invalid station → `400`.

### `POST /nowplaying`

Body (a `NowPlaying` object):

```json
{
  "track_id": "...",
  "title": "...",
  "artist": "...",
  "album": "...",
  "position_ms": 0,
  "duration_ms": 0,
  "playing": true,
  "source": ""
}
```

Response: `{"ok": true}`. This state is then included in `/library`.

### `GET /skins`

Response: `{"skins": [{"name": "...", "palette": { ... }}, ...]}` with `SkinPalette` objects (the same palette fields as `.sgskin` files; see [SKINS.md](SKINS.md)).

## Sync v1 state and delta endpoints

### `GET /api/v1/sync/state`

Returns the full Sync v1 snapshot (`api_version: 1`):

```json
{
  "api_version": 1,
  "server_time_ms": 1700000000000,
  "library_revision": 0,
  "playlist_revision": 0,
  "tracks": [ /* Library tracks (id, path, title, artist, album, genre, year,
                  duration_ms, size_bytes, rating, play_count, last_played, ...) */ ],
  "playlists": [ /* SgplPlaylist objects, see below */ ],
  "radio": [ /* Radio stations */ ],
  "skins": [ /* {"name": "...", "palette": {...}} entries */ ],
  "files": [ /* {"track_id": "...", "size_bytes": N, "mtime_ms": N,
                  "available": true} */ ]
}
```

- **Revisions**: `library_revision` and `playlist_revision` are monotonically increasing counters sent as `base_library_revision` / `base_playlist_revision` on the next delta. `server_time_ms` gives the server clock in milliseconds since the epoch for reference.
- **Tracks and radio**: the same track and station objects as in `/library`. Radio favorites and `now_playing` are *not* part of the v1 state payload; clients that need them fall back to `GET /api/v1/library`.
- **Playlists**: each item is a full `.sgpl` playlist (`format: "sgpl"`, `version: 1`; see [SGPL.md](SGPL.md)) with `id`, `name`, `description`, `created_ms`, `modified_ms`, `mixing` (`MixingDirectives`: crossfade, normalization, EQ, gain, playback rate, shuffle seed, repeat mode, gapless), `rules` (`RuleSet` for autoplaylists, `null` for static playlists), `entries` (`SgplEntry` objects), `includes`, `tags` and `metadata` (`source: "desktop"`). Entries carry `track_id`, `path`, `title`, `artist`, `album`, `genre`, `duration_ms`, `rating`, `play_count`, per-track mixing overrides, `notes`, `mood`, `tags` and `custom`; the server fills `rating`, `play_count`, `notes`/`mood`/`tags` from genre and `custom` `year`/`last_played`/`lyrics` from the library track. Generating the state persists each playlist as `<config_dir>/playlists/<id>.sgpl`.
- **Skins**: `{"name", "palette"}` entries from built-in and installed skins (same palette fields as `/skins` and `.sgskin`; see [SKINS.md](SKINS.md)).
- **File inventory**: one `files` entry per library track with `track_id`, `size_bytes` and `mtime_ms` from filesystem metadata (falling back to `track.size_bytes`), plus `available` (`true` only if the path is an existing regular file). Clients use `size_bytes`/`mtime_ms` to decide which audio files to download.

### `GET /api/v1/files/<track_id>`

Streams the raw audio bytes for a library track. The `<track_id>` must be a safe segment (1–128 ASCII alphanumeric, `-` or `_`) and must exist in the loaded library: the request path is **never** used as a filesystem path, so traversal attempts and unknown IDs return `404 {"error": "track not found"}`. A library entry whose file is missing or not a regular file returns `404 {"error": "file not found"}`.

- `Content-Type` is derived from the file extension (`audio/mpeg`, `audio/wav`, `audio/flac`, `audio/ogg`, `audio/mp4`, `audio/aiff`, `audio/x-ms-wma`, otherwise `application/octet-stream`), with `Accept-Ranges: bytes`.
- Without `Range`, returns `200` and the whole file.
- With `Range: bytes=<start>-<end>`, `bytes=<start>-` or `bytes=-<suffix>`, returns `206 Partial Content` with `Content-Range: bytes <start>-<end>/<total>` and `Content-Length` for the slice. The end is clamped to `total - 1`.
- A malformed or multi-range header returns `400 {"error": "invalid range"}`; an unsatisfiable range returns `416 {"error": "range not satisfiable"}` with `Content-Range: bytes */<total>`.

Audio is streamed in 64 KiB chunks.

### `POST /api/v1/files/<track_id>`

Uploads raw audio bytes (no multipart wrapper, `Content-Type: application/octet-stream`) and adds or replaces the library track with that ID. Files are written to `<config_dir>/synced/<id>.<ext>`.

- `<track_id>` must be a safe segment (same rules as `GET`), otherwise `400 {"error": "invalid track id"}`.
- `Content-Length` is required; `Transfer-Encoding: chunked` is rejected with `400 {"error": "chunked upload unsupported"}`. Bodies over 128 MiB return `413 {"error": "upload too large"}`; incomplete bodies return `400 {"error": "incomplete upload"}`.
- Metadata headers (optional, percent-encoded UTF-8 where `%XX` decodes to a byte and `+` decodes to a space):
  - `X-SG-Ext`: file extension, 1–8 ASCII alphanumeric characters, lowercased; defaults to `mp3`. Invalid → `400 {"error": "invalid extension"}`.
  - `X-SG-Title`, `X-SG-Artist`, `X-SG-Album`, `X-SG-Genre`: override the corresponding track field when non-empty.
  - `X-SG-Year`: first four ASCII digits override the track year.
- After writing, the server reads embedded tags with `read_track`; if that fails it falls back to the filename stem as title, preserving the previous track's `rating`, `play_count`, `last_played`, `lyrics`, `comment` and `cover_path`. The uploaded metadata overrides take precedence over embedded tags. The track's `id` and `path` are set to the requested ID and saved file, `library.json` is saved, and `library_revision` is incremented.
- Response: `200 {"ok": true, "track": {...}}`. Filesystem errors return `500`.

### `POST /api/v1/sync/delta`

Merges a device's local changes using last-write-wins timestamps and returns the resulting v1 state. Request body:

```json
{
  "device_id": "android-uuid",
  "base_library_revision": 0,
  "base_playlist_revision": 0,
  "modified_ms": 1700000000000,
  "ratings": [{"track_id": "...", "rating": 4, "modified_ms": 1700000000000}],
  "play_counts": [{"track_id": "...", "delta": 1, "modified_ms": 1700000000000}],
  "playlists_upsert": [ /* SgplPlaylist objects, including modified_ms */ ],
  "playlists_delete": ["<playlist id>"],
  "stations_upsert": [ /* {"id", "name", "url", "genre", "country", ...} */ ]
}
```

- All fields except `modified_ms` default to empty/zero; `modified_ms` is the fallback timestamp (server clock when absent or `0`).
- **LWW merge**: the server keeps `metadata_timestamps` keyed by `rating:<track_id>`, `play_count:<track_id>`, `playlist:<id>` and `station:<id>`. A field is applied only when the incoming `modified_ms` is greater than or equal to the stored timestamp; strictly older changes are skipped and increment `conflicts`. For `playlists_upsert` the timestamp is `sgpl.modified_ms` (falling back to top-level `modified_ms`); `playlists_delete` and `stations_upsert` use top-level `modified_ms`.
- Ratings are clamped to `0..5`; `play_counts` add `delta` to the current count and refresh `last_played`.
- `playlists_upsert` items are normalized (`format: "sgpl"`, `version: 1` if missing), validated and stored as `<id>.sgpl`; `rules` are translated back into `AutoPlaylist` fields for the desktop library. `playlists_delete` removes the playlist, its `.sgpl` file and its timestamp. Stations require a non-empty `name` and a `url` starting with `http`, and are saved to `radio.json`. Invalid playlist/station/ID entries return `400` before any changes are applied; malformed JSON or `DeltaRequest` also returns `400`.
- Both `library_revision` and `playlist_revision` are incremented once per accepted delta. Response: `200 {"ok": true, "library_revision": N, "playlist_revision": N, "conflicts": N, "state": { ... }}`, where `conflicts` is an integer count and `state` is the same payload as `GET /api/v1/sync/state`.
- **Device log**: `SyncState.device_log` records per-device lines (`"<device_id>: ..."`) for each applied or conflicted rating, play count, playlist, station and delete, plus a summary `"<device_id>: base <library>/<playlist> applied <n> conflicts <m>"`. `device_id` is truncated to 64 characters, each line to 300 characters, and the log is capped at the newest 200 entries (`MAX_DEVICE_LOG`). The log is server-side diagnostic state; it is not included in the `/sync/state` or `/sync/delta` JSON payloads.

## Android full-sync workflow

In `android/app/src/main/java/com/soundgiraffe/app/ui/screens/SyncScreen.kt`, the **Full Sync (playlists + files + metadata)** button runs `performFullSync` on `Dispatchers.IO` through `SyncClient`. Unlike the v1 **Connect** and **Push to desktop** buttons, full sync transfers audio files and uses `.sgpl` playlists and the delta endpoint:

1. **Fetch state**: `GET /api/v1/sync/state`. Persist `library_revision`, `playlist_revision` and a stable UUID `device_id` in SharedPreferences. Parse `tracks`, `radio`, `skins` and `.sgpl` `playlists` (via `SgplCodec`, evaluating `rules` for autoplaylists). Radio favorites come from `radio_favorites` if present, otherwise from `GET /api/v1/library`. Build a `fileInfo` map from `files` (`size_bytes`, `mtime_ms`, `available`).
2. **Download audio**: for each track whose file is available, write to `<app external music dir>/<safeName(track.id)>.<extension>` (`context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)`). Download when the destination is missing, its size differs from `size_bytes`, or the server `mtime_ms` differs from the recorded `sync_file_mtime:<track_id>` preference. `SyncClient.downloadTrack` uses `GET /api/v1/files/<track_id>` with `Range: bytes=<offset>-` to resume partial files and restarts from zero on `416`. Each downloaded file is indexed with `MediaScannerConnection.scanFile` (with `ContentValues` for title, artist, album, year and duration on Android Q+), its local path/URI replaces the desktop path in the track record, and the synced `mtime_ms` values are stored in preferences.
3. **Apply metadata**: merge local playlists and server playlists by name, then `applySyncPayload` writes tracks, playlists, radio, favorites and skins into the app repository; playlists and radio stations are saved and the first received skin palette becomes the custom skin. When the action finishes, the screen calls `onSkinChanged()` on the main thread to refresh the UI.
4. **Push local changes via delta**: read local pending `rating:*` and `plays:*` preferences (subtracting `sync_pushed_plays:<track_id>` so play counts are sent once), convert local playlists that differ from the server into `.sgpl` `playlists_upsert` entries with `modified_ms`, compute `playlists_delete` from the previously synced playlist IDs (`sync_playlist_ids`), and add `stations_upsert` for local stations whose URL is absent on the server. `POST /api/v1/sync/delta` sends these with the base revisions and `device_id`; the response supplies the new revisions, which are saved along with the pushed play counts and playlist IDs.
5. **Upload local recordings**: scan the app external music directory for files not in the downloaded set with a supported audio extension (`mp3`, `wav`, `m4a`, `ogg`, `flac`, `aac`, `opus`, `3gp`, `webm`, `aiff`), non-empty and within the client size cap (`SyncClient.MAX_TRACK_BYTES`, 256 MiB). Skip files whose name and `lastModified` are already recorded in `sync_uploaded_files`. For each new file, `POST /api/v1/files/<safeName(stem)>` sends the audio with `X-SG-Ext` and `X-SG-Title`/`Artist`/`Album`/`Genre`/`Year` headers taken from MediaStore (falling back to the filename), then records the uploaded mtime.
6. **Report**: progress lines show the current step and download percentage; the status line reads `Full sync: <tracks> tracks, <playlists> playlists, <downloaded> downloaded, <uploaded> uploaded, <conflicts> conflicts`, with the error count appended when any step failed.

Known client limitations: `SyncScreen.kt` reads `conflicts` as a JSON array while the server returns an integer, so the status always shows `0 conflicts`; the client's 256 MiB upload guard is larger than the server's 128 MiB `MAX_UPLOAD_BYTES` limit, so files between those sizes fail with HTTP `413`; and only the first received skin palette is applied (skin bitmaps are not transferred).

## Android pairing steps

1. On the desktop, start the app and open **Settings → Android Sync Server**.
2. Tick **Enable sync server**. Leave the port at `4783` or note the port you chose. If the desktop and phone are on the same LAN, the default bind (`0.0.0.0` when sync is enabled) already accepts LAN connections; to restrict or widen binding, edit **Bind** and click **Apply bind**.
3. Generate a token (**Generate**) or enter a known one, and copy it. The status line shows the listening address, e.g. `0.0.0.0:4783`.
4. Find the desktop's LAN IP address (for example `192.168.1.42`).
5. On Android, open SoundGiraffe → **Sync**, enter:
   - **Desktop host (IP)**: the desktop's LAN IP
   - **Port**: `4783` (or the configured port)
   - **Token**: the desktop token
6. Tap **Sync with desktop** for the v1 flow: the app calls `GET /api/v1/ping`, then `GET /api/v1/library`, merging synced ratings and play counts into its MediaStore tracks and storing the first synced skin palette as its custom skin. Tap **Full Sync (playlists + files + metadata)** for the full v1 workflow above (audio download/upload, `.sgpl` playlists and delta merge).

From then on, rating changes, play counts, playlist edits, radio station adds and now-playing updates can be pushed to the desktop with the same host/port/token using the v1 **Push to desktop** buttons, or bidirectionally with **Full Sync**. If pairing fails, check that both devices are on the same Wi-Fi, the desktop firewall permits inbound TCP on the sync port, and the token matches exactly.
