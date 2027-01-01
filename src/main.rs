//! SoundGiraffe entry point: GUI by default, plus headless library, ID3,
//! plugin, playlist, format and Android-sync server modes.

use eframe::egui;
use soundgiraffe::app::SoundGiraffeApp;
use soundgiraffe::desktop;
use soundgiraffe::library::{
    Library, LibraryBackup, create_backup, read_track, restore_backup, track_id,
};
use soundgiraffe::plugins::{PluginHost, load_defaults};
use soundgiraffe::radio::RadioLibrary;
use soundgiraffe::settings::{Settings, ensure_sync_token};
use soundgiraffe::sync::{NowPlaying, SyncServer, SyncState};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const USAGE: &str = "\
SoundGiraffe - music library, player, web radio and Winamp skins

USAGE:
  soundgiraffe [FILE|DIR]               GUI (load a file or scan a folder)
  soundgiraffe --help
  soundgiraffe --install-desktop        install Linux/BSD icons and menu entry
  soundgiraffe --scan DIR...            scan music folders into the library
  soundgiraffe --dump-library           print the library as JSON
  soundgiraffe --dump-formats           list supported audio formats
  soundgiraffe --dump-id3 FILE          parse and print ID3v2/v1 tags
  soundgiraffe --analyze-loudness FILE  print EBU R128 / ReplayGain report as JSON
  soundgiraffe --list-plugins [DIR]     list *.sgplugin manifests
  soundgiraffe --run-plugin NAME [FILE] run a plugin over a file or library
  soundgiraffe --export-m3u NAME [--out FILE]  export a playlist as M3U
  soundgiraffe --export-xspf NAME [--out FILE] export a playlist as XSPF
  soundgiraffe --export-pls NAME [--out FILE]  export a playlist as PLS
  soundgiraffe --export-sgpl NAME [--out FILE] export a playlist as .sgpl
  soundgiraffe --import-playlist FILE    import an M3U/XSPF/PLS/.sgpl playlist
  soundgiraffe --dump-radio             print radio stations as JSON
  soundgiraffe --list-skins             list installed Winamp-style skins
  soundgiraffe --usb-export DIR         export library, radio and .sgpl playlists into DIR
  soundgiraffe --usb-import DIR         import a USB/MTP bundle into library and radio
  soundgiraffe --backup FILE [--include-secrets]
                                        write a backup of library, radio and settings to FILE
  soundgiraffe --restore FILE           restore library, radio and settings from FILE
  soundgiraffe --play FILE              play one audio file
  soundgiraffe --sync-serve [--sync-token TOKEN] [--bind ADDR] [--port PORT]
                                        run the Android sync HTTP server
  soundgiraffe --mcp                   MCP (Model Context Protocol) server over
                                        stdio: JSON-RPC 2.0, one message per line
";

fn opt_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return;
    }
    if args.iter().any(|a| a == "--mcp") {
        std::process::exit(run_mcp());
    }
    if args.iter().any(|a| a == "--install-desktop") {
        match install_desktop() {
            Ok(paths) => {
                for p in paths {
                    println!("installed {}", p.display());
                }
            }
            Err(e) => {
                eprintln!("soundgiraffe: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--dump-formats") {
        for f in soundgiraffe::formats::FORMATS {
            println!(
                "{:<6} {:<22} {:<24} playable={} tags={}",
                f.extension, f.name, f.codec, f.playable, f.tag_readable
            );
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--dump-id3") {
        let file = args.get(pos + 1).filter(|a| !a.starts_with('-'));
        let Some(file) = file else {
            eprintln!("--dump-id3 needs a FILE\n{USAGE}");
            std::process::exit(2);
        };
        match soundgiraffe::id3::read_file(Path::new(file)) {
            Ok(tag) => println!("{}", serde_json::to_string_pretty(&tag).unwrap_or_default()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(3);
            }
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--analyze-loudness") {
        let file = args.get(pos + 1).filter(|a| !a.starts_with('-'));
        let Some(file) = file else {
            eprintln!("--analyze-loudness needs a FILE\n{USAGE}");
            std::process::exit(2);
        };
        match soundgiraffe::replaygain::analyze_file(
            Path::new(file),
            soundgiraffe::replaygain::DEFAULT_TARGET_LUFS,
        ) {
            Ok(report) => println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            ),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(3);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--dump-library") {
        let lib = Library::load(&Library::path());
        println!("{}", serde_json::to_string_pretty(&lib).unwrap_or_default());
        return;
    }
    if args.iter().any(|a| a == "--list-plugins") {
        let dirs = plugin_dirs(&args);
        let mut host = PluginHost::new();
        for dir in &dirs {
            for msg in load_defaults(&mut host, &[dir.clone()]) {
                println!("{msg}");
            }
        }
        for info in host.info() {
            println!(
                "{}\t{}\t{}\t{}",
                info.name, info.version, info.kind, info.enabled
            );
        }
        return;
    }
    if args.iter().any(|a| a == "--run-plugin") {
        std::process::exit(run_plugin(&args));
    }
    if args.iter().any(|a| a == "--export-m3u") {
        std::process::exit(export_m3u(&args));
    }
    if args
        .iter()
        .any(|a| a == "--export-xspf" || a == "--export-pls")
    {
        std::process::exit(export_other_playlist(&args));
    }
    if args.iter().any(|a| a == "--export-sgpl") {
        std::process::exit(export_sgpl(&args));
    }
    if args.iter().any(|a| a == "--import-playlist") {
        std::process::exit(import_playlist(&args));
    }
    if args.iter().any(|a| a == "--dump-radio") {
        let radio = RadioLibrary::load(&RadioLibrary::path());
        println!(
            "{}",
            serde_json::to_string_pretty(&radio).unwrap_or_default()
        );
        return;
    }
    if args.iter().any(|a| a == "--list-skins") {
        for (label, path) in soundgiraffe::skins::available_skins() {
            let display = if path.as_os_str().is_empty() {
                "built-in".to_string()
            } else {
                path.display().to_string()
            };
            println!("{}\t{}", label, display);
        }
        return;
    }
    if args.iter().any(|a| a == "--usb-export") {
        std::process::exit(usb_export(&args));
    }
    if args.iter().any(|a| a == "--usb-import") {
        std::process::exit(usb_import(&args));
    }
    if args.iter().any(|a| a == "--backup") {
        std::process::exit(backup_cli(&args));
    }
    if args.iter().any(|a| a == "--restore") {
        std::process::exit(restore_cli(&args));
    }
    if args.iter().any(|a| a == "--scan") {
        let mut folders: Vec<String> = Vec::new();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--scan" {
                let mut j = i + 1;
                while j < args.len() && !args[j].starts_with('-') {
                    folders.push(args[j].clone());
                    j += 1;
                }
                i = j;
            } else {
                i += 1;
            }
        }
        if folders.is_empty() {
            eprintln!("--scan needs at least one DIR\n{USAGE}");
            std::process::exit(2);
        }
        let mut lib = Library::load(&Library::path());
        let report = lib.scan_folders(&folders);
        if let Err(e) = lib.save(&Library::path()) {
            eprintln!("cannot save library: {e}");
            std::process::exit(3);
        }
        println!(
            "scanned {} folder(s): +{} added, ~{} updated, -{} removed",
            folders.len(),
            report.added,
            report.updated,
            report.removed
        );
        for e in &report.errors {
            eprintln!("  {e}");
        }
        return;
    }
    if args.iter().any(|a| a == "--play") {
        std::process::exit(play_headless(&args));
    }
    if args.iter().any(|a| a == "--sync-serve") {
        std::process::exit(run_sync_server(&args));
    }
    run_gui(args.get(1).cloned());
}

fn plugin_dirs(args: &[String]) -> Vec<String> {
    let mut dirs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--plugin-dir"
            && let Some(v) = args.get(i + 1)
        {
            dirs.push(v.clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    dirs
}

fn run_plugin(args: &[String]) -> i32 {
    let Some(pos) = args.iter().position(|a| a == "--run-plugin") else {
        eprintln!("--run-plugin needs a NAME\n{USAGE}");
        return 2;
    };
    let Some(name) = args.get(pos + 1).filter(|a| !a.starts_with('-')) else {
        eprintln!("--run-plugin needs a NAME\n{USAGE}");
        return 2;
    };
    let mut host = PluginHost::new();
    for dir in plugin_dirs(args) {
        for m in host.load_manifests(Path::new(&dir)) {
            eprintln!("{m}");
        }
    }
    for m in load_defaults(&mut host, &[]) {
        eprintln!("{m}");
    }
    let tracks = if let Some(file) = args.iter().skip(pos + 2).find(|a| !a.starts_with('-')) {
        match read_track(Path::new(file), None) {
            Ok(t) => vec![t],
            Err(e) => {
                eprintln!("{e}");
                return 3;
            }
        }
    } else {
        Library::load(&Library::path()).tracks
    };
    match host.run_named(name, &tracks) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn export_m3u(args: &[String]) -> i32 {
    let Some(name) = opt_value(args, "--export-m3u") else {
        eprintln!("--export-m3u needs a NAME\n{USAGE}");
        return 2;
    };
    let lib = Library::load(&Library::path());
    let Some(pl) = lib
        .playlists
        .iter()
        .find(|p| p.name == name || p.id == name)
    else {
        eprintln!("playlist '{name}' not found");
        return 3;
    };
    let ids = lib.playlist_track_ids(pl);
    let text = lib.export_m3u(&ids, &pl.name);
    match opt_value(args, "--out") {
        Some(out) => match std::fs::write(&out, text) {
            Ok(()) => {
                println!("wrote {out}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                3
            }
        },
        None => {
            print!("{text}");
            0
        }
    }
}

fn export_other_playlist(args: &[String]) -> i32 {
    let (flag, kind) = if opt_value(args, "--export-xspf").is_some() {
        ("--export-xspf", "xspf")
    } else {
        ("--export-pls", "pls")
    };
    let Some(name) = opt_value(args, flag) else {
        eprintln!("{flag} needs a NAME\n{USAGE}");
        return 2;
    };
    let lib = Library::load(&Library::path());
    let Some(pl) = lib
        .playlists
        .iter()
        .find(|p| p.name == name || p.id == name)
    else {
        eprintln!("playlist '{name}' not found");
        return 3;
    };
    let ids = lib.playlist_track_ids(pl);
    let tracks: Vec<_> = ids
        .iter()
        .filter_map(|id| lib.track_by_id(id).cloned())
        .collect();
    let text = if kind == "xspf" {
        soundgiraffe::advanced::export_xspf(&pl.name, &tracks)
    } else {
        soundgiraffe::advanced::export_pls(&tracks)
    };
    match opt_value(args, "--out") {
        Some(out) => match std::fs::write(&out, text) {
            Ok(()) => {
                println!("wrote {out}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                3
            }
        },
        None => {
            print!("{text}");
            0
        }
    }
}

fn export_sgpl(args: &[String]) -> i32 {
    let Some(name) = opt_value(args, "--export-sgpl") else {
        eprintln!("--export-sgpl needs a NAME\n{USAGE}");
        return 2;
    };
    let lib = Library::load(&Library::path());
    let Some(pl) = lib
        .playlists
        .iter()
        .find(|p| p.name == name || p.id == name)
    else {
        eprintln!("playlist '{name}' not found");
        return 3;
    };
    let sgpl = soundgiraffe::sgpl::SgplPlaylist::from_library_playlist(&lib, pl);
    match opt_value(args, "--out") {
        Some(out) => match sgpl.save(&out) {
            Ok(()) => {
                println!("wrote {out}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                3
            }
        },
        None => {
            print!("{}", sgpl.to_json());
            0
        }
    }
}

fn import_sgpl_into_library(
    lib: &mut Library,
    sgpl: &soundgiraffe::sgpl::SgplPlaylist,
    base: &Path,
) -> Vec<String> {
    for entry in &sgpl.entries {
        let id = if entry.track_id.is_empty() {
            track_id(&entry.path)
        } else {
            entry.track_id.clone()
        };
        if lib.track_by_id(&id).is_none() && !entry.path.is_empty() {
            let p = Path::new(&entry.path);
            let full = if p.is_absolute() {
                p.to_path_buf()
            } else {
                base.join(p)
            };
            if let Ok(mut t) = read_track(&full, None) {
                t.id = id;
                lib.tracks.push(t);
            }
        }
    }
    sgpl.evaluate(&lib.tracks, lib)
}

fn import_playlist(args: &[String]) -> i32 {
    let Some(file) = opt_value(args, "--import-playlist") else {
        eprintln!("--import-playlist needs a FILE\n{USAGE}");
        return 2;
    };
    let path = Path::new(&file);
    let Ok(text) = std::fs::read_to_string(path) else {
        eprintln!("cannot read {file}");
        return 3;
    };
    let base = path.parent().unwrap_or(Path::new("."));
    let (name, ids, extra_urls) = {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("m3u") || ext.eq_ignore_ascii_case("m3u8") {
            let mut lib = Library::load(&Library::path());
            let (name, ids) = lib.import_m3u(&text, base);
            let _ = lib.save(&Library::path());
            (name, ids, Vec::new())
        } else if ext.eq_ignore_ascii_case("sgpl") {
            let sgpl = match soundgiraffe::sgpl::SgplPlaylist::from_json(&text) {
                Ok(pl) => pl,
                Err(e) => {
                    eprintln!("{e}");
                    return 3;
                }
            };
            let mut lib = Library::load(&Library::path());
            let ids = import_sgpl_into_library(&mut lib, &sgpl, base);
            let _ = lib.save(&Library::path());
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported");
            let name = if sgpl.name.trim().is_empty() {
                stem.to_string()
            } else {
                sgpl.name.clone()
            };
            (name, ids, Vec::new())
        } else {
            let urls = if ext.eq_ignore_ascii_case("pls") {
                soundgiraffe::advanced::parse_pls(&text)
            } else {
                soundgiraffe::advanced::parse_xspf(&text)
            };
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported");
            (stem.to_string(), Vec::new(), urls)
        }
    };
    let mut lib = Library::load(&Library::path());
    let mut ids = ids;
    for url in extra_urls {
        let p = Path::new(&url);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            base.join(p)
        };
        let id = track_id(&full.to_string_lossy());
        if lib.track_by_id(&id).is_none() && soundgiraffe::library::is_audio_file(&full) {
            if let Ok(t) = read_track(&full, None) {
                lib.tracks.push(t);
            }
        }
        ids.push(id);
    }
    let id = lib.create_playlist(&name, ids.clone());
    if let Err(e) = lib.save(&Library::path()) {
        eprintln!("cannot save library: {e}");
        return 3;
    }
    println!(
        "imported playlist '{name}' [{id}] with {} track(s)",
        ids.len()
    );
    0
}

fn usb_export(args: &[String]) -> i32 {
    let Some(dir) = opt_value(args, "--usb-export").filter(|d| !d.starts_with('-')) else {
        eprintln!("--usb-export needs a DIR\n{USAGE}");
        return 2;
    };
    let path = Path::new(&dir);
    let lib = Library::load(&Library::path());
    let radio = RadioLibrary::load(&RadioLibrary::path());
    let result = soundgiraffe::usb_sync::export_bundle(path, &lib, &radio, "desktop");
    let errors: Vec<String> = match &result {
        Ok(_) => Vec::new(),
        Err(e) => e.split("; ").map(str::to_string).collect(),
    };
    let manifest = match result {
        Ok(manifest) => manifest,
        Err(_) => match soundgiraffe::usb_sync::bundle_status(path) {
            Ok(manifest) => manifest,
            Err(e) => {
                for err in &errors {
                    eprintln!("  {err}");
                }
                eprintln!("cannot read exported manifest: {e}");
                return 3;
            }
        },
    };
    println!(
        "exported USB bundle to {}: {} tracks, {} playlists, {} stations, {} files copied, {} error(s)",
        path.display(),
        manifest.tracks.len(),
        manifest.playlists.len(),
        manifest.stations.len(),
        manifest.files.len(),
        errors.len()
    );
    for err in &errors {
        eprintln!("  {err}");
    }
    if errors.is_empty() { 0 } else { 3 }
}

fn usb_import(args: &[String]) -> i32 {
    let Some(dir) = opt_value(args, "--usb-import").filter(|d| !d.starts_with('-')) else {
        eprintln!("--usb-import needs a DIR\n{USAGE}");
        return 2;
    };
    let path = Path::new(&dir);
    let mut lib = Library::load(&Library::path());
    let mut radio = RadioLibrary::load(&RadioLibrary::path());
    match soundgiraffe::usb_sync::import_bundle(path, &mut lib, &mut radio, "") {
        Ok(report) => {
            println!(
                "imported USB bundle from {}: +{} tracks added, ~{} tracks updated, {} files copied, {} playlists merged, {} stations merged, {} conflicts, {} error(s)",
                path.display(),
                report.tracks_added,
                report.tracks_updated,
                report.files_copied,
                report.playlists_merged,
                report.stations_merged,
                report.conflicts,
                report.errors.len()
            );
            for err in &report.errors {
                eprintln!("  {err}");
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn backup_cli(args: &[String]) -> i32 {
    let Some(file) = opt_value(args, "--backup").filter(|d| !d.starts_with('-')) else {
        eprintln!("--backup needs a FILE\n{USAGE}");
        return 2;
    };
    let include_secrets = args.iter().any(|a| a == "--include-secrets");
    let path = Path::new(&file);
    match create_backup(path, include_secrets) {
        Ok(backup) => {
            let extras = [
                &backup.settings,
                &backup.session,
                &backup.bookmarks,
                &backup.lastfm,
            ]
            .iter()
            .filter(|entry| entry.is_some())
            .count();
            println!(
                "wrote backup {}: {} track(s), {} playlist(s), {} station(s), {} extra file(s), secrets={}",
                path.display(),
                backup.library.tracks.len(),
                backup.library.playlists.len(),
                backup.radio.stations.len(),
                extras,
                include_secrets
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn restore_cli(args: &[String]) -> i32 {
    let Some(file) = opt_value(args, "--restore").filter(|d| !d.starts_with('-')) else {
        eprintln!("--restore needs a FILE\n{USAGE}");
        return 2;
    };
    let path = Path::new(&file);
    let backup: Option<LibraryBackup> = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    match restore_backup(path) {
        Ok(()) => {
            if let Some(backup) = backup {
                println!(
                    "restored backup {}: {} track(s), {} playlist(s), {} station(s)",
                    path.display(),
                    backup.library.tracks.len(),
                    backup.library.playlists.len(),
                    backup.radio.stations.len()
                );
            } else {
                println!("restored backup {}", path.display());
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn play_headless(args: &[String]) -> i32 {
    let Some(pos) = args.iter().position(|a| a == "--play") else {
        return 2;
    };
    let Some(file) = args.get(pos + 1).filter(|a| !a.starts_with('-')) else {
        eprintln!("--play needs a FILE\n{USAGE}");
        return 2;
    };
    let path = Path::new(file);
    let track = match read_track(path, None) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 3;
        }
    };
    let mut audio = soundgiraffe::audio::AudioEngine::new();
    if let Err(e) = audio.play(soundgiraffe::audio::MediaSource::File(track.path.clone())) {
        eprintln!("{e}");
        return 3;
    }
    println!(
        "playing {} — {}",
        track.display_artist(),
        track.display_title()
    );
    while !audio.poll() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    0
}

fn run_sync_server(args: &[String]) -> i32 {
    let mut settings = Settings::load(&soundgiraffe::settings::path_from_env());
    if let Some(token) = opt_value(args, "--sync-token") {
        settings.sync_token = token;
    }
    if let Some(bind) = opt_value(args, "--bind") {
        settings.sync_bind = bind;
    }
    if let Some(port) = opt_value(args, "--port").and_then(|p| p.parse::<u16>().ok()) {
        settings.sync_port = port;
    }
    ensure_sync_token(&mut settings);
    let state = SyncState {
        library: Arc::new(Mutex::new(Library::load(&Library::path()))),
        radio: Arc::new(Mutex::new(RadioLibrary::load(&RadioLibrary::path()))),
        now_playing: Arc::new(Mutex::new(NowPlaying::default())),
        token: settings.sync_token.clone(),
        ..SyncState::default()
    };
    let bind = if opt_value(args, "--bind").is_some() {
        settings.sync_bind.clone()
    } else {
        "127.0.0.1".to_string()
    };
    match SyncServer::start(&bind, settings.sync_port, state) {
        Ok(mut server) => {
            println!(
                "SoundGiraffe sync on {} token={}",
                server.addr(),
                settings.sync_token
            );
            let _ = ctrl_c_wait();
            server.stop();
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn ctrl_c_wait() -> std::io::Result<()> {
    // Wait indefinitely until the process is terminated (Ctrl-C / SIGTERM).
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn run_mcp() -> i32 {
    eprintln!("[mcp] soundgiraffe MCP server on stdio (one JSON-RPC message per line)");
    let mut server = soundgiraffe::mcp::McpServer::new();
    server.serve_stdio();
    eprintln!("[mcp] stdin closed, exiting");
    0
}

fn install_desktop() -> std::io::Result<Vec<PathBuf>> {
    if cfg!(any(windows, target_os = "macos")) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "--install-desktop is for Linux and BSD desktops",
        ));
    }
    let data_home = desktop::data_home(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "neither XDG_DATA_HOME nor HOME is set",
            )
        })?;
    desktop::install(&data_home, &std::env::current_exe()?)
}

fn run_gui(path: Option<String>) {
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../packaging/macos/icon.png");
    #[cfg(not(target_os = "macos"))]
    let png = desktop::WINDOW_ICON_PNG;
    let icon = eframe::icon_data::from_png_bytes(png).expect("the compiled-in icon is a valid PNG");
    let initial = Settings::load(&soundgiraffe::settings::path_from_env());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([
                initial.window_w.max(800) as f32,
                initial.window_h.max(600) as f32,
            ])
            .with_title("SoundGiraffe")
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "SoundGiraffe",
        options,
        Box::new(move |_cc| {
            let mut app = SoundGiraffeApp::default();
            app.init();
            app.system_theme = desktop::system_theme();
            if let Some(path) = path {
                let p = PathBuf::from(&path);
                if p.is_dir() {
                    app.settings.music_folders.push(path.clone());
                    app.scan(vec![p.to_string_lossy().into_owned()]);
                } else if p.is_file() {
                    if let Ok(track) = read_track(&p, None) {
                        let id = track.id.clone();
                        let was_present = app.library.lock().unwrap().track_by_id(&id).is_some();
                        if !was_present {
                            app.library.lock().unwrap().tracks.push(track);
                        }
                        let ids = vec![id];
                        app.set_queue(ids, 0);
                    } else if p.extension().is_some_and(|e| e == "m3u" || e == "m3u8")
                        && let Ok(text) = std::fs::read_to_string(&p)
                    {
                        let base = p.parent().unwrap_or(Path::new("."));
                        let (name, ids) = {
                            let mut lib = app.library.lock().unwrap();
                            lib.import_m3u(&text, base)
                        };
                        app.library
                            .lock()
                            .unwrap()
                            .create_playlist(&name, ids.clone());
                        app.persist_library();
                        if ids.first().is_some() {
                            app.set_queue(ids, 0);
                        }
                    } else if p
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("sgpl"))
                        && let Ok(sgpl) = soundgiraffe::sgpl::SgplPlaylist::load(&p)
                    {
                        let base = p.parent().unwrap_or(Path::new("."));
                        let ids =
                            import_sgpl_into_library(&mut app.library.lock().unwrap(), &sgpl, base);
                        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
                        let name = if sgpl.name.trim().is_empty() {
                            stem.to_string()
                        } else {
                            sgpl.name.clone()
                        };
                        app.library
                            .lock()
                            .unwrap()
                            .create_playlist(&name, ids.clone());
                        app.persist_library();
                        if ids.first().is_some() {
                            app.set_queue(ids, 0);
                        }
                    } else if matches!(
                        p.extension().and_then(|e| e.to_str()),
                        Some("wsz" | "zip" | "sgskin" | "json")
                    ) && let Ok(pack) = soundgiraffe::skins::SkinPack::load(&p)
                    {
                        app.skin_pack = pack;
                        app.skin_name = p.to_string_lossy().into_owned();
                    }
                }
                let _ = track_id(&path);
            }
            Ok(Box::new(app))
        }),
    )
    .expect("failed to run eframe");
}
