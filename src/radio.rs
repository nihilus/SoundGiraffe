//! Web radio: bundled stations, user favourites, Radio Browser directory
//! search and Icecast/Shoutcast stream metadata.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub url: String,
    pub genre: String,
    pub country: String,
    pub bitrate: u32,
    pub codec: String,
    pub homepage: String,
    pub favicon: String,
}

impl Station {
    pub fn new(name: &str, url: &str, genre: &str, country: &str) -> Self {
        Self {
            id: crate::library::track_id(url),
            name: name.to_string(),
            url: url.to_string(),
            genre: genre.to_string(),
            country: country.to_string(),
            bitrate: 0,
            codec: String::new(),
            homepage: String::new(),
            favicon: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RadioLibrary {
    pub stations: Vec<Station>,
    pub favorites: Vec<String>,
}

impl RadioLibrary {
    pub fn path() -> PathBuf {
        crate::paths::file("radio.json")
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(Self::with_defaults)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, json)
    }

    pub fn with_defaults() -> Self {
        let mut stations = default_stations();
        let mut seen = BTreeSet::new();
        stations.retain(|s| seen.insert(s.url.clone()));
        Self {
            favorites: stations.iter().take(4).map(|s| s.id.clone()).collect(),
            stations,
        }
    }

    pub fn add(&mut self, station: Station) {
        if !self.stations.iter().any(|s| s.url == station.url) {
            self.stations.push(station);
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.stations.retain(|s| s.id != id);
        self.favorites.retain(|f| f != id);
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        if self.favorites.iter().any(|f| f == id) {
            self.favorites.retain(|f| f != id);
        } else {
            self.favorites.push(id.to_string());
        }
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|f| f == id)
    }

    pub fn station(&self, id: &str) -> Option<&Station> {
        self.stations.iter().find(|s| s.id == id)
    }
}

pub fn default_stations() -> Vec<Station> {
    vec![
        Station::new(
            "SomaFM Groove Salad",
            "https://ice1.somafm.com/groovesalad-128-mp3",
            "Ambient / Downtempo",
            "US",
        ),
        Station::new(
            "SomaFM Drone Zone",
            "https://ice1.somafm.com/dronezone-128-mp3",
            "Ambient",
            "US",
        ),
        Station::new(
            "SomaFM Indie Pop Rocks",
            "https://ice1.somafm.com/indiepop-128-mp3",
            "Indie Pop",
            "US",
        ),
        Station::new(
            "Radio Paradise",
            "https://stream.radioparadise.com/mp3-192",
            "Eclectic Rock",
            "US",
        ),
        Station::new(
            "Radio Paradise Mellow",
            "https://stream.radioparadise.com/mellow-192",
            "Mellow",
            "US",
        ),
        Station::new(
            "Jazz24 (KNKX)",
            "https://live.wostreaming.net/direct/knkx-jazz24-ibc1",
            "Jazz",
            "US",
        ),
        Station::new(
            "BBC Radio 6 Music",
            "https://stream.live.vc.bbcmedia.co.uk/bbc_6music",
            "Alternative",
            "GB",
        ),
        Station::new(
            "FIP",
            "https://icecast.radiofrance.fr/fip-midfi.mp3",
            "Eclectic",
            "FR",
        ),
        Station::new(
            "NTS Radio 1",
            "https://stream-relay-geo.ntslive.net/stream",
            "Eclectic",
            "GB",
        ),
        Station::new(
            "Classic FM",
            "https://stream-media.creativez.co.uk/classicfm/classicfmmp3",
            "Classical",
            "GB",
        ),
    ]
}

/// Radio Browser API mirrors tried in order for directory searches.
pub const MIRRORS: &[&str] = &[
    "https://de1.api.radio-browser.info",
    "https://de2.api.radio-browser.info",
    "https://at1.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
];

/// Build a Radio Browser search URL for one mirror.
pub fn directory_search_url(
    base: &str,
    name: &str,
    tag: &str,
    country: &str,
    limit: usize,
    offset: usize,
) -> String {
    let mut query = vec![
        "hidebroken=true".to_string(),
        "order=votes".to_string(),
        "reverse=true".to_string(),
        format!("limit={}", limit.clamp(1, 100)),
        format!("offset={offset}"),
    ];
    if !name.trim().is_empty() {
        query.push(format!("name={}", crate::web::url_encode(name.trim())));
    }
    if !tag.trim().is_empty() {
        query.push(format!("tag={}", crate::web::url_encode(tag.trim())));
    }
    if !country.trim().is_empty() {
        query.push(format!(
            "countrycode={}",
            crate::web::url_encode(country.trim())
        ));
    }
    format!(
        "{}/json/stations/search?{}",
        base.trim_end_matches('/'),
        query.join("&")
    )
}

fn parse_directory_response(value: &serde_json::Value) -> Result<Vec<Station>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "unexpected Radio Browser response".to_string())?;
    Ok(items.iter().map(station_from_json).collect())
}

/// Search the Radio Browser directory by name, tag/genre and country code,
/// paging with `limit` and `offset`. Mirrors are tried once each in order until
/// one returns a valid station list.
pub fn search_directory_page(
    name: &str,
    tag: &str,
    country: &str,
    limit: usize,
    offset: usize,
) -> Result<Vec<Station>, String> {
    let mut last_error = String::new();
    for mirror in MIRRORS {
        let url = directory_search_url(mirror, name, tag, country, limit, offset);
        match crate::web::get_json_bounded(&url, 4 * 1024 * 1024) {
            Ok(value) => match parse_directory_response(&value) {
                Ok(stations) => return Ok(stations),
                Err(err) => last_error = format!("{mirror}: {err}"),
            },
            Err(err) => last_error = err,
        }
    }
    if last_error.is_empty() {
        Err("no Radio Browser mirrors configured".to_string())
    } else {
        Err(last_error)
    }
}

/// Search the Radio Browser directory by name, tag/genre and country code.
pub fn search_directory(
    name: &str,
    tag: &str,
    country: &str,
    limit: usize,
) -> Result<Vec<Station>, String> {
    search_directory_page(name, tag, country, limit, 0)
}

pub fn station_from_json(v: &serde_json::Value) -> Station {
    let str_field = |key: &str| {
        v.get(key)
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string()
    };
    let url = {
        let resolved = str_field("url_resolved");
        if resolved.is_empty() {
            str_field("url")
        } else {
            resolved
        }
    };
    let mut s = Station::new(
        &str_field("name"),
        &url,
        &str_field("tags"),
        &str_field("country"),
    );
    s.bitrate = v.get("bitrate").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    s.codec = str_field("codec");
    s.homepage = str_field("homepage");
    s.favicon = str_field("favicon");
    s
}

/// Probe an Icecast/Shoutcast stream for `icy-name`, `icy-description` and
/// `icy-genre` headers without reading the audio body.
pub fn probe_stream_metadata(url: &str) -> Result<Vec<(String, String)>, String> {
    let response = crate::web::agent()
        .get(url)
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    let mut out = Vec::new();
    for (name, value) in response.headers() {
        let key = name.as_str().to_ascii_lowercase();
        if matches!(
            key.as_str(),
            "icy-name" | "icy-description" | "icy-genre" | "icy-br" | "content-type"
        ) {
            out.push((key, value.to_str().unwrap_or("").to_string()));
        }
    }
    // Some servers only send ICY headers when Icy-MetaData: 1 is requested.
    if out.is_empty() {
        let response = crate::web::agent()
            .get(url)
            .header("Icy-MetaData", "1")
            .call()
            .map_err(|e| format!("{url}: {e}"))?;
        for (name, value) in response.headers() {
            let key = name.as_str().to_ascii_lowercase();
            if key.starts_with("icy-") {
                out.push((key, value.to_str().unwrap_or("").to_string()));
            }
        }
        let _ = response
            .into_body()
            .into_reader()
            .take(64)
            .read_to_end(&mut Vec::new());
    }
    out.sort();
    Ok(out)
}

/// Convert a PLS playlist into station URLs, or return the URL unchanged.
pub fn resolve_playlist_url(url: &str) -> Result<String, String> {
    if !url.to_ascii_lowercase().contains(".pls") {
        return Ok(url.to_string());
    }
    let bytes = crate::web::get_bounded(url, 256 * 1024)?;
    let text = String::from_utf8_lossy(&bytes);
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("File1=") {
            let target = rest.trim();
            if let Some(base) = url.rsplit_once('/').map(|(b, _)| b)
                && !target.starts_with("http")
            {
                return Ok(format!("{base}/{target}"));
            }
            return Ok(target.to_string());
        }
    }
    Err("PLS playlist contains no File1 entry".to_string())
}
