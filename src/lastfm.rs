//! Last.fm API client for now-playing updates, scrobbling, loved tracks and
//! track metadata, over the shared bounded rustls/ring HTTPS agent.

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Display;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

const API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;
const MIN_SCROBBLE_DURATION_MS: u64 = 30_000;
const FOUR_MINUTES_MS: u64 = 240_000;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct LastFmConfig {
    pub api_key: String,
    pub api_secret: String,
    pub session_key: String,
    pub username: String,
    pub enabled: bool,
}

pub fn config_path() -> PathBuf {
    crate::paths::file("lastfm.json")
}

impl LastFmConfig {
    pub fn load() -> Self {
        std::fs::read_to_string(config_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(&path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        file.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Last.fm API signature: sorted `key + value` pairs followed by the shared
/// secret, hashed with MD5 and rendered as lowercase hex.
pub fn api_signature(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut raw = String::new();
    for (key, value) in params {
        raw.push_str(key);
        raw.push_str(value);
    }
    raw.push_str(secret);
    format!("{:x}", Md5::digest(raw.as_bytes()))
}

/// Encode parameters as an `application/x-www-form-urlencoded` body in key order.
pub fn form_encode(params: &BTreeMap<String, String>) -> String {
    params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                crate::web::url_encode(key),
                crate::web::url_encode(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn parse_response(bytes: &[u8]) -> Result<Value, String> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid Last.fm JSON: {e}"))?;
    if let Some(error) = value.get("error") {
        let code = error
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| error.as_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string());
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("request failed");
        return Err(format!("Last.fm error {code}: {message}"));
    }
    Ok(value)
}

fn post_form(params: &BTreeMap<String, String>) -> Result<Value, String> {
    let body = form_encode(params);
    let response = crate::web::agent()
        .post(API_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body)
        .map_err(|e| format!("Last.fm request failed: {e}"))?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Last.fm response failed: {e}"))?;
    if bytes.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(format!(
            "Last.fm response exceeds {MAX_RESPONSE_BYTES} bytes"
        ));
    }
    parse_response(&bytes)
}

/// Send a signed POST request; `params` are merged with `method`, `api_key`,
/// `format`, `sk` and `api_sig`.
pub fn signed_request(
    method: &str,
    params: &BTreeMap<String, String>,
    cfg: &LastFmConfig,
) -> Result<Value, String> {
    if cfg.api_key.is_empty() || cfg.api_secret.is_empty() {
        return Err("Last.fm API key and secret are required".to_string());
    }
    if cfg.session_key.is_empty() {
        return Err("Last.fm session key is required".to_string());
    }
    let mut body = params.clone();
    body.insert("method".into(), method.into());
    body.insert("api_key".into(), cfg.api_key.clone());
    body.insert("format".into(), "json".into());
    body.insert("sk".into(), cfg.session_key.clone());
    let sig = api_signature(&body, &cfg.api_secret);
    body.insert("api_sig".into(), sig);
    post_form(&body)
}

fn unsigned_request(
    method: &str,
    params: &BTreeMap<String, String>,
    api_key: &str,
) -> Result<Value, String> {
    if api_key.is_empty() {
        return Err("Last.fm API key is required".to_string());
    }
    let mut body = params.clone();
    body.insert("method".into(), method.into());
    body.insert("api_key".into(), api_key.into());
    body.insert("format".into(), "json".into());
    post_form(&body)
}

fn require_track(artist: &str, title: &str) -> Result<(), String> {
    if artist.trim().is_empty() || title.trim().is_empty() {
        return Err("artist and track title are required".to_string());
    }
    Ok(())
}

pub fn update_now_playing(
    artist: &str,
    title: &str,
    album: &str,
    duration_secs: impl Display,
    cfg: &LastFmConfig,
) -> Result<Value, String> {
    require_track(artist, title)?;
    let mut params = BTreeMap::new();
    params.insert("artist".into(), artist.into());
    params.insert("track".into(), title.into());
    if !album.is_empty() {
        params.insert("album".into(), album.into());
    }
    let duration = duration_secs.to_string();
    if duration != "0" {
        params.insert("duration".into(), duration);
    }
    signed_request("track.updateNowPlaying", &params, cfg)
}

pub fn scrobble(
    artist: &str,
    title: &str,
    album: &str,
    timestamp_secs: impl Display,
    duration_secs: impl Display,
    cfg: &LastFmConfig,
) -> Result<Value, String> {
    require_track(artist, title)?;
    let mut params = BTreeMap::new();
    params.insert("artist".into(), artist.into());
    params.insert("track".into(), title.into());
    params.insert("timestamp".into(), timestamp_secs.to_string());
    if !album.is_empty() {
        params.insert("album".into(), album.into());
    }
    let duration = duration_secs.to_string();
    if duration != "0" {
        params.insert("duration".into(), duration);
    }
    signed_request("track.scrobble", &params, cfg)
}

pub fn love_track(artist: &str, title: &str, cfg: &LastFmConfig) -> Result<Value, String> {
    require_track(artist, title)?;
    let mut params = BTreeMap::new();
    params.insert("artist".into(), artist.into());
    params.insert("track".into(), title.into());
    signed_request("track.love", &params, cfg)
}

pub fn unlove_track(artist: &str, title: &str, cfg: &LastFmConfig) -> Result<Value, String> {
    require_track(artist, title)?;
    let mut params = BTreeMap::new();
    params.insert("artist".into(), artist.into());
    params.insert("track".into(), title.into());
    signed_request("track.unlove", &params, cfg)
}

pub fn track_info(artist: &str, title: &str, api_key: &str) -> Result<Value, String> {
    require_track(artist, title)?;
    let mut params = BTreeMap::new();
    params.insert("artist".into(), artist.into());
    params.insert("track".into(), title.into());
    unsigned_request("track.getInfo", &params, api_key)
}

pub fn similar_tracks(artist: &str, title: &str, api_key: &str) -> Result<Value, String> {
    require_track(artist, title)?;
    let mut params = BTreeMap::new();
    params.insert("artist".into(), artist.into());
    params.insert("track".into(), title.into());
    unsigned_request("track.getSimilar", &params, api_key)
}

/// Exchange an auth token for a session key; `auth.getSession` is signed with
/// the secret but takes a `token`, never an `sk`.
pub fn auth_get_session(auth_token: &str, cfg: &LastFmConfig) -> Result<Value, String> {
    if cfg.api_key.is_empty() || cfg.api_secret.is_empty() {
        return Err("Last.fm API key and secret are required".to_string());
    }
    if auth_token.is_empty() {
        return Err("Last.fm auth token is required".to_string());
    }
    let mut body = BTreeMap::new();
    body.insert("method".into(), "auth.getSession".into());
    body.insert("api_key".into(), cfg.api_key.clone());
    body.insert("format".into(), "json".into());
    body.insert("token".into(), auth_token.into());
    let sig = api_signature(&body, &cfg.api_secret);
    body.insert("api_sig".into(), sig);
    post_form(&body)
}

/// Last.fm scrobble threshold: the track must be at least 30 seconds long and
/// played for at least half its duration or four minutes, whichever is earlier.
pub fn should_scrobble(position_ms: u64, duration_ms: u64) -> bool {
    duration_ms >= MIN_SCROBBLE_DURATION_MS
        && (position_ms.saturating_mul(2) >= duration_ms || position_ms >= FOUR_MINUTES_MS)
}
