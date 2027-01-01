# SoundGiraffe

SoundGiraffe is a music library manager and player. The
desktop application is written in Rust with [egui](https://github.com/emilk/egui)/[eframe](https://github.com/emilk/eframe),
and an Android companion app shares the library, playlists, ratings and playback
state over the built-in sync server.

Its layout, icon pipeline, settings handling, plugin host and CI workflow follow
the conventions of [HexCraft](https://github.com/markus/HexCraft) and
[DecompilationCraft](https://github.com/markus/DecompilationCraft): a native
toolbar/menu + dock layout, theme-aware visuals, hand-rolled settings, a
`*.sgplugin` manifest host with a stable C ABI, compiled-in raster icons and a
cross-platform CI matrix.

## Screenshots

UI previews rendered from the desktop themes and Android skins (illustrative renders, not live captures):

| | |
| --- | --- |
| ![SoundGiraffe desktop in Modern Dark](docs/screenshots/desktop-modern-dark.png)<br>Desktop — Modern Dark: media tree with counts, track table, Now Playing card and bottom player bar (UI preview) | ![Desktop — Chrome skin](docs/screenshots/desktop-chrome.png)<br>Desktop — Chrome skin: brushed silver chassis, green LCD, 10-band equalizer and playlist (UI preview) |
| ![Winamp Classic (90s)](docs/screenshots/desktop-winamp-classic.png)<br>Winamp Classic (90s) — dark slate-indigo player with green LCD clock, scrolling marquee, stepped spectrum, 10-band equalizer and black-green playlist (UI preview) | Also ships `tools/skins/xmms-90s.sgskin` (XMMS 90s: dark blue/black LCD, teal-green text) and `tools/skins/audacity-classic.sgskin` (Audacity Classic: light gray toolbar, blue track lanes, dark waveform panel). |
| ![SoundGiraffe Android phone](docs/screenshots/android-phone.png)<br>Android phone — Material 3 dark library with floating navigation, Now Playing hero card, LCD panel and track list (UI preview) | ![SoundGiraffe Android Auto](docs/screenshots/android-auto.png)<br>Android Auto — dark car list template with SoundGiraffe library rows (UI preview) |

## Features

- **Music library**: recursive scan of `.mp3`, `.flac`, `.ogg`, `.opus`, `.m4a`,
  `.aac`, `.wav`, `.wma` using `lofty` tag reading; title, artist, album, album
  artist, year, genre, track/disc numbers, duration, size, rating, play count,
  last played, lyrics and embedded cover art.
- **Metadata & tags**: built-in ID3v1 / ID3v2.2–2.4 parser, ID3 tag editing and
  filename auto-tagging; cover art from embedded APIC/PIC, iTunes Search API and
  MusicBrainz / Cover Art Archive; lyrics from ID3 USLT, `.lrc` sidecars, LRCLIB
  and lyrics.ovh with timestamp-aware display. See
  [docs/COVER-ART-LYRICS.md](docs/COVER-ART-LYRICS.md).
- **Views**: Now Playing (cover, lyrics, progress bar), Tracks, Artists, Albums,
  Genres, Recent, Top Rated, Playlists, Autoplaylists, Web Radio, Podcasts,
  Plugins and Settings; advanced `field:value` search and duplicate detection.
- **Playback & mixing**: `rodio`/`cpal` output (ALSA on Linux, CoreAudio on
  macOS, WASAPI on Windows), play/pause/stop, previous/next, seek, volume,
  shuffle, repeat (off / all / one), persistent queue, overlapping crossfade,
  sleep timer, 10-band biquad equalizer with presets, preamp, stereo balance,
  loudness normalization and a real 64-point FFT spectrum + oscilloscope.
- **Playlists**: M3U, XSPF and PLS import/export, rule-based autoplaylists
  (rating, genre, artist, album, year), and native `.sgpl` v1 playlists with
  mixing directives, nested AND/OR/NOT rule trees, includes, tags and per-entry
  overrides. See [docs/SGPL.md](docs/SGPL.md).
- **MCP AI server**: `soundgiraffe --mcp` serves JSON-RPC 2.0 over stdio
  (protocol `2024-11-05`, 66 tools and resources) for library queries and
  tagging, playlist creation and `.sgpl` export, playback, mixer/FX, skins,
  plugins and Last.fm. See [docs/MCP.md](docs/MCP.md).
- **Last.fm scrobbling**: signed now-playing and scrobble submissions, love /
  unlove, track info and similar-track lookup, and token-to-session
  authorization; credentials live in `<config>/lastfm.json` and are redacted in
  logs and backups by default. See [docs/LASTFM.md](docs/LASTFM.md).
- **Organize Files**: preview and execute `<Artist>/<Album>/<Track> - <Title>`
  renames/copies with a dry-run dialog.
- **Winamp-style skins**: 90s chrome classic layout with green LCD marquee,
  spectrum/oscilloscope window, playlist editor, classic transport/hotkeys, and
  loadable `.wsz`/`.zip`/`.sgskin` skins with bitmap substitution. See
  [docs/SKINS.md](docs/SKINS.md) and [docs/WINAMP-FEATURES.md](docs/WINAMP-FEATURES.md).
- **Web radio & podcasts**: default stations, Radio Browser directory search,
  ICY metadata probing, favorites, and RSS podcast episode playback. See
  [docs/PODCASTS-RADIO.md](docs/PODCASTS-RADIO.md).
- **Plugins**: built-in Rust plugins, declarative `*.sgplugin` manifests, and
  native cross-platform shared libraries (`.so`, `.dylib`, `.dll`) through ABI
  v1; author native plugins against the standalone C header
  `include/soundgiraffe_plugin.h` or the `#![no_std]` Rust API crate
  `crates/sg-plugin-api` (`plugin_entry!`). See [docs/PLUGINS.md](docs/PLUGINS.md),
  [docs/PLUGIN-DEVELOPMENT.md](docs/PLUGIN-DEVELOPMENT.md) and
  [docs/PLUGIN-COMPATIBILITY.md](docs/PLUGIN-COMPATIBILITY.md).
- **Sync (desktop ↔ Android)**: opt-in local HTTP server with bearer-token
  authentication, Wi-Fi/LAN sync v1 with UDP discovery, `.sgpl` v1 playlists,
  audio file upload/download with `Range` resume, and last-write-wins delta
  merges; Android pulls the library/playlists/radio/skins and pushes rating,
  play-count and playlist changes. See [docs/SYNC.md](docs/SYNC.md).
- **Phone-to-peer sync**: two Android installs can sync directly over
  Wi-Fi/LAN sync v1 with discovery and a 6-character pairing code, or offline
  via Bluetooth SPP peer protocol v1 and USB/OTG `.sgpl` v1 bundles, all with
  last-write-wins merges. See [docs/PEER-SYNC.md](docs/PEER-SYNC.md).
- **DAW-inspired multitrack (library API)**: `.sgsession` v1 arrangements with
  timed clip lanes, mute/solo/gain/pan, tempo, loop bounds and a master FX
  chain, rendered offline to a stereo mixdown (`.wav`, `.au`, `.ogg`, `.mp3`,
  `.aac`, `.flac` by extension); offline sample edits (fade in/out, normalize,
  reverse, trim, gain, silence) and bounded undo/redo. See
  [docs/MULTITRACK.md](docs/MULTITRACK.md) and
  [docs/DAW-FEATURES.md](docs/DAW-FEATURES.md).
- **Waveform & FX**: desktop waveform timeline with decoded peak envelopes,
  zoom, ruler, click-to-seek and A–B looping, plus a live post-FX chain
  (compressor, stereo ping-pong delay, Schroeder reverb, brickwall limiter,
  gain/pan and peak/RMS meters) alongside the 10-band EQ. See
  [docs/DAW-FEATURES.md](docs/DAW-FEATURES.md).
- **Recorder**: bounded capture from the default input; the encoding engine
  writes `.ogg`, `.mp3`, `.aac`, `.flac`, `.wav` and `.au` with 16/24-bit PCM
  for WAV/AU (pure-Rust WAV, AU and FLAC; Ogg Vorbis, MP3 and AAC via external
  `ffmpeg`). The desktop Record dialog captures 16-bit PCM WAV.
- **Navigation & party mode**: jump-to-time dialog (`Alt+G`, `SS`, `MM:SS` or
  `HH:MM:SS`), persistent bookmarks (`<config>/bookmarks.json`, library API),
  and a party/auto-DJ scoring engine that balances rating, play count, recency,
  artist repetition and genre variety (library API).
- **Backup & restore**: `--backup FILE [--include-secrets]` and `--restore FILE`
  CLI modes write and restore a versioned JSON snapshot of the library, radio
  stations, settings, session and bookmarks, with credentials excluded by
  default.
- **Android Auto**: `CarAppService` (MEDIA category) plus Media3 browse tree,
  voice play-from-search, car Now Playing with seek/shuffle/repeat/ratings/EQ
  presets and Winamp skin banner. See [docs/ANDROID-AUTO.md](docs/ANDROID-AUTO.md).
- **Six skins**: Modern, Chrome, Winamp Classic (dark 90s classic),
  XMMS, Audacity-inspired and Midnight, plus System (Follow OS), Dark and Light
  themes; classic mode has functional titlebars (Shade, Minimize, Close), a
  green LCD marquee and seven-segment clock, spectrum/oscilloscope window,
  playlist editor, classic transport/hotkeys and loadable
  `.wsz`/`.zip`/`.sgskin` skins with bitmap substitution. See
  [docs/SKINS.md](docs/SKINS.md) and [docs/WINAMP-FEATURES.md](docs/WINAMP-FEATURES.md).
- **Desktop integration**: `soundgiraffe --install-desktop` installs freedesktop
  icons and `soundgiraffe.desktop` on Linux/BSD; Windows and macOS use the
  compiled-in `.ico`/`.icns` resources.

## Building the desktop app

Rust 1.97 or newer. Linux needs the ALSA and X11 development headers used by
`cpal` and `egui`:

```sh
# Debian/Ubuntu
sudo apt-get install -y libasound2-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev

cargo build --release
cargo test --locked --all-targets
cargo run -- --scan /path/to/music
```

The executable opens the GUI when no mode flag is given; pass a file or folder
to open/scan it directly.

### Headless modes

| Command | Purpose |
| --- | --- |
| `soundgiraffe --help` | usage |
| `soundgiraffe --scan DIR` | scan a music folder into the library database |
| `soundgiraffe --dump-library` | print the library as JSON |
| `soundgiraffe --list-plugins [DIR]` | list `*.sgplugin` manifests |
| `soundgiraffe --run-plugin NAME` | invoke a plugin's `run` hook headlessly |
| `soundgiraffe --play FILE` | play one file from the command line |
| `soundgiraffe --dump-id3 FILE` | parse ID3v1/v2 tags as JSON |
| `soundgiraffe --dump-formats` | list supported audio containers and codecs |
| `soundgiraffe --dump-radio` | print radio stations as JSON |
| `soundgiraffe --list-skins` | list installed skins |
| `soundgiraffe --export-m3u NAME [--out FILE]` | export a playlist as M3U |
| `soundgiraffe --export-xspf NAME [--out FILE]` | export a playlist as XSPF |
| `soundgiraffe --export-pls NAME [--out FILE]` | export a playlist as PLS |
| `soundgiraffe --import-playlist FILE` | import an M3U/XSPF/PLS playlist |
| `soundgiraffe --sync-serve --sync-token TOKEN [--bind ADDR]` | run the sync HTTP server |
| `soundgiraffe --install-desktop` | install Linux/BSD desktop icons and menu entry |

## Documentation

- [Installation](docs/INSTALL.md) · [CLI modes](docs/CLI.md) · [User workflows](docs/WORKFLOWS.md)
- [Cover art & lyrics](docs/COVER-ART-LYRICS.md) · [Web radio & podcasts](docs/PODCASTS-RADIO.md)
- [Skins & classic player](docs/SKINS.md) · [Winamp-style features](docs/WINAMP-FEATURES.md)
- [Plugins](docs/PLUGINS.md) · [Plugin ABI development](docs/PLUGIN-DEVELOPMENT.md) · [Plugin compatibility](docs/PLUGIN-COMPATIBILITY.md)
- [MCP AI server](docs/MCP.md) · [Last.fm scrobbling](docs/LASTFM.md) · [SGPL playlist format](docs/SGPL.md)
- [Android sync API](docs/SYNC.md) · [Phone-to-peer sync](docs/PEER-SYNC.md) · [Android Auto](docs/ANDROID-AUTO.md) · [Android setup](docs/ANDROID-SETUP.md)
- [Multitrack sessions](docs/MULTITRACK.md) · [DAW features](docs/DAW-FEATURES.md)
- [Cross-platform notes](docs/CROSS-PLATFORM.md) · [Performance](docs/PERFORMANCE.md) · [Feature matrix](docs/FEATURE-MATRIX.md)
- [Feature coverage audit](docs/FEATURE-COVERAGE.md) · [Verification gates](docs/VERIFICATION.md)

## Android companion app

`android/` holds the Kotlin + Jetpack Compose app (`com.soundgiraffe.app`):

- Media3/ExoPlayer playback with a MediaSession service and notification controls.
- MediaStore library browsing (tracks, artists, albums, genres, playlists),
  search, queue, shuffle/repeat and ratings.
- Sync screen to pair with the desktop sync server (host, port, token), pull
  the library and playlists, and push ratings / play counts / playlist edits.

See [android/README.md](android/README.md) for build and pairing instructions.

## Data locations

| Platform | Library, playlists, settings, plugin manifests |
| --- | --- |
| Linux/BSD | `$XDG_CONFIG_HOME/soundgiraffe` or `~/.config/soundgiraffe` |
| Windows | `%APPDATA%\soundgiraffe` |
| macOS | `~/Library/Application Support/soundgiraffe` |

Override with `SG_CONFIG_DIR`. All paths are resolved through the OS environment
so the same binary behaves the same way on all three platforms.

## Licence

MIT OR Apache-2.0, at your option. See [LICENSE](LICENSE).
