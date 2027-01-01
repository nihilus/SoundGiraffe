# MCP server for AI assistants

SoundGiraffe ships a [Model Context Protocol](https://modelcontextprotocol.io)
server over stdio so AI clients can inspect and manage a library, compose
playlists, control playback and the audio mixer, and configure the application.

Start it with:

```sh
soundgiraffe --mcp
```

The transport is JSON-RPC 2.0 with one message per line on stdin/stdout.
Diagnostic logs go to stderr; stdout carries protocol messages only. The
protocol version reported by `initialize` is `2024-11-05`; `initialize` also
advertises `tools` (`listChanged: false`) and `resources` (`subscribe: false`)
capabilities. Methods are `initialize`, `ping`, `tools/list`, `tools/call`,
`resources/list` and `resources/read`; `notifications/*` receive no response.
The server stores settings, library/playlists and radio state in the normal
config directory (`SG_CONFIG_DIR` overrides it), so edits persist and are
visible in the GUI on restart.

## Example session

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"playlist_create_advanced","arguments":{"name":"Late Night","rules":{"min_rating":4,"genre_contains":"jazz","shuffle":true,"limit":25}}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"mixer_preset","arguments":{"preset":"Jazz"}}}
```

Each `tools/call` result is `{ "content": [ { "type": "text", "text": "<JSON>" } ], "isError": false }`.
Tool failures return `isError: true` with `{ "error": "<message>" }` in the
text content; unknown tools, missing required arguments and invalid parameters
return JSON-RPC error `-32602`, while I/O and backend failures use `-32000`.

## Tools

`tools/list` exposes 67 tools in total (including 9 Last.fm tools). Arguments
marked *required* must be present; all other arguments are optional unless noted.

### Library and tracks

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `library_search` | `query`, `limit` (default 100) | Plain text or advanced `field:value`, `>=`, `<=` query; returns `count` and matching tracks |
| `library_stats` | — | Track/playlist/artist/album/genre counts, total duration, top artists |
| `loudness_analyze` | `track_id` or `path` (one required), `target_lufs` (default `-18.0`) | Measure EBU R128 integrated loudness and ReplayGain with bounded decoding; returns `integrated_lufs`, `peak_dbfs`, `track_gain_db`, `track_peak` and `ebu_gain_db` |
| `library_scan` | `folders` (array of strings), `rescan` (boolean) | Scan music folders, adding folders or replacing configured folders when `rescan: true`; returns added/updated/removed/errors counts |
| `library_folders_get` | — | Get configured music folders |
| `library_folders_set` | `folders` (required array) | Replace configured music folders and rescan |
| `library_duplicates` | — | Find duplicate tracks by metadata or file size/duration; returns `groups`, `group_count`, `duplicate_tracks` |
| `library_analyze` | `query`, `limit` (default 100) | Run an advanced query and return matching tracks with `stats`, `count` and `total_tracks` |
| `track_get` | `track_id` (required) | Get full metadata for one track |
| `track_set_rating` | `track_id`, `rating` (required; 0–5) | Set star rating, persisted to `library.json` |
| `track_set_lyrics` | `track_id`, `lyrics` (required) | Set cached lyrics for a track |
| `track_auto_tag` | `track_ids` (array; defaults to all tracks), `write` (default `true`) | Infer title/artist/track number from filenames and optionally write tags; rescans when tags were written |
| `track_organize_preview` | `track_ids` (defaults to all), `pattern` (defaults to `organize_pattern`) | Preview planned source → destination file moves |
| `track_organize_execute` | `track_ids` (defaults to all), `pattern`, `dry_run` (default `true`) | Organize files; pass `"dry_run": false` to actually move them and update track paths/ids |

### Playlists

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `playlist_list` | — | List all playlists with track counts |
| `playlist_create` | `name` (required), `track_ids` (array) | Create a static playlist from ordered track ids; unknown ids are ignored |
| `playlist_create_advanced` | `name` (required), `auto` (boolean), `rules` (object) | Weighted rule-based playlist or live autoplaylist (see below) |
| `playlist_add_tracks` | `id`, `track_ids` (required), `position` (integer) | Append tracks to a static playlist, or insert at `position`; autoplaylists are read-only |
| `playlist_remove_tracks` | `id`, `track_ids` (required) | Remove tracks from a static playlist; autoplaylists are read-only |
| `playlist_delete` | `id` (required; id or name) | Delete a playlist |
| `playlist_export` | `id` (required), `format` (default `m3u`) | Export a playlist as `m3u`, `xspf` or `pls`; returns the text in `text` |
| `playlist_import` | `path` (required) | Import a playlist from `.m3u`, `.m3u8`, `.xspf`, `.pls` or `.sgpl` |
| `playlist_export_sgpl` | `id` (required), `path` (optional file path) | Export a playlist as an `.sgpl` document; returns `text` and optional `path` |

`playlist_export_sgpl` writes **SGPL version 1** (`"format": "sgpl"`,
`"version": 1`, matching `SGPL_VERSION`), with `mixing`, `rules`, `entries`,
`includes` and `tags`. When `path` is supplied the document is also written to
that file (creating parent directories); `playlist_import` accepts the same
version 1 `.sgpl` documents.

#### `playlist_create_advanced` rules

`name` is required; `auto: true` creates a live autoplaylist using the filter
fields, otherwise a static playlist is generated by scoring tracks:

| Field | Effect |
| --- | --- |
| `artist_contains`, `album_contains`, `genre_contains`, `title_contains` | Required substring filters (case-insensitive) |
| `min_rating`, `max_rating` | Rating range 0–5 |
| `year_from`, `year_to` | Release year range |
| `min_play_count` | Minimum play count |
| `max_duration_ms` | Maximum track duration |
| `exclude_genres`, `exclude_artists` | Arrays of substrings to exclude |
| `similar_to_track_id` | Boost tracks sharing genre/artist/year with this seed track |
| `boost_genre`, `boost_artist` | Points added for matching the seed's genre / artist |
| `sort_by` | `score`, `rating`, `year`, `title`, `play_count` |
| `limit`, `shuffle` | Max tracks and optional shuffle (`shuffle` also accepted at the top level) |

Scoring starts from `rating * 10 + min(play_count, 100) * 0.1` plus similarity
boosts. All writes are saved to `library.json` immediately.

### Mixer and analyser

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `mixer_get` | — | Get current mixer/EQ/volume/crossfade state and playback status |
| `mixer_set` | `eq_enabled`, `eq_bands` (10 numbers, -12..12 dB), `preamp_db` (-12..12), `balance` (-1..1), `crossfade_secs` (0..12), `normalize`, `volume` (0..1) | Update mixer settings, apply to audio engine and persist |
| `mixer_preset` | `preset` (required) | Apply an EQ preset: Flat, Rock, Pop, Jazz, Classical, Bass Boost, Vocal, Electronic |
| `mixer_analyser` | — | Get live spectrum `bands`, `waveform`, `peak_level`, `spectrum_bars`, `scope_samples` and playback status |

### Playback and queue

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `playback_control` | `action` (required: `play`, `pause`, `resume`, `stop`, `seek`, `next`, `prev`), `track_id`, `station_id`, `seek_ms` | Control playback; `play` accepts a `track_id`, a `station_id` or resumes if neither is given; returns status, position, duration and now-playing |
| `playback_next` | — | Advance to the next track in the playback queue (honours `repeat` and `shuffle`) |
| `playback_prev` | — | Go to the previous track; restarts the current track if more than 3 seconds in |
| `playback_status` | — | Get playback status, position, duration, now-playing metadata and queue state |
| `queue_set` | `track_ids` (required array), `shuffle`, `repeat` (`off`, `all`, `one`) | Replace the playback queue with ordered track ids and start playing the first |
| `queue_get` | — | Get the playback queue, `queue_pos`, `current`, `count`, `repeat`, `shuffle` and status |

### Radio and podcasts

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `radio_search` | `name`, `tag`, `country`, `limit` (default 30) | Search the Radio Browser directory |
| `radio_add` | `name`, `url` (required; must start with `http`), `genre`, `country` | Add a web radio station |
| `radio_list` | — | List saved radio `stations` and `favorites` |
| `radio_favorite` | `station_id` (required) | Toggle a station favorite |
| `radio_probe` | `url` or `station_id` | Probe a web radio stream for ICY metadata and response headers |
| `radio_remove` | `station_id` (required) | Remove a saved radio station |
| `podcast_list` | — | List subscribed podcast RSS feeds |
| `podcast_add` | `url` (required; must start with `http`) | Subscribe to a podcast RSS feed |
| `podcast_fetch` | `url` (required) | Fetch and parse a podcast RSS feed into `episodes` |
| `podcast_remove` | `url` (required) | Remove a subscribed podcast feed |

### Lyrics and cover art

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `lyrics_get` | `track_id` (required), `fetch` (boolean) | Cached lyrics with `parse_lrc` synced lines (`synced`) and plain text (`plain`); set `fetch: true` to query webservices when no cached lyrics exist |
| `cover_get` | `track_id` (required), `fetch` (boolean) | Cached `cover_path`; set `fetch: true` to query webservices when no cover is cached |

### Skins

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `skin_list` | — | List installed skins and the current selection |
| `skin_set` | `name` (required) | Select a skin by name |
| `skin_load` | `path` (required) | Install and apply a skin from a file or directory, returning its name, source, bitmap count and palette |
| `skin_palette_get` | `name`, `path` | Get the palette of a loaded, named or current skin (defaults to current) |

### Plugins

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `plugin_list` | — | List built-in, declarative and native plugins |
| `plugin_run` | `name` (required) | Run a named plugin over the library and return its output lines |
| `plugin_load_native` | `path` (required) | Load a native plugin shared library |
| `plugin_load_manifests` | `dir` (required) | Load `.sgplugin` manifests from a directory |

### Settings, session and sync

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `settings_get` | — | Get all application settings |
| `settings_set` | `theme` (`system`, `dark`, `light`), `skin`, `fetch_art_and_lyrics`, `show_lyrics`, `organize_pattern`, `sync_enabled`, `sync_port` (alias `port`, 1..65535), `sync_bind` (alias `bind`), `sync_token` (alias `token`), `shuffle`, `repeat` (`off`, `all`, `one`) | Update and persist application settings; returns all settings |
| `session_get` | — | Get persisted session state from `session.json` plus `exists` |
| `session_clear` | — | Remove `session.json` and return the default session state |
| `sync_status` | — | Android sync server configuration: `enabled`, `bind`, `port`, `has_token`, `api_version` |

`settings_set`'s handler also accepts `shuffle` and `repeat` (`off`, `all`,
`one`), and `queue_set`'s handler accepts `repeat`, although those properties are
not present in their advertised `tools/list` input schemas.

### Last.fm

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `lastfm_status` | — | Last.fm configuration status (`enabled`, `configured`, `authorized`, `has_api_key`, `has_api_secret`, `has_session_key`, `username`, `config_path`, `scrobble_rules`) without exposing secrets |
| `lastfm_configure` | `api_key`, `api_secret`, `session_key`, `username`, `enabled` | Store credentials in `<config_dir>/lastfm.json` with owner-only permissions (0600 on Unix); omitted fields keep existing values; returns status without secrets |
| `lastfm_auth_session` | `token` (required) | Exchange an approved Last.fm auth token for a Mobile session using the configured API key and secret, store the session key and username, and return status |
| `lastfm_now_playing` | `artist`, `title`, `album`, `duration` (seconds), `track_id` | Update Last.fm now playing; `track_id` fills missing artist/title/album/duration from the library; requires enabled Last.fm with API key, secret and session key |
| `lastfm_scrobble` | `artist`, `title`, `album`, `timestamp` (Unix seconds), `duration`, `duration_ms`, `position_ms`, `position` (seconds), `track_id` | With a positive `timestamp`, scrobble the track (requires enabled Last.fm credentials). With `timestamp` omitted, return `should_scrobble` eligibility (`eligible`, `reason`, `position_ms`, `duration_ms`) using supplied or current playback timing; scrobble rules are at least 30 s duration and half duration or 240 s played |
| `lastfm_love` | `artist`, `title`, `track_id` | Love a track on Last.fm; requires enabled Last.fm credentials |
| `lastfm_unlove` | `artist`, `title`, `track_id` | Remove a track from Last.fm loved tracks; requires enabled Last.fm credentials |
| `lastfm_track_info` | `artist`, `title`, `track_id` | Look up track metadata from Last.fm; requires an API key |
| `lastfm_similar` | `artist`, `title`, `track_id`, `limit` (default 50, clamped 1..100) | Find similar tracks on Last.fm; returns `artist`, `track`, `count`, `tracks` and `similartracks`; requires an API key |

`lastfm_*` track calls require either `artist` and `title` or a resolvable
`track_id`; missing credentials or missing track metadata return `-32602`, while
Last.fm transport/API failures return `-32000` with configured keys, secret and
session key redacted from error text and responses. See
[LASTFM.md](LASTFM.md) for the client configuration flow.

## Resources

`resources/list` returns two arrays:

**`resources`** (each `application/json`):

| URI | Name |
| --- | --- |
| `soundgiraffe://library` | Library tracks |
| `soundgiraffe://playlists` | Playlists |
| `soundgiraffe://radio` | Web radio |
| `soundgiraffe://mixer` | Mixer state |
| `soundgiraffe://now-playing` | Now playing |
| `soundgiraffe://skins` | Skins |

**`resourceTemplates`** (each `application/json`):

| `uriTemplate` | Name |
| --- | --- |
| `soundgiraffe://settings` | Settings |
| `soundgiraffe://plugins` | Plugins |
| `soundgiraffe://session` | Session state |

`resources/read` with a `uri` returns
`{ "contents": [ { "uri": "<uri>", "mimeType": "application/json", "text": "<JSON>" } ] }`;
an unknown URI returns JSON-RPC error `-32602`. For example:

```json
{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"soundgiraffe://now-playing"}}
```

## Implementation

`src/mcp.rs` (public `McpServer::handle` for in-process tests), wired to
`--mcp` in `src/main.rs`. Integration tests live in `tests/mcp.rs` and
`tests/mcp_full.rs`.
