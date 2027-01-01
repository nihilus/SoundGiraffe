# Last.fm scrobbling and track discovery

SoundGiraffe can report what is playing to Last.fm, submit scrobbles once a
track qualifies, love/unlove tracks, and look up track metadata and similar
tracks from the Last.fm API. The same client backs the GUI settings and the
MCP tools, so credentials are configured once.

## 1. Get a Last.fm API key

1. Create a Last.fm account at <https://www.last.fm/join> if you do not have one.
2. Request an API account at <https://www.last.fm/api/account/create>. You need
   an application name (for example `SoundGiraffe`) and a callback URL; any
   valid URL works for desktop/Mobile session use, such as
   `https://www.last.fm/`.
3. Note the two values Last.fm issues:
   - **API key** (`api_key`) — identifies the application.
   - **Shared secret** (`api_secret`) — used to sign authenticated requests.
   Both are required; the shared secret must never be shared or committed.

## 2. Authorize your account (Mobile session)

Write operations (`track.updateNowPlaying`, `track.scrobble`, `track.love`,
`track.unlove`) require a **session key** (`sk`) for the user's account. Last.fm
calls this a *Mobile session*. To obtain one:

1. Call `auth.getToken` with your `api_key` (unsigned, `format=json`). Last.fm
   returns a short-lived `token`.
2. Open the authorization URL in a browser and approve access:
   `https://www.last.fm/api/auth/?api_key=<API_KEY>&token=<TOKEN>`
3. Exchange the approved token for a session key with `auth.getSession`, signed
   with `api_secret`:
   - `method=auth.getSession`, `api_key=<API_KEY>`, `token=<TOKEN>`,
     `format=json`, `api_sig=<MD5 signature>`.
   - The response contains `session.name` (your Last.fm username) and
     `session.key` (the Mobile session key).

In SoundGiraffe, step 3 is the MCP tool `lastfm_auth_session` with `token`: it
calls `auth.getSession`, saves `session.key` as `session_key` and `session.name`
as `username` into `lastfm.json`, and returns only a redacted status (the
session key is never echoed back). Alternatively, if you already have a Mobile
session key, store it directly with `lastfm_configure` (`session_key` and
`username`).

Read-only lookups (`track.getInfo`, `track.getSimilar`) need only `api_key`;
they do not require authorization.

## 3. Configuration file and permissions

All credentials live in the config directory:

| Platform | Default config directory |
| --- | --- |
| Linux / BSD | `$XDG_CONFIG_HOME/soundgiraffe` (otherwise `~/.config/soundgiraffe`) |
| macOS | `~/Library/Application Support/soundgiraffe` |
| Windows | `%APPDATA%\soundgiraffe` |

`$SG_CONFIG_DIR` overrides the directory. The file is `<config>/lastfm.json`:

```json
{
  "api_key": "...",
  "api_secret": "...",
  "session_key": "...",
  "username": "...",
  "enabled": true
}
```

On Unix the file is created with mode `0600` (owner read/write only) and its
permissions are enforced on every save. Secrets are **never** written to
`settings.txt`, `library.json`, or the MCP logs. Secret-bearing lines are
redacted from settings exports and library backups unless backups are created
with `include_secrets`; a backup without secrets omits `lastfm.json` entirely.
Deleting `lastfm.json` removes all Last.fm credentials and disables the
integration.

## 4. Scrobble rules

Last.fm only accepts a scrobble when both conditions hold:

- The track is at least **30 seconds** long.
- It has been played for at least **half its duration**, or **240 seconds**
  (4 minutes), whichever comes first.

A `timestamp` (Unix epoch seconds, when playback started) is sent with
`track.scrobble`; Last.fm accepts timestamps within the last 2 weeks and up to
3 minutes in the future.

`lastfm_scrobble` distinguishes two cases:

- **No `timestamp` given:** no network request is made. The tool reports
  eligibility from `should_scrobble(position_ms, duration_ms)` using the
  current playback position or the `position_ms` argument, plus
  `duration_ms` from the arguments, the library track, or current playback.
  The result includes `eligible`, `position_ms`, `duration_ms`, and
  `scrobbled: false`.
- **`timestamp` given:** submits `track.scrobble` for the specified track and
  start time, and returns `scrobbled: true`.

## 5. Features

- **Now playing** (`track.updateNowPlaying`): updates the listener's profile
  when a track starts, including artist, track, album and duration.
- **Scrobbling** (`track.scrobble`): adds eligible tracks to the listener's
  scrobble history once the threshold above is reached.
- **Love / unlove** (`track.love`, `track.unlove`): mark a track as a favourite
  on Last.fm; the GUI can also reflect this from the track rating/menu.
- **Track info** (`track.getInfo`): artist/album, play count, user play count,
  tags and metadata for a track.
- **Similar tracks** (`track.getSimilar`): tracks similar to a given artist and
  title, with match scores, suitable for building playlists.

Signed requests use MD5 in Last.fm's prescribed format: sorted `key + value`
pairs plus `api_secret`, sent as `api_sig` in a form-encoded POST over the
bounded rustls HTTPS agent. Responses are size-limited and API error codes are
reported back cleanly.

## 6. GUI usage

Open **Settings → Last.fm** in SoundGiraffe and tick **Enable Last.fm
scrobbling**. The card offers fields for the API key, API secret, session key
and username; the secret and session key fields are masked. Enter the API key
and shared secret, obtain a Mobile session key with the authorization flow
above (for example via `lastfm_auth_session` in MCP, or by completing
`auth.getSession` yourself), then paste the session key and username into the
GUI. Changes are saved immediately to `lastfm.json`.

Once enabled with valid credentials, starting a track sends a now-playing
update, eligible tracks are scrobbled automatically when the threshold is met,
and the **Love track** action marks a track as loved on Last.fm. The Last.fm
username appears in the status bar when configured; secrets are never shown in
the GUI or its log.

## 7. MCP usage

Run `soundgiraffe --mcp` and call the `lastfm_*` tools over JSON-RPC 2.0 (see
[docs/MCP.md](MCP.md) for transport details). Every tool returns JSON text in
`content[0].text`; failures set `isError: true` with an `{"error": "..."}`
payload and never include secret values.

| Tool | Arguments | Purpose |
| --- | --- | --- |
| `lastfm_status` | — | Enabled/configured/authorized flags, username, config path, scrobble rules (no secrets) |
| `lastfm_configure` | `api_key`, `api_secret`, `session_key`, `username`, `enabled` | Store credentials in `lastfm.json` (0600); omitted fields keep existing values |
| `lastfm_auth_session` | `token` (required) | Exchange an approved auth token for a Mobile session, save `session_key`/`username`, return redacted status |
| `lastfm_now_playing` | `artist`, `title`, `album`, `duration`, or `track_id` | Send `track.updateNowPlaying` |
| `lastfm_scrobble` | `artist`, `title`, `album`, `timestamp`, `duration`, `duration_ms`, `position_ms`, or `track_id` | Submit `track.scrobble` with `timestamp`, or return `should_scrobble` eligibility when `timestamp` is omitted |
| `lastfm_love` | `artist`, `title`, or `track_id` | Send `track.love` |
| `lastfm_unlove` | `artist`, `title`, or `track_id` | Send `track.unlove` |
| `lastfm_track_info` | `artist`, `title`, or `track_id` | Read `track.getInfo` |
| `lastfm_similar` | `artist`, `title`, or `track_id`, `limit` | Read `track.getSimilar` and return similar tracks with match scores |

Examples:

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lastfm_configure","arguments":{"api_key":"YOUR_API_KEY","api_secret":"YOUR_SHARED_SECRET","username":"listener","enabled":true}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lastfm_auth_session","arguments":{"token":"APPROVED_TOKEN"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"lastfm_status","arguments":{}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"lastfm_now_playing","arguments":{"track_id":"0123456789abcdef","duration":210}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"lastfm_scrobble","arguments":{"artist":"Blue Trio","title":"Midnight Jazz","duration":210}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"lastfm_scrobble","arguments":{"artist":"Blue Trio","title":"Midnight Jazz","timestamp":1700000000,"duration":210}}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"lastfm_similar","arguments":{"artist":"Blue Trio","title":"Midnight Jazz","limit":10}}}
```

When `track_id` is supplied to a track tool, artist, title, album and duration
are read from the local library; explicit arguments take precedence.

## 8. Privacy and security notes

- `api_key`, `api_secret` and `session_key` are stored only in
  `<config>/lastfm.json` with mode `0600` on Unix. They are never returned by
  `lastfm_status`, `lastfm_configure`, `lastfm_auth_session`, or any error
  payload or log line; error text is scrubbed against the configured secrets
  before it is emitted.
- Credentials are never sent to the Android/Bluetooth sync server, included in
  sync payloads, or stored in settings exports or secret-free backups. A backup
  created with `include_secrets` does contain `lastfm.json` and must be
  protected accordingly.
- Signed Last.fm requests transmit the session key only to
  `https://ws.audioscrobbler.com/2.0/` over HTTPS; the `api_sig` MD5 digest
  hides the shared secret on the wire, but the shared secret must still be
  treated as a password.
- Scrobbling shares the track names, artists and albums you play (and the
  timestamps of scrobbles) with your Last.fm account. Disable the integration
  or remove `lastfm.json` to stop all Last.fm activity.
