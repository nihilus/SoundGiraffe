# SGPL — native SoundGiraffe playlist format

`.sgpl` (**S**ound**G**iraffe **P**lay**l**ist) is a UTF-8 JSON document for playlists
that need more than a list of file paths. It keeps deterministic mixing directives,
a nested AND/OR/NOT rule tree with weighted boosts and similarity seeding,
deduplication and ordering controls, playlist includes and tags, and per-entry
segment, gain, EQ, crossfade, lyrics, cover, annotation and arbitrary `custom`
key/value overrides.

The reference implementation is `src/sgpl.rs` (`SgplPlaylist`, `MixingDirectives`,
`RuleSet`, `Rule`, `RuleBoost`, `SortBy`, `SgplEntry`, `evaluate`).

## File location and lifecycle

Playlists live under `<config>/playlists/*.sgpl`:

- `$SG_CONFIG_DIR/playlists` if `SG_CONFIG_DIR` is set and non-empty
- Linux/BSD: `$XDG_CONFIG_HOME/soundgiraffe/playlists`, otherwise
  `~/.soundgiraffe/playlists`
- Windows: `%APPDATA%\soundgiraffe\playlists` (fallback
  `%USERPROFILE%\AppData\Roaming\soundgiraffe\playlists`)
- macOS: `~/Library/Application Support/soundgiraffe/playlists`

`SgplPlaylist::save` creates parent directories as needed and writes atomically
through `<name>.sgpl.tmp` followed by a rename. `load` reads UTF-8 text and
validates `format` and `version` via `from_json` / `validate`; `to_json` emits
pretty-printed JSON. `touch()` refreshes `modified_ms`.

`library.json` remains the store for the library's own static and autoplaylists;
`SgplPlaylist::from_library_playlist` converts either kind into an `.sgpl`
document, preserving the library playlist's `id` and translating a legacy
`AutoPlaylist` into a `RuleSet` with `RuleSet::from_auto_playlist`.

## Versioning

| Constant | Value | Meaning |
| --- | --- | --- |
| `SGPL_FORMAT` | `"sgpl"` | Required `format`; `"SoundGiraffe Playlist"` is also accepted on read (case-insensitive) |
| `SGPL_VERSION` | `1` | Version written by this implementation |
| `MIN_SUPPORTED_VERSION` | `1` | Lowest version read |
| `MAX_SUPPORTED_VERSION` | `1` | Highest version read |

Version 1 carries all fields documented below — `mixing`, `rules`, `includes`,
`tags` and per-entry overrides — with `#[serde(default)]` on optional fields.
This implementation writes and reads only version 1; other versions are rejected
rather than silently misread, with `unsupported .sgpl version N; supported versions are 1..=1`.

## Top-level schema (`SgplPlaylist`)

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `format` | `string` | required | `"sgpl"` |
| `version` | `u32` | required | `1` |
| `id` | `string` | `""` | Stable playlist id; `new()` generates `sgpl-<hash>` from name and creation time; `from_library_playlist()` keeps `playlist.id` |
| `name` | `string` | `""` | Display name |
| `description` | `string` | `""` | Free-form description |
| `created_ms` | `u64` | `0` | Creation time, Unix epoch milliseconds |
| `modified_ms` | `u64` | `0` | Last modification time, Unix epoch milliseconds |
| `mixing` | `MixingDirectives` | defaults | Playlist-wide playback/mixing directives |
| `rules` | `RuleSet \| null` | `null` | Dynamic selection; absent or `null` means the static `entries` order is used |
| `entries` | `SgplEntry[]` | `[]` | Ordered entries and their per-track overrides |
| `includes` | `string[]` | `[]` | Other `.sgpl` documents composed at load time |
| `tags` | `string[]` | `[]` | Playlist-level labels |

### Example

```json
{
  "format": "sgpl",
  "version": 1,
  "id": "sgpl-9f2c1a40b7e38d15",
  "name": "Late Night Drive",
  "description": "Downtempo tracks with hand-tuned transitions",
  "created_ms": 1767300000000,
  "modified_ms": 1767301234000,
  "mixing": {
    "crossfade_secs": 4.0,
    "normalization": true,
    "eq_preset": "Jazz",
    "eq_bands": null,
    "master_gain_db": -1.5,
    "playback_rate": 1.0,
    "shuffle_seed": 42,
    "repeat_mode": "all",
    "gapless": true
  },
  "rules": {
    "rule": {
      "kind": "and",
      "rules": [
        { "kind": "condition", "field": "rating", "op": ">=", "value": "4" },
        { "kind": "not", "rule": { "kind": "condition", "field": "genre", "op": "contains", "value": "polka" } }
      ]
    },
    "boosts": [
      { "field": "genre", "op": "contains", "value": "ambient", "weight": 12.0 }
    ],
    "similar_to_track_id": "pl:abcd1234",
    "similarity_weight": 1.5,
    "dedupe_by_artist": true,
    "dedupe_by_album": false,
    "shuffle": false,
    "shuffle_seed": null,
    "limit": 30,
    "sort_by": "score",
    "sort_ascending": false
  },
  "entries": [
    {
      "track_id": "pl:abcd1234",
      "path": "/music/Night Drive.flac",
      "title": "Night Drive",
      "artist": "Example Artist",
      "album": "After Hours",
      "genre": "Ambient",
      "duration_ms": 254000,
      "rating": 5,
      "play_count": 17,
      "start_ms": 0,
      "end_ms": 240000,
      "gain_db": -2.0,
      "eq_preset": "Jazz",
      "crossfade_override_secs": 6.0,
      "lyrics_override": null,
      "cover_override": "/cache/covers/night-drive.jpg",
      "notes": "Let the intro breathe",
      "mood": "calm",
      "tags": ["opener", "late-night"],
      "custom": { "cue": "1A", "energy": "low" }
    }
  ],
  "includes": ["warmup.sgpl", "cooldown.sgpl"],
  "tags": ["driving", "downtempo"]
}
```

## Mixing directives (`MixingDirectives`, `RepeatMode`)

These are declarative playback defaults stored in the playlist; parsing and rule
evaluation stay pure and local, while the player applies them when the playlist
is played.

| Field | Type | Default | Semantics |
| --- | --- | --- | --- |
| `crossfade_secs` | `f32` | `0.0` | Seconds of overlap between adjacent tracks. An entry's `crossfade_override_secs` overrides it for that transition |
| `normalization` | `bool` | `false` | Enable loudness normalization |
| `eq_preset` | `string \| null` | `null` | Named 10-band EQ preset (e.g. Flat, Rock, Pop, Jazz, Classical, Bass Boost, Vocal, Electronic) |
| `eq_bands` | `f32[10] \| null` | `null` | Explicit 10-band gains in dB (-12..12), as an alternative to a named preset |
| `master_gain_db` | `f32` | `0.0` | Playlist-wide gain trim in dB; additive with per-entry `gain_db` |
| `playback_rate` | `f32` | `1.0` | Playback speed multiplier (`1.0` = normal) |
| `shuffle_seed` | `u64 \| null` | `null` | Seed for reproducible playback shuffle order; independent of `RuleSet.shuffle_seed` |
| `repeat_mode` | `"off" \| "all" \| "one"` | `"off"` | Repeat none, the whole playlist, or the current track (`RepeatMode` in `snake_case`) |
| `gapless` | `bool` | `true` | Join adjacent tracks without silence when crossfade is inactive |

## Rule AST (`Rule`, `RuleBoost`, `RuleSet`, `SortBy`)

### `Rule`

Rules are internally tag-serialized on `kind` (`rename_all = "snake_case"`):

| `kind` | Fields | Semantics |
| --- | --- | --- |
| `and` | `rules: Rule[]` | All children match; an empty list matches everything |
| `or` | `rules: Rule[]` | Any child matches; an empty list matches nothing |
| `not` | `rule: Rule` | Negates the child |
| `condition` | `field: string`, `op: string`, `value: string` | Leaf comparison against track metadata |

`field` and `op` are trimmed and case-insensitive; `value` is a string and is
parsed as `f64` for numeric fields. An unknown field makes the condition false.

| Field group | Names |
| --- | --- |
| Text | `title`, `artist`, `album_artist`, `album`, `genre`, `path`, `comment`, `id` or `track_id` |
| Numeric | `year`, `rating`, `plays` or `play_count`, `duration_ms`, `duration` or `duration_secs` (seconds) |

Operators:

- Text: `=`, `==`, `eq`, `!=`, `ne`, `contains`, `:`, `not_contains`,
  `starts_with`, `ends_with`, `in`, `not_in`, `>`, `>=`, `<`, `<=`. Text
  comparisons are on lowercased strings; `in` / `not_in` split `value` on `,`
  and trim each item.
- Numeric: `=`, `==`, `eq`, `!=`, `ne`, `>`, `>=`, `<`, `<=`, `in`, `not_in`
  (comma-separated numbers; unparseable items are ignored). A non-numeric
  `value` makes the condition false.

### `RuleBoost`

`{ "field": "...", "op": "...", "value": "...", "weight": 12.0 }` adds `weight`
(`f32`) to a candidate's score when the condition matches. Field and operator
semantics are identical to `Rule::Condition`.

### `RuleSet`

| Field | Type | Default | Semantics |
| --- | --- | --- | --- |
| `rule` | `Rule \| null` | `null` | Filter tree; `null` matches all tracks |
| `boosts` | `RuleBoost[]` | `[]` | Additive weighted score terms |
| `similar_to_track_id` | `string \| null` | `null` | Seed track ID; the seed itself is excluded from results |
| `similarity_weight` | `f32` | `1.0` | Multiplier on similarity to the seed; `0` disables similarity |
| `dedupe_by_artist` | `bool` | `false` | Keep only the highest-ranked track per lowercased artist |
| `dedupe_by_album` | `bool` | `false` | Keep only the highest-ranked track per `(artist, album)` |
| `shuffle` | `bool` | `false` | Deterministic shuffle after sorting and deduplication |
| `shuffle_seed` | `u64 \| null` | `null` | Seed for the shuffle; `0` when absent |
| `limit` | `usize \| null` | `null` | Maximum number of track IDs returned |
| `sort_by` | `SortBy \| null` | `null` | Sort key; `null` means score descending |
| `sort_ascending` | `bool` | `false` | `false` sorts descending for every key, including `score` and `title` |

`SortBy` values: `score`, `title`, `artist`, `album`, `genre`, `year`, `rating`,
`play_count`, `duration`, `path`.

`RuleSet::from_auto_playlist` translates legacy `AutoPlaylist` fields into one
`and` tree: non-empty `artist_contains`, `album_contains`, `genre_contains` and
`title_contains` become `contains` conditions; `min_rating` becomes
`rating >= N`; `year_from` and `year_to` become `year >= N` and `year <= N`.

## Weighted scoring, similarity, dedupe and shuffle

`SgplPlaylist::evaluate(tracks, library)` (and `evaluate(rule_set, tracks, library)`)
runs this pipeline in order:

1. **Seed resolution.** If `similar_to_track_id` is set, find that track in
   `tracks`, falling back to `library.track_by_id`.
2. **Filter.** Keep tracks matching `rule` (no filter when `rule` is `null`),
   excluding the seed track itself.
3. **Score.** Start from `0.0`, add every matching `boost.weight`, then add
   `similarity_weight * track_similarity(track, seed)` when a seed exists.
   `track_similarity` produces a value in `0.0..=1.0`:
   - same `genre`, case-insensitive: `+0.4`
   - same `artist`, case-insensitive: `+0.25`
   - same `album`, case-insensitive: `+0.15`
   - rating closeness: `+0.1 * (1 - |seed.rating - track.rating| / 5)`
   - year closeness, when both years are `> 0`:
     `+0.1 * (1 - min(|seed.year - track.year| / 20, 1))`
4. **Sort.** With `sort_by: null`, sort by score descending, breaking ties by
   original input order. With `sort_by` set, sort by that key in descending
   order unless `sort_ascending: true`, then by score descending, then by
   original input order.
5. **Deduplicate.** `dedupe_by_artist` keeps the first ranked track for each
   trimmed, lowercased artist. `dedupe_by_album` keeps the first ranked track
   for each `(artist, album)` pair, similarly normalized.
6. **Shuffle.** If `shuffle` is true, run a deterministic Fisher–Yates shuffle
   seeded with `shuffle_seed.unwrap_or(0)`: at each step
   `state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)`
   and `j = (state >> 33) % (i + 1)`. The same seed and input produce the same
   order on every platform.
7. **Limit.** Take the first `limit` IDs (unbounded when `limit` is `null`).

When `rules` is `null`, `evaluate()` returns `track_ids()` in the static
`entries` order without applying any of the above. `evaluate()` does not
resolve `includes`; that is the caller's job.

> Note: this `RuleSet` score starts at `0.0` and is driven by `boosts` and
> similarity. The separate MCP `playlist_create_advanced` weighted generator in
> `src/mcp.rs` starts from `rating * 10 + min(play_count, 100) * 0.1` plus
> similarity boosts; the two scoring recipes are not interchangeable.

## Entries (`SgplEntry`)

All fields are optional in JSON (`#[serde(default)]`); omitted strings default
to `""`, numbers to `0`, vectors to `[]` and maps to `{}`.

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `track_id` | `string` | `""` | Library-compatible track id (`SgplEntry::new` uses `library::track_id(path)`) |
| `path` | `string` | `""` | Audio file path or URL |
| `title` | `string` | `""` | Track title (`title_or_stem()` falls back to the path's file stem) |
| `artist` | `string` | `""` | Artist |
| `album` | `string` | `""` | Album |
| `genre` | `string` | `""` | Genre |
| `duration_ms` | `u64` | `0` | Duration in milliseconds |
| `rating` | `u8` | `0` | Rating, 0–5 |
| `play_count` | `u32` | `0` | Play count |
| `start_ms` | `u64 \| null` | `null` | Play this entry starting at this offset in milliseconds |
| `end_ms` | `u64 \| null` | `null` | Stop this entry at this offset in milliseconds |
| `gain_db` | `f32 \| null` | `null` | Per-track gain trim in dB |
| `eq_preset` | `string \| null` | `null` | Per-track EQ preset override |
| `crossfade_override_secs` | `f32 \| null` | `null` | Override for `mixing.crossfade_secs` on this entry's transition |
| `lyrics_override` | `string \| null` | `null` | Lyrics text for this entry, overriding cached/library lyrics |
| `cover_override` | `string \| null` | `null` | Cover image path for this entry, overriding cached/library art |
| `notes` | `string \| null` | `null` | Free-form user notes |
| `mood` | `string \| null` | `null` | Mood label |
| `tags` | `string[]` | `[]` | Per-entry tags |
| `custom` | `map<string, string>` | `{}` | Arbitrary string key/value overrides, serialized in sorted key order (`BTreeMap`) |

`SgplEntry::from_track(track)` populates the identity and library metadata
fields and leaves all overrides at their defaults. An entry with an empty
`path` is skipped by all three `export_*` methods.

## Nested includes and tags

`includes` lists other `.sgpl` documents to compose into the playlist at load
time. They can be sibling filenames relative to `<config>/playlists/` or
explicit paths; an including document can reference another that itself has
`includes`. Resolving them is deliberately the caller's responsibility so that
`SgplPlaylist::from_json`, `load` and `evaluate` stay pure and local — the
composer decides merge order, conflict resolution between `mixing`/`rules`, and
cycle detection (a cycle must be rejected or broken rather than recursed
forever).

Typical uses are a shared set of mixing directives or rules referenced by
several playlists, and splitting a very large playlist into themed segment
files. `tags` on the playlist and on each entry provide labels for browsing and
filtering without encoding them in the filename.

## Comparison with other playlist formats

| Capability | `.sgpl` | M3U / M3U8 | XSPF 1.0 | PLS | Typical smart playlists |
| --- | --- | --- | --- | --- | --- |
| Syntax | UTF-8 JSON | Line-oriented text / `#EXTINF` | XML | INI-style key/value | Proprietary JSON/XML or embedded database |
| Explicit format and version | `format` + `version` (1, writes 1) | `#EXTM3U` header only (no version) | `version="1"` + namespace | `Version=2` (not mandatory) | Varies, often unversioned |
| Id, description, timestamps, tags | `id`, `description`, `created_ms`, `modified_ms`, `tags` | No (only `#PLAYLIST:` name) | `<title>` and optional extension data | No | Often name only |
| Rule tree | Nested `and` / `or` / `not` / `condition` | None | None | None | Usually a flat list of field filters |
| Weighted scoring and similarity | `boosts`, `similar_to_track_id`, `similarity_weight`; deterministic `evaluate()` | None | None | None | Usually fixed sort keys, sometimes a seed track |
| Dedupe and deterministic shuffle | `dedupe_by_artist`, `dedupe_by_album`, `shuffle` + `shuffle_seed` | None | None | None | Often random shuffle with no seed |
| Mixing directives | `crossfade_secs`, `normalization`, `eq_preset`/`eq_bands`, `master_gain_db`, `playback_rate`, `repeat_mode`, `gapless` | None | None | None | Rarely |
| Per-entry overrides | `start_ms`/`end_ms`, `gain_db`, `eq_preset`, `crossfade_override_secs`, `lyrics_override`, `cover_override`, `notes`, `mood`, `tags`, `custom` | `#EXTINF` duration/title only | `location`, `title`, `creator`, `album`, `duration`; extension data not standardized | `FileN`, `TitleN`, `LengthN` | Usually none |
| Nested includes | `includes` | No (external URLs only) | No | No | Rarely |
| Lossless round-trip | Yes (pretty JSON, atomically saved) | Lossy | Lossy | Lossy | Varies |

## Lossy import and export

The legacy formats carry only a subset of `.sgpl`; importing and then exporting
one of them is lossy. Keep the `.sgpl` document as the source of truth.

### Import

| Method | What is read | Notes |
| --- | --- | --- |
| `import_m3u(text, base)` | `#PLAYLIST:` name, `#EXTINF:` duration (seconds) and `artist - title`, non-comment paths | Relative paths resolve against `base`'s directory; `file://` URIs are percent-decoded; other URI schemes stay as-is. Name falls back to the directory's file stem |
| `import_xspf(text, base)` | `<title>` before `<tracklist>`, each `<track>`'s `<location>`, `<title>`, `<creator>`, `<album>`, `<duration>` (ms) | Relative `<location>` values resolve against `base`'s directory; XML entities and numeric character references are decoded; `<extension>` data is ignored |
| `import_pls(text, base)` | `FileN`, `TitleN`, `LengthN` (seconds), ordered by numeric `N` | `TitleN` is split on `" - "` into artist and title; relative `FileN` values resolve against `base`'s directory |

All three produce a v1 `SgplPlaylist` with default `mixing`, `rules: null`,
`includes: []`, `tags: []` and no per-entry overrides. Genre, rating,
`play_count`, `album_artist`, `year` and `comment` are not recovered from
these formats.

### Export

| Method | What is written |
| --- | --- |
| `export_m3u()` | `#EXTM3U`, `#PLAYLIST:<name>`, then `#EXTINF:<secs>,<artist> - <title>` (`Unknown` when artist is empty) and the path for each entry with a non-empty path |
| `export_xspf()` | XSPF 1.0 XML with `<title>`, and per track `<location>`, `<title>`, `<creator>`, `<album>`, `<duration>` (ms), XML-escaped |
| `export_pls()` | `[playlist]`, `NumberOfEntries`, `FileN` / `TitleN` / `LengthN` (seconds), `Version=2` |

Newlines and carriage returns in names, titles and paths become spaces for
M3U and PLS. Always discarded on export: `mixing`, `rules`, `includes`, `tags`,
`description`, `id`, `created_ms`, `modified_ms`, and every per-entry field
beyond `path`, `title`, `artist`, `album` (XSPF only) and `duration_ms`.

## CLI and MCP usage

`src/sgpl.rs` provides the format, parser, evaluator and converters; the CLI
(`src/main.rs`) and MCP server (`src/mcp.rs`) expose them through the same
playlist commands as the legacy formats (see [CLI.md](CLI.md) and [MCP.md](MCP.md)
for the current flag and tool set):

- **CLI**: `--import-playlist FILE` loads `.sgpl` alongside `.m3u`, `.m3u8`,
  `.xspf` and `.pls` via `SgplPlaylist::load` / `from_json`; a `.sgpl` file
  passed as a positional argument opens in the GUI. Exporting a saved playlist
  as `.sgpl` writes `<config>/playlists/<name>.sgpl` (or prints JSON to stdout
  when `--out` is omitted, matching `--export-m3u` / `--export-xspf` /
  `--export-pls`). Invalid JSON or an unsupported version is a runtime error
  (exit `3`); a missing or invalid required argument is exit `2`.
- **MCP** (`soundgiraffe --mcp`, JSON-RPC 2.0 over stdio):
  `playlist_create_advanced` builds a `RuleSet` (`rule`, `boosts`,
  `similar_to_track_id`, `similarity_weight`, `dedupe_by_artist`,
  `dedupe_by_album`, `shuffle`, `shuffle_seed`, `limit`, `sort_by`) and `mixing`
  directives, evaluates them with `evaluate()` and persists an `.sgpl` document
  under `<config>/playlists/`; `playlist_export` supports `format: "sgpl"` in
  addition to `m3u`, `xspf` and `pls`; `playlist_list` and `playlist_delete`
  operate on the same playlist files.

Example MCP call creating a v1 document with rules and mixing directives:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"playlist_create_advanced","arguments":{"name":"Late Night","rules":{"min_rating":4,"genre_contains":"jazz","shuffle":true,"limit":25},"mixing":{"crossfade_secs":4.0,"normalization":true}}}}
```

Programmatic use in Rust:

```rust
use soundgiraffe::sgpl::SgplPlaylist;

let mut pl = SgplPlaylist::new("Late Night");
pl.mixing.crossfade_secs = 4.0;
pl.tags.push("downtempo".into());
pl.save(config_dir.join("playlists").join("late-night.sgpl"))?;

let loaded = SgplPlaylist::load("late-night.sgpl")?;
let ids = loaded.evaluate(&library.tracks, &library);
```
