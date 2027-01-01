# Skins and classic player

SoundGiraffe supports a modern Light/Dark/Follow OS UI and a classic player deck with built-in Winamp-inspired looks plus loadable custom skins. Skin loading lives in `src/skins.rs`, classic layout and controls in `src/app.rs`, and palette application in `src/theme.rs`.

## Built-in looks and themes

| Setting (`settings.txt` `skin`) | Label | Description |
| --- | --- | --- |
| `modern` | Modern | Default egui-based Light/Dark layout with toolbar, sidebar and dock. |
| `chrome` | Chrome | Metallic/chrome classic skin: brushed silver bevel chrome with sharp corners and a dark green LCD, plus the classic deck with transport, 10-band EQ, visualizer and playlist windows. This is the metallic/chrome look, not the 1990s Winamp default. |
| `winamp-classic` | Winamp Classic | Authentic 1990s Winamp 2.x default look: flat dark-navy titlebar, Windows 95-style bevel gray chrome, black LCD with bright green segmented time and marquee, compact ~275px main window, 10-band EQ, spectrum/oscilloscope visualizer and black-green playlist. |
| `winamp-midnight` | Winamp Midnight | Dark variant of the classic look: dark bevel chrome with a mint-green LCD and blue accent, same classic layout. |
| `xmms` | XMMS | Linux XMMS look-alike: dark charcoal chrome with a black LCD and teal-green display text. |
| `audacity` | Audacity | Waveform-editor look-alike: light gray toolbar, blue track bars and a dark waveform panel. |

`winamp-90s` is also accepted as an alias for `winamp-classic`. Custom skins still load alongside these built-in looks from `.wsz`/`.zip`/`.sgskin` (see below).

The **Theme** setting (`system`, `dark`, `light`) offers **Follow OS**, **Dark** and **Light**. On Linux/BSD `desktop::system_theme()` resolves Follow OS via `gsettings` (`org.gnome.desktop.interface color-scheme`, `org.mate.interface gtk-theme`, or `org.cinnamon.desktop.interface gtk-theme` according to `XDG_CURRENT_DESKTOP`), treating `BlackMATE`, `HighContrastInverse` and names containing `dark` as dark. On Windows and macOS the OS theme comes from winit. The theme setting applies to the Modern layout; classic looks use their own palettes, with **Winamp Classic** pinned to Light and **Winamp Midnight** pinned to Dark.

In classic mode, switch back to Modern with the **✕** button on the main deck; **⚙** opens Settings.

## Loading skins

Use **Settings → Skin → Load .wsz / .sgskin…** (or **Load Skin…** in the top toolbar), or pass a skin file directly on the command line:

```sh
soundgiraffe /path/to/skin.wsz
soundgiraffe /path/to/palette.sgskin
```

### `.wsz` / `.zip` classic Winamp skins

ZIP archives (conventional Winamp extension `.wsz`, also `.zip`) are read with `zip`. Entries are indexed by uppercased basename, so subdirectories inside the archive are flattened.

- `skin.xml` or `skin.ini`: colour and metadata. `parse_skin_metadata` reads `<name>`/`name=`, `author`, `<color key="..." value="#RRGGBB"/>` declarations and `#RRGGBB` colours from lines containing `lcd`/`display` (sets `lcd_bg`) or `text`/`foreground` (sets `lcd_fg`), plus embedded `.sgskin`/`.json` palettes. The palette starts from Chrome, so unrecognised fields keep their defaults.
- Bitmaps: `.BMP` and `.PNG` files up to 4096×4096 are decoded as RGBA. `MAIN.BMP` is drawn at up to 620×180 on the classic deck. Optional classic elements such as `EQMAIN.BMP`, `PLAYPAUS.BMP` and `POSBAR.BMP` are retained in the pack; `bitmap()` also falls back from `NAME.BMP` to `NAME.PNG`.
- If no bitmaps are present, the skin name defaults to the archive's file stem and the palette visuals are used. Missing bitmaps never prevent a skin from loading.

### Directory skins

A directory passed to **Load Skin…** or placed in `<config_dir>/skins` is scanned non-recursively for `skin.xml`, `skin.ini`, `*.sgskin`/`*.json` palettes and `.BMP`/`.PNG` bitmaps using the same rules. A `.json`/`.sgskin` file inside the directory replaces the parsed palette.

### `.sgskin` JSON palettes

A `.sgskin` (or `.json`) file is a UTF-8 `SkinPalette` object. All colours are `#RRGGBB`; `dark` selects the Dark or Light egui base before the palette overrides are applied:

```json
{
  "name": "Forest LCD",
  "author": "You",
  "dark": true,
  "chrome": "#2E3540",
  "panel": "#202732",
  "raised": "#3A4350",
  "lcd_bg": "#08100B",
  "lcd_fg": "#62F2A2",
  "accent": "#6EC2FF",
  "text": "#E6EDF5",
  "bevel_light": "#626F80",
  "bevel_dark": "#12161D"
}
```

Fields: `name`, `author`, `dark`, `chrome`, `panel`, `raised`, `lcd_bg`, `lcd_fg`, `accent`, `text`, `bevel_light`, `bevel_dark`. This is the same palette shared with Android (see below).

### Installed skins

Installed skins live in `<config_dir>/skins` (`$XDG_CONFIG_HOME/soundgiraffe/skins` on Linux/BSD, `%APPDATA%\soundgiraffe\skins` on Windows, `~/Library/Application Support/soundgiraffe/skins` on macOS, or `<SG_CONFIG_DIR>/skins`). **Install & Apply** copies a skin file there (and writes a `<palette name>.sgskin` JSON for the applied palette). The skin selector lists the six built-in looks plus every directory and `.wsz`/`.zip`/`.sgskin`/`.json` file in that folder; the name shown for an installed skin is the file stem.

## Classic hotkeys

Hotkeys are handled in `SoundGiraffeApp::hotkeys` and ignored while a text field has focus. Plain keys require no Alt or Ctrl:

| Key | Action |
| --- | --- |
| `Space`, `X` | Play / pause |
| `Z` | Previous track |
| `B` | Next track |
| `C` | Pause |
| `V` | Stop |
| `←` / `→` | Seek back / forward 5 seconds |
| `Alt+E` | Toggle 10-band equalizer |
| `Alt+P` | Toggle playlist editor |
| `Alt+D` | Toggle visualizer |

## Visualizer (spectrum / oscilloscope)

The **VIS** button in the transport or classic deck (or `Alt+D`) toggles the LCD visualizer. It draws two live views from the audio thread's `Analyser`:

- **Spectrum**: 24 bars from a running FFT (`SPECTRUM_BARS = 24`); bars above 0.75 use the warning colour.
- **Oscilloscope**: a waveform line across the centre of the display when signal is present.

## 10-band equalizer

**EQ** (or `Alt+E`) toggles the equalizer panel. Band centre frequencies are 60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000 and 16000 Hz, each adjustable from −12 dB to +12 dB.

- **ON** toggles processing; **AUTO** enables the EQ while music plays.
- **Presets**: Flat, Rock, Pop, Jazz, Classical, Bass Boost, Vocal, Electronic.
- Additional mixer controls: **Preamp** (−12 to +12 dB), **Balance** (−1 to +1) and **Crossfade** (0 to 12 seconds).

EQ settings, preamp, balance and crossfade are persisted in `settings.txt`.

## M3U playlist editor

**PL** (or `Alt+P`) opens the classic playlist window in Winamp mode:

- Shows the current playback queue, or up to 200 library tracks when the queue is empty; the active track is highlighted in the LCD foreground colour. Clicking a row sets the queue starting at that track.
- **Add Files** reads supported audio files into the library.
- **Load M3U** imports `.m3u`/`.m3u8` (resolving relative paths against the playlist's folder) and creates a playlist.
- **Save M3U** exports the current queue (or the library when the queue is empty) as `winamp.m3u`.
- **Clear** empties the queue.

From the main Playlists view, **Export M3U…** also writes any library playlist to an `.m3u` file; `soundgiraffe --export-m3u NAME --out FILE` does the same headlessly.

## Android skin sharing via sync

The desktop sync API includes palette skins in `GET /api/v1/library` and `GET /api/v1/skins`. Each entry has a `name` and a `palette` object matching the `.sgskin` fields above. On Android, `LibraryRepository.applySyncPayload` stores the first synced palette as `custom_skin`; the app's skin modes are Modern, Winamp Classic, Winamp Midnight and Custom (synced palette).

To share a skin: install and apply it on the desktop first, enable sync and pair the Android app. On the next sync, the active palette is delivered to Android. Bitmaps in `.wsz`/`.zip` skins are not transferred — only the JSON palette is shared. See [SYNC.md](SYNC.md) for the API and pairing steps.
