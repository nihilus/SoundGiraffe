# Android Auto support

SoundGiraffe's Android app exposes two complementary interfaces to Android Auto:

- A **Media3 `MediaLibraryService`** (`PlaybackService`) providing playback, a
  browsable media tree, search, and audio effects for the car's media browser.
- A **Car App `CarAppService`** (`SoundGiraffeCarService`) providing SoundGiraffe
  screens built with the Car App `ListTemplate` library.

Both run from the same APK (`com.soundgiraffe.app`, `minSdk 26`, `targetSdk 35`,
`androidx.car.app:app:1.4.0`, `androidx.media3:media3-session:1.4.1`).

Relevant files:

| File | Role |
| --- | --- |
| `android/app/src/main/AndroidManifest.xml` | Car App and playback service declarations, metadata |
| `android/app/src/main/res/xml/automotive_app_desc.xml` | Automotive app descriptor (`media`) |
| `android/app/src/main/java/com/soundgiraffe/app/car/SoundGiraffeCarService.kt` | Car App service, controller bridge, car screens |
| `android/app/src/main/java/com/soundgiraffe/app/playback/PlaybackService.kt` | Media3 playback, browse tree, search, EQ commands |
| `android/app/src/main/res/values/strings.xml` | Car screen titles |

## Manifest declarations

`AndroidManifest.xml` declares:

- `SoundGiraffeCarService` as an exported service with
  `androidx.car.app.CarAppService` action and
  `androidx.car.app.category.MEDIA` category, plus
  `androidx.car.app.minCarApiLevel = 1`.
- `PlaybackService` as an exported service with
  `foregroundServiceType="mediaPlayback"` and intent filters for
  `androidx.media3.session.MediaSessionService` and
  `android.media.browse.MediaBrowserService`.
- `<meta-data android:name="com.google.android.gms.car.application"
  android:resource="@xml/automotive_app_desc" />`, where
  `automotive_app_desc.xml` contains `<uses name="media" />`.
- Notification small icon (`@drawable/ic_launcher_foreground`) and
  `androidx.car.app.theme` (`@style/Theme.SoundGiraffe`).
- `android.hardware.type.automotive` and
  `android.software.car.templates_host` as `required="false"`, so the same APK
  installs on phones and runs in the Desktop Head Unit.
- Permissions used by the media path: `FOREGROUND_SERVICE`,
  `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `POST_NOTIFICATIONS`,
  `READ_MEDIA_AUDIO`, `READ_EXTERNAL_STORAGE` (`maxSdkVersion="32"`),
  `INTERNET`, `ACCESS_NETWORK_STATE`, `RECORD_AUDIO`.

`SoundGiraffeCarService.createHostValidator()` returns
`HostValidator.ALLOW_ALL_HOSTS_VALIDATOR`; there is no host allowlist for car
hosts.

## Media3 browse tree and playback (`PlaybackService`)

`PlaybackService : MediaLibraryService` builds an `ExoPlayer` (with
`setHandleAudioBecomingNoisy(true)`) and a `MediaLibrarySession` with id
`com.soundgiraffe.app` and a `PendingIntent` to `MainActivity` as the session
activity.

### Browse tree

`onGetLibraryRoot` returns a single browsable, non-playable root with id `root`,
titled with `R.string.app_name`. `onGetChildren` builds this tree:

| Parent id | Children |
| --- | --- |
| `root` | Browsable `tracks` ("Tracks"), `playlists` ("Playlists"), `radio` ("Web Radio") |
| `tracks` | All local tracks from `LibraryRepository.loadLocalTracks()`, as playable `MediaItem`s |
| `playlists` | One browsable `playlist:<id>` node per playlist, titled with the playlist name |
| `radio` | All stations from `LibraryRepository.radioStations()`, as playable `MediaItem`s |
| `playlist:<id>` | Local tracks whose ids appear in that playlist's `trackIds` |

`Track.toMediaItem()` sets the track id, `Uri.parse(uri)`, title, artist, album
and genre. `RadioStation.toMediaItem()` sets the station id, `url`, name, genre
(falling back to "Web Radio" as artist) and country as album title.
`onGetItem` resolves a local track or radio station by media id and returns
`LibraryResult.RESULT_ERROR_BAD_VALUE` when neither matches.

### Search and voice play-from-search

- `onSearch` and `onGetSearchResult` filter `loadLocalTracks()` with a
  case-insensitive substring match on title, artist, album and genre.
  `onSearch` calls `session.notifySearchResultChanged(...)` with the result
  count before returning `LibraryResult.ofVoid()`.
- Voice actions that arrive as media items (for example a car voice command
  "play <query>") are handled by `resolveMediaItem(item)` in
  `onSetMediaItems` and `onAddMediaItems`. When
  `item.requestMetadata.searchQuery` is non-blank, the first local track
  matching that query in title, artist, album or genre is substituted for the
  item. Otherwise, a non-blank `mediaId` is looked up in local tracks and then
  radio stations. If neither resolves, the incoming item is passed through
  unchanged. Voice search therefore matches local tracks only; radio stations
  are reachable by `mediaId` or through the browse tree.

### Custom commands and audio effects

`onCustomCommand` handles three session commands and always returns
`SessionResult.RESULT_SUCCESS`:

| Command constant | Arguments | Effect |
| --- | --- | --- |
| `com.soundgiraffe.app.EQ_PRESET` | `preset` (String, default `"Flat"`) | `applyEqPreset` sets band levels for Rock, Pop, Jazz, Classical, Bass Boost, Vocal and Electronic, or a flat 10-band curve |
| `com.soundgiraffe.app.EQ_BAND` | `band` (Int), `level_mb` (Int) | `setEqBand` clamps the level to the device `Equalizer.bandLevelRange` |
| `com.soundgiraffe.app.BASS_BOOST` | `strength` (Int) | `setBassBoost` clamps to 0–1000 |

`attachAudioEffects()` creates Android `Equalizer` and `BassBoost` on the
player's audio session inside a `try/catch`; on devices without an audio FX
stack, these effects are simply unavailable. Preset dB values are multiplied by
100 (millibels) and iterated over `equalizer.numberOfBands`, which is
device-dependent. `onDestroy` releases the effects, session and player.

## Car App screens (`SoundGiraffeCarService`)

`SoundGiraffeCarService : CarAppService` creates a `Session` whose
`onCreateScreen` returns `CarHomeScreen`. A lifecycle observer calls
`CarPlayback.release()` on `ON_DESTROY`. `CarPlayback` holds one
`ListenableFuture<MediaController>` built from a `SessionToken` targeting
`PlaybackService`; `playMediaUri` sets a `MediaItem` with media id, URI, title,
artist and `MEDIA_TYPE_MUSIC`, then prepares and plays it; `eqPreset` sends
`EQ_PRESET_COMMAND` with the `preset` extra.

Every screen uses `ListTemplate` with `Row` items (there is no
`PlaybackTemplate`, `GridTemplate`, or Compose UI in the car session). Rows are
prefixed with a 40-character bracketed LCD-style banner (`lcdBanner`), and
`lcdStatus` renders `PLAY`/`PAUSE`, elapsed/duration (or elapsed only for
streams), `SHUFFLE:ON/OFF` and `REPEAT OFF`/`REPEAT 1`/`REPEAT ALL`.

| Screen | Title / header | Contents |
| --- | --- | --- |
| `CarHomeScreen` | `car_app_name`, `Action.APP_ICON` | LCD main-menu banner, skin banner, and rows for Browse music, Web radio, Now playing, Settings |
| `CarLibraryScreen` | `nav_library`, `Action.BACK` | Skin banner; `empty_library` message when no tracks, otherwise the first 100 local tracks with `artist — album` text; tapping a row calls `playMediaUri` and pushes `CarNowPlayingScreen` |
| `CarRadioScreen` | `nav_radio`, `Action.BACK` | Skin banner; all radio stations with genre text, a ★ prefix for favorites, a favorite `Toggle` calling `toggleRadioFavorite`, and a row tap that plays the station URL and pushes `CarNowPlayingScreen` |
| `CarNowPlayingScreen` | `car_now_playing`, `Action.BACK` | LCD title/artist and status rows; position / duration or `LIVE`; Play/Pause; Seek back 15s and Seek forward 15s (forward clamped to duration when known); Previous; Next; Shuffle toggle; Repeat cycle OFF → ALL → ONE → OFF; when the current item has a media id, a Favorite toggle (5 stars) and five "Rate 1"–"Rate 5" rows that set or clear the rating via `repo.setRating`; skin banner |
| `CarSettingsScreen` | `car_settings`, `Action.BACK` | Skin banner; eight "Equalizer: <preset>" rows (Flat, Rock, Pop, Jazz, Classical, Bass Boost, Vocal, Electronic) sending `EQ_PRESET_COMMAND`; a Skin row that cycles the skin mode |

Screen rows call `invalidate()` after state changes so the template is rebuilt.
Seek steps are 15 seconds (`SEEK_STEP_MS = 15_000L`).

### Skin banner

Car App 1.4.0 does not expose a Header background color setter, so the skin
palette appears as a text banner on every screen:
`Skin: <label>  [chrome <hex> | LCD <hex>]`.

`carSkin` reads `LibraryRepository.skinMode()` and `customSkin()`:

| Stored `SkinMode` | Banner label | Chrome | LCD |
| --- | --- | --- | --- |
| `WINAMP_CLASSIC` | Winamp Classic | `#6E727A` | `#5BEB5B` |
| `WINAMP_MIDNIGHT` | Winamp Midnight | `#2E3540` | `#62F2A2` |
| `CUSTOM` | Custom skin name | `custom.chrome` | `custom.lcd_fg` |
| anything else / `MODERN` | Modern | `#6E727A` | `#5BEB5B` |

Tapping the skin banner or the Settings "Skin" row calls `cycleCarSkin`, which
advances through `MODERN → WINAMP_CLASSIC → WINAMP_MIDNIGHT` (wrapping around)
and persists the choice with `setSkinMode`. A `CUSTOM` skin is displayed but not
in the cycle; cycling from it selects `MODERN` (index 0 because `indexOf` returns
-1). The banner reports the palette only — the car templates themselves keep the
host's standard chrome and cannot render the phone UI's Compose skin widgets.

## Desktop Head Unit (DHU) setup

Full Android toolchain installation is in [ANDROID-SETUP.md](ANDROID-SETUP.md).
To run the car UI on a development host:

1. Install JDK 17, Android SDK Platform 35, Build-Tools 35.0.0+,
   Platform-Tools (`adb`), and the **Android Auto Desktop Head Unit (DHU)**
   from Android SDK extras. Set `ANDROID_HOME` / `ANDROID_SDK_ROOT` to the SDK
   path.
2. Build and install the debug APK on a phone or emulator with Google APIs:

   ```sh
   yes | sdkmanager --licenses
   cd android
   ./gradlew assembleDebug
   ./gradlew installDebug
   ```

   The APK is at `android/app/build/outputs/apk/debug/app-debug.apk`.
3. On the phone (or in Android Auto settings), enable Developer Options →
   **Unknown sources**. Without this, a debug-signed app does not appear in the
   Android Auto launcher even though the manifest is correct.
4. Forward the DHU port over `adb` and start the DHU:

   ```sh
   adb forward tcp:5277 tcp:5277
   "$ANDROID_HOME/extras/google/android_auto/desktop-head-unit/1.9.0/dhu" --usb
   ```

   Use the DHU binary shipped with your SDK extras if the versioned path
   differs. Select **SoundGiraffe** in the DHU launcher; Android Auto starts
   `CarHomeScreen`.

Alternatively, connect a phone running Android Auto and launch SoundGiraffe
from the car's app launcher.

## Troubleshooting

| Symptom | Checks |
| --- | --- |
| SoundGiraffe missing from the car launcher | Enable Developer Options → Unknown sources in Android Auto settings; verify `SoundGiraffeCarService` is exported with `androidx.car.app.CarAppService` and the `MEDIA` category, `automotive_app_desc.xml` has `<uses name="media" />`, and `minCarApiLevel` is 1. Reinstall the APK and restart Android Auto or the DHU. |
| DHU cannot connect / "connection refused" | Verify `adb devices` shows the device, run `adb forward tcp:5277 tcp:5277` while that device is connected, and start the DHU with `--usb` for a USB-connected device. Re-run the `adb forward` after reconnecting the device. |
| "No music found yet" in Browse music or no tracks in voice search | Grant `READ_MEDIA_AUDIO` (or `READ_EXTERNAL_STORAGE` on Android 12 and older) in the phone app's runtime permissions, let MediaStore index the files, or sync the library from the desktop app. `CarLibraryScreen` also caps the list at 100 tracks. |
| Car rows appear but playback does nothing | Confirm `PlaybackService` is exported and can start as a `mediaPlayback` foreground service, and that notification permission is granted. `CarPlayback` connects asynchronously to the session; a null controller makes row taps no-ops. Check `logcat` for `PlaybackService` / `SoundGiraffeCarService`. |
| No equalizer effect in the car | `CarSettingsScreen` sends `EQ_PRESET_COMMAND` through `CarPlayback.eqPreset`; `PlaybackService` silently skips EQ when the device has no `Equalizer` audio FX stack. `setEqBand` and `setBassBoost` commands are not exposed as car UI rows. |
| Skin banner does not change the car chrome | Expected: Car App 1.4.0 templates do not allow a custom header/background palette. The banner shows the active skin's chrome and LCD hex values and persists the mode for the phone UI; custom skins are shown but are not part of the car skin cycle. |
| Ratings do not stick or are missing for a stream | Ratings are keyed by the current `MediaItem.mediaId`; `CarNowPlayingScreen` shows rating rows only when that id is non-blank. Radio stations are playable from Car App rows but ratings are intended for local tracks. |
| Playlists not shown in the car screens | Playlists are exposed in the `Media3` browse tree (`root → playlists → playlist:<id>`) for car media browsers, not as a dedicated `CarAppService` screen. |
| Car voice search does not find a radio station | `resolveMediaItem` resolves `requestMetadata.searchQuery` against local tracks only; radio stations can be selected by `mediaId` or via the Web Radio browse/screen list. |
