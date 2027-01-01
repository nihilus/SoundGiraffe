//! Podcast RSS feed fetching, lightweight XML parsing and subscribed feed storage.
//!
//! No extra XML dependencies: the parser handles `<channel>`, `<item>`, `<enclosure>`,
//! `<title>`, `<pubDate>`, `<description>`, `<itunes:duration>`, CDATA sections,
//! XML entities and namespaced elements well enough for ordinary RSS 2.0 feeds.
//! Subscribed feed URLs are stored as a JSON array at
//! `crate::paths::file("podcasts.json")`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const MAX_FEED_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_EPISODE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Episode {
    pub title: String,
    pub url: String,
    pub published: String,
    pub description: String,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub title: String,
    pub url: String,
    pub episodes: Vec<Episode>,
}

/// Persistent podcast refresh timestamp, listened episodes and downloaded paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PodcastState {
    pub last_refresh_ms: u64,
    pub listened: BTreeSet<String>,
    pub downloaded: BTreeMap<String, String>,
}

impl PodcastState {
    /// Path of the podcast state file in the configuration directory.
    pub fn path() -> PathBuf {
        crate::paths::file("podcast_state.json")
    }

    /// Load state from `path`; missing or malformed files yield the default.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default()
    }

    /// Persist state to `path`, creating parent directories as needed.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn load_state(path: &Path) -> Self {
        Self::load(path)
    }

    pub fn save_state(&self, path: &Path) -> std::io::Result<()> {
        self.save(path)
    }

    pub fn mark_listened(&mut self, episode_url: &str, listened: bool) {
        mark_listened(self, episode_url, listened);
    }

    pub fn is_listened(&self, episode_url: &str) -> bool {
        episode_is_listened(self, episode_url)
    }
}

/// Path of the persisted podcast state file.
pub fn state_file() -> PathBuf {
    PodcastState::path()
}

/// Load persisted podcast state from `path`.
pub fn load_state(path: &Path) -> PodcastState {
    PodcastState::load(path)
}

/// Save podcast state to `path`.
pub fn save_state(path: &Path, state: &PodcastState) -> std::io::Result<()> {
    state.save(path)
}

/// Path of the subscribed feeds file in the configuration directory.
pub fn feeds_file() -> PathBuf {
    crate::paths::file("podcasts.json")
}

/// Fetch and parse an RSS podcast feed, bounded to 4 MiB.
pub fn fetch_feed(url: &str) -> Result<Feed, String> {
    let bytes = crate::web::get_bounded(url, MAX_FEED_BYTES)?;
    let xml = String::from_utf8_lossy(&bytes);
    let mut feed = parse_feed(xml.trim_start_matches('\u{feff}'))?;
    if feed.url.is_empty() {
        feed.url = url.to_string();
    }
    Ok(feed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Description,
    PubDate,
    Duration,
    Link,
    Guid,
}

/// Parse an RSS/XML document into a [`Feed`] without making network requests.
pub fn parse_feed(xml: &str) -> Result<Feed, String> {
    let mut feed = Feed::default();
    let mut item: Option<Episode> = None;
    let mut field: Option<Field> = None;
    let mut text = String::new();
    let mut pos = 0;

    while pos < xml.len() {
        let rest = &xml[pos..];
        let Some(lt) = rest.find('<') else {
            append_text(&mut text, field, rest);
            break;
        };
        append_text(&mut text, field, &rest[..lt]);
        let tag_start = pos + lt;
        let after = &xml[tag_start..];

        if let Some(cdata) = after.strip_prefix("<![CDATA[") {
            let Some(end) = cdata.find("]]>") else {
                return Err("unterminated CDATA section".to_string());
            };
            if field.is_some() {
                text.push_str(&cdata[..end]);
            }
            pos = tag_start + 9 + end + 3;
            continue;
        }
        if let Some(rest) = after.strip_prefix("<!--") {
            let Some(end) = rest.find("-->") else {
                return Err("unterminated XML comment".to_string());
            };
            pos = tag_start + 4 + end + 3;
            continue;
        }
        let Some(gt) = after.find('>') else {
            return Err("unterminated XML tag".to_string());
        };
        let raw = &after[1..gt];
        pos = tag_start + gt + 1;
        if raw.starts_with('?') || raw.starts_with('!') {
            continue;
        }

        let closing = raw.starts_with('/');
        let content = if closing { &raw[1..] } else { raw };
        let name_end = content
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(content.len());
        let name = content[..name_end].to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }

        if name == "item" {
            if closing {
                if let Some(ep) = item.take() {
                    if !ep.title.is_empty() || !ep.url.is_empty() {
                        feed.episodes.push(ep);
                    }
                }
            } else {
                if let Some(previous) = item.take()
                    && (!previous.title.is_empty() || !previous.url.is_empty())
                {
                    feed.episodes.push(previous);
                }
                item = Some(Episode::default());
            }
            field = None;
            text.clear();
            continue;
        }

        if let Some(ep) = item.as_mut() {
            if !closing {
                if name == "enclosure" || name == "media:content" {
                    if ep.url.is_empty()
                        && let Some(url) = attr_value(content, "url")
                    {
                        ep.url = decode_entities(&url).trim().to_string();
                    }
                    continue;
                }
                field = match name.as_str() {
                    "title" => Some(Field::Title),
                    "description" | "summary" | "itunes:summary" => Some(Field::Description),
                    "pubdate" | "dc:date" => Some(Field::PubDate),
                    "itunes:duration" | "duration" => Some(Field::Duration),
                    "link" => Some(Field::Link),
                    "guid" => Some(Field::Guid),
                    _ => None,
                };
                text.clear();
            } else if let Some(active) = field.take() {
                let value = text.trim().to_string();
                match active {
                    Field::Title => ep.title = value,
                    Field::Description => ep.description = value,
                    Field::PubDate => ep.published = value,
                    Field::Duration => ep.duration_ms = parse_duration_ms(&value),
                    Field::Link => {
                        if ep.url.is_empty() {
                            ep.url = value;
                        }
                    }
                    Field::Guid => {
                        if ep.url.is_empty()
                            && (value.starts_with("http://") || value.starts_with("https://"))
                        {
                            ep.url = value;
                        }
                    }
                }
                text.clear();
            }
        } else if !closing {
            field = match name.as_str() {
                "title" if feed.title.is_empty() => Some(Field::Title),
                "link" if feed.url.is_empty() => Some(Field::Link),
                _ => None,
            };
            text.clear();
        } else if let Some(active) = field.take() {
            let value = text.trim().to_string();
            match active {
                Field::Title => feed.title = value,
                Field::Link => feed.url = value,
                _ => {}
            }
            text.clear();
        }
    }

    if let Some(ep) = item
        && (!ep.title.is_empty() || !ep.url.is_empty())
    {
        feed.episodes.push(ep);
    }
    Ok(feed)
}

fn append_text(text: &mut String, field: Option<Field>, chunk: &str) {
    if field.is_some() {
        text.push_str(&decode_entities(chunk));
    }
}

fn attr_value(tag: &str, wanted: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(idx) = lower[from..].find(wanted) {
        let start = from + idx;
        let before_ok = start == 0
            || tag.as_bytes()[start - 1].is_ascii_whitespace()
            || tag.as_bytes()[start - 1] == b'/';
        let after = &lower[start + wanted.len()..];
        let boundary_ok = after
            .chars()
            .next()
            .is_none_or(|c| c.is_ascii_whitespace() || c == '=' || c == '/');
        if before_ok && boundary_ok {
            let value = tag[start + wanted.len()..].trim_start();
            if let Some(rest) = value.strip_prefix('=') {
                let rest = rest.trim_start();
                if let Some(quote) = rest.chars().next()
                    && (quote == '"' || quote == '\'')
                {
                    let end = rest[1..].find(quote)?;
                    return Some(rest[1..1 + end].to_string());
                }
                let end = rest
                    .find(|c: char| c.is_ascii_whitespace() || c == '/')
                    .unwrap_or(rest.len());
                return Some(rest[..end].to_string());
            }
        }
        from = start + wanted.len();
    }
    None
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest[1..].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let end = semi + 1;
        let entity = &rest[1..end];
        if entity.len() > 10 || entity.contains(['&', '<', ' ', '\t', '\n', '\r']) {
            out.push('&');
            rest = &rest[1..];
            continue;
        }
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            "nbsp" => out.push('\u{00a0}'),
            _ if entity.starts_with('#') => {
                let code = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| entity[1..].parse::<u32>().ok());
                if let Some(ch) = code.and_then(char::from_u32) {
                    out.push(ch);
                } else {
                    out.push_str(&rest[..end + 1]);
                }
            }
            _ => out.push_str(&rest[..end + 1]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn parse_duration_ms(raw: &str) -> u64 {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    let seconds = match parts.len() {
        1 => parts[0].parse::<f64>().unwrap_or(0.0),
        2 => parts[0].parse::<f64>().unwrap_or(0.0) * 60.0 + parts[1].parse::<f64>().unwrap_or(0.0),
        3 => {
            parts[0].parse::<f64>().unwrap_or(0.0) * 3600.0
                + parts[1].parse::<f64>().unwrap_or(0.0) * 60.0
                + parts[2].parse::<f64>().unwrap_or(0.0)
        }
        _ => 0.0,
    };
    if seconds.is_finite() && seconds > 0.0 {
        (seconds * 1000.0).min(u64::MAX as f64) as u64
    } else {
        0
    }
}

/// Returns true when the persisted last refresh is older than `interval_ms`
/// (or has never run). A zero interval disables automatic refresh.
pub fn refresh_due(url: &str, now_ms: u64, interval_ms: u64) -> bool {
    if url.trim().is_empty() || interval_ms == 0 {
        return false;
    }
    let state = PodcastState::load(&PodcastState::path());
    state.last_refresh_ms == 0 || now_ms.saturating_sub(state.last_refresh_ms) >= interval_ms
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

fn episode_filename(episode: &Episode) -> String {
    let url = episode.url.trim();
    let without_fragment = url.split('#').next().unwrap_or(url);
    let without_query = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);
    let basename = sanitize_filename(without_query.rsplit('/').next().unwrap_or(""));
    if !basename.is_empty() && basename != "." && basename != ".." {
        return basename;
    }
    let title = sanitize_filename(&episode.title);
    if !title.is_empty() {
        return format!("{title}.mp3");
    }
    format!("episode-{}.mp3", crate::library::track_id(url))
}

/// Download an episode into `dir` using a bounded HTTPS/HTTP request (128 MiB).
pub fn download_episode(episode: &Episode, dir: &Path) -> Result<PathBuf, String> {
    let url = episode.url.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(format!(
            "episode URL must use http or https, got: {}",
            episode.url
        ));
    }
    let bytes = crate::web::get_bounded(url, MAX_EPISODE_BYTES)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(episode_filename(episode));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Mark `episode_url` as listened or not listened.
pub fn mark_listened(state: &mut PodcastState, episode_url: &str, listened: bool) {
    if listened {
        state.listened.insert(episode_url.to_string());
    } else {
        state.listened.remove(episode_url);
    }
}

/// Returns whether `episode_url` is marked listened in `state`.
pub fn episode_is_listened(state: &PodcastState, episode_url: &str) -> bool {
    state.listened.contains(episode_url)
}

/// Load subscribed feed URLs from `path`; missing or malformed files yield an empty list.
pub fn load_feeds(path: &Path) -> Vec<String> {
    let Ok(data) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(&data).unwrap_or_default()
}

/// Save subscribed feed URLs as JSON at `path`.
pub fn save_feeds(path: &Path, feeds: &[String]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(feeds)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, json)
}
