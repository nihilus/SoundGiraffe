//! Audio container and codec registry: MP3, Ogg (Vorbis/Opus/FLAC),
//! FLAC, AAC (ADTS/M4A), WAV, AIFF, WMA and MP2.
//!
//! `lofty` reads tags for every format here; `rodio` (symphonia backends)
//! decodes MP3, Ogg Vorbis/Opus, FLAC, AAC/M4A and WAV.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub extension: &'static str,
    pub name: &'static str,
    pub codec: &'static str,
    pub container: &'static str,
    pub playable: bool,
    pub tag_readable: bool,
}

pub const FORMATS: &[AudioFormat] = &[
    AudioFormat {
        extension: "mp3",
        name: "MP3",
        codec: "MPEG-1/2 Layer III",
        container: "MP3 / ID3v1/v2",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "ogg",
        name: "Ogg Vorbis",
        codec: "Vorbis",
        container: "Ogg",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "oga",
        name: "Ogg Audio",
        codec: "Vorbis",
        container: "Ogg",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "opus",
        name: "Ogg Opus",
        codec: "Opus",
        container: "Ogg",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "flac",
        name: "FLAC",
        codec: "FLAC",
        container: "FLAC / Ogg FLAC",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "m4a",
        name: "AAC (M4A)",
        codec: "AAC-LC",
        container: "ISO BMFF / MP4",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "mp4",
        name: "AAC (MP4)",
        codec: "AAC-LC",
        container: "ISO BMFF / MP4",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "aac",
        name: "AAC (ADTS)",
        codec: "AAC-LC",
        container: "ADTS",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "wav",
        name: "WAV",
        codec: "PCM / ADPCM",
        container: "RIFF",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "aiff",
        name: "AIFF",
        codec: "PCM",
        container: "IFF",
        playable: true,
        tag_readable: true,
    },
    AudioFormat {
        extension: "wma",
        name: "WMA",
        codec: "Windows Media Audio",
        container: "ASF",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "mp2",
        name: "MP2",
        codec: "MPEG Layer II",
        container: "MP3 / ID3",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "wv",
        name: "WavPack",
        codec: "WavPack",
        container: "WavPack",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "ape",
        name: "Monkey's Audio",
        codec: "APE",
        container: "MAC",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "mpc",
        name: "Musepack",
        codec: "SV7/SV8",
        container: "MPC",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "dsf",
        name: "DSD",
        codec: "DSD64/128",
        container: "DSF",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "ac3",
        name: "Dolby Digital",
        codec: "AC-3",
        container: "AC3",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "amr",
        name: "AMR",
        codec: "AMR-NB/WB",
        container: "AMR",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "caf",
        name: "Core Audio",
        codec: "PCM / AAC",
        container: "CAF",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "spx",
        name: "Speex",
        codec: "Speex",
        container: "Ogg",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "tak",
        name: "TAK",
        codec: "TAK",
        container: "TAK",
        playable: false,
        tag_readable: true,
    },
    AudioFormat {
        extension: "mod",
        name: "Module",
        codec: "ProTracker / FastTracker",
        container: "MOD",
        playable: false,
        tag_readable: false,
    },
    AudioFormat {
        extension: "xm",
        name: "Extended Module",
        codec: "FastTracker 2",
        container: "XM",
        playable: false,
        tag_readable: false,
    },
    AudioFormat {
        extension: "it",
        name: "Impulse Tracker",
        codec: "IT",
        container: "IT",
        playable: false,
        tag_readable: false,
    },
    AudioFormat {
        extension: "s3m",
        name: "Scream Tracker 3",
        codec: "S3M",
        container: "S3M",
        playable: false,
        tag_readable: false,
    },
    AudioFormat {
        extension: "mid",
        name: "MIDI",
        codec: "SMF",
        container: "MID",
        playable: false,
        tag_readable: false,
    },
    AudioFormat {
        extension: "midi",
        name: "MIDI",
        codec: "SMF",
        container: "MID",
        playable: false,
        tag_readable: false,
    },
];

pub fn by_extension(ext: &str) -> Option<&'static AudioFormat> {
    let ext = ext.trim_start_matches('.');
    FORMATS
        .iter()
        .find(|f| f.extension.eq_ignore_ascii_case(ext))
}

pub fn for_path(path: &std::path::Path) -> Option<&'static AudioFormat> {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(by_extension)
}

/// Extension list for file dialogs.
pub fn extensions() -> Vec<&'static str> {
    FORMATS.iter().map(|f| f.extension).collect()
}
