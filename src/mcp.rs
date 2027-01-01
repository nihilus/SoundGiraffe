//! Model Context Protocol (MCP) server over stdio for AI assistants.
//!
//! One JSON-RPC 2.0 message per line on stdin/stdout; all diagnostics go to
//! stderr. Exposes advanced playlist generation (weighted rules, similarity,
//! scoring, shuffling, limits), audio mixing (10-band EQ, presets, preamp,
//! balance, crossfade, normalization, volume), playback/queue, library search,
//! ratings, radio, podcasts, lyrics/cover lookup, Last.fm scrobbling, skins
//! and plugins.
//!
//! Start with `soundgiraffe --mcp`. See docs/MCP.md and docs/LASTFM.md.

use crate::advanced as adv;
use crate::audio::{AudioEngine, MediaSource, PlaybackStatus};
use crate::dsp::{MixerConfig, SCOPE_SAMPLES, SPECTRUM_BARS};
use crate::lastfm::LastFmConfig;
use crate::library::{AutoPlaylist, Library, Track, format_duration, read_track, track_id};
use crate::plugins::PluginHost;
use crate::radio::RadioLibrary;
use crate::settings::Settings;
use crate::sync::NowPlaying;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "soundgiraffe";

pub struct McpServer {
    library: Arc<Mutex<Library>>,
    radio: Arc<Mutex<RadioLibrary>>,
    settings: Arc<Mutex<Settings>>,
    now_playing: Arc<Mutex<NowPlaying>>,
    audio: AudioEngine,
    plugins: PluginHost,
    queue: Vec<String>,
    queue_pos: usize,
    repeat: String,
    shuffle: bool,
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new()
    }
}

impl McpServer {
    pub fn new() -> Self {
        let settings = Settings::load(&crate::settings::path_from_env());
        let mut audio = AudioEngine::new();
        audio.set_volume(settings.volume);
        audio.set_mixer(MixerConfig::from_settings(&settings));
        let mut plugins = PluginHost::new();
        for msg in crate::plugins::load_defaults(&mut plugins, &settings.plugin_dirs) {
            eprintln!("{msg}");
        }
        Self {
            library: Arc::new(Mutex::new(Library::load(&Library::path()))),
            radio: Arc::new(Mutex::new(RadioLibrary::load(&RadioLibrary::path()))),
            settings: Arc::new(Mutex::new(settings)),
            now_playing: Arc::new(Mutex::new(NowPlaying::default())),
            audio,
            plugins,
            queue: Vec::new(),
            queue_pos: 0,
            repeat: "all".to_string(),
            shuffle: false,
        }
    }

    pub fn serve_stdio(&mut self) {
        eprintln!("[mcp] SoundGiraffe MCP server on stdio (one JSON-RPC message per line)");
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let response = match serde_json::from_str::<Value>(line) {
                Ok(request) => self.handle(&request),
                Err(e) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                })),
            };
            if let Some(response) = response {
                let stdout = io::stdout();
                let mut out = stdout.lock();
                let _ = writeln!(out, "{}", response);
                let _ = out.flush();
            }
        }
        eprintln!("[mcp] stdin closed, exiting");
    }

    /// Handle one JSON-RPC request. Public so tests can drive the server in-process.
    pub fn handle(&mut self, request: &Value) -> Option<Value> {
        let id = request.get("id").cloned();
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
        if method.starts_with("notifications/") {
            return None;
        }
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false }, "resources": { "subscribe": false } },
                "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") }
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(self.tools_list()),
            "tools/call" => self.tools_call(&params),
            "resources/list" => Ok(self.resources_list()),
            "resources/read" => self.resources_read(&params),
            _ => Err(McpError(-32601, format!("method not found: {method}"))),
        };
        let mut response = json!({ "jsonrpc": "2.0" });
        if let Some(id) = id {
            response["id"] = id;
        }
        match result {
            Ok(value) => {
                response["result"] = value;
            }
            Err(err) => {
                response["error"] = json!({ "code": err.0, "message": err.1 });
            }
        }
        Some(response)
    }

    fn tools_list(&self) -> Value {
        let tool = |name: &str, description: &str, props: Value, required: Vec<&str>| {
            json!({
                "name": name,
                "description": description,
                "inputSchema": {
                    "type": "object",
                    "properties": props,
                    "required": required
                }
            })
        };
        json!({ "tools": vec![
            tool("library_search", "Search tracks with advanced field:value, >=, <= syntax or plain text",
                json!({ "query": { "type": "string" }, "limit": { "type": "integer" } }), vec![]),
            tool("library_stats", "Return library counts, total duration and top artists", json!({}), vec![]),
            tool("loudness_analyze", "Measure EBU R128 integrated loudness and ReplayGain for a library track or file path",
                json!({ "track_id": { "type": "string" }, "path": { "type": "string" }, "target_lufs": { "type": "number" } }), vec![]),
            tool("playlist_create_advanced", "Create an advanced playlist with weighted rules, similarity, shuffle, limit, or an autoplaylist",
                json!({
                    "name": { "type": "string" },
                    "auto": { "type": "boolean" },
                    "rules": { "type": "object", "description": "artist_contains, album_contains, genre_contains, title_contains, min_rating, max_rating, year_from, year_to, min_play_count, max_duration_ms, similar_to_track_id, boost_genre, boost_artist, exclude_genres, exclude_artists, limit, shuffle, sort_by" }
                }), vec!["name"]),
            tool("playlist_list", "List all playlists with track counts", json!({}), vec![]),
            tool("playlist_delete", "Delete a playlist by id or name", json!({ "id": { "type": "string" } }), vec!["id"]),
            tool("playlist_export", "Export a playlist as m3u, xspf or pls",
                json!({ "id": { "type": "string" }, "format": { "type": "string" } }), vec!["id"]),
            tool("track_set_rating", "Set a 0-5 star rating on a track",
                json!({ "track_id": { "type": "string" }, "rating": { "type": "integer" } }), vec!["track_id", "rating"]),
            tool("mixer_get", "Get current mixer/EQ/volume/crossfade state", json!({}), vec![]),
            tool("mixer_set", "Set EQ bands, preamp, balance, crossfade, normalization or volume",
                json!({ "eq_enabled": { "type": "boolean" }, "eq_bands": { "type": "array", "items": { "type": "number" } }, "preamp_db": { "type": "number" }, "balance": { "type": "number" }, "crossfade_secs": { "type": "integer" }, "normalize": { "type": "boolean" }, "volume": { "type": "number" } }), vec![]),
            tool("mixer_preset", "Apply an EQ preset (Flat, Rock, Pop, Jazz, Classical, Bass Boost, Vocal, Electronic)",
                json!({ "preset": { "type": "string" } }), vec!["preset"]),
            tool("playback_control", "Play/pause/stop/next/prev/seek a track or radio station",
                json!({ "action": { "type": "string" }, "track_id": { "type": "string" }, "station_id": { "type": "string" }, "seek_ms": { "type": "integer" } }), vec!["action"]),
            tool("queue_set", "Replace playback queue with ordered track ids",
                json!({ "track_ids": { "type": "array", "items": { "type": "string" } }, "shuffle": { "type": "boolean" } }), vec!["track_ids"]),
            tool("radio_search", "Search the Radio Browser directory",
                json!({ "name": { "type": "string" }, "tag": { "type": "string" }, "country": { "type": "string" }, "limit": { "type": "integer" } }), vec![]),
            tool("radio_add", "Add a web radio station",
                json!({ "name": { "type": "string" }, "url": { "type": "string" }, "genre": { "type": "string" }, "country": { "type": "string" } }), vec!["name", "url"]),
            tool("radio_list", "List radio stations and favorites", json!({}), vec![]),
            tool("radio_favorite", "Toggle a station favorite", json!({ "station_id": { "type": "string" } }), vec!["station_id"]),
            tool("podcast_list", "List subscribed podcast RSS feeds", json!({}), vec![]),
            tool("podcast_add", "Subscribe to a podcast RSS feed",
                json!({ "url": { "type": "string" } }), vec!["url"]),
            tool("lyrics_get", "Read cached lyrics or fetch from webservices for a track",
                json!({ "track_id": { "type": "string" }, "fetch": { "type": "boolean" } }), vec!["track_id"]),
            tool("cover_get", "Read cached cover path or fetch cover art for a track",
                json!({ "track_id": { "type": "string" }, "fetch": { "type": "boolean" } }), vec!["track_id"]),
            tool("skin_list", "List installed skins and current skin", json!({}), vec![]),
            tool("skin_set", "Select a skin by name", json!({ "name": { "type": "string" } }), vec!["name"]),
            tool("plugin_list", "List loaded plugins", json!({}), vec![]),
            tool("plugin_run", "Run a named plugin over the library",
                json!({ "name": { "type": "string" } }), vec!["name"]),
            tool("sync_status", "Return Android sync server configuration", json!({}), vec![]),
            tool("library_scan", "Scan music folders, adding folders or rescanning the library",
                json!({ "folders": { "type": "array", "items": { "type": "string" } }, "rescan": { "type": "boolean" } }), vec![]),
            tool("library_folders_get", "Get configured music folders", json!({}), vec![]),
            tool("library_folders_set", "Replace configured music folders and rescan",
                json!({ "folders": { "type": "array", "items": { "type": "string" } } }), vec!["folders"]),
            tool("library_duplicates", "Find duplicate tracks by metadata or file size/duration", json!({}), vec![]),
            tool("library_analyze", "Run an advanced library query and return matching tracks with statistics",
                json!({ "query": { "type": "string" }, "limit": { "type": "integer" } }), vec![]),
            tool("track_get", "Get full metadata for one track",
                json!({ "track_id": { "type": "string" } }), vec!["track_id"]),
            tool("track_set_lyrics", "Set cached lyrics for a track",
                json!({ "track_id": { "type": "string" }, "lyrics": { "type": "string" } }), vec!["track_id", "lyrics"]),
            tool("track_auto_tag", "Infer title/artist/track number from filenames and write tags",
                json!({ "track_ids": { "type": "array", "items": { "type": "string" } }, "write": { "type": "boolean" } }), vec![]),
            tool("track_organize_preview", "Preview file moves for an organize pattern",
                json!({ "track_ids": { "type": "array", "items": { "type": "string" } }, "pattern": { "type": "string" } }), vec![]),
            tool("track_organize_execute", "Organize files (dry_run defaults to true)",
                json!({ "track_ids": { "type": "array", "items": { "type": "string" } }, "pattern": { "type": "string" }, "dry_run": { "type": "boolean" } }), vec![]),
            tool("playlist_create", "Create a static playlist from ordered track ids",
                json!({ "name": { "type": "string" }, "track_ids": { "type": "array", "items": { "type": "string" } } }), vec!["name"]),
            tool("playlist_add_tracks", "Append tracks to a static playlist",
                json!({ "id": { "type": "string" }, "track_ids": { "type": "array", "items": { "type": "string" } }, "position": { "type": "integer" } }), vec!["id", "track_ids"]),
            tool("playlist_remove_tracks", "Remove tracks from a static playlist",
                json!({ "id": { "type": "string" }, "track_ids": { "type": "array", "items": { "type": "string" } } }), vec!["id", "track_ids"]),
            tool("playlist_import", "Import a playlist from m3u, m3u8, xspf, pls or sgpl",
                json!({ "path": { "type": "string" } }), vec!["path"]),
            tool("playlist_export_sgpl", "Export a playlist as an .sgpl document, optionally to a file",
                json!({ "id": { "type": "string" }, "path": { "type": "string" } }), vec!["id"]),
            tool("playback_next", "Advance to the next track in the playback queue", json!({}), vec![]),
            tool("playback_prev", "Go to the previous track in the playback queue", json!({}), vec![]),
            tool("queue_get", "Get the playback queue, position, repeat and shuffle state", json!({}), vec![]),
            tool("playback_status", "Get playback status, position and now-playing metadata", json!({}), vec![]),
            tool("mixer_analyser", "Get live spectrum bands, waveform and peak level", json!({}), vec![]),
            tool("settings_get", "Get all application settings", json!({}), vec![]),
            tool("settings_set", "Update application settings",
                json!({
                    "theme": { "type": "string", "enum": ["system", "dark", "light"] },
                    "skin": { "type": "string" },
                    "fetch_art_and_lyrics": { "type": "boolean" },
                    "show_lyrics": { "type": "boolean" },
                    "organize_pattern": { "type": "string" },
                    "sync_enabled": { "type": "boolean" },
                    "sync_port": { "type": "integer" },
                    "port": { "type": "integer" },
                    "sync_bind": { "type": "string" },
                    "bind": { "type": "string" },
                    "sync_token": { "type": "string" },
                    "token": { "type": "string" }
                }), vec![]),
            tool("radio_probe", "Probe a web radio stream for ICY metadata",
                json!({ "url": { "type": "string" }, "station_id": { "type": "string" } }), vec![]),
            tool("radio_remove", "Remove a saved radio station",
                json!({ "station_id": { "type": "string" } }), vec!["station_id"]),
            tool("podcast_fetch", "Fetch and parse a podcast RSS feed into episodes",
                json!({ "url": { "type": "string" } }), vec!["url"]),
            tool("podcast_remove", "Remove a subscribed podcast feed",
                json!({ "url": { "type": "string" } }), vec!["url"]),
            tool("skin_load", "Install and apply a skin from a file or directory",
                json!({ "path": { "type": "string" } }), vec!["path"]),
            tool("skin_palette_get", "Get the palette of a loaded, named or current skin",
                json!({ "name": { "type": "string" }, "path": { "type": "string" } }), vec![]),
            tool("plugin_load_native", "Load a native plugin shared library",
                json!({ "path": { "type": "string" } }), vec!["path"]),
            tool("plugin_load_manifests", "Load .sgplugin manifests from a directory",
                json!({ "dir": { "type": "string" } }), vec!["dir"]),
            tool("session_get", "Get persisted session state from session.json", json!({}), vec![]),
            tool("session_clear", "Clear persisted session state", json!({}), vec![]),
            tool("lastfm_status", "Get Last.fm configuration status without exposing any secrets", json!({}), vec![]),
            tool("lastfm_configure", "Store Last.fm credentials in <config>/lastfm.json with 0600 permissions; omitted fields keep their existing values",
                json!({
                    "api_key": { "type": "string" },
                    "api_secret": { "type": "string" },
                    "session_key": { "type": "string" },
                    "username": { "type": "string" },
                    "enabled": { "type": "boolean" }
                }), vec![]),
            tool("lastfm_now_playing", "Update Last.fm now playing for a track (artist, title, album, duration or track_id)",
                json!({
                    "artist": { "type": "string" },
                    "title": { "type": "string" },
                    "album": { "type": "string" },
                    "duration": { "type": "integer", "description": "Duration in seconds" },
                    "track_id": { "type": "string" }
                }), vec![]),
            tool("lastfm_scrobble", "Scrobble a track with a Unix start timestamp, or return should_scrobble eligibility when timestamp is omitted",
                json!({
                    "artist": { "type": "string" },
                    "title": { "type": "string" },
                    "album": { "type": "string" },
                    "timestamp": { "type": "integer", "description": "Unix epoch seconds when playback started" },
                    "duration": { "type": "integer", "description": "Duration in seconds" },
                    "duration_ms": { "type": "integer" },
                    "position_ms": { "type": "integer" },
                    "position": { "type": "integer", "description": "Elapsed playback position in seconds" },
                    "track_id": { "type": "string" }
                }), vec![]),
            tool("lastfm_love", "Love a track on Last.fm",
                json!({ "artist": { "type": "string" }, "title": { "type": "string" }, "track_id": { "type": "string" } }), vec![]),
            tool("lastfm_unlove", "Remove a track from Last.fm loved tracks",
                json!({ "artist": { "type": "string" }, "title": { "type": "string" }, "track_id": { "type": "string" } }), vec![]),
            tool("lastfm_track_info", "Look up track metadata from Last.fm",
                json!({ "artist": { "type": "string" }, "title": { "type": "string" }, "track_id": { "type": "string" } }), vec![]),
            tool("lastfm_similar", "Find tracks similar to an artist and title on Last.fm",
                json!({
                    "artist": { "type": "string" },
                    "title": { "type": "string" },
                    "track_id": { "type": "string" },
                    "limit": { "type": "integer" }
                }), vec![]),
            tool("lastfm_auth_session", "Exchange an approved Last.fm auth token for a Mobile session and store the session key privately",
                json!({ "token": { "type": "string" } }), vec!["token"]),
        ] })
    }

    fn resources_list(&self) -> Value {
        json!({
            "resources": vec![
                json!({ "uri": "soundgiraffe://library", "name": "Library tracks", "mimeType": "application/json" }),
                json!({ "uri": "soundgiraffe://playlists", "name": "Playlists", "mimeType": "application/json" }),
                json!({ "uri": "soundgiraffe://radio", "name": "Web radio", "mimeType": "application/json" }),
                json!({ "uri": "soundgiraffe://mixer", "name": "Mixer state", "mimeType": "application/json" }),
                json!({ "uri": "soundgiraffe://now-playing", "name": "Now playing", "mimeType": "application/json" }),
                json!({ "uri": "soundgiraffe://skins", "name": "Skins", "mimeType": "application/json" }),
            ],
            "resourceTemplates": vec![
                json!({ "uriTemplate": "soundgiraffe://settings", "name": "Settings", "mimeType": "application/json" }),
                json!({ "uriTemplate": "soundgiraffe://plugins", "name": "Plugins", "mimeType": "application/json" }),
                json!({ "uriTemplate": "soundgiraffe://session", "name": "Session state", "mimeType": "application/json" }),
            ]
        })
    }

    fn resources_read(&self, params: &Value) -> Result<Value, McpError> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| McpError(-32602, "missing uri".into()))?;
        let payload = match uri {
            "soundgiraffe://library" => json!(self.library.lock().unwrap().tracks),
            "soundgiraffe://playlists" => json!(self.library.lock().unwrap().playlists),
            "soundgiraffe://radio" => json!(*self.radio.lock().unwrap()),
            "soundgiraffe://mixer" => self.mixer_state(),
            "soundgiraffe://now-playing" => json!(*self.now_playing.lock().unwrap()),
            "soundgiraffe://skins" => json!(
                crate::skins::available_skins()
                    .into_iter()
                    .map(|(n, p)| json!({"name": n, "path": p}))
                    .collect::<Vec<_>>()
            ),
            "soundgiraffe://settings" => self.settings_value(),
            "soundgiraffe://plugins" => json!(self.plugins.info()),
            "soundgiraffe://session" => self.session_value(),
            other => return Err(McpError(-32602, format!("unknown resource: {other}"))),
        };
        Ok(
            json!({ "contents": [ json!({ "uri": uri, "mimeType": "application/json", "text": payload.to_string() }) ] }),
        )
    }

    fn tools_call(&mut self, params: &Value) -> Result<Value, McpError> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| McpError(-32602, "missing tool name".into()))?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let payload = match name {
            "library_search" => self.tool_library_search(&args),
            "library_stats" => self.tool_library_stats(),
            "loudness_analyze" => self.tool_loudness_analyze(&args),
            "playlist_create_advanced" => self.tool_playlist_create_advanced(&args),
            "playlist_list" => Ok(json!(self.library.lock().unwrap().playlists)),
            "playlist_delete" => {
                let key =
                    str_arg(&args, "id").ok_or_else(|| McpError(-32602, "missing id".into()))?;
                let mut lib = self.library.lock().unwrap();
                let id = lib
                    .playlists
                    .iter()
                    .find(|p| p.id == key || p.name == key)
                    .map(|p| p.id.clone())
                    .ok_or_else(|| McpError(-32602, format!("playlist '{key}' not found")))?;
                lib.delete_playlist(&id);
                let _ = lib.save(&Library::path());
                Ok(json!({"deleted": id}))
            }
            "playlist_export" => {
                let key =
                    str_arg(&args, "id").ok_or_else(|| McpError(-32602, "missing id".into()))?;
                let format = str_arg(&args, "format").unwrap_or_else(|| "m3u".into());
                let lib = self.library.lock().unwrap();
                let pl = lib
                    .playlists
                    .iter()
                    .find(|p| p.id == key || p.name == key)
                    .ok_or_else(|| McpError(-32602, format!("playlist '{key}' not found")))?;
                let ids = lib.playlist_track_ids(pl);
                let tracks: Vec<Track> = ids
                    .iter()
                    .filter_map(|id| lib.track_by_id(id).cloned())
                    .collect();
                let text = match format.as_str() {
                    "xspf" => adv::export_xspf(&pl.name, &tracks),
                    "pls" => adv::export_pls(&tracks),
                    _ => lib.export_m3u(&ids, &pl.name),
                };
                Ok(json!({"format": format, "text": text}))
            }
            "track_set_rating" => {
                let id = str_arg(&args, "track_id")
                    .ok_or_else(|| McpError(-32602, "missing track_id".into()))?;
                let rating = int_arg(&args, "rating").unwrap_or(-1).clamp(0, 5) as u8;
                let mut lib = self.library.lock().unwrap();
                let track = lib
                    .track_by_id_mut(&id)
                    .ok_or_else(|| McpError(-32602, format!("track '{id}' not found")))?;
                track.rating = rating;
                let _ = lib.save(&Library::path());
                Ok(json!({"id": id, "rating": rating}))
            }
            "mixer_get" => Ok(self.mixer_state()),
            "mixer_set" => self.tool_mixer_set(&args),
            "mixer_preset" => {
                let preset = str_arg(&args, "preset")
                    .ok_or_else(|| McpError(-32602, "missing preset".into()))?;
                let bands = MixerConfig::preset(&preset)
                    .ok_or_else(|| McpError(-32602, format!("unknown preset '{preset}'")))?;
                self.apply_mixer_patch(json!({"eq_enabled": true, "eq_bands": bands}))
            }
            "playback_control" => self.tool_playback(&args),
            "queue_set" => self.tool_queue_set(&args),
            "radio_search" => {
                let name = str_arg(&args, "name").unwrap_or_default();
                let tag = str_arg(&args, "tag").unwrap_or_default();
                let country = str_arg(&args, "country").unwrap_or_default();
                let limit = int_arg(&args, "limit").unwrap_or(30) as usize;
                let stations = crate::radio::search_directory(&name, &tag, &country, limit)
                    .map_err(|e| McpError(-32000, e))?;
                Ok(json!(stations))
            }
            "radio_add" => {
                let name = str_arg(&args, "name")
                    .ok_or_else(|| McpError(-32602, "missing name".into()))?;
                let url =
                    str_arg(&args, "url").ok_or_else(|| McpError(-32602, "missing url".into()))?;
                if !url.starts_with("http") {
                    return Err(McpError(-32602, "radio url must start with http".into()));
                }
                let station = crate::radio::Station::new(
                    &name,
                    &url,
                    &str_arg(&args, "genre").unwrap_or_default(),
                    &str_arg(&args, "country").unwrap_or_default(),
                );
                let mut radio = self.radio.lock().unwrap();
                radio.add(station.clone());
                let _ = radio.save(&RadioLibrary::path());
                Ok(json!(station))
            }
            "radio_list" => Ok(
                json!({"stations": self.radio.lock().unwrap().stations, "favorites": self.radio.lock().unwrap().favorites}),
            ),
            "radio_favorite" => {
                let id = str_arg(&args, "station_id")
                    .ok_or_else(|| McpError(-32602, "missing station_id".into()))?;
                let mut radio = self.radio.lock().unwrap();
                radio.toggle_favorite(&id);
                let _ = radio.save(&RadioLibrary::path());
                Ok(json!({"id": id, "favorites": radio.favorites}))
            }
            "podcast_list" => Ok(json!(crate::podcasts::load_feeds(
                &crate::podcasts::feeds_file()
            ))),
            "podcast_add" => {
                let url =
                    str_arg(&args, "url").ok_or_else(|| McpError(-32602, "missing url".into()))?;
                if !url.starts_with("http") {
                    return Err(McpError(-32602, "RSS url must start with http".into()));
                }
                let mut feeds = crate::podcasts::load_feeds(&crate::podcasts::feeds_file());
                if !feeds.contains(&url) {
                    feeds.push(url.clone());
                }
                crate::podcasts::save_feeds(&crate::podcasts::feeds_file(), &feeds)
                    .map_err(|e| McpError(-32000, e.to_string()))?;
                Ok(json!({"added": url, "feeds": feeds}))
            }
            "lyrics_get" => {
                let id = str_arg(&args, "track_id")
                    .ok_or_else(|| McpError(-32602, "missing track_id".into()))?;
                let (track, fetch) = {
                    let lib = self.library.lock().unwrap();
                    (
                        lib.track_by_id(&id).cloned(),
                        args.get("fetch").and_then(Value::as_bool).unwrap_or(false),
                    )
                };
                let track =
                    track.ok_or_else(|| McpError(-32602, format!("track '{id}' not found")))?;
                let mut lyrics = track.lyrics.clone();
                if fetch && lyrics.trim().is_empty() {
                    lyrics = crate::web::fetch_lyrics(
                        &id,
                        &track.artist,
                        &track.title,
                        &track.album,
                        (track.duration_ms / 1000) as u32,
                    )
                    .map_err(|e| McpError(-32000, e))?;
                    if let Some(t) = self.library.lock().unwrap().track_by_id_mut(&id) {
                        t.lyrics = lyrics.clone();
                    }
                    let _ = self.library.lock().unwrap().save(&Library::path());
                }
                Ok(json!({
                    "track_id": id,
                    "lyrics": lyrics,
                    "synced": crate::web::parse_lrc(&lyrics),
                    "plain": crate::web::plain_lyrics(&lyrics),
                }))
            }
            "cover_get" => {
                let id = str_arg(&args, "track_id")
                    .ok_or_else(|| McpError(-32602, "missing track_id".into()))?;
                let (track, fetch) = {
                    let lib = self.library.lock().unwrap();
                    (
                        lib.track_by_id(&id).cloned(),
                        args.get("fetch").and_then(Value::as_bool).unwrap_or(false),
                    )
                };
                let track =
                    track.ok_or_else(|| McpError(-32602, format!("track '{id}' not found")))?;
                let mut path = track.cover_path.clone().or_else(|| {
                    crate::web::cached_cover_exists(&id).map(|p| p.to_string_lossy().into_owned())
                });
                if fetch && path.is_none() {
                    let p = crate::web::fetch_cover(&id, &track.artist, &track.album)
                        .map_err(|e| McpError(-32000, e))?;
                    path = Some(p.to_string_lossy().into_owned());
                    if let Some(t) = self.library.lock().unwrap().track_by_id_mut(&id) {
                        t.cover_path = path.clone();
                    }
                    let _ = self.library.lock().unwrap().save(&Library::path());
                }
                Ok(json!({"track_id": id, "cover_path": path}))
            }
            "skin_list" => Ok(json!({
                "current": self.settings.lock().unwrap().skin,
                "available": crate::skins::available_skins().into_iter().map(|(n, p)| json!({"name": n, "path": p})).collect::<Vec<_>>()
            })),
            "skin_set" => {
                let name = str_arg(&args, "name")
                    .ok_or_else(|| McpError(-32602, "missing name".into()))?;
                self.settings.lock().unwrap().skin = name.clone();
                let _ = self
                    .settings
                    .lock()
                    .unwrap()
                    .save(&crate::settings::path_from_env());
                Ok(json!({"skin": name}))
            }
            "plugin_list" => Ok(json!(self.plugins.info())),
            "plugin_run" => {
                let name = str_arg(&args, "name")
                    .ok_or_else(|| McpError(-32602, "missing name".into()))?;
                let tracks = self.library.lock().unwrap().tracks.clone();
                let lines = self
                    .plugins
                    .run_named(&name, &tracks)
                    .map_err(|e| McpError(-32602, e))?;
                Ok(json!({"plugin": name, "output": lines}))
            }
            "sync_status" => {
                let s = self.settings.lock().unwrap();
                Ok(json!({
                    "enabled": s.sync_enabled,
                    "bind": s.sync_bind_address(),
                    "port": s.sync_port,
                    "has_token": !s.sync_token.is_empty(),
                    "api_version": crate::sync::API_VERSION,
                }))
            }
            "library_scan" => self.tool_library_scan(&args),
            "library_folders_get" => Ok(json!({"folders": self.library.lock().unwrap().folders})),
            "library_folders_set" => self.tool_library_folders_set(&args),
            "library_duplicates" => self.tool_library_duplicates(),
            "library_analyze" => self.tool_library_analyze(&args),
            "track_get" => self.tool_track_get(&args),
            "track_set_lyrics" => self.tool_track_set_lyrics(&args),
            "track_auto_tag" => self.tool_track_auto_tag(&args),
            "track_organize_preview" => self.tool_track_organize(&args, true),
            "track_organize_execute" => self.tool_track_organize(&args, false),
            "playlist_create" => self.tool_playlist_create(&args),
            "playlist_add_tracks" => self.tool_playlist_add_tracks(&args),
            "playlist_remove_tracks" => self.tool_playlist_remove_tracks(&args),
            "playlist_import" => self.tool_playlist_import(&args),
            "playlist_export_sgpl" => self.tool_playlist_export_sgpl(&args),
            "playback_next" => self.tool_playback_step(true),
            "playback_prev" => self.tool_playback_step(false),
            "queue_get" => Ok(self.queue_value()),
            "playback_status" => Ok(self.playback_status_value()),
            "mixer_analyser" => Ok(self.tool_mixer_analyser()),
            "settings_get" => Ok(self.settings_value()),
            "settings_set" => self.tool_settings_set(&args),
            "radio_probe" => self.tool_radio_probe(&args),
            "radio_remove" => self.tool_radio_remove(&args),
            "podcast_fetch" => self.tool_podcast_fetch(&args),
            "podcast_remove" => self.tool_podcast_remove(&args),
            "skin_load" => self.tool_skin_load(&args),
            "skin_palette_get" => self.tool_skin_palette_get(&args),
            "plugin_load_native" => self.tool_plugin_load_native(&args),
            "plugin_load_manifests" => self.tool_plugin_load_manifests(&args),
            "session_get" => Ok(self.session_value()),
            "session_clear" => self.tool_session_clear(),
            "lastfm_status" => self.tool_lastfm_status(),
            "lastfm_configure" => self.tool_lastfm_configure(&args),
            "lastfm_now_playing" => self.tool_lastfm_now_playing(&args),
            "lastfm_scrobble" => self.tool_lastfm_scrobble(&args),
            "lastfm_love" => self.tool_lastfm_love(&args, true),
            "lastfm_unlove" => self.tool_lastfm_love(&args, false),
            "lastfm_track_info" => self.tool_lastfm_track_info(&args),
            "lastfm_similar" => self.tool_lastfm_similar(&args),
            "lastfm_auth_session" => self.tool_lastfm_auth_session(&args),
            other => Err(McpError(-32602, format!("unknown tool: {other}"))),
        };
        let is_error = payload.is_err();
        let text = match payload {
            Ok(value) => value.to_string(),
            Err(err) => json!({"error": err.1}).to_string(),
        };
        Ok(json!({
            "content": [ json!({ "type": "text", "text": text }) ],
            "isError": is_error
        }))
    }

    fn tool_loudness_analyze(&self, args: &Value) -> Result<Value, McpError> {
        let target = args
            .get("target_lufs")
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .unwrap_or(crate::replaygain::DEFAULT_TARGET_LUFS);
        let path = if let Some(track_id) = str_arg(args, "track_id") {
            let lib = self.library.lock().unwrap();
            let track = lib
                .track_by_id(&track_id)
                .ok_or_else(|| McpError(-32602, format!("track '{track_id}' not found")))?;
            std::path::PathBuf::from(&track.path)
        } else if let Some(path) = str_arg(args, "path") {
            std::path::PathBuf::from(path)
        } else {
            return Err(McpError(-32602, "missing track_id or path".into()));
        };
        let report =
            crate::replaygain::analyze_file(&path, target).map_err(|e| McpError(-32000, e))?;
        Ok(json!(report))
    }

    fn tool_library_search(&self, args: &Value) -> Result<Value, McpError> {
        let query = str_arg(args, "query").unwrap_or_default();
        let limit = int_arg(args, "limit").unwrap_or(100).max(1) as usize;
        let lib = self.library.lock().unwrap();
        let terms = if query.contains(':') || query.contains(">=") || query.contains("<=") {
            adv::parse_query(&query)
        } else {
            Vec::new()
        };
        let matches: Vec<&Track> = lib
            .tracks
            .iter()
            .filter(|t| {
                if terms.is_empty() {
                    t.matches(&query)
                } else {
                    adv::matches_terms(t, &terms)
                }
            })
            .take(limit)
            .collect();
        Ok(json!({ "count": matches.len(), "tracks": matches }))
    }

    fn tool_library_stats(&self) -> Result<Value, McpError> {
        let lib = self.library.lock().unwrap();
        let total_ms: u64 = lib.tracks.iter().map(|t| t.duration_ms).sum();
        let mut artists: Vec<(String, usize)> = Vec::new();
        for t in &lib.tracks {
            let key = t.display_artist().to_string();
            if let Some(entry) = artists.iter_mut().find(|(a, _)| *a == key) {
                entry.1 += 1;
            } else {
                artists.push((key, 1));
            }
        }
        artists.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(json!({
            "tracks": lib.tracks.len(),
            "playlists": lib.playlists.len(),
            "artists": artists.len(),
            "albums": lib.albums().len(),
            "genres": lib.genres().len(),
            "total_duration": format_duration(total_ms),
            "top_artists": artists.into_iter().take(10).collect::<Vec<_>>(),
        }))
    }

    /// Advanced playlist generator used by `playlist_create_advanced`.
    fn tool_playlist_create_advanced(&self, args: &Value) -> Result<Value, McpError> {
        let name = str_arg(args, "name")
            .ok_or_else(|| McpError(-32602, "missing playlist name".into()))?;
        let auto = args.get("auto").and_then(Value::as_bool).unwrap_or(false);
        let rules = args.get("rules").cloned().unwrap_or_else(|| json!({}));
        let lib = self.library.lock().unwrap();

        if auto {
            let ar = AutoPlaylist {
                artist_contains: str_arg(&rules, "artist_contains").unwrap_or_default(),
                album_contains: str_arg(&rules, "album_contains").unwrap_or_default(),
                genre_contains: str_arg(&rules, "genre_contains").unwrap_or_default(),
                title_contains: str_arg(&rules, "title_contains").unwrap_or_default(),
                min_rating: int_arg(&rules, "min_rating").unwrap_or(0).clamp(0, 5) as u8,
                year_from: int_arg(&rules, "year_from").unwrap_or(0).max(0) as u32,
                year_to: int_arg(&rules, "year_to").unwrap_or(0).max(0) as u32,
            };
            let id = {
                let mut lib = lib;
                lib.create_autoplaylist(&name, ar.clone())
            };
            return Ok(json!({"id": id, "name": name, "auto": true, "rules": ar}));
        }

        let min_rating = int_arg(&rules, "min_rating").unwrap_or(0).clamp(0, 5) as u8;
        let max_rating = int_arg(&rules, "max_rating").unwrap_or(5).clamp(0, 5) as u8;
        let year_from = int_arg(&rules, "year_from").unwrap_or(0).max(0) as u32;
        let year_to = int_arg(&rules, "year_to").unwrap_or(0).max(0) as u32;
        let min_plays = int_arg(&rules, "min_play_count").unwrap_or(0).max(0) as u32;
        let max_duration_ms = int_arg(&rules, "max_duration_ms").unwrap_or(0).max(0) as u64;
        let limit = int_arg(&rules, "limit").unwrap_or(0).max(0) as usize;
        let shuffle = args
            .get("rules")
            .and_then(|r| r.get("shuffle"))
            .and_then(Value::as_bool)
            .or_else(|| args.get("shuffle").and_then(Value::as_bool))
            .unwrap_or(false);
        let contains = |field: &str, _value: &str| -> Option<String> {
            let s = str_arg(&rules, field)?.trim().to_lowercase();
            (!s.is_empty()).then_some(s)
        };
        let (artist_c, album_c, genre_c, title_c) = (
            contains("artist_contains", ""),
            contains("album_contains", ""),
            contains("genre_contains", ""),
            contains("title_contains", ""),
        );
        let excludes: Vec<String> = rules
            .get("exclude_genres")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_lowercase()))
                    .collect()
            })
            .unwrap_or_default();
        let excl_artists: Vec<String> = rules
            .get("exclude_artists")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_lowercase()))
                    .collect()
            })
            .unwrap_or_default();
        let similar = rules
            .get("similar_to_track_id")
            .and_then(Value::as_str)
            .and_then(|id| lib.track_by_id(id));
        let boost_genre = int_arg(&rules, "boost_genre").unwrap_or(10).max(0) as f32;
        let boost_artist = int_arg(&rules, "boost_artist").unwrap_or(5).max(0) as f32;

        let mut scored: Vec<(f32, &Track)> = lib
            .tracks
            .iter()
            .filter(|t| {
                if t.rating < min_rating || t.rating > max_rating {
                    return false;
                }
                if year_from > 0 && t.year < year_from {
                    return false;
                }
                if year_to > 0 && t.year > year_to {
                    return false;
                }
                if t.play_count < min_plays {
                    return false;
                }
                if max_duration_ms > 0 && t.duration_ms > max_duration_ms {
                    return false;
                }
                if artist_c
                    .as_ref()
                    .is_some_and(|s| !t.artist.to_lowercase().contains(s))
                {
                    return false;
                }
                if album_c
                    .as_ref()
                    .is_some_and(|s| !t.album.to_lowercase().contains(s))
                {
                    return false;
                }
                if genre_c
                    .as_ref()
                    .is_some_and(|s| !t.genre.to_lowercase().contains(s))
                {
                    return false;
                }
                if title_c
                    .as_ref()
                    .is_some_and(|s| !t.title.to_lowercase().contains(s))
                {
                    return false;
                }
                if excludes.iter().any(|g| t.genre.to_lowercase().contains(g)) {
                    return false;
                }
                if excl_artists
                    .iter()
                    .any(|a| t.artist.to_lowercase().contains(a))
                {
                    return false;
                }
                true
            })
            .map(|t| {
                let mut score = t.rating as f32 * 10.0 + (t.play_count.min(100) as f32) * 0.1;
                if let Some(seed) = similar {
                    if !seed.genre.is_empty() && seed.genre.eq_ignore_ascii_case(&t.genre) {
                        score += boost_genre;
                    }
                    if !seed.artist.is_empty() && seed.artist.eq_ignore_ascii_case(&t.artist) {
                        score += boost_artist;
                    }
                    if seed.year > 0 && (seed.year as i32 - t.year as i32).abs() <= 3 {
                        score += 2.0;
                    }
                }
                (score, t)
            })
            .collect();
        match str_arg(&rules, "sort_by")
            .unwrap_or_else(|| "score".into())
            .as_str()
        {
            "rating" => {
                scored.sort_by(|a, b| b.1.rating.cmp(&a.1.rating).then(a.1.title.cmp(&b.1.title)))
            }
            "year" => scored.sort_by(|a, b| b.1.year.cmp(&a.1.year)),
            "title" => scored.sort_by(|a, b| a.1.display_title().cmp(b.1.display_title())),
            "play_count" => scored.sort_by(|a, b| b.1.play_count.cmp(&a.1.play_count)),
            _ => scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.title.cmp(&b.1.title))),
        }
        if shuffle {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            let mut seed = crate::library::now_secs() ^ (scored.len() as u64);
            for i in (1..scored.len()).rev() {
                let mut h = DefaultHasher::new();
                seed.hash(&mut h);
                seed = h.finish();
                let j = (seed as usize) % (i + 1);
                scored.swap(i, j);
            }
        }
        let selected: Vec<String> = scored
            .into_iter()
            .take(if limit > 0 { limit } else { usize::MAX })
            .map(|(_, t)| t.id.clone())
            .collect();
        let id = {
            let mut lib = lib;
            lib.create_playlist(&name, selected.clone())
        };
        Ok(
            json!({"id": id, "name": name, "auto": false, "track_ids": selected, "count": selected.len()}),
        )
    }

    fn mixer_state(&self) -> Value {
        let s = self.settings.lock().unwrap();
        json!({
            "volume": s.volume,
            "eq_enabled": s.eq_enabled,
            "eq_bands": s.eq_bands,
            "preamp_db": s.preamp_db,
            "balance": s.balance,
            "crossfade_secs": s.crossfade_secs,
            "normalize": s.normalize,
            "status": format!("{:?}", self.audio.status()),
            "position_ms": self.audio.position().as_millis(),
            "spectrum_bars": SPECTRUM_BARS,
        })
    }

    fn tool_mixer_set(&mut self, args: &Value) -> Result<Value, McpError> {
        self.apply_mixer_patch(args.clone())
    }

    fn apply_mixer_patch(&mut self, patch: Value) -> Result<Value, McpError> {
        {
            let mut s = self.settings.lock().unwrap();
            if let Some(v) = patch.get("eq_enabled").and_then(Value::as_bool) {
                s.eq_enabled = v;
            }
            if let Some(bands) = patch.get("eq_bands").and_then(Value::as_array) {
                if bands.len() != 10 {
                    return Err(McpError(
                        -32602,
                        "eq_bands must have exactly 10 values".into(),
                    ));
                }
                for (i, b) in bands.iter().enumerate() {
                    let gain = b
                        .as_f64()
                        .ok_or_else(|| McpError(-32602, "invalid eq band".into()))?;
                    if !(-12.0..=12.0).contains(&gain) {
                        return Err(McpError(-32602, "eq band out of -12..12 dB".into()));
                    }
                    s.eq_bands[i] = gain as f32;
                }
            }
            if let Some(v) = patch.get("preamp_db").and_then(Value::as_f64)
                && (-12.0..=12.0).contains(&v)
            {
                s.preamp_db = v as f32;
            }
            if let Some(v) = patch.get("balance").and_then(Value::as_f64)
                && (-1.0..=1.0).contains(&v)
            {
                s.balance = v as f32;
            }
            if let Some(v) = patch.get("crossfade_secs").and_then(Value::as_i64) {
                s.crossfade_secs = v.clamp(0, 12) as u32;
            }
            if let Some(v) = patch.get("normalize").and_then(Value::as_bool) {
                s.normalize = v;
            }
            if let Some(v) = patch.get("volume").and_then(Value::as_f64)
                && (0.0..=1.0).contains(&v)
            {
                s.volume = v as f32;
            }
            self.audio.set_volume(s.volume);
            self.audio.set_mixer(MixerConfig::from_settings(&s));
            let _ = s.save(&crate::settings::path_from_env());
        }
        Ok(self.mixer_state())
    }

    fn tool_playback(&mut self, args: &Value) -> Result<Value, McpError> {
        let action = str_arg(args, "action")
            .ok_or_else(|| McpError(-32602, "missing action".into()))?
            .to_ascii_lowercase();
        match action.as_str() {
            "play" => {
                if let Some(station_id) = str_arg(args, "station_id") {
                    let station = self
                        .radio
                        .lock()
                        .unwrap()
                        .station(&station_id)
                        .cloned()
                        .ok_or_else(|| {
                            McpError(-32602, format!("station '{station_id}' not found"))
                        })?;
                    self.audio
                        .play(MediaSource::Stream(station.url.clone()))
                        .map_err(|e| McpError(-32000, e))?;
                    *self.now_playing.lock().unwrap() = NowPlaying {
                        track_id: station.id.clone(),
                        title: station.name.clone(),
                        artist: station.genre.clone(),
                        playing: true,
                        source: "radio".into(),
                        ..Default::default()
                    };
                } else if let Some(track_id) = str_arg(args, "track_id") {
                    let track = self
                        .library
                        .lock()
                        .unwrap()
                        .track_by_id(&track_id)
                        .cloned()
                        .ok_or_else(|| McpError(-32602, format!("track '{track_id}' not found")))?;
                    self.audio
                        .play(MediaSource::File(track.path.clone()))
                        .map_err(|e| McpError(-32000, e))?;
                    *self.now_playing.lock().unwrap() = NowPlaying {
                        track_id: track.id.clone(),
                        title: track.display_title().to_string(),
                        artist: track.display_artist().to_string(),
                        album: track.display_album().to_string(),
                        duration_ms: track.duration_ms,
                        playing: true,
                        source: "library".into(),
                        ..Default::default()
                    };
                } else {
                    self.audio.resume();
                }
            }
            "pause" => self.audio.pause(),
            "resume" => self.audio.resume(),
            "stop" => self.audio.stop(),
            "seek" => {
                let ms = int_arg(args, "seek_ms").unwrap_or(0).max(0) as u64;
                self.audio
                    .seek(std::time::Duration::from_millis(ms))
                    .map_err(|e| McpError(-32000, e))?;
            }
            "next" => return self.tool_playback_step(true),
            "prev" => return self.tool_playback_step(false),
            other => {
                return Err(McpError(
                    -32602,
                    format!("unknown playback action '{other}'"),
                ));
            }
        }
        Ok(json!({
            "status": format!("{:?}", self.audio.status()),
            "position_ms": self.audio.position().as_millis(),
            "duration_ms": self.audio.duration().map(|d| d.as_millis()).unwrap_or(0),
            "now_playing": *self.now_playing.lock().unwrap(),
        }))
    }

    fn tool_queue_set(&mut self, args: &Value) -> Result<Value, McpError> {
        let ids: Vec<String> = args
            .get("track_ids")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .ok_or_else(|| McpError(-32602, "missing track_ids array".into()))?;
        let lib = self.library.lock().unwrap();
        let mut resolved: Vec<String> = ids
            .iter()
            .filter(|id| lib.track_by_id(id).is_some())
            .map(|id| id.clone())
            .collect();
        drop(lib);
        if args
            .get("shuffle")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            shuffle_in_place(&mut resolved);
        }
        if let Some(repeat) = str_arg(args, "repeat") {
            if matches!(repeat.as_str(), "off" | "all" | "one") {
                self.repeat = repeat;
            } else {
                return Err(McpError(-32602, format!("unknown repeat mode '{repeat}'")));
            }
        }
        if let Some(shuffle) = args.get("shuffle").and_then(Value::as_bool) {
            self.shuffle = shuffle;
        }
        self.queue = resolved;
        self.queue_pos = 0;
        if let Some(id) = self.queue.first().cloned() {
            self.play_queue_index(0, &id);
        } else {
            self.audio.stop();
        }
        let mut out = self.queue_value();
        out["queued"] = json!(self.queue.len());
        out["status"] = json!(format!("{:?}", self.audio.status()));
        out["playing"] = json!(self.audio.status() == PlaybackStatus::Playing);
        Ok(out)
    }

    fn tool_library_scan(&mut self, args: &Value) -> Result<Value, McpError> {
        let folders = str_array_arg(args, "folders").unwrap_or_default();
        let rescan = bool_arg(args, "rescan", false);
        let mut lib = self.library.lock().unwrap();
        if rescan {
            lib.folders = folders.clone();
        }
        let report = lib.scan_folders(&folders);
        let result = json!({
            "added": report.added,
            "updated": report.updated,
            "removed": report.removed,
            "errors": report.errors,
            "folders": lib.folders,
            "tracks": lib.tracks.len(),
        });
        let _ = lib.save(&Library::path());
        Ok(result)
    }

    fn tool_library_folders_set(&mut self, args: &Value) -> Result<Value, McpError> {
        let folders = str_array_arg(args, "folders")
            .ok_or_else(|| McpError(-32602, "missing folders array".into()))?;
        let mut lib = self.library.lock().unwrap();
        lib.folders = folders;
        let report = lib.scan_folders(&[]);
        let result = json!({
            "folders": lib.folders,
            "added": report.added,
            "updated": report.updated,
            "removed": report.removed,
            "errors": report.errors,
            "tracks": lib.tracks.len(),
        });
        let _ = lib.save(&Library::path());
        Ok(result)
    }

    fn tool_library_duplicates(&self) -> Result<Value, McpError> {
        let lib = self.library.lock().unwrap();
        let groups = adv::find_duplicates(&lib.tracks);
        let duplicate_tracks: usize = groups.iter().map(Vec::len).sum();
        Ok(json!({
            "groups": groups,
            "group_count": groups.len(),
            "duplicate_tracks": duplicate_tracks,
        }))
    }

    fn tool_library_analyze(&self, args: &Value) -> Result<Value, McpError> {
        let query = str_arg(args, "query").unwrap_or_default();
        let limit = int_arg(args, "limit").unwrap_or(100).max(1) as usize;
        let lib = self.library.lock().unwrap();
        let terms = if query.contains(':') || query.contains(">=") || query.contains("<=") {
            adv::parse_query(&query)
        } else {
            Vec::new()
        };
        let matches: Vec<&Track> = lib
            .tracks
            .iter()
            .filter(|t| {
                if terms.is_empty() {
                    t.matches(&query)
                } else {
                    adv::matches_terms(t, &terms)
                }
            })
            .collect();
        let stats = stats_for_tracks(&matches, lib.playlists.len());
        Ok(json!({
            "query": query,
            "count": matches.len(),
            "tracks": matches.into_iter().take(limit).collect::<Vec<_>>(),
            "stats": stats,
            "total_tracks": lib.tracks.len(),
        }))
    }

    fn tool_track_get(&self, args: &Value) -> Result<Value, McpError> {
        let id =
            str_arg(args, "track_id").ok_or_else(|| McpError(-32602, "missing track_id".into()))?;
        let lib = self.library.lock().unwrap();
        let track = lib
            .track_by_id(&id)
            .ok_or_else(|| McpError(-32602, format!("track '{id}' not found")))?;
        Ok(json!(track))
    }

    fn tool_track_set_lyrics(&mut self, args: &Value) -> Result<Value, McpError> {
        let id =
            str_arg(args, "track_id").ok_or_else(|| McpError(-32602, "missing track_id".into()))?;
        let lyrics =
            str_arg(args, "lyrics").ok_or_else(|| McpError(-32602, "missing lyrics".into()))?;
        let mut lib = self.library.lock().unwrap();
        let track = lib
            .track_by_id_mut(&id)
            .ok_or_else(|| McpError(-32602, format!("track '{id}' not found")))?;
        track.lyrics = lyrics.clone();
        let _ = lib.save(&Library::path());
        Ok(json!({"track_id": id, "lyrics": lyrics, "length": lyrics.len()}))
    }

    fn tool_track_auto_tag(&mut self, args: &Value) -> Result<Value, McpError> {
        let ids = {
            let lib = self.library.lock().unwrap();
            str_array_arg(args, "track_ids")
                .unwrap_or_else(|| lib.tracks.iter().map(|t| t.id.clone()).collect())
        };
        let write = bool_arg(args, "write", true);
        let mut results = Vec::new();
        let mut updated = 0;
        for id in ids {
            let path = self
                .library
                .lock()
                .unwrap()
                .track_by_id(&id)
                .map(|t| PathBuf::from(&t.path));
            let Some(path) = path else {
                results.push(json!({"track_id": id, "error": "track not found"}));
                continue;
            };
            match crate::tagwrite::auto_tag_filename(&path) {
                Ok(edits) => {
                    let edit_json = json!({
                        "title": edits.title,
                        "artist": edits.artist,
                        "track": edits.track,
                    });
                    if write {
                        match crate::tagwrite::write_tags(&path, &edits) {
                            Ok(()) => {
                                updated += 1;
                                results.push(json!({
                                    "track_id": id, "path": path, "edits": edit_json, "written": true
                                }));
                            }
                            Err(e) => results.push(json!({
                                "track_id": id, "path": path, "edits": edit_json, "error": e
                            })),
                        }
                    } else {
                        results.push(json!({
                            "track_id": id, "path": path, "edits": edit_json, "written": false
                        }));
                    }
                }
                Err(e) => results.push(json!({"track_id": id, "path": path, "error": e})),
            }
        }
        if updated > 0 {
            let mut lib = self.library.lock().unwrap();
            let folders = lib.folders.clone();
            lib.scan_folders(&folders);
            let _ = lib.save(&Library::path());
        }
        Ok(json!({"updated": updated, "results": results}))
    }

    fn organize_targets(
        &self,
        args: &Value,
    ) -> Result<(String, Vec<(PathBuf, PathBuf)>), McpError> {
        let pattern = str_arg(args, "pattern")
            .unwrap_or_else(|| self.settings.lock().unwrap().organize_pattern.clone());
        let lib = self.library.lock().unwrap();
        let ids = str_array_arg(args, "track_ids")
            .unwrap_or_else(|| lib.tracks.iter().map(|t| t.id.clone()).collect());
        let moves = lib.organize_preview(&pattern, &ids);
        Ok((pattern, moves))
    }

    fn tool_track_organize(&mut self, args: &Value, preview_only: bool) -> Result<Value, McpError> {
        let dry_run = if preview_only {
            true
        } else {
            bool_arg(args, "dry_run", true)
        };
        let (pattern, moves) = self.organize_targets(args)?;
        let planned: Vec<Value> = moves
            .iter()
            .map(|(src, dst)| {
                json!({
                    "track_id": track_id(&src.to_string_lossy()),
                    "source": src,
                    "destination": dst,
                })
            })
            .collect();
        if dry_run {
            return Ok(json!({
                "dry_run": true,
                "pattern": pattern,
                "count": planned.len(),
                "moves": planned,
            }));
        }
        let mut moved = 0;
        let mut skipped = 0;
        for (src, dst) in &moves {
            if src == dst || !src.is_file() || dst.exists() {
                skipped += 1;
                continue;
            }
            if let Some(parent) = dst.parent()
                && std::fs::create_dir_all(parent).is_ok()
                && std::fs::rename(src, dst).is_ok()
            {
                moved += 1;
                let old_id = track_id(&src.to_string_lossy());
                let new_id = track_id(&dst.to_string_lossy());
                let mut lib = self.library.lock().unwrap();
                if let Some(track) = lib.track_by_id_mut(&old_id) {
                    track.path = dst.to_string_lossy().into_owned();
                    track.id = new_id;
                }
            } else {
                skipped += 1;
            }
        }
        let _ = self.library.lock().unwrap().save(&Library::path());
        Ok(json!({
            "dry_run": false,
            "pattern": pattern,
            "moved": moved,
            "skipped": skipped,
            "moves": planned,
        }))
    }

    fn tool_playlist_create(&mut self, args: &Value) -> Result<Value, McpError> {
        let name = str_arg(args, "name")
            .ok_or_else(|| McpError(-32602, "missing playlist name".into()))?;
        let ids = str_array_arg(args, "track_ids").unwrap_or_default();
        let mut lib = self.library.lock().unwrap();
        let valid: Vec<String> = ids
            .into_iter()
            .filter(|id| lib.track_by_id(id).is_some())
            .collect();
        let id = lib.create_playlist(&name, valid.clone());
        let _ = lib.save(&Library::path());
        Ok(json!({"id": id, "name": name, "track_ids": valid, "count": valid.len()}))
    }

    fn tool_playlist_add_tracks(&mut self, args: &Value) -> Result<Value, McpError> {
        let key = str_arg(args, "id").ok_or_else(|| McpError(-32602, "missing id".into()))?;
        let ids = str_array_arg(args, "track_ids")
            .ok_or_else(|| McpError(-32602, "missing track_ids array".into()))?;
        let position = args
            .get("position")
            .and_then(Value::as_u64)
            .map(|p| p as usize);
        let mut lib = self.library.lock().unwrap();
        let pid = find_playlist(&lib, &key)?.id.clone();
        if find_playlist(&lib, &pid)?.auto.is_some() {
            return Err(McpError(-32602, "autoplaylists are read-only".into()));
        }
        let valid: Vec<String> = ids
            .into_iter()
            .filter(|id| lib.track_by_id(id).is_some())
            .collect();
        let (added, track_ids) = {
            let pl = lib.playlists.iter_mut().find(|p| p.id == pid).unwrap();
            let mut added = 0;
            for id in valid {
                if !pl.track_ids.contains(&id) {
                    added += 1;
                    if let Some(pos) = position {
                        pl.track_ids.insert(pos.min(pl.track_ids.len()), id);
                    } else {
                        pl.track_ids.push(id);
                    }
                }
            }
            (added, pl.track_ids.clone())
        };
        let _ = lib.save(&Library::path());
        Ok(json!({"id": pid, "added": added, "track_ids": track_ids, "count": track_ids.len()}))
    }

    fn tool_playlist_remove_tracks(&mut self, args: &Value) -> Result<Value, McpError> {
        let key = str_arg(args, "id").ok_or_else(|| McpError(-32602, "missing id".into()))?;
        let ids = str_array_arg(args, "track_ids")
            .ok_or_else(|| McpError(-32602, "missing track_ids array".into()))?;
        let mut lib = self.library.lock().unwrap();
        let pid = find_playlist(&lib, &key)?.id.clone();
        if find_playlist(&lib, &pid)?.auto.is_some() {
            return Err(McpError(-32602, "autoplaylists are read-only".into()));
        }
        let (removed, track_ids) = {
            let pl = lib.playlists.iter_mut().find(|p| p.id == pid).unwrap();
            let before = pl.track_ids.len();
            pl.track_ids.retain(|id| !ids.contains(id));
            (before - pl.track_ids.len(), pl.track_ids.clone())
        };
        let _ = lib.save(&Library::path());
        Ok(json!({"id": pid, "removed": removed, "track_ids": track_ids, "count": track_ids.len()}))
    }

    fn tool_playlist_import(&mut self, args: &Value) -> Result<Value, McpError> {
        let path_str =
            str_arg(args, "path").ok_or_else(|| McpError(-32602, "missing path".into()))?;
        let path = Path::new(&path_str);
        let text = std::fs::read_to_string(path)
            .map_err(|e| McpError(-32000, format!("{}: {e}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported")
            .to_string();
        let mut lib = self.library.lock().unwrap();
        let (name, ids) = match ext.as_str() {
            "m3u" | "m3u8" => {
                let (name, ids) = lib.import_m3u(&text, base);
                (name, ids)
            }
            "pls" => {
                let entries = adv::parse_pls(&text);
                let ids = resolve_import_paths(&mut lib, &entries, base);
                (stem, ids)
            }
            "xspf" => {
                let entries = adv::parse_xspf(&text);
                let ids = resolve_import_paths(&mut lib, &entries, base);
                (xspf_playlist_title(&text).unwrap_or(stem), ids)
            }
            "sgpl" => {
                let doc: Value = serde_json::from_str(&text)
                    .map_err(|e| McpError(-32602, format!("invalid .sgpl JSON: {e}")))?;
                let name = doc
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or(stem);
                let mut ids = Vec::new();
                if let Some(entries) = doc.get("entries").and_then(Value::as_array) {
                    for entry in entries {
                        if let Some(p) = entry.get("path").and_then(Value::as_str) {
                            ids.extend(resolve_import_paths(&mut lib, &[p.to_string()], base));
                        } else if let Some(id) = entry.get("track_id").and_then(Value::as_str)
                            && lib.track_by_id(id).is_some()
                        {
                            ids.push(id.to_string());
                        }
                    }
                }
                (name, ids)
            }
            other => {
                return Err(McpError(
                    -32602,
                    format!("unsupported playlist extension '{other}'"),
                ));
            }
        };
        let pl_id = lib.create_playlist(&name, ids.clone());
        let _ = lib.save(&Library::path());
        Ok(json!({
            "id": pl_id, "name": name, "format": ext,
            "count": ids.len(), "track_ids": ids,
        }))
    }

    fn tool_playlist_export_sgpl(&self, args: &Value) -> Result<Value, McpError> {
        let key = str_arg(args, "id").ok_or_else(|| McpError(-32602, "missing id".into()))?;
        let (name, tracks) = {
            let lib = self.library.lock().unwrap();
            let pl = find_playlist(&lib, &key)?;
            let ids = lib.playlist_track_ids(pl);
            let tracks: Vec<Track> = ids
                .iter()
                .filter_map(|id| lib.track_by_id(id).cloned())
                .collect();
            (pl.name.clone(), tracks)
        };
        let now_ms = crate::library::now_secs() * 1000;
        let entries: Vec<Value> = tracks
            .iter()
            .map(|t| {
                json!({
                    "track_id": t.id,
                    "path": t.path,
                    "title": t.title,
                    "artist": t.artist,
                    "album": t.album,
                    "genre": t.genre,
                    "duration_ms": t.duration_ms,
                    "rating": t.rating,
                    "play_count": t.play_count,
                })
            })
            .collect();
        let doc = json!({
            "format": "sgpl",
            "version": crate::sgpl::SGPL_VERSION,
            "id": format!("sgpl-{}", track_id(&format!("sgpl\0{name}\0{now_ms}"))),
            "name": name,
            "description": "",
            "created_ms": now_ms,
            "modified_ms": now_ms,
            "mixing": {
                "crossfade_secs": 0.0,
                "normalization": false,
                "eq_preset": null,
                "eq_bands": null,
                "master_gain_db": 0.0,
                "playback_rate": 1.0,
                "shuffle_seed": null,
                "repeat_mode": "off",
                "gapless": true,
            },
            "rules": null,
            "entries": entries,
            "includes": [],
            "tags": [],
        });
        let text = serde_json::to_string_pretty(&doc).unwrap_or_default();
        let out_path = str_arg(args, "path");
        if let Some(path) = &out_path {
            let p = Path::new(path);
            if let Some(parent) = p.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| McpError(-32000, e.to_string()))?;
            }
            std::fs::write(p, &text).map_err(|e| McpError(-32000, e.to_string()))?;
        }
        Ok(json!({
            "format": "sgpl", "name": name,
            "count": entries.len(), "text": text, "path": out_path,
        }))
    }

    fn queue_value(&self) -> Value {
        json!({
            "queue": self.queue,
            "queue_pos": self.queue_pos,
            "count": self.queue.len(),
            "current": self.queue.get(self.queue_pos),
            "repeat": self.repeat,
            "shuffle": self.shuffle,
            "status": format!("{:?}", self.audio.status()),
        })
    }

    fn playback_status_value(&self) -> Value {
        json!({
            "status": format!("{:?}", self.audio.status()),
            "position_ms": self.audio.position().as_millis(),
            "duration_ms": self.audio.duration().map(|d| d.as_millis()).unwrap_or(0),
            "now_playing": *self.now_playing.lock().unwrap(),
            "queue_pos": self.queue_pos,
            "queue_len": self.queue.len(),
            "current_track_id": self.queue.get(self.queue_pos),
            "repeat": self.repeat,
            "shuffle": self.shuffle,
        })
    }

    fn play_queue_index(&mut self, index: usize, id: &str) {
        self.queue_pos = index;
        let Some(mut track) = self.library.lock().unwrap().track_by_id(id).cloned() else {
            return;
        };
        track.play_count += 1;
        track.last_played = crate::library::now_secs();
        {
            let mut lib = self.library.lock().unwrap();
            if let Some(t) = lib.track_by_id_mut(id) {
                t.play_count = track.play_count;
                t.last_played = track.last_played;
            }
            let _ = lib.save(&Library::path());
        }
        let _ = self.audio.play(MediaSource::File(track.path.clone()));
        *self.now_playing.lock().unwrap() = NowPlaying {
            track_id: track.id.clone(),
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.display_album().to_string(),
            duration_ms: track.duration_ms,
            playing: true,
            source: "library".into(),
            ..Default::default()
        };
    }

    fn tool_playback_step(&mut self, forward: bool) -> Result<Value, McpError> {
        if self.queue.is_empty() {
            let mut out = self.playback_status_value();
            out["changed"] = json!(false);
            return Ok(out);
        }
        if !forward {
            if self.audio.position() > std::time::Duration::from_secs(3) {
                let _ = self.audio.seek(std::time::Duration::ZERO);
                let mut out = self.playback_status_value();
                out["changed"] = json!(false);
                out["restarted"] = json!(true);
                return Ok(out);
            }
            if self.queue_pos == 0 {
                if self.repeat == "all" {
                    self.queue_pos = self.queue.len() - 1;
                } else {
                    let _ = self.audio.seek(std::time::Duration::ZERO);
                    let mut out = self.playback_status_value();
                    out["changed"] = json!(false);
                    out["restarted"] = json!(true);
                    return Ok(out);
                }
            } else {
                self.queue_pos -= 1;
            }
            let id = self.queue[self.queue_pos].clone();
            self.play_queue_index(self.queue_pos, &id);
            let mut out = self.playback_status_value();
            out["changed"] = json!(true);
            return Ok(out);
        }
        if self.repeat == "one" {
            let id = self.queue[self.queue_pos].clone();
            self.play_queue_index(self.queue_pos, &id);
            let mut out = self.playback_status_value();
            out["changed"] = json!(true);
            out["repeated"] = json!(true);
            return Ok(out);
        }
        if self.queue_pos + 1 < self.queue.len() {
            self.queue_pos += 1;
        } else if self.repeat == "all" || self.shuffle {
            self.queue_pos = 0;
            if self.shuffle {
                shuffle_in_place(&mut self.queue);
            }
        } else {
            self.audio.stop();
            let mut out = self.playback_status_value();
            out["changed"] = json!(false);
            out["ended"] = json!(true);
            return Ok(out);
        }
        let id = self.queue[self.queue_pos].clone();
        self.play_queue_index(self.queue_pos, &id);
        let mut out = self.playback_status_value();
        out["changed"] = json!(true);
        Ok(out)
    }

    fn tool_mixer_analyser(&self) -> Value {
        let analyser = self.audio.analyser();
        json!({
            "bands": analyser.bands().to_vec(),
            "waveform": analyser.waveform(),
            "peak_level": analyser.peak_level(),
            "spectrum_bars": SPECTRUM_BARS,
            "scope_samples": SCOPE_SAMPLES,
            "status": format!("{:?}", self.audio.status()),
        })
    }

    fn settings_value(&self) -> Value {
        let s = self.settings.lock().unwrap();
        json!({
            "theme": s.theme,
            "skin": s.skin,
            "volume": s.volume,
            "shuffle": s.shuffle,
            "repeat": s.repeat,
            "music_folders": s.music_folders,
            "show_lyrics": s.show_lyrics,
            "fetch_art_and_lyrics": s.fetch_art_and_lyrics,
            "organize_pattern": s.organize_pattern,
            "sync_enabled": s.sync_enabled,
            "sync_port": s.sync_port,
            "sync_bind": s.sync_bind,
            "sync_bind_address": s.sync_bind_address(),
            "sync_token": s.sync_token,
            "eq_enabled": s.eq_enabled,
            "eq_bands": s.eq_bands,
            "preamp_db": s.preamp_db,
            "balance": s.balance,
            "crossfade_secs": s.crossfade_secs,
            "normalize": s.normalize,
            "plugin_dirs": s.plugin_dirs,
            "window_w": s.window_w,
            "window_h": s.window_h,
        })
    }

    fn tool_settings_set(&mut self, args: &Value) -> Result<Value, McpError> {
        {
            let mut s = self.settings.lock().unwrap();
            if let Some(theme) = str_arg(args, "theme") {
                if !matches!(theme.as_str(), "system" | "dark" | "light") {
                    return Err(McpError(-32602, format!("unknown theme '{theme}'")));
                }
                s.theme = theme;
            }
            if let Some(skin) = str_arg(args, "skin")
                && !skin.is_empty()
            {
                s.skin = skin;
            }
            if let Some(v) = args.get("fetch_art_and_lyrics").and_then(Value::as_bool) {
                s.fetch_art_and_lyrics = v;
            }
            if let Some(v) = args.get("show_lyrics").and_then(Value::as_bool) {
                s.show_lyrics = v;
            }
            if let Some(pattern) = str_arg(args, "organize_pattern")
                && !pattern.is_empty()
            {
                s.organize_pattern = pattern;
            }
            if let Some(v) = args.get("sync_enabled").and_then(Value::as_bool) {
                s.sync_enabled = v;
            }
            if let Some(port) = int_arg(args, "sync_port").or_else(|| int_arg(args, "port")) {
                if !(1..=65535).contains(&port) {
                    return Err(McpError(-32602, "sync_port must be 1..65535".into()));
                }
                s.sync_port = port as u16;
            }
            if let Some(bind) = str_or(args, "sync_bind", "bind")
                && !bind.is_empty()
            {
                s.sync_bind = bind.to_string();
            }
            if let Some(token) = str_or(args, "sync_token", "token") {
                s.sync_token = token.to_string();
            }
            if s.sync_enabled {
                crate::settings::ensure_sync_token(&mut s);
            }
            if let Some(v) = args.get("shuffle").and_then(Value::as_bool) {
                s.shuffle = v;
                self.shuffle = v;
            }
            if let Some(repeat) = str_arg(args, "repeat") {
                if !matches!(repeat.as_str(), "off" | "all" | "one") {
                    return Err(McpError(-32602, format!("unknown repeat mode '{repeat}'")));
                }
                s.repeat = repeat.clone();
                self.repeat = repeat;
            }
            let _ = s.save(&crate::settings::path_from_env());
        }
        Ok(self.settings_value())
    }

    fn tool_radio_probe(&self, args: &Value) -> Result<Value, McpError> {
        let url = if let Some(id) = str_arg(args, "station_id") {
            self.radio
                .lock()
                .unwrap()
                .station(&id)
                .map(|s| s.url.clone())
                .ok_or_else(|| McpError(-32602, format!("station '{id}' not found")))?
        } else {
            str_arg(args, "url").ok_or_else(|| McpError(-32602, "missing url".into()))?
        };
        let headers = crate::radio::probe_stream_metadata(&url).map_err(|e| McpError(-32000, e))?;
        let metadata: serde_json::Map<String, Value> =
            headers.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        Ok(json!({
            "url": url,
            "metadata": metadata,
            "headers": headers.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
        }))
    }

    fn tool_radio_remove(&mut self, args: &Value) -> Result<Value, McpError> {
        let id = str_arg(args, "station_id")
            .ok_or_else(|| McpError(-32602, "missing station_id".into()))?;
        let mut radio = self.radio.lock().unwrap();
        radio.remove(&id);
        let _ = radio.save(&RadioLibrary::path());
        Ok(json!({
            "removed": id,
            "stations": radio.stations.len(),
            "favorites": radio.favorites,
        }))
    }

    fn tool_podcast_fetch(&self, args: &Value) -> Result<Value, McpError> {
        let url = str_arg(args, "url").ok_or_else(|| McpError(-32602, "missing url".into()))?;
        let feed = crate::podcasts::fetch_feed(&url).map_err(|e| McpError(-32000, e))?;
        Ok(json!({
            "title": feed.title,
            "url": feed.url,
            "count": feed.episodes.len(),
            "episodes": feed.episodes,
        }))
    }

    fn tool_podcast_remove(&mut self, args: &Value) -> Result<Value, McpError> {
        let url = str_arg(args, "url").ok_or_else(|| McpError(-32602, "missing url".into()))?;
        let path = crate::podcasts::feeds_file();
        let mut feeds = crate::podcasts::load_feeds(&path);
        let before = feeds.len();
        feeds.retain(|f| f != &url);
        crate::podcasts::save_feeds(&path, &feeds).map_err(|e| McpError(-32000, e.to_string()))?;
        Ok(json!({
            "removed": url,
            "removed_count": before - feeds.len(),
            "feeds": feeds,
        }))
    }

    fn tool_skin_load(&mut self, args: &Value) -> Result<Value, McpError> {
        let path = str_arg(args, "path").ok_or_else(|| McpError(-32602, "missing path".into()))?;
        let pack = crate::skins::install_skin(Path::new(&path)).map_err(|e| McpError(-32000, e))?;
        let label = pack.palette.name.clone();
        let palette = serde_json::to_value(&pack.palette).unwrap_or(json!({}));
        let source = pack.source.to_string_lossy().into_owned();
        let bitmaps = pack.bitmaps.len();
        let json_text = pack.to_json().unwrap_or_default();
        let _ = std::fs::write(
            crate::paths::config_dir()
                .join("skins")
                .join(format!("{label}.sgskin")),
            json_text,
        );
        {
            let mut s = self.settings.lock().unwrap();
            s.skin = label.clone();
            let _ = s.save(&crate::settings::path_from_env());
        }
        Ok(json!({
            "name": label, "source": source, "bitmaps": bitmaps, "palette": palette,
        }))
    }

    fn tool_skin_palette_get(&self, args: &Value) -> Result<Value, McpError> {
        let pack = if let Some(path) = str_arg(args, "path") {
            Some(crate::skins::SkinPack::load(Path::new(&path)).map_err(|e| McpError(-32000, e))?)
        } else if let Some(name) = str_arg(args, "name") {
            crate::skins::installed_skin_by_name(&name)
                .or_else(|| Some(crate::skins::builtin_pack(&name)))
        } else {
            let name = self.settings.lock().unwrap().skin.clone();
            crate::skins::installed_skin_by_name(&name)
                .or_else(|| Some(crate::skins::builtin_pack(&name)))
        };
        let pack = pack.ok_or_else(|| McpError(-32602, "skin not found".into()))?;
        Ok(serde_json::to_value(&pack.palette).unwrap_or(json!({})))
    }

    fn tool_plugin_load_native(&mut self, args: &Value) -> Result<Value, McpError> {
        let path = str_arg(args, "path").ok_or_else(|| McpError(-32602, "missing path".into()))?;
        let name = self
            .plugins
            .load_native(Path::new(&path))
            .map_err(|e| McpError(-32000, e))?;
        Ok(json!({"loaded": name, "plugins": self.plugins.info()}))
    }

    fn tool_plugin_load_manifests(&mut self, args: &Value) -> Result<Value, McpError> {
        let dir = str_arg(args, "dir").ok_or_else(|| McpError(-32602, "missing dir".into()))?;
        let messages = self.plugins.load_manifests(Path::new(&dir));
        Ok(json!({"dir": dir, "messages": messages, "plugins": self.plugins.info()}))
    }

    fn session_value(&self) -> Value {
        let path = crate::session::path();
        let state = crate::session::load(&path);
        let mut value = serde_json::to_value(&state).unwrap_or(json!({}));
        value["exists"] = json!(path.exists());
        value
    }

    fn tool_session_clear(&self) -> Result<Value, McpError> {
        let path = crate::session::path();
        let existed = path.exists();
        if existed {
            std::fs::remove_file(&path).map_err(|e| McpError(-32000, e.to_string()))?;
        }
        Ok(json!({
            "cleared": true,
            "existed": existed,
            "state": crate::session::SessionState::default(),
        }))
    }

    fn tool_lastfm_status(&self) -> Result<Value, McpError> {
        Ok(lastfm_status_value(&LastFmConfig::load()))
    }

    fn tool_lastfm_configure(&self, args: &Value) -> Result<Value, McpError> {
        let mut cfg = LastFmConfig::load();
        for key in ["api_key", "api_secret", "session_key", "username"] {
            if let Some(value) = args.get(key).and_then(Value::as_str) {
                let value = value.trim().to_string();
                match key {
                    "api_key" => cfg.api_key = value,
                    "api_secret" => cfg.api_secret = value,
                    "session_key" => cfg.session_key = value,
                    _ => cfg.username = value,
                }
            }
        }
        if let Some(enabled) = args.get("enabled").and_then(Value::as_bool) {
            cfg.enabled = enabled;
        }
        cfg.save().map_err(|e| lastfm_err(e, &cfg))?;
        Ok(lastfm_status_value(&cfg))
    }

    fn tool_lastfm_auth_session(&self, args: &Value) -> Result<Value, McpError> {
        let token = str_arg(args, "token")
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| McpError(-32602, "missing token".into()))?;
        let cfg = LastFmConfig::load();
        if cfg.api_key.is_empty() || cfg.api_secret.is_empty() {
            return Err(McpError(
                -32602,
                "Last.fm API key and secret are required; configure them with lastfm_configure"
                    .into(),
            ));
        }
        let response =
            crate::lastfm::auth_get_session(&token, &cfg).map_err(|e| lastfm_err(e, &cfg))?;
        let mut updated = cfg.clone();
        if let Some(session) = response.get("session") {
            if let Some(key) = session.get("key").and_then(Value::as_str) {
                updated.session_key = key.to_string();
            }
            if let Some(name) = session.get("name").and_then(Value::as_str) {
                updated.username = name.to_string();
            }
        }
        if updated.session_key.is_empty() {
            return Err(lastfm_err(
                "Last.fm auth.getSession returned no session key",
                &cfg,
            ));
        }
        updated.save().map_err(|e| lastfm_err(e, &updated))?;
        Ok(lastfm_status_value(&updated))
    }

    fn tool_lastfm_now_playing(&self, args: &Value) -> Result<Value, McpError> {
        let cfg = self.lastfm_enabled_cfg()?;
        let (artist, title, album, duration_ms) = self.lastfm_track_meta(args)?;
        let duration_secs = duration_ms / 1000;
        let response =
            crate::lastfm::update_now_playing(&artist, &title, &album, duration_secs, &cfg)
                .map_err(|e| lastfm_err(e, &cfg))?;
        Ok(json!({
            "now_playing": true,
            "artist": artist,
            "track": title,
            "album": album,
            "duration_secs": duration_secs,
            "response": lastfm_scrub_value(&response, &cfg),
        }))
    }

    fn tool_lastfm_scrobble(&self, args: &Value) -> Result<Value, McpError> {
        let (artist, title, album, mut duration_ms) = self.lastfm_track_meta(args)?;
        if let Some(timestamp) = int_arg(args, "timestamp") {
            if timestamp <= 0 {
                return Err(McpError(
                    -32602,
                    "timestamp must be a positive Unix epoch in seconds".into(),
                ));
            }
            let cfg = self.lastfm_enabled_cfg()?;
            let response = crate::lastfm::scrobble(
                &artist,
                &title,
                &album,
                timestamp,
                duration_ms / 1000,
                &cfg,
            )
            .map_err(|e| lastfm_err(e, &cfg))?;
            return Ok(json!({
                "scrobbled": true,
                "artist": artist,
                "track": title,
                "album": album,
                "timestamp": timestamp,
                "response": lastfm_scrub_value(&response, &cfg),
            }));
        }
        if duration_ms == 0 {
            duration_ms = self
                .audio
                .duration()
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
        }
        let position_ms = int_arg(args, "position_ms")
            .filter(|v| *v >= 0)
            .map(|v| v as u64)
            .or_else(|| {
                int_arg(args, "position")
                    .filter(|v| *v >= 0)
                    .map(|v| (v as u64).saturating_mul(1000))
            })
            .unwrap_or_else(|| self.audio.position().as_millis() as u64);
        let eligible = crate::lastfm::should_scrobble(position_ms, duration_ms);
        let reason = if duration_ms < 30_000 {
            "track is shorter than 30 seconds"
        } else if position_ms.saturating_mul(2) >= duration_ms {
            "played at least half the track duration"
        } else if position_ms >= 240_000 {
            "played at least 240 seconds"
        } else {
            "played less than half the duration and less than 240 seconds"
        };
        Ok(json!({
            "eligible": eligible,
            "reason": reason,
            "position_ms": position_ms,
            "duration_ms": duration_ms,
            "artist": artist,
            "track": title,
            "scrobbled": false,
        }))
    }

    fn tool_lastfm_love(&self, args: &Value, loved: bool) -> Result<Value, McpError> {
        let cfg = self.lastfm_enabled_cfg()?;
        let (artist, title, _, _) = self.lastfm_track_meta(args)?;
        let response = if loved {
            crate::lastfm::love_track(&artist, &title, &cfg)
        } else {
            crate::lastfm::unlove_track(&artist, &title, &cfg)
        }
        .map_err(|e| lastfm_err(e, &cfg))?;
        Ok(json!({
            "loved": loved,
            "artist": artist,
            "track": title,
            "response": lastfm_scrub_value(&response, &cfg),
        }))
    }

    fn tool_lastfm_track_info(&self, args: &Value) -> Result<Value, McpError> {
        let cfg = self.lastfm_api_key_cfg()?;
        let (artist, title, _, _) = self.lastfm_track_meta(args)?;
        let response = crate::lastfm::track_info(&artist, &title, &cfg.api_key)
            .map_err(|e| lastfm_err(e, &cfg))?;
        Ok(lastfm_scrub_value(&response, &cfg))
    }

    fn tool_lastfm_similar(&self, args: &Value) -> Result<Value, McpError> {
        let cfg = self.lastfm_api_key_cfg()?;
        let (artist, title, _, _) = self.lastfm_track_meta(args)?;
        let limit = int_arg(args, "limit").unwrap_or(50).clamp(1, 100) as usize;
        let response = crate::lastfm::similar_tracks(&artist, &title, &cfg.api_key)
            .map_err(|e| lastfm_err(e, &cfg))?;
        let clean = lastfm_scrub_value(&response, &cfg);
        let all_tracks = match clean.pointer("/similartracks/track") {
            Some(Value::Array(items)) => items.clone(),
            Some(item @ Value::Object(_)) => vec![item.clone()],
            _ => Vec::new(),
        };
        let tracks: Vec<Value> = all_tracks.into_iter().take(limit).collect();
        let count = tracks.len();
        Ok(json!({
            "artist": artist,
            "track": title,
            "count": count,
            "tracks": tracks,
            "similartracks": clean.get("similartracks").cloned().unwrap_or(json!({})),
        }))
    }

    fn lastfm_api_key_cfg(&self) -> Result<LastFmConfig, McpError> {
        let cfg = LastFmConfig::load();
        if cfg.api_key.is_empty() {
            return Err(McpError(
                -32602,
                "Last.fm API key is required; configure it with lastfm_configure".into(),
            ));
        }
        Ok(cfg)
    }

    fn lastfm_enabled_cfg(&self) -> Result<LastFmConfig, McpError> {
        let cfg = self.lastfm_api_key_cfg()?;
        if !cfg.enabled {
            return Err(McpError(
                -32602,
                "Last.fm is disabled; enable it with lastfm_configure".into(),
            ));
        }
        if cfg.api_secret.is_empty() || cfg.session_key.is_empty() {
            return Err(McpError(
                -32602,
                "Last.fm API secret and session key are required; see lastfm_auth_session".into(),
            ));
        }
        Ok(cfg)
    }

    fn lastfm_track_meta(&self, args: &Value) -> Result<(String, String, String, u64), McpError> {
        let mut artist = str_arg(args, "artist").unwrap_or_default();
        let mut title = str_arg(args, "title").unwrap_or_default();
        let mut album = str_arg(args, "album").unwrap_or_default();
        let mut duration_ms = int_arg(args, "duration_ms")
            .filter(|v| *v > 0)
            .map(|v| v as u64)
            .unwrap_or_else(|| {
                (int_arg(args, "duration").unwrap_or(0).max(0) as u64).saturating_mul(1000)
            });
        if let Some(id) = str_arg(args, "track_id") {
            let track = self.library.lock().unwrap().track_by_id(&id).cloned();
            if let Some(t) = track {
                if artist.is_empty() {
                    artist = t.artist.clone();
                }
                if title.is_empty() {
                    title = t.title.clone();
                }
                if album.is_empty() {
                    album = t.album.clone();
                }
                if duration_ms == 0 {
                    duration_ms = t.duration_ms;
                }
            }
        }
        if artist.trim().is_empty() || title.trim().is_empty() {
            return Err(McpError(
                -32602,
                "artist and title (or track_id) are required".into(),
            ));
        }
        Ok((artist, title, album, duration_ms))
    }
}

fn lastfm_status_value(cfg: &LastFmConfig) -> Value {
    json!({
        "enabled": cfg.enabled,
        "configured": !cfg.api_key.is_empty() && !cfg.api_secret.is_empty(),
        "authorized": !cfg.session_key.is_empty(),
        "has_api_key": !cfg.api_key.is_empty(),
        "has_api_secret": !cfg.api_secret.is_empty(),
        "has_session_key": !cfg.session_key.is_empty(),
        "username": cfg.username,
        "config_path": crate::lastfm::config_path().to_string_lossy(),
        "scrobble_rules": { "min_duration_secs": 30, "half_duration_or_secs": 240 },
    })
}

fn lastfm_redact(text: &str, cfg: &LastFmConfig) -> String {
    let mut out = text.to_string();
    for secret in [&cfg.api_key, &cfg.api_secret, &cfg.session_key]
        .into_iter()
        .filter(|s| !s.is_empty())
    {
        out = out.replace(secret, "[redacted]");
    }
    out
}

fn lastfm_err(err: impl std::fmt::Display, cfg: &LastFmConfig) -> McpError {
    McpError(-32000, lastfm_redact(&err.to_string(), cfg))
}

fn lastfm_scrub_value(value: &Value, cfg: &LastFmConfig) -> Value {
    match value {
        Value::String(text) => Value::String(lastfm_redact(text, cfg)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| lastfm_scrub_value(item, cfg))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| {
                    !matches!(
                        key.to_ascii_lowercase().as_str(),
                        "api_key" | "api_secret" | "api_sig" | "sk" | "token" | "session_key"
                    )
                })
                .map(|(key, val)| (key.clone(), lastfm_scrub_value(val, cfg)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn stats_for_tracks(tracks: &[&Track], playlists: usize) -> Value {
    let total_ms: u64 = tracks.iter().map(|t| t.duration_ms).sum();
    let mut artists: Vec<(String, usize)> = Vec::new();
    for t in tracks {
        let key = t.display_artist().to_string();
        if let Some(entry) = artists.iter_mut().find(|(a, _)| *a == key) {
            entry.1 += 1;
        } else {
            artists.push((key, 1));
        }
    }
    artists.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut albums = std::collections::BTreeSet::new();
    let mut genres = std::collections::BTreeSet::new();
    for t in tracks {
        albums.insert(t.display_album());
        genres.insert(if t.genre.is_empty() {
            "Unknown genre"
        } else {
            t.genre.as_str()
        });
    }
    json!({
        "tracks": tracks.len(),
        "playlists": playlists,
        "artists": artists.len(),
        "albums": albums.len(),
        "genres": genres.len(),
        "total_duration": format_duration(total_ms),
        "top_artists": artists.into_iter().take(10).collect::<Vec<_>>(),
    })
}

fn xspf_playlist_title(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let end = lower.find("<tracklist").unwrap_or(text.len());
    let head = &text[..end];
    let head_lower = &lower[..end];
    let start = head_lower.find("<title>")? + "<title>".len();
    let stop = head_lower[start..].find("</title>")? + start;
    let title = head[start..stop].trim();
    (!title.is_empty()).then(|| title.to_string())
}

fn resolve_import_paths(lib: &mut Library, entries: &[String], base: &Path) -> Vec<String> {
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() || entry.starts_with('#') {
            continue;
        }
        let p = Path::new(entry);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            base.join(p)
        };
        let key = track_id(&full.to_string_lossy());
        if lib.track_by_id(&key).is_none()
            && crate::library::is_audio_file(&full)
            && let Ok(track) = read_track(&full, None)
        {
            lib.tracks.push(track);
        }
        if lib.track_by_id(&key).is_some() {
            ids.push(key);
        }
    }
    ids
}

fn shuffle_in_place(items: &mut [String]) {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut seed = crate::library::now_secs() ^ (items.len() as u64);
    for i in (1..items.len()).rev() {
        let mut h = DefaultHasher::new();
        seed.hash(&mut h);
        seed = h.finish();
        let j = (seed as usize) % (i + 1);
        items.swap(i, j);
    }
}

fn str_array_arg(args: &Value, key: &str) -> Option<Vec<String>> {
    args.get(key).and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    })
}

fn bool_arg(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn str_or<'a>(args: &'a Value, primary: &str, alias: &str) -> Option<&'a str> {
    args.get(primary)
        .and_then(Value::as_str)
        .or_else(|| args.get(alias).and_then(Value::as_str))
}

/// Resolve a playlist by id or name, borrowing the library lock.
fn find_playlist<'a>(
    lib: &'a Library,
    key: &str,
) -> Result<&'a crate::library::Playlist, McpError> {
    lib.playlists
        .iter()
        .find(|p| p.id == key || p.name == key)
        .ok_or_else(|| McpError(-32602, format!("playlist '{key}' not found")))
}

struct McpError(i32, String);

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn int_arg(args: &Value, key: &str) -> Option<i64> {
    args.get(key)
        .and_then(Value::as_i64)
        .or_else(|| args.get(key).and_then(Value::as_u64).map(|v| v as i64))
        .or_else(|| {
            args.get(key)
                .and_then(Value::as_str)
                .and_then(|s| s.parse().ok())
        })
}
