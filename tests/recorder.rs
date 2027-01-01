mod common;

use common::Sandbox;
use rodio::{Decoder, Source};
use soundgiraffe::recorder::{
    PcmBitDepth, RecordFormat, RecorderConfig, Recording, WavCompression, decode_adpcm_block,
    decode_au, decode_wav, decode_wav_compressed, encode_audio, encode_audio_with_depth,
    encode_wav, encode_wav_compressed, is_valid_magic, write_audio, write_audio_with_depth,
    write_wav, write_wav_compressed,
};
use std::fs;
use std::io::{BufReader, Cursor};

const WAV_HEADER_BYTES: usize = 44;
const AU_HEADER_BYTES: usize = 24;

fn le_u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn le_u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn be_u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn ffmpeg_available() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok()
}

fn pcm16(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    let clamped = sample.clamp(-1.0, 1.0);
    (if clamped < 0.0 {
        clamped * 32768.0
    } else {
        clamped * 32767.0
    })
    .round() as i16
}

fn pcm24(sample: f32) -> i32 {
    if !sample.is_finite() {
        return 0;
    }
    let clamped = sample.clamp(-1.0, 1.0);
    (if clamped < 0.0 {
        clamped * 8_388_608.0
    } else {
        clamped * 8_388_607.0
    })
    .round() as i32
}

fn rms_error(expected: &[f32], actual: &[f32]) -> f32 {
    let n = expected.len().min(actual.len());
    assert!(n > 0);
    (expected[..n]
        .iter()
        .zip(actual[..n].iter())
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        / n as f32)
        .sqrt()
}

#[test]
fn config_defaults_and_recording_helpers() {
    let _sb = Sandbox::new("config-defaults");
    let cfg = RecorderConfig::default();
    assert_eq!(cfg.max_seconds, 600);
    assert_eq!(cfg.sample_rate, 44_100);
    assert_eq!(cfg.channels, 2);
    assert_eq!(cfg.format, RecordFormat::Wav);
    assert_eq!(cfg.bit_depth, PcmBitDepth::Sixteen);

    let rec = Recording {
        samples: vec![-0.75, 0.5, 0.25, -1.0, 0.0, 0.0],
        sample_rate: 1000,
        channels: 2,
    };
    assert_eq!(rec.duration_ms(), 3);
    assert_eq!(rec.peak(), 1.0);

    let one_second = Recording {
        samples: vec![0.0f32; 2000],
        sample_rate: 1000,
        channels: 2,
    };
    assert_eq!(one_second.duration_ms(), 1000);
    assert_eq!(one_second.peak(), 0.0);

    let base = Recording {
        samples: vec![],
        sample_rate: 0,
        channels: 0,
    };
    assert_eq!(base.duration_ms(), 0);
    assert_eq!(base.peak(), 0.0);
}

#[test]
fn format_and_bit_depth_metadata() {
    let _sb = Sandbox::new("format-metadata");
    assert_eq!(PcmBitDepth::default(), PcmBitDepth::Sixteen);
    assert_eq!(PcmBitDepth::Sixteen.wav_bit_depth(), 16);
    assert_eq!(PcmBitDepth::TwentyFour.wav_bit_depth(), 24);
    assert_eq!(PcmBitDepth::Sixteen.au_encoding(), 3);
    assert_eq!(PcmBitDepth::TwentyFour.au_encoding(), 4);

    assert_eq!(RecordFormat::default(), RecordFormat::Wav);
    assert_eq!(
        RecordFormat::ALL,
        [
            RecordFormat::Wav,
            RecordFormat::Au,
            RecordFormat::Ogg,
            RecordFormat::Mp3,
            RecordFormat::Aac,
            RecordFormat::Flac
        ]
    );
    for (format, ext, mime, compressed) in [
        (RecordFormat::Wav, "wav", "audio/wav", false),
        (RecordFormat::Au, "au", "audio/basic", false),
        (RecordFormat::Ogg, "ogg", "audio/ogg", true),
        (RecordFormat::Mp3, "mp3", "audio/mpeg", true),
        (RecordFormat::Aac, "aac", "audio/aac", true),
        (RecordFormat::Flac, "flac", "audio/flac", true),
    ] {
        assert_eq!(format.extension(), ext);
        assert_eq!(format.mime_type(), mime);
        assert_eq!(format.is_compressed(), compressed);
        assert_eq!(RecordFormat::from_extension(ext), Some(format));
        assert_eq!(
            RecordFormat::from_extension(&format!(".{ext}")),
            Some(format)
        );
        assert_eq!(
            RecordFormat::from_extension(&ext.to_ascii_uppercase()),
            Some(format)
        );
    }
    assert_eq!(
        RecordFormat::from_extension("wave"),
        Some(RecordFormat::Wav)
    );
    assert_eq!(RecordFormat::from_extension("snd"), Some(RecordFormat::Au));
    assert_eq!(RecordFormat::from_extension("oga"), Some(RecordFormat::Ogg));
    assert_eq!(RecordFormat::from_extension("wma"), None);
    assert_eq!(RecordFormat::from_extension(""), None);

    let cfg = RecorderConfig {
        format: RecordFormat::Flac,
        bit_depth: PcmBitDepth::TwentyFour,
        ..Default::default()
    };
    assert_eq!(cfg.format, RecordFormat::Flac);
    assert_eq!(cfg.bit_depth, PcmBitDepth::TwentyFour);
    assert_eq!(cfg.max_seconds, 600);
    assert_eq!(cfg.sample_rate, 44_100);
    assert_eq!(cfg.channels, 2);
}

#[test]
fn wav_header_is_valid_16_bit_pcm() {
    let _sb = Sandbox::new("wav-16");
    let samples: Vec<f32> = vec![-1.0, 1.0, 0.0, -0.5, 0.5, 0.25];
    let wav = encode_wav(&samples, 2, 44_100).expect("encode stereo WAV");
    assert_eq!(wav.len(), WAV_HEADER_BYTES + samples.len() * 2);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(le_u32_at(&wav, 4), (wav.len() - 8) as u32);
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[12..16], b"fmt ");
    assert_eq!(le_u32_at(&wav, 16), 16);
    assert_eq!(le_u16_at(&wav, 20), 1);
    assert_eq!(le_u16_at(&wav, 22), 2);
    assert_eq!(le_u32_at(&wav, 24), 44_100);
    assert_eq!(le_u32_at(&wav, 28), 44_100 * 2 * 2);
    assert_eq!(le_u16_at(&wav, 32), 4);
    assert_eq!(le_u16_at(&wav, 34), 16);
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(le_u32_at(&wav, 40), (samples.len() * 2) as u32);
    assert!(is_valid_magic(&wav, RecordFormat::Wav));

    let pcm: Vec<i16> = (0..samples.len())
        .map(|i| le_u16_at(&wav, WAV_HEADER_BYTES + i * 2) as i16)
        .collect();
    assert_eq!(pcm, vec![-32768, 32767, 0, -16384, 16384, 8192]);

    let (decoded, channels, rate) = decode_wav(&wav).expect("decode WAV");
    assert_eq!((channels, rate), (2, 44_100));
    assert_eq!(decoded.len(), samples.len());
    assert!(rms_error(&samples, &decoded) < 1.0 / 32768.0);
}

#[test]
fn wav_roundtrip_decodes_with_rodio() {
    let _sb = Sandbox::new("wav-decode");
    let sample_rate = 8_000;
    let samples: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.07).sin() * 0.8).collect();
    let wav = encode_wav(&samples, 1, sample_rate).expect("encode mono WAV");

    let decoder = Decoder::new(BufReader::new(Cursor::new(wav))).expect("decode WAV");
    assert_eq!(decoder.channels().get(), 1);
    assert_eq!(decoder.sample_rate().get(), sample_rate);
    let decoded: Vec<f32> = decoder.collect();
    assert_eq!(decoded.len(), samples.len());
    for (expected, actual) in samples.iter().zip(decoded.iter()) {
        assert!(
            (expected - actual).abs() < 1.0 / 16384.0,
            "expected {expected}, decoded {actual}"
        );
    }
}

#[test]
fn au_header_is_valid_16_bit_pcm_and_roundtrip() {
    let _sb = Sandbox::new("au-16");
    let samples: Vec<f32> = vec![-1.0, 1.0, 0.0, -0.5, 0.5, 0.25];
    let au = encode_audio(&samples, 2, 22_050, RecordFormat::Au).expect("encode AU");
    assert_eq!(au.len(), AU_HEADER_BYTES + samples.len() * 2);
    assert_eq!(be_u32_at(&au, 0), 0x1ADF_BEA7);
    assert_eq!(&au[0..4], &0x1ADF_BEA7u32.to_be_bytes());
    assert_eq!(be_u32_at(&au, 4), 24);
    assert_eq!(be_u32_at(&au, 8), (samples.len() * 2) as u32);
    assert_eq!(be_u32_at(&au, 12), 3);
    assert_eq!(be_u32_at(&au, 16), 22_050);
    assert_eq!(be_u32_at(&au, 20), 2);
    assert!(is_valid_magic(&au, RecordFormat::Au));

    let pcm: Vec<i16> = (0..samples.len())
        .map(|i| i16::from_be_bytes([au[AU_HEADER_BYTES + i * 2], au[AU_HEADER_BYTES + i * 2 + 1]]))
        .collect();
    assert_eq!(pcm, vec![-32768, 32767, 0, -16384, 16384, 8192]);

    let (decoded, channels, rate) = decode_au(&au).expect("decode AU");
    assert_eq!((channels, rate), (2, 22_050));
    assert_eq!(decoded.len(), samples.len());
    assert!(rms_error(&samples, &decoded) < 1.0 / 32768.0);
}

#[test]
fn wav_24_bit_header_exact_bytes_and_roundtrip() {
    let _sb = Sandbox::new("wav-24");
    let samples: Vec<f32> = vec![-1.0, -0.5, 0.0, 0.5, 1.0, -0.25];
    let wav = encode_audio_with_depth(
        &samples,
        2,
        48_000,
        RecordFormat::Wav,
        PcmBitDepth::TwentyFour,
    )
    .expect("encode 24-bit stereo WAV");
    assert_eq!(wav.len(), WAV_HEADER_BYTES + samples.len() * 3);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(le_u32_at(&wav, 4), (wav.len() - 8) as u32);
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[12..16], b"fmt ");
    assert_eq!(le_u32_at(&wav, 16), 16);
    assert_eq!(le_u16_at(&wav, 20), 1);
    assert_eq!(le_u16_at(&wav, 22), 2);
    assert_eq!(le_u32_at(&wav, 24), 48_000);
    assert_eq!(le_u32_at(&wav, 28), 48_000 * 2 * 3);
    assert_eq!(le_u16_at(&wav, 32), 6);
    assert_eq!(le_u16_at(&wav, 34), 24);
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(le_u32_at(&wav, 40), (samples.len() * 3) as u32);

    let data = &wav[WAV_HEADER_BYTES..];
    assert_eq!(&data[0..3], &[0x00, 0x00, 0x80]);
    assert_eq!(&data[6..9], &[0x00, 0x00, 0x00]);
    assert_eq!(&data[12..15], &[0xFF, 0xFF, 0x7F]);
    for (i, &sample) in samples.iter().enumerate() {
        assert_eq!(
            &data[i * 3..i * 3 + 3],
            &pcm24(sample).to_le_bytes()[..3],
            "sample {i} ({sample})"
        );
    }

    let (decoded, channels, rate) = decode_wav(&wav).expect("decode 24-bit WAV");
    assert_eq!((channels, rate), (2, 48_000));
    assert_eq!(decoded.len(), samples.len());
    assert!(rms_error(&samples, &decoded) < 1.0 / 8_388_608.0);
    assert_eq!(decoded[0], -1.0);
    assert_eq!(decoded[2], 0.0);
}

#[test]
fn au_24_bit_header_exact_bytes_and_roundtrip() {
    let _sb = Sandbox::new("au-24");
    let samples: Vec<f32> = vec![-1.0, -0.5, 0.0, 0.5, 1.0, -0.25];
    let au = encode_audio_with_depth(
        &samples,
        2,
        48_000,
        RecordFormat::Au,
        PcmBitDepth::TwentyFour,
    )
    .expect("encode 24-bit stereo AU");
    assert_eq!(au.len(), AU_HEADER_BYTES + samples.len() * 3);
    assert_eq!(be_u32_at(&au, 0), 0x1ADF_BEA7);
    assert_eq!(be_u32_at(&au, 4), 24);
    assert_eq!(be_u32_at(&au, 8), (samples.len() * 3) as u32);
    assert_eq!(be_u32_at(&au, 12), PcmBitDepth::TwentyFour.au_encoding());
    assert_eq!(be_u32_at(&au, 12), 4);
    assert_eq!(PcmBitDepth::TwentyFour.wav_bit_depth(), 24);
    assert_eq!(be_u32_at(&au, 16), 48_000);
    assert_eq!(be_u32_at(&au, 20), 2);

    let data = &au[AU_HEADER_BYTES..];
    assert_eq!(&data[0..3], &[0x80, 0x00, 0x00]);
    assert_eq!(&data[6..9], &[0x00, 0x00, 0x00]);
    assert_eq!(&data[12..15], &[0x7F, 0xFF, 0xFF]);
    for (i, &sample) in samples.iter().enumerate() {
        assert_eq!(
            &data[i * 3..i * 3 + 3],
            &pcm24(sample).to_be_bytes()[1..4],
            "sample {i} ({sample})"
        );
    }

    let (decoded, channels, rate) = decode_au(&au).expect("decode 24-bit AU");
    assert_eq!((channels, rate), (2, 48_000));
    assert_eq!(decoded.len(), samples.len());
    assert!(rms_error(&samples, &decoded) < 1.0 / 8_388_608.0);
    assert_eq!(decoded[0], -1.0);
    assert_eq!(decoded[2], 0.0);
}

#[test]
fn empty_input_and_invalid_arguments() {
    let _sb = Sandbox::new("invalid-input");
    for format in [RecordFormat::Wav, RecordFormat::Au, RecordFormat::Flac] {
        for depth in [PcmBitDepth::Sixteen, PcmBitDepth::TwentyFour] {
            let encoded =
                encode_audio_with_depth(&[], 2, 44_100, format, depth).expect("empty audio");
            assert!(is_valid_magic(&encoded, format));
        }
    }
    let wav = encode_wav(&[], 2, 44_100).expect("empty WAV");
    assert_eq!(wav.len(), WAV_HEADER_BYTES);
    assert_eq!(le_u32_at(&wav, 4), 36);
    assert_eq!(le_u32_at(&wav, 40), 0);

    let au = encode_audio(&[], 2, 44_100, RecordFormat::Au).expect("empty AU");
    assert_eq!(au.len(), AU_HEADER_BYTES);
    assert_eq!(be_u32_at(&au, 8), 0);

    for format in RecordFormat::ALL {
        assert!(encode_audio(&[0.0], 0, 44_100, format).is_err());
        assert!(encode_audio(&[0.0], 1, 0, format).is_err());
        assert!(encode_audio(&[0.0, 0.0, 0.0], 2, 44_100, format).is_err());
    }
    assert!(
        encode_audio_with_depth(
            &[0.0],
            0,
            44_100,
            RecordFormat::Wav,
            PcmBitDepth::TwentyFour
        )
        .is_err()
    );
    assert!(
        encode_audio_with_depth(&[0.0], 1, 0, RecordFormat::Au, PcmBitDepth::TwentyFour).is_err()
    );
    assert!(
        encode_audio_with_depth(
            &[0.0, 0.0, 0.0],
            2,
            44_100,
            RecordFormat::Wav,
            PcmBitDepth::TwentyFour
        )
        .is_err()
    );
}

#[test]
fn max_size_is_bounded() {
    let _sb = Sandbox::new("max-size");
    let max_samples_16 = (512 * 1024 * 1024 - WAV_HEADER_BYTES) / 2;
    let err = encode_wav(&vec![0.0f32; max_samples_16 + 1], 1, 44_100)
        .expect_err("sample buffer above 512 MiB must be rejected");
    assert!(err.contains("512 MiB"), "{err}");

    let max_samples_24 = (512 * 1024 * 1024 - WAV_HEADER_BYTES) / 3;
    let err = encode_audio_with_depth(
        &vec![0.0f32; max_samples_24 + 1],
        1,
        44_100,
        RecordFormat::Wav,
        PcmBitDepth::TwentyFour,
    )
    .expect_err("24-bit WAV above 512 MiB must be rejected");
    assert!(err.contains("512 MiB"), "{err}");

    let max_au_24 = (512 * 1024 * 1024 - AU_HEADER_BYTES) / 3;
    let err = encode_audio_with_depth(
        &vec![0.0f32; max_au_24 + 1],
        1,
        44_100,
        RecordFormat::Au,
        PcmBitDepth::TwentyFour,
    )
    .expect_err("24-bit AU above 512 MiB must be rejected");
    assert!(err.contains("512 MiB"), "{err}");
}

#[test]
fn write_audio_creates_parent_directories() {
    let sb = Sandbox::new("write-audio");
    let samples = vec![0.0f32, 0.5, -0.5, 1.0];

    let wav_path = sb.path("nested/take.wav");
    assert_eq!(write_wav(&wav_path, &samples, 2, 16_000).unwrap(), wav_path);
    assert_eq!(
        fs::read(&wav_path).unwrap(),
        encode_wav(&samples, 2, 16_000).unwrap()
    );
    let decoder = Decoder::new(BufReader::new(fs::File::open(&wav_path).unwrap())).unwrap();
    assert_eq!(decoder.channels().get(), 2);
    assert_eq!(decoder.sample_rate().get(), 16_000);
    assert_eq!(decoder.count(), samples.len());

    for (format, depth) in [
        (RecordFormat::Wav, PcmBitDepth::Sixteen),
        (RecordFormat::Wav, PcmBitDepth::TwentyFour),
        (RecordFormat::Au, PcmBitDepth::Sixteen),
        (RecordFormat::Au, PcmBitDepth::TwentyFour),
        (RecordFormat::Flac, PcmBitDepth::Sixteen),
    ] {
        let path = sb.path(&format!(
            "nested/take-{format:?}-{depth:?}.{}",
            format.extension()
        ));
        let returned = write_audio_with_depth(&path, &samples, 2, 16_000, format, depth).unwrap();
        assert_eq!(returned, path);
        assert_eq!(
            fs::read(&path).unwrap(),
            encode_audio_with_depth(&samples, 2, 16_000, format, depth).unwrap()
        );
    }

    if ffmpeg_available() {
        for format in [RecordFormat::Ogg, RecordFormat::Mp3, RecordFormat::Aac] {
            let path = sb.path(&format!("nested/take.{}", format.extension()));
            assert_eq!(
                write_audio(&path, &samples, 2, 16_000, format).unwrap(),
                path
            );
            let written = fs::read(&path).unwrap();
            assert!(is_valid_magic(&written, format));
            let decoder = Decoder::new(BufReader::new(fs::File::open(&path).unwrap())).unwrap();
            assert_eq!(decoder.channels().get(), 2);
            assert_eq!(decoder.sample_rate().get(), 16_000);
            assert!(decoder.count() >= samples.len());
        }
    }
}

#[test]
fn compressed_formats_have_valid_magic_and_smaller_size() {
    let _sb = Sandbox::new("compressed");
    let sample_rate = 44_100;
    let samples: Vec<f32> = (0..sample_rate as usize * 10)
        .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sample_rate as f32).sin() * 0.6)
        .collect();
    let pcm = encode_wav(&samples, 1, sample_rate).unwrap();

    let flac = encode_audio(&samples, 1, sample_rate, RecordFormat::Flac).expect("encode FLAC");
    assert!(is_valid_magic(&flac, RecordFormat::Flac));
    assert!(
        flac.len() < pcm.len(),
        "FLAC {} >= PCM {}",
        flac.len(),
        pcm.len()
    );
    let flac_decoder =
        Decoder::new(BufReader::new(Cursor::new(flac.clone()))).expect("decode FLAC");
    assert_eq!(flac_decoder.channels().get(), 1);
    assert_eq!(flac_decoder.sample_rate().get(), sample_rate);
    let flac_samples: Vec<f32> = flac_decoder.collect();
    assert!(
        flac_samples.len() >= samples.len() && flac_samples.len() < samples.len() + 4096,
        "FLAC decoded {} samples from {} input samples",
        flac_samples.len(),
        samples.len()
    );
    assert!(rms_error(&samples, &flac_samples) < 1.0 / 32768.0);
    assert!(flac_samples[samples.len()..].iter().all(|&s| s == 0.0));

    if !ffmpeg_available() {
        return;
    }
    for (format, expected_prefix) in [
        (RecordFormat::Ogg, b"OggS".as_slice()),
        (RecordFormat::Mp3, b"ID3".as_slice()),
        (RecordFormat::Aac, b"\xff".as_slice()),
    ] {
        let encoded = encode_audio(&samples, 1, sample_rate, format)
            .unwrap_or_else(|e| panic!("encode {format:?}: {e}"));
        assert!(
            is_valid_magic(&encoded, format),
            "{format:?} magic bytes {:?}",
            &encoded[..encoded.len().min(8)]
        );
        assert!(
            encoded.len() > expected_prefix.len(),
            "{format:?} output too short"
        );
        assert!(
            encoded.len() < pcm.len(),
            "{format:?} {} >= PCM {}",
            encoded.len(),
            pcm.len()
        );
        let decoder = Decoder::new(BufReader::new(Cursor::new(encoded.clone())))
            .unwrap_or_else(|e| panic!("decode {format:?}: {e}"));
        assert_eq!(decoder.channels().get(), 1, "{format:?} channels");
        assert_eq!(decoder.sample_rate().get(), sample_rate, "{format:?} rate");
        assert!(decoder.count() > sample_rate as usize, "{format:?} samples");
    }
}

#[test]
fn ffmpeg_missing_reports_required_encoder() {
    let mut sb = Sandbox::new("no-ffmpeg");
    let empty_path = sb.path("empty-bin");
    fs::create_dir_all(&empty_path).unwrap();
    sb.set_var("PATH", &empty_path);

    for (format, encoder) in [
        (RecordFormat::Ogg, "libvorbis"),
        (RecordFormat::Mp3, "libmp3lame"),
        (RecordFormat::Aac, "aac"),
    ] {
        let err =
            encode_audio(&[0.0f32; 64], 1, 8_000, format).expect_err("missing ffmpeg must fail");
        assert!(err.contains("ffmpeg"), "{format:?}: {err}");
        assert!(err.contains(encoder), "{format:?}: {err}");
    }
    assert!(encode_audio(&[0.0f32; 64], 1, 8_000, RecordFormat::Wav).is_ok());
    assert!(encode_audio(&[0.0f32; 64], 1, 8_000, RecordFormat::Au).is_ok());
    assert!(encode_audio(&[0.0f32; 64], 1, 8_000, RecordFormat::Flac).is_ok());
}

#[test]
fn pure_rust_decoders_reject_malformed_data() {
    let _sb = Sandbox::new("malformed");
    let mono = [0.0f32; 64];
    let wav = encode_wav(&mono, 1, 8_000).unwrap();
    let au = encode_audio(&mono, 1, 8_000, RecordFormat::Au).unwrap();

    assert!(decode_wav(&[]).is_err());
    assert!(decode_wav(b"not a wav file at all").is_err());
    assert!(decode_wav(&wav[..20]).is_err());
    assert!(!is_valid_magic(b"not a wav file at all", RecordFormat::Wav));

    let mut bad_tag = wav.clone();
    bad_tag[20..22].copy_from_slice(&0x0011u16.to_le_bytes());
    assert!(decode_wav(&bad_tag).is_err());

    let mut bad_bits = wav.clone();
    bad_bits[34..36].copy_from_slice(&8u16.to_le_bytes());
    assert!(decode_wav(&bad_bits).is_err());

    let mut bad_align = wav.clone();
    bad_align[32..34].copy_from_slice(&3u16.to_le_bytes());
    assert!(decode_wav(&bad_align).is_err());

    let mut bad_data = wav.clone();
    bad_data[40..44].copy_from_slice(&63u32.to_le_bytes());
    assert!(decode_wav(&bad_data).is_err());

    let mut truncated_riff = wav.clone();
    truncated_riff[4..8].copy_from_slice(&((wav.len() + 100) as u32).to_le_bytes());
    assert!(decode_wav(&truncated_riff).is_err());

    assert!(decode_au(&[]).is_err());
    assert!(decode_au(b"not an au file at all").is_err());
    assert!(decode_au(&au[..20]).is_err());

    let mut bad_encoding = au.clone();
    bad_encoding[12..16].copy_from_slice(&1u32.to_be_bytes());
    assert!(decode_au(&bad_encoding).is_err());

    let mut bad_offset = au.clone();
    bad_offset[4..8].copy_from_slice(&12u32.to_be_bytes());
    assert!(decode_au(&bad_offset).is_err());

    let mut bad_size = au.clone();
    bad_size[8..12].copy_from_slice(&1000u32.to_be_bytes());
    assert!(decode_au(&bad_size).is_err());
}

#[test]
fn wav_compression_metadata() {
    assert_eq!(WavCompression::default(), WavCompression::Pcm16);
    for (compression, bits, ratio) in [
        (WavCompression::Pcm16, 16, 1.0),
        (WavCompression::AdpcmIma, 4, 4.0),
        (WavCompression::Mulaw, 8, 2.0),
        (WavCompression::Alaw, 8, 2.0),
    ] {
        assert_eq!(compression.extension(), "wav");
        assert_eq!(compression.bits_per_sample(), bits);
        assert_eq!(compression.compression_ratio_estimate(), ratio);
    }
    let cfg = RecorderConfig {
        compression: WavCompression::AdpcmIma,
        ..Default::default()
    };
    assert_eq!(cfg.compression, WavCompression::AdpcmIma);
    assert_eq!(cfg.format, RecordFormat::Wav);
    assert_eq!(cfg.bit_depth, PcmBitDepth::Sixteen);
    assert_eq!(cfg.max_seconds, 600);
}

#[test]
fn compressed_wav_headers_are_valid() {
    let samples: Vec<f32> = (0..128).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
    for (compression, tag, bits, align, expected_data) in [
        (WavCompression::Pcm16, 0x0001, 16, 2, 128 * 2),
        (WavCompression::AdpcmIma, 0x0011, 4, 36, 2 * 36),
        (WavCompression::Mulaw, 0x0007, 8, 1, 128),
        (WavCompression::Alaw, 0x0006, 8, 1, 128),
    ] {
        let wav = encode_wav_compressed(&samples, 1, 8_000, compression).expect("encode WAV");
        assert_eq!(wav.len(), WAV_HEADER_BYTES + expected_data);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(le_u32_at(&wav, 4), (wav.len() - 8) as u32);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(le_u32_at(&wav, 16), 16);
        assert_eq!(le_u16_at(&wav, 20), tag);
        assert_eq!(le_u16_at(&wav, 22), 1);
        assert_eq!(le_u32_at(&wav, 24), 8_000);
        assert_eq!(le_u32_at(&wav, 28), 8_000 * align as u32);
        assert_eq!(le_u16_at(&wav, 32), align);
        assert_eq!(le_u16_at(&wav, 34), bits);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(le_u32_at(&wav, 40), expected_data as u32);
        assert!(is_valid_magic(&wav, RecordFormat::Wav));
    }

    let stereo = encode_wav_compressed(&samples, 2, 8_000, WavCompression::AdpcmIma).unwrap();
    assert_eq!(le_u16_at(&stereo, 22), 2);
    assert_eq!(le_u16_at(&stereo, 32), 72);
    assert_eq!(le_u16_at(&stereo, 34), 4);
    assert_eq!(le_u32_at(&stereo, 28), 8_000 * 72);
}

#[test]
fn compression_ratios_on_ten_thousand_samples() {
    let samples: Vec<f32> = (0..10_000).map(|i| (i as f32 * 0.05).sin() * 0.7).collect();
    let pcm = encode_wav(&samples, 1, 8_000).unwrap();
    for (compression, approx_ratio) in [
        (WavCompression::AdpcmIma, 3.5),
        (WavCompression::Mulaw, 2.0),
        (WavCompression::Alaw, 2.0),
    ] {
        let compressed = encode_wav_compressed(&samples, 1, 8_000, compression).unwrap();
        let ratio = pcm.len() as f64 / compressed.len() as f64;
        assert!(
            (ratio - approx_ratio).abs() < 0.25,
            "{compression:?} ratio {ratio:.2} is not near {approx_ratio}"
        );
    }
    assert_eq!(WavCompression::AdpcmIma.compression_ratio_estimate(), 4.0);
}

#[test]
fn compressed_wav_decode_rms_error_is_bounded() {
    let sample_rate = 8_000;
    let frames = 4_096;
    let samples: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.07).sin() * 0.6).collect();
    for (compression, max_rms) in [
        (WavCompression::Pcm16, 0.0001),
        (WavCompression::AdpcmIma, 0.02),
        (WavCompression::Mulaw, 0.02),
        (WavCompression::Alaw, 0.02),
    ] {
        let wav = encode_wav_compressed(&samples, 1, sample_rate, compression).unwrap();
        let (decoded, channels, rate) = decode_wav_compressed(&wav).expect("decode WAV");
        assert_eq!(channels, 1);
        assert_eq!(rate, sample_rate);
        assert!(decoded.len() >= frames && decoded.len() < frames + 65);
        let err = rms_error(&samples, &decoded);
        assert!(err < max_rms, "{compression:?} RMS error {err}");
    }

    let silence = vec![0.0f32; 64];
    for compression in [
        WavCompression::AdpcmIma,
        WavCompression::Mulaw,
        WavCompression::Alaw,
    ] {
        let wav = encode_wav_compressed(&silence, 1, 8_000, compression).unwrap();
        let (decoded, _, _) = decode_wav_compressed(&wav).unwrap();
        assert!(rms_error(&silence, &decoded) < 0.001);
    }
}

#[test]
fn adpcm_stereo_blocks_keep_channels_aligned() {
    let sample_rate = 8_000;
    let frames = 256;
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / sample_rate as f32;
        samples.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.6);
        samples.push(-(2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.3);
    }
    let wav = encode_wav_compressed(&samples, 2, sample_rate, WavCompression::AdpcmIma).unwrap();
    assert_eq!(le_u16_at(&wav, 32), 72);
    assert_eq!(le_u32_at(&wav, 40), 4 * 72);
    assert_eq!(wav.len(), WAV_HEADER_BYTES + 4 * 72);

    let left_header = i16::from_le_bytes([wav[WAV_HEADER_BYTES], wav[WAV_HEADER_BYTES + 1]]);
    let right_header = i16::from_le_bytes([wav[WAV_HEADER_BYTES + 4], wav[WAV_HEADER_BYTES + 5]]);
    assert_eq!(left_header, pcm16(samples[0]));
    assert!(wav[WAV_HEADER_BYTES + 2] <= 88);
    assert_eq!(wav[WAV_HEADER_BYTES + 3], 0);
    assert_eq!(right_header, pcm16(samples[1]));
    assert!(wav[WAV_HEADER_BYTES + 6] <= 88);
    assert_eq!(wav[WAV_HEADER_BYTES + 7], 0);

    let (decoded, channels, rate) = decode_wav_compressed(&wav).unwrap();
    assert_eq!((channels, rate), (2, sample_rate));
    assert!(decoded.len() >= samples.len() && decoded.len() < samples.len() + 65 * 2);

    let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
    let right: Vec<f32> = samples.iter().skip(1).step_by(2).copied().collect();
    let decoded_left: Vec<f32> = decoded.iter().step_by(2).copied().collect();
    let decoded_right: Vec<f32> = decoded.iter().skip(1).step_by(2).copied().collect();
    assert!(rms_error(&left, &decoded_left) < 0.02);
    assert!(rms_error(&right, &decoded_right) < 0.02);
    assert!(rms_error(&left, &decoded_right) > 0.1);
    assert!(rms_error(&right, &decoded_left) > 0.1);

    let mut block_out = Vec::new();
    decode_adpcm_block(
        &wav[WAV_HEADER_BYTES..WAV_HEADER_BYTES + 72],
        2,
        &mut block_out,
    )
    .unwrap();
    assert_eq!(block_out.len(), 65 * 2);
    assert_eq!(block_out, decoded[..65 * 2]);
}

#[test]
fn write_wav_compressed_creates_parent_directories() {
    let sb = Sandbox::new("write-compressed");
    let samples = vec![0.25f32, -0.25, 0.5, -0.5];
    for compression in [
        WavCompression::AdpcmIma,
        WavCompression::Mulaw,
        WavCompression::Alaw,
    ] {
        let path = sb.path(&format!("nested/take.{}", compression.extension()));
        let returned = write_wav_compressed(&path, &samples, 2, 16_000, compression).unwrap();
        assert_eq!(returned, path);
        assert_eq!(
            fs::read(&path).unwrap(),
            encode_wav_compressed(&samples, 2, 16_000, compression).unwrap()
        );
    }
}

#[test]
fn compressed_invalid_inputs_and_caps() {
    let mono = [0.0f32; 64];
    for compression in [
        WavCompression::Pcm16,
        WavCompression::AdpcmIma,
        WavCompression::Mulaw,
        WavCompression::Alaw,
    ] {
        assert!(encode_wav_compressed(&mono, 0, 8_000, compression).is_err());
        assert!(encode_wav_compressed(&mono, 1, 0, compression).is_err());
        assert!(encode_wav_compressed(&[0.0, 0.0, 0.0], 2, 8_000, compression).is_err());
        let overflow_channels = match compression {
            WavCompression::Pcm16 | WavCompression::AdpcmIma => 1,
            WavCompression::Mulaw | WavCompression::Alaw => 2,
        };
        assert!(encode_wav_compressed(&mono, overflow_channels, u32::MAX, compression).is_err());
    }
    assert!(
        encode_wav_compressed(&vec![0.0; 64 * 1821], 1821, 8_000, WavCompression::AdpcmIma)
            .is_err()
    );

    assert!(decode_wav_compressed(&[]).is_err());
    assert!(decode_wav_compressed(b"not a wav file at all").is_err());
    let valid = encode_wav_compressed(&mono, 1, 8_000, WavCompression::AdpcmIma).unwrap();
    assert!(decode_wav_compressed(&valid[..20]).is_err());

    let mut bad_tag = valid.clone();
    bad_tag[20..22].copy_from_slice(&0x0003u16.to_le_bytes());
    assert!(decode_wav_compressed(&bad_tag).is_err());

    let mut bad_align = valid.clone();
    bad_align[32..34].copy_from_slice(&35u16.to_le_bytes());
    assert!(decode_wav_compressed(&bad_align).is_err());

    let mut bad_blocks = valid.clone();
    bad_blocks[40..44].copy_from_slice(&35u32.to_le_bytes());
    assert!(decode_wav_compressed(&bad_blocks).is_err());

    let mut truncated_riff = valid.clone();
    truncated_riff[4..8].copy_from_slice(&((valid.len() + 100) as u32).to_le_bytes());
    assert!(decode_wav_compressed(&truncated_riff).is_err());

    let mut out = Vec::new();
    assert!(
        decode_adpcm_block(&valid[WAV_HEADER_BYTES..WAV_HEADER_BYTES + 35], 1, &mut out).is_err()
    );
    assert!(
        decode_adpcm_block(&valid[WAV_HEADER_BYTES..WAV_HEADER_BYTES + 36], 0, &mut out).is_err()
    );
}
