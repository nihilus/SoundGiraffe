# SoundGiraffe for Android

Kotlin + Jetpack Compose Material3 companion app for SoundGiraffe. It shares
ratings, playlists, radio stations and skins with the desktop sync server,
plays local audio and web radio through Media3/ExoPlayer, and exposes a media
browse tree plus a Car App service for Android Auto.

## Required installs

1. **JDK 17** (Android Gradle Plugin 8.x requires it; check `java -version`).
2. **Android Studio** (Ladybug or newer) or the standalone Android command-line
   tools, with **Android SDK Platform 35**, Build-Tools 35.0.0+, Platform-Tools
   (`adb`) and an emulator image (API 30+ with Google APIs).
3. **Android Auto Desktop Head Unit (DHU)** from Android SDK extras (or the
   Android Auto app on a phone) to test the car UI, plus `adb` forwarding.
   Enable Developer Options → "Unknown sources" in Android Auto settings.

Set `ANDROID_HOME` / `ANDROID_SDK_ROOT` to your SDK path. Full details and
troubleshooting are in [../docs/ANDROID-SETUP.md](../docs/ANDROID-SETUP.md).

## Build, test and install

```sh
yes | sdkmanager --licenses
cd android
./gradlew testDebugUnitTest   # 96 JUnit tests across 12 classes
./gradlew assembleDebug
# APK: android/app/build/outputs/apk/debug/app-debug.apk
./gradlew installDebug        # device or emulator connected via adb
```

The manifest requests media audio access (plus notifications on API 33+).
`RECORD_AUDIO` is requested on demand from Settings when recording starts;
`BLUETOOTH_CONNECT` is requested for peer sync. Run Android Auto with the
DHU after installing the APK:

```sh
adb forward tcp:5277 tcp:5277
"$ANDROID_HOME/extras/google/android_auto/desktop-head-unit/1.9.0/dhu" \
  --usb   # or the DHU binary shipped with your SDK extras
```

## Feature overview

- **Library and playback:** MediaStore browsing (Tracks, Artists, Albums,
  Genres, Playlists), search with fielded `QueryParser` filters (`rating>=4`,
  quoted text, `AND` terms), star ratings, duplicate-finder dialog, persistent
  Media3 queue/playback state across restarts, 10-band EQ/bass boost, a live
  AudioFX `Visualizer` FFT spectrum/waveform overlay, and a routed Waveform
  screen with decoded local peaks (synthetic fallback), zoom, seek and A–B loop.
- **Art, lyrics and Last.fm:** embedded cover art with remote iTunes Search /
  MusicBrainz + Cover Art Archive fallback, on-demand LRCLIB lyrics with synced
  LRC highlighting, auto-scroll and click-to-seek, plus manual and automatic
  Last.fm now-playing/scrobbling with a capped pending queue.
- **Playlists, podcasts and radio:** local playlists with SAF import
  (M3U/M3U8/XSPF/PLS/SGPL) and export (M3U/XSPF/SGPL), RSS podcast
  subscriptions with episode playback, Radio Browser search and favorites.
- **Skins and data:** nine themes including polished Modern Light/Dark and
  classic skins, SAF import of `.sgskin`/`.json` palettes, a synced/imported
  skin list, a custom professional launcher/notification icon, SAF JSON
  backup/restore, and a microphone AAC `.m4a` recorder.
- **Sync and car:** desktop Sync v1 over Wi-Fi (UDP discovery), USB bundle
  export/import, phone-to-phone Wi-Fi/Bluetooth SPP sync, and Android Auto
  browse/playback templates.

## App layout

| Component | Role |
| --- | --- |
| `SoundGiraffeApplication` | Lazy `LibraryRepository` (MediaStore + SharedPreferences + sync state) |
| `MainActivity` | Runtime audio/notification permissions, Compose root, skin-themed bottom navigation |
| `ui/theme/Skin.kt` | Nine skin modes, shared palette/`SkinColors`, `LcdPanel`, `WinampBevelButton`, `StarRating`, live `SpectrumBars` |
| `ui/screens/LibraryScreen.kt` | Tabs, search/advanced query, ratings, duplicate dialog, playlist editing and SAF import/export |
| `ui/screens/NowPlayingScreen.kt` | LCD marquee, transport, seek, volume, live spectrum, artwork, synced LRC lyrics |
| `ui/screens/RadioScreen.kt` | Station list, favorites, Radio Browser search, custom stations |
| `ui/screens/PodcastScreen.kt` | Podcast RSS subscriptions, refresh, episode list and Media3 playback |
| `ui/screens/EqualizerScreen.kt` | 10 bands, presets and bass boost via Media3 custom session commands |
| `ui/screens/MixerConsoleScreen.kt` | Channel strips, 8 EQ presets, bass/normalize/crossfade controls and simulated meters |
| `ui/screens/LastFmScreen.kt` | Last.fm credentials, manual scrobbling/love/info/similar, pending queue and flush |
| `ui/screens/SettingsScreen.kt` | Skin picker/import, backup/restore, recorder permission/controls, Android Auto info |
| `ui/screens/SyncScreen.kt` | Desktop host/port/token, discovery, full/push/pull sync, USB and Bluetooth peer sync |
| `ui/screens/WaveformScreen.kt` | Routed from Now Playing: decoded local peaks (synthetic fallback), zoom/ruler, click/drag seek, A–B loop |
| `data/LibraryRepository.kt` | MediaStore, prefs, ratings/plays, radio, skins, embedded/remote artwork, LRCLIB lyrics |
| `data/WaveformAnalyzer.kt` | Bounded MediaExtractor/MediaCodec peak decoder and deterministic synthetic fallback |
| `data/LrcParser.kt` | LRC timestamp parsing, active-line index and plain-text fallback |
| `data/AudioVisualizer.kt` | AudioFX `Visualizer` 24-band spectrum and waveform capture |
| `data/PlaylistCodecs.kt`, `data/SgplCodec.kt` | XSPF/PLS/M3U/SGPL codecs and SGPL rule evaluation |
| `data/QueryParser.kt`, `data/DuplicateFinder.kt` | Fielded query matching and duplicate grouping |
| `data/PodcastClient.kt` | RSS fetch/parse and `PodcastStore` preferences |
| `data/LastFmClient.kt` | Signed/unsigned Last.fm requests and `LastFmStore` pending scrobbles |
| `data/SkinPaletteCodec.kt`, `data/BackupManager.kt` | `.sgskin` JSON palette codec and JSON backup export/import |
| `data/RecordingManager.kt` | MediaRecorder AAC `.m4a` capture with 10-minute cap |
| `playback/PlaybackService.kt` | Media3 playback, queue persistence, effects/visualizer, Last.fm hooks, notification controls, browse tree |
| `car/SoundGiraffeCarService.kt` | Android Auto Car App `ListTemplate` screens and text skin banner |

## Honest gaps

- No MediaStore filesystem walker and no Android tag reading or writing; library
  metadata comes from MediaStore columns only.
- No `.wsz`/`.zip` bitmap skin loading (palette-only `.sgskin`/`.json` works);
  Android Auto shows a text banner only, with no skin bitmaps, cover art or
  lyrics.
- No gapless playback, ReplayGain/EBU R128 loudness, preamp, stereo balance,
  crossfade, FX chain or real mixer meters; MixerConsole strips/normalize/
  crossfade are persisted UI state and EQ/bass reach `PlaybackService`.
- No lyrics.ovh fallback or embedded/`.lrc` sidecar lyric reading, no automatic
  lyric fetch, no file organizer, plugin host, offline audio edits, multitrack
  editing or undo history, no ICY `StreamTitle`, no autoplaylist rule editor,
  no queue screen/reorder, no Last.fm `auth.getSession` UI, no podcast
  auto-refresh/download/listened state, and no Android CI or instrumented tests.
- Recording is microphone-only AAC `.m4a` (10 minutes max, no pause/cancel UI);
  backup/restore excludes audio, caches, podcast feeds, queue and pending
  scrobbles, and is unencrypted/unsigned. `WaveformScreen` is single-track only
  (decoded peaks or synthetic fallback) with no multi-lane or clip-editing
  timeline.

See [../docs/FEATURE-MATRIX.md](../docs/FEATURE-MATRIX.md),
[../docs/PARITY.md](../docs/PARITY.md) and
[../docs/ANDROID-SECURITY.md](../docs/ANDROID-SECURITY.md) for the detailed
feature and security audit.
