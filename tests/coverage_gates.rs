//! Compile-time and runtime gates over the crate's public module surface.
//!
//! The `const` block type-checks every exported type, constant and function
//! signature without executing any code; the `#[test]` functions exercise the
//! core APIs locally inside a temporary sandbox with no network access.

mod common;

use common::Sandbox;
use eframe::egui::{Color32, Context, Painter, Rect, Theme, ThemePreference, Ui, Visuals};
use serde_json::json;
use soundgiraffe::{
    advanced, app, audio, audio_edit, bookmarks, compat, desktop, dsp, formats, fx, id3, lastfm,
    library, mcp, multitrack, party, paths, plugins, podcasts, radio, recorder, session, settings,
    sgpl, skins, sync, tagwrite, theme, undo, usb_sync, waveform, web,
};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

struct DummySource;

impl Iterator for DummySource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        None
    }
}

impl rodio::Source for DummySource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        rodio::ChannelCount::new(1).unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        rodio::SampleRate::new(44_100).unwrap()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}

const _: () = {
    // Constants exported by library modules.
    const _: usize = bookmarks::MAX_BOOKMARKS;
    const _: u32 = compat::LADSPA_PORT_INPUT;
    const _: u32 = compat::LADSPA_PORT_OUTPUT;
    const _: u32 = compat::LADSPA_PORT_CONTROL;
    const _: u32 = compat::LADSPA_PORT_AUDIO;
    const _: &[u8] = desktop::ICON_PNG;
    const _: &[u8] = desktop::WINDOW_ICON_PNG;
    const _: [f32; 10] = dsp::BAND_HZ;
    const _: usize = dsp::SPECTRUM_BARS;
    const _: usize = dsp::SCOPE_SAMPLES;
    const _: usize = dsp::FFT_SIZE;
    const _: &[&str] = dsp::MixerConfig::PRESET_NAMES;
    const _: &[&str] = fx::FxConfig::PRESET_NAMES;
    const _: &str = library::BACKUP_FORMAT;
    const _: u32 = library::BACKUP_VERSION;
    const _: &str = multitrack::SESSION_FORMAT;
    const _: u32 = multitrack::SESSION_VERSION;
    const _: &str = multitrack::SESSION_EXTENSION;
    const _: u64 = multitrack::MAX_MIXDOWN_MS;
    const _: usize = multitrack::MAX_MIXDOWN_BYTES;
    const _: u32 = plugins::ABI_VERSION;
    const _: &[u8] = plugins::ENTRY_SYMBOL;
    const _: usize = plugins::MAX_PLUGIN_OUTPUT;
    const _: &str = sgpl::SGPL_FORMAT;
    const _: u32 = sgpl::SGPL_VERSION;
    const _: u32 = sgpl::MIN_SUPPORTED_VERSION;
    const _: u32 = sgpl::MAX_SUPPORTED_VERSION;
    const _: [u32; 10] = settings::EQ_BANDS_HZ;
    const _: u32 = sync::API_VERSION;
    const _: u16 = sync::DISCOVERY_PORT;
    const _: usize = undo::DEFAULT_LIMIT;
    const _: u32 = usb_sync::BUNDLE_VERSION;
    const _: &str = usb_sync::MANIFEST_NAME;
    const _: &str = formats::FORMATS[0].name;
};

// Every `const _: fn() = || { ... };` is type-checked at compile time and never
// executed, so it proves the exported API signatures without running any code.
const _: fn() = || {
    // advanced
    let _: advanced::QueryTerm = advanced::QueryTerm {
        field: None,
        op: "=".to_string(),
        value: "x".to_string(),
    };
    let _: fn(&str) -> Vec<advanced::QueryTerm> = advanced::parse_query;
    let _: fn(&library::Track, &[advanced::QueryTerm]) -> bool = advanced::matches_terms;
    let _: fn(&[library::Track]) -> Vec<Vec<String>> = advanced::find_duplicates;
    let _: fn(&str, &[library::Track]) -> String = advanced::export_xspf;
    let _: fn(&[library::Track]) -> String = advanced::export_pls;
    let _: fn(&str) -> Vec<String> = advanced::parse_pls;
    let _: fn(&str) -> Vec<String> = advanced::parse_xspf;

    // app
    let _: fn(&mut app::SoundGiraffeApp) = app::SoundGiraffeApp::init;
    let _: fn(&app::SoundGiraffeApp) -> theme::Skin = app::SoundGiraffeApp::current_skin;
    let _: fn(&app::SoundGiraffeApp) -> bool = app::SoundGiraffeApp::is_winamp;
    let _: fn(&app::SoundGiraffeApp) = app::SoundGiraffeApp::persist_library;
    let _: Option<app::WebResult> = None;

    // audio
    let _: audio::MediaSource = audio::MediaSource::File(String::new());
    let _: audio::MediaSource = audio::MediaSource::Stream(String::new());
    let _: audio::PlaybackStatus = audio::PlaybackStatus::Stopped;
    let _: fn() -> audio::AudioEngine = audio::AudioEngine::new;
    let _: fn(&mut audio::AudioEngine, audio::MediaSource) -> Result<(), String> =
        audio::AudioEngine::play;
    let _: fn(&mut audio::AudioEngine) = audio::AudioEngine::pause;
    let _: fn(&mut audio::AudioEngine) = audio::AudioEngine::resume;
    let _: fn(&mut audio::AudioEngine) = audio::AudioEngine::toggle_pause;
    let _: fn(&mut audio::AudioEngine) = audio::AudioEngine::stop;
    let _: fn(&mut audio::AudioEngine, std::time::Duration) -> Result<(), String> =
        audio::AudioEngine::seek;
    let _: fn(&mut audio::AudioEngine, f32) = audio::AudioEngine::set_volume;
    let _: fn(&audio::AudioEngine) -> f32 = audio::AudioEngine::volume;
    let _: fn(&audio::AudioEngine) -> audio::PlaybackStatus = audio::AudioEngine::status;
    let _: fn(&mut audio::AudioEngine) -> bool = audio::AudioEngine::poll;

    // audio_edit
    let _: audio_edit::EditOp = audio_edit::EditOp::FadeIn { ms: 10 };
    let _: audio_edit::EditOp = audio_edit::EditOp::FadeOut { ms: 10 };
    let _: audio_edit::EditOp = audio_edit::EditOp::Normalize { target_dbfs: -1.0 };
    let _: audio_edit::EditOp = audio_edit::EditOp::Reverse;
    let _: audio_edit::EditOp = audio_edit::EditOp::Trim {
        start_ms: 0,
        end_ms: 100,
    };
    let _: audio_edit::EditOp = audio_edit::EditOp::Gain { db: 1.0 };
    let _: audio_edit::EditOp = audio_edit::EditOp::Silence {
        start_ms: 0,
        end_ms: 10,
    };
    let _: fn(&mut [f32], u16, u32, &audio_edit::EditOp) -> Result<(), String> =
        audio_edit::apply_edit;
    let _: fn(&mut [f32], u16, u32, &[audio_edit::EditOp]) -> Result<(), String> =
        audio_edit::apply_chain;
    let _: fn(&Path, usize) -> Result<(Vec<f32>, u16, u32), String> = audio_edit::decode_samples;
    let _: fn(&[f32], u16, u32, &Path) -> Result<PathBuf, String> = audio_edit::render_to_file;

    // bookmarks
    let _: bookmarks::Bookmark = bookmarks::Bookmark {
        id: String::new(),
        track_id: String::new(),
        label: String::new(),
        position_ms: 0,
        created_ms: 0,
    };
    let _: bookmarks::BookmarkStore = bookmarks::BookmarkStore::default();
    let _: fn() -> PathBuf = bookmarks::BookmarkStore::path;
    let _: fn(&Path) -> bookmarks::BookmarkStore = bookmarks::BookmarkStore::load;
    let _: fn(&bookmarks::BookmarkStore, &Path) -> std::io::Result<()> =
        bookmarks::BookmarkStore::save;
    let _: fn(&str) -> Option<u64> = bookmarks::parse_time;
    let _: fn(&str) -> Option<i64> = bookmarks::parse_seek;
    let _: fn(u64) -> String = bookmarks::format_time;

    // compat
    let _: compat::CompatKind = compat::CompatKind::Unknown;
    let _: fn(&Path) -> compat::CompatKind = compat::detect_compat;
    let _: fn(&str) -> Option<&'static str> = compat::map_effect_to_preset;
    let _: fn(&str) -> compat::AudacityChain = compat::AudacityChain::parse;
    let _: fn(&str) -> compat::NyquistHeader = compat::NyquistHeader::parse;
    let _: fn(&str) -> bool = compat::NyquistHeader::is_valid_header;
    let _: fn(&Path) -> Result<compat::WinampDspInfo, String> = compat::probe_winamp_dsp;
    let _: fn(&Path) -> Result<compat::XmmsEffectInfo, String> = compat::probe_xmms_effect;
    let _: fn(&Path) -> Result<(), String> = compat::probe_windows_com_script;
    let _: compat::LadspaPortDescriptor;
    let _: compat::LadspaDescriptor;
    let _: compat::LadspaPortInfo;
    let _: compat::LadspaInfo;
    let _: compat::LadspaPlugin;
    let _: compat::LadspaInstance;

    // desktop
    let _: fn() -> Option<Theme> = desktop::system_theme;
    let _: fn(&str) -> (&'static str, &'static str) = desktop::theme_setting;
    let _: fn(&str) -> Option<Theme> = desktop::parse_theme;
    let _: fn(Option<OsString>, Option<OsString>) -> Option<PathBuf> = desktop::data_home;
    let _: fn(&Path, &Path) -> std::io::Result<Vec<PathBuf>> = desktop::install;
    let _: fn(&Path) -> std::io::Result<String> = desktop::menu_entry;

    // dsp
    let _: dsp::MixerConfig = dsp::MixerConfig::default();
    let _: fn(&settings::Settings) -> dsp::MixerConfig = dsp::MixerConfig::from_settings;
    let _: fn(&str) -> Option<[f32; 10]> = dsp::MixerConfig::preset;
    let _: dsp::Analyser = dsp::Analyser::new();
    let _: fn(&dsp::Analyser) -> [f32; dsp::SPECTRUM_BARS] = dsp::Analyser::bands;
    let _: fn(&dsp::Analyser) -> Vec<f32> = dsp::Analyser::waveform;
    let _: fn(&dsp::Analyser) -> f32 = dsp::Analyser::peak_level;
    let _: fn() = || {
        let _: dsp::MixerSource<DummySource>;
    };

    // formats
    let _: formats::AudioFormat = formats::FORMATS[0];
    let _: fn(&str) -> Option<&'static formats::AudioFormat> = formats::by_extension;
    let _: fn(&Path) -> Option<&'static formats::AudioFormat> = formats::for_path;
    let _: fn() -> Vec<&'static str> = formats::extensions;

    // fx
    let _: fx::CompressorConfig;
    let _: fx::DelayConfig;
    let _: fx::ReverbConfig;
    let _: fx::FxConfig = fx::FxConfig::default();
    let _: fn(&str) -> Option<fx::FxConfig> = fx::FxConfig::preset;
    let _: fn(&str) -> fx::FxConfig = fx::FxConfig::from_preset;
    let _: fn(f32, f32) -> f32 = fx::compressor_makeup_db;
    let _: fx::FxMeters = fx::FxMeters::new();
    let _: fn(&fx::FxMeters) -> (f32, f32, f32, f32) = fx::FxMeters::snapshot;
    let _: fn() = || {
        let _: fx::FxChain<DummySource>;
    };

    // id3
    let _: id3::Id3Tag = id3::Id3Tag::default();
    let _: id3::CoverArt;
    let _: fn(&[u8]) -> Result<id3::Id3Tag, String> = id3::parse_id3v2;
    let _: fn(&[u8]) -> Result<id3::Id3Tag, String> = id3::parse_id3v1;
    let _: fn(&Path) -> Result<id3::Id3Tag, String> = id3::read_file;

    // lastfm
    let _: lastfm::LastFmConfig = lastfm::LastFmConfig::default();
    let _: fn() -> PathBuf = lastfm::config_path;
    let _: fn(&lastfm::LastFmConfig) -> Result<(), String> = lastfm::LastFmConfig::save;
    let _: fn(&BTreeMap<String, String>, &str) -> String = lastfm::api_signature;
    let _: fn(&BTreeMap<String, String>) -> String = lastfm::form_encode;
    let _: fn(
        &str,
        &BTreeMap<String, String>,
        &lastfm::LastFmConfig,
    ) -> Result<serde_json::Value, String> = lastfm::signed_request;
    let _: fn(u64, u64) -> bool = lastfm::should_scrobble;
    let _: fn(&str, &str, &lastfm::LastFmConfig) -> Result<serde_json::Value, String> =
        lastfm::love_track;
    let _: fn(&str, &str, &lastfm::LastFmConfig) -> Result<serde_json::Value, String> =
        lastfm::unlove_track;
    let _: fn(&str, &str, &str) -> Result<serde_json::Value, String> = lastfm::track_info;
    let _: fn(&str, &str, &str) -> Result<serde_json::Value, String> = lastfm::similar_tracks;
    let _: fn(&str, &lastfm::LastFmConfig) -> Result<serde_json::Value, String> =
        lastfm::auth_get_session;
    let _: fn() = || {
        let cfg = lastfm::LastFmConfig::default();
        let _ = lastfm::update_now_playing("a", "b", "c", 120u32, &cfg);
        let _ = lastfm::scrobble("a", "b", "c", 1u64, 120u32, &cfg);
    };

    // library
    let _: fn() -> Vec<&'static str> = library::supported_extensions;
    let _: library::Track;
    let _: library::AutoPlaylist = library::AutoPlaylist::default();
    let _: library::Playlist;
    let _: library::Library = library::Library::default();
    let _: library::ScanReport = library::ScanReport::default();
    let _: library::LibraryBackup = library::LibraryBackup::default();
    let _: fn(&Path, bool) -> Result<library::LibraryBackup, String> = library::create_backup;
    let _: fn(&Path) -> Result<(), String> = library::restore_backup;
    let _: fn(&Path) -> bool = library::is_audio_file;
    let _: fn(&str) -> String = library::track_id;
    let _: fn() -> u64 = library::now_secs;
    let _: fn(&Path, Option<&library::Track>) -> Result<library::Track, String> =
        library::read_track;
    let _: library::SortKey;
    let _: fn(u64) -> String = library::format_duration;

    // mcp
    let _: mcp::McpServer = mcp::McpServer::new();
    let _: fn(&mut mcp::McpServer) = mcp::McpServer::serve_stdio;
    let _: fn(&mut mcp::McpServer, &serde_json::Value) -> Option<serde_json::Value> =
        mcp::McpServer::handle;

    // multitrack
    let _: multitrack::TrackClip = multitrack::TrackClip::default();
    let _: fn() -> multitrack::TrackLane = || multitrack::TrackLane::new("1", "Lane");
    let _: fn() -> multitrack::MultitrackSession = || multitrack::MultitrackSession::new("Gate");
    let _: multitrack::MixdownReport;
    let _: fn(&multitrack::MultitrackSession, &Path) -> Result<multitrack::MixdownReport, String> =
        multitrack::render_mixdown;
    let _: fn(&multitrack::MultitrackSession) -> u64 = multitrack::MultitrackSession::duration_ms;
    let _: fn(&multitrack::MultitrackSession) -> Vec<&multitrack::TrackLane> =
        multitrack::MultitrackSession::active_tracks;
    let _: fn(&multitrack::MultitrackSession) -> Result<(), String> =
        multitrack::MultitrackSession::save;

    // party
    let _: party::PartyConfig = party::PartyConfig::default();
    let _: party::PartyState = party::PartyState::default();
    let _: fn(
        &mut party::PartyState,
        &[library::Track],
        &party::PartyConfig,
        u64,
    ) -> Option<String> = party::PartyState::next_track;
    let _ = |state: &mut party::PartyState| state.record_play(String::new(), 0);
    let _: fn(&mut party::PartyState) = party::PartyState::reset;
    let _: fn(&party::PartyState) -> usize = party::PartyState::history_len;

    // paths
    let _: fn() -> PathBuf = paths::config_dir;
    let _: fn(&str) -> PathBuf = paths::file;
    let _: fn() -> std::io::Result<PathBuf> = paths::ensure_config_dir;
    let _: fn() -> PathBuf = paths::cache_dir;

    // plugins
    let _: plugins::SgTrackView;
    let _: plugins::SgPluginDescriptor;
    let _: Option<Box<dyn plugins::SoundGiraffePlugin>> = None;
    let _: plugins::DeclarativePlugin;
    let _: plugins::PluginInfo;
    let _: plugins::PluginHost = plugins::PluginHost::new();
    let _: fn(&str) -> HashMap<String, String> = plugins::parse_manifest;
    let _: fn() -> Vec<PathBuf> = plugins::default_plugin_dirs;
    let _: fn(&mut plugins::PluginHost, &[String]) -> Vec<String> = plugins::load_defaults;
    let _: fn(&str) -> String = plugins::native_library_name;

    // podcasts
    let _: podcasts::Episode = podcasts::Episode::default();
    let _: podcasts::Feed = podcasts::Feed::default();
    let _: fn() -> PathBuf = podcasts::feeds_file;
    let _: fn(&str) -> Result<podcasts::Feed, String> = podcasts::fetch_feed;
    let _: fn(&str) -> Result<podcasts::Feed, String> = podcasts::parse_feed;
    let _: fn(&Path) -> Vec<String> = podcasts::load_feeds;
    let _: fn(&Path, &[String]) -> std::io::Result<()> = podcasts::save_feeds;

    // radio
    let _: radio::Station;
    let _: radio::RadioLibrary = radio::RadioLibrary::with_defaults();
    let _: fn() -> Vec<radio::Station> = radio::default_stations;
    let _: fn(&str, &str, &str, usize) -> Result<Vec<radio::Station>, String> =
        radio::search_directory;
    let _: fn(&serde_json::Value) -> radio::Station = radio::station_from_json;
    let _: fn(&str) -> Result<Vec<(String, String)>, String> = radio::probe_stream_metadata;
    let _: fn(&str) -> Result<String, String> = radio::resolve_playlist_url;

    // recorder
    let _: recorder::PcmBitDepth;
    let _: recorder::RecordFormat;
    let _: recorder::WavCompression;
    let _: recorder::RecorderConfig;
    let _: recorder::Recording = recorder::Recording::default();
    let _: fn(&[u8], recorder::RecordFormat) -> bool = recorder::is_valid_magic;
    let _: fn(&[u8]) -> Result<(Vec<f32>, u16, u32), String> = recorder::decode_wav;
    let _: fn(&[u8]) -> Result<(Vec<f32>, u16, u32), String> = recorder::decode_au;
    let _: fn(&[f32], u16, u32) -> Result<Vec<u8>, String> = recorder::encode_wav;
    let _: fn(&[f32], u16, u32, recorder::RecordFormat) -> Result<Vec<u8>, String> =
        recorder::encode_audio;
    let _: fn(&Path, &[f32], u16, u32, recorder::RecordFormat) -> Result<PathBuf, String> =
        recorder::write_audio;
    let _: fn(&recorder::RecorderConfig) -> Result<recorder::Recording, String> =
        recorder::record_default_input;

    // session
    let _: session::SessionState = session::SessionState::default();
    let _: fn() -> PathBuf = session::path;
    let _: fn(&Path) -> session::SessionState = session::load;
    let _: fn(&Path, &session::SessionState) -> std::io::Result<()> = session::save;
    let _: fn(&str) -> library::SortKey = session::sort_key_from_str;
    let _: fn(library::SortKey) -> &'static str = session::sort_key_to_str;
    let _: fn(&str) -> &'static str = session::view_from_str;
    let _: fn(&str) -> &'static str = session::view_to_str;

    // settings
    let _: settings::Settings = settings::Settings::default();
    let _: fn(&Path) -> settings::Settings = settings::Settings::load;
    let _: fn(&settings::Settings, &Path) -> std::io::Result<()> = settings::Settings::save;
    let _: fn() -> PathBuf = settings::path_from_env;
    let _: fn(&mut settings::Settings) -> bool = settings::ensure_sync_token;
    let _: fn() -> Option<OsString> = settings::data_home_from_env;

    // sgpl
    let _: sgpl::RepeatMode;
    let _: sgpl::MixingDirectives;
    let _: sgpl::SgplEntry = sgpl::SgplEntry::default();
    let _: sgpl::Rule;
    let _: sgpl::RuleBoost = sgpl::RuleBoost::default();
    let _: sgpl::SortBy;
    let _: sgpl::RuleSet;
    let _: sgpl::SgplPlaylist = sgpl::SgplPlaylist::new("Gate");
    let _: fn(u32) -> bool = sgpl::is_supported_version;
    let _: fn(&sgpl::RuleSet, &[library::Track], &library::Library) -> Vec<String> = sgpl::evaluate;

    // skins
    let _: skins::SkinPalette = skins::SkinPalette::winamp_classic();
    let _: skins::SkinPack = skins::builtin_pack("winamp-classic");
    let _: fn() -> Vec<(String, PathBuf)> = skins::available_skins;
    let _: fn(&Path) -> Result<skins::SkinPack, String> = skins::install_skin;
    let _: fn(&str) -> Option<skins::SkinPack> = skins::installed_skin_by_name;
    let _: fn(&skins::SkinPack) -> Visuals = skins::visuals_for_pack;
    let _: fn(&skins::SkinPack) -> Visuals = skins::palette_visuals;
    let _: fn(bool) -> Theme = skins::theme_from_dark;

    // sync
    let _: sync::NowPlaying = sync::NowPlaying::default();
    let _: sync::SyncState;
    let _: sync::SyncServer;
    let _: fn() -> u16 = sync::discover_beacon_port;
    let _: fn(&str, u16, sync::SyncState) -> Result<sync::SyncServer, String> =
        sync::SyncServer::start;
    let _: fn(&sync::SyncServer) -> &str = sync::SyncServer::addr;
    let _: fn(&mut sync::SyncServer) = sync::SyncServer::stop;

    // tagwrite
    let _: tagwrite::TagEdits = tagwrite::TagEdits::default();
    let _: fn(&Path, &tagwrite::TagEdits) -> Result<(), String> = tagwrite::write_tags;
    let _: fn(&Path) -> Result<tagwrite::TagEdits, String> = tagwrite::auto_tag_filename;

    // theme
    let _: theme::Pref = ThemePreference::System;
    let _: theme::UiColors;
    let _: theme::Skin = theme::Skin::WinampClassic;
    let _: theme::ClassicColors;
    let _: fn(theme::Skin) -> skins::SkinPalette = theme::classic_palette;
    let _: fn() -> Visuals = theme::light_visuals;
    let _: fn() -> Visuals = theme::dark_visuals;
    let _: fn(bool) -> Visuals = theme::winamp_visuals;
    let _: fn(Color32, Color32, f32) -> Color32 = theme::mix_colors;
    let _: fn(&skins::SkinPalette) -> theme::ClassicColors = theme::classic_colors;
    let _: fn(&skins::SkinPalette) -> Visuals = theme::classic_visuals;
    let _: fn(&Visuals) -> theme::ClassicColors = theme::classic_colors_from_visuals;
    let _: fn(&Painter, Rect, theme::ClassicColors, bool) = theme::draw_bevel;
    let _: fn(&Visuals) -> theme::UiColors = theme::ui_colors;
    let _: fn(&Context, theme::Skin) = theme::apply_style;
    let _: fn(&Context, ThemePreference, Option<Theme>, theme::Skin) -> bool = theme::apply_theme;
    let _: fn(&str) -> ThemePreference = theme::preference_from_str;
    let _: fn(ThemePreference) -> &'static str = theme::preference_to_str;
    let _ = |ui: &mut Ui| {
        theme::card(ui, false, |_| {});
        theme::lcd_panel(ui, |_| {});
        theme::lcd_panel_with_palette(ui, &skins::SkinPalette::winamp_classic(), |_| {});
    };

    // undo
    let _: undo::UndoEntry<String>;
    let _: fn(usize) -> undo::UndoManager<String> = undo::UndoManager::new;
    let _: fn(&undo::UndoManager<String>) -> bool = undo::UndoManager::can_undo;
    let _: fn(&undo::UndoManager<String>) -> bool = undo::UndoManager::can_redo;

    // usb_sync
    let _: usb_sync::RadioStation;
    let _: usb_sync::UsbManifest = usb_sync::UsbManifest::default();
    let _: usb_sync::UsbImportReport = usb_sync::UsbImportReport::default();
    let _: fn(
        &Path,
        &library::Library,
        &radio::RadioLibrary,
        &str,
    ) -> Result<usb_sync::UsbManifest, String> = usb_sync::export_bundle;
    let _: fn(
        &Path,
        &mut library::Library,
        &mut radio::RadioLibrary,
        &str,
    ) -> Result<usb_sync::UsbImportReport, String> = usb_sync::import_bundle;
    let _: fn(&Path) -> Result<usb_sync::UsbManifest, String> = usb_sync::bundle_status;

    // waveform
    let _: waveform::WaveformPeaks;
    let _: waveform::LoopRegion = waveform::LoopRegion::default();
    let _: fn(&[f32], usize, u32) -> waveform::WaveformPeaks = waveform::analyze_samples;
    let _: fn(&Path, usize) -> Result<waveform::WaveformPeaks, String> = waveform::analyze_file;
    let _: fn(f32, f32, f32, u64, u64) -> u64 = waveform::pixel_to_ms;
    let _: fn(u64, f32, f32, u64, u64) -> f32 = waveform::ms_to_pixel;
    let _: fn(u64, u32) -> String = waveform::timecode;
    let _: fn(f32) -> f32 = waveform::peak_dbfs;

    // web
    let _: fn() -> &'static ureq::Agent = web::agent;
    let _: fn(&str, u64) -> Result<Vec<u8>, String> = web::get_bounded;
    let _: fn(&str) -> Result<serde_json::Value, String> = web::get_json;
    let _: fn(&str, u64) -> Result<serde_json::Value, String> = web::get_json_bounded;
    let _: fn(&str) -> String = web::url_encode;
    let _: fn(&str) -> Option<PathBuf> = web::cached_cover_exists;
    let _: fn(&str) = web::clear_cover_cache;
    let _: fn(&str) = web::clear_lyrics_cache;
    let _: fn(&str, &str, &str) -> Result<PathBuf, String> = web::fetch_cover;
    let _: fn(&[u8]) -> bool = web::looks_like_image;
    let _: fn(&str) -> Vec<(u64, String)> = web::parse_lrc;
    let _: fn(&str) -> String = web::plain_lyrics;
    let _: fn(&[(u64, String)], u64) -> Option<usize> = web::active_lyric_line;
    let _: fn() = || {
        let _ = web::fetch_lyrics("id", "artist", "title", "album", 120);
    };
};

#[test]
fn audio_edit_api() {
    let sb = Sandbox::new("gates-audio-edit");
    let mut samples = vec![1.0_f32; 100];
    audio_edit::apply_edit(
        &mut samples,
        1,
        1000,
        &audio_edit::EditOp::FadeIn { ms: 50 },
    )
    .unwrap();
    assert_eq!(samples[0], 0.0);
    assert_eq!(samples[50], 1.0);
    audio_edit::apply_chain(
        &mut samples,
        1,
        1000,
        &[audio_edit::EditOp::Gain { db: -6.0 }],
    )
    .unwrap();
    assert!(samples[99] < 1.0);

    let wav = recorder::encode_wav(&[0.0, 0.5, -0.5, 0.0], 1, 8000).unwrap();
    let path = sb.path("gate.wav");
    std::fs::write(&path, &wav).unwrap();
    let (decoded, channels, rate) = audio_edit::decode_samples(&path, 1024).unwrap();
    assert_eq!((channels, rate), (1, 8000));
    assert_eq!(decoded.len(), 4);
    let out = audio_edit::render_to_file(&decoded, channels, rate, &sb.path("out.wav")).unwrap();
    assert!(out.exists());
}

#[test]
fn bookmarks_api() {
    let sb = Sandbox::new("gates-bookmarks");
    assert_eq!(bookmarks::parse_time("1:30.250"), Some(90_250));
    assert_eq!(bookmarks::parse_seek("-15s"), Some(-15_000));
    assert_eq!(bookmarks::format_time(90_250), "01:30.250");
    let mut store = bookmarks::BookmarkStore::default();
    let id = store.add("track-1", "chorus", 90_000).id.clone();
    assert_eq!(store.for_track("track-1").len(), 1);
    assert_eq!(store.nearest_before("track-1", 95_000).unwrap().id, id);
    store.save(&sb.path("bookmarks.json")).unwrap();
    assert_eq!(
        bookmarks::BookmarkStore::load(&sb.path("bookmarks.json"))
            .bookmarks
            .len(),
        1
    );
    assert_eq!(bookmarks::BookmarkStore::path(), sb.path("bookmarks.json"));
}

#[test]
fn lastfm_api() {
    let sb = Sandbox::new("gates-lastfm");
    let cfg = lastfm::LastFmConfig::default();
    assert!(!cfg.enabled);
    assert_eq!(lastfm::config_path(), sb.path("lastfm.json"));
    let params = BTreeMap::new();
    assert_eq!(
        lastfm::api_signature(&params, "abc"),
        "900150983cd24fb0d6963f7d28e17f72"
    );
    assert_eq!(lastfm::form_encode(&params), "");
    assert!(!lastfm::should_scrobble(10_000, 60_000));
    assert!(lastfm::should_scrobble(30_000, 60_000));
    assert!(lastfm::should_scrobble(240_000, 600_000));
    cfg.save().unwrap();
    assert!(lastfm::LastFmConfig::load().api_key.is_empty());
}

#[test]
fn multitrack_api() {
    let sb = Sandbox::new("gates-multitrack");
    assert_eq!(multitrack::SESSION_FORMAT, "soundgiraffe-multitrack");
    let mut session = multitrack::MultitrackSession::new("Gate");
    assert_eq!(session.version, multitrack::SESSION_VERSION);
    let mut lane = multitrack::TrackLane::new("lane-1", "Lead");
    lane.clips.push(multitrack::TrackClip::default());
    session.tracks.push(lane);
    assert_eq!(session.active_tracks().len(), 1);
    assert_eq!(session.duration_ms(), 0);
    let path = sb.path("gate.sgsession");
    session.save_path(&path).unwrap();
    assert_eq!(
        multitrack::MultitrackSession::load_path(&path)
            .unwrap()
            .name,
        "Gate"
    );
}

#[test]
fn party_api() {
    let cfg = party::PartyConfig::default();
    let mut state = party::PartyState::default();
    state.record_play("a", 1000);
    assert_eq!(state.history_len(), 1);
    assert!(state.next_track(&[], &cfg, 2000).is_none());
    state.reset();
    assert_eq!(state.history_len(), 0);
}

#[test]
fn playback_and_dsp_api() {
    let _sb = Sandbox::new("gates-playback");
    let mut engine = audio::AudioEngine::new();
    assert_eq!(engine.status(), audio::PlaybackStatus::Stopped);
    engine.set_volume(0.5);
    assert!((engine.volume() - 0.5).abs() < f32::EPSILON);
    assert_eq!(audio::MediaSource::File("a.wav".into()).label(), "a.wav");
    assert_eq!(
        audio::MediaSource::Stream("http://x".into()).label(),
        "http://x"
    );

    let analyser = dsp::Analyser::new();
    assert_eq!(analyser.bands().len(), dsp::SPECTRUM_BARS);
    assert!(analyser.peak_level() >= 0.0);
    assert_eq!(dsp::MixerConfig::preset("flat"), Some([0.0; 10]));
    assert_eq!(
        dsp::MixerConfig::from_settings(&settings::Settings::default())
            .eq_bands
            .len(),
        10
    );

    let fx_cfg = fx::FxConfig::from_preset("Dry");
    assert_eq!(fx_cfg, fx::FxConfig::default());
    assert!(fx::compressor_makeup_db(-18.0, 3.0) > 0.0);
    assert_eq!(fx::FxMeters::new().snapshot(), (0.0, 0.0, 0.0, 0.0));

    let peaks = waveform::analyze_samples(&[0.0, 0.5, -0.5, 1.0], 2, 1000);
    assert_eq!(peaks.buckets.len(), 2);
    assert_eq!(waveform::ms_to_pixel(0, 100.0, 1.0, 0, 1000), 0.0);
    assert_eq!(waveform::pixel_to_ms(50.0, 100.0, 1.0, 0, 1000), 500);
    assert_eq!(waveform::LoopRegion::default().duration_ms(), 0);
    assert!(waveform::peak_dbfs(1.0).abs() < f32::EPSILON);

    let wav = recorder::encode_wav(&[0.0, 0.25, -0.25, 0.0], 1, 8000).unwrap();
    assert!(recorder::is_valid_magic(&wav, recorder::RecordFormat::Wav));
    let (samples, ch, sr) = recorder::decode_wav(&wav).unwrap();
    assert_eq!((ch, sr, samples.len()), (1, 8000, 4));

    let mut undo: undo::UndoManager<String> = undo::UndoManager::new(undo::DEFAULT_LIMIT);
    undo.push("edit", "before".into());
    assert!(undo.can_undo());
    let entry = undo.undo("after".into()).unwrap();
    assert_eq!(entry.label, "edit");
    assert!(undo.can_redo());
}

#[test]
fn library_and_metadata_api() {
    let sb = Sandbox::new("gates-library");
    assert!(library::is_audio_file(Path::new("song.mp3")));
    assert!(!library::is_audio_file(Path::new("notes.txt")));
    assert_eq!(library::format_duration(90_250), "1:30");
    assert!(!library::track_id("a").is_empty());
    let mut lib = library::Library::default();
    assert!(lib.all_tracks().is_empty());
    let track = gate_track(&sb);
    lib.tracks.push(track.clone());
    assert_eq!(lib.track_by_id("t1").unwrap().title, "Song");
    assert_eq!(lib.sorted_tracks(library::SortKey::Title, true).len(), 1);
    assert!(!library::format_duration(1234).is_empty());

    let terms = advanced::parse_query("artist:Artist");
    assert_eq!(terms.len(), 1);
    assert!(advanced::matches_terms(&track, &terms));
    assert!(advanced::find_duplicates(&[track.clone()]).is_empty());
    assert!(!advanced::export_pls(&[track.clone()]).is_empty());
    assert_eq!(
        advanced::parse_pls(&advanced::export_pls(&[track.clone()])).len(),
        1
    );
    assert_eq!(
        advanced::parse_xspf(&advanced::export_xspf("Gate", &[track])).len(),
        1
    );

    assert!(formats::by_extension("mp3").is_some());
    assert!(formats::for_path(Path::new("A.FLAC")).is_some());
    assert!(formats::extensions().contains(&"wav"));
    assert!(id3::parse_id3v2(b"").is_err());
    assert!(id3::Id3Tag::default().title.is_none());
    assert_eq!(tagwrite::TagEdits::default(), tagwrite::TagEdits::default());
    assert!(sgpl::is_supported_version(sgpl::SGPL_VERSION));
    let pl = sgpl::SgplPlaylist::new("Gate");
    pl.validate().unwrap();
    let session_path = sb.path("session.json");
    session::save(&session_path, &session::SessionState::default()).unwrap();
    assert_eq!(session::load(&session_path).view, "tracks");
    assert_eq!(
        session::sort_key_to_str(session::sort_key_from_str("title")),
        "title"
    );
}

fn gate_track(sb: &Sandbox) -> library::Track {
    library::Track {
        id: "t1".into(),
        path: sb.path("t1.mp3").to_string_lossy().into_owned(),
        title: "Song".into(),
        artist: "Artist".into(),
        album_artist: "Artist".into(),
        album: "Album".into(),
        genre: "Rock".into(),
        year: 2024,
        track: 1,
        disc: 1,
        duration_ms: 180_000,
        size_bytes: 1024,
        rating: 4,
        play_count: 2,
        last_played: 0,
        lyrics: String::new(),
        comment: String::new(),
        cover_path: None,
    }
}

#[test]
fn host_and_settings_api() {
    let sb = Sandbox::new("gates-host");
    assert_eq!(paths::config_dir(), sb.dir);
    assert_eq!(paths::file("a.json"), sb.path("a.json"));
    assert_eq!(paths::ensure_config_dir().unwrap(), sb.dir);
    assert_eq!(paths::cache_dir(), sb.path("soundgiraffe"));
    let settings_path = settings::path_from_env();
    assert_eq!(settings_path, sb.path("settings.txt"));
    let mut cfg = settings::Settings::default();
    assert!(settings::ensure_sync_token(&mut cfg));
    assert!(!cfg.sync_token.is_empty());
    cfg.save(&settings_path).unwrap();
    assert_eq!(
        settings::Settings::load(&settings_path).sync_token,
        cfg.sync_token
    );
    assert_eq!(settings::EQ_BANDS_HZ.len(), 10);

    assert_eq!(desktop::ICON_PNG.len(), 52_295);
    assert!(desktop::ICON_PNG.starts_with(b"\x89PNG"));
    assert_eq!(
        desktop::theme_setting("GNOME").0,
        "org.gnome.desktop.interface"
    );
    assert!(desktop::data_home(None, None).is_none());
    assert_eq!(
        desktop::data_home(Some(OsString::from("/tmp/x")), None),
        Some(PathBuf::from("/tmp/x"))
    );

    let palette = skins::SkinPalette::winamp_classic();
    let pack = skins::builtin_pack("winamp-classic");
    assert_eq!(pack.palette.name, palette.name);
    assert_eq!(skins::theme_from_dark(true), Theme::Dark);
    assert_eq!(
        theme::classic_palette(theme::Skin::WinampClassic).name,
        palette.name
    );
    assert_eq!(
        theme::preference_to_str(theme::preference_from_str("dark")),
        theme::preference_to_str(ThemePreference::Dark)
    );
    assert_eq!(theme::ui_colors(&theme::dark_visuals()).accent.a(), 255);
    let _ = theme::light_visuals();
    let _ = theme::winamp_visuals(true);
}

#[test]
fn network_facing_api_without_network() {
    let sb = Sandbox::new("gates-web");
    assert!(radio::default_stations().len() >= 10);
    let station = radio::station_from_json(&json!({
        "name": "Gate FM",
        "url": "https://example.invalid/stream",
        "homepage": "",
        "favicon": "",
        "tags": [],
        "countrycode": "SE",
        "state": "",
        "language": "",
        "votes": 1,
        "codec": "MP3",
        "bitrate": 128,
        "stationuuid": "u1",
        "changeuuid": "c1",
        "url_resolved": "https://example.invalid/stream",
        "hls": 0,
        "lastcheckok": 1
    }));
    assert_eq!(station.name, "Gate FM");
    assert!(radio::RadioLibrary::with_defaults().stations.len() >= 10);

    let rss = "<rss><channel><title>Gate</title><item><title>Ep1</title></item></channel></rss>";
    let feed = podcasts::parse_feed(rss).unwrap();
    assert_eq!(feed.title, "Gate");
    assert_eq!(feed.episodes.len(), 1);
    let feeds_path = sb.path("podcasts.json");
    podcasts::save_feeds(&feeds_path, &["https://example.invalid/rss".into()]).unwrap();
    assert_eq!(podcasts::load_feeds(&feeds_path).len(), 1);
    assert_eq!(podcasts::feeds_file(), sb.path("podcasts.json"));

    assert_eq!(web::url_encode("a b&c"), "a+b%26c");
    let lines = web::parse_lrc("[00:01.00]Hello\n[00:02.50]World");
    assert_eq!(lines.len(), 2);
    assert_eq!(web::active_lyric_line(&lines, 1500), Some(0));
    assert!(web::plain_lyrics("[00:01.00]Hello").contains("Hello"));
    assert!(!web::looks_like_image(b"not an image"));
    assert!(web::cached_cover_exists("gate").is_none());
    web::clear_cover_cache("gate");
    web::clear_lyrics_cache("gate");
    let _ = web::agent();
}

#[test]
fn integration_api() {
    let sb = Sandbox::new("gates-integration");
    assert_eq!(
        compat::detect_compat(&sb.path("test.ny")),
        compat::CompatKind::Nyquist
    );
    assert_eq!(
        compat::detect_compat(&sb.path("test.xml")),
        compat::CompatKind::AudacityChain
    );
    assert_eq!(compat::map_effect_to_preset("Dry"), Some("Dry"));
    assert!(compat::NyquistHeader::is_valid_header(";nyquist plug-in"));

    let manifest = plugins::parse_manifest("Name=Gate\nVersion=1\n");
    assert_eq!(manifest.get("Name").map(String::as_str), Some("Gate"));
    assert!(
        plugins::native_library_name("gate").ends_with(".so")
            || plugins::native_library_name("gate").ends_with(".dll")
            || plugins::native_library_name("gate").ends_with(".dylib")
    );
    let host = plugins::PluginHost::new();
    assert!(host.info().is_empty());
    let _ = plugins::default_plugin_dirs();

    assert!(sync::discover_beacon_port() >= 1024);
    let _ = sync::NowPlaying::default();

    let lib = library::Library::default();
    let radio = radio::RadioLibrary::with_defaults();
    let manifest = usb_sync::export_bundle(&sb.path("usb"), &lib, &radio, "gate-device").unwrap();
    assert_eq!(manifest.version, usb_sync::BUNDLE_VERSION);
    assert_eq!(
        usb_sync::bundle_status(&sb.path("usb")).unwrap().device_id,
        "gate-device"
    );
    let mut imported_lib = library::Library::default();
    let mut imported_radio = radio::RadioLibrary::default();
    let report = usb_sync::import_bundle(
        &sb.path("usb"),
        &mut imported_lib,
        &mut imported_radio,
        "gate-device",
    )
    .unwrap();
    assert_eq!(report, usb_sync::UsbImportReport::default());

    let mut server = mcp::McpServer::new();
    let response = server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}));
    assert_eq!(response.unwrap()["id"], 1);
}
