# Quickstart: SoundGiraffe in 5 minutes

Build the desktop player, load your music, pick a look, shape the sound, make an
advanced playlist, connect Android and an AI tool — then extend it with a plugin.
Full details are in the linked guides.

## 1. Build the desktop app

Rust **1.97+** and a C compiler are required. On Debian/Ubuntu:

```sh
sudo apt-get install -y build-essential pkg-config libasound2-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
cargo build --release --locked
./target/release/soundgiraffe
```

Optional Linux desktop menu entry: `./target/release/soundgiraffe --install-desktop`,
or install onto `PATH` with `cargo install --path .`. See [INSTALL.md](INSTALL.md)
for Fedora, Arch, Windows and macOS prerequisites.

## 2. Scan a music folder

In the GUI click **📂 Add Folder**, choose your directory and click **Scan Folder**
(or **Settings → Library & Web Services → Music folders: + Add**). Supported
formats include `.mp3`, `.flac`, `.ogg`, `.opus`, `.m4a`, `.aac`, `.wav` and
`.wma`. Headless equivalent:

```sh
./target/release/soundgiraffe --scan /path/to/music
```

Library, playlists and settings live in `~/.soundgiraffe` on Linux unless
`XDG_CONFIG_HOME` is set; `SG_CONFIG_DIR` overrides the directory on every OS.
See [WORKFLOWS.md](WORKFLOWS.md) and [CLI.md](CLI.md).

## 3. Pick a skin and theme

Open **Settings → Appearance**:

- **Theme**: **Follow OS**, **Dark** or **Light** (applies to the Modern layout;
  Follow OS uses `gsettings` on Linux GNOME/MATE/Cinnamon and winit elsewhere).
- **Skin**: **Modern**, **Chrome**, the dark 90s classic looks (**Winamp Classic**
  / **Winamp Midnight**, flat dark chrome with a green LCD), **XMMS** (charcoal
  with teal-green display) or **Audacity** (light toolbar, blue track bars, dark
  waveform panel). Classic looks include the transport, 10-band EQ, visualizer
  and playlist windows; click **✕** on the deck to return to Modern.

For custom looks use **Load .wsz / .sgskin…** in Settings or the top toolbar,
or pass a path on the command line: `soundgiraffe /path/to/palette.sgskin`.
`tools/skins/` ships ready-made `.sgskin` palettes; `soundgiraffe --list-skins`
lists installed skins. See [SKINS.md](SKINS.md).

## 4. Play with the 10-band EQ and visualizer

Press **🎚 EQ** (or `Alt+E`) for the equalizer: 10 bands at 60, 170, 310, 600,
1000, 3000, 6000, 12000, 14000 and 16000 Hz, each −12 to +12 dB, with **ON**,
**AUTO**, presets (Flat, Rock, Pop, Jazz, Classical, Bass Boost, Vocal,
Electronic), **Preamp**, **Balance** and **Crossfade**. Press **📊 VIS** (or
`Alt+D`) for the live 24-bar FFT spectrum and oscilloscope. Transport hotkeys:
`Space`/`X` play-pause, `Z` previous, `B` next, `←`/`→` seek 5 seconds.
See [SKINS.md](SKINS.md#10-band-equalizer) and [KEYBOARD-SHORTCUTS.md](KEYBOARD-SHORTCUTS.md).

## 5. Create an advanced `.sgpl` playlist

`.sgpl` (version 1) is SoundGiraffe's native JSON playlist format: mixing
directives (crossfade, EQ, normalization, gain, repeat), nested AND/OR/NOT rules
with weighted boosts, similarity seeding, deduplication, includes and per-track
overrides. Playlists are stored under `<config_dir>/playlists/*.sgpl`.

- **GUI**: open **Playlists** and use **✦ Autoplaylist** to set artist/album/
  genre/title, min rating and year filters, or **+ New Playlist** from a track
  selection. Export a library playlist with `soundgiraffe --export-sgpl NAME`.
- **MCP / AI tools**: call `playlist_create_advanced`, then
  `playlist_export_sgpl` to write the `.sgpl` file:

  ```json
  {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"playlist_create_advanced","arguments":{"name":"Late Night","rules":{"min_rating":4,"genre_contains":"jazz","shuffle":true,"limit":25},"mixing":{"crossfade_secs":4.0,"normalization":true}}}}
  ```

See [SGPL.md](SGPL.md) for the full schema and [MCP.md](MCP.md#playlists) for
all playlist tools.

## 6. Pair Android over Wi-Fi

1. Desktop **Settings → Android Sync Server**: tick **Enable sync server**, keep
   port `4783` and LAN bind `0.0.0.0` (default when enabled), then click
   **Generate** and copy the token. Allow inbound TCP `4783` and UDP `4784` on
   the local firewall.
2. On the phone (same Wi-Fi), open SoundGiraffe → **Sync**, tap **Find Desktop on
   Wi-Fi** (UDP `4784` discovery fills in host and port; the beacon never sends
   the token), paste the token and tap **Sync with desktop**.
3. Tap **Full Sync (playlists + files + metadata)** for the two-way Sync v1 flow:
   `.sgpl` playlists, audio download/upload, ratings, play counts and skin
   palettes. Use **Push to desktop** for later metadata edits.

Headless server: `soundgiraffe --sync-serve --sync-token TOKEN --bind 0.0.0.0`.
See [SYNC.md](SYNC.md#android-pairing-steps) and [ANDROID-SETUP.md](ANDROID-SETUP.md)
for APK build steps.

**Android Auto**: install the APK with an enabled Android Auto **Unknown sources**
developer option, run `adb forward tcp:5277 tcp:5277` and start the Desktop Head
Unit (DHU) with `--usb`. Full steps are in
[ANDROID-AUTO.md](ANDROID-AUTO.md#desktop-head-unit-dhu-setup).

## 7. Enable MCP for AI tools

The stdio MCP server speaks JSON-RPC 2.0 (`2024-11-05`), with 66 tools and
`soundgiraffe://` resources, and shares the normal config directory:

```sh
soundgiraffe --mcp
```

Register that command as a stdio MCP server in your AI client, for example:

```json
{"mcpServers":{"soundgiraffe":{"command":"/absolute/path/to/target/release/soundgiraffe","args":["--mcp"]}}}
```

Try `library_search`, `mixer_preset`, `playlist_create_advanced` or
`skin_set`. See [MCP.md](MCP.md) for the complete tool list and example session.

## 8. Load a plugin

Native plugins implement ABI v1 using only
[`include/soundgiraffe_plugin.h`](../include/soundgiraffe_plugin.h) (C/C++) or
[`crates/sg-plugin-api`](../crates/sg-plugin-api/Cargo.toml) (Rust `plugin_entry!`
macro). Build the bundled examples with `sh examples/plugins/build.sh`, then:

- GUI: **Plugins → 📂 Load Native Plugin…** or **📂 Load Plugin Directory…**,
  or add a `*.sgplugin` manifest to `<config_dir>/plugins`.
- CLI: `soundgiraffe --list-plugins` and `soundgiraffe --run-plugin NAME`.

See [PLUGIN-DEVELOPMENT.md](PLUGIN-DEVELOPMENT.md) and [PLUGINS.md](PLUGINS.md).

## Where next

[User workflows](WORKFLOWS.md) · [CLI modes](CLI.md) · [Cover art & lyrics](COVER-ART-LYRICS.md)
· [Web radio & podcasts](PODCASTS-RADIO.md) · [Plugins](PLUGINS.md) ·
[Android sync](SYNC.md) · [Android Auto](ANDROID-AUTO.md) ·
[MCP server](MCP.md) · [Keyboard shortcuts](KEYBOARD-SHORTCUTS.md) ·
[FAQ](FAQ.md) · [README](../README.md)
