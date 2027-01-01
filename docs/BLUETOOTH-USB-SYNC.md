# PC ↔ Android sync transports (Wi-Fi, USB/MTP, Bluetooth)

SoundGiraffe offers three ways to move playlists, audio files and metadata
between the desktop app and the Android companion app. All of them carry the
same library representation (tracks, ratings, play counts, `.sgpl` playlists,
radio stations and favorites; see [SGPL.md](SGPL.md)), but they differ sharply
in what is actually implemented and how much setup they need.

| Transport | Code | Status |
| --- | --- | --- |
| Wi-Fi / LAN HTTP sync | `src/sync.rs`, `android/app/src/main/java/com/soundgiraffe/app/data/SyncClient.kt`, `SyncScreen.kt` | Implemented, primary two-way transport; bearer-token auth; see [SYNC.md](SYNC.md) |
| USB / MTP folder bundle | `src/usb_sync.rs`, `src/app.rs`, `src/main.rs`, `android/app/src/main/java/com/soundgiraffe/app/data/UsbSyncManager.kt` | Implemented on both sides; offline export/import through a plain folder |
| Bluetooth PAN tethering | Uses the unchanged Wi-Fi/LAN HTTP API | Works today with mobile data and Wi-Fi disabled; no special sync code |
| Bluetooth SPP (RFCOMM) | `android/app/src/main/java/com/soundgiraffe/app/data/BluetoothSync.kt`, `SyncScreen.kt` | Android framing only; **no cross-platform desktop RFCOMM listener in this repository**, and Android 12+ permissions are not declared in the manifest |

## 1. Wi-Fi / LAN HTTP sync (implemented)

The desktop opt-in HTTP server in `src/sync.rs` listens on port `4783` by
default, binds `0.0.0.0` when sync is enabled (`Settings::sync_bind_address()`),
and requires `Authorization: Bearer <sync_token>` on every request including
`GET /api/v1/ping`. `SyncClient.kt` implements the client. The API and the
full two-way **Full Sync (playlists + files + metadata)** workflow, including
`.sgpl` playlists, audio download/upload (`Range` resume) and the revision-based
last-write-wins delta merge, are documented in [SYNC.md](SYNC.md).

UDP discovery (`DISCOVERY_PORT = 4784` in `src/sync.rs` and `SyncClient.kt`)
finds desktops on the same broadcast domain; **Find Desktop on Wi-Fi** uses it,
and manual host entry works on any routable TCP path.

## 2. USB / MTP folder-bundle sync (implemented)

`src/usb_sync.rs` (desktop) and `UsbSyncManager.kt` (Android) read and write the
same plain-folder bundle, so a USB stick, SD card or MTP share can carry a
snapshot between machines that share no network.

### Bundle layout

`<root>/SoundGiraffe/` is the bundle directory on Android
(`UsbSyncManager.BUNDLE_DIR = "SoundGiraffe"`):

```text
<root>/SoundGiraffe/
├── soundgiraffe-sync.json      # UsbManifest, version 1
├── audio/
│   └── <safe-filename>         # audio payloads, keyed by track id in "files"
└── playlists/
    └── <safe-id>.sgpl          # native .sgpl playlists, version 1
```

`soundgiraffe-sync.json` (`UsbManifest` in `src/usb_sync.rs`, `UsbManifest` in
`UsbSyncManager.kt`) contains:

| Field | Meaning |
| --- | --- |
| `version` | Bundle format version, always `1` (`BUNDLE_VERSION` / `VERSION`); other versions are rejected |
| `device_id` | Exporter's device identifier (`"desktop"` on desktop CLI/GUI, `"android-<uuid>"` on Android) |
| `created_ms` | Export timestamp, Unix epoch milliseconds |
| `revisions` | Last-write-wins timestamp map keyed by `track:<id>`, `playlist:<id>`, `station:<id>`, `favorite:<id>`, `library`, `radio` |
| `tracks` | Full `Track` metadata objects (id, path, title, artist, album, genre, year, duration, rating, play_count, ...) |
| `playlists` | Full `.sgpl` version 1 playlist objects (`format: "sgpl"`, `version: 1`, `id`, `name`, `mixing`, `rules`, `entries`, `metadata.source: "usb"`, ...) |
| `stations` | Radio stations (id, name, url, genre, country, bitrate) |
| `files` | Map of `track_id` → relative filename inside `audio/` |

Audio filenames are generated as `<safe-track-id-prefix>-<safe-stem>.<ext>`
(with `-N` suffixes for collisions) using ASCII `[A-Za-z0-9_-]` segments capped
at 128 characters. Playlist files are `<safe-playlist-id>.sgpl`. Manifest
`files` paths and playlist `id`s are validated against traversal (`..`, `/`,
`\`, leading `.`, NUL, absolute paths) before any library changes are made.

**Important path detail:** `export_bundle(dir, ...)` / `import_bundle(dir, ...)`
in `src/usb_sync.rs` write `soundgiraffe-sync.json`, `audio/` and `playlists/`
**directly into `dir`**, not into a `SoundGiraffe` subfolder. Android always
adds `SoundGiraffe/` to the chosen root. When using the desktop CLI/GUI with a
drive that Android will read, pass `<drive>/SoundGiraffe` as `DIR` (create that
folder first), or move the desktop's bundle into a `SoundGiraffe` folder on the
drive.

### Desktop entry points

- GUI: **↔ USB Bundle** in the menu (or **USB bundle (offline fallback)** on the
  Android Sync panel) in `src/app.rs` → **Export to USB…** / **Import from USB…**,
  pick the bundle folder, then **Export Bundle** / **Import Bundle**.
- CLI (`src/main.rs`):

  ```sh
  soundgiraffe --usb-export /media/USB/SoundGiraffe
  soundgiraffe --usb-import /media/USB/SoundGiraffe
  ```

  Export prints track/playlist/station/file counts and exit status `3` when any
  item failed; import prints added/updated tracks, files copied, playlists and
  stations merged, conflicts and errors.

- Library API: `export_bundle`, `import_bundle` and `bundle_status` in
  `src/usb_sync.rs`. Export skips missing or oversized audio files, still writes
  a valid manifest for the files that succeeded, and returns the collected
  errors joined by `"; "`. Import rejects a malformed or unsafe manifest before
  modifying the library and reports per-item failures in `UsbImportReport::errors`.

### Android entry points

In SoundGiraffe → **Sync** → **Offline fallbacks** (`SyncScreen.kt`):

1. Set **USB / shared folder root** (defaults to external storage root, e.g.
   `/sdcard`), or tap **Browse** to pick a document tree. `resolveDocumentTreeFile`
   converts a SAF `content://` tree URI to a local `File` for internal storage
   volumes; if the provider cannot be resolved to a local path (common with MTP
   or virtual documents), type a local path such as `/sdcard/Download` instead.
2. Tap **Export USB Bundle** or **Import USB Bundle**. The screen calls
   `UsbSyncManager.exportBundle(context, root, repository)` or
   `UsbSyncManager.importBundle(context, root, repository)` on `Dispatchers.IO`
   and shows `Exported/Imported USB bundle in <root>/SoundGiraffe: …` plus up
   to three error lines.

`UsbSyncManager.exportBundle` writes the app's local tracks
(`repository.loadLocalTracks()`), playlists and radio stations into
`<root>/SoundGiraffe`, copying audio from the track path or the app's external
music directory. `UsbSyncManager.importBundle` copies audio into
`context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)` as
`<safe-track-id>.<ext>`, calls `MediaScannerConnection.scanFile`, and merges
playlists, stations and favorites.

### Step-by-step: PC → USB/MTP drive → Android

1. On the desktop, choose **Export to USB…** (or run
   `soundgiraffe --usb-export <drive>/SoundGiraffe`).
2. Eject the drive / finish the MTP transfer and connect it to Android.
3. On Android, open **Sync → Offline fallbacks**, set **USB / shared folder
   root** to the drive's root (the directory *containing* `SoundGiraffe`), and
   tap **Import USB Bundle**.
4. Check the status line for imported tracks, files copied, playlists, stations
   and conflicts; any skipped files appear in the error text.

### Step-by-step: Android → USB/MTP drive → PC

1. On Android, open **Sync → Offline fallbacks**, choose the drive root, and tap
   **Export USB Bundle**. This writes `<root>/SoundGiraffe/`.
2. Connect the drive to the PC.
3. On the desktop, choose **Import from USB…** pointing at
   `<drive>/SoundGiraffe` (or run `soundgiraffe --usb-import
   <drive>/SoundGiraffe`). Imported audio lands under
   `<config_dir>/synced/`; playlists are written to
   `<config_dir>/playlists/<id>.sgpl`, and `library.json` / `radio.json` are
   saved.

### Conflict handling (LWW) and size caps

Imports merge with **last-write-wins (LWW)** on millisecond revisions. The
desktop keeps its revision map in `<config_dir>/usb_sync_revisions.json`;
Android keeps `usb_sync_revisions` in SharedPreferences (`soundgiraffe`). For
each `track:<id>`, `playlist:<id>` and `station:<id>`, the incoming timestamp
comes from `manifest.revisions` (falling back to `.sgpl` `modified_ms` for
playlists, or `manifest.created_ms` for tracks/stations); an incoming revision
greater than the stored one is applied and recorded, equal is a no-op, and an
older one is skipped and counted as a conflict. `favorite:<id>` keys union
radio favorites. Existing local rating, play count, `last_played` and lyrics
are preserved when importing a track on desktop; Android only fills an empty
local rating or raises a lower local play count. Identical audio files are not
recopied (byte comparison).

Enforced limits on both sides:

| Limit | Value |
| --- | --- |
| Audio file (export / import) | 256 MiB (`MAX_AUDIO_BYTES`); larger files are skipped with an error |
| Manifest `soundgiraffe-sync.json` | 16 MiB (`MAX_MANIFEST_BYTES`) |
| Playlist `.sgpl` file | 4 MiB (`MAX_PLAYLIST_BYTES`) |
| Revisions state | 1 MiB (`MAX_REVISIONS_BYTES`) |
| Path/ID segments | ≤ 128 ASCII `[A-Za-z0-9_-]` chars, no leading `.`, `..` or separators |
| Bundle / `.sgpl` version | `1` only |
| Import file types | Regular files only; symlinks rejected |

Not transferred by the USB bundle: skin palettes, now-playing state, and audio
files that are missing or above 256 MiB.

## 3. Bluetooth

### Option A — Bluetooth PAN tethering (works today)

Bluetooth PAN gives the phone and desktop an IP link, so the phone becomes an
ordinary TCP peer and the **existing Wi-Fi/LAN HTTP sync API works unchanged**
with mobile data and Wi-Fi disabled. No Bluetooth sync code is involved: the
desktop runs `src/sync.rs` as usual and the Android `SyncClient.kt` talks HTTP
to it.

With the desktop acting as the PAN gateway, the sync endpoint is
`http://192.168.44.1:4783`:

1. Pair the phone and desktop in OS Bluetooth settings (pairing steps below).
2. Enable Bluetooth PAN / tethering so a `192.168.44.x` network is established,
   and verify the desktop's address on that interface (`ip addr` on Linux,
   `ipconfig` on Windows) and that the desktop sync server is listening on
   `0.0.0.0:4783` (default when sync is enabled, or `--bind 0.0.0.0`).
3. In Android → **Sync**, set **Desktop host (IP)** to `192.168.44.1`,
   **Port** to `4783`, and **Token** to the desktop sync token. Tap **Ping
   (Wi-Fi)**, **Sync with desktop** or **Full Sync over Wi-Fi** as normal.
   You can turn off mobile data and Wi-Fi on the phone; keep Bluetooth on.

`192.168.44.1` is the conventional Bluetooth PAN gateway address, but check
which device is the PAN host: if Android's own **Bluetooth tethering** is used,
the phone is `192.168.44.1` and the desktop gets a `192.168.44.x` address — in
that case enter the *desktop's* PAN address in the Sync screen (the phone does
not run an HTTP sync server). **Find Desktop on Wi-Fi** uses UDP broadcast on
4784 and is intended for LAN discovery; over PAN, enter the host IP manually.
Expect considerably lower throughput than Wi-Fi, which matters for full audio
transfers.

### Option B — Android SPP (RFCOMM) JSON messages (Android side only)

`android/app/src/main/java/com/soundgiraffe/app/data/BluetoothSync.kt`
implements Bluetooth Serial Port Profile (SPP) framing:

- Service UUID `00001101-0000-1000-8000-00805F9B34FB` (`SPP_UUID`), service
  name `"SoundGiraffe"`.
- Messages are UTF-8, **newline-delimited JSON** carrying the same kind of
  payloads as the HTTP sync API (`src/sync.rs`); each line is capped at
  1 MiB (`MAX_LINE_BYTES = 1024 * 1024`), and embedded `\n` / `\r` in `send()`
  are rejected.
- `connect(address, onLine)` opens an RFCOMM client to a paired MAC address and
  delivers parsed lines on a daemon thread; `send(socket, jsonLine)` writes one
  flushed line; `startServer(callback)` listens for SPP clients and replies to
  each line with `callback(line)`.
- **Sync → Offline fallbacks → Bluetooth paired devices** in `SyncScreen.kt`
  lists `adapter.bondedDevices` and uses reflection to call
  `BluetoothSync.connect` if that class is present in the build. The reflection
  bridge only supplies a `String` address argument and passes `null` for the
  required `onLine` callback, so it fails even when `BluetoothSync` is compiled
  in and permissions are granted; it is a best-effort hook, not a working
  connection flow.

**Desktop limitation, stated plainly:** there is **no pure-Rust cross-platform
RFCOMM listener** in this project. `src/sync.rs` speaks TCP HTTP only, and
`Cargo.toml` has no Bluetooth crate. Desktop RFCOMM support must be provided by
the host OS — Linux BlueZ (`rfcomm bind` / SDP registration using the SPP
UUID), Windows BTHRFCOMM / virtual COM port or WinRT RFCOMM, or macOS
IOBluetooth (`IOBluetoothRFCOMMChannel`) — and bridged to the JSON sync
handler by external code. Nothing in the desktop binary opens an RFCOMM socket
or answers SPP JSON messages on its own, so **SPP is not a working
end-to-end PC ↔ Android sync transport out of the box**. Use PAN (Option A),
Wi-Fi/LAN or USB bundles instead.

**Android permission gap, stated plainly:** `BluetoothSync.kt` documents that
callers must declare `BLUETOOTH_CONNECT` and `BLUETOOTH_SCAN` and request them
at runtime on Android 12 (API 31)+. However,
`android/app/src/main/AndroidManifest.xml` currently declares neither
permission, and `SyncScreen.kt` only checks `BLUETOOTH_CONNECT` without issuing
a permission request. On Android 12+ the button therefore stops at
"Bluetooth permission required" until the manifest permissions and runtime
request are added. On older Android versions the legacy Bluetooth permissions
are likewise absent from the manifest.

### Pairing steps

1. On the desktop, open Bluetooth settings and make the PC discoverable
   ("Discoverable", "Pair with a new device", etc.).
2. On Android, open **Settings → Connected devices / Bluetooth → Pair new
   device**, select the desktop, and confirm the same passkey on both devices.
3. For **PAN**, additionally enable Bluetooth tethering / PAN networking on the
   host side, verify the IP addresses, and use the Sync screen as described in
   Option A.
4. For **SPP**, note the desktop's Bluetooth MAC address; the desktop must run
   an OS-level RFCOMM listener on UUID `00001101-0000-1000-8000-00805F9B34FB`
   before Android's `BluetoothSync.connect(address, ...)` can succeed.

### Android permissions

| Permission | When | Used for |
| --- | --- | --- |
| `android.permission.BLUETOOTH_CONNECT` | Android 12 (API 31)+, runtime "Nearby devices" | Adapter state, `bondedDevices`, RFCOMM client/server sockets (`BluetoothSync.kt`, `SyncScreen.kt`) |
| `android.permission.BLUETOOTH_SCAN` | Android 12 (API 31)+, runtime "Nearby devices" | `adapter.cancelDiscovery()` before connecting (`BluetoothSync.kt`) |
| `android.permission.INTERNET` | All versions (already declared in `AndroidManifest.xml`) | Local HTTP sync over Wi-Fi/LAN or Bluetooth PAN |
| `android.permission.READ_MEDIA_AUDIO` / `READ_EXTERNAL_STORAGE` (≤ 32) | Already declared | Reading local audio for export |

`BluetoothSync.kt` catches `SecurityException` and returns `false`, `null` or a
failed `Result` when permissions are missing rather than crashing. As noted
above, the two Bluetooth permissions are **not yet declared** in
`AndroidManifest.xml`.

## 4. Security notes

- **HTTP sync is plaintext.** Every HTTP/PAN request requires the bearer token
  and `src/sync.rs` compares it in constant time, but the token and all library
  data travel unencrypted. Only enable LAN/PAN binding on a trusted network and
  pair with trusted devices; keep the token private. Android's manifest sets
  `usesCleartextTraffic="true"`. Note that `ensure_sync_token()` in
  `src/settings.rs` derives the default token from system time and PID rather
  than a CSPRNG — use **Generate** or a strong manual token if the network is
  shared.
- **SPP framing has no application-level authentication.** `BluetoothSync.kt`
  checks line length and framing only; it does not verify a sync token or
  schema. Pairing/OS bonding is the sole gate, and payloads are not encrypted
  by the app. Do not pair with unknown devices or accept unsolicited SPP
  connections.
- **USB bundles are unencrypted, unsigned plaintext.** Anyone with the drive
  can read the audio and JSON and can edit `soundgiraffe-sync.json` (including
  `revisions` to win a later LWW merge). Copy bundles only via media and
  machines you trust. Traversal checks, symbol-link rejection and size caps
  protect against malformed or hostile bundle files, not against tampering.
- **Do not use public Wi-Fi or public Bluetooth** for sync. Bluetooth pairing
  and PAN should be enabled only for the devices you own.

## 5. Troubleshooting

| Symptom | What to check |
| --- | --- |
| PAN ping / Full Sync fails with "Sync HTTP …" or timeout | Verify the PAN interface address on both devices (`192.168.44.1` only if the desktop is the PAN gateway), that the desktop sync server is enabled and bound to `0.0.0.0:4783`, that the desktop firewall allows inbound TCP `4783`, and that the token matches exactly. Disable mobile data/Wi-Fi on the phone one at a time to confirm traffic is over PAN. |
| "Find Desktop on Wi-Fi" finds nothing over PAN | Discovery uses UDP `4784` broadcast for LAN; enter the desktop's PAN IP and port manually in **Sync**. |
| "Bluetooth permission required" | Android 12+ requires `BLUETOOTH_CONNECT` (and `BLUETOOTH_SCAN` for discovery cancellation). `AndroidManifest.xml` does not currently declare them, so SPP cannot be granted until that is fixed; use Wi-Fi/LAN, PAN or a USB bundle meanwhile. |
| "No paired Bluetooth devices" / "BluetoothSync.connect is not available in this build" / "BluetoothSync.connect failed" | Pair the desktop in Android Bluetooth settings first; the SPP button relies on `BluetoothSync` being compiled into the APK, an OS-level RFCOMM peer on the desktop, and a callable `connect(address, onLine)` bridge (the current reflection bridge passes `null` for `onLine`). There is no desktop RFCOMM listener in this repository. |
| Android USB picker error "That folder cannot be used as a local path" | SAF/MTP tree URIs cannot always be mapped to a `File`; type a local path such as `/sdcard/Download` as the USB root, or use internal storage. |
| Desktop bundle not seen by Android (or vice versa) | Desktop `--usb-export DIR` / GUI writes directly into `DIR`; Android expects `<root>/SoundGiraffe/`. Pass `<drive>/SoundGiraffe` on the desktop. |
| "unsupported bundle version N; expected 1" or "unsupported .sgpl version N" | Both sides accept version 1 only; regenerate the bundle with the current app. |
| Audio files silently skipped in USB export | Source file missing, unreadable, symlink, or larger than the 256 MiB per-file cap; see the error list printed by `--usb-export` / `BundleResult.errors`. |
| Changes overwritten or reported as conflicts on USB import | LWW compares millisecond revisions in `revisions` (and `usb_sync_revisions.json` / `usb_sync_revisions`); an older bundle cannot overwrite newer local state. Export a fresh bundle from the device with the newest changes, or reconcile by hand. |
| Skin palettes or now-playing state missing after USB sync | Not part of the USB bundle format; use Wi-Fi/LAN HTTP sync for those. |

## Related files

- `src/sync.rs`, `docs/SYNC.md` — HTTP sync API, discovery and full-sync workflow.
- `src/usb_sync.rs`, `tests/usb_sync.rs`, `src/app.rs`, `src/main.rs` — desktop USB bundle format, GUI/CLI entry points.
- `android/app/src/main/java/com/soundgiraffe/app/data/UsbSyncManager.kt`, `SyncClient.kt`, `BluetoothSync.kt`, `ui/screens/SyncScreen.kt` — Android transports and UI.
- `src/sgpl.rs`, `docs/SGPL.md`, `android/app/src/main/java/com/soundgiraffe/app/data/SgplCodec.kt` — `.sgpl` version 1 playlist format.
