//! Self-contained ID3v1 / ID3v2.2–2.4 tag parser.
//!
//! Complements `lofty` with direct access to POPM ratings, APIC cover art,
//! USLT lyrics and raw frame data. All offsets and lengths are checked against
//! the input before slicing; malformed tags return `Err` rather than panicking.

use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Id3Tag {
    pub version: (u8, u8),
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub comment: Option<String>,
    pub lyrics: Option<String>,
    pub rating: Option<u8>,
    pub cover: Option<CoverArt>,
    pub frames: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CoverArt {
    pub mime_type: String,
    pub data: Vec<u8>,
}

fn syncsafe(bytes: &[u8]) -> Option<usize> {
    let b: [u8; 4] = bytes.try_into().ok()?;
    if b.iter().any(|x| x & 0x80 != 0) {
        return None;
    }
    Some(
        (usize::from(b[0]) << 21)
            | (usize::from(b[1]) << 14)
            | (usize::from(b[2]) << 7)
            | usize::from(b[3]),
    )
}

fn be_u32(bytes: &[u8]) -> Option<u32> {
    let b: [u8; 4] = bytes.try_into().ok()?;
    Some(u32::from_be_bytes(b))
}

fn decode_text(encoding: u8, bytes: &[u8]) -> String {
    match encoding {
        0 => bytes.iter().map(|&b| b as char).collect(),
        1 => decode_utf16(bytes, true),
        2 => decode_utf16(bytes, false),
        3 => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn decode_utf16(bytes: &[u8], with_bom: bool) -> String {
    let mut data = bytes;
    if with_bom && data.len() >= 2 {
        if data.starts_with(&[0xFF, 0xFE]) {
            data = &data[2..];
            let units: Vec<u16> = data
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            return String::from_utf16_lossy(&units);
        }
        if data.starts_with(&[0xFE, 0xFF]) {
            data = &data[2..];
            let units: Vec<u16> = data
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            return String::from_utf16_lossy(&units);
        }
    }
    let units: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| {
            if with_bom {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn unsync(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == 0xFF && data.get(i + 1) == Some(&0x00) {
            out.push(0xFF);
            i += 2;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}

fn leading_number(s: &str) -> Option<u32> {
    s.split('/')
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()
}

const GENRES: &[&str] = &[
    "Blues",
    "Classic Rock",
    "Country",
    "Dance",
    "Disco",
    "Funk",
    "Grunge",
    "Hip-Hop",
    "Jazz",
    "Metal",
    "New Age",
    "Oldies",
    "Other",
    "Pop",
    "R&B",
    "Rap",
    "Reggae",
    "Rock",
    "Techno",
    "Industrial",
    "Alternative",
    "Ska",
    "Death Metal",
    "Pranks",
    "Soundtrack",
    "Euro-Techno",
    "Ambient",
    "Trip-Hop",
    "Vocal",
    "Jazz+Funk",
    "Fusion",
    "Trance",
    "Classical",
    "Instrumental",
    "Acid",
    "House",
    "Game",
    "Sound Clip",
    "Gospel",
    "Noise",
    "AlternRock",
    "Bass",
    "Soul",
    "Punk",
    "Space",
    "Meditative",
    "Instrumental Pop",
    "Instrumental Rock",
    "Ethnic",
    "Gothic",
    "Darkwave",
    "Techno-Industrial",
    "Electronic",
    "Pop-Folk",
    "Eurodance",
    "Dream",
    "Southern Rock",
    "Comedy",
    "Cult",
    "Gangsta",
    "Top 40",
    "Christian Rap",
    "Pop/Funk",
    "Jungle",
    "Native American",
    "Cabaret",
    "New Wave",
    "Psychadelic",
    "Rave",
    "Showtunes",
    "Trailer",
    "Lo-Fi",
    "Tribal",
    "Acid Punk",
    "Acid Jazz",
    "Polka",
    "Retro",
    "Musical",
    "Rock & Roll",
    "Hard Rock",
];

/// Parse an ID3v2 tag from `bytes` (starting at the "ID3" identifier).
pub fn parse_id3v2(data: &[u8]) -> Result<Id3Tag, String> {
    if data.len() < 10 || &data[..3] != b"ID3" {
        return Err("not an ID3v2 tag".to_string());
    }
    let major = data[3];
    let revision = data[4];
    let flags = data[5];
    if major == 0xFF || revision == 0xFF {
        return Err("invalid ID3v2 version".to_string());
    }
    let size = syncsafe(&data[6..10]).ok_or("invalid syncsafe tag size")?;
    let header = 10usize;
    let end = header.checked_add(size).ok_or("tag size overflow")?;
    if end > data.len() {
        return Err("truncated ID3v2 tag".to_string());
    }
    let mut body = &data[header..end];
    if flags & 0x40 != 0 {
        // Extended header: size is syncsafe in v2.4, big-endian in v2.3.
        let ext_bytes = body.get(..4).ok_or("missing extended header size")?;
        let ext_size = if major >= 4 {
            syncsafe(ext_bytes).ok_or("invalid extended header size")?
        } else {
            be_u32(ext_bytes).ok_or("invalid extended header size")? as usize
        };
        body = body.get(ext_size..).ok_or("extended header exceeds tag")?;
    }
    if flags & 0x10 != 0 {
        // Footer is 10 bytes at the end of the tag body.
        body = body.get(..body.len().saturating_sub(10)).unwrap_or(&[]);
    }
    let mut tag = Id3Tag {
        version: (major, revision),
        ..Default::default()
    };
    let frame_id_len = if major == 2 { 3 } else { 4 };
    let frame_size_len = if major == 2 { 3 } else { 4 };
    let mut pos = 0;
    while pos + frame_id_len + frame_size_len <= body.len() {
        let id_bytes = &body[pos..pos + frame_id_len];
        if id_bytes.iter().all(|&b| b == 0) {
            break;
        }
        let id: String = id_bytes.iter().map(|&b| b as char).collect();
        let size_start = pos + frame_id_len;
        let frame_size = if major == 2 {
            let b = &body[size_start..size_start + 3];
            (usize::from(b[0]) << 16) | (usize::from(b[1]) << 8) | usize::from(b[2])
        } else {
            be_u32(&body[size_start..size_start + 4]).ok_or("invalid frame size")? as usize
        };
        pos = size_start + frame_size_len;
        if major >= 3 && pos + 2 <= body.len() {
            pos += 2; // v2.3/v2.4 frame flags
        }
        let frame_end = pos.checked_add(frame_size).ok_or("frame size overflow")?;
        if frame_end > body.len() {
            break;
        }
        let raw = &body[pos..frame_end];
        let frame = if major >= 4 && flags & 0x02 != 0 {
            unsync(raw)
        } else {
            raw.to_vec()
        };
        apply_frame(&mut tag, &id, &frame);
        pos = frame_end;
    }
    Ok(tag)
}

fn apply_frame(tag: &mut Id3Tag, id: &str, frame: &[u8]) {
    if frame.is_empty() {
        return;
    }
    match id {
        "TIT2" | "TT2" => tag.title = Some(decode_text(frame[0], &frame[1..])),
        "TPE1" | "TP1" => tag.artist = Some(decode_text(frame[0], &frame[1..])),
        "TPE2" | "TP2" => tag.album_artist = Some(decode_text(frame[0], &frame[1..])),
        "TALB" | "TAL" => tag.album = Some(decode_text(frame[0], &frame[1..])),
        "TCON" | "TCO" => {
            let raw = decode_text(frame[0], &frame[1..]);
            tag.genre = Some(expand_genre(&raw));
        }
        "TYER" | "TYE" | "TDRC" | "TDAT" => {
            let raw = decode_text(frame[0], &frame[1..]);
            let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            tag.year = digits.get(..4).and_then(|y| y.parse().ok());
        }
        "TRCK" | "TRK" => tag.track = leading_number(&decode_text(frame[0], &frame[1..])),
        "TPOS" | "TPA" => tag.disc = leading_number(&decode_text(frame[0], &frame[1..])),
        "COMM" | "COM" | "USLT" | "ULT" => {
            if frame.len() >= 4 {
                let text = decode_text(frame[0], &frame[4..])
                    .trim_start_matches('\0')
                    .to_string();
                if id.starts_with("USLT") || id == "ULT" {
                    tag.lyrics = Some(text);
                } else if tag.comment.is_none() {
                    tag.comment = Some(text);
                }
            }
        }
        "POPM" => {
            if let Some(nul) = frame.iter().position(|&b| b == 0)
                && frame.len() > nul + 1
            {
                tag.rating = Some(((frame[nul + 1] as u16 * 5 + 128) / 255) as u8);
            }
        }
        "APIC" | "PIC" => {
            if frame.len() >= 4 {
                let encoding = frame[0];
                let (mime, start) = if id == "APIC" {
                    let end = frame[1..]
                        .iter()
                        .position(|&b| b == 0)
                        .map(|p| p + 1)
                        .unwrap_or(1);
                    (
                        String::from_utf8_lossy(&frame[1..end]).into_owned(),
                        end + 1,
                    )
                } else {
                    let mime = String::from_utf8_lossy(&frame[1..4]).into_owned();
                    (mime, 4)
                };
                if start < frame.len() {
                    // Skip picture type + description (encoding-dependent terminator).
                    let mut p = start + 1;
                    let term = if encoding == 1 || encoding == 2 { 2 } else { 1 };
                    while p + term <= frame.len() && frame[p..p + term].iter().any(|&b| b != 0) {
                        p += 1;
                    }
                    p = (p + term).min(frame.len());
                    if p < frame.len() {
                        tag.cover = Some(CoverArt {
                            mime_type: mime,
                            data: frame[p..].to_vec(),
                        });
                    }
                }
            }
        }
        "TXXX" | "TXX" => {
            if frame.len() >= 2 {
                let parts = frame[1..]
                    .split(|&b| b == 0)
                    .filter(|p| !p.is_empty())
                    .map(|p| decode_text(frame[0], p))
                    .collect::<Vec<_>>();
                if parts.len() >= 2 {
                    tag.frames.insert(parts[0].clone(), parts[1].clone());
                }
            }
        }
        _ => {
            if id.starts_with('T') {
                tag.frames
                    .insert(id.to_string(), decode_text(frame[0], &frame[1..]));
            }
        }
    }
}

fn expand_genre(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix('(')
        && let Some((num, tail)) = rest.split_once(')')
        && let Ok(idx) = num.parse::<usize>()
        && let Some(name) = GENRES.get(idx)
    {
        let tail = tail.trim();
        return if tail.is_empty() {
            (*name).to_string()
        } else {
            format!("{name} {tail}")
        };
    }
    raw.to_string()
}

const V1_GENRES: &[&str] = &GENRES;

/// Parse a 128-byte ID3v1 tag at the end of a file.
pub fn parse_id3v1(data: &[u8]) -> Result<Id3Tag, String> {
    if data.len() < 128 || &data[..3] != b"TAG" {
        return Err("not an ID3v1 tag".to_string());
    }
    let clean = |slice: &[u8]| {
        String::from_utf8_lossy(slice)
            .trim_end_matches(['\0', ' '])
            .trim_start()
            .to_string()
    };
    let title = clean(&data[3..33]);
    let artist = clean(&data[33..63]);
    let album = clean(&data[63..93]);
    let year: String = clean(&data[93..97])
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let comment = clean(&data[97..127]);
    let genre_idx = data[127] as usize;
    Ok(Id3Tag {
        version: (1, 0),
        title: (!title.is_empty()).then_some(title),
        artist: (!artist.is_empty()).then_some(artist),
        album: (!album.is_empty()).then_some(album),
        genre: V1_GENRES.get(genre_idx).map(|s| (*s).to_string()),
        year: year.parse().ok(),
        comment: (!comment.is_empty()).then_some(comment),
        ..Default::default()
    })
}

const HEADER_PROBE_BYTES: usize = 256 * 1024;

/// Read ID3 tags from a file, preferring ID3v2 and falling back to ID3v1.
/// Only the leading 256 KiB and the trailing 128 bytes are read, so scanning
/// large audio files stays O(1) in file size.
pub fn read_file(path: &std::path::Path) -> Result<Id3Tag, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut head = vec![0u8; HEADER_PROBE_BYTES.min(meta.len() as usize)];
    file.read_exact(&mut head)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if head.starts_with(b"ID3") {
        if let Ok(tag) = parse_id3v2(&head) {
            return Ok(tag);
        }
        // A large ID3v2 tag (artwork) may exceed the probe; read its syncsafe size.
        if head.len() >= 10
            && let Some(size) = syncsafe(&head[6..10])
            && size > head.len()
        {
            let total = (10 + size).min(meta.len() as usize);
            if total > head.len() {
                head.resize(total, 0);
                file.seek(SeekFrom::Start(0))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                file.read_exact(&mut head)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                if let Ok(tag) = parse_id3v2(&head) {
                    return Ok(tag);
                }
            }
        }
    }
    if meta.len() >= 128 {
        let mut tail = [0u8; 128];
        file.seek(SeekFrom::End(-128))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.read_exact(&mut tail)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if let Ok(tag) = parse_id3v1(&tail) {
            return Ok(tag);
        }
    }
    Err("no ID3 tag found".to_string())
}
