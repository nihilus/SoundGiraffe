# Keyboard shortcuts and car screen controls

Desktop keyboard shortcuts are implemented in `SoundGiraffeApp::hotkeys`
(`src/app.rs:5230-5300`), called once per frame from the desktop UI update
(`src/app.rs:5845`). Android Auto controls are implemented in
`android/app/src/main/java/com/soundgiraffe/app/car/SoundGiraffeCarService.kt`.

## Desktop keyboard shortcuts

| Key | Action | Details |
| --- | --- | --- |
| `Space`, `X` | Play / pause | `play_pause()`: when stopped, starts the current radio station, the queue's active track, or the first library track; pauses while playing; resumes while paused. |
| `Z` | Previous track | `prev_track()`: if current position is more than 3 seconds, seeks to 0; otherwise moves to the previous queue entry and plays it (stays at the first entry if already there). |
| `B` | Next track | `next_track()`: advances the queue; wraps to the start when repeat-all or shuffle is on, otherwise stops playback at the last track. No-op when the queue is empty. |
| `C` | Pause | `audio.pause()` only; does not start playback when stopped. |
| `V` | Stop | `audio.stop()`: clears the player and any outgoing crossfade, resets status to Stopped. |
| `←`, `→` | Seek back / forward 5 s | `seek_relative(-5)` / `seek_relative(5)`: `position()` saturating subtraction/addition then `audio.seek()`; no upper duration clamp, seek errors are ignored. |
| `Shift+←`, `Shift+→` | Seek back / forward 30 s | Same `seek_relative(-30)` / `seek_relative(30)` path. |
| `Alt+←`, `Alt+→` | Seek back / forward 60 s | Same `seek_relative(-60)` / `seek_relative(60)` path. |
| `↑`, `↓` | Volume +5% / −5% | `adjust_volume(±5)`: rounds `settings.volume * 100`, clamps to 0–100%, calls `audio.set_volume()` and `persist_settings()`. |
| `L` | Add Files | `add_files_dialog()`: native file picker filtered to supported audio extensions; scans the selected files' parent folders and queues the chosen files from index 0. |
| `J` | Bookmarks | Opens the `Dialog::Bookmarks` window to add, jump to and delete bookmarks for the current track (also has a **Jump to Time…** button). |
| `Alt+E` | Toggle equalizer | Flips `show_eq` (10-band EQ panel). |
| `Alt+P` | Toggle playlist | Flips `show_playlist` (classic playlist panel). |
| `Alt+D` | Toggle visualizer | Flips `show_visualizer` (spectrum / oscilloscope LCD panel). |
| `Alt+G` | Jump to Time | Opens the `Dialog::JumpToTime` window with an empty input. |
| `Ctrl+Z` | Undo | `undo_action()`: restores the previous library snapshot and persists it; sets status to `Undid: <label>`. No-op when the undo stack is empty. |
| `Ctrl+Y`, `Ctrl+Shift+Z` | Redo | `redo_action()`: reapplies the undone library snapshot and persists it; sets status to `Redid: <label>`. No-op when the redo stack is empty. |

Hotkeys run in every frame regardless of whether the Modern or classic skin is
active; `show_eq`, `show_playlist` and `show_visualizer` are the same flags
toggled by the toolbar / classic deck buttons (**EQ**, **PL**, **VIS**).

### Focus guard and modifier rules

- **Focus guard:** `hotkeys()` returns immediately if
  `ctx.memory(|m| m.focused().is_some())`. All hotkeys — including `Alt+E` /
  `Alt+P` / `Alt+D`, `Alt+G`, the arrows and `Ctrl+Z`/`Ctrl+Y` — are skipped
  whenever *any* egui widget has focus: text fields, buttons, sliders, combo
  boxes, not just while typing. Defocus the widget before using a shortcut;
  egui's own widget keys (for example `Space` activating a focused button, or
  `Ctrl+Z` inside a text field) take precedence.
- Only fresh key-press events are processed (`Event::Key` with `pressed: true`
  and `repeat: false`), so holding a key does not auto-repeat the action.
- Modifier branches are exclusive and checked in order: `modifiers.alt` first,
  then `modifiers.ctrl`, then everything else. The Alt branch does not check
  Ctrl (so `Ctrl+Alt+E` also toggles the equalizer), and the plain-key branch
  does not check Shift, so `Shift+Space`, `Shift+Z`, etc. still fire the
  unmodified action while `Shift+←/→` selects the ±30 s seek.
- Shortcuts are window-local egui input only: there is no global OS hotkey
  registration and no configurable shortcut map.

### Classic shortcuts that are not implemented as such

Some keys overlap classic Winamp bindings with different meanings:

| Shortcut | Classic Winamp action | Actual status |
| --- | --- | --- |
| `Shift+←` / `Shift+→` | Previous / next track | Bound to ±30 s seek, not track navigation. |
| `Alt+←` / `Alt+→` | Seek ±10 s | Bound to ±60 s seek. |
| `L` | Toggle playlist editor | Opens the Add Files dialog; use `Alt+P` or **PL** for the playlist window. |
| Other `Ctrl+Alt+…` window shortcuts | Open/toggle classic windows | Not bound (only `Alt+E`, `Alt+P`, `Alt+D`, `Alt+G`, `Alt+←/→` are). |
| User-defined / configurable hotkeys | Remappable key map | Not implemented. |

`Alt+G` (Jump to Time), `↑`/`↓` (volume), and `Ctrl+Z` / `Ctrl+Y` /
`Ctrl+Shift+Z` (undo/redo) are implemented here, though undo/redo covers
library snapshots only (ratings, playlist create/delete/import, organize files,
tag edits) — not playback, audio edits or multitrack sessions.

Standard egui text-editing keys still work normally inside a focused text
field; `Ctrl`/`Shift`+click multi-selection in the playlist is mouse-only.

## Android Auto car screen controls

The car UI is a `CarAppService` (`MEDIA` category) using `ListTemplate` rows
rather than a playback template. All car screens share one `MediaController`
bound to the app's playback service (`CarPlayback.controller()`), released when
the car session is destroyed. `CarNowPlayingScreen` displays a 40-character
LCD-style banner plus a status row with `PLAY`/`PAUSE`, elapsed/duration (or
elapsed only for streams), `SHUFFLE:ON/OFF` and `REPEAT OFF` / `REPEAT 1` /
`REPEAT ALL`.

### Now playing (`CarNowPlayingScreen`)

| Row | Control | Implementation |
| --- | --- | --- |
| Play / Pause | Toggle playback | `pause()` if playing, else `play()`. |
| Seek back 15s | Seek −15 s | `seekTo((currentPosition - 15_000).coerceAtLeast(0L))`. |
| Seek forward 15s | Seek +15 s | `seekTo(currentPosition + 15_000)`, clamped to `duration` when `duration > 0`. |
| Previous / Next | Track navigation | `seekToPrevious()` / `seekToNext()`. |
| Shuffle: ON/OFF | Toggle shuffle | `shuffleModeEnabled = !shuffle`. |
| Repeat: … | Cycle repeat | `OFF → ALL → ONE → OFF` (`Player.REPEAT_MODE_OFF` → `REPEAT_MODE_ALL` → `REPEAT_MODE_ONE` → `OFF`). |
| Favorite | Toggle 5-star rating | Shown only when the current item has a non-blank `mediaId`; toggle sets rating `5` when checked, `0` otherwise. Row text: "Rated 5 stars" or "Tap to rate 5 stars". |
| `★☆☆☆☆  Rate 1` … `★★★★★  Rate 5` | Set/clear 1–5 star rating | Five rows, shown only for a non-blank `mediaId`; each row shows `stars` filled stars and `5 - stars` empty ones. Tapping sets rating to `stars`, or clears it to `0` when that rating is already selected ("tap to clear"). Ratings are stored by `mediaId` in app preferences via `repo.setRating()`. |

All of these rows call `invalidate()` after changing state so the template is
rebuilt. `SEEK_STEP_MS = 15_000L`; unlike desktop `←`/`→`, forward seek is
clamped to the known duration.

### Settings (`CarSettingsScreen`) — equalizer presets and skin

- Eight **Equalizer: \<preset\>** rows send `PlaybackService.EQ_PRESET_COMMAND`
  with a `preset` string extra: `Flat`, `Rock`, `Pop`, `Jazz`, `Classical`,
  `Bass Boost`, `Vocal`, `Electronic`. `applyEqPreset()` applies the preset to
  the Android `Equalizer` attached to the player's audio session; the number of
  bands is device-dependent and the effect is optional (unavailable when the
  device has no audio FX stack). These rows do not call `invalidate()`, so the
  row itself gives no visible confirmation.
- A **Skin: …** row cycles the skin mode and calls `invalidate()`. Its hint
  text states the cycle order: `MODERN → WINAMP_CLASSIC → WINAMP_MIDNIGHT`.

### Skin cycle and banner

Every car screen (Home, Library, Radio, Now Playing, Settings) includes a
tappable `Skin: <label>  [chrome <hex> | LCD <hex>]` banner row that calls
`cycleCarSkin()` and `invalidate()`. `CAR_SKIN_CYCLE` is
`[MODERN, WINAMP_CLASSIC, WINAMP_MIDNIGHT]`: each tap advances
`(indexOf(storedMode) + 1) % 3` and persists the result with
`repo.setSkinMode(next)`. A stored `CUSTOM` (or unknown) mode is not part of
the cycle, so `indexOf` returns −1 and the first tap selects `MODERN`.

| Stored `SkinMode` | Banner chrome | Banner LCD |
| --- | --- | --- |
| `WINAMP_CLASSIC` | `#6E727A` | `#5BEB5B` |
| `WINAMP_MIDNIGHT` | `#2E3540` | `#62F2A2` |
| `CUSTOM` | `custom.chrome` | `custom.lcd_fg` |
| `MODERN` / anything else | `#6E727A` | `#5BEB5B` |

The banner reports the palette (with the custom skin's name for `CUSTOM`) as
text only: Car App 1.4.0 has no header background color setter, so the car
templates keep the host's standard chrome and do not render the phone UI's
skin widgets.
