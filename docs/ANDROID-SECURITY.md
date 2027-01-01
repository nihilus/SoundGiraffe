# Android app security

This document describes what the Android companion app (`android/app/src/main`)
actually does for permissions, transport security, secret storage, untrusted
input handling and device pairing, and what still has to change before a public
deployment. It covers the sync and media code in
`android/app/src/main/java/com/soundgiraffe/app/` plus the manifest and the
permission, SAF, backup, recorder, artwork and picker paths in
`MainActivity.kt`, `ui/screens/`, `data/` and `playback/`.

**Bottom line:** the app is built for a **trusted personal LAN and paired devices**.
Desktop sync and phone-to-phone Wi-Fi sync speak plaintext HTTP authenticated by
a shared token, Bluetooth SPP relies on OS bonding alone, and USB bundles are
plaintext and unsigned. Path traversal, symlink and size guards are real and
unit-tested, but there is no TLS, no Keystore, no application-level Bluetooth
authentication and no rate limiting. Do not expose the sync ports to an
untrusted or public network.

Related documents: [SYNC.md](SYNC.md) (desktop HTTP API and discovery),
[BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) (transport setup and bundle
format), [COMMERCIAL-GRADE.md](COMMERCIAL-GRADE.md) (desktop-side audit),
[ANDROID-SETUP.md](ANDROID-SETUP.md).

## 1. Permissions requested

From [AndroidManifest.xml](../android/app/src/main/AndroidManifest.xml) (lines 4-22):

| Permission | Max SDK | Protection level / grant | Runtime request? | Why it is declared |
| --- | --- | --- | --- | --- |
| `INTERNET` | — | Normal, install-time | No | LAN HTTP sync (`SyncClient.kt`, `PeerWifiSync.kt`), HTTPS Radio Browser search (`LibraryRepository.kt:254-280`) |
| `ACCESS_NETWORK_STATE` | — | Normal, install-time | No | Declared for network availability checks; no explicit Kotlin call site in the audited sources |
| `FOREGROUND_SERVICE` | — | Normal, install-time | No | Media playback foreground service (`PlaybackService`, manifest line 54-62) |
| `FOREGROUND_SERVICE_MEDIA_PLAYBACK` | — | Normal, install-time (API 34+) | No | `android:foregroundServiceType="mediaPlayback"` on `PlaybackService`; managed by Media3 |
| `POST_NOTIFICATIONS` | — | Dangerous (API 33+) | Yes, `MainActivity.kt:67-72` | Playback notification shown by Media3 |
| `READ_MEDIA_AUDIO` | — | Dangerous (API 33+) | Yes, `MainActivity.kt:67-72` | MediaStore audio library (`LibraryRepository.loadLocalTracks`) |
| `READ_EXTERNAL_STORAGE` | 32 | Dangerous (≤ API 32) | Yes, `MainActivity.kt:67-72` | Same library scan on older Android versions |
| `RECORD_AUDIO` | — | Dangerous | **Yes**, on demand from `SettingsScreen.kt` when **Start Recording** is tapped | Microphone recording via `MediaRecorder` AAC `.m4a` (`RecordingManager.kt`); no startup request and no rationale/settings fallback on denial |
| `BLUETOOTH` | 32 | Normal (≤ API 32) | No | Legacy Bluetooth adapter/RFCOMM access |
| `BLUETOOTH_ADMIN` | 32 | Normal (≤ API 32) | No | Legacy server sockets/discovery |
| `BLUETOOTH_CONNECT` | — | Dangerous (API 31+, "Nearby devices") | Yes, `SyncScreen.kt:402-412` | Adapter state, `bondedDevices`, RFCOMM client/server sockets (`BluetoothSync.kt`, `BluetoothPeerSync.kt`) |
| `BLUETOOTH_SCAN` | — | Dangerous (API 31+, "Nearby devices") | **No** | `BluetoothSync.kt` calls `adapter.cancelDiscovery()` (line 63); see §2 |

All three `uses-feature` entries (`android.hardware.bluetooth`,
`android.hardware.type.automotive`, `android.software.car.templates_host`) have
`android:required="false"`, so Bluetooth and automotive hardware are optional.

### Exported components

| Component | Exported | Notes |
| --- | --- | --- |
| `MainActivity` | Yes | Launcher plus `ACTION_VIEW` for `file` and `content` URIs with `audio/*` (manifest lines 34-51) |
| `PlaybackService` | Yes | Media3 `MediaSessionService` and `MediaBrowserService`, `foregroundServiceType="mediaPlayback"` |
| `SoundGiraffeCarService` | Yes | `androidx.car.app.CarAppService`, `MEDIA` category |
| `androidx.media3.session.MediaSessionReceiver` | No | Internal receiver |

The exported services are required by the Media3/Car App integrations, but no
signature-level custom permission guards custom commands on `PlaybackService`
(`PlaybackService.kt:167-179`), and
`SoundGiraffeCarService.kt:42` returns
`HostValidator.ALLOW_ALL_HOSTS_VALIDATOR`, which accepts any automotive host.
Pending intents use `PendingIntent.FLAG_IMMUTABLE` (`PlaybackService.kt:184`).

## 2. Runtime permission handling

- **Startup (`MainActivity.kt:49-72`):** on `onCreate`, the activity builds a
  list of `POST_NOTIFICATIONS` + `READ_MEDIA_AUDIO` on API 33+, or
  `READ_EXTERNAL_STORAGE` on API ≤ 32, and launches
  `ActivityResultContracts.RequestMultiplePermissions()` only if at least one is
  not granted. The result callback is empty (`{ }`); there is no rationale
  dialog, no explanation of what failed and no settings fallback. MediaStore
  reads then simply return an empty or partial library if the user denies
  access. `onPause` calls `repository.flush()` (`MainActivity.kt:62-65`).
- **Bluetooth (`SyncScreen.kt:164-176`, `402-412`):** `ensureBluetoothConnectPermission`
  checks `BLUETOOTH_CONNECT` on API 31+ before hosting, listing paired phones or
  connecting; on denial it stores a deferred continuation in
  `btPermissionGrantedAction` and launches
  `ActivityResultContracts.RequestPermission()`. If granted, the stored action
  runs; if denied, `btError` says that Nearby devices access is required and to
  grant it in Android Settings. There is no `shouldShowRequestPermissionRationale`
  check or rationale UI.
- **Fail-closed Bluetooth transport:** `BluetoothSync.kt:19-25` documents that
  `BLUETOOTH_CONNECT` and `BLUETOOTH_SCAN` must be runtime-granted on API 31+.
  `isAvailable()`, `connect()`, `syncOverSpp()`, `startServer()` and `readLines()`
  catch `SecurityException` and return `false`, `null` or a failed `Result`
  instead of crashing (`BluetoothSync.kt:36-40, 52-66, 78-82, 114-137,
  163-165, 179-190, 198-200, 241-243, 274-286`).
- **Audio recorder (`SettingsScreen.kt`, `RecordingManager.kt`):** tapping
  Start Recording checks `RECORD_AUDIO` with `ContextCompat.checkSelfPermission`
  and launches `ActivityResultContracts.RequestPermission()` if missing; on
  denial the screen shows "Microphone permission denied". Recording is capped
  at 10 minutes, writes `recording-<millis>.m4a` under the app-scoped
  `getExternalFilesDir(DIRECTORY_MUSIC)/recordings` directory and invokes
  `MediaScannerConnection` on stop. There is no rationale dialog, settings-link
  fallback, or pause/cancel control in the UI.
- **Gaps:** `BLUETOOTH_SCAN` is declared but never requested at runtime, so on
  API 31+ `adapter.cancelDiscovery()` can throw `SecurityException`; it is
  treated as best-effort and connection proceeds anyway. No runtime permission
  is required for SAF document pickers (§6), though direct typed paths on
  shared storage still depend on the storage permissions above.

See Android's [permissions overview](https://developer.android.com/guide/topics/permissions/overview),
[requesting permissions](https://developer.android.com/training/permissions/requesting)
and [Bluetooth permissions](https://developer.android.com/develop/connectivity/bluetooth/bt-permissions).

## 3. Network security

### 3.1 Cleartext HTTP and UDP discovery

`AndroidManifest.xml:32` sets `android:usesCleartextTraffic="true"` **for the
whole application**. There is no `network_security_config.xml`, so cleartext is
allowed to any host. This is required by the current transports:

| Path | Transport | Ports | Code |
| --- | --- | --- | --- |
| Desktop ↔ Android sync | Plain HTTP/1.1, `http://${host}:${port}/api/v1` | TCP 4783 default | `SyncClient.kt:102-103`, `SyncScreen.kt:178-182` |
| Desktop discovery | UDP broadcast probe `{"app":"SoundGiraffe","probe":"SG_DISCOVER"}`, JSON reply | UDP 4784 | `SyncClient.kt:20-27, 36-74` |
| Phone ↔ phone Wi-Fi sync | Plain HTTP/1.1 on `http://$cleanHost:$port/api/v1`; server binds `0.0.0.0:4785` | TCP 4785 | `PeerWifiSync.kt:62-63, 260-310, 313-334` |
| Phone ↔ phone discovery | UDP broadcast probe `SG_PEER_DISCOVER`, JSON reply | UDP 4786 | `PeerWifiSync.kt:70-72, 223-257, 337-379` |
| Radio Browser / remote artwork / lyrics / Last.fm | HTTPS endpoints (outbound), but remote artwork URL validation accepts `http://` and `https://` | TCP 443/80 | `LibraryRepository.kt` (`radioBrowserSearch`, `fetchRemoteArtwork`, `fetchLyrics`), `LastFmClient.kt` (`https://ws.audioscrobbler.com/2.0/`) |
| Podcast RSS feeds / episode audio | User-entered feed URL over `HttpURLConnection` (follows redirects, 4 MiB feed cap) | Any HTTP(S) URL | `PodcastClient.kt::fetchFeed`; episode URLs are played through Media3 |

Because HTTP is unencrypted, the Bearer token, track metadata, playlist and
radio data, and audio file bytes are visible to anyone on the same broadcast
domain or path, and can be modified on-path. The metadata headers on upload
(`X-SG-Ext`, `X-SG-Title`, `X-SG-Artist`, `X-SG-Album`, `X-SG-Genre`,
`X-SG-Year`) are percent-encoded for HTTP header safety
(`SyncClient.kt:299-307, 340-361`), **not** encrypted.

### 3.2 Bearer token use

- **Desktop client:** `SyncClient` sets `Authorization: Bearer ${config.token}`
  on every request, both JSON endpoints (`request`, line 368) and file
  transfer (`openFileConnection`, line 329). The desktop server requires it
  even on `/ping` and compares it in constant time
  ([SYNC.md](SYNC.md#authentication-and-transport)).
- **Wi-Fi peer server:** `PeerWifiSync.handleConnection` (lines 395-401)
  extracts the `Bearer ` value from the `Authorization` header and requires
  `pairingToken.isNotEmpty()` plus `constantTimeEquals(presented, pairingToken)`
  before dispatching any route; otherwise it returns `401 Unauthorized`.
  `constantTimeEquals` XOR-accumulates bytes (lines 177-184) but **returns early
  when lengths differ**, which reveals token length to a remote prober.
- **Wi-Fi peer client:** `openConnection` sets `Authorization: Bearer $token`
  on all requests (line 1259); `syncWithPeer` rejects blank tokens,
  whitespace/slashes in the host, and ports outside `1..65535` (lines 320-325).
- The token is **static** until regenerated on the host: the peer server accepts
  the same pairing code indefinitely, with no per-client rate limit, lockout,
  nonce or replay protection. `MAX_CONCURRENT = 8` (line 69) caps simultaneous
  TCP connections, not authentication attempts.

### 3.3 The token is never broadcast in UDP discovery

- `SyncClient.discoverDesktop` sends only
  `{"app":"SoundGiraffe","probe":"SG_DISCOVER"}` to `255.255.255.255:4784`
  (or unicast to a configured host). `parseDesktopReply` (lines 76-87) accepts
  `app`, `device`, `host`, `port` (`1..65535`) and ignores any token field.
- `PeerWifiSync.startDiscoveryResponder` (lines 351-356) replies with exactly
  `app`, `device` (`Build.MODEL`, capped at 128 chars), `port` and
  `api_version`; no secret is included. `parseDiscoveryReply` (lines 96-109)
  caps datagrams at 4096 bytes and checks `app`, `api_version == 1` and port
  range. `discoverPeers` sends only `SG_PEER_DISCOVER`.
- This means discovery leaks device model, IP and port to the local broadcast
  domain, but **never the sync token or pairing code**. An attacker must know
  or guess the token to use the HTTP API; on open networks that makes token
  strength and rate limiting critical (§9).

### 3.4 Pairing codes and UI exposure

- `SyncScreen.kt:998-1010` auto-generates a 6-character code on first use from
  the unambiguous alphabet `ABCDEFGHJKLMNPQRSTUVWXYZ23456789` using
  `java.security.SecureRandom` (34^6 ≈ 30.5 bits of entropy), and saves it in
  `SharedPreferences` under `peer_pairing_code`. **New code** generates a
  replacement. This is much better than the desktop's default
  `ensure_sync_token()` in `src/settings.rs:240-248`, which derives
  `sg-<nanos>-<pid>` from system time and PID rather than a CSPRNG.
- The same code is used as the `Bearer` token for phone-to-phone Wi-Fi sync.
- **Exposure:** the desktop token field is masked with
  `PasswordVisualTransformation` (`SyncScreen.kt:613-620`), but the Wi-Fi peer
  pairing code is shown in plain text in the input field (lines 787-793), in
  a "Pairing token: …" label (line 808), and in hosting status strings
  (`"Starting peer Wi-Fi/LAN host with pairing token $code…"` and
  `"… (token: $code)"`, lines 324, 327, 342). Screen sharing, screenshots and
  shoulder surfing reveal the active credential, and the code is never
  automatically rotated after a session.

### 3.5 Bluetooth SPP pairing model

`BluetoothSync.kt:28` uses the standard SPP UUID
`00001101-0000-1000-8000-00805F9B34FB` with service name `"SoundGiraffe"`.
`connect()` validates the MAC via `BluetoothAdapter.checkBluetoothAddress`,
checks that Bluetooth is enabled, calls `cancelDiscovery()` best-effort, then
uses `createRfcommSocketToServiceRecord`. `startServer()` uses
`listenUsingRfcommWithServiceRecord`.

**There is no application-level authentication, pairing code or encryption in
`BluetoothSync.kt`** — it only frames newline-terminated UTF-8 JSON and caps
lines at 1 MiB (`MAX_LINE_BYTES`, lines 31, 87-93, 249). OS-level Bluetooth
bonding is the sole access gate: `SyncScreen.kt:468-497` lists
`adapter.bondedDevices` and instructs the user to pair phones in Android
Settings first; `BluetoothPeerSync.hostSession` accepts any incoming SPP
connection. Link-layer encryption comes from Bluetooth pairing, not from the
app, and `HELLO`/`PLAYLIST`/`TRACK`/`CHUNK`/`DONE`/`ERROR` messages
(`BluetoothPeerSync.kt:23-32`) carry no token or MAC. There is no desktop
RFCOMM listener in this repository, so SPP is phone-to-phone only; desktop
pairing over Bluetooth uses PAN tethering with the same HTTP API as §3.1.

## 4. Path traversal guards and size caps

All sync transports treat incoming identifiers, filenames and payload sizes as
untrusted. The core guards are in `PeerWifiSync.kt`, `BluetoothPeerSync.kt` and
`UsbSyncManager.kt`, and several are covered by
[PeerWifiSyncTest.kt](../android/app/src/test/java/com/soundgiraffe/app/PeerWifiSyncTest.kt) (lines 114-170).

### 4.1 Wi-Fi/LAN desktop client (`SyncClient.kt`)

| Guard | Implementation |
| --- | --- |
| Track ID in URL | `encodeSegment` percent-encodes the ID for `/files/<id>` (lines 222, 295, 337-338) |
| Download size cap | `MAX_TRACK_BYTES = 256 MiB` (line 92); checks existing size, `Content-Length`, `Content-Range` total, and streamed bytes; deletes the file and throws on overflow (lines 223-226, 243-254, 266-279) |
| Upload size cap | Rejects non-files and `file.length() > 256 MiB` before streaming (lines 291-298) |
| Timeouts | 8 s connect / 15 s read for JSON; 10 s connect / 60 s read for file transfer (lines 326-327, 365-366) |
| Destination name | `SyncScreen.kt:1129, 1463-1470` `safeName()` sanitizes IDs to `[A-Za-z0-9_-]` (≤ 96 chars) before creating files under `getExternalFilesDir(DIRECTORY_MUSIC)` |

`SyncClient` relies on the desktop server's own segment validation for `/files/<id>`
([COMMERCIAL-GRADE.md](COMMERCIAL-GRADE.md#9-security), `src/sync.rs`).

### 4.2 Wi-Fi peer server and client (`PeerWifiSync.kt`)

| Guard | Implementation |
| --- | --- |
| Track ID / extension allowlist | `isSafeTrackId`: 1..128 chars of `[A-Za-z0-9_-]`; `isSafeExtension`: 1..8 alphanumeric (lines 74, 150-155) |
| Path confinement | `isSafePath` rejects blank/NUL paths and any `..` segment (after `\` → `/` normalization), rejects symlinks with `Files.isSymbolicLink`, and requires `canonicalFile.path` to be inside `allowedRoot.canonicalFile.path`; `safeTrackFile` additionally requires the canonical parent to equal the base dir (lines 157-172) |
| Regular-file checks | `isRegularFile` rejects symlinks; `replaceRegularFile` deletes and renames atomically but refuses to replace a symlink (lines 1486-1497) |
| Header limits | `MAX_HEADER_BYTES = 32 KiB`, `MAX_HEADER_LINES = 128`; request line must be 3 tokens with uppercase method, `/`-prefixed target and `HTTP/1.0` or `HTTP/1.1` (lines 65, 75, 111-119, 421-449) |
| Body limits | `MAX_JSON_BYTES = 1 MiB` for delta JSON; `readBody` rejects `Transfer-Encoding` (chunked), missing/invalid `Content-Length` (411), and > limit (413) (lines 66, 451-485, 646-658) |
| Upload limits | `MAX_UPLOAD_BYTES = 128 MiB`, `Content-Length` required (411), `X-SG-Ext` allowlisted, destination and `.tmp` path confined; short reads delete the temp file (lines 67, 529-608) |
| Download limits | `MAX_TRACK_BYTES = 128 MiB`; `parseRange` accepts only single `bytes=` ranges (rejects multi-range and malformed specs); 416 resets partial downloads; streamed cap enforced (lines 68, 126-148, 1122-1194) |
| Other caps | `MAX_CONCURRENT = 8`, `MAX_DISCOVERY_DATAGRAM = 4096`, `MAX_DELTA_ITEMS = 2000`, `MAX_PREFS_JSON_BYTES = 1 MiB` for persisted JSON maps (lines 69-77, 1653-1701) |
| Playlist files | Written/deleted only via `safeTrackFile(filesDir/playlists, id, "sgpl")` and capped at 1 MiB on read (lines 1601-1621) |

`resolveOverlayFile` and `resolveLocalTrackFile` (lines 1448-1484) also recheck
`isSafePath` and `isRegularFile` before serving local files, and refuse
`content://` URIs as raw file paths.

### 4.3 Bluetooth framing and peer sync (`BluetoothSync.kt`, `BluetoothPeerSync.kt`)

- `BluetoothSync.send` rejects embedded `\r`/`\n` and lines > 1 MiB;
  `readLines` accumulates into a `ByteArrayOutputStream` capped at
  `MAX_LINE_BYTES = 1 MiB` and drops the connection if exceeded
  (`BluetoothSync.kt:86-99, 225-267`). Response wait is 30 s.
- `BluetoothPeerSync.decode` (lines 116-139) requires version 1, one of the six
  enum `PeerMessageType` values, a 1..128 char device name, a JSON object
  `payload`, and calls `validatePayload` (lines 871-926) to range-check every
  integer and string length and validate base64 chunk byte counts.
- Caps: `MAX_LINE_BYTES = 1 MiB`, `MAX_FILE_BYTES = 256 MiB`,
  `MAX_SESSION_BYTES = 512 MiB` for both sent and received audio,
  `MAX_CHUNK_DATA_BYTES = 768 KiB`, `MAX_CHUNKS = 65536`,
  `MAX_PLAYLIST_JSON_BYTES = 700 KiB`, `MAX_TEXT_LEN = 4096` (lines 83-94).
- Filename and path guards: `isSafeTrackId`, `isSafeAudioFileName`,
  `sanitizeAudioFileName` (lines 844-869), `verifyConfined` checking canonical
  parent directory (lines 836-842), symlink rejection on final/part files
  (lines 676, 773), chunk staging under `.$trackId.parts` with a `.meta` size
  table, and an assembled size check against `MAX_FILE_BYTES` (lines 660-793).

### 4.4 USB bundle import/export (`UsbSyncManager.kt`)

- Manifest caps: `MAX_MANIFEST_BYTES = 16 MiB`, `MAX_PLAYLIST_BYTES = 4 MiB`,
  `MAX_AUDIO_BYTES = 256 MiB`, `MAX_REVISIONS_BYTES = 1 MiB`, `MAX_NAME_LEN =
  128` (lines 86-91). `readBoundedText`, `writeBoundedText` and `copyBounded`
  enforce byte limits while reading/writing rather than trusting `length()`
  alone (lines 687-749).
- `parseManifest` (lines 119-166) requires `version == 1`, validates every
  `files` key with `isSafeTrackKey` and every relative audio filename with
  `isSafeAudioFileName`, and validates playlist `id` with `isSafeSegment` plus
  `.sgpl` version; invalid manifests are rejected before library changes.
  The guards reject `..`, `/`, `\`, leading `.`, NUL and non-`[A-Za-z0-9_.-]`
  characters.
- `checkBundleAudio` (lines 661-668) rejects symlinks and files > 256 MiB;
  `importBundle` validates `.sgpl` filename stems with `isSafeSegment` before
  reading them (lines 416-434). Copies use temp files plus rename (lines
  687-712, 740-749).

### 4.5 SAF imports, backups, artwork and recordings

- **Playlist import/export (`LibraryScreen.kt`):** SAF `OpenDocument` reads at
  most 4 MiB and detects M3U/M3U8, XSPF, PLS or SGPL by extension, MIME type or
  content; only the user-chosen URI is read, then entries are matched against
  the MediaStore library by id/path/URI/title/filename (unresolved entries are
  skipped). Export writes at most 4 MiB to a user-chosen `CreateDocument` URI.
  No filenames or paths from the playlist are written to disk.
- **Palette skins (`SettingsScreen.kt`, `SkinPaletteCodec.kt`):** `.sgskin`/`.json`
  import reads at most 256 KiB from the SAF URI, requires all palette fields and
  six-digit hex colours, stores up to 32 named palettes in SharedPreferences and
  renders only colours (no bitmap or file-path access).
- **Backup/restore (`BackupManager.kt`):** the JSON format is validated for
  `format == "soundgiraffe-android-backup"` and `version == 1`, capped at
  16 MiB on read, parse and write, and written to a user-chosen SAF URI. The UI
  export calls `includeSecrets = false`, so Last.fm API key/secret/session key
  are omitted while username/enabled are kept. Import is an **unauthenticated
  merge**: playlists/stations are merged by id/name/url, custom skins by name,
  and imported rating/play keys overwrite local preference values; a crafted
  backup can also replace the stored Last.fm config (including credentials) and
  set arbitrary rating/play keys. There is no signature, encryption,
  confirmation prompt or schema allowlist for key names. Backup files exclude
  audio, caches, podcast feeds, queue and pending scrobbles.
- **Remote artwork and lyrics (`LibraryRepository.kt`):** remote JSON is capped
  at 512 KiB and images at 4 MiB with 8 s connect/12 s read timeouts, at most
  3 redirects, `http`/`https` scheme checks, PNG/JPEG magic bytes, 8192 px source
  and 1024 px decoded dimension checks, an 8-entry memory cache and a 32-file
  app-private `files/covers` disk cache (canonical-parent check). LRCLIB lyrics
  responses are capped at 512 KiB (8 s connect/15 s read) and 32 entries are
  cached in SharedPreferences. Both features still allow cleartext URLs where
  the endpoint/redirect uses `http://` and have no certificate pinning.
- **Podcast feeds (`PodcastClient.kt`):** user-entered feed URLs are fetched
  directly with `HttpURLConnection` (15 s connect/read, redirects followed,
  4 MiB response cap); there is no scheme/host allowlist before the cast and no
  redirect limit beyond the platform default. Parsed text is stored only in
  memory; feed URLs and last-refresh timestamps live in SharedPreferences (max
  100 feeds). Episode URLs are passed to Media3 as supplied.
- **Recorder (`RecordingManager.kt`):** MediaRecorder writes only to the
  app-scoped external music `recordings/` directory under a timestamp filename,
  capped at 10 minutes; no user-supplied path is accepted.
- **Waveform analyzer (`WaveformAnalyzer.kt`):** decodes only local
  `file`/`content` URIs (never network streams), with 64 MiB input, 32M decoded
  samples, 15 s decode deadline, 250,000 codec iterations and 2048-bucket caps;
  unsupported/oversized/failed decodes fall back to deterministic synthetic
  peaks. Decoding runs off the main thread and releases extractor/codec
  resources in `finally`.

**Honest caveats:** these guards protect against malformed paths, symlink
escapes and oversized files; they do **not** authenticate data. A validly
named audio or JSON file can still contain arbitrary bytes, a forged
`revisions` timestamp can win a last-write-wins merge, and radio station URLs
are checked only with `startsWith("http")` (`PeerWifiSync.kt`, `UsbSyncManager.kt`,
`LibraryRepository.kt`) — which accepts `http://` and strings like `httpfoo`.
`BluetoothPeerSync.validatePayload` checks types and lengths, not audio codecs
or playlist semantics. `UsbSyncManager.findAudioFile` checks symlinks and the
256 MiB cap on the source path from MediaStore but does not canonicalize it
against a root. Imported backups, playlists and skins are untrusted input, and
exported backups are unencrypted JSON.

## 5. Secret storage

`LibraryRepository.kt` opens one private-mode preferences file:

```kotlin
context.getSharedPreferences("soundgiraffe", Context.MODE_PRIVATE)
```

It stores `sync_host`, `sync_port` and **`sync_token`** in cleartext alongside
ratings, play counts, playlists, radio stations/favorites, skin mode,
custom/synced skin palettes, **Last.fm `api_key`/`api_secret`/`session_key` and
pending scrobbles**, podcast feed URLs/refresh timestamps, the lyrics cache and
`playback_queue_state` (media IDs, position, shuffle/repeat, volume).
`SyncScreen.kt` writes `peer_pairing_code`, `sync_device_id`, sync revisions,
file mtimes, uploaded-file and pushed-play maps into the same `"soundgiraffe"`
preferences file; `UsbSyncManager.kt` uses it for `sync_device_id` and
`usb_sync_revisions`. `BackupManager` can export the Last.fm keys when
`includeSecrets = true` (the Settings UI passes `false`), and a backup import
can overwrite the stored Last.fm config with values from the selected file.

What this means:

- `MODE_PRIVATE` restricts the file to the app UID, and `PasswordVisualTransformation`
  masks the desktop token field on screen, but the token and pairing code are
  **not encrypted at rest** and are not stored in the Android Keystore. A
  rooted device, a physical extraction, or an APK/backup copy can read them.
- `AndroidManifest.xml:26` sets `android:allowBackup="true"` with no
  `android:fullBackupContent` or `android:dataExtractionRules` exclusion rules.
  On devices with Auto Backup enabled, `SharedPreferences` are included in the
  cloud/ADB backup unless excluded, so credentials can leave the device.
- No token expiry, rotation policy or "forget credentials" action exists;
  `saveSyncConfig` overwrites the old value in place.

See [SharedPreferences](https://developer.android.com/reference/android/content/SharedPreferences),
[Android Keystore](https://developer.android.com/privacy-and-security/keystore),
[auto backup](https://developer.android.com/identity/data/autobackup) and the
[application manifest `allowBackup` attribute](https://developer.android.com/guide/topics/manifest/application-element#allowBackup).

## 6. SAF document access, playlists, backups and USB bundles

SAF `OpenDocument` / `CreateDocument` pickers now cover playlist
import/export (`LibraryScreen.kt`, 4 MiB cap), `.sgskin`/`.json` palette
import (`SettingsScreen.kt`, 256 KiB cap) and JSON backup export/import
(`SettingsScreen.kt`, 16 MiB cap) in addition to the USB bundle folder picker.
None of these paths calls `takePersistableUriPermission`, so URI grants are not
reused across restarts. Backup, playlist and skin files are read and written
through `ContentResolver` streams with the caps listed in §4.5.

For USB/MTP bundles, Android does **not** read the bundle through
`ContentResolver` document streams. SAF is used only to choose a directory:

1. `SyncScreen.kt:265-283` launches
   `ActivityResultContracts.OpenDocumentTree()` on **Browse**.
2. `resolveDocumentTreeFile(uri)` (`SyncScreen.kt:1039-1051`) handles
   `file://` URIs directly; for `content://` tree URIs it calls
   `DocumentsContract.getDocumentId(uri)`, splits `volume:relative`, maps
   `"primary"`/`"home"` to `Environment.getExternalStorageDirectory()` and any
   other volume to `/storage/$volume`, and returns the `File` only if
   `isDirectory`.
3. If the provider returns an unmappable document ID — common with USB/MTP or
   virtual document providers — the UI shows "That folder cannot be used as a
   local path" and the user must type a path such as `/sdcard/Download`.
4. `requestUsbBundle` (`SyncScreen.kt:285-294`) passes that `File` to
   `UsbSyncManager.exportBundle` / `importBundle`, which use `java.io.File`,
   `FileInputStream` and `FileOutputStream` under `<root>/SoundGiraffe/`.
   The URI permission is not persisted with `takePersistableUriPermission`, so
   the selection is not reused across app restarts.

Consequences: SAF cannot grant access to arbitrary MTP/USB volumes through this
code path, the typed-path fallback relies on shared-storage permissions, and
the bundle itself is **unencrypted and unsigned plaintext** on removable media.
Anyone who can write to the drive can edit `soundgiraffe-sync.json`, its
`revisions`, `.sgpl` playlists or `audio/` files; path and size checks limit
filesystem damage but provide no authenticity or integrity guarantee.
See [OpenDocumentTree](https://developer.android.com/reference/androidx/activity/result/contract/ActivityResultContracts.OpenDocumentTree),
[Document providers](https://developer.android.com/guide/topics/providers/document-provider)
and [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md#2-usb--mtp-folder-bundle-sync-implemented).

## 7. What is verified today

| Area | Evidence |
| --- | --- |
| Discovery carries no token | `SyncClient.kt:27, 36-74`; `PeerWifiSync.kt:71, 223-257, 351-356`; `PeerWifiSyncTest.kt:21-53` |
| Bearer header on every HTTP request | `SyncClient.kt:329, 368`; `PeerWifiSync.kt:395-401, 1259`; `SyncClientTest.kt:63-75`; `PeerWifiSyncTest.kt:161-170` |
| Traversal, symlink and ID/extension guards | `PeerWifiSync.kt:150-172, 1486-1497`; `PeerWifiSyncTest.kt:114-149` |
| Size caps and framing bounds | `SyncClient.kt:92, 217-322`; `PeerWifiSync.kt:65-77, 451-485, 529-608, 1122-1194`; `BluetoothSync.kt:31, 86-99, 249`; `BluetoothPeerSync.kt:83-94, 660-793, 871-926`; `UsbSyncManager.kt:86-91, 661-749` |
| Local file/import caps | `LibraryScreen.kt` (`MAX_PLAYLIST_BYTES = 4 MiB`); `SettingsScreen.kt` (`MAX_SKIN_FILE_BYTES = 256 KiB`); `BackupManager.kt` (`MAX_BACKUP_BYTES = 16 MiB`); `PodcastClient.kt` (`MAX_FEED_BYTES = 4 MiB`, `MAX_FEEDS = 100`); `LibraryRepository.kt` (512 KiB JSON / 4 MiB image / 512 KiB lyrics, 3 redirects, image magic/dimension checks); `WaveformAnalyzer.kt` (64 MiB input, 32M samples, 15 s decode, local URIs only) |
| Private preferences and masked token field | `LibraryRepository.kt`; `SyncScreen.kt:613-620` |
| Runtime `RECORD_AUDIO` request and recorder bounds | `SettingsScreen.kt` permission launcher; `RecordingManager.kt` (`MAX_RECORDING_MS = 600_000L`, app-scoped `Music/recordings`) |
| Immutable pending intent | `PlaybackService.kt:216` |

Unit tests live in
[`PeerWifiSyncTest.kt`](../android/app/src/test/java/com/soundgiraffe/app/PeerWifiSyncTest.kt)
and
[`SyncClientTest.kt`](../android/app/src/test/java/com/soundgiraffe/app/SyncClientTest.kt)
alongside 10 other JVM test classes (96 `@Test` methods, 0 failures in the
`testDebugUnitTest` XML); there are no tests here for backups, recording,
permission denial, cleartext traffic policy, secrets in backups or
Bluetooth/USB end-to-end security. There are no instrumented tests for those
paths either.

## 8. Honest security recommendations for public deployments

These are **gaps**, not completed hardening. Apply them before distribution to
users outside a personal, trusted network.

**P0 — before public release**

1. **Encrypt sync traffic.** Replace `http://` in `SyncClient.kt` and
   `PeerWifiSync.kt` with HTTPS (TLS with a locally trusted or pinned
   certificate generated at pairing, or mutual TLS), and remove app-wide
   `android:usesCleartextTraffic="true"`. At minimum add a
   [`network_security_config.xml`](https://developer.android.com/privacy-and-security/security-config#cleartextTrafficPermitted)
   that permits cleartext only for loopback and user-chosen local IPs, and
   still encrypt the token. Document that untrusted Wi-Fi requires a VPN until
   TLS lands.
2. **Fix token generation and handling.** Replace the desktop's time+PID
   `ensure_sync_token()` (`src/settings.rs:240-248`) with ≥128 bits from an OS
   CSPRNG and enforce a minimum token length. Increase the 6-character peer
   code entropy, rotate it per pairing/session, remove it from status strings
   and on-screen labels (`SyncScreen.kt:324, 327, 342, 808`), and consider
   `FLAG_SECURE` on the Sync screen.
3. **Make token comparison length-independent.** Hash both sides with a
   fixed-length keyed digest before XOR comparison so
   `PeerWifiSync.constantTimeEquals` (lines 177-184) does not reveal token
   length.
4. **Protect secrets at rest and in backup.** Move `sync_token`,
   `peer_pairing_code` and Last.fm API key/secret/session key to
   `EncryptedSharedPreferences` backed by the Android Keystore (or
   Keystore-encrypted files), exclude `soundgiraffe.xml` from Auto Backup with
   `dataExtractionRules` / `fullBackupContent`, provide a credential-clear
   action, and require confirmation/encryption or signing before exporting or
   importing backups that can overwrite Last.fm credentials and local stats.

**P1 — before shipping peer/Bluetooth features broadly**

5. **Harden the peer Wi-Fi server.** Bind to the active LAN interface rather
   than `0.0.0.0` where possible, add per-IP authentication rate limiting and
   backoff, and cap total bytes per session. A static 6-character code over
   unthrottled HTTP is brute-forceable on an open LAN.
6. **Add application-level Bluetooth authentication.** Pairing/OS bonding is
   not sufficient for a public deployment: require an explicit mutual
   confirmation or challenge-response over the SPP `HELLO` exchange, verify
   peer identity, and reject unsolicited connections rather than trusting every
   RFCOMM client. Note that `BluetoothSync` has no token or encryption of its
   own.
7. **Clean up manifest permissions and exported components.** Add rationale
   text and a settings-link fallback for denied `READ_MEDIA_AUDIO`/
   `POST_NOTIFICATIONS` and for `RECORD_AUDIO` (now used/requested on demand by
   the recorder); request `BLUETOOTH_SCAN` only if discovery is actually
   implemented, otherwise stop relying on `cancelDiscovery()`; validate the
   calling UID/package for `PlaybackService` custom commands and restrict
   `SoundGiraffeCarService.createHostValidator()` away from
   `ALLOW_ALL_HOSTS_VALIDATOR`.
8. **Authenticate USB bundles and backups.** Sign or MAC
   `soundgiraffe-sync.json` and `.sgpl` files (and ideally encrypt the bundle)
   if media crosses machines you do not control; otherwise document clearly
   that `revisions` and audio are forgeable. Treat SAF backups as untrusted
   imports: reject unrequested credential fields, validate key names/lengths
   and ask before merging. Use `DocumentFile`/`ContentResolver` for SAF tree
   access so non-`primary` volumes work without guessing `/storage/$volume`
   paths.

**P2 — quality and validation**

9. **Tighten URL handling.** Replace the `startsWith("http")` radio/server
   checks and direct `URL.openConnection` podcast-feed fetch with a URL parser
   requiring `http`/`https`, a host and no embedded credentials; prefer
   `https`/reject cleartext by default, cap podcast redirects, and require
   `https` for artwork/lyrics/Last.fm endpoints (remote artwork `isHttpUrl`
   currently accepts `http://` and redirects). Validate episode urls before
   handing them to Media3.
10. **Expand negative testing.** Add fuzz/property tests for
    `UsbSyncManager.parseManifest`, `BluetoothPeerSync.decode` / `writeChunk`,
    `PeerWifiSync.applyDelta`, `BackupManager.parseBackupJson`, playlist/M3U/
    XSPF/PLS parsing, `PodcastClient.parseFeed` and `LibraryRepository` artwork
    URL/image validation, plus instrumented tests for permission denial,
    cleartext policy and backup exclusion.

## Related documentation

- [SYNC.md](SYNC.md) — desktop HTTP API, discovery beacon and full-sync workflow.
- [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) — transport setup, USB bundle
  layout and existing security notes.
- [COMMERCIAL-GRADE.md](COMMERCIAL-GRADE.md) — broader desktop/Android security
  audit and prioritised recommendations.
- [ANDROID-SETUP.md](ANDROID-SETUP.md) — pairing the Android companion app.
- [AndroidManifest.xml](../android/app/src/main/AndroidManifest.xml),
  [MainActivity.kt](../android/app/src/main/java/com/soundgiraffe/app/MainActivity.kt),
  [SyncScreen.kt](../android/app/src/main/java/com/soundgiraffe/app/ui/screens/SyncScreen.kt)
