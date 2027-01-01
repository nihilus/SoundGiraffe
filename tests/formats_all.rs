use soundgiraffe::{formats, library};
use std::collections::HashSet;
use std::path::Path;

const CORE_PLAYABLE: &[&str] = &["mp3", "ogg", "opus", "flac", "m4a", "aac", "wav"];
const NOVEL_FORMATS: &[&str] = &[
    "wv", "ape", "mpc", "dsf", "ac3", "amr", "caf", "spx", "tak", "mod", "xm", "it", "s3m", "mid",
    "midi",
];

#[test]
fn registry_extensions_are_unique_and_lowercase() {
    assert!(!formats::FORMATS.is_empty());
    let mut seen = HashSet::new();
    for entry in formats::FORMATS {
        assert!(!entry.extension.is_empty(), "empty extension in FORMATS");
        assert_eq!(
            entry.extension,
            entry.extension.to_ascii_lowercase(),
            "extension is not lowercase: {}",
            entry.extension
        );
        assert!(
            seen.insert(entry.extension),
            "duplicate extension: {}",
            entry.extension
        );
    }
}

#[test]
fn by_extension_is_case_insensitive_and_dot_tolerant() {
    for entry in formats::FORMATS {
        let upper = entry.extension.to_ascii_uppercase();
        let mixed = entry
            .extension
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i % 2 == 0 {
                    c.to_ascii_uppercase()
                } else {
                    c.to_ascii_lowercase()
                }
            })
            .collect::<String>();
        for variant in [entry.extension, upper.as_str(), mixed.as_str()] {
            assert_eq!(
                formats::by_extension(variant),
                Some(entry),
                "by_extension({variant:?})"
            );
            let dotted = format!(".{variant}");
            assert_eq!(
                formats::by_extension(&dotted),
                Some(entry),
                "by_extension({dotted:?})"
            );
        }
    }
    assert_eq!(formats::by_extension(""), None);
    assert_eq!(formats::by_extension("."), None);
    assert_eq!(formats::by_extension("txt"), None);
    assert_eq!(formats::by_extension(".TXT"), None);
}

#[test]
fn for_path_handles_uppercase_extensions() {
    for entry in formats::FORMATS {
        let upper = entry.extension.to_ascii_uppercase();
        for variant in [entry.extension, upper.as_str()] {
            let path = Path::new("/music/track").with_extension(variant);
            assert_eq!(
                formats::for_path(&path),
                Some(entry),
                "for_path({})",
                path.display()
            );
        }
    }
    assert_eq!(formats::for_path(Path::new("/music/notes.TXT")), None);
    assert_eq!(formats::for_path(Path::new("/music/noext")), None);
}

#[test]
fn extensions_matches_registry_order() {
    let expected: Vec<&str> = formats::FORMATS.iter().map(|f| f.extension).collect();
    assert_eq!(formats::extensions(), expected);
}

#[test]
fn core_formats_are_playable_and_tag_readable() {
    for &ext in CORE_PLAYABLE {
        let entry =
            formats::by_extension(ext).unwrap_or_else(|| panic!("missing core format {ext}"));
        assert!(entry.playable, "{ext} should be playable");
        assert!(entry.tag_readable, "{ext} should be tag readable");
    }
    for entry in formats::FORMATS {
        if entry.playable {
            assert!(
                entry.tag_readable,
                "{} is playable but not tag readable",
                entry.extension
            );
        }
    }
}

#[test]
fn novel_formats_are_registered() {
    for &ext in NOVEL_FORMATS {
        let entry =
            formats::by_extension(ext).unwrap_or_else(|| panic!("missing novel format {ext}"));
        assert_eq!(entry.extension, ext);
        assert!(!entry.playable, "{ext} should not be playable");
        assert!(
            formats::extensions().contains(&ext),
            "{ext} missing from extensions()"
        );
    }
}

#[test]
fn is_audio_file_agrees_with_for_path() {
    for entry in formats::FORMATS {
        let upper = entry.extension.to_ascii_uppercase();
        for variant in [entry.extension, upper.as_str()] {
            let path = Path::new("/music/track").with_extension(variant);
            assert_eq!(
                library::is_audio_file(&path),
                formats::for_path(&path).is_some(),
                "disagreement for {}",
                path.display()
            );
            assert!(library::is_audio_file(&path));
        }
    }
    for ext in ["txt", "jpg", "TXT"] {
        let path = Path::new("/music/track").with_extension(ext);
        assert_eq!(
            library::is_audio_file(&path),
            formats::for_path(&path).is_some(),
            "disagreement for {}",
            path.display()
        );
    }
    let no_ext = Path::new("/music/noext");
    assert_eq!(
        library::is_audio_file(no_ext),
        formats::for_path(no_ext).is_some()
    );
}
