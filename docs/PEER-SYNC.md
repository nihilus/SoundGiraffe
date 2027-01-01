# Phone-to-phone sync (two Android APK installs)

SoundGiraffe can sync directly between two phones running the Android app, with
no desktop machine involved. The **Sync** screen's **2. Peer-to-Peer (phone ↔
phone) — secondary** section offers three transports, each with its own
implementation and trade-offs:

| Transport | Tab | Implementation | Pairing / auth | Best for |
| --- | --- | --- | --- | --- |
| Wi-Fi / LAN peer server | `Wi-Fi/LAN` | `PeerWifiSync.kt` | 6-character pairing token, entered on both phones | Two-way sync with audio files over a shared private Wi-Fi/LAN |
| Bluetooth SPP peer protocol v1 | `Bluetooth` | `BluetoothPeerSync.kt` on top of `BluetoothSync.kt` | OS Bluetooth pairing/bonding only | Offline two-way sync without any network |
| USB / OTG bundle | `USB bundle` | `UsbSyncManager.kt` with `SgplCodec.kt` | None (physical media transfer) | Offline snapshot when no wireless link is available |

All three use `.sgpl` version 1 playlists ([SGPL.md](SGPL.md)) and last-write-wins
(LWW) timestamp merges, but each has its own wire format, state store and caps.
They are distinct from desktop sync, which uses port `4783` / UDP `4784` in
[SYNC.md](SYNC.md) and the transports in
[BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md). The phone-to-phone peer server
does **not** talk to the desktop server, and the desktop has no peer-mode
listener on `4785`/`4786`.

Source of truth:

- [PeerWifiSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/PeerWifiSync.kt)
- [BluetoothPeerSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/BluetoothPeerSync.kt)
- [BluetoothSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/BluetoothSync.kt)
- [UsbSyncManager.kt](../android/app/src/main/java/com/soundgiraffe/app/data/UsbSyncManager.kt)
- [SgplCodec.kt](../android/app/src/main/java/com/soundgiraffe/app/data/SgplCodec.kt)
- [SyncScreen.kt](../android/app/src/main/java/com/soundgiraffe/app/ui/screens/SyncScreen.kt)
- [AndroidManifest.xml](../android/app/src/main/AndroidManifest.xml)

In `SyncScreen.kt`, the shared **Pairing code (phone ↔ phone)** field and
**New code** button sit above the three tabs. The code is a 6-character string
from `ABCDEFGHJKLMNPQRSTUVWXYZ23456789` generated with `SecureRandom` and
persisted in SharedPreferences (`soundgiraffe`, key `peer_pairing_code`). It is
used for **Wi-Fi/LAN peer HTTP authentication only**: Bluetooth relies on OS
pairing and USB bundles have no code. Leaving the Sync screen closes any active
Wi-Fi peer `ServerSocket` or Bluetooth `BluetoothServerSocket`
(`DisposableEffect`).

## 1. Wi-Fi/LAN peer server (Sync v1)

`PeerWifiSync` is a self-contained HTTP/1.1 peer server and client over
phone-to-phone Wi-Fi/LAN. One phone hosts; the other discovers and pulls/pushes.

| Constant | Value | Meaning |
| --- | --- | --- |
| `PEER_PORT` | `4785` | TCP server, bound to `0.0.0.0` |
| `DISCOVERY_PORT` | `4786` | UDP discovery probe/reply |
| `API_VERSION` | `1` | Sync v1 |
| `DISCOVERY_PROBE` | `SG_PEER_DISCOVER` | Text substring a probe must contain |
| `DISCOVERY_APP` | `SoundGiraffe` | `app` field in discovery reply and ping |
| `MAX_CONCURRENT` | `8` | Concurrent client connections |
| `MAX_HEADER_BYTES` | `32 KiB` | Request header cap (max 128 lines) |
| `MAX_JSON_BYTES` | `1 MiB` | `/sync/state`, `/sync/delta` and JSON response cap |
| `MAX_UPLOAD_BYTES` / `MAX_TRACK_BYTES` | `128 MiB` | Audio POST body cap and download cap |
| `MAX_DISCOVERY_DATAGRAM` | `4096 bytes` | UDP datagram cap |
| Timeouts | 8 s connect, 15 s socket, 60 s stream | `HttpURLConnection` and server sockets |

### Discovery (UDP 4786)

`startServer` starts a daemon discovery responder on UDP `4786` alongside the TCP
accept thread. When it receives a datagram containing `SG_PEER_DISCOVER` (≤ 4096
bytes), it replies to the sender with:

```json
{"app":"SoundGiraffe","device":"<Build.MODEL>","port":4785,"api_version":1}
```

`discoverPeers(timeoutMs = 1500)` (clamped to 100–10,000 ms) broadcasts
`SG_PEER_DISCOVER` to `255.255.255.255:4786` and collects replies.
`parseDiscoveryReply` requires `app == "SoundGiraffe"`, `api_version == 1` and a
valid `port`; if `host` is omitted, the UDP sender address is used. **The pairing
token is never included in the probe or the reply.**

### Authentication

Every HTTP request — including `GET /api/v1/ping` — must carry
`Authorization: Bearer <pairingToken>`. The server compares the presented token
with `constantTimeEquals` and answers `401 Unauthorized`
(`{"error":"unauthorized"}`) when it is missing, wrong, or when the host's
pairing code is blank. Both phones must have the **same** pairing code typed into
**Pairing code (phone ↔ phone)**: the host passes its code as `pairingToken` to
`startServer`, and the client passes its code as `token` to `syncWithPeer`.

### Sync v1 endpoints

All paths are under `http://<peer-host>:4785/api/v1`. Unknown methods/paths
return `404`.

| Method and path | Purpose |
| --- | --- |
| `GET /api/v1/ping` | Health check; returns `{"ok":true,"app":"SoundGiraffe","api_version":1}` |
| `GET /api/v1/sync/state` | Full snapshot: `api_version`, `device`, `server_time_ms`, `library_revision`, `playlist_revision`, `tracks`, `playlists`, `radio`, `radio_favorites`, `skins` (empty), `files` |
| `GET /api/v1/files/<track_id>` | Audio download; supports a single `Range: bytes=...` (start-end, open-ended or suffix) returning `206 Partial Content` with `Content-Range`, `416` if unsatisfiable, `400` if malformed, `404` if missing |
| `POST /api/v1/files/<track_id>` | Audio upload with required `Content-Length` (`411` if missing, `413` if > 128 MiB); `X-SG-Ext` (default `mp3`) and percent-encoded `X-SG-Title` / `X-SG-Artist` / `X-SG-Album` / `X-SG-Genre` / `X-SG-Year` metadata headers; writes to a `.<id>.<ext>.upload` temp file, then atomically replaces the destination and triggers `MediaScannerConnection` |
| `POST /api/v1/sync/delta` | LWW metadata delta (≤ 1 MiB): `device_id`, `base_library_revision`, `base_playlist_revision`, `modified_ms`, `ratings[]`, `play_counts[]` (additive `delta`), `playlists_upsert[]` (`.sgpl` v1), `playlists_delete[]`, `stations_upsert[]`; returns `library_revision`, `playlist_revision`, `conflicts` and the resulting `state` |

`tracks` entries carry `id`, `title`, `artist`, `album`, `genre`, `year`,
`duration_ms`, `rating`, `play_count`, `path` and `uri`; `files` entries carry
`track_id`, `size_bytes`, `mtime_ms` and `available`. `playlists` are `.sgpl`
version 1 objects with `format: "sgpl"`, `id`, `created_ms`, `modified_ms`,
`auto` and `metadata.source: "android"`. Track IDs and playlist IDs must match
`[A-Za-z0-9_-]` and be ≤ 128 characters; file paths are canonically confined to
the app's external music directory and symlinks are rejected. Chunked transfer
encoding and HTTP keep-alive are not supported (`Connection: close`).

### What one peer sync does

`syncWithPeer(host, port, token, repository, onStatus)` calls `runSync`, which:

1. Fetches `/sync/state` and rejects any `api_version != 1`.
2. Downloads every `files` entry marked `available` whose destination is
   missing, has a different size, or has a different `mtime_ms`. `downloadTrack`
   uses `Range` resume (up to 2 attempts, restarting on `416`), checks the 128 MiB
   and expected-size caps, adds the file to the `wifi_peer_synced_tracks`
   SharedPreferences overlay, and scans it into `MediaStore` with title, artist,
   album, genre, year and duration.
3. Merges incoming ratings (`server_time_ms`), playlists (per-playlist
   `modified_ms`), and radio stations (`server_time_ms`) using LWW, writing
   playlist files under `<filesDir>/playlists/<id>.sgpl`.
4. Pushes the local delta via `POST /sync/delta`: ratings, unsent play-count
   deltas (tracked by `wifi_peer_pushed_plays`), playlist upserts and deletions
   (tracked by `wifi_peer_known_playlists`), and radio stations.
5. Uploads local audio files in the app's external music directory that were not
   in the peer's `files` list, using the filename stem as the track ID and
   `X-SG-Ext` / `X-SG-Title` metadata, skipping files already recorded in
   `wifi_peer_uploaded_files` with unchanged `mtime`.
6. Returns a `PeerSyncSummary` (tracks/files/bytes/playlists/stations/ratings
   received, files/bytes sent, conflicts and per-item errors), displayed in the
   status text.

## 2. Bluetooth SPP peer protocol v1

`BluetoothPeerSync` implements phone-to-phone sync over RFCOMM using
`BluetoothSync` for framing. It requires no Wi-Fi, mobile data or desktop.

### Transport and permissions

- Service UUID `00001101-0000-1000-8000-00805F9B34FB` (`SPP_UUID`), service name
  `"SoundGiraffe"`.
- UTF-8, newline-delimited JSON lines capped at `MAX_LINE_BYTES = 1 MiB`.
  `BluetoothSync.send` writes under a socket lock, appends `\n`, flushes, and
  rejects embedded `\n` / `\r`.
- `BluetoothSync.connect(address, onLine)` cancels discovery (best-effort),
  creates an RFCOMM client socket to the paired MAC and reads lines on a daemon
  thread. `BluetoothSync.startServer(callback)` accepts clients with
  `listenUsingRfcommWithServiceRecord` and replies synchronously to each line.
- [AndroidManifest.xml](../android/app/src/main/AndroidManifest.xml) declares
  `BLUETOOTH`, `BLUETOOTH_ADMIN`, `BLUETOOTH_CONNECT`, `BLUETOOTH_SCAN` and an
  optional `android.hardware.bluetooth` feature. On Android 12 (API 31)+,
  `SyncScreen.kt::ensureBluetoothConnectPermission` requests
  `BLUETOOTH_CONNECT` ("Nearby devices") at runtime before listing paired phones,
  hosting or connecting; a denial leaves an error telling the user to grant it
  in Android Settings. `BLUETOOTH_SCAN` is declared for discovery cancellation
  but is not requested at runtime, and `SecurityException` there is caught.

### Envelope and message types

`PEER_PROTOCOL_VERSION = 1`. Every line is
`{"v":1,"type":<TYPE>,"device":<name>,"payload":{...}}` and is strictly
validated by `decode` / `validatePayload` (types, integer ranges, string lengths,
base64 byte counts, safe IDs and filenames).

| `type` | Payload fields |
| --- | --- |
| `HELLO` | `device_name`, `library_count`, `playlist_count` |
| `PLAYLIST` | `json` — `.sgpl` version 1 JSON plus `id`, `auto`, `created_ms`, `modified_ms` |
| `TRACK` | `id`, `title`, `artist`, `album`, `genre`, `year`, `duration_ms`, `rating`, `play_count`, `filename` |
| `CHUNK` | `track_id`, `index`, `total`, `bytes`, `filename`, `data` (base64) |
| `DONE` | `phase` (`pull`, `ack`, `complete`), optional `playlists`, `tracks`, `files`, `bytes` |
| `ERROR` | `message` (≤ 1024 chars) |

### Lock-step exchange and chunk assembly

`hostSession` starts the SPP server; `connectAndSync` connects to it. Host and
client communicate in strict request/response pairs over one socket, with a
`30 s` response timeout, so there is never a concurrent writer or interleaved
offer:

1. Client sends `HELLO`; host replies `HELLO` and builds an offer queue: one
   `PLAYLIST` per local playlist, then for each local track a `TRACK` message
   followed by its `CHUNK` lines.
2. Client sends each queued offer in turn; host consumes it (LWW playlist merge,
   track metadata, chunk staging) and responds with the next offer or `DONE`.
   During this push phase the client only checks replies for `ERROR`; host offers
   returned as push replies are not applied.
3. Client sends `DONE` with `phase = "pull"`; host sends one offer per client
   message. For each `PLAYLIST`, `TRACK` or `CHUNK` received, the client applies
   it and sends `DONE` (`phase = "ack"`), ending when the host sends `DONE`
   (`phase = "complete"`).

`chunkFile` splits a regular file into `DEFAULT_CHUNK_BYTES = 16_384` raw bytes
per chunk, base64-encodes each into a `CHUNK` line (≈ 22 KiB per line), and
labels it with `track_id`, `index`, `total`, `bytes` and a sanitized `filename`.
`writeChunk` / `assembleChunk` stage parts in `.<trackId>.parts/` with a `.meta`
file recording each chunk's size, accept out-of-order and duplicate chunks, and
resume by comparing existing final-file segments. Once all chunks are present and
verified, the file is assembled through `.<filename>.assembling` and renamed
into the app's external music directory, followed by a `MediaStore` scan and
metadata update.

Caps: `MAX_LINE_BYTES = 1 MiB`, `MAX_CHUNK_DATA_BYTES = 768 KiB`,
`MAX_CHUNKS = 65_536`, `MAX_FILE_BYTES = 256 MiB`,
`MAX_SESSION_BYTES = 512 MiB` of decoded audio per session,
`MAX_PLAYLIST_JSON_BYTES = 700 KiB`. Exceeding the session cap sends `ERROR`
and stops. Path validation confines staging and output files to the music
directory, rejects symlinks and traversal, and requires safe IDs and audio
filenames. `BluetoothSync.syncOverSpp` is a separate one-shot
request/response helper; the peer flow uses `connect`/`send`/`startServer`
through `BluetoothPeerSync`.

## 3. USB / OTG bundle

`UsbSyncManager` writes and reads the same plain-folder bundle as the desktop
implementation in `src/usb_sync.rs`:

```text
<root>/SoundGiraffe/
├── soundgiraffe-sync.json      # UsbManifest, version 1
├── audio/
│   └── <safe-filename>         # audio payloads, keyed by track id in "files"
└── playlists/
    └── <safe-id>.sgpl          # .sgpl version 1 playlists
```

`BUNDLE_DIR = "SoundGiraffe"`, `MANIFEST = "soundgiraffe-sync.json"`,
`VERSION = 1`. Android always adds `SoundGiraffe/` to the chosen root.

`soundgiraffe-sync.json` fields:

| Field | Meaning |
| --- | --- |
| `version` | Always `1`; any other version is rejected |
| `device_id` | Exporter identifier, `"android-<UUID>"` persisted in SharedPreferences key `sync_device_id` |
| `created_ms` | Export time, Unix epoch ms |
| `revisions` | LWW timestamp map keyed by `track:<id>`, `playlist:<id>`, `station:<id>`, `favorite:<id>`, `library`, `radio` |
| `tracks` | `UsbTrack` metadata (id, path, title, artist, album, genre, year, duration_ms, rating, play_count) |
| `playlists` | `UsbPlaylist` `.sgpl` v1 objects with `id`, `name`, `modified_ms`, `metadata.source: "usb"` and `device_id` |
| `stations` | `RadioStation` objects |
| `files` | Map of `track_id` → relative filename inside `audio/` |

`SgplCodec.kt` reads `.sgpl` version 1 with `format` `"soundgiraffe-playlist"`,
`"sgpl"` or `"SoundGiraffe Playlist"` (case-insensitive) and writes
`"soundgiraffe-playlist"`; the peer transports set `format: "sgpl"` on the wire.
Playlist objects carry `name`, `description`, `mixing`, `rules`, `entries`,
`includes` and `tags`; `BluetoothPeerSync` derives `auto` from `rules != null ||
auto`, and `UsbSyncManager` derives it from `rules != null`.

**Export** copies audio from each local track's path or
`context.getExternalFilesDir(DIRECTORY_MUSIC)` into `audio/` as
`<safe-track-id-prefix>-<safe-stem>.<ext>` (≤ 24 + 72 + 8 characters, `-N`
suffixes for collisions) and writes `<safe-id>.sgpl` for each playlist. Missing,
unreadable, symlinked or > 256 MiB audio is skipped with an error line, while a
valid manifest is still written for the files that succeeded. Every revision is
stamped with the current `System.currentTimeMillis()`.

**Import** parses and validates the manifest before changing the library,
copies `audio/<name>` to the app's external music directory as
`<safe-track-id>.<ext>` (skipping byte-identical files), calls
`MediaScannerConnection.scanFile`, and merges metadata, playlists, radio
stations and favorites. Import caps: 256 MiB per audio file, 16 MiB manifest,
4 MiB `.sgpl` file, 1 MiB revisions, ≤ 128 ASCII `[A-Za-z0-9_-]` path/ID
segments, regular files only, version 1 only.

## Step-by-step pairing and sync instructions

### Wi-Fi/LAN peer sync

1. Connect both phones to the same private Wi-Fi/LAN (client isolation off,
   UDP broadcast allowed).
2. On **Phone A**, open **Sync → 2. Peer-to-Peer → Wi-Fi/LAN**. Tap **New code**
   to generate a 6-character pairing code (or type your own). Share that code
   with the owner of Phone B by voice or in person.
3. On **Phone A**, tap **Host Peer Sync**. The status shows
   `Hosting peer sync on Wi-Fi/LAN — pairing token: <code>`; TCP `4785` and UDP
   `4786` are now listening.
4. On **Phone B**, open the same **Wi-Fi/LAN** peer tab and type the **same**
   pairing code into **Pairing code (phone ↔ phone)**.
5. On **Phone B**, tap **Find Peers** (1.5 s UDP discovery). Tap the discovered
   `device — host:4785` row to run the two-way sync.
6. Read the summary (tracks, files, bytes, playlists, stations, ratings, files
   sent, conflicts, errors). Tap **Stop hosting** on Phone A when done.

If no peer is listed, check that both phones are on the same subnet, Bluetooth
is irrelevant here, VPNs and AP client isolation are off, and no other app owns
UDP `4786` or TCP `4785`. The current peer UI only syncs with peers returned by
discovery; `PeerWifiSync.syncWithPeer` accepts a host and port, but there is no
manual peer-IP field in `SyncScreen.kt`.

### Bluetooth SPP peer sync

1. On both phones, open **Android Settings → Bluetooth** and pair the two
   phones; confirm the same passkey on both.
2. On **Phone A**, open **Sync → 2. Peer-to-Peer → Bluetooth** and tap **Host
   Bluetooth Sync**. Grant **Nearby devices** (`BLUETOOTH_CONNECT`) if prompted.
   The status becomes `Hosting Bluetooth peer sync (phone-to-phone offline)`.
3. On **Phone B**, open the **Bluetooth** peer tab and tap **Sync with Paired
   Phone**. Grant **Nearby devices** if prompted, then tap Phone A in the
   **Paired phones** list.
4. The phones exchange `HELLO`, offers, `CHUNK` lines and `DONE` in lock-step;
   progress lines show connected peer, playlists/tracks/files received. The
   summary reports playlists, tracks, files and bytes in both directions, plus
   any `ERROR` messages.
5. Tap **Stop hosting** on Phone A when done. Leaving the Sync screen also
   closes the server socket.

### USB / OTG bundle sync

1. On **Phone A**, open **Sync → 2. Peer-to-Peer → USB bundle**. Set
   **USB / shared folder root** to a directory you can write (defaults to
   external storage root, e.g. `/sdcard`), or tap **Browse** to pick a local
   folder via the document tree picker.
2. Tap **Export My Bundle for Peer**. The status reports
   `Exported USB bundle in <root>/SoundGiraffe: …`; up to three error lines are
   shown below it.
3. Copy `<root>/SoundGiraffe` to a USB stick / OTG drive / shared storage and
   connect it to **Phone B** (or place it on shared storage both phones can
   read).
4. On **Phone B**, set **USB / shared folder root** to the directory
   *containing* `SoundGiraffe` and tap **Import Peer Bundle**. Check the status
   for tracks, playlists, stations, files copied and conflicts.
5. Repeat in the reverse direction to transfer Phone B's changes back.

The **Browse** picker calls `resolveDocumentTreeFile` to convert a SAF tree URI
to a local `File` for internal storage volumes; if a provider (common with MTP
or virtual documents) cannot be resolved, the screen shows *"That folder cannot
be used as a local path"* — type a local path such as `/sdcard/Download` instead.
No pairing code is needed for USB bundles.

## Conflict resolution (last-write-wins)

| Transport | Timestamp store | Keys / clock | Tie and conflict behaviour |
| --- | --- | --- | --- |
| Wi-Fi/LAN | `wifi_peer_metadata_timestamps` in SharedPreferences | `rating:<id>`, `play_count:<id>`, `playlist:<id>`, `station:<id>`; `server_time_ms` for state ratings/stations, `modified_ms` for playlists, delta `modified_ms` for deletes | `shouldApplyTimestamp(incoming, stored) = incoming > 0 && incoming >= stored`; older timestamps are skipped and counted as conflicts; equal timestamps apply. Play counts are additive `delta` values watermarked in `wifi_peer_pushed_plays`, not absolute overwrites. Each `/sync/delta` increments `library_revision` and `playlist_revision`. |
| Bluetooth SPP | `bt_peer_playlist_timestamps` in SharedPreferences | Playlist `modified_ms` | `mergePlaylistState` accepts only `modifiedMs > stored`, replaces a playlist with the same `id` or `name`, and records the new timestamp. A `TRACK` rating is applied only if the local rating is `0`; `play_count` in `TRACK` is not merged. File contents are reconciled during chunk assembly rather than by LWW. |
| USB / OTG | `usb_sync_revisions` in SharedPreferences (`soundgiraffe`) | `track:<id>`, `playlist:<id>`, `station:<id>`, `favorite:<id>`, `library`, `radio`; `manifest.revisions[key]` falling back to `.sgpl` `modified_ms` or `manifest.created_ms` | `stored >= incoming` skips the item (and counts a conflict when strictly greater); `favorite:*` keys union into local favorites. Rating is filled only when local is `0`, and play count only when the incoming value is higher. Identical audio files are not recopied. |

Playlists are matched by `id` or `name` on all three transports, so renaming a
playlist on one phone can replace the same-named playlist on the other. Track
metadata and playlist entries link by `Track.id`, which Android derives as an
FNV-1a 64-bit hex hash of the local file path (`LibraryRepository.stableId`);
the same audio stored at different paths on the two phones gets different IDs,
so ratings and playlist membership will not match unless the paths (or synced
track IDs) line up.

## Security notes

- **The pairing token is only entered on the devices.** `Pairing code` / `New
  code` generates a 6-character code with `SecureRandom`, stores it in app
  SharedPreferences, and sends it as `Authorization: Bearer <token>` on every
  Wi-Fi peer HTTP request. It is checked in constant time. Neither the UDP
  discovery probe (`SG_PEER_DISCOVER`) nor its reply contains the token or any
  library data — only `app`, `device`, `port` and `api_version`.
- **The Wi-Fi peer UI shows the token in cleartext** in the pairing code field,
  `Pairing token: <code>` and status messages (`... (token: <code>)`). Treat the
  screen as a secret when hosting on a shared desk, and tap **New code** after
  syncing.
- **Wi-Fi peer HTTP is plaintext.** It binds `0.0.0.0:4785` with no TLS: the
  bearer token, metadata and audio files can be read by anyone on the same
  network. Only host on a trusted private LAN; stop hosting when finished.
  There is no rate limiting beyond the 8-connection cap.
- **Bluetooth SPP has no application-level authentication or encryption.**
  `BluetoothPeerSync` validates message framing and ranges, but has no pairing
  token; OS bonding is the sole gate, and RFCOMM carries plaintext JSON and
  audio. Pair only phones you own and do not accept unsolicited connections.
- **USB bundles are unencrypted and unsigned plaintext.** Anyone with the drive
  can read the audio and JSON and can edit `soundgiraffe-sync.json`, including
  `revisions` to win a later LWW merge. Path confinement, symlink rejection,
  version checks and size caps defend against malformed or hostile files, not
  against tampering.
- **Input boundaries are enforced** on all three transports: safe ASCII IDs
  (`[A-Za-z0-9_-]`, ≤ 128 chars), canonical path containment inside the app's
  music or bundle directories, symlink rejection, size caps (128 MiB Wi-Fi
  audio, 256 MiB Bluetooth/USB audio, 1 MiB JSON/SPP lines, 16 MiB USB
  manifest, 4 MiB `.sgpl`).

## Honest limitations

- **Android-to-Android only.** The desktop app does not implement the peer
  server on `4785`/`4786` or the SPP peer protocol; desktop sync is a separate
  feature documented in [SYNC.md](SYNC.md) and
  [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md).
- **Wi-Fi/LAN peer discovery needs UDP broadcast** on the same subnet. There is
  no manual host/IP entry in the peer UI, so AP/client isolation, VPNs or
  blocked UDP `4786` prevent discovery. Hosting lasts only while the Sync
  screen is open (its `ServerSocket` is closed on disposal).
- **Pairing code exchange is manual** and shared out of band; there is no QR,
  NFC or pairing confirmation screen beyond matching the typed code.
- **Wi-Fi peer state is incomplete:** `radio_favorites` and `skins` appear in
  `/sync/state` (`skins` is always `[]`), but `runSync` does not merge them.
  Play counts are additive deltas rather than absolute values. No `Range`
  multi-part requests, `Transfer-Encoding: chunked` or TLS.
- **Bluetooth is slow and bounded:** lock-step request/response with a 30 s
  timeout, 16 KiB raw chunks base64-encoded into 1 MiB-capped lines, 256 MiB
  per file and 512 MiB of decoded audio per session. Bluetooth does not sync
  radio stations, radio favorites, play-count values from `TRACK` metadata, or
  playlist deletions. Requires `BLUETOOTH_CONNECT` at runtime on API 31+;
  `BLUETOOTH_SCAN` is declared but not requested at runtime.
- **USB bundles cannot propagate deletions** (playlist deletions are only sent
  in the Wi-Fi peer `/sync/delta`). Export stamps every revision with the
  current time, so a freshly exported bundle wins LWW over an older one even if
  the exporting phone has stale data; avoid exporting from both phones before
  importing. Audio referenced only by `content://` URIs cannot be resolved by
  `UsbSyncManager.findAudioFile` and is reported as an export error.
- **Shared gaps:** `.sgpl` v1 only; no skin palettes, now-playing state, play
  queue, lyrics or cover art transfer. Track IDs are path-derived on the phone,
  so identically named songs at different local paths do not share ratings or
  playlist entries.

## Related files

- [PeerWifiSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/PeerWifiSync.kt),
  [PeerWifiSyncTest.kt](../android/app/src/test/java/com/soundgiraffe/app/PeerWifiSyncTest.kt)
  — Wi-Fi/LAN peer HTTP server and client.
- [BluetoothPeerSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/BluetoothPeerSync.kt),
  [BluetoothSync.kt](../android/app/src/main/java/com/soundgiraffe/app/data/BluetoothSync.kt),
  [BluetoothPeerSyncTest.kt](../android/app/src/test/java/com/soundgiraffe/app/BluetoothPeerSyncTest.kt)
  — SPP peer protocol v1 and RFCOMM framing.
- [UsbSyncManager.kt](../android/app/src/main/java/com/soundgiraffe/app/data/UsbSyncManager.kt),
  [UsbSyncManagerTest.kt](../android/app/src/test/java/com/soundgiraffe/app/UsbSyncManagerTest.kt)
  — USB/OTG version 1 bundle format.
- [SgplCodec.kt](../android/app/src/main/java/com/soundgiraffe/app/data/SgplCodec.kt),
  [SGPL.md](SGPL.md) — `.sgpl` version 1 playlist codec and format.
- [SyncScreen.kt](../android/app/src/main/java/com/soundgiraffe/app/ui/screens/SyncScreen.kt),
  [AndroidManifest.xml](../android/app/src/main/AndroidManifest.xml) — peer UI,
  pairing code generation, runtime permission request and declarations.
- [SYNC.md](SYNC.md), [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) — desktop
  ↔ Android sync transports for comparison.
