use soundgiraffe::formats;
use std::path::Path;

#[test]
fn by_extension_covers_core_formats() {
    let cases = [
        ("mp3", "MP3", true),
        ("ogg", "Ogg Vorbis", true),
        ("flac", "FLAC", true),
        ("aac", "AAC (ADTS)", true),
        ("opus", "Ogg Opus", true),
        ("wav", "WAV", true),
        ("wma", "WMA", false),
        ("wv", "WavPack", false),
    ];
    for (ext, name, playable) in cases {
        let f = formats::by_extension(ext).unwrap_or_else(|| panic!("missing {ext}"));
        assert_eq!(f.extension, ext);
        assert_eq!(f.name, name);
        assert_eq!(f.playable, playable);
        assert!(f.tag_readable);
    }
    assert_eq!(formats::by_extension(".MP3"), formats::by_extension("mp3"));
    assert_eq!(formats::by_extension(".wav"), formats::by_extension("wav"));
    assert_eq!(formats::by_extension("txt"), None);
    assert_eq!(formats::by_extension(""), None);
}

#[test]
fn for_path_and_extensions_registry() {
    let f = formats::for_path(Path::new("/music/track.FLAC")).unwrap();
    assert_eq!(f.extension, "flac");
    assert_eq!(formats::for_path(Path::new("/music/notes.txt")), None);
    assert_eq!(formats::for_path(Path::new("/music/noext")), None);

    let exts = formats::extensions();
    assert_eq!(exts.len(), formats::FORMATS.len());
    for entry in formats::FORMATS {
        assert!(exts.contains(&entry.extension));
        assert_eq!(formats::by_extension(entry.extension), Some(entry));
    }
}
