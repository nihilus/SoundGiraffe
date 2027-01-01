# User workflows

Step-by-step procedures for the features implemented in the desktop application
(`src/app.rs`, `src/library.rs`, `src/tagwrite.rs`, `src/advanced.rs`,
`src/plugins.rs`, `src/skins.rs`, `src/sync.rs`, `src/podcasts.rs`, `src/web.rs`,
`src/session.rs`) and the Android companion's sync client. Command-line
equivalents are in [CLI.md](CLI.md).

`<config_dir>` is `$SG_CONFIG_DIR`, otherwise `$XDG_CONFIG_HOME/soundgiraffe`
(or `~/.soundgiraffe`) on Linux/BSD, `%APPDATA%\soundgiraffe` on Windows, or
`~/Library/Application Support/soundgiraffe` on macOS. `<cache_dir>` is
`$XDG_CACHE_HOME/soundgiraffe`, `%LOCALAPPDATA%\soundgiraffe` or
`~/.cache/soundgiraffe`.

## Import a library

1. Open **📂 Add Folder** in the top toolbar (or **Settings → Library & Web Services → Music folders: + Add**).
2. Pick a folder, or type a path, then click **Scan Folder**. For headless import, run `soundgiraffe --scan /path/to/music` (multiple directories accepted).
3. The scan walks the folder recursively (depth limit 12, 100,000 files, symlinks skipped) and reads tags for all 27 registered extensions. Use `soundgiraffe --dump-formats` to see which are playable and tag-readable.
4. To add individual files instead, click **🎵 Add Files** and select audio files; their parent folders are scanned and the selected files are queued and played from the first one.
5. Check the status line for `Scan: +<added> added, ~<updated> updated, -<removed> removed`. Errors are appended to the Output pane (reachable from the Plugins view).
6. Inspect the saved database with `soundgiraffe --dump-library`. Tracks are stored in `<config_dir>/library.json` with an ID derived from the path, and are grouped under Tracks, Artists, Albums, Genres, Recent, Top Rated and Playlists in the sidebar.
7. Optional: enable **Watch music folders (periodic rescan)** in Settings to rescan every 30 seconds while nothing is playing (when music folders are configured and the library has no folders yet).

Rescanning refreshes tag fields, preserves `rating`, `play_count`, `last_played`, `lyrics` and `cover_path`, and removes tracks whose files are gone (including from static playlists). On first import, a 0–5 rating is imported from `POPM` and lyrics from `USLT` or `<stem>.lrc` sidecars if no tag lyrics exist.

## Fetch cover art and lyrics

1. In **Settings → Library & Web Services**, keep **Fetch cover art & lyrics from web services** enabled (on by default) and **Show lyrics panel** enabled (on by default). Fetching is triggered automatically on playback (`play_id` → `maybe_fetch_art_and_lyrics`); there is no manual fetch button.
2. During scanning, embedded cover pictures up to 8 MiB are extracted and cached in `<cache_dir>/covers/<track_id>.{png,webp,jpg}`; embedded or `<stem>.lrc` lyrics are stored on the track.
3. Play a track. If it has no valid cover path and no cached web cover, `maybe_fetch_art_and_lyrics` spawns a background lookup that searches album artwork and falls back to a release/cover-archive lookup; PNG/JPEG results are cached in `<cache_dir>/webcovers/<track_id>.jpg`.
4. If the track's lyrics are empty, a background lookup tries a synced/plain lyrics API (LRCLIB) and then a fallback lyrics API (lyrics.ovh); the text is cached in `<cache_dir>/lyrics/<track_id>.txt` and stored on the track.
5. Open **Now Playing** to see the cover and the **Lyrics** panel; LRC timestamps are stripped for plain display (`web::plain_lyrics`, no active-line highlighting). `poll_web` applies results to the library and saves `library.json`; inspect stored `lyrics` and `cover_path` with `soundgiraffe --dump-library`. If nothing has been fetched yet, the panel shows a message explaining that lyrics are fetched automatically from the configured web services when available.

Requests have a 12-second timeout, a 2 MiB JSON cap and an 8 MiB image cap. There is no cache TTL or invalidation, and lookups need non-empty artist/title (plus artist/album for cover art).

## Edit ID3 tags

1. In the Tracks table, tick the checkbox of exactly one track, then click **✎ Edit Tags** in the top toolbar.
2. The **Edit Tags** dialog loads Title, Artist, Album, Genre, Year, Track and Rating (0–5) from the library entry. Change the values and click **Save to File**.
3. `src/tagwrite.rs` writes only the edited fields to every writable tag type present on the file (creating a primary tag if none exists), leaving other tags such as embedded cover art and lyrics intact. When both ID3v1 and ID3v2 tags are present, both are updated so an accompanying tag cannot leave stale values.
4. Ratings are written as a `POPM` frame (1–5 stars); setting rating to `0` removes the `POPM` frame. Formats without a `POPM` mapping skip the rating.
5. After a successful write, the library is rescanned and the status reads `Tags saved`; a failure shows `Tag write failed: <error>`.
6. Inspect the resulting ID3v1/v2.2–2.4 frames read-only with `soundgiraffe --dump-id3 FILE`, which prints a JSON object with `version`, text fields, `rating`, `cover` (MIME type and byte array) and decoded `frames`.

`--dump-id3` and `src/id3.rs` are read-only; editing is done through the dialog above or **♻ Auto-Tag** below, both via `src/tagwrite.rs`. Star ratings set directly in the track table's Rating column are stored in `library.json` only and do not rewrite the file.

## Auto-tag from filenames

1. Select one or more tracks in the Tracks table and click **♻ Auto-Tag**.
2. For each selected file, `auto_tag_filename` reads the filename stem (underscores become spaces) and recognizes:
   - `03 - Artist - Title.mp3` → track `3`, artist `Artist`, title `Title`
   - `03. Artist - Title.flac` → same, with `.` or `-` after the 1–3 digit number
   - `Artist - Title.mp3` → artist and title, no track number
   - Separators ` - `, ` – ` and ` — ` are accepted; a stem without a separator becomes the title.
3. The derived title, artist and track fields overwrite those values in the files using the same tag writer as the Edit Tags dialog, then the library is rescanned. The status shows `Auto-tagged <N> files`.
4. To preview which files look auto-taggable without changing them, run the built-in `Auto-Tag from Filename` plugin from the Plugins view (**Run**) or `soundgiraffe --run-plugin "Auto-Tag from Filename"`. It reports up to five `would split ...` examples and the total count of tracks with empty artist and title; it does not modify tags. Declarative `rename-pattern` plugins likewise only print preview paths.

## Organize and rename files with placeholders

1. In Settings → **Organize pattern**, set the default template (initially `<Artist>/<Album>/<Track> - <Title>`).
2. Select the tracks to move in the Tracks table and click **🗂 Organize Files**.
3. Edit **Pattern** in the preview dialog; supported placeholders are `<Artist>`, `<AlbumArtist>`, `<Album>`, `<Title>`, `<Track>`, `<Year>`, `<Genre>` and `<Disc>`. `<Track>` is zero-padded to two digits when non-zero; values outside ASCII letters/digits, space, `-`, `_` and `.` become `_`. If the rendered destination has no extension, the source file's extension is appended.
4. Review the `source → destination` list in the preview pane; it updates when the pattern changes.
5. Click **Execute Move / Rename**. Missing destination directories are created, files are moved with `std::fs::rename`, and `track.path` and `track.id` are updated in `library.json`. The status shows `Organized <N> files`.

Collisions with an existing destination, identical source/destination paths and missing sources are skipped silently. `.lrc` sidecars and cover caches are not moved, and there is no rollback if a later rename in the batch fails.

## Static and auto playlists

**Static playlist**

1. Tick tracks in the Tracks table and click **🗒 New Playlist** (toolbar) or **+ New Playlist** (Playlists view). `from_selection` is true when tracks are selected; otherwise the playlist starts empty.
2. Enter a name and click **Create**. The playlist appears under PLAYLISTS in the sidebar with a `♱` icon.
3. To remove selected tracks from the currently open static playlist, click **Remove from playlist** in the table toolbar.
4. To queue a playlist for playback, select it in the sidebar, then click **▶ Play Selection** (or click a row to start playback at that row).

**Autoplaylist**

1. In the Playlists view, click **✦ Autoplaylist**.
2. Fill in any combination of Artist, Album, Genre and Title substring rules, `Min rating` (0–5), and `Year from` / `Year to` (0 disables a bound). All filled-in rules must match.
3. Click **Create Autoplaylist**. It appears with a `✦` icon, and membership is evaluated dynamically from the library on read, so it updates as tracks, ratings or tags change.

Playlists are stored in `<config_dir>/library.json`. Deletion is available through the sync API (`DELETE /api/v1/playlist?id=...`), not through a GUI button.

## M3U, XSPF and PLS import/export

**Import M3U / M3U8 in the GUI**

1. Launch `soundgiraffe /path/to/playlist.m3u` (or `.m3u8`), or in classic skin mode use the playlist window's **LOAD** button (filtered to `.m3u` / `.m3u8`).
2. `#PLAYLIST:` sets the playlist name (otherwise the file stem is used); `#EXTINF:` titles fill in empty track titles; relative file paths are resolved against the playlist's folder.
3. Audio files not yet in the library are read and added; a static playlist with the resolved track IDs is created and saved.

**Import M3U / M3U8 / XSPF / PLS from the CLI**

1. Run `soundgiraffe --import-playlist FILE` with an `.m3u`, `.m3u8`, `.xspf` or `.pls` file.
2. M3U/M3U8 follows `#PLAYLIST:` and resolves relative audio paths against the playlist's folder; XSPF uses `parse_xspf` (`<location>` entries) and PLS uses `parse_pls` (`FileN` entries).
3. Audio files referenced by the playlist that are not yet in the library are read and added, a static playlist named after `#PLAYLIST:` or the file stem is created, and the command prints `imported playlist '<name>' [<id>] with N track(s)`.
4. GUI import dialogs and the default-GUI file argument accept M3U/M3U8 only; use `--import-playlist` for XSPF and PLS files.

**Export from the GUI**

- From the Tracks table, select tracks and click **Export M3U…** to save a `#EXTM3U` file named `playlist.m3u` with `#PLAYLIST:SoundGiraffe` and `#EXTINF` lines.
- From the Tracks table, select tracks and click **XSPF / PLS…**; the file chooser defaults to `playlist.xspf`. A filename ending in `.pls` writes INI-style PLS (`[playlist]`, `FileN`, `TitleN`, `LengthN`, `Version=2`); otherwise it writes XSPF 1.0 XML (`<title>`, `<creator>`, `<album>`, `<duration>`, `<location>`). The chosen extension selects the format.
- In classic skin mode, **SAVE** exports the current queue (or the whole library when the queue is empty) as `winamp.m3u`.

**Export from the CLI**

- `soundgiraffe --export-m3u "NAME" [--out FILE]` exports a saved playlist by name or ID as M3U; omitting `--out` prints the M3U text to stdout.
- `soundgiraffe --export-xspf "NAME" [--out FILE]` and `soundgiraffe --export-pls "NAME" [--out FILE]` export the tracks of a saved playlist by name or ID via `export_xspf` / `export_pls`; omitting `--out` prints the text to stdout.

## Duplicate cleanup

1. Click **🔍 Duplicates** in the Tracks table toolbar.
2. `find_duplicates` groups tracks sharing normalized `(artist, title)` or identical `(size_bytes, duration_ms)` using union-find, and reports `<N> duplicate group(s) found` in the status line.
3. Up to ten groups are logged as `[Duplicates] <id>, <id>, ...` lines in the Output pane, and the view switches to Plugins where that Output pane is shown.
4. Review the logged track IDs against `--dump-library` (which shows their paths), then remove or reorganize unwanted copies manually and rescan (**📂 Add Folder** / **Scan** or `--scan`) to update the library. There is no automatic deletion or merging of duplicates.

## Load a Winamp skin

1. In the top toolbar's skin combo box choose **Winamp Classic**, **Winamp Midnight** or **Modern**, or an installed skin from `<config_dir>/skins`. In classic mode, the **✕** button on the deck returns to Modern mode.
2. To load a custom skin, click **Load Skin…** in the skin combo (or **Settings → Skin → Load .wsz / .sgskin…**). Enter or browse to a `.wsz` / `.zip` archive, a skin directory, or a `.sgskin` / `.json` palette file, then click **Install & Apply**.
3. `SkinPack::load` indexes ZIP entries by uppercased basename (subdirectories are flattened), decodes `.BMP`/`.PNG` bitmaps up to 4096×4096 (drawing `MAIN.BMP` at up to 620×180 on the deck) and reads `skin.xml`/`skin.ini` for name, author and LCD/text colours. `.sgskin` JSON files define `name`, `author`, `dark`, `chrome`, `panel`, `raised`, `lcd_bg`, `lcd_fg`, `accent`, `text`, `bevel_light` and `bevel_dark`.
4. **Install & Apply** copies the pack into `<config_dir>/skins`, writes `<palette name>.sgskin`, sets the active skin and saves `settings.txt`. The status shows `Skin loaded: <name>`, or `Skin error: <error>`.
5. Alternative: pass the skin file on the command line, `soundgiraffe /path/to/skin.wsz`, to open the GUI with it loaded.
6. To inspect installed skins headlessly, run `soundgiraffe --list-skins`; it prints one `label\tpath` line per skin, with `built-in` for the Winamp Classic and Winamp Midnight presets.

Only palette visuals are applied; there is no bitmap coordinate/region compositing, and ZIP archives must use deflate (no bzip2/zstd). The active palette is shared with Android through sync, but skin bitmaps are not transferred. See [SKINS.md](SKINS.md) for the palette schema and classic controls.

## Android pairing and sync

1. On the desktop, open **Settings → Android Sync Server** (or start `soundgiraffe --sync-serve --bind 0.0.0.0 --port 4783 --sync-token TOKEN` headlessly).
2. Tick **Enable sync server**. The default port is `4783`; with sync enabled the GUI binds `0.0.0.0` for LAN access unless the **Bind** field is a wildcard or changed explicitly (**Apply bind** restarts the server). The headless server binds `127.0.0.1` unless `--bind` is given.
3. Click **Generate** (or supply a token). If the token is empty, one is generated automatically; it is saved in `settings.txt` (`sync_token`) and kept across restarts. Copy the token and note the listening address shown in **Status** (or printed as `SoundGiraffe sync on <addr> token=<token>`).
4. Ensure both devices are on the same LAN, the desktop firewall allows inbound TCP on the sync port, and the desktop's LAN IP is known.
5. On Android, open **Sync**, enter the desktop IP as host, the port (`4783` by default) and the token, then tap **Sync with desktop**. The app calls `GET /api/v1/ping` and `GET /api/v1/library`, merging synced ratings and play counts into its local library and storing the first received skin palette as its custom skin.
6. Use **Push to desktop** to send ratings, playlists and radio stations (or any subset) using `POST /api/v1/rating`, `POST /api/v1/playlist` and `POST /api/v1/radio`. The server also supports `POST /api/v1/playcount`, `POST /api/v1/nowplaying`, `DELETE /api/v1/playlist?id=...` and `GET /api/v1/skins`.
7. If pairing fails, recheck the IP, port, exact token match and firewall rule.

Transport is plain HTTP with `Authorization: Bearer <token>` required on every endpoint (including `/ping`); bind to LAN only on a trusted network. See [SYNC.md](SYNC.md) for endpoint bodies, status codes and known client limitations.

## Web radio stations

1. In the sidebar's EXTRAS section, open **📻 Web Radio**. Enter a station name and genre/tag in the top fields and click **🔍 Radio Browser** to search the directory; tick **Favorites** to filter to starred stations.
2. Click **+ Add Station** to add a custom HTTP(S) stream URL (name, URL, genre), click **★** to favorite or unfavorite, **Save** to store a search result locally, and **✕** to remove a station.
3. Click a station's **▶** button to play it. Stations and favorites are saved in `<config_dir>/radio.json`; inspect them with `soundgiraffe --dump-radio`, which prints the JSON to stdout.

## Session state and persistence

1. Settings live in `<config_dir>/settings.txt` (or `$SG_SETTINGS`), library and playlists in `library.json`, radio stations and favorites in `radio.json`, and podcast feed URLs in `podcasts.json`.
2. `<config_dir>/session.json` restores the playback queue and position, active view, track sort key and direction, EQ / playlist / visualizer window visibility, selected tracks and the Web Radio search and favorites filters. Missing or malformed `session.json` falls back to defaults (Tracks view, Title ascending, playlist window visible, EQ and visualizer hidden).
3. On startup, the window is sized from `window_w` × `window_h` in `settings.txt` (at least 800×600). On exit, the app stops the sync server and saves `settings.txt`, `library.json`, `radio.json` and `session.json`; settings, library, radio and session state are also written as they change during the session.

## Podcast subscriptions

1. In the sidebar's EXTRAS section, open **🎙 Podcasts**.
2. Click **+ Add RSS Feed**, enter an `http`/`https` RSS URL and click **Subscribe**. The URL is appended (deduplicated) to `<config_dir>/podcasts.json`.
3. Click **▶ Refresh Feeds** to fetch every subscribed feed (bounded to 4 MiB each). The result is logged to the Output pane as `[Podcast] <feed title>: <N> episodes` or `[Podcast] <url>: <error>` and the view switches to Plugins to show it. There is no automatic refresh schedule.
4. Click **Remove** next to a feed URL to unsubscribe from it.
5. Click **Play episodes** next to a feed to fetch it, turn its episodes into Web Radio stations with genre `Podcast`, append them to `<config_dir>/radio.json` and switch to **Web Radio**, where each episode can be played from its **▶** button.
6. Underlying RSS 2.0 parsing handles `<channel>`, `<item>`, `<enclosure>`, `<title>`, `<pubDate>`, `<description>`, `<itunes:duration>`, CDATA sections and XML entities; episode media URLs come from `<enclosure url=...>`, `<media:content url=...>`, `<link>` or an HTTP(S) `<guid>`, and duration from `<itunes:duration>` / `<duration>`.

Episodes are played as HTTP(S) streams; feeds and episodes are not cached locally, and there is no episode download or listened-state tracking. See [PODCASTS-RADIO.md](PODCASTS-RADIO.md) for the RSS parsing details.
