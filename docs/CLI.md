# Command-line modes

The SoundGiraffe executable opens the GUI when no mode flag is given. All headless
modes are dispatched in `src/main.rs` in a fixed order; when several flags are
passed, only the first one in this list runs:

`--help` / `-h` → `--mcp` → `--install-desktop` → `--dump-formats` →
`--dump-id3` → `--analyze-loudness` → `--dump-library` → `--list-plugins` →
`--run-plugin` → `--export-m3u` → `--export-xspf` / `--export-pls` →
`--export-sgpl` → `--import-playlist` → `--dump-radio` → `--list-skins` →
`--usb-export` → `--usb-import` → `--backup` → `--restore` → `--scan` →
`--play` → `--sync-serve` → GUI.

## Paths and exit codes

Library, playlists, podcast subscriptions, settings, radio stations and installed
skins live in `<config_dir>`:

- `$SG_CONFIG_DIR` if set and non-empty
- Linux/BSD: `$XDG_CONFIG_HOME/soundgiraffe`, otherwise `~/.soundgiraffe`
- Windows: `%APPDATA%\soundgiraffe` (fallback `%USERPROFILE%\AppData\Roaming\soundgiraffe`)
- macOS: `~/Library/Application Support/soundgiraffe`

`$SG_SETTINGS` overrides `<config_dir>/settings.txt`. Cover and web-cache files
live in `<cache_dir>` (`$XDG_CACHE_HOME/soundgiraffe`, `%LOCALAPPDATA%\soundgiraffe`
or `~/.cache/soundgiraffe`).

| Exit code | Meaning |
| --- | --- |
| `0` | Success (`--help`, completed scan/dump/export/import/backup/restore/loudness analysis, end of `--play`, `--mcp` on stdin close, or a `--sync-serve` that exits normally) |
| `1` | `--install-desktop` failed |
| `2` | Missing or invalid required argument (`--analyze-loudness`, `--dump-id3`, `--scan`, `--run-plugin`, `--export-m3u`, `--export-xspf`, `--export-pls`, `--export-sgpl`, `--import-playlist`, `--usb-export`, `--usb-import`, `--backup`, `--restore`, `--play`) |
| `3` | Runtime failure: file read/parse/decode error, loudness analysis error, library save error, playlist not found, plugin load/run error, audio error, sync bind error, USB bundle error, backup/restore error |

Usage text is printed with `--help` and also appended to argument-error messages
on stderr.

## `--help` (also `-h`)

```sh
soundgiraffe --help
```

Prints the usage text to stdout and exits `0`:

```text
SoundGiraffe - music library, player, web radio and Winamp skins

USAGE:
  soundgiraffe [FILE|DIR]               GUI (load a file or scan a folder)
  soundgiraffe --help
  soundgiraffe --install-desktop        install Linux/BSD icons and menu entry
  soundgiraffe --scan DIR...            scan music folders into the library
  soundgiraffe --dump-library           print the library as JSON
  soundgiraffe --dump-formats           list supported audio formats
  soundgiraffe --dump-id3 FILE          parse and print ID3v2/v1 tags
  soundgiraffe --analyze-loudness FILE  print EBU R128 / ReplayGain report as JSON
  soundgiraffe --list-plugins [DIR]     list *.sgplugin manifests
  soundgiraffe --run-plugin NAME [FILE] run a plugin over a file or library
  soundgiraffe --export-m3u NAME [--out FILE]  export a playlist as M3U
  soundgiraffe --export-xspf NAME [--out FILE] export a playlist as XSPF
  soundgiraffe --export-pls NAME [--out FILE]  export a playlist as PLS
  soundgiraffe --export-sgpl NAME [--out FILE] export a playlist as .sgpl
  soundgiraffe --import-playlist FILE    import an M3U/XSPF/PLS/.sgpl playlist
  soundgiraffe --dump-radio             print radio stations as JSON
  soundgiraffe --list-skins             list installed Winamp-style skins
  soundgiraffe --usb-export DIR         export library, radio and .sgpl playlists into DIR
  soundgiraffe --usb-import DIR         import a USB/MTP bundle into library and radio
  soundgiraffe --backup FILE [--include-secrets]
                                        write a backup of library, radio and settings to FILE
  soundgiraffe --restore FILE           restore library, radio and settings from FILE
  soundgiraffe --play FILE              play one audio file
  soundgiraffe --sync-serve [--sync-token TOKEN] [--bind ADDR] [--port PORT]
                                        run the Android sync HTTP server
  soundgiraffe --mcp                   MCP (Model Context Protocol) server over
                                        stdio: JSON-RPC 2.0, one message per line
```

## `--install-desktop`

```sh
soundgiraffe --install-desktop
```

Installs seven hicolor PNG icons (16, 22, 24, 32, 48, 64 and 512 px) and
`applications/soundgiraffe.desktop` under `$XDG_DATA_HOME` if it is an absolute
path, otherwise `$HOME/.local/share`. The menu entry's `Exec` line uses the
running executable path with spaces escaped.

- stdout (success, exit `0`): one `installed <path>` line per file, eight lines total.
- stderr (failure, exit `1`): `soundgiraffe: <error>`. Fails on Windows and macOS
  (`--install-desktop is for Linux and BSD desktops`), when neither
  `XDG_DATA_HOME` nor `HOME` is set, or when the executable path is not UTF-8.

## `--dump-formats`

```sh
soundgiraffe --dump-formats
```

Prints one line per entry in `src/formats.rs` (27 lines) and exits `0`. Columns
are left-aligned with widths 6, 22 and 24:

```text
mp3       MP3                    MPEG-1/2 Layer III       playable=true tags=true
ogg       Ogg Vorbis             Vorbis                   playable=true tags=true
...
```

Exact format string: `{extension:<6} {name:<22} {codec:<24} playable={playable} tags={tag_readable}`.
Ten extensions are playable and tag-readable (`mp3`, `ogg`, `oga`, `opus`,
`flac`, `m4a`, `mp4`, `aac`, `wav`, `aiff`); 11 are tag-readable only; six
module/MIDI extensions have neither flag set.

## `--dump-id3 FILE`

```sh
soundgiraffe --dump-id3 "/music/Album/01 - Artist - Title.mp3"
```

Parses ID3v1 and ID3v2.2–2.4 with the read-only parser in `src/id3.rs` and
prints a pretty-printed JSON `Id3Tag` object to stdout, exit `0`:

```json
{
  "version": [2, 3],
  "title": "Title",
  "artist": "Artist",
  "album_artist": null,
  "album": "Album",
  "genre": "Rock",
  "year": 2020,
  "track": 1,
  "disc": null,
  "comment": null,
  "lyrics": null,
  "rating": 4,
  "cover": { "mime_type": "image/jpeg", "data": [255, 216, 255, ...] },
  "frames": { "TIT2": "Title", "TPE1": "Artist" }
}
```

`version` is `[major, minor]`; `rating` is a 0–5 star value derived from `POPM`;
`cover.data` is a byte array of the `APIC`/`PIC` image; `frames` holds decoded
frame text keyed by frame ID. Missing fields are `null`.

- stderr `--dump-id3 needs a FILE` + usage, exit `2` when FILE is missing or starts with `-`.
- stderr `<error>`, exit `3` when the file cannot be read or parsed.

## `--analyze-loudness FILE`

```sh
soundgiraffe --analyze-loudness "/music/Artist/Album/01 - Title.mp3"
```

Decodes `FILE` through `audio_edit::decode_samples` (rejecting files over 64 MiB
and stopping at 32,000,000 samples) and analyzes it with
`replaygain::analyze_file(..., DEFAULT_TARGET_LUFS)` (`-18.0` LUFS). Prints a
pretty-printed JSON `LoudnessReport` to stdout and exits `0`:

```json
{
  "integrated_lufs": -16.25,
  "peak_dbfs": -3.01,
  "track_gain_db": -1.75,
  "track_peak": 0.707,
  "ebu_gain_db": -6.75
}
```

`integrated_lufs` is ITU-R BS.1770 / EBU R128 integrated loudness using
K-weighting (pre-filter plus RLB high-pass), 400 ms blocks with 75 % overlap, an
absolute gate at -70 LUFS and a relative gate at -10 LU. It is `null` (and both
gain fields are `null`) when the audio is shorter than 400 ms, silent, or has no
blocks passing the gates. `peak_dbfs` is the sample peak floored at -120 dBFS and
`track_peak` is the linear sample peak. `track_gain_db` is the gain to reach the
default -18 LUFS target and `ebu_gain_db` is the gain to reach -23 LUFS
(`EBU_R128_TARGET_LUFS`); both are clamped to -24..=+24 dB.

- stderr `--analyze-loudness needs a FILE` + usage, exit `2` when FILE is missing
  or starts with `-`.
- stderr `<error>`, exit `3` when the file cannot be read or decoded (`cannot
  decode`, `invalid audio stream`, `file too large`, etc.).

## `--dump-library`

```sh
soundgiraffe --dump-library
```

Loads `<config_dir>/library.json` and prints the `Library` object as pretty
JSON to stdout, exit `0`:

```json
{
  "tracks": [
    {
      "id": "0123456789abcdef",
      "path": "/music/Artist/Album/01 - Title.mp3",
      "title": "Title",
      "artist": "Artist",
      "album_artist": "",
      "album": "Album",
      "genre": "Rock",
      "year": 2020,
      "track": 1,
      "disc": 1,
      "duration_ms": 210000,
      "size_bytes": 3456789,
      "rating": 4,
      "play_count": 2,
      "last_played": 1700000000,
      "lyrics": "",
      "comment": "",
      "cover_path": null
    }
  ],
  "playlists": [
    { "id": "pl-1234abcd", "name": "Favorites", "track_ids": ["0123456789abcdef"], "auto": null }
  ],
  "folders": ["/music"]
}
```

A missing or malformed library file yields an empty library (`{"tracks": [], "playlists": [], "folders": []}`).

## `--scan DIR...`

```sh
soundgiraffe --scan /music /more/music
```

Recursively scans the listed folders plus every folder already stored in
`library.folders`, then saves `<config_dir>/library.json`. Scanning is bounded
to depth 12 and 100,000 files and skips symlinks. Tag fields are refreshed from
the files; `rating`, `play_count`, `last_played`, `lyrics` and `cover_path` are
preserved from the previous library entry. Tracks no longer on disk are pruned
and removed from static playlist membership.

- stdout (exit `0`): `scanned <N> folder(s): +<added> added, ~<updated> updated, -<removed> removed`
- stderr: per-directory or per-file errors indented with two spaces (`  <error>`) after the summary line.
- stderr `--scan needs at least one DIR` + usage, exit `2` if no folder argument is given.
- stderr `cannot save library: <error>`, exit `3` if the library file cannot be written.

## `--list-plugins [DIR]`

```sh
soundgiraffe --list-plugins
soundgiraffe --list-plugins --plugin-dir ./examples/plugins
```

Loads `*.sgplugin` manifests from the default directories
(`<config_dir>/plugins`, `<executable dir>/plugins`, `./plugins`) plus each
`--plugin-dir DIR` (repeatable), then lists the built-in Rust plugins. Load
messages (`[Plugin] ...`) are printed to stdout, followed by one tab-separated
record per plugin:

```text
name<TAB>version<TAB>kind<TAB>enabled
```

`kind` is `rust`, `declarative` or `native`; `enabled` is `true` or `false`.
Exits `0`.

**Implementation note:** the usage line shows `[DIR]`, but the code reads extra
directories only from `--plugin-dir DIR`. A bare positional directory after
`--list-plugins` is ignored. Each `--plugin-dir` call also reloads the default
plugin directories, so manifest plugins from those directories appear once per
`--plugin-dir` argument.

## `--run-plugin NAME [FILE]`

```sh
soundgiraffe --run-plugin "Top Rated Report"
soundgiraffe --run-plugin "Auto-Tag from Filename" --plugin-dir ./examples/plugins
soundgiraffe --run-plugin "Hello Declarative" /music/track.mp3
```

Runs one plugin by exact name. Extra directories come from `--plugin-dir DIR`
(repeatable) in addition to the default plugin directories. With an optional
`FILE` after `NAME`, that single file is read as one track; otherwise the saved
library (`<config_dir>/library.json`) supplies the tracks.

- stderr: manifest load messages (`[Plugin] ...`).
- stdout (exit `0`): plugin output lines, each prefixed with `[<name>] `.
- stderr `--run-plugin needs a NAME` + usage, exit `2` if `NAME` is missing.
- stderr `<error>`, exit `3` if `FILE` cannot be read, the plugin is unknown
  (`unknown plugin '<name>'`), or the plugin returns an error.

`run_named` does not check the `enabled` flag, so a disabled plugin can still be
run by name.

## `--export-m3u NAME [--out FILE]`

```sh
soundgiraffe --export-m3u "Favorites"
soundgiraffe --export-m3u pl-1234abcd --out favorites.m3u
```

Finds a static or autoplaylist in `<config_dir>/library.json` by `name` or `id`
and expands its tracks into M3U text:

```text
#EXTM3U
#PLAYLIST:Favorites
#EXTINF:210,Artist - Title
/music/Artist/Album/01 - Title.mp3
```

`#EXTINF` uses whole seconds and `Unknown` when the artist is empty; path lines
are the stored absolute or relative track paths.

- With `--out FILE`: writes the file and prints `wrote <FILE>` to stdout; write
  failure prints `<error>` to stderr and exits `3`.
- Without `--out`: prints the M3U text to stdout.
- stderr `--export-m3u needs a NAME` + usage, exit `2` if `NAME` is missing.
- stderr `playlist '<NAME>' not found`, exit `3` if no playlist matches.

## `--play FILE`

```sh
soundgiraffe --play "/music/Artist/Album/01 - Title.mp3"
```

Reads the file's tags with `read_track`, opens the default audio output device
(`rodio`/`cpal`), plays that single file and polls playback until it finishes.
The headless engine uses default mixer settings (the GUI's saved EQ, preamp,
balance, crossfade and volume settings are not loaded).

- stdout (exit `0`): `playing <display_artist> — <display_title>`, then blocks
  until playback ends. `display_artist` is `Unknown artist` when the tag is
  empty; `display_title` falls back to the file stem.
- stderr `--play needs a FILE` + usage, exit `2` if `FILE` is missing.
- stderr `<error>`, exit `3` if the file cannot be read or decoded, or no audio
  output device is available.

## `--sync-serve [--sync-token TOKEN] [--bind ADDR] [--port PORT]`

```sh
soundgiraffe --sync-serve --bind 0.0.0.0 --port 4783 --sync-token MY_TOKEN
```

Starts the local HTTP/1.1 sync server (API v1) for the Android companion app.
Settings are loaded from `$SG_SETTINGS` or `<config_dir>/settings.txt`; the
flags override `sync_token`, `sync_bind` and `sync_port` (a `--port` value that
does not parse as `u16` is ignored). If no token is configured or supplied, one
is generated. The server loads `<config_dir>/library.json` and
`<config_dir>/radio.json` into memory; `now_playing` starts empty.

The bind address is `127.0.0.1` unless `--bind` is given (the GUI's
`sync_bind_address()` widens to `0.0.0.0` when sync is enabled, but this headless
mode does not). The port defaults to `4783`. Every endpoint requires
`Authorization: Bearer <token>` and serves JSON on `/api/v1/*` (`ping`,
`library`, `rating`, `playcount`, `playlist`, `radio`, `nowplaying`, `skins`).
Requests are capped at 1 MiB and 8 concurrent connections.

- stdout: `SoundGiraffe sync on <addr> token=<token>`, e.g.
  `SoundGiraffe sync on 0.0.0.0:4783 token=sg-...`. The process then waits
  indefinitely in `ctrl_c_wait()`; `server.stop()` and exit `0` are unreachable
  without a signal handler, so termination is by signal.
- stderr `<error>`, exit `3` if the address or port cannot be bound.

## `--export-xspf NAME [--out FILE]` and `--export-pls NAME [--out FILE]`

Export a named playlist (or playlist id) in XSPF 1.0 XML or PLS format. With
`--out FILE`, writes the file and prints `wrote <FILE>`; otherwise prints the
playlist to stdout. Missing name exits `2`; unknown playlist or write error
exits `3`.

## `--export-sgpl NAME [--out FILE]`

```sh
soundgiraffe --export-sgpl "Favorites"
soundgiraffe --export-sgpl pl-1234abcd --out favorites.sgpl
```

Finds a static or autoplaylist in `<config_dir>/library.json` by `name` or `id`
and converts it to a version 1 `.sgpl` document with
`SgplPlaylist::from_library_playlist`. Autoplaylists keep their `rules` and
evaluated `entries`; static playlists export their track entries.

- With `--out FILE`: writes pretty JSON atomically (creating parent directories)
  and prints `wrote <FILE>` to stdout; write failure prints `<error>` to stderr
  and exits `3`.
- Without `--out`: prints the pretty-printed `.sgpl` JSON to stdout.
- stderr `--export-sgpl needs a NAME` + usage, exit `2` if `NAME` is missing or
  looks like a flag.
- stderr `playlist '<NAME>' not found`, exit `3` if no playlist matches.

See [SGPL.md](SGPL.md) for the document format.

## `--import-playlist FILE`

```sh
soundgiraffe --import-playlist /music/road_mix.m3u
soundgiraffe --import-playlist /media/USB/SoundGiraffe/playlists/late-night.sgpl
```

Dispatches on the file extension (case-insensitive):

- `.m3u` / `.m3u8`: `Library::import_m3u` resolves relative audio paths against
  the playlist's directory, reads `#PLAYLIST:` for the name and `#EXTINF:` for
  metadata, and adds newly found audio files to the library.
- `.sgpl`: `SgplPlaylist::from_json` parses and validates the document (format
  `sgpl` or `SoundGiraffe Playlist`, supported version); `import_sgpl_into_library`
  resolves relative entry paths against the playlist's directory, reads missing
  tracks from disk using `entry.track_id` or a path-derived id, and evaluates
  `rules` (or returns static entries when no rules are set). The playlist name
  comes from `sgpl.name`, falling back to the file stem when blank.
- `.xspf` / anything else (treated as XSPF) and `.pls`: parses the locations,
  resolves relative paths against the playlist's directory, adds matching audio
  files to the library, and uses the file stem as the playlist name.

Creates a playlist with the resulting track ids, saves `<config_dir>/library.json`,
and prints `imported playlist '<name>' [<id>] with N track(s)`.

- stderr `--import-playlist needs a FILE` + usage, exit `2` if `FILE` is missing
  or looks like a flag.
- stderr `cannot read <file>`, invalid `.sgpl` JSON/version error, or
  `cannot save library: <error>`, exit `3`.

## `--usb-export DIR` and `--usb-import DIR`

```sh
soundgiraffe --usb-export /media/USB/SoundGiraffe
soundgiraffe --usb-import /media/USB/SoundGiraffe
```

Offline USB/MTP folder-bundle sync against `<config_dir>/library.json` and
`<config_dir>/radio.json`. `DIR` receives `soundgiraffe-sync.json`, `audio/`
and `playlists/*.sgpl` directly (Android expects a `SoundGiraffe` subfolder on
the drive root; pass `<drive>/SoundGiraffe` when writing for Android).

- `--usb-export DIR` calls `export_bundle(path, &lib, &radio, "desktop")`,
  copying audio files (skipping missing, unreadable, symlinked or >256 MiB
  files) and writing `.sgpl` playlists. Prints
  `exported USB bundle to <DIR>: <T> tracks, <P> playlists, <S> stations, <F> files copied, <E> error(s)`
  and any per-item errors on stderr prefixed with two spaces. Exit `3` when any
  item failed; if the manifest cannot be read either, prints the errors plus
  `cannot read exported manifest: <error>` and exits `3`.
- `--usb-import DIR` calls `import_bundle`, rejecting a malformed or unsafe
  manifest before modifying the library. Prints
  `imported USB bundle from <DIR>: +<added> tracks added, ~<updated> tracks updated, <copied> files copied, <merged> playlists merged, <merged> stations merged, <conflicts> conflicts, <E> error(s)`
  and any per-item errors on stderr prefixed with two spaces, exit `0`; a
  manifest-level error prints `<error>` and exits `3`.
- Missing `DIR` or a value starting with `-` prints `--usb-export needs a DIR`
  or `--usb-import needs a DIR` + usage and exits `2`.

See [BLUETOOTH-USB-SYNC.md](BLUETOOTH-USB-SYNC.md) for the bundle layout and
merge rules.

## `--backup FILE [--include-secrets]` and `--restore FILE`

```sh
soundgiraffe --backup backup.json
soundgiraffe --backup backup-with-secrets.json --include-secrets
soundgiraffe --restore backup.json
```

`--backup FILE` collects `<config_dir>/library.json`, `radio.json`, settings
(`$SG_SETTINGS` or `<config_dir>/settings.txt`), `session.json`,
`bookmarks.json`/`bookmarks.txt`, and `lastfm.json`/`lastfm.txt` into a version
1 `soundgiraffe-backup` JSON file written atomically to `FILE`. By default,
`sync_token`, `lastfm*` keys and settings keys containing `token`, `secret`,
`password` or `api_key` are stripped and Last.fm state is omitted;
`--include-secrets` keeps them. Prints
`wrote backup <FILE>: <T> track(s), <P> playlist(s), <S> station(s), <E> extra file(s), secrets=<true|false>`.

`--restore FILE` validates the `format` (`soundgiraffe-backup`, `soundgiraffe`
or `sg-backup`) and `version` (`1`), then atomically overwrites `library.json`,
`radio.json`, settings, session, bookmarks and Last.fm state for every field
present in the backup. It does not restore audio files or caches. Prints
`restored backup <FILE>: <T> track(s), <P> playlist(s), <S> station(s)` when the
backup JSON parses, otherwise `restored backup <FILE>`.

- Missing `FILE` (or a value starting with `-`) prints `--backup needs a FILE`
  or `--restore needs a FILE` + usage, exit `2`.
- Read, parse, format/version validation or write failure prints `<error>`,
  exit `3`.

## `--mcp`

```sh
soundgiraffe --mcp
```

Starts the Model Context Protocol server over stdio: JSON-RPC 2.0 with one
message per line on stdin/stdout, diagnostics on stderr (`[mcp] ...`). It uses
the normal config directory (`$SG_CONFIG_DIR` overrides it), prints
`[mcp] stdin closed, exiting` and exits `0` when stdin closes. This mode is
dispatched right after `--help`, before all other flag modes. See
[MCP.md](MCP.md) for the protocol and tool list.

## `--dump-radio` and `--list-skins`

`--dump-radio` prints `radio.json` (stations and favorites) as pretty JSON.
`--list-skins` prints one `label\tpath` line per installed skin, with
`built-in` for the Winamp Classic and Winamp Midnight presets.

## Default GUI invocation

With no headless flag, `soundgiraffe [FILE|DIR]` opens the GUI. The first
argument is used as follows: a directory is added to the music folders and
scanned; an audio file is added to the library and queued; an `.m3u`/`.m3u8` or
`.sgpl` file is imported as a playlist (with its tracks queued); a
`.wsz`/`.zip`/`.sgskin`/`.json` skin file is loaded as the current skin. See
[WORKFLOWS.md](WORKFLOWS.md) for the step-by-step GUI procedures.
