# Winamp-style features: implementation map and gaps

Read-only source audit of `src/app.rs`, `src/dsp.rs`, `src/skins.rs`,
`src/library.rs`, `src/radio.rs`, `src/audio.rs` and
`android/app/src/main/java/com/soundgiraffe/app/car/SoundGiraffeCarService.kt`.
Supporting references to `src/settings.rs`, `src/theme.rs`, `src/main.rs`,
`src/sync.rs`, `src/id3.rs`, `src/tagwrite.rs`, the Android app and
`tools/make_skin.py` are cited where needed to confirm behaviour. No code under
`src/`, `tests/`, `android/` or `Cargo.toml` was modified.

"Status" is **partial** when a classic Winamp feature is present but impaired by
a concrete defect or materially reduced scope, **missing** when there is no
equivalent in the audited code, and **implemented** otherwise.

## Built-in skin lineup

`Skin` in `src/theme.rs` defines six looks: `Modern` (`modern`), `Chrome`
(`chrome`), `Winamp Classic` (`winamp-classic`, alias `winamp-90s`),
`Winamp Midnight` (`winamp-midnight`), `XMMS` (`xmms`) and `Audacity`
(`audacity`). **Chrome** is the metallic/chrome skin and custom
`.wsz`/`.sgskin` palettes are layered over the Winamp Classic base palette;
Chrome is not the 1990s Winamp default. **Winamp Classic** is the
authentic Winamp 2.x look: flat dark-navy titlebar, Windows 95-style bevel gray
chrome, black LCD with bright green segmented time and marquee, compact ~275px
main window, 10-band EQ, spectrum/oscilloscope and black-green playlist.
**Winamp Midnight** is its dark variant; **XMMS** and **Audacity** are look-alike
skins (Linux XMMS black/teal-green LCD, and waveform-editor light gray toolbar
with blue track bars and dark waveform panel). Modern Light/Dark/Follow OS
themes and custom `.wsz`/`.zip`/`.sgskin` skins remain available.

## Feature map

| Classic Winamp feature | Where it lives | Status |
| --- | --- | --- |
| Built-in looks: Chrome / Winamp Classic / Winamp Midnight / XMMS / Audacity | `src/theme.rs` (`Skin`, `classic_palette`), `src/app.rs` | Implemented (skin selector and palettes) |
| Main deck + green LCD + transport | `src/app.rs` (`winamp_main`, `classic_lcd_deck`, `classic_transport`, `classic_posbar_and_mixer`), `src/theme.rs` (`classic_frame`, `classic_colors`, `classic_lcd_rect`) | Implemented (LCD marquee, palette colours, seven-segment time, bitrate/status badge) |
| Classic hotkeys | `src/app.rs` (`hotkeys`) | Partial (focus guard suppresses while any widget is focused; still missing classic combos) |
| 10-band equalizer + presets | `src/dsp.rs` (`MixerConfig`, `BAND_HZ`, `Biquad`, `MixerSource`), `src/app.rs` (`equalizer_panel`, `classic_equalizer_window`) | Partial (AUTO is a no-op; no preset save/load) |
| Preamp, balance, crossfade | `src/dsp.rs` (`MixerSource`, `NormFollower`), `src/audio.rs` (`FadingOut`, `update_outgoing`), `src/app.rs` | Implemented (preamp, balance, normalization, real track-to-track crossfade) |
| Spectrum + oscilloscope visualizer | `src/dsp.rs` (`FftState`, `Analyser`), `src/app.rs` (`classic_visualizer_window`) | Implemented (64-point FFT bands, oscilloscope and mode toggle in the classic window) |
| Playlist editor + M3U load/save | `src/app.rs` (`classic_playlist_window`), `src/library.rs` (`export_m3u`, `import_m3u`), `src/main.rs` | Partial (M3U load sets queue but not `queue_pos`; no reorder/rename/save-as) |
| Skin loading `.wsz`/`.zip`/`.sgskin` | `src/skins.rs` (`SkinPack::load`, `load_zip`, `load_dir`, `install_skin`, `available_skins`, `installed_skin_by_name`), `src/app.rs` | Partial (only `MAIN.BMP` drawn; palette parsing limited; ZIP flattening/silent skips) |
| Bitmap substitution | `src/skins.rs` (`SkinPack::bitmap`), `src/app.rs` (`winamp_main`) | Partial (only `MAIN.BMP` drawn) |
| Media library | `src/library.rs` (`Library`, `scan_folders`, `add_folder`), `src/app.rs` (`track_table`, `sidebar`, `settings_view`) | Partial (hidden in Winamp mode) |
| Web radio | `src/radio.rs`, `src/app.rs` (`radio_view`, `play_station`), `src/audio.rs` (`open_stream`, `IcyMetadataReader`, `stream_title`) | Partial (no Winamp-mode UI; live ICY title used) |
| Favorites | `src/radio.rs`, `src/app.rs` (`radio_view`) | Implemented (radio stations only) |
| Ratings | `src/library.rs`, `src/app.rs` (`star_rating`, `track_table`), `src/tagwrite.rs` | Partial (modern UI only; star widget writes library only) |
| Android Auto + Winamp skin on APK | `SoundGiraffeCarService.kt`, `android/app/src/main/AndroidManifest.xml`, `android/app/src/main/java/com/soundgiraffe/app/ui/theme/Skin.kt` | Partial (car screens have no skin; EQ/skin toggles incomplete) |

---

## 1. Main deck, LCD marquee and transport

**Implemented**

- Mode switch: `SoundGiraffeApp::current_skin` / `is_winamp`, `main_panel` and
  `eframe::App::ui` hide the sidebar and bottom player bar in classic mode and
  render `winamp_main` instead; the top header (including the skin selector)
  remains available.
- `winamp_main`: `classic_titlebar` with shade/close (close returns to Modern),
  optional `MAIN.BMP` image, `classic_lcd_deck`, `classic_transport` (`⏮ ▶/⏸ ⏹
  ⏭`, `SHUF`, `REP`, `EQ`, `PL`, `VIS`), and `classic_posbar_and_mixer`
  (`POSBAR`, `VOL`, `BAL`).
- `classic_lcd_deck` paints a seven-segment `MM:SS` time, `MM:SS / MM:SS` total,
  and a title/artist LCD in the skin palette. Long titles (>34 characters)
  scroll through the 202×30 LCD using `title_scroll` (advanced by
  `unstable_dt * 5.0`) with `   ***   ` padding. Colours come from
  `classic_colors(&self.skin_pack.palette)`, so custom palette `lcd_bg`/`lcd_fg`
  values are applied. The LCD also shows a `kbps` badge (station bitrate or an
  estimate from file size/duration) and a `MONO`/`STEREO` label.
- Playback logic shared with Modern mode: `play_id`, `play_pause`, `next_track`,
  `prev_track`, `transport` / `progress_slider`, `eframe::App::ui` end-of-track
  advance with `RepeatMode::One` / `All` / `Off` and `shuffle_in_place`.
  `RepeatMode` persistence via `src/settings.rs`.

**Gaps**

1. **Not docked Winamp windows.** Main, EQ, playlist and visualizer are stacked
   `classic_frame` panels inside the `CentralPanel`, not independently
   movable/resizable `egui::Window`s; there is no classic title-bar dragging,
   window snapping or separate 275×116 main-window geometry.
2. **Limited classic status extras.** The deck shows bitrate and a
   `MONO`/`STEREO` badge, but `MONO` is inferred from `settings.balance.abs() >
   0.95` rather than stream channel count. There are no kHz or LCD buffer
   indicators, and `Analyser::peak_level()` is not displayed on the classic deck.

## 2. Classic hotkeys

**Implemented** — `SoundGiraffeApp::hotkeys`:

| Key | Action |
| --- | --- |
| `Space`, `X` | Play / pause |
| `Z` | Previous track |
| `B` | Next track |
| `C` | Pause |
| `V` | Stop |
| `L` | Add files |
| `J` | Bookmarks |
| `←` / `→` | Seek −5 s / +5 s |
| `Shift+←` / `Shift+→` | Seek −30 s / +30 s |
| `↑` / `↓` | Volume +5 % / −5 % |
| `Alt+E`, `Alt+P`, `Alt+D` | Toggle EQ / playlist / visualizer |
| `Alt+G` | Jump to time |
| `Alt+←` / `Alt+→` | Seek −60 s / +60 s |
| `Ctrl+Z` / `Ctrl+Shift+Z`, `Ctrl+Y` | Undo / redo |

**Gaps**

1. **Focus guard suppresses too much.** The top-level
   `ctx.memory(|m| m.focused().is_some())` check covers all keys (including the
   fixed Alt combinations), but suppresses hotkeys whenever *any* widget has
   focus (buttons included), not just text input.
2. **Missing classic Winamp key bindings**: `Shift+←/→` (previous/next track;
   here used for ±30 s seek), `Alt+←/→` (10 s seek; here ±60 s), `L` (toggle
   playlist; here opens Add Files), `Alt+G` window shortcuts (here Jump to
   time), and any configurable hotkey map. See `docs/SKINS.md:65-80` for the
   documented subset.

## 3. 10-band equalizer, presets, preamp, balance and crossfade

**Implemented**

- `BAND_HZ` (`src/dsp.rs`) and `crate::settings::EQ_BANDS_HZ`: 60, 170, 310, 600,
  1000, 3000, 6000, 12000, 14000, 16000 Hz; `Biquad::peaking` (RBJ cookbook,
  fixed Q = 1.41) and 10-stage cascade in `MixerSource::next`, ±12 dB per band.
- `MixerConfig::preset` and `PRESET_NAMES`: Flat, Rock, Pop, Jazz, Classical,
  Bass Boost, Vocal, Electronic.
- `equalizer_panel` and `classic_equalizer_window`: ON toggle, AUTO button,
  preset ComboBox, Preamp (−12..+12 dB), Balance (−1..+1), Crossfade (0..12 s)
  and ten vertical band sliders; `apply_mixer` calls `AudioEngine::set_mixer`
  and persists via `src/settings.rs`.
- `MixerSource::new` computes preamp linear gain, left/right balance gains,
  optional normalizer (`MixerConfig::normalize`, RMS/peak follower) and
  `fade_in_samples` using the source channel count. `MixerSource::next` applies
  them and clamps to ±1.0.
- `AudioEngine::set_mixer` now restarts the current source at the saved
  position (restoring paused state), so EQ preset/band, preamp, balance and
  normalizer changes affect the currently playing track. When crossfade is
  enabled, `AudioEngine::play_inner` starts the new source while keeping the
  previous sink/player alive in `outgoing` (`FadingOut`); `update_outgoing` ramps
  the outgoing volume down to zero over `crossfade_secs`, and `poll` advances it
  each frame. `BAL` on the classic main deck calls `apply_mixer`.

**Gaps**

1. **Mixer changes restart the current source.** Updating the mixer reopens and
   seeks the current source instead of updating filters in place; for live
   streams the seek is unsupported, so the stream reconnects and the seek error
   is recorded as `mixer update seek: ...`.
2. **AUTO is a mislabelled no-op.** Both `equalizer_panel` and
   `classic_equalizer_window` toggle `eq_enabled` unconditionally on AUTO; there
   is no "enable while music plays, restore afterwards" state, and clicking AUTO
   when EQ is already on does nothing.
3. **Preamp, balance, normalizer and analyser run with EQ disabled.**
   `eq_enabled` only gates the biquad loop; preamp/balance/fade/normalizer still
   apply, unlike classic Winamp where preamp belongs to the EQ stage.
4. No per-preset save/load, no EQ band curve display, no Winamp-style
   `EQFILENAME`/`WINAMP.Q1` preset files.

## 4. Spectrum and oscilloscope visualizer

**Implemented**

- `Analyser` shared via `Arc` between `AudioEngine` and the UI; `SPECTRUM_BARS =
  24`, `SCOPE_SAMPLES = 128`, `FFT_SIZE = 64`. `FftState` applies a Hann window
  and a 64-point FFT with a sample-rate-dependent decay half-life of 0.25 s,
  aggregating bins into 24 log-spaced bands from 40 Hz to Nyquist.
  `Analyser::push` stores the latest 128 samples in the scope atomics and
  `Analyser::waveform` reconstructs them as signed floats.
- `classic_visualizer_window` draws a classic LCD panel with 24 block bars
  (green, yellow, red at the top) in SPECTRUM mode or a waveform polyline plus
  centre line in OSCILLOSCOPE mode; clicking the mode label toggles `vis_scope`.
  The window is toggled by `VIS` / `Alt+D`. The Audacity skin's LCD deck also
  draws the waveform in its display.

**Gaps**

1. **No visualizer panel in Modern mode.** The Modern bottom-bar `VIS` toggle
   flips `show_visualizer`, but only `winamp_main` renders the classic visualizer
   window; `modern_main` draws no visualizer panel.
2. **Coarse spectrum resolution.** The FFT is only 64 points (about 689 Hz per
   bin at 44.1 kHz), so low-frequency bands are broad and aggregated rather than
   high-resolution.
3. No Winamp `VISCOLOR.TXT` colours, no "fire" visualisation mode and no
   peak-hold marker.

## 5. Playlist editor and M3U load/save

**Implemented**

- Classic playlist card in `winamp_main` (`classic_playlist_window`), toggled by
  `PL` / `Alt+P`: **ADD** (files), **REM** (remove selected), **SEL** (select /
  deselect all), **LOAD** (M3U), **SAVE** (M3U), and a **MISC** menu with
  **Clear playlist**, **Shuffle playlist**, **Sort by title** and **Select
  none**; numbered rows with active-track highlight, Ctrl/Shift-click
  multi-select and click-to-play via `set_queue`.
- `Library::export_m3u` writes `#EXTM3U`, `#PLAYLIST:` and `#EXTINF:` + paths;
  `Library::import_m3u` reads those tags, resolves relative paths against the
  playlist's directory, reads new files into `Library.tracks` and returns
  `(name, ids)`. The classic **LOAD** action creates a library playlist and
  assigns `self.queue = ids`.
- Modern-mode **Export M3U…** and headless startup M3U import /
  `--export-m3u` (`src/main.rs`).

**Gaps**

1. **LOAD M3U does not reset the queue position or start playback.**
   `classic_playlist_window` sets `self.queue = ids` after `import_m3u` and
   `create_playlist`, but leaves `queue_pos` unchanged; if the previous position
   is beyond the new queue length, playback state can be inconsistent until the
   user selects a row.
2. **Save M3U exports the queue or all library tracks**, not the currently
   selected library playlist; **Clear playlist** empties the queue only and does
   not touch library playlists.
3. **Limited playlist editing**: no drag-and-drop reordering, rename, save-as,
   duplicate detection or export of a selection; when the queue is empty the
   fallback display is capped at 200 tracks in unsorted `Library.tracks` order.
4. M3U parsing supports only local file paths; `#EXTINF` titles are applied only
   if the track's tag title is empty, and URLs / UTF-8 BOM / `#EXT-X-*` tags are
   not handled.

## 6. Skin loading (`.wsz` / `.zip` / `.sgskin`) and bitmap substitution

**Implemented**

- `SkinPack`, `SkinPalette`, `SkinPack::load`, `SkinPack::bitmap`,
  `SkinPack::to_json`; `load_zip` reads `skin.xml`/`skin.ini` and embedded
  `.sgskin`/`.json` palettes and decodes `.BMP`/`.PNG` up to 4096×4096, indexing
  by uppercased basename; `load_dir` scans a directory non-recursively;
  `parse_skin_metadata` / `parse_xml_metadata` extract `<name>`/`name=`,
  `author`, `dark`, `<color key="..." value="#..."/>` tags and `skin.ini` colour
  keys; `apply_palette_overrides` applies top-level embedded JSON palette
  fields; `first_hex` finds hex colours. Custom palettes start from the
  **Winamp Classic** preset and apply recognized palette fields on top.
- `SkinPalette::visuals` builds egui `Visuals`; `install_skin` copies a skin
  file into `<config_dir>/skins`; `available_skins` lists built-in presets plus
  installed files/directories; `installed_skin_by_name` loads an installed skin
  on startup (`SoundGiraffeApp::init`), so custom skins persist across restarts.
  `builtin_pack`, `visuals_for_pack`, `palette_visuals`, `theme_from_dark`
  (`src/skins.rs`), and `Skin::classic_palette` (`src/theme.rs`) supply the
  presets.
- UI entry points: header skin combo with built-ins and installed skins plus
  **Load Skin…**; Settings skin radios + **Load .wsz / .sgskin…**;
  `Dialog::LoadSkin`; command-line skin file (`src/main.rs`). `Settings::load`
  accepts any non-empty `skin` value, and `Skin::from_str` maps unknown names to
  `Skin::WinampClassic` so custom skins activate the classic deck.

**Gaps**

1. **Only `MAIN.BMP` is substituted.** `winamp_main` loads `bitmap("MAIN.BMP")`
   and paints it as a decorative image up to 275×116 above the code-drawn deck
   and controls. `EQMAIN.BMP`, `PLAYPAUS.BMP`, `POSBAR.BMP` and every other
   decoded bitmap stay unused in `SkinPack::bitmaps`. There is no bitmap
   substitution for buttons, sliders, EQ sliders, playlist rows or visualizer,
   and no Winamp region masks (`REGION.TXT`) or `VISCOLOR.TXT`.
2. **ZIP entry flattening and silent skips.** `load_zip` takes only the last
   path component, so subdirectories with the same basename collide; unreadable
   images and entries larger than 4096×4096 are silently dropped with no user
   feedback.
3. **Limited palette metadata coverage.** Only recognized palette keys
   (`chrome`, `panel`, `raised`, `lcd_bg`/variants, `lcd_fg`/`foreground`,
   `accent`, `text`, `bevel_light`, `bevel_dark`), `name`, `author` and `dark`
   are parsed; other Winamp skin XML/INI colour names or nested palette
   structures are ignored.

## 7. Media library

**Implemented**

- `Track` and `Library` (`src/library.rs`), `read_track` with `lofty` tags, ID3
  ratings/lyrics, `.lrc` sidecar and embedded cover extraction, `scan_folders`
  / `collect_audio`, `artists`/`albums`/`genres`, `sorted_tracks`,
  `visible_tracks`, static playlists and `AutoPlaylist`, `organize_path` /
  `organize_preview`, `star_rating`, sidebar and track table.
- `Library::scan_folders` merges the passed folders with every folder already in
  `Library.folders` before collecting tracks and pruning, so the Settings
  **Scan** button (which passes one folder) and **Add Folder** no longer remove
  tracks from other configured folders. `Library::add_folder` and
  `remove_folder` wrap the same scan.

**Gaps**

1. **No Winamp Media Library window.** In classic mode `sidebar` and
   `bottom_bar` are suppressed and `main_panel` calls only `winamp_main`; the
   library views, search, static/auto playlists, organize dialog and star
   ratings are unreachable until switching to Modern via the deck's close ✕ or
   the header skin selector.

## 8. Web radio

**Implemented**

- `Station`, `RadioLibrary`, 10 bundled stations, `Radio Browser` search,
  `probe_stream_metadata`, `resolve_playlist_url`, `play_station`, `radio_view`
  and `Dialog::AddStation`. Playback uses
  `AudioEngine::play(MediaSource::Stream)` with `open_stream` /
  `resolve_stream_url`; `open_stream` requests `Icy-MetaData: 1` and wraps the
  body in `IcyMetadataReader` when `icy-metaint` is present. `AudioEngine`
  exposes the latest `StreamTitle` via `stream_title()`, and the desktop app's
  update loop replaces radio `NowPlaying.title` with the live title and sets
  `NowPlaying.artist` to the station name.

**Gaps**

1. **No radio UI in Winamp mode** for the reason in §7: `radio_view` is only
   called from `modern_main`. `current_station` can only be set when
   `play_station` is called from Modern mode.
2. **Header probing remains unused by the GUI.** `probe_stream_metadata` is not
   called by the desktop UI (only exposed through MCP `radio_probe`); live
   `StreamTitle` now updates now-playing, but `resolve_playlist_url` remains
   unused because `audio.rs` has its own resolver.
3. **Directory search limitations**: hardcoded single Radio Browser endpoint
   `https://de1.api.radio-browser.info`, fixed `limit=40`, and
   `search_directory`'s `country` parameter is always passed as `""` from
   `app.rs`.
4. `RadioLibrary::save` writes directly (not atomically via temp + rename like
   `Library::save`), and `Dialog::AddStation` performs no URL validation beyond
   `starts_with("http")`.

## 9. Favorites and ratings

**Implemented**

- Station favorites: `RadioLibrary::favorites`, `toggle_favorite`,
  `is_favorite`, seeded with the first 4 stations in `with_defaults`, star
  toggle + **Favorites** filter in `radio_view`. Android car radio uses the same
  favourite flag via `repo.toggleRadioFavorite` (`SoundGiraffeCarService.kt`).
- Track ratings: `Track.rating` 0–5, imported from ID3 POPM, interactive 5-star
  widget `star_rating`, **Top Rated** view, `AutoPlaylist.min_rating`.
  `src/tagwrite.rs` `TagEdits.rating` + `write_tags` writes ratings as ID3v2
  POPM (`ItemKey::Popularimeter`) through the **Edit Tags** dialog, and
  `auto_tag_filename`/tag writing use lofty.

**Gaps**

1. There are **no favorite tracks or favorite playlists** — favorites exist
   only for web radio stations; `View::TopRated` uses rating ≥ 3.
2. **Star widget writes only `library.json`.** Ratings reach file tags only when
   saved through the **Edit Tags** dialog / `tagwrite::write_tags`; formats
   without a popularimeter mapping silently skip the rating, and MCP
   `track_set_rating` updates only `library.json`. `src/id3.rs` itself exposes
   only `parse_id3v2`, `parse_id3v1`, `read_file` (read-only).
3. `star_rating` lives in `track_table` (Modern mode only); the Winamp playlist
   editor shows no ratings and offers no rating/filter controls.

## 10. Android Auto and Winamp skin on the APK

**Implemented**

- `SoundGiraffeCarService : CarAppService` declares `CarAppService` with
  category `MEDIA` and `minCarApiLevel = 1` in
  `android/app/src/main/AndroidManifest.xml`; `androidx.car.app:app:1.4.0` is in
  `android/app/build.gradle.kts`.
- `CarPlayback` builds a `MediaController` for `PlaybackService`, sets/prepare/
  plays a `MediaItem` (`playMediaUri`) and forwards
  `PlaybackService.EQ_PRESET_COMMAND` (`eqPreset`, handled in
  `android/app/src/main/java/com/soundgiraffe/app/playback/PlaybackService.kt`).
- Car screens: `CarHomeScreen` → `CarLibraryScreen` (`repo.loadLocalTracks()`,
  first 100 rows), `CarRadioScreen` (station list with favourite toggle),
  `CarNowPlayingScreen` (title/artist + Play/Pause, Previous, Next),
  `CarSettingsScreen` (5 EQ presets + Skin toggle).
- Phone APK Winamp skin: `android/app/src/main/java/com/soundgiraffe/app/ui/theme/Skin.kt`
  defines `SkinColors`, `SKIN_WINAMP_CLASSIC`, `SKIN_WINAMP_MIDNIGHT`,
  `SKIN_CUSTOM`, `SkinTheme`, `LcdPanel` with a real scrolling marquee,
  `WinampBevelButton`, `StarRating` and `SpectrumBars`. Palettes arrive over
  sync as JSON (`src/sync.rs`, `docs/SKINS.md`).

**Gaps**

1. **Android Auto screens have no Winamp skin.** `SoundGiraffeCarService.kt`
   uses only `ListTemplate` / `Row` / `Header` and never references
   `LocalSkinColors`, `LcdPanel`, `WinampBevelButton` or `SpectrumBars`. The Car
   App templates do not accept custom bitmap/chrome skins; the `Skin:` row in
   `CarSettingsScreen` only persists a preference for the *phone* Compose UI.
2. **Car skin toggle drops modes.** `SoundGiraffeCarService.kt` shows raw enum
   text (`repo.skinMode()`) and toggles only between `"WINAMP_CLASSIC"` and
   `"MODERN"`; if the stored mode is `"WINAMP_MIDNIGHT"` or `"CUSTOM"`, one tap
   silently resets it to `"MODERN"`.
3. **Car EQ preset set is incomplete and lossy.** `CarSettingsScreen` offers
   only Flat, Rock, Pop, Jazz, Bass Boost vs eight desktop presets in
   `MixerConfig::PRESET_NAMES`; `PlaybackService.applyEqPreset` handles only
   rock/pop/jazz/bass boost and maps every other name (including `Classical`,
   `Vocal`, `Electronic`) to flat, using Android's device-dependent
   `Equalizer.numberOfBands` rather than the desktop's 10 bands. No preamp,
   balance, per-band sliders, crossfade or visualizer in the car UI.
4. **Car playback controls are minimal.** `CarNowPlayingScreen` has no seek
   bar, shuffle/repeat, queue, ratings or playback-state listener; it refreshes
   only when a button is tapped (`invalidate()`). `CarLibraryScreen` caps at 100
   tracks with no search/paging; `CarRadioScreen` has no Radio Browser search.
5. **Lifecycle and host validation.** `CarPlayback.release()` is never called
   from `Session.onDestroy()` or `CarAppService.onDestroy()`, leaking the
   `MediaController` future; `createHostValidator()` returns
   `HostValidator.ALLOW_ALL_HOSTS_VALIDATOR` with no host allowlist.
6. **APK Winamp skin gaps**: the phone's `SpectrumBars` is a sinusoidal
   decorative animation, not driven by audio; `.wsz`/`.zip` bitmap skins are not
   supported on Android — only `SkinPalette` JSON synced from the desktop. The
   APK itself was not built here (no Android SDK on this host, see
   `docs/ANDROID-SETUP.md`), so these are source-level findings.

---

## Read-only skin checker

`tools/skin_sanity.py` inspects `.wsz`/`.zip` archives and `.sgskin`/`.json`
palettes without writing or extracting anything. It prints the palette fields,
bitmap entry names/formats/dimensions and flags metadata it reports as ignored
(including `<color key=...>` declarations, embedded `.sgskin` files and
unparseable hex, over-size bitmaps). Run:

```sh
python3 tools/skin_sanity.py tools/skins/*
```

All six files under `tools/skins/` pass ZIP/JSON validation. The checker's
"IGNORED" notes for `<color key=...>` declarations and embedded `.sgskin` files
are stale relative to the current loader: `src/skins.rs` now parses and applies
those palette fields and embedded palette overrides on top of the Winamp Classic
base palette. Both `.wsz` files still contain four BMPs (`MAIN.BMP` 275×116,
`EQMAIN.BMP` 275×116, `PLAYPAUS.BMP` 144×92, `POSBAR.BMP` 248×10), and only
`MAIN.BMP` is rendered by the desktop app.
