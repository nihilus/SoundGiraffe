mod common;

use common::Sandbox;
use soundgiraffe::library::{Track, format_duration, track_id};
use soundgiraffe::plugins::{
    DeclarativePlugin, PluginHost, SoundGiraffePlugin, default_plugin_dirs, load_defaults,
    native_library_name, parse_manifest,
};

struct EchoPlugin;

impl SoundGiraffePlugin for EchoPlugin {
    fn wanted_name(&self) -> &'static str {
        "Echo Plugin"
    }

    fn version(&self) -> &'static str {
        "9.9"
    }

    fn init(&mut self) -> Vec<String> {
        vec!["initialised".into()]
    }

    fn run(&mut self, tracks: &[Track]) -> Result<Vec<String>, String> {
        Ok(vec![format!("saw {} tracks", tracks.len())])
    }
}

fn sample_tracks() -> Vec<Track> {
    vec![
        Track {
            id: track_id("/music/Aurora - Sun.mp3"),
            path: "/music/Aurora - Sun.mp3".into(),
            title: String::new(),
            artist: String::new(),
            album: "Daylight".into(),
            genre: "Ambient".into(),
            year: 2021,
            duration_ms: 65_000,
            size_bytes: 0,
            rating: 5,
            play_count: 0,
            last_played: 0,
            lyrics: String::new(),
            comment: String::new(),
            album_artist: String::new(),
            track: 0,
            disc: 1,
            cover_path: None,
        },
        Track {
            id: track_id("/music/Boreal - Ice.mp3"),
            path: "/music/Boreal - Ice.mp3".into(),
            title: "Ice".into(),
            artist: "Boreal".into(),
            album: "Winter".into(),
            genre: "Jazz".into(),
            year: 1998,
            duration_ms: 30_000,
            size_bytes: 0,
            rating: 3,
            play_count: 0,
            last_played: 0,
            lyrics: String::new(),
            comment: String::new(),
            album_artist: String::new(),
            track: 0,
            disc: 1,
            cover_path: None,
        },
    ]
}

#[test]
fn manifest_and_declarative_actions() {
    let m = parse_manifest(
        "# comment\n\nname = Sample Plugin\nkind=declarative\naction = filter\nvalue = jazz\nno separator\nname = Overridden\n",
    );
    assert_eq!(m.get("name").map(String::as_str), Some("Overridden"));
    assert_eq!(m.get("kind").map(String::as_str), Some("declarative"));
    assert_eq!(m.get("action").map(String::as_str), Some("filter"));
    assert_eq!(m.get("value").map(String::as_str), Some("jazz"));
    assert!(!m.contains_key("no separator"));
    assert!(parse_manifest("").is_empty());

    let tracks = sample_tracks();
    let filter = DeclarativePlugin {
        name: "Jazz Filter".into(),
        action: "filter".into(),
        value: "jazz".into(),
        enabled: true,
    };
    assert_eq!(
        filter.run(&tracks).unwrap(),
        vec!["[Jazz Filter] 1 of 2 tracks match 'jazz'"]
    );

    let summary = DeclarativePlugin {
        name: "Summary".into(),
        action: "summary".into(),
        value: String::new(),
        enabled: true,
    };
    assert_eq!(
        summary.run(&tracks).unwrap(),
        vec![format!(
            "[Summary] 2 tracks, 2 artists, {}, 1 rated 4+",
            format_duration(95_000)
        )]
    );

    let rename = DeclarativePlugin {
        name: "Rename".into(),
        action: "rename-pattern".into(),
        value: "<Artist>/<Title>".into(),
        enabled: true,
    };
    let examples = rename.run(&tracks).unwrap();
    assert_eq!(examples.len(), 2);
    assert_eq!(examples[0], "Unknown artist/Aurora - Sun");
    assert_eq!(examples[1], "Boreal/Ice");

    let bad = DeclarativePlugin {
        name: "Bad".into(),
        action: "explode".into(),
        value: String::new(),
        enabled: true,
    };
    assert!(bad.run(&tracks).is_err());
}

#[test]
fn host_builtins_and_custom_plugin() {
    let tracks = sample_tracks();
    let mut host = PluginHost::new();
    let info = host.info();
    assert_eq!(info.len(), 2);
    assert_eq!(info[0].name, "Auto-Tag from Filename");
    assert_eq!(info[1].name, "Top Rated Report");
    assert!(info.iter().all(|i| i.kind == "rust" && i.enabled));
    assert!(host.init_all().is_empty());

    let lines = host.run_all(&tracks);
    assert!(
        lines
            .iter()
            .any(|l| l == "[Auto-Tag from Filename] 1 filenames contain 'Artist - Title'")
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("would split 'Aurora - Sun'"))
    );
    assert!(lines.iter().any(
        |l| l == "[Top Rated Report] Aurora Field - Aurora - Sun (5/5)"
            || l.contains("Aurora - Sun (5/5)")
    ));
    assert_eq!(lines.len(), 3);

    host.register_rust(Box::new(EchoPlugin));
    assert_eq!(host.init_all(), vec!["[Echo Plugin] initialised"]);
    assert!(
        host.run_named("Echo Plugin", &tracks)
            .unwrap()
            .contains(&"[Echo Plugin] saw 2 tracks".to_string())
    );
    assert!(host.run_named("Unknown", &tracks).is_err());

    host.set_enabled("Echo Plugin", false);
    assert!(
        !host
            .info()
            .iter()
            .find(|i| i.name == "Echo Plugin")
            .unwrap()
            .enabled
    );
    assert!(
        !host
            .run_all(&tracks)
            .iter()
            .any(|l| l.starts_with("[Echo Plugin]"))
    );
    host.set_enabled("Echo Plugin", true);
    assert!(
        host.run_all(&tracks)
            .iter()
            .any(|l| l.starts_with("[Echo Plugin]"))
    );
}

#[test]
fn load_manifests_and_defaults() {
    let sb = Sandbox::new("plugins");
    let dir = sb.path("manifests");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a-declarative.sgplugin"),
        "name=Library Summary\nkind=declarative\naction=summary\nvalue=\nenabled=1\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("b-native.sgplugin"),
        "name=Missing Native\nkind=native\nentry=missing.so\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("c-off.sgplugin"),
        "name=Disabled Filter\nkind=declarative\naction=filter\nvalue=rock\nenabled=false\n",
    )
    .unwrap();
    std::fs::write(dir.join("d-unknown.sgplugin"), "name=Mystery\nkind=other\n").unwrap();

    let listed = PluginHost::list_manifests(&dir);
    assert_eq!(listed.len(), 4);
    assert_eq!(listed[0].name, "Library Summary");
    assert_eq!(listed[0].kind, "declarative");
    assert!(listed[0].enabled);
    assert_eq!(listed[2].name, "Disabled Filter");
    assert!(!listed[2].enabled);
    assert_eq!(listed[3].name, "Mystery");

    let mut host = PluginHost::new();
    let msgs = host.load_manifests(&dir);
    assert_eq!(msgs.len(), 4);
    assert!(msgs[0].contains("registered Library Summary"));
    assert!(msgs[1].contains("missing.so"));
    assert!(msgs[3].contains("unknown kind"));

    let infos = host.info();
    let names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
    assert!(names.contains(&"Library Summary"));
    assert!(names.contains(&"Disabled Filter"));
    assert!(!names.contains(&"Missing Native"));

    let lines = host.run_all(&sample_tracks());
    assert!(lines.iter().any(|l| l.contains("2 tracks, 2 artists")));
    assert!(!lines.iter().any(|l| l.starts_with("[Disabled Filter]")));

    assert_eq!(default_plugin_dirs()[0], sb.path("plugins"));
    assert_eq!(
        native_library_name("sg_example"),
        format!("sg_example.{}", std::env::consts::DLL_EXTENSION)
    );
    let extra = dir.to_string_lossy().into_owned();
    let msgs = load_defaults(&mut host, &[extra]);
    assert!(
        msgs.iter()
            .any(|m| m.contains("registered Library Summary"))
    );
}
