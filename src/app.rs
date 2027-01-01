//! The egui application: full-featured library workflows plus a switchable
//! Winamp classic player (LCD marquee, 10-band equaliser, spectrum/oscilloscope,
//! playlist window, classic hotkeys and loadable `.wsz`/`.zip`/`.sgskin` skins).

use crate::audio::{AudioEngine, MediaSource, PlaybackStatus};
use crate::audio_edit::{EditOp, apply_chain, decode_samples, render_to_file};
use crate::bookmarks::{
    BookmarkStore, format_time as format_bookmark_time, parse_seek, parse_time,
};
use crate::dsp::{Analyser, MixerConfig, SPECTRUM_BARS};
use crate::fx::{FxConfig, FxMeters};
use crate::lastfm::LastFmConfig;
use crate::library::{
    AutoPlaylist, BackupOptions, Library, OrganizeItem, ScanReport, SortKey, Track,
    format_duration,
};
use crate::multitrack::{MixdownReport, MultitrackSession, TrackClip, TrackLane, render_mixdown};
use crate::party::{PartyConfig, PartyState};
use crate::sgpl::SgplPlaylist;
use crate::plugins::{PluginHost, PluginInfo};
use crate::radio::{RadioLibrary, Station};
use crate::recorder::{
    PcmBitDepth, RecordFormat, RecorderConfig, Recording, record_default_input,
    write_audio_with_depth,
};
use crate::settings::{Settings, ensure_sync_token};
use crate::skins::{SkinPack, SkinPalette};
use crate::sync::{NowPlaying, SyncServer, SyncState};
use crate::theme::{
    ClassicColors, Skin, apply_theme, card, classic_colors, classic_frame, classic_palette,
    classic_visuals, draw_bevel, preference_from_str, preference_to_str, ui_colors,
};
use crate::undo::UndoManager;
use crate::waveform::{
    LoopRegion, WaveformPeaks, analyze_file, ms_to_pixel, pixel_to_ms, timecode,
};
use crate::web;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Layout, Margin,
    Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, TextureHandle,
    Theme, ThemePreference, Vec2,
};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const WAVEFORM_BUCKETS: usize = 6000;
const WAVEFORM_CACHE_LIMIT: usize = 4;
const WAVEFORM_HEIGHT: f32 = 190.0;
const RULER_HEIGHT: f32 = 22.0;
const UNDO_LIMIT: usize = 100;
const MAX_LASTFM_JOBS: usize = 4;
const EDIT_MAX_SAMPLES: usize = 64 * 1024 * 1024 / std::mem::size_of::<f32>();

// ---- Modern desktop styling helpers (no-ops for classic skins) ----

fn modern_ui(ui: &egui::Ui) -> bool {
    ui.visuals().widgets.noninteractive.corner_radius.nw > 2
}

fn pill_button(text: RichText) -> egui::Button<'static> {
    egui::Button::new(text).corner_radius(CornerRadius::same(14))
}

fn toggle_button(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    active: bool,
    modern: bool,
) -> egui::Response {
    let text: egui::WidgetText = text.into();
    if modern {
        ui.add(egui::Button::selectable(active, text).corner_radius(CornerRadius::same(14)))
    } else {
        ui.selectable_label(active, text)
    }
}

fn accent_button(ui: &mut egui::Ui, button: egui::Button<'static>) -> egui::Response {
    let accent = ui_colors(ui.visuals()).accent;
    let hover = crate::theme::mix_colors(accent, Color32::WHITE, 0.16);
    let pressed = crate::theme::mix_colors(accent, Color32::BLACK, 0.14);
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.widgets.inactive.weak_bg_fill = accent;
        v.widgets.inactive.bg_stroke =
            Stroke::new(1.0, crate::theme::mix_colors(accent, Color32::WHITE, 0.08));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        v.widgets.hovered.weak_bg_fill = hover;
        v.widgets.hovered.bg_stroke =
            Stroke::new(1.0, crate::theme::mix_colors(accent, Color32::WHITE, 0.35));
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        v.widgets.active.weak_bg_fill = pressed;
        v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
        v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        ui.add(button)
    })
    .inner
}

fn pill_scope<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.corner_radius = CornerRadius::same(14);
        widgets.hovered.corner_radius = CornerRadius::same(14);
        widgets.active.corner_radius = CornerRadius::same(14);
        widgets.open.corner_radius = CornerRadius::same(14);
        add(ui)
    })
    .inner
}

fn sidebar_section(ui: &mut egui::Ui, title: &str, colors: crate::theme::UiColors, first: bool) {
    if !first {
        ui.add_space(10.0);
    }
    ui.add_space(2.0);
    ui.label(
        RichText::new(title)
            .size(10.5)
            .strong()
            .color(colors.subtitle),
    );
    let rect = ui.available_rect_before_wrap();
    let dark = ui.visuals().dark_mode;
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.top() + 2.0),
            Pos2::new(rect.right(), rect.top() + 2.0),
        ],
        Stroke::new(
            1.0,
            if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
            } else {
                Color32::from_rgb(0xDD, 0xE5, 0xF0)
            },
        ),
    );
    ui.add_space(5.0);
}

fn nav_row(ui: &mut egui::Ui, icon: &str, label: &str, count: Option<usize>, active: bool) -> bool {
    let colors = ui_colors(ui.visuals());
    let dark = ui.visuals().dark_mode;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    let bg = if active {
        colors.accent_soft
    } else if hovered {
        if dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 12)
        } else {
            Color32::from_rgb(0xE9, 0xEF, 0xF8)
        }
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(9), bg);
    }
    if active {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 3.0, rect.center().y - 8.0),
            Vec2::new(3.0, 16.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), colors.accent);
    }
    let text_color = if active {
        if dark {
            Color32::from_rgb(0xEC, 0xF2, 0xFF)
        } else {
            Color32::from_rgb(0x14, 0x36, 0x73)
        }
    } else {
        ui.visuals().text_color()
    };
    let icon_color = if active {
        colors.accent
    } else {
        colors.subtitle
    };
    let left = rect.left() + 13.0;
    if !icon.is_empty() {
        painter.text(
            Pos2::new(left, rect.center().y),
            Align2::LEFT_CENTER,
            icon,
            FontId::proportional(14.0),
            icon_color,
        );
    }
    let label_x = if icon.is_empty() {
        left + 6.0
    } else {
        left + 22.0
    };
    painter.text(
        Pos2::new(label_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        text_color,
    );
    if let Some(count) = count
        && count > 0
    {
        painter.text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::proportional(11.0),
            if active { text_color } else { colors.subtitle },
        );
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

fn cover_placeholder(ui: &mut egui::Ui, size: f32, colors: crate::theme::UiColors) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(14), colors.accent_soft);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "🦒",
        FontId::proportional(60.0),
        colors.accent,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    NowPlaying,
    Tracks,
    Queue,
    Artists,
    Albums,
    Genres,
    Recent,
    TopRated,
    Playlists,
    Radio,
    Plugins,
    Podcasts,
    MixerFx,
    Waveform,
    Multitrack,
    Settings,
}

impl View {
    fn from_str(s: &str) -> Self {
        match s {
            "queue" => return View::Queue,
            "mixer_fx" => return View::MixerFx,
            "waveform" => return View::Waveform,
            "multitrack" => return View::Multitrack,
            _ => {}
        }
        match crate::session::view_from_str(s) {
            "now_playing" => View::NowPlaying,
            "artists" => View::Artists,
            "albums" => View::Albums,
            "genres" => View::Genres,
            "recent" => View::Recent,
            "top_rated" => View::TopRated,
            "playlists" => View::Playlists,
            "radio" => View::Radio,
            "podcasts" => View::Podcasts,
            "plugins" => View::Plugins,
            "settings" => View::Settings,
            _ => View::Tracks,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            View::NowPlaying => "now_playing",
            View::Tracks => "tracks",
            View::Queue => "queue",
            View::Artists => "artists",
            View::Albums => "albums",
            View::Genres => "genres",
            View::Recent => "recent",
            View::TopRated => "top_rated",
            View::Playlists => "playlists",
            View::Radio => "radio",
            View::Plugins => "plugins",
            View::Podcasts => "podcasts",
            View::MixerFx => "mixer_fx",
            View::Waveform => "waveform",
            View::Multitrack => "multitrack",
            View::Settings => "settings",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    fn from_str(s: &str) -> Self {
        match s {
            "one" => RepeatMode::One,
            "all" => RepeatMode::All,
            _ => RepeatMode::Off,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum NavSelection {
    None,
    Artist(String),
    Album(String),
    Genre(String),
    Playlist(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UsbBundleMode {
    Export,
    Import,
}

enum Dialog {
    AddFolder {
        input: String,
    },
    NewPlaylist {
        name: String,
        from_selection: bool,
    },
    AutoPlaylist {
        name: String,
        rules: AutoPlaylist,
    },
    OrganizeFiles {
        template: String,
        preview: Vec<(PathBuf, PathBuf)>,
        result: Option<String>,
    },
    Duplicates {
        groups: Vec<Vec<String>>,
        result: Option<String>,
    },
    Backup {
        path: String,
        options: BackupOptions,
        result: Option<String>,
    },
    Restore {
        path: String,
        options: BackupOptions,
        result: Option<String>,
    },
    LoadSkin {
        input: String,
    },
    AddStation {
        name: String,
        url: String,
        genre: String,
    },
    TagEditor {
        id: String,
        edits: crate::tagwrite::TagEdits,
    },
    AddPodcast {
        url: String,
    },
    UsbBundle {
        input: String,
        mode: UsbBundleMode,
    },
    JumpToTime {
        input: String,
    },
    Bookmarks {
        label: String,
    },
    AudioEdit {
        title: String,
        source: PathBuf,
        op: AudioEditKind,
        ms: u32,
        db: f32,
        target_dbfs: f32,
        start_ms: u64,
        end_ms: u64,
        format: RecordFormat,
    },
    Record {
        format: RecordFormat,
        bit_depth: PcmBitDepth,
        sample_rate: u32,
        channels: u16,
    },
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AudioEditKind {
    FadeIn,
    FadeOut,
    Normalize,
    Reverse,
    Trim,
    Gain,
    Silence,
}

impl AudioEditKind {
    const ALL: [Self; 7] = [
        Self::FadeIn,
        Self::FadeOut,
        Self::Normalize,
        Self::Reverse,
        Self::Trim,
        Self::Gain,
        Self::Silence,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::FadeIn => "Fade In",
            Self::FadeOut => "Fade Out",
            Self::Normalize => "Normalize",
            Self::Reverse => "Reverse",
            Self::Trim => "Trim",
            Self::Gain => "Gain",
            Self::Silence => "Silence",
        }
    }

    fn to_op(self, ms: u32, db: f32, target_dbfs: f32, start_ms: u64, end_ms: u64) -> EditOp {
        match self {
            Self::FadeIn => EditOp::FadeIn { ms },
            Self::FadeOut => EditOp::FadeOut { ms },
            Self::Normalize => EditOp::Normalize { target_dbfs },
            Self::Reverse => EditOp::Reverse,
            Self::Trim => EditOp::Trim { start_ms, end_ms },
            Self::Gain => EditOp::Gain { db },
            Self::Silence => EditOp::Silence { start_ms, end_ms },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct QueuedScrobble {
    artist: String,
    title: String,
    album: String,
    timestamp_secs: u64,
    duration_secs: u32,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredSleepTimer {
    deadline_ms: u64,
}

pub enum WebResult {
    Cover(String, Result<PathBuf, String>),
    Lyrics(String, Result<String, String>),
    RadioSearch(Result<Vec<Station>, String>),
    Recording(Result<PathBuf, String>),
    AudioEdit(Result<PathBuf, String>),
    Mixdown(Result<MixdownReport, String>),
    LastFm(&'static str, Result<String, String>),
    Scrobble(QueuedScrobble, Result<String, String>),
    LastFmQueueFlushed {
        remaining: Vec<QueuedScrobble>,
        flushed: usize,
        error: Option<String>,
    },
}

#[derive(Clone)]
struct LastFmJobLimiter {
    active: Arc<AtomicUsize>,
}

impl LastFmJobLimiter {
    fn new() -> Self {
        Self {
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn try_acquire(&self) -> Option<LastFmPermit> {
        let mut active = self.active.load(Ordering::Relaxed);
        loop {
            if active >= MAX_LASTFM_JOBS {
                return None;
            }
            match self.active.compare_exchange_weak(
                active,
                active + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(LastFmPermit(self.clone())),
                Err(observed) => active = observed,
            }
        }
    }

    fn release(&self) {
        self.active.fetch_sub(1, Ordering::AcqRel);
    }
}

struct LastFmPermit(LastFmJobLimiter);

impl Drop for LastFmPermit {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredFxConfig {
    compressor_enabled: bool,
    compressor_threshold_db: f32,
    compressor_ratio: f32,
    compressor_attack_ms: f32,
    compressor_release_ms: f32,
    delay_enabled: bool,
    delay_time_ms: f32,
    delay_feedback: f32,
    delay_mix: f32,
    reverb_enabled: bool,
    reverb_room_size: f32,
    reverb_damping: f32,
    reverb_mix: f32,
    limiter_enabled: bool,
    channel_gain_db: f32,
    pan: f32,
}

impl From<FxConfig> for StoredFxConfig {
    fn from(cfg: FxConfig) -> Self {
        Self {
            compressor_enabled: cfg.compressor.enabled,
            compressor_threshold_db: cfg.compressor.threshold_db,
            compressor_ratio: cfg.compressor.ratio,
            compressor_attack_ms: cfg.compressor.attack_ms,
            compressor_release_ms: cfg.compressor.release_ms,
            delay_enabled: cfg.delay.enabled,
            delay_time_ms: cfg.delay.time_ms,
            delay_feedback: cfg.delay.feedback,
            delay_mix: cfg.delay.mix,
            reverb_enabled: cfg.reverb.enabled,
            reverb_room_size: cfg.reverb.room_size,
            reverb_damping: cfg.reverb.damping,
            reverb_mix: cfg.reverb.mix,
            limiter_enabled: cfg.limiter_enabled,
            channel_gain_db: cfg.channel_gain_db,
            pan: cfg.pan,
        }
    }
}

impl From<StoredFxConfig> for FxConfig {
    fn from(s: StoredFxConfig) -> Self {
        Self {
            compressor: crate::fx::CompressorConfig {
                enabled: s.compressor_enabled,
                threshold_db: s.compressor_threshold_db,
                ratio: s.compressor_ratio,
                attack_ms: s.compressor_attack_ms,
                release_ms: s.compressor_release_ms,
            },
            delay: crate::fx::DelayConfig {
                enabled: s.delay_enabled,
                time_ms: s.delay_time_ms,
                feedback: s.delay_feedback,
                mix: s.delay_mix,
            },
            reverb: crate::fx::ReverbConfig {
                enabled: s.reverb_enabled,
                room_size: s.reverb_room_size,
                damping: s.reverb_damping,
                mix: s.reverb_mix,
            },
            limiter_enabled: s.limiter_enabled,
            channel_gain_db: s.channel_gain_db,
            pan: s.pan,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
struct StoredPartyConfig {
    enabled: bool,
    min_rating: u8,
    max_repeat_artist_gap: usize,
    genre_variety: bool,
    prefer_less_played: bool,
    avoid_recent_ms: u64,
    history_limit: usize,
}

impl Default for StoredPartyConfig {
    fn default() -> Self {
        Self::from(PartyConfig::default())
    }
}

impl From<PartyConfig> for StoredPartyConfig {
    fn from(cfg: PartyConfig) -> Self {
        Self {
            enabled: cfg.enabled,
            min_rating: cfg.min_rating,
            max_repeat_artist_gap: cfg.max_repeat_artist_gap,
            genre_variety: cfg.genre_variety,
            prefer_less_played: cfg.prefer_less_played,
            avoid_recent_ms: cfg.avoid_recent_ms,
            history_limit: cfg.history_limit,
        }
    }
}

impl From<StoredPartyConfig> for PartyConfig {
    fn from(s: StoredPartyConfig) -> Self {
        Self {
            enabled: s.enabled,
            min_rating: s.min_rating,
            max_repeat_artist_gap: s.max_repeat_artist_gap,
            genre_variety: s.genre_variety,
            prefer_less_played: s.prefer_less_played,
            avoid_recent_ms: s.avoid_recent_ms,
            history_limit: s.history_limit,
        }
    }
}

pub struct SoundGiraffeApp {
    pub settings: Settings,
    pub library: Arc<Mutex<Library>>,
    pub radio: Arc<Mutex<RadioLibrary>>,
    pub now_playing: Arc<Mutex<NowPlaying>>,
    pub audio: AudioEngine,
    pub plugins: PluginHost,
    pub system_theme: Option<Theme>,
    view: View,
    nav: NavSelection,
    search: String,
    sort: SortKey,
    ascending: bool,
    selected: BTreeSet<String>,
    queue: Vec<String>,
    queue_pos: usize,
    repeat: RepeatMode,
    shuffle: bool,
    show_eq: bool,
    show_playlist: bool,
    show_visualizer: bool,
    lyrics_auto_scroll: bool,
    gapless: bool,
    gapless_next: Option<(usize, String)>,
    pub skin_pack: SkinPack,
    pub skin_name: String,
    dialog: Option<Dialog>,
    log: Vec<String>,
    status: String,
    sync_server: Option<SyncServer>,
    covers: HashMap<String, TextureHandle>,
    missing_covers: BTreeSet<String>,
    skin_texture: Option<TextureHandle>,
    skin_texture_key: String,
    radio_query: String,
    radio_tag: String,
    radio_results: Vec<Station>,
    radio_only_favorites: bool,
    current_station: Option<Station>,
    web_rx: Option<mpsc::Receiver<WebResult>>,
    web_tx: mpsc::SyncSender<WebResult>,
    analyzers: Analyser,
    title_scroll: f32,
    vis_scope: bool,
    sleep_until: Option<std::time::Instant>,
    auto_rescan: bool,
    last_scan_check: std::time::Instant,
    dirty: bool,
    fx_config: FxConfig,
    recording_active: bool,
    undo: UndoManager<Library>,
    waveform_cache: HashMap<String, Result<WaveformPeaks, String>>,
    waveform_zoom: f32,
    loop_region: LoopRegion,
    lastfm: LastFmConfig,
    lastfm_jobs: LastFmJobLimiter,
    lastfm_scrobbled: bool,
    lastfm_started_secs: u64,
    lastfm_queue: Vec<QueuedScrobble>,
    lastfm_flush_active: bool,
    lastfm_flush_snapshot: Vec<QueuedScrobble>,
    lastfm_flush_check: std::time::Instant,
    party: PartyConfig,
    party_state: PartyState,
    bookmarks: BookmarkStore,
    audio_edit_active: bool,
    multitrack: MultitrackSession,
    mt_clip_offset_ms: u64,
    mt_selected_lane: usize,
    mt_mixdown_format: RecordFormat,
    mt_mixdown_report: Option<MixdownReport>,
    mixdown_active: bool,
}

impl Default for SoundGiraffeApp {
    fn default() -> Self {
        let (web_tx, web_rx) = mpsc::sync_channel(64);
        Self {
            settings: Settings::load(&crate::settings::path_from_env()),
            library: Arc::new(Mutex::new(Library::load(&Library::path()))),
            radio: Arc::new(Mutex::new(RadioLibrary::load(&RadioLibrary::path()))),
            now_playing: Arc::new(Mutex::new(NowPlaying::default())),
            audio: AudioEngine::new(),
            plugins: PluginHost::new(),
            system_theme: None,
            view: View::Tracks,
            nav: NavSelection::None,
            search: String::new(),
            sort: SortKey::Title,
            ascending: true,
            selected: BTreeSet::new(),
            queue: Vec::new(),
            queue_pos: 0,
            repeat: RepeatMode::All,
            shuffle: false,
            show_eq: false,
            show_playlist: true,
            show_visualizer: false,
            lyrics_auto_scroll: true,
            gapless: true,
            gapless_next: None,
            skin_pack: SkinPack::builtin(SkinPalette::winamp_classic()),
            skin_name: "modern".to_string(),
            dialog: None,
            log: Vec::new(),
            status: "Ready".to_string(),
            sync_server: None,
            covers: HashMap::new(),
            missing_covers: BTreeSet::new(),
            skin_texture: None,
            skin_texture_key: String::new(),
            radio_query: String::new(),
            radio_tag: String::new(),
            radio_results: Vec::new(),
            radio_only_favorites: false,
            current_station: None,
            web_rx: Some(web_rx),
            web_tx,
            analyzers: Analyser::new(),
            title_scroll: 0.0,
            vis_scope: false,
            sleep_until: None,
            auto_rescan: true,
            last_scan_check: std::time::Instant::now(),
            dirty: false,
            fx_config: FxConfig::default(),
            recording_active: false,
            undo: UndoManager::new(UNDO_LIMIT),
            waveform_cache: HashMap::new(),
            waveform_zoom: 1.0,
            loop_region: LoopRegion::default(),
            lastfm: LastFmConfig::default(),
            lastfm_jobs: LastFmJobLimiter::new(),
            lastfm_scrobbled: false,
            lastfm_started_secs: 0,
            lastfm_queue: Vec::new(),
            lastfm_flush_active: false,
            lastfm_flush_snapshot: Vec::new(),
            lastfm_flush_check: std::time::Instant::now(),
            party: PartyConfig::default(),
            party_state: PartyState::default(),
            bookmarks: BookmarkStore::default(),
            audio_edit_active: false,
            multitrack: MultitrackSession::new("Untitled"),
            mt_clip_offset_ms: 0,
            mt_selected_lane: 0,
            mt_mixdown_format: RecordFormat::Wav,
            mt_mixdown_report: None,
            mixdown_active: false,
        }
    }
}

impl SoundGiraffeApp {
    /// Called once from `main` after the settings file and OS theme are read.
    pub fn init(&mut self) {
        self.lastfm = LastFmConfig::load();
        self.party = Self::load_party_config();
        self.party_state = crate::party::load_state(&Self::party_state_path());
        self.bookmarks = BookmarkStore::load(&BookmarkStore::path());
        self.repeat = RepeatMode::from_str(&self.settings.repeat);
        self.shuffle = self.settings.shuffle;
        self.audio.set_volume(self.settings.volume);
        self.audio
            .set_mixer(MixerConfig::from_settings(&self.settings));
        self.audio.set_gapless(self.gapless);
        self.load_sleep_timer();
        self.load_lastfm_queue();
        self.fx_config = Self::load_fx_config();
        self.audio.set_fx(self.fx_config);
        self.analyzers = self.audio.analyser().clone();
        self.skin_name = self.settings.skin.clone();
        if self.skin_name != "modern" {
            if let Some(pack) = crate::skins::installed_skin_by_name(&self.skin_name) {
                self.skin_pack = pack;
            } else {
                self.skin_pack = SkinPack::builtin(classic_palette(self.current_skin()));
            }
        }
        let extra = self.settings.plugin_dirs.clone();
        for msg in crate::plugins::load_defaults(&mut self.plugins, &extra) {
            self.log.push(msg);
        }
        for msg in self.plugins.init_all() {
            self.log.push(msg);
        }
        if self.settings.sync_enabled {
            self.start_sync_server();
        }
        let session = crate::session::load(&crate::session::path());
        self.queue = session.queue;
        self.queue_pos = session.queue_pos;
        self.view = View::from_str(&session.view);
        self.sort = crate::session::sort_key_from_str(&session.sort);
        self.ascending = session.ascending;
        self.show_eq = session.show_eq;
        self.show_playlist = session.show_playlist;
        self.show_visualizer = session.show_visualizer;
        self.selected = session.selected.into_iter().collect();
        self.radio_query = session.radio_query;
        self.radio_tag = session.radio_tag;
        self.radio_only_favorites = session.radio_only_favorites;
        let count = self.library.lock().unwrap().tracks.len();
        self.status = format!("{count} tracks in library");
        if let Some(deadline) = self.sleep_until {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let mins = remaining.as_secs().div_ceil(60);
            self.status = format!("{count} tracks in library • Sleep timer: {mins} min");
        }
        if self.lastfm_ready() && !self.lastfm_queue.is_empty() {
            self.spawn_lastfm_queue_flush();
        }
    }

    fn lastfm_ready(&self) -> bool {
        self.lastfm.enabled
            && !self.lastfm.api_key.is_empty()
            && !self.lastfm.session_key.is_empty()
    }

    fn redact_lastfm(&self, text: &str) -> String {
        let mut safe = text.to_string();
        for secret in [&self.lastfm.api_secret, &self.lastfm.session_key] {
            if !secret.is_empty() {
                safe = safe.replace(secret, "[redacted]");
            }
        }
        safe
    }

    fn save_lastfm(&mut self) {
        if let Err(e) = self.lastfm.save() {
            let safe = self.redact_lastfm(&e);
            self.log.push(format!("[Last.fm] save failed: {safe}"));
        }
    }

    fn spawn_lastfm(
        &self,
        action: &'static str,
        job: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) {
        let Some(permit) = self.lastfm_jobs.try_acquire() else {
            return;
        };
        let tx = self.web_tx.clone();
        std::thread::spawn(move || {
            let result = job();
            drop(permit);
            let _ = tx.try_send(WebResult::LastFm(action, result));
        });
    }

    fn maybe_scrobble(&mut self) {
        if self.lastfm_scrobbled || !self.lastfm_ready() || self.current_station.is_some() {
            return;
        }
        let np = self.now_playing.lock().unwrap().clone();
        if np.track_id.is_empty() || np.source != "library" || !np.playing {
            return;
        }
        let duration_ms = np.duration_ms.max(
            self.audio
                .duration()
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        );
        if !crate::lastfm::should_scrobble(np.position_ms, duration_ms) {
            return;
        }
        self.lastfm_scrobbled = true;
        let entry = QueuedScrobble {
            artist: np.artist.clone(),
            title: np.title.clone(),
            album: np.album.clone(),
            timestamp_secs: self.lastfm_started_secs,
            duration_secs: (duration_ms / 1000) as u32,
        };
        let Some(permit) = self.lastfm_jobs.try_acquire() else {
            self.queue_offline_scrobble(entry);
            return;
        };
        let cfg = self.lastfm.clone();
        let tx = self.web_tx.clone();
        std::thread::spawn(move || {
            let result = crate::lastfm::scrobble(
                &entry.artist,
                &entry.title,
                &entry.album,
                entry.timestamp_secs,
                entry.duration_secs,
                &cfg,
            )
            .map(|_| format!("Scrobbled {} — {}", entry.artist, entry.title));
            drop(permit);
            let _ = tx.try_send(WebResult::Scrobble(entry, result));
        });
    }

    fn love_current_track(&mut self) {
        let np = self.now_playing.lock().unwrap().clone();
        if np.title.is_empty() {
            self.status = "Nothing playing to love".to_string();
            return;
        }
        if !self.lastfm_ready() {
            self.status = "Configure Last.fm to love tracks".to_string();
            self.log.push(
                "[Last.fm] enable Last.fm and set API key, secret and session key to love tracks"
                    .to_string(),
            );
            return;
        }
        let cfg = self.lastfm.clone();
        let (artist, title) = (np.artist.clone(), np.title.clone());
        self.status = format!("Loving {artist} — {title} on Last.fm…");
        self.spawn_lastfm("love", move || {
            crate::lastfm::love_track(&artist, &title, &cfg)
                .map(|_| format!("Loved {artist} — {title}"))
        });
    }

    pub fn current_skin(&self) -> Skin {
        if self.skin_name == "modern" {
            Skin::Modern
        } else {
            Skin::from_str(&self.skin_name)
        }
    }

    pub fn is_winamp(&self) -> bool {
        self.current_skin().is_classic()
    }

    fn start_sync_server(&mut self) {
        if self.sync_server.is_some() {
            return;
        }
        ensure_sync_token(&mut self.settings);
        let state = SyncState {
            library: Arc::clone(&self.library),
            radio: Arc::clone(&self.radio),
            now_playing: Arc::clone(&self.now_playing),
            token: self.settings.sync_token.clone(),
            ..SyncState::default()
        };
        let bind = self.settings.sync_bind_address();
        match SyncServer::start(&bind, self.settings.sync_port, state) {
            Ok(server) => {
                self.status = format!("Sync listening on {}", server.addr());
                self.log
                    .push(format!("[Sync] listening on {}", server.addr()));
                self.sync_server = Some(server);
            }
            Err(e) => {
                self.status = format!("Sync failed: {e}");
                self.log.push(format!("[Sync] {e}"));
            }
        }
    }

    fn stop_sync_server(&mut self) {
        if let Some(mut server) = self.sync_server.take() {
            server.stop();
            self.log.push("[Sync] stopped".to_string());
        }
    }

    fn run_usb_bundle(&mut self, dir: &Path, mode: UsbBundleMode) {
        match mode {
            UsbBundleMode::Export => {
                let result = {
                    let lib = self.library.lock().unwrap();
                    let radio = self.radio.lock().unwrap();
                    crate::usb_sync::export_bundle(dir, &lib, &radio, "desktop")
                };
                let errors: Vec<String> = match &result {
                    Ok(_) => Vec::new(),
                    Err(e) => e.split("; ").map(str::to_string).collect(),
                };
                let summary = match result.or_else(|_| crate::usb_sync::bundle_status(dir)) {
                    Ok(manifest) => format!(
                        "USB export: {} tracks, {} playlists, {} stations, {} files, {} error(s) → {}",
                        manifest.tracks.len(),
                        manifest.playlists.len(),
                        manifest.stations.len(),
                        manifest.files.len(),
                        errors.len(),
                        dir.display()
                    ),
                    Err(e) => format!("USB export failed: {e}"),
                };
                self.status = if errors.is_empty() {
                    summary.clone()
                } else {
                    format!("{summary} (see Output)")
                };
                self.log.push(format!("[USB] {summary}"));
                for err in &errors {
                    self.log.push(format!("[USB] {err}"));
                }
            }
            UsbBundleMode::Import => {
                let result = {
                    let mut lib = self.library.lock().unwrap();
                    let mut radio = self.radio.lock().unwrap();
                    crate::usb_sync::import_bundle(dir, &mut lib, &mut radio, "")
                };
                match result {
                    Ok(report) => {
                        let summary = format!(
                            "USB import: +{} tracks, ~{} updated, {} files copied, {} playlists, {} stations, {} conflicts, {} error(s)",
                            report.tracks_added,
                            report.tracks_updated,
                            report.files_copied,
                            report.playlists_merged,
                            report.stations_merged,
                            report.conflicts,
                            report.errors.len()
                        );
                        self.status = if report.errors.is_empty() {
                            summary.clone()
                        } else {
                            format!("{summary} (see Output)")
                        };
                        self.log.push(format!("[USB] {summary}"));
                        for err in &report.errors {
                            self.log.push(format!("[USB] {err}"));
                        }
                    }
                    Err(e) => {
                        self.status = format!("USB import failed: {e}");
                        self.log
                            .push(format!("[USB] import {}: {e}", dir.display()));
                    }
                }
            }
        }
        {
            let lib = self.library.lock().unwrap();
            self.selected.retain(|id| lib.track_by_id(id).is_some());
        }
        self.covers.clear();
        self.missing_covers.clear();
        self.waveform_cache.clear();
        self.log_plugins();
    }

    fn persist_settings(&mut self) {
        let _ = self.settings.save(&crate::settings::path_from_env());
    }

    fn fx_config_path() -> PathBuf {
        crate::paths::file("fx.json")
    }

    fn load_fx_config() -> FxConfig {
        std::fs::read_to_string(Self::fx_config_path())
            .ok()
            .and_then(|text| serde_json::from_str::<StoredFxConfig>(&text).ok())
            .map(FxConfig::from)
            .unwrap_or_default()
    }

    fn save_fx_config(&self) {
        let path = Self::fx_config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&StoredFxConfig::from(self.fx_config)) {
            let _ = std::fs::write(path, json);
        }
    }

    fn set_fx_config(&mut self, config: FxConfig) {
        self.fx_config = config;
        self.audio.set_fx(config);
        self.save_fx_config();
    }

    fn party_config_path() -> PathBuf {
        crate::paths::file("party.json")
    }

    fn load_party_config() -> PartyConfig {
        std::fs::read_to_string(Self::party_config_path())
            .ok()
            .and_then(|text| serde_json::from_str::<StoredPartyConfig>(&text).ok())
            .map(PartyConfig::from)
            .unwrap_or_default()
    }

    fn save_party_config(&self) {
        let path = Self::party_config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&StoredPartyConfig::from(self.party.clone()))
        {
            let _ = std::fs::write(path, json);
        }
    }

    fn set_party_enabled(&mut self, enabled: bool) {
        self.party.enabled = enabled;
        self.save_party_config();
        self.status = if enabled {
            "🎉 Party mode enabled — intelligent auto-DJ on queue exhaustion".to_string()
        } else {
            "Party mode disabled".to_string()
        };
    }

    fn party_state_path() -> PathBuf {
        crate::paths::file("party_state.json")
    }

    fn save_party_state(&self) {
        let _ = crate::party::save_state(&Self::party_state_path(), &self.party_state);
    }

    fn sleep_timer_path() -> PathBuf {
        crate::paths::file("sleep_timer.json")
    }

    fn load_sleep_timer(&mut self) {
        let path = Self::sleep_timer_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(stored) = serde_json::from_str::<StoredSleepTimer>(&text) else {
            return;
        };
        let now = Self::now_ms();
        if stored.deadline_ms > now {
            let remaining = Duration::from_millis(stored.deadline_ms - now);
            self.sleep_until = Some(std::time::Instant::now() + remaining);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }

    fn save_sleep_timer(&self) {
        let path = Self::sleep_timer_path();
        match self.sleep_until {
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                let deadline_ms = Self::now_ms().saturating_add(remaining.as_millis() as u64);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let json = serde_json::to_string_pretty(&StoredSleepTimer { deadline_ms })
                    .unwrap_or_default();
                let _ = std::fs::write(path, json);
            }
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn set_sleep_timer(&mut self, minutes: u64) {
        self.sleep_until = Some(std::time::Instant::now() + Duration::from_secs(minutes * 60));
        self.save_sleep_timer();
        self.status = format!("Sleep timer: {minutes} min");
    }

    fn cancel_sleep_timer(&mut self) {
        self.sleep_until = None;
        self.save_sleep_timer();
        self.status = "Sleep timer cancelled".to_string();
    }

    fn sleep_remaining_text(&self) -> Option<String> {
        let deadline = self.sleep_until?;
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let mins = remaining.as_secs().div_ceil(60);
        Some(format!("{mins} min"))
    }

    fn lastfm_queue_path() -> PathBuf {
        crate::paths::file("lastfm_queue.json")
    }

    fn load_lastfm_queue(&mut self) {
        self.lastfm_queue = std::fs::read_to_string(Self::lastfm_queue_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<QueuedScrobble>>(&text).ok())
            .unwrap_or_default();
    }

    fn save_lastfm_queue(&self) {
        let path = Self::lastfm_queue_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if self.lastfm_queue.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.lastfm_queue) {
            let _ = std::fs::write(path, json);
        }
    }

    fn queue_offline_scrobble(&mut self, entry: QueuedScrobble) {
        const MAX_QUEUED_SCROBBLES: usize = 1000;
        if !self.lastfm_queue.contains(&entry) {
            self.lastfm_queue.push(entry);
            if self.lastfm_queue.len() > MAX_QUEUED_SCROBBLES {
                let excess = self.lastfm_queue.len() - MAX_QUEUED_SCROBBLES;
                self.lastfm_queue.drain(..excess);
            }
            self.save_lastfm_queue();
        }
    }

    fn spawn_lastfm_queue_flush(&mut self) {
        if self.lastfm_flush_active || !self.lastfm_ready() || self.lastfm_queue.is_empty() {
            return;
        }
        let Some(permit) = self.lastfm_jobs.try_acquire() else {
            return;
        };
        let cfg = self.lastfm.clone();
        let entries: Vec<QueuedScrobble> = self.lastfm_queue.iter().take(20).cloned().collect();
        if entries.is_empty() {
            return;
        }
        self.lastfm_flush_active = true;
        self.lastfm_flush_snapshot = entries.clone();
        let tx = self.web_tx.clone();
        std::thread::spawn(move || {
            let mut remaining = Vec::new();
            let mut flushed = 0usize;
            let mut error = None;
            for entry in entries {
                match crate::lastfm::scrobble(
                    &entry.artist,
                    &entry.title,
                    &entry.album,
                    entry.timestamp_secs,
                    entry.duration_secs,
                    &cfg,
                ) {
                    Ok(_) => flushed += 1,
                    Err(e) => {
                        error = Some(e);
                        remaining.push(entry);
                    }
                }
            }
            drop(permit);
            let _ = tx.try_send(WebResult::LastFmQueueFlushed {
                remaining,
                flushed,
                error,
            });
        });
    }

    fn remove_duplicate_tracks(&mut self, groups: &[Vec<String>]) -> usize {
        let to_remove: BTreeSet<String> = groups
            .iter()
            .filter_map(|group| {
                let mut ids = group.iter();
                ids.next()?;
                Some(ids.cloned())
            })
            .flatten()
            .collect();
        if to_remove.is_empty() {
            return 0;
        }
        self.push_undo("Remove duplicate tracks");
        let removed = {
            let mut lib = self.library.lock().unwrap();
            let before = lib.tracks.len();
            lib.tracks.retain(|t| !to_remove.contains(&t.id));
            for playlist in &mut lib.playlists {
                playlist.track_ids.retain(|id| !to_remove.contains(id));
            }
            before - lib.tracks.len()
        };
        if removed > 0 {
            self.queue.retain(|id| !to_remove.contains(id));
            if self.queue.is_empty() {
                self.queue_pos = 0;
            } else if self.queue_pos >= self.queue.len() {
                self.queue_pos = self.queue.len() - 1;
            }
            self.selected.retain(|id| !to_remove.contains(id));
            if self
                .gapless_next
                .as_ref()
                .is_some_and(|(_, id)| to_remove.contains(id))
            {
                self.gapless_next = None;
            }
            self.persist_library();
            self.save_session();
        }
        removed
    }

    fn import_playlist_picker(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Playlists",
                &["m3u", "m3u8", "xspf", "pls", "sgpl"],
            )
            .add_filter("M3U", &["m3u", "m3u8"])
            .add_filter("XSPF", &["xspf"])
            .add_filter("PLS", &["pls"])
            .add_filter("SGPL", &["sgpl"])
            .pick_file()
        else {
            return;
        };
        match self.import_playlist_path(&path) {
            Ok((name, id, count)) => {
                self.nav = NavSelection::Playlist(id);
                self.view = View::Playlists;
                self.status = format!("Imported playlist '{name}' with {count} track(s)");
                self.log
                    .push(format!("[Playlists] imported {} ({count} tracks)", path.display()));
            }
            Err(e) => {
                self.status = format!("Playlist import failed: {e}");
                self.log.push(format!("[Playlists] {e}"));
            }
        }
    }

    fn import_playlist_path(
        &mut self,
        path: &Path,
    ) -> Result<(String, String, usize), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let base = path.parent().unwrap_or(Path::new("."));
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported")
            .to_string();
        if ext == "sgpl" {
            let sgpl = SgplPlaylist::load(path)?;
            self.push_undo(format!("Import playlist {}", path.display()));
            let mut lib = self.library.lock().unwrap();
            for entry in &sgpl.entries {
                let id = if entry.track_id.is_empty() {
                    crate::library::track_id(&entry.path)
                } else {
                    entry.track_id.clone()
                };
                if lib.track_by_id(&id).is_none() && !entry.path.is_empty() {
                    let full = resolve_playlist_path(&entry.path, base);
                    if let Ok(mut track) = crate::library::read_track(&full, None) {
                        track.id = id;
                        lib.tracks.push(track);
                    }
                }
            }
            let ids = sgpl.evaluate(&lib.tracks, &lib);
            let name = if sgpl.name.trim().is_empty() {
                stem
            } else {
                sgpl.name.trim().to_string()
            };
            let id = lib.create_playlist(&name, ids.clone());
            drop(lib);
            self.persist_library();
            self.log_plugins();
            return Ok((name, id, ids.len()));
        }
        if ext == "m3u" || ext == "m3u8" {
            self.push_undo(format!("Import playlist {}", path.display()));
            let (name, ids) = {
                let mut lib = self.library.lock().unwrap();
                lib.import_m3u(&text, base)
            };
            let id = self.library.lock().unwrap().create_playlist(&name, ids.clone());
            self.persist_library();
            self.log_plugins();
            return Ok((name, id, ids.len()));
        }
        let entries = if ext == "pls" {
            crate::advanced::parse_pls(&text)
        } else if ext == "xspf" {
            crate::advanced::parse_xspf(&text)
        } else {
            return Err(format!("unsupported playlist format '.{ext}'"));
        };
        let name = if ext == "xspf" {
            xspf_title(&text).unwrap_or(stem)
        } else {
            stem
        };
        self.push_undo(format!("Import playlist {}", path.display()));
        let ids = {
            let mut lib = self.library.lock().unwrap();
            let mut ids = Vec::new();
            for entry in entries {
                let full = resolve_playlist_path(&entry, base);
                let key = crate::library::track_id(&full.to_string_lossy());
                if lib.track_by_id(&key).is_none()
                    && crate::library::is_audio_file(&full)
                    && let Ok(track) = crate::library::read_track(&full, None)
                {
                    lib.tracks.push(track);
                }
                if lib.track_by_id(&key).is_some() {
                    ids.push(key);
                }
            }
            ids
        };
        let id = self.library.lock().unwrap().create_playlist(&name, ids.clone());
        self.persist_library();
        self.log_plugins();
        Ok((name, id, ids.len()))
    }

    fn export_playlist_sgpl_dialog(&mut self, playlist: &crate::library::Playlist) {
        let text = {
            let lib = self.library.lock().unwrap();
            SgplPlaylist::from_library_playlist(&lib, playlist).to_json()
        };
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("SGPL", &["sgpl"])
            .set_file_name(format!("{}.sgpl", safe_file_stem(&playlist.name)))
            .save_file()
        {
            match std::fs::write(&path, text) {
                Ok(()) => self.status = format!("Exported SGPL playlist to {}", path.display()),
                Err(e) => {
                    self.status = format!("Export failed: {e}");
                    self.log.push(format!("[Playlists] {e}"));
                }
            }
        }
    }

    fn export_playlist_pls_dialog(&mut self, playlist: &crate::library::Playlist) {
        let text = {
            let lib = self.library.lock().unwrap();
            let ids = lib.playlist_track_ids(playlist);
            let tracks: Vec<Track> = ids
                .iter()
                .filter_map(|id| lib.track_by_id(id).cloned())
                .collect();
            crate::advanced::export_pls(&tracks)
        };
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PLS", &["pls"])
            .set_file_name(format!("{}.pls", safe_file_stem(&playlist.name)))
            .save_file()
        {
            match std::fs::write(&path, text) {
                Ok(()) => self.status = format!("Exported PLS playlist to {}", path.display()),
                Err(e) => {
                    self.status = format!("Export failed: {e}");
                    self.log.push(format!("[Playlists] {e}"));
                }
            }
        }
    }

    fn delete_playlist(&mut self, playlist: &crate::library::Playlist) {
        self.push_undo(format!("Delete playlist {}", playlist.name));
        self.library.lock().unwrap().delete_playlist(&playlist.id);
        if matches!(&self.nav, NavSelection::Playlist(id) if id == &playlist.id) {
            self.nav = NavSelection::None;
        }
        self.persist_library();
        self.status = format!("Deleted playlist '{}'", playlist.name);
    }

    fn restore_backup_and_refresh(
        &mut self,
        path: &Path,
        options: BackupOptions,
    ) -> Result<String, String> {
        let backup: Option<crate::library::LibraryBackup> = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        crate::library::restore_backup_with_options(path, options)?;
        *self.library.lock().unwrap() = Library::load(&Library::path());
        *self.radio.lock().unwrap() = RadioLibrary::load(&RadioLibrary::path());
        self.settings = Settings::load(&crate::settings::path_from_env());
        self.audio.set_volume(self.settings.volume);
        self.audio
            .set_mixer(MixerConfig::from_settings(&self.settings));
        self.repeat = RepeatMode::from_str(&self.settings.repeat);
        self.shuffle = self.settings.shuffle;
        self.lastfm = LastFmConfig::load();
        self.bookmarks = BookmarkStore::load(&BookmarkStore::path());
        self.covers.clear();
        self.missing_covers.clear();
        self.waveform_cache.clear();
        let valid_ids: BTreeSet<String> = self
            .library
            .lock()
            .unwrap()
            .tracks
            .iter()
            .map(|track| track.id.clone())
            .collect();
        self.selected.retain(|id| valid_ids.contains(id));
        if let NavSelection::Playlist(id) = &self.nav {
            let playlist_id = id.clone();
            let exists = self
                .library
                .lock()
                .unwrap()
                .playlists
                .iter()
                .any(|playlist| playlist.id == playlist_id);
            if !exists {
                self.nav = NavSelection::None;
            }
        }
        let message = if let Some(backup) = backup {
            format!(
                "Restored backup: {} track(s), {} playlist(s), {} station(s)",
                backup.library.tracks.len(),
                backup.library.playlists.len(),
                backup.radio.stations.len()
            )
        } else {
            format!("Restored backup {}", path.display())
        };
        Ok(message)
    }

    fn save_bookmarks(&mut self) {
        if let Err(e) = self.bookmarks.save(&BookmarkStore::path()) {
            self.log.push(format!("[Bookmarks] {e}"));
        }
    }

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }

    fn start_audio_edit(&mut self, source: PathBuf, op: EditOp, format: RecordFormat) {
        if self.audio_edit_active {
            self.status = "Audio edit already in progress".to_string();
            return;
        }
        self.audio_edit_active = true;
        self.status = format!("✎ Editing {} with {}…", source.display(), op_label(&op));
        let dir = crate::paths::config_dir().join("edited");
        let tx = self.web_tx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let (mut samples, channels, sample_rate) =
                    decode_samples(&source, EDIT_MAX_SAMPLES)?;
                apply_chain(&mut samples, channels, sample_rate, &[op])?;
                let stamp = Self::now_ms();
                let stem = source
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("edited");
                let out = dir.join(format!("{stem}-edit-{stamp}.{}", format.extension()));
                render_to_file(&samples, channels, sample_rate, &out)
            })();
            let _ = tx.try_send(WebResult::AudioEdit(result));
        });
    }

    fn finish_audio_edit(&mut self, result: Result<PathBuf, String>) {
        self.audio_edit_active = false;
        match result {
            Ok(path) => {
                let folder = path
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.scan(vec![folder]);
                self.status = format!("✎ Audio edit saved: {}", path.display());
                self.log
                    .push(format!("[AudioEdit] saved {}", path.display()));
            }
            Err(e) => {
                self.status = format!("Audio edit failed: {e}");
                self.log.push(format!("[AudioEdit] {e}"));
            }
        }
    }

    fn start_mixdown(&mut self) {
        if self.mixdown_active {
            self.status = "Mixdown already in progress".to_string();
            return;
        }
        let session = self.multitrack.clone();
        let format = self.mt_mixdown_format;
        self.mixdown_active = true;
        self.status = "🎼 Rendering mixdown…".to_string();
        let dir = crate::paths::config_dir().join("mixdowns");
        let tx = self.web_tx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<MixdownReport, String> {
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let stem: String = session
                    .name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let stem = if stem.trim().is_empty() {
                    "mixdown".to_string()
                } else {
                    stem
                };
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let out = dir.join(format!("{stem}-{stamp}.{}", format.extension()));
                render_mixdown(&session, &out)
            })();
            let _ = tx.try_send(WebResult::Mixdown(result));
        });
    }

    fn finish_mixdown(&mut self, result: Result<MixdownReport, String>) {
        self.mixdown_active = false;
        match result {
            Ok(report) => {
                let summary = format!(
                    "Mixdown: {} ({} clips, {} ms, peak {:.2}, {} bytes)",
                    report.path.display(),
                    report.clips_rendered,
                    report.duration_ms,
                    report.peak,
                    report.bytes
                );
                self.status = summary.clone();
                self.log.push(format!("[Multitrack] {summary}"));
                self.mt_mixdown_report = Some(report);
                if let Some(folder) = self
                    .mt_mixdown_report
                    .as_ref()
                    .and_then(|r| r.path.parent())
                    .map(|p| p.to_string_lossy().into_owned())
                {
                    self.scan(vec![folder]);
                }
            }
            Err(e) => {
                self.status = format!("Mixdown failed: {e}");
                self.log.push(format!("[Multitrack] {e}"));
            }
        }
    }

    fn push_undo(&mut self, label: impl Into<String>) {
        let before = self.library.lock().unwrap().clone();
        self.undo.push(label, before);
    }

    fn undo_action(&mut self) {
        let current = self.library.lock().unwrap().clone();
        if let Some(entry) = self.undo.undo(current) {
            *self.library.lock().unwrap() = entry.state;
            self.persist_library();
            self.status = format!("Undid: {}", entry.label);
        }
    }

    fn redo_action(&mut self) {
        let current = self.library.lock().unwrap().clone();
        if let Some(entry) = self.undo.redo(current) {
            *self.library.lock().unwrap() = entry.state;
            self.persist_library();
            self.status = format!("Redid: {}", entry.label);
        }
    }

    fn start_recording(
        &mut self,
        format: RecordFormat,
        bit_depth: PcmBitDepth,
        sample_rate: u32,
        channels: u16,
    ) {
        if self.recording_active {
            self.status = "Recording already in progress".to_string();
            return;
        }
        self.recording_active = true;
        self.status = "Recording from default input…".to_string();
        self.log.push("[Record] started".to_string());
        let dir = crate::paths::config_dir().join("recordings");
        let tx = self.web_tx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<PathBuf, String> {
                let config = RecorderConfig {
                    format,
                    bit_depth,
                    sample_rate,
                    channels,
                    ..RecorderConfig::default()
                };
                let recording: Recording = record_default_input(&config)?;
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let path = dir.join(format!("recording-{stamp}.{}", format.extension()));
                write_audio_with_depth(
                    &path,
                    &recording.samples,
                    recording.channels,
                    recording.sample_rate,
                    format,
                    bit_depth,
                )
            })();
            let _ = tx.try_send(WebResult::Recording(result));
        });
    }

    fn save_session(&self) {
        let state = crate::session::SessionState {
            queue: self.queue.clone(),
            queue_pos: self.queue_pos,
            view: self.view.as_str().to_string(),
            sort: crate::session::sort_key_to_str(self.sort).to_string(),
            ascending: self.ascending,
            show_eq: self.show_eq,
            show_playlist: self.show_playlist,
            show_visualizer: self.show_visualizer,
            selected: self.selected.iter().cloned().collect(),
            radio_query: self.radio_query.clone(),
            radio_tag: self.radio_tag.clone(),
            radio_only_favorites: self.radio_only_favorites,
        };
        let _ = crate::session::save(&crate::session::path(), &state);
    }

    #[allow(clippy::type_complexity)]
    fn session_key(
        &self,
    ) -> (
        Vec<String>,
        usize,
        View,
        SortKey,
        bool,
        bool,
        bool,
        bool,
        BTreeSet<String>,
        String,
        String,
        bool,
    ) {
        (
            self.queue.clone(),
            self.queue_pos,
            self.view,
            self.sort,
            self.ascending,
            self.show_eq,
            self.show_playlist,
            self.show_visualizer,
            self.selected.clone(),
            self.radio_query.clone(),
            self.radio_tag.clone(),
            self.radio_only_favorites,
        )
    }

    pub fn persist_library(&self) {
        let _ = self.library.lock().unwrap().save(&Library::path());
    }

    fn persist_radio(&self) {
        let _ = self.radio.lock().unwrap().save(&RadioLibrary::path());
    }

    fn log_plugins(&mut self) {
        let tracks = self.library.lock().unwrap().tracks.clone();
        for line in self.plugins.run_all(&tracks) {
            self.log.push(line);
        }
    }

    pub fn scan(&mut self, folders: Vec<String>) {
        let report = {
            let mut lib = self.library.lock().unwrap();
            lib.scan_folders(&folders)
        };
        self.report_scan(&report);
        self.persist_library();
        self.log_plugins();
    }

    fn report_scan(&mut self, report: &ScanReport) {
        self.status = format!(
            "Scan: +{} added, ~{} updated, -{} removed",
            report.added, report.updated, report.removed
        );
        for e in &report.errors {
            self.log.push(format!("[Scan] {e}"));
        }
    }

    pub fn set_queue(&mut self, ids: Vec<String>, start: usize) {
        self.queue = ids;
        self.queue_pos = start.min(self.queue.len().saturating_sub(1));
        self.gapless_next = None;
        self.save_session();
        if let Some(id) = self.queue.get(self.queue_pos).cloned() {
            self.play_id(&id);
        }
    }

    fn record_track_play(&mut self, track: &mut Track) {
        track.play_count += 1;
        track.last_played = crate::library::now_secs();
        if let Some(t) = self.library.lock().unwrap().track_by_id_mut(&track.id) {
            t.play_count = track.play_count;
            t.last_played = track.last_played;
        }
        self.persist_library();
    }

    fn apply_track_replaygain(&mut self, path: &Path) {
        let gain = crate::tagwrite::read_replaygain_tags(path)
            .ok()
            .and_then(|tags| tags.track_gain_db)
            .unwrap_or(0.0);
        self.audio.set_replaygain_gain_db(gain);
    }

    fn mark_track_started(&mut self, track: &Track) {
        self.current_station = None;
        self.lastfm_scrobbled = false;
        self.lastfm_started_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.party_state.record_play(&track.id, Self::now_ms());
        self.save_party_state();
        self.status = format!(
            "Playing {} — {}",
            track.display_artist(),
            track.display_title()
        );
        *self.now_playing.lock().unwrap() = NowPlaying {
            track_id: track.id.clone(),
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.display_album().to_string(),
            position_ms: 0,
            duration_ms: track.duration_ms,
            playing: true,
            source: "library".to_string(),
        };
        self.maybe_fetch_art_and_lyrics(track, false);
        if self.lastfm_ready() {
            let cfg = self.lastfm.clone();
            let artist = track.display_artist().to_string();
            let title = track.display_title().to_string();
            let album = track.display_album().to_string();
            let duration_secs = (track.duration_ms / 1000) as u32;
            self.spawn_lastfm("now-playing", move || {
                crate::lastfm::update_now_playing(&artist, &title, &album, duration_secs, &cfg)
                    .map(|_| format!("Now playing: {artist} — {title}"))
            });
        }
    }

    fn play_id(&mut self, id: &str) {
        let Some(mut track) = self.library.lock().unwrap().track_by_id(id).cloned() else {
            return;
        };
        self.record_track_play(&mut track);
        self.current_station = None;
        self.gapless_next = None;
        self.apply_track_replaygain(Path::new(&track.path));
        match self.audio.play(MediaSource::File(track.path.clone())) {
            Ok(()) => {
                self.mark_track_started(&track);
                self.preload_gapless_next();
                self.save_session();
            }
            Err(e) => {
                self.status = format!("Playback error: {e}");
                self.log.push(format!("[Audio] {e}"));
            }
        }
    }

    fn gapless_next_index(&self) -> Option<usize> {
        if !self.gapless || !self.audio.gapless_enabled() || self.current_station.is_some() {
            return None;
        }
        if self.queue.is_empty() || self.repeat == RepeatMode::One {
            return None;
        }
        let next = self.queue_pos + 1;
        if next < self.queue.len() {
            Some(next)
        } else if self.repeat == RepeatMode::All && !self.shuffle {
            Some(0)
        } else {
            None
        }
    }

    fn preload_gapless_next(&mut self) {
        self.gapless_next = None;
        let Some(index) = self.gapless_next_index() else {
            return;
        };
        let Some(next_id) = self.queue.get(index).cloned() else {
            return;
        };
        if index == self.queue_pos && self.queue.len() == 1 && self.repeat != RepeatMode::All {
            return;
        }
        let Some(path) = self
            .library
            .lock()
            .unwrap()
            .track_by_id(&next_id)
            .map(|track| PathBuf::from(&track.path))
        else {
            return;
        };
        match self
            .audio
            .append_gapless(MediaSource::File(path.clone()))
        {
            Ok(()) => {
                self.gapless_next = Some((index, next_id));
            }
            Err(e) => {
                self.log.push(format!("[Gapless] {e}"));
            }
        }
    }

    fn advance_gapless(&mut self) {
        let Some((index, id)) = self.gapless_next.take() else {
            return;
        };
        if self.queue.get(index) != Some(&id) {
            self.next_track();
            return;
        }
        let Some(mut track) = self.library.lock().unwrap().track_by_id(&id).cloned() else {
            self.next_track();
            return;
        };
        self.queue_pos = index;
        self.record_track_play(&mut track);
        self.apply_track_replaygain(Path::new(&track.path));
        self.mark_track_started(&track);
        self.preload_gapless_next();
        self.save_session();
    }

    fn cancel_gapless_prequeue(&mut self) {
        if self.gapless_next.take().is_none() {
            return;
        }
        let Some(id) = self.queue.get(self.queue_pos).cloned() else {
            return;
        };
        let Some(track) = self.library.lock().unwrap().track_by_id(&id).cloned() else {
            return;
        };
        let position = self.audio.position();
        self.apply_track_replaygain(Path::new(&track.path));
        if self
            .audio
            .play(MediaSource::File(track.path.clone()))
            .is_ok()
        {
            let _ = self.audio.seek(position);
        }
    }

    fn queue_reorder_item(&mut self, from: usize, to: usize) {
        if from >= self.queue.len() || to >= self.queue.len() || from == to {
            return;
        }
        self.cancel_gapless_prequeue();
        let item = self.queue.remove(from);
        self.queue.insert(to, item);
        if self.queue_pos == from {
            self.queue_pos = to;
        } else if from < self.queue_pos && to >= self.queue_pos {
            self.queue_pos -= 1;
        } else if from > self.queue_pos && to <= self.queue_pos {
            self.queue_pos += 1;
        }
        self.queue_pos = self.queue_pos.min(self.queue.len().saturating_sub(1));
        self.save_session();
    }

    fn queue_remove_item(&mut self, index: usize) {
        if index >= self.queue.len() {
            return;
        }
        self.cancel_gapless_prequeue();
        self.queue.remove(index);
        if self.queue.is_empty() {
            self.queue_pos = 0;
        } else {
            if index < self.queue_pos {
                self.queue_pos -= 1;
            } else if index == self.queue_pos && self.queue_pos >= self.queue.len() {
                self.queue_pos = self.queue.len() - 1;
            }
            self.queue_pos = self.queue_pos.min(self.queue.len() - 1);
        }
        self.save_session();
    }

    fn queue_play_next_item(&mut self, id: &str) {
        self.cancel_gapless_prequeue();
        if self.queue.is_empty() {
            self.queue.push(id.to_string());
            self.queue_pos = 0;
            self.save_session();
            return;
        }
        let insert_at = (self.queue_pos + 1).min(self.queue.len());
        if self.queue.get(insert_at).is_some_and(|existing| existing == id) {
            return;
        }
        self.queue.insert(insert_at, id.to_string());
        self.save_session();
    }

    fn queue_move_item_next(&mut self, index: usize) {
        if index >= self.queue.len() || index == self.queue_pos {
            return;
        }
        self.cancel_gapless_prequeue();
        let id = self.queue.remove(index);
        if index < self.queue_pos {
            self.queue_pos = self.queue_pos.saturating_sub(1);
        }
        let insert_at = (self.queue_pos + 1).min(self.queue.len());
        self.queue.insert(insert_at, id);
        self.save_session();
    }

    fn queue_view(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        let rows: Vec<(usize, String, String, String, String)> = {
            let lib = self.library.lock().unwrap();
            self.queue
                .iter()
                .enumerate()
                .map(|(idx, id)| {
                    if let Some(track) = lib.track_by_id(id) {
                        (
                            idx,
                            id.clone(),
                            track.display_title().to_string(),
                            track.display_artist().to_string(),
                            format_duration(track.duration_ms),
                        )
                    } else {
                        (
                            idx,
                            id.clone(),
                            "(missing track)".to_string(),
                            String::new(),
                            String::new(),
                        )
                    }
                })
                .collect()
        };
        let mut action: Option<(usize, &'static str, String)> = None;
        card(ui, false, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("≡ Playback Queue · {} track(s)", rows.len()))
                        .size(15.0)
                        .strong(),
                );
                if !rows.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "Current {}/{}",
                            self.queue_pos + 1,
                            rows.len()
                        ))
                        .size(11.5)
                        .color(colors.subtitle),
                    );
                }
                if ui
                    .add(pill_button(RichText::new("▶ Play Queue").size(13.0)))
                    .clicked()
                    && !rows.is_empty()
                {
                    let pos = self.queue_pos.min(rows.len() - 1);
                    if let Some(id) = self.queue.get(pos).cloned() {
                        self.play_id(&id);
                    }
                }
                if ui
                    .add(pill_button(RichText::new("Clear Queue").size(13.0)))
                    .clicked()
                {
                    self.cancel_gapless_prequeue();
                    self.queue.clear();
                    self.queue_pos = 0;
                    self.save_session();
                    self.status = "Queue cleared".to_string();
                }
            });
            ui.add_space(6.0);
            ui.separator();
            if rows.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("The playback queue is empty — play a track or playlist to fill it.")
                        .size(13.0)
                        .color(colors.subtitle),
                );
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("queue-view")
                .show(ui, |ui| {
                    for (idx, id, title, artist, duration) in &rows {
                        let current = *idx == self.queue_pos;
                        let fill = if current {
                            colors.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        };
                        egui::Frame::NONE
                            .fill(fill)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{:02}", idx + 1))
                                            .monospace()
                                            .size(11.5)
                                            .color(colors.subtitle),
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("▶").size(13.0))
                                                .frame(false),
                                        )
                                        .on_hover_text("Play this track")
                                        .clicked()
                                    {
                                        action = Some((*idx, "play", id.clone()));
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("⤒").size(13.0))
                                                .frame(false),
                                        )
                                        .on_hover_text("Play next")
                                        .clicked()
                                    {
                                        action = Some((*idx, "next", id.clone()));
                                    }
                                    if ui
                                        .add_enabled(
                                            *idx > 0,
                                            egui::Button::new(RichText::new("↑").size(13.0))
                                                .frame(false),
                                        )
                                        .on_hover_text("Move up")
                                        .clicked()
                                    {
                                        action = Some((*idx, "up", id.clone()));
                                    }
                                    if ui
                                        .add_enabled(
                                            *idx + 1 < rows.len(),
                                            egui::Button::new(RichText::new("↓").size(13.0))
                                                .frame(false),
                                        )
                                        .on_hover_text("Move down")
                                        .clicked()
                                    {
                                        action = Some((*idx, "down", id.clone()));
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("✕").size(13.0))
                                                .frame(false),
                                        )
                                        .on_hover_text("Remove from queue")
                                        .clicked()
                                    {
                                        action = Some((*idx, "remove", id.clone()));
                                    }
                                    let title_color = if current {
                                        colors.accent
                                    } else {
                                        ui.visuals().text_color()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(title)
                                                .size(13.5)
                                                .strong()
                                                .color(title_color),
                                        )
                                        .truncate(),
                                    );
                                    if !artist.is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(artist)
                                                    .size(12.0)
                                                    .color(colors.subtitle),
                                            )
                                            .truncate(),
                                        );
                                    }
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(duration)
                                                    .size(11.5)
                                                    .color(colors.subtitle),
                                            );
                                        },
                                    );
                                });
                            });
                    }
                });
        });
        if let Some((idx, kind, id)) = action {
            match kind {
                "play" => {
                    self.queue_pos = idx.min(self.queue.len().saturating_sub(1));
                    self.play_id(&id);
                    self.save_session();
                }
                "next" => self.queue_move_item_next(idx),
                "up" => {
                    if idx > 0 {
                        self.queue_reorder_item(idx, idx - 1);
                    }
                }
                "down" => {
                    if idx + 1 < self.queue.len() {
                        self.queue_reorder_item(idx, idx + 1);
                    }
                }
                "remove" => self.queue_remove_item(idx),
                _ => {}
            }
        }
    }

    fn track_table(&mut self, ui: &mut egui::Ui) {

    fn play_station(&mut self, station: Station) {
        self.gapless_next = None;
        self.audio.set_replaygain_gain_db(0.0);
        match self.audio.play(MediaSource::Stream(station.url.clone())) {
            Ok(()) => {
                self.status = format!("Radio: {}", station.name);
                self.current_station = Some(station.clone());
                self.lastfm_scrobbled = true;
                *self.now_playing.lock().unwrap() = NowPlaying {
                    track_id: station.id.clone(),
                    title: station.name.clone(),
                    artist: if station.genre.is_empty() {
                        "Web Radio".into()
                    } else {
                        station.genre.clone()
                    },
                    album: station.country.clone(),
                    position_ms: 0,
                    duration_ms: 0,
                    playing: true,
                    source: "radio".to_string(),
                };
            }
            Err(e) => {
                self.status = format!("Radio error: {e}");
                self.log.push(format!("[Radio] {e}"));
            }
        }
    }

    fn play_pause(&mut self) {
        match self.audio.status() {
            PlaybackStatus::Stopped => {
                if self.current_station.is_some() {
                    if let Some(s) = self.current_station.clone() {
                        self.play_station(s);
                    }
                } else if let Some(id) = self.queue.get(self.queue_pos).cloned() {
                    self.play_id(&id);
                } else {
                    let first_id = self
                        .library
                        .lock()
                        .unwrap()
                        .tracks
                        .first()
                        .map(|t| t.id.clone());
                    if let Some(id) = first_id {
                        self.set_queue(vec![id], 0);
                    }
                }
            }
            PlaybackStatus::Playing => self.audio.pause(),
            PlaybackStatus::Paused => self.audio.resume(),
        }
    }

    fn next_track(&mut self) {
        self.gapless_next = None;
        if self.party.enabled {
            let tracks = self.library.lock().unwrap().tracks.clone();
            let remaining = self.queue.len().saturating_sub(self.queue_pos + 1);
            if remaining < 2 {
                let picks = self
                    .party_state
                    .prefill_queue(&tracks, &self.party, Self::now_ms(), 3);
                if !picks.is_empty() && self.queue.is_empty() {
                    self.queue = picks;
                    self.queue_pos = 0;
                    let id = self.queue[0].clone();
                    self.play_id(&id);
                    self.status = format!("🎉 Party auto-DJ: {}", self.status);
                    return;
                }
                let mut added = 0usize;
                for id in picks {
                    let current = self.queue.get(self.queue_pos) == Some(&id);
                    let upcoming = self
                        .queue
                        .iter()
                        .skip(self.queue_pos + 1)
                        .any(|existing| existing == &id);
                    if !current && !upcoming {
                        self.queue.push(id);
                        added += 1;
                    }
                }
                if added > 0 {
                    self.save_party_state();
                }
            }
            if self.queue_pos + 1 >= self.queue.len()
                && let Some(id) = self
                    .party_state
                    .next_track(&tracks, &self.party, Self::now_ms())
            {
                self.queue = vec![id.clone()];
                self.queue_pos = 0;
                self.play_id(&id);
                self.status = format!("🎉 Party auto-DJ: {}", self.status);
                return;
            }
        }
        if self.queue.is_empty() {
            return;
        }
        self.queue_pos += 1;
        if self.queue_pos >= self.queue.len() {
            if self.repeat == RepeatMode::All || self.shuffle {
                self.queue_pos = 0;
                if self.shuffle {
                    shuffle_in_place(&mut self.queue);
                }
            } else {
                self.queue_pos = self.queue.len() - 1;
                self.audio.stop();
                return;
            }
        }
        if let Some(id) = self.queue.get(self.queue_pos).cloned() {
            self.play_id(&id);
        }
    }

    fn prev_track(&mut self) {
        if self.audio.position() > Duration::from_secs(3) {
            let _ = self.audio.seek(Duration::ZERO);
            return;
        }
        if self.queue_pos > 0 {
            self.queue_pos -= 1;
        }
        if let Some(id) = self.queue.get(self.queue_pos).cloned() {
            self.play_id(&id);
        }
    }

    fn maybe_fetch_art_and_lyrics(&mut self, track: &Track, force: bool) {
        if !force && !self.settings.fetch_art_and_lyrics {
            return;
        }
        if force {
            web::clear_cover_cache(&track.id);
            web::clear_lyrics_cache(&track.id);
            self.missing_covers.remove(&track.id);
            self.covers.remove(&track.id);
        }
        let needs_cover = force
            || (track
                .cover_path
                .as_deref()
                .is_none_or(|p| !Path::new(p).is_file())
                && web::cached_cover_exists(&track.id).is_none());
        if needs_cover {
            let (id, artist, album) = (track.id.clone(), track.artist.clone(), track.album.clone());
            let tx = self.web_tx.clone();
            std::thread::spawn(move || {
                let result = web::fetch_cover(&id, &artist, &album);
                let _ = tx.try_send(WebResult::Cover(id, result));
            });
        }
        if force || track.lyrics.trim().is_empty() {
            let (id, artist, title, album, dur) = (
                track.id.clone(),
                track.artist.clone(),
                track.title.clone(),
                track.album.clone(),
                (track.duration_ms / 1000) as u32,
            );
            let tx = self.web_tx.clone();
            std::thread::spawn(move || {
                let result = web::fetch_lyrics(&id, &artist, &title, &album, dur);
                let _ = tx.try_send(WebResult::Lyrics(id, result));
            });
        }
    }

    fn finish_recording(&mut self, result: Result<PathBuf, String>) {
        self.recording_active = false;
        match result {
            Ok(path) => {
                let folder = path
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.scan(vec![folder]);
                self.status = format!("Recorded {}", path.display());
                self.log.push(format!("[Record] saved {}", path.display()));
            }
            Err(e) => {
                self.status = format!("Recording failed: {e}");
                self.log.push(format!("[Record] {e}"));
            }
        }
    }

    fn poll_web(&mut self) {
        let mut recorded = None;
        let mut audio_edit = None;
        let mut mixdown = None;
        let Some(rx) = self.web_rx.take() else {
            return;
        };
        while let Ok(msg) = rx.try_recv() {
            match msg {
                WebResult::Cover(id, Ok(path)) => {
                    if let Some(t) = self.library.lock().unwrap().track_by_id_mut(&id) {
                        t.cover_path = Some(path.to_string_lossy().into_owned());
                    }
                    self.dirty = true;
                    self.covers.remove(&id);
                    self.missing_covers.remove(&id);
                }
                WebResult::Cover(_, Err(_)) => {}
                WebResult::Lyrics(id, Ok(lyrics)) => {
                    if let Some(t) = self.library.lock().unwrap().track_by_id_mut(&id) {
                        t.lyrics = lyrics;
                    }
                    self.dirty = true;
                }
                WebResult::Lyrics(_, Err(_)) => {}
                WebResult::RadioSearch(result) => match result {
                    Ok(stations) => {
                        self.radio_results = stations;
                        self.status = format!("{} radio stations found", self.radio_results.len());
                    }
                    Err(e) => {
                        self.status = format!("Radio search failed: {e}");
                        self.log.push(format!("[Radio] {e}"));
                    }
                },
                WebResult::Recording(result) => recorded = Some(result),
                WebResult::AudioEdit(result) => audio_edit = Some(result),
                WebResult::Mixdown(result) => mixdown = Some(result),
                WebResult::LastFm(action, result) => match result {
                    Ok(message) => {
                        self.log.push(format!("[Last.fm] {message}"));
                        if action == "love" || action == "scrobble" {
                            self.status = message;
                        }
                    }
                    Err(e) => {
                        let safe = self.redact_lastfm(&e);
                        self.status = format!("Last.fm {action} failed: {safe}");
                        self.log.push(format!("[Last.fm] {action}: {safe}"));
                    }
                },
                WebResult::Scrobble(entry, result) => match result {
                    Ok(message) => {
                        self.log.push(format!("[Last.fm] {message}"));
                        self.status = message;
                    }
                    Err(e) => {
                        let safe = self.redact_lastfm(&e);
                        let label = format!("{} — {}", entry.artist, entry.title);
                        self.queue_offline_scrobble(entry);
                        self.status =
                            format!("Last.fm scrobble failed (queued offline): {safe}");
                        self.log.push(format!(
                            "[Last.fm] scrobble failed for {label}: {safe} (queued offline)"
                        ));
                    }
                },
                WebResult::LastFmQueueFlushed {
                    remaining,
                    flushed,
                    error,
                } => {
                    self.lastfm_flush_active = false;
                    let snapshot = std::mem::take(&mut self.lastfm_flush_snapshot);
                    let mut merged = remaining;
                    for entry in self.lastfm_queue.drain(..) {
                        if !snapshot.contains(&entry) && !merged.contains(&entry) {
                            merged.push(entry);
                        }
                    }
                    self.lastfm_queue = merged;
                    self.save_lastfm_queue();
                    if flushed > 0 {
                        let message = format!("Flushed {flushed} queued Last.fm scrobble(s)");
                        self.log.push(format!("[Last.fm] {message}"));
                        self.status = message;
                    }
                    if let Some(e) = error {
                        let safe = self.redact_lastfm(&e);
                        self.log
                            .push(format!("[Last.fm] offline queue retry failed: {safe}"));
                    }
                }
            }
        }
        self.web_rx = Some(rx);
        if let Some(result) = recorded {
            self.finish_recording(result);
        }
        if let Some(result) = audio_edit {
            self.finish_audio_edit(result);
        }
        if let Some(result) = mixdown {
            self.finish_mixdown(result);
        }
    }

    fn cover_texture(&mut self, ctx: &egui::Context, track: &Track) -> Option<TextureHandle> {
        if self.missing_covers.contains(&track.id) {
            return None;
        }
        if let Some(tex) = self.covers.get(&track.id) {
            return Some(tex.clone());
        }
        let path = track
            .cover_path
            .as_deref()
            .and_then(|p| web::cached_cover_exists(&track.id).or_else(|| Some(PathBuf::from(p))))?;
        let Ok(bytes) = std::fs::read(path) else {
            self.missing_covers.insert(track.id.clone());
            return None;
        };
        let Ok(img) = image::load_from_memory(&bytes) else {
            self.missing_covers.insert(track.id.clone());
            return None;
        };
        let img = img.to_rgba8();
        let (w, h) = img.dimensions();
        if w > 1024 || h > 1024 {
            self.missing_covers.insert(track.id.clone());
            return None;
        }
        let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img);
        let tex = ctx.load_texture(
            format!("cover-{}", track.id),
            image,
            egui::TextureOptions::default(),
        );
        // Bound texture memory: at most 128 cached covers (~20 MB VRAM).
        if self.covers.len() >= 128 {
            if let Some(oldest) = self.covers.keys().next().cloned() {
                self.covers.remove(&oldest);
                ctx.forget_image(&format!("cover-{oldest}"));
            }
        }
        self.covers.insert(track.id.clone(), tex.clone());
        Some(tex)
    }

    fn visible_tracks<'a>(&self, lib: &'a Library) -> Vec<&'a Track> {
        let playlist_set: Option<std::collections::BTreeSet<String>> = match &self.nav {
            NavSelection::Playlist(id) => lib
                .playlists
                .iter()
                .find(|p| p.id == *id)
                .map(|p| lib.playlist_track_ids(p).into_iter().collect()),
            _ => None,
        };
        let query = self.search.clone();
        let mut tracks: Vec<&Track> = lib
            .sorted_tracks(self.sort, self.ascending)
            .into_iter()
            .filter(|t| search_matches_track(t, &query))
            .filter(|t| match &self.nav {
                NavSelection::None => true,
                NavSelection::Artist(a) => {
                    t.artist.eq_ignore_ascii_case(a) || t.album_artist.eq_ignore_ascii_case(a)
                }
                NavSelection::Album(a) => t.album.eq_ignore_ascii_case(a),
                NavSelection::Genre(g) => t.genre.eq_ignore_ascii_case(g),
                NavSelection::Playlist(_) => {
                    playlist_set.as_ref().is_some_and(|set| set.contains(&t.id))
                }
            })
            .collect();
        if self.view == View::Recent {
            tracks.retain(|t| t.last_played > 0);
            tracks.sort_by(|a, b| b.last_played.cmp(&a.last_played));
        } else if self.view == View::TopRated {
            tracks.retain(|t| t.rating >= 3);
            tracks.sort_by(|a, b| {
                b.rating
                    .cmp(&a.rating)
                    .then(a.display_title().cmp(b.display_title()))
            });
        }
        tracks
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        if !self.is_winamp() && modern_ui(ui) {
            let dark = ui.visuals().dark_mode;
            let bg = if dark {
                Color32::from_rgb(0x14, 0x1A, 0x22)
            } else {
                Color32::from_rgb(0xFC, 0xFD, 0xFF)
            };
            let border = if dark {
                Color32::from_rgb(0x28, 0x33, 0x44)
            } else {
                Color32::from_rgb(0xE0, 0xE7, 0xF2)
            };
            egui::Panel::top("menubar")
                .frame(
                    egui::Frame::NONE
                        .fill(bg)
                        .inner_margin(Margin::symmetric(14, 8))
                        .stroke(Stroke::new(1.0, border)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("🦒").size(20.0));
                        ui.label(
                            RichText::new("SoundGiraffe")
                                .size(17.0)
                                .strong()
                                .color(colors.accent),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            pill_scope(ui, |ui| {
                                self.skin_combo(ui);
                                self.theme_combo(ui);
                                if ui.button("⚙").on_hover_text("Settings").clicked() {
                                    self.view = View::Settings;
                                }
                            });
                            let remaining = ui.available_width();
                            if remaining > 60.0 {
                                let status_text = match self.sleep_remaining_text() {
                                    Some(left) => format!("{} • ⏱ Sleep {left}", self.status),
                                    None => self.status.clone(),
                                };
                                ui.allocate_ui_with_layout(
                                    Vec2::new(remaining, 22.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&status_text)
                                                    .size(12.0)
                                                    .color(colors.subtitle),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&status_text);
                                    },
                                );
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        pill_scope(ui, |ui| self.header_actions(ui, true));
                    });
                });
            return;
        }
        egui::Panel::top("menubar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("🦒 SoundGiraffe");
                ui.separator();
                self.header_actions(ui, false);
                ui.separator();
                let status_text = match self.sleep_remaining_text() {
                    Some(left) => format!("{} • Sleep {left}", self.status),
                    None => self.status.clone(),
                };
                ui.label(RichText::new(status_text).color(colors.lcd_fg).small());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.skin_combo(ui);
                    self.theme_combo(ui);
                    if ui.button("⚙").on_hover_text("Settings").clicked() {
                        self.view = View::Settings;
                    }
                });
            });
        });
    }

    fn header_actions(&mut self, ui: &mut egui::Ui, modern: bool) {
        let label = |s: &str| {
            if modern {
                RichText::new(s).size(13.0)
            } else {
                RichText::new(s)
            }
        };
        let action = |text: RichText| {
            if modern {
                pill_button(text)
            } else {
                egui::Button::new(text)
            }
        };
        if ui.add(action(label("📂 Add Folder"))).clicked() {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                self.dialog = Some(Dialog::AddFolder {
                    input: folder.to_string_lossy().into_owned(),
                });
            }
        }
        if ui.add(action(label("🎵 Add Files"))).clicked() {
            self.add_files_dialog();
        }
        if ui.add(action(label("🗒 New Playlist"))).clicked() {
            self.dialog = Some(Dialog::NewPlaylist {
                name: String::new(),
                from_selection: !self.selected.is_empty(),
            });
        }
        if ui.add(action(label("📥 Import Playlist…"))).clicked() {
            self.import_playlist_picker();
        }
        ui.menu_button(label("💾 Backup"), |ui| {
            if ui.button("Backup Library…").clicked() {
                self.dialog = Some(Dialog::Backup {
                    path: crate::paths::config_dir()
                        .join("soundgiraffe-backup.json")
                        .to_string_lossy()
                        .into_owned(),
                    options: BackupOptions::default(),
                    result: None,
                });
                ui.close();
            }
            if ui.button("Restore Backup…").clicked() {
                self.dialog = Some(Dialog::Restore {
                    path: String::new(),
                    options: BackupOptions::default(),
                    result: None,
                });
                ui.close();
            }
        });
        ui.menu_button(label("↔ USB Bundle"), |ui| {
            if ui.button("Export to USB…").clicked() {
                self.dialog = Some(Dialog::UsbBundle {
                    input: String::new(),
                    mode: UsbBundleMode::Export,
                });
                ui.close();
            }
            if ui.button("Import from USB…").clicked() {
                self.dialog = Some(Dialog::UsbBundle {
                    input: String::new(),
                    mode: UsbBundleMode::Import,
                });
                ui.close();
            }
        });
        ui.menu_button(label("↶ Edit"), |ui| {
            if let Some(label) = self.undo.undo_label() {
                if ui.button(format!("↶ Undo: {label}")).clicked() {
                    self.undo_action();
                    ui.close();
                }
            } else {
                ui.label("Nothing to undo");
            }
            if let Some(label) = self.undo.redo_label() {
                if ui.button(format!("↷ Redo: {label}")).clicked() {
                    self.redo_action();
                    ui.close();
                }
            } else {
                ui.label("Nothing to redo");
            }
            let labels = self.undo.diff_labels();
            if !labels.is_empty() {
                ui.separator();
                ui.label(RichText::new("History").small().strong());
                for label in labels.iter().rev().take(10) {
                    ui.label(RichText::new(format!("• {label}")).small());
                }
            }
        });
        let party_label = if self.party.enabled {
            "🎉 Party: ON"
        } else {
            "🎉 Party"
        };
        let party = if modern {
            toggle_button(
                ui,
                RichText::new(party_label).size(13.0),
                self.party.enabled,
                true,
            )
        } else {
            ui.selectable_label(self.party.enabled, party_label)
        };
        if party
            .on_hover_text("Party / auto-DJ continuous playback (J for bookmarks)")
            .clicked()
        {
            self.set_party_enabled(!self.party.enabled);
        }
        if ui.add(action(label("⚑ Bookmarks"))).clicked() {
            self.dialog = Some(Dialog::Bookmarks {
                label: String::new(),
            });
        }
        let record_label = if self.recording_active {
            "⏺ Recording…"
        } else {
            "⏺ Record"
        };
        let record = if modern {
            pill_button(RichText::new(record_label).size(13.0))
        } else {
            egui::Button::new(record_label)
        };
        if ui
            .add_enabled(!self.recording_active, record)
            .on_hover_text("Record from the default input device")
            .clicked()
        {
            self.dialog = Some(Dialog::Record {
                format: RecordFormat::Wav,
                bit_depth: PcmBitDepth::Sixteen,
                sample_rate: 44_100,
                channels: 2,
            });
        }
        if self.selected.len() == 1
            && ui.add(action(label("✎ Edit Tags"))).clicked()
            && let Some(id) = self.selected.iter().next().cloned()
            && let Some(t) = self.library.lock().unwrap().track_by_id(&id)
        {
            self.dialog = Some(Dialog::TagEditor {
                id: id.clone(),
                edits: crate::tagwrite::TagEdits {
                    title: Some(t.title.clone()),
                    artist: Some(t.artist.clone()),
                    album: Some(t.album.clone()),
                    genre: Some(t.genre.clone()),
                    year: (t.year > 0).then_some(t.year),
                    track: (t.track > 0).then_some(t.track),
                    rating: Some(t.rating),
                    comment: Some(t.comment.clone()),
                },
            });
        }
        ui.menu_button(label("⏱ Sleep"), |ui| {
            if let Some(left) = self.sleep_remaining_text() {
                ui.label(format!("Remaining: {left}"));
            }
            for mins in [5, 15, 30, 60] {
                if ui.button(format!("Stop in {mins} min")).clicked() {
                    self.set_sleep_timer(mins);
                    ui.close();
                }
            }
            if ui.button("Cancel timer").clicked() {
                self.cancel_sleep_timer();
                ui.close();
            }
        });
    }

    fn skin_combo(&mut self, ui: &mut egui::Ui) {
        let skin = self.current_skin();
        egui::ComboBox::from_id_salt("skin-combo")
            .selected_text(skin.label())
            .show_ui(ui, |ui| {
                for s in Skin::ALL {
                    if ui
                        .selectable_value(&mut self.skin_name, s.as_str().to_string(), s.label())
                        .clicked()
                    {
                        self.skin_pack = SkinPack::builtin(classic_palette(s));
                        self.settings.skin = self.skin_name.clone();
                        self.persist_settings();
                    }
                }
                for (label, path) in crate::skins::available_skins() {
                    if !path.as_os_str().is_empty()
                        && ui
                            .selectable_value(&mut self.skin_name, label.clone(), &label)
                            .clicked()
                    {
                        if let Ok(pack) = SkinPack::load(&path) {
                            self.skin_pack = pack;
                        }
                    }
                }
                ui.separator();
                if ui.button("Load Skin…").clicked() {
                    self.dialog = Some(Dialog::LoadSkin {
                        input: String::new(),
                    });
                }
            });
    }

    fn theme_combo(&mut self, ui: &mut egui::Ui) {
        let pref = preference_from_str(&self.settings.theme);
        egui::ComboBox::from_id_salt("theme-combo")
            .selected_text(match pref {
                ThemePreference::System => "Follow OS",
                ThemePreference::Dark => "Dark",
                ThemePreference::Light => "Light",
            })
            .show_ui(ui, |ui| {
                for (label, value) in [
                    ("Follow OS", "system"),
                    ("Dark", "dark"),
                    ("Light", "light"),
                ] {
                    ui.selectable_value(&mut self.settings.theme, value.to_string(), label);
                }
            });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let (track_count, artists, albums, genres, playlists, playlist_counts) = {
            let lib = self.library.lock().unwrap();
            let playlists = lib.playlists.clone();
            let playlist_counts = lib
                .playlists
                .iter()
                .map(|p| {
                    if p.auto.is_some() {
                        0
                    } else {
                        p.track_ids.len()
                    }
                })
                .collect::<Vec<_>>();
            (
                lib.tracks.len(),
                lib.artists(),
                lib.albums(),
                lib.genres(),
                playlists,
                playlist_counts,
            )
        };
        let colors = ui_colors(ui.visuals());
        let dark = ui.visuals().dark_mode;
        let panel_bg = if dark {
            Color32::from_rgb(0x12, 0x18, 0x21)
        } else {
            Color32::from_rgb(0xF2, 0xF6, 0xFB)
        };
        let border = if dark {
            Color32::from_rgb(0x28, 0x33, 0x44)
        } else {
            Color32::from_rgb(0xE0, 0xE7, 0xF2)
        };
        let response = egui::Panel::left("nav")
            .resizable(true)
            .default_size(224.0)
            .min_size(176.0)
            .frame(
                egui::Frame::NONE
                    .fill(panel_bg)
                    .inner_margin(Margin::symmetric(10, 10)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 3.0;
                        sidebar_section(ui, "LIBRARY", colors, true);
                        if nav_row(ui, "♫", "Now Playing", None, self.view == View::NowPlaying) {
                            self.view = View::NowPlaying;
                            self.nav = NavSelection::None;
                        }
                        if nav_row(
                            ui,
                            "☰",
                            "Tracks",
                            Some(track_count),
                            self.view == View::Tracks && self.nav == NavSelection::None,
                        ) {
                            self.view = View::Tracks;
                            self.nav = NavSelection::None;
                        }
                        if nav_row(
                            ui,
                            "≡",
                            "Queue",
                            Some(self.queue.len()),
                            self.view == View::Queue,
                        ) {
                            self.view = View::Queue;
                            self.nav = NavSelection::None;
                        }
                        if nav_row(ui, "◷", "Recent", None, self.view == View::Recent) {
                            self.view = View::Recent;
                            self.nav = NavSelection::None;
                        }
                        if nav_row(ui, "★", "Top Rated", None, self.view == View::TopRated) {
                            self.view = View::TopRated;
                            self.nav = NavSelection::None;
                        }
                        sidebar_section(ui, "BROWSE", colors, false);
                        let groups: Vec<(View, String, Vec<String>)> = vec![
                            (View::Artists, "Artists".into(), artists),
                            (View::Albums, "Albums".into(), albums),
                            (View::Genres, "Genres".into(), genres),
                        ];
                        for (view, label, entries) in groups {
                            let heading = RichText::new(format!("{}  ·  {}", label, entries.len()))
                                .size(12.5)
                                .strong()
                                .color(colors.subtitle);
                            egui::CollapsingHeader::new(heading)
                                .default_open(false)
                                .show_unindented(ui, |ui| {
                                    for name in entries {
                                        let sel = NavSelection::from_view(view, &name);
                                        if nav_row(ui, "", &name, None, self.nav == sel) {
                                            self.view = view;
                                            self.nav = sel;
                                        }
                                    }
                                });
                        }
                        sidebar_section(ui, "PLAYLISTS", colors, false);
                        for (idx, pl) in playlists.iter().enumerate() {
                            let icon = if pl.auto.is_some() { "✦" } else { "♱" };
                            let count =
                                playlist_counts.get(idx).copied().filter(|count| *count > 0);
                            if nav_row(
                                ui,
                                icon,
                                &pl.name,
                                count,
                                self.nav == NavSelection::Playlist(pl.id.clone()),
                            ) {
                                self.view = View::Playlists;
                                self.nav = NavSelection::Playlist(pl.id.clone());
                            }
                        }
                        sidebar_section(ui, "EXTRAS", colors, false);
                        if nav_row(ui, "📻", "Web Radio", None, self.view == View::Radio) {
                            self.view = View::Radio;
                        }
                        if nav_row(ui, "🎙", "Podcasts", None, self.view == View::Podcasts) {
                            self.view = View::Podcasts;
                        }
                        if nav_row(ui, "🧩", "Plugins", None, self.view == View::Plugins) {
                            self.view = View::Plugins;
                        }
                        if nav_row(ui, "🎛", "Mixer / FX", None, self.view == View::MixerFx) {
                            self.view = View::MixerFx;
                        }
                        if nav_row(ui, "〰", "Waveform", None, self.view == View::Waveform) {
                            self.view = View::Waveform;
                        }
                        if nav_row(ui, "🎼", "Multitrack", None, self.view == View::Multitrack) {
                            self.view = View::Multitrack;
                        }
                        if nav_row(ui, "⚙", "Settings", None, self.view == View::Settings) {
                            self.view = View::Settings;
                        }
                    });
            });
        let rect = response.response.rect;
        ui.painter().line_segment(
            [
                Pos2::new(rect.right() - 0.5, rect.top()),
                Pos2::new(rect.right() - 0.5, rect.bottom()),
            ],
            Stroke::new(1.0, border),
        );
    }

    fn main_panel(&mut self, ui: &mut egui::Ui) {
        if self.is_winamp() {
            egui::CentralPanel::default().show(ui, |ui| {
                self.winamp_main(ui);
            });
        } else {
            let bg = ui.visuals().panel_fill;
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(bg)
                        .inner_margin(Margin::symmetric(20, 14)),
                )
                .show(ui, |ui| {
                    self.modern_main(ui);
                });
        }
    }

    fn modern_main(&mut self, ui: &mut egui::Ui) {
        let title = match self.view {
            View::NowPlaying => "Now Playing",
            View::Tracks => "Tracks",
            View::Queue => "Queue",
            View::Artists => "Artists",
            View::Albums => "Albums",
            View::Genres => "Genres",
            View::Recent => "Recently Played",
            View::TopRated => "Top Rated",
            View::Playlists => "Playlists",
            View::Radio => "Web Radio",
            View::Podcasts => "Podcasts",
            View::Plugins => "Plugins",
            View::MixerFx => "Mixer / FX",
            View::Waveform => "Waveform",
            View::Multitrack => "Multitrack",
            View::Settings => "Settings",
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(23.0)
                    .strong()
                    .color(ui.visuals().text_color()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if accent_button(
                    ui,
                    egui::Button::new(
                        RichText::new("▶ Play Selection")
                            .size(13.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .corner_radius(CornerRadius::same(14))
                    .min_size(Vec2::new(0.0, 30.0)),
                )
                .clicked()
                {
                    let ids: Vec<String> = if self.selected.is_empty() {
                        self.visible_tracks(&self.library.lock().unwrap())
                            .iter()
                            .map(|t| t.id.clone())
                            .collect()
                    } else {
                        self.selected.iter().cloned().collect()
                    };
                    self.set_queue(ids, 0);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("🔍 Search library…")
                        .desired_width(270.0)
                        .margin(Margin::symmetric(10, 6)),
                );
            });
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                match self.view {
                    View::NowPlaying => self.now_playing_view(ui),
                    View::Queue => self.queue_view(ui),
                    View::Tracks
                    | View::Artists
                    | View::Albums
                    | View::Genres
                    | View::Recent
                    | View::TopRated
                    | View::Playlists => self.track_table(ui),
                    View::Radio => self.radio_view(ui),
                    View::Podcasts => self.podcasts_view(ui),
                    View::Plugins => self.plugins_view(ui),
                    View::MixerFx => self.mixer_fx_view(ui),
                    View::Waveform => self.waveform_view(ui),
                    View::Multitrack => self.multitrack_view(ui),
                    View::Settings => self.settings_view(ui),
                }
            });
    }

    fn now_playing_view(&mut self, ui: &mut egui::Ui) {
        let np = self.now_playing.lock().unwrap().clone();
        let track = self
            .library
            .lock()
            .unwrap()
            .track_by_id(&np.track_id)
            .cloned();
        let colors = ui_colors(ui.visuals());
        card(ui, true, |ui| {
            ui.horizontal(|ui| {
                let cover_size = 152.0;
                let cover = track.as_ref().and_then(|t| self.cover_texture(ui.ctx(), t));
                if let Some(tex) = cover {
                    ui.add(
                        egui::Image::new(egui::load::SizedTexture::from_handle(&tex))
                            .max_size(Vec2::splat(cover_size))
                            .corner_radius(CornerRadius::same(14)),
                    );
                } else {
                    cover_placeholder(ui, cover_size, colors);
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("NOW PLAYING")
                            .size(10.5)
                            .strong()
                            .color(colors.accent),
                    );
                    ui.add_space(2.0);
                    let nothing = np.title.is_empty();
                    ui.label(
                        RichText::new(if nothing {
                            "Nothing playing"
                        } else {
                            &np.title
                        })
                        .size(28.0)
                        .strong()
                        .color(if nothing {
                            colors.subtitle
                        } else {
                            ui.visuals().text_color()
                        }),
                    );
                    if !np.artist.is_empty() {
                        ui.label(RichText::new(&np.artist).size(16.0).color(colors.subtitle));
                    }
                    if !np.album.is_empty() {
                        ui.label(RichText::new(&np.album).size(13.0).color(colors.subtitle));
                    }
                    ui.add_space(10.0);
                    self.transport(ui);
                    ui.add_space(6.0);
                    self.progress_slider(ui, np.position_ms, np.duration_ms);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(pill_button(RichText::new("♥ Love").size(13.0)))
                            .clicked()
                        {
                            self.love_current_track();
                        }
                        if let Some(t) = &track
                            && ui
                                .add_enabled(
                                    !self.audio_edit_active,
                                    pill_button(RichText::new("✎ Edit Audio").size(13.0)),
                                )
                                .on_hover_text("Offline PCM edit → <config>/edited/")
                                .clicked()
                        {
                            self.dialog = Some(Dialog::AudioEdit {
                                title: t.display_title().to_string(),
                                source: PathBuf::from(&t.path),
                                op: AudioEditKind::FadeIn,
                                ms: 2000,
                                db: 0.0,
                                target_dbfs: -1.0,
                                start_ms: 0,
                                end_ms: (t.duration_ms / 2).max(1000),
                                format: RecordFormat::Wav,
                            });
                        }
                        if self.lastfm.enabled && !self.lastfm.username.is_empty() {
                            ui.label(
                                RichText::new(format!("Last.fm: {}", self.lastfm.username))
                                    .size(11.5)
                                    .color(colors.subtitle),
                            );
                        }
                    });
                });
            });
        });
        ui.add_space(14.0);
        if self.settings.show_lyrics {
            let lyrics = track.as_ref().map(|t| t.lyrics.clone()).unwrap_or_default();
            let lines = web::parse_lrc(&lyrics);
            let active = web::active_lyric_line(&lines, np.position_ms);
            card(ui, false, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("♪ Lyrics").size(15.0).strong());
                    if !lines.is_empty() {
                        ui.label(
                            RichText::new(format!("Synced LRC · {} lines", lines.len()))
                                .size(11.5)
                                .color(colors.subtitle),
                        );
                    }
                    if let Some(t) = &track
                        && ui
                            .add(pill_button(RichText::new("Fetch Art & Lyrics").size(13.0)))
                            .clicked()
                    {
                        self.maybe_fetch_art_and_lyrics(t, true);
                        self.status = format!("Fetching art & lyrics for {}…", t.display_title());
                    }
                    ui.checkbox(
                        &mut self.lyrics_auto_scroll,
                        RichText::new("Auto-scroll").size(12.0),
                    );
                });
                ui.add_space(4.0);
                if lyrics.trim().is_empty() {
                    ui.label(
                        RichText::new("No lyrics yet — fetched automatically from LRCLIB / lyrics.ovh when available, or use Fetch Art & Lyrics.")
                            .size(13.0)
                            .color(colors.subtitle),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("desktop_lyrics_scroll")
                        .max_height(360.0)
                        .show(ui, |ui| {
                            if lines.is_empty() {
                                ui.label(web::plain_lyrics(&lyrics));
                            } else {
                                for (idx, (ms, text)) in lines.iter().enumerate() {
                                    let is_active = active == Some(idx);
                                    let stamp =
                                        format!("{:02}:{:02}", ms / 60_000, (ms / 1000) % 60);
                                    let rich = RichText::new(text)
                                        .size(if is_active { 15.0 } else { 14.0 })
                                        .color(if is_active {
                                            colors.accent
                                        } else {
                                            ui.visuals().text_color()
                                        });
                                    let rich = if is_active { rich.strong() } else { rich };
                                    let row = ui.horizontal(|ui| {
                                        let stamp_clicked = ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new(stamp)
                                                        .monospace()
                                                        .size(11.5)
                                                        .color(if is_active {
                                                            colors.accent
                                                        } else {
                                                            colors.subtitle
                                                        }),
                                                )
                                                .sense(egui::Sense::click()),
                                            )
                                            .clicked();
                                        let text_clicked = ui
                                            .add(egui::Label::new(rich).sense(egui::Sense::click()))
                                            .clicked();
                                        stamp_clicked || text_clicked
                                    });
                                    if row.inner {
                                        if let Err(e) = self.audio.seek(Duration::from_millis(*ms))
                                        {
                                            self.status = format!("Seek failed: {e}");
                                        } else {
                                            self.now_playing.lock().unwrap().position_ms = *ms;
                                        }
                                    }
                                    if self.lyrics_auto_scroll && is_active {
                                        ui.scroll_to_rect(
                                            row.response.rect,
                                            Some(egui::Align::Center),
                                        );
                                    }
                                }
                            }
                        });
                }
            });
        }
        if self.show_eq {
            ui.add_space(14.0);
            self.equalizer_panel(ui);
        }
    }

    fn track_table(&mut self, ui: &mut egui::Ui) {
        struct Row {
            id: String,
            title: String,
            artist: String,
            album: String,
            year: u32,
            genre: String,
            duration_ms: u64,
            rating: u8,
        }
        let colors = ui_colors(ui.visuals());
        let dark = ui.visuals().dark_mode;
        let (rows, track_count) = {
            let lib = self.library.lock().unwrap();
            let tracks = self.visible_tracks(&lib);
            let rows = tracks
                .iter()
                .map(|t| Row {
                    id: t.id.clone(),
                    title: t.display_title().to_string(),
                    artist: t.display_artist().to_string(),
                    album: t.display_album().to_string(),
                    year: t.year,
                    genre: t.genre.clone(),
                    duration_ms: t.duration_ms,
                    rating: t.rating,
                })
                .collect::<Vec<_>>();
            (rows, lib.tracks.len())
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} tracks", track_count))
                    .size(13.0)
                    .color(colors.subtitle),
            );
            if self.view == View::Playlists {
                if let NavSelection::Playlist(id) = &self.nav {
                    let pl = self
                        .library
                        .lock()
                        .unwrap()
                        .playlists
                        .iter()
                        .find(|p| p.id == *id)
                        .cloned();
                    if let Some(pl) = pl {
                        ui.label(RichText::new(format!("• {}", pl.name)).strong().size(13.5));
                        if pl.auto.is_some() {
                            ui.label(
                                RichText::new("(autoplaylist)")
                                    .size(11.5)
                                    .color(colors.subtitle),
                            );
                        } else if ui
                            .add(pill_button(
                                RichText::new("Remove from playlist").size(13.0),
                            ))
                            .clicked()
                        {
                            self.push_undo(format!("Remove from playlist {}", pl.name));
                            if let Some(p) = self
                                .library
                                .lock()
                                .unwrap()
                                .playlists
                                .iter_mut()
                                .find(|p| p.id == pl.id)
                            {
                                p.track_ids.retain(|id| !self.selected.contains(id));
                            }
                            self.persist_library();
                        }
                        if ui
                            .add(pill_button(RichText::new("Export SGPL…").size(13.0)))
                            .clicked()
                        {
                            self.export_playlist_sgpl_dialog(&pl);
                        }
                        if ui
                            .add(pill_button(RichText::new("Export PLS…").size(13.0)))
                            .clicked()
                        {
                            self.export_playlist_pls_dialog(&pl);
                        }
                        if ui
                            .add(pill_button(RichText::new("✕ Delete Playlist").size(13.0)))
                            .clicked()
                        {
                            self.delete_playlist(&pl);
                        }
                    }
                }
                if ui
                    .add(pill_button(RichText::new("+ New Playlist").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::NewPlaylist {
                        name: String::new(),
                        from_selection: true,
                    });
                }
                if ui
                    .add(pill_button(RichText::new("✦ Autoplaylist").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::AutoPlaylist {
                        name: String::new(),
                        rules: AutoPlaylist::default(),
                    });
                }
                if ui
                    .add(pill_button(RichText::new("📥 Import Playlist…").size(13.0)))
                    .clicked()
                {
                    self.import_playlist_picker();
                }
            }
            if !self.selected.is_empty() {
                if ui
                    .add(pill_button(RichText::new("➕ Queue").size(13.0)))
                    .clicked()
                {
                    let selection: Vec<String> = self.selected.iter().cloned().collect();
                    self.queue.extend(selection);
                }
                if ui
                    .add(pill_button(RichText::new("🗂 Organize Files").size(13.0)))
                    .clicked()
                {
                    let preview = self.library.lock().unwrap().organize_preview(
                        &self.settings.organize_pattern,
                        &self.selected.iter().cloned().collect::<Vec<_>>(),
                    );
                    self.dialog = Some(Dialog::OrganizeFiles {
                        template: self.settings.organize_pattern.clone(),
                        preview,
                        result: None,
                    });
                }
                if ui
                    .add(pill_button(RichText::new("Export M3U…").size(13.0)))
                    .clicked()
                {
                    let text = self.library.lock().unwrap().export_m3u(
                        &self.selected.iter().cloned().collect::<Vec<_>>(),
                        "SoundGiraffe",
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("playlist.m3u")
                        .save_file()
                    {
                        let _ = std::fs::write(path, &text);
                    }
                }
                if ui
                    .add(pill_button(RichText::new("XSPF / PLS…").size(13.0)))
                    .clicked()
                {
                    let lib = self.library.lock().unwrap();
                    let selected: Vec<Track> = self
                        .selected
                        .iter()
                        .filter_map(|id| lib.track_by_id(id).cloned())
                        .collect();
                    let xspf = crate::advanced::export_xspf("SoundGiraffe", &selected);
                    let pls = crate::advanced::export_pls(&selected);
                    drop(lib);
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("playlist.xspf")
                        .save_file()
                    {
                        let text = if path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("pls"))
                        {
                            pls
                        } else {
                            xspf
                        };
                        let _ = std::fs::write(path, text);
                    }
                }
                if ui
                    .add(pill_button(RichText::new("♻ Auto-Tag").size(13.0)))
                    .clicked()
                {
                    let mut updated = 0;
                    for id in self.selected.iter().cloned().collect::<Vec<_>>() {
                        let path = self
                            .library
                            .lock()
                            .unwrap()
                            .track_by_id(&id)
                            .map(|t| PathBuf::from(&t.path));
                        if let Some(path) = path
                            && let Ok(edits) = crate::tagwrite::auto_tag_filename(&path)
                            && crate::tagwrite::write_tags(&path, &edits).is_ok()
                        {
                            updated += 1;
                        }
                    }
                    if updated > 0 {
                        self.scan(Vec::new());
                    }
                    self.status = format!("Auto-tagged {updated} files");
                }
            }
            if ui
                .add(pill_button(RichText::new("🔍 Duplicates").size(13.0)))
                .clicked()
            {
                let groups = {
                    let lib = self.library.lock().unwrap();
                    crate::advanced::find_duplicates(&lib.tracks)
                };
                self.status = format!("{} duplicate group(s) found", groups.len());
                self.log.push(format!(
                    "[Duplicates] {} group(s): {} track(s)",
                    groups.len(),
                    groups.iter().map(Vec::len).sum::<usize>()
                ));
                self.dialog = Some(Dialog::Duplicates {
                    groups,
                    result: None,
                });
            }
        });
        ui.add_space(6.0);
        ui.separator();
        let columns: [(SortKey, &str, f32); 7] = [
            (SortKey::Title, "Title", 240.0),
            (SortKey::Artist, "Artist", 150.0),
            (SortKey::Album, "Album", 170.0),
            (SortKey::Year, "Year", 55.0),
            (SortKey::Genre, "Genre", 100.0),
            (SortKey::Duration, "Time", 60.0),
            (SortKey::Rating, "Rating", 95.0),
        ];
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(22.0, 20.0),
                Layout::left_to_right(Align::Center),
                |_ui| {},
            );
            for (key, label, width) in columns {
                let arrow = if self.sort == key {
                    if self.ascending { "▲" } else { "▼" }
                } else {
                    ""
                };
                let text = if arrow.is_empty() {
                    label.to_string()
                } else {
                    format!("{label} {arrow}")
                };
                let active = self.sort == key;
                let color = if active {
                    colors.accent
                } else {
                    colors.subtitle
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(width, 20.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(text).size(12.0).strong().color(color),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            if self.sort == key {
                                self.ascending = !self.ascending;
                            } else {
                                self.sort = key;
                                self.ascending = true;
                            }
                        }
                    },
                );
            }
        });
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);
        let np_id = self.now_playing.lock().unwrap().track_id.clone();
        let playing_now = self.audio.status() == PlaybackStatus::Playing;
        let row_w = ui.available_width().max(1.0);
        let hover_bg = if dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 10)
        } else {
            Color32::from_rgb(0xED, 0xF3, 0xFB)
        };
        let stripe = if dark {
            Color32::from_rgb(0x1A, 0x22, 0x2F)
        } else {
            Color32::from_rgb(0xF4, 0xF7, 0xFC)
        };
        let selected_bg = colors.accent_soft;
        let playing_bg = if dark {
            crate::theme::mix_colors(colors.surface, colors.accent, 0.10)
        } else {
            crate::theme::mix_colors(Color32::WHITE, colors.accent, 0.06)
        };
        for (idx, t) in rows.iter().enumerate() {
            let is_playing = t.id == np_id && playing_now;
            let selected = self.selected.contains(&t.id);
            let row_top = ui.available_rect_before_wrap().min;
            let predicted = Rect::from_min_size(row_top, Vec2::new(row_w, 32.0));
            let hovered = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| predicted.contains(p));
            let row_fill = if selected {
                selected_bg
            } else if is_playing {
                playing_bg
            } else if hovered {
                hover_bg
            } else if idx % 2 == 1 {
                stripe
            } else {
                Color32::TRANSPARENT
            };
            let response = egui::Frame::NONE
                .fill(row_fill)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_min_width(row_w - 16.0);
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(22.0, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let mut checked = selected;
                                if ui.checkbox(&mut checked, "").changed() {
                                    if checked {
                                        self.selected.insert(t.id.clone());
                                    } else {
                                        self.selected.remove(&t.id);
                                    }
                                }
                            },
                        );
                        ui.allocate_ui_with_layout(
                            Vec2::new(240.0, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let title_color = if is_playing || selected {
                                    colors.accent
                                } else {
                                    ui.visuals().text_color()
                                };
                                let title = RichText::new(&t.title).size(13.5).color(title_color);
                                let title = if is_playing { title.strong() } else { title };
                                if ui
                                    .add(
                                        egui::Button::new(title)
                                            .frame_when_inactive(false)
                                            .corner_radius(CornerRadius::same(6)),
                                    )
                                    .clicked()
                                {
                                    let ids = rows.iter().map(|x| x.id.clone()).collect();
                                    self.set_queue(ids, idx);
                                }
                            },
                        );
                        let body_color = ui.visuals().text_color();
                        let muted_color = colors.subtitle;
                        let cell = |ui: &mut egui::Ui,
                                    width: f32,
                                    text: &str,
                                    color: Color32,
                                    size: f32| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(width, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(text).size(size).color(color),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        };
                        cell(ui, 150.0, &t.artist, body_color, 13.0);
                        cell(ui, 170.0, &t.album, body_color, 13.0);
                        let year = t.year.to_string();
                        cell(ui, 55.0, &year, muted_color, 12.5);
                        cell(ui, 100.0, &t.genre, muted_color, 12.5);
                        let duration = format_duration(t.duration_ms);
                        cell(ui, 60.0, &duration, muted_color, 12.5);
                        ui.allocate_ui_with_layout(
                            Vec2::new(95.0, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                self.star_rating(ui, &t.id, t.rating);
                            },
                        );
                    });
                });
            if selected || is_playing {
                let rect = response.response.rect;
                let bar = Rect::from_min_size(
                    Pos2::new(rect.left() + 2.0, rect.center().y - 9.0),
                    Vec2::new(3.0, 18.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), colors.accent);
            }
        }
    }

    fn star_rating(&mut self, ui: &mut egui::Ui, id: &str, current: u8) {
        let colors = ui_colors(ui.visuals());
        let mut rating = current;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for star in 1..=5u8 {
                let filled = rating >= star;
                let label = if filled { "★" } else { "☆" };
                let color = if filled {
                    colors.star
                } else {
                    colors.star.gamma_multiply(0.35)
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).color(color).size(14.0))
                            .frame(false)
                            .corner_radius(CornerRadius::same(4)),
                    )
                    .clicked()
                {
                    rating = if rating == star { 0 } else { star };
                }
            }
        });
        if rating != current {
            let label = self
                .library
                .lock()
                .unwrap()
                .track_by_id(id)
                .map(|t| t.display_title().to_string())
                .unwrap_or_else(|| "track".to_string());
            self.push_undo(format!("Rate {label}"));
            if let Some(track) = self.library.lock().unwrap().track_by_id_mut(id) {
                track.rating = rating;
            }
            self.persist_library();
        }
    }

    fn transport(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add(pill_button(RichText::new("⏮").size(15.0)).min_size(Vec2::new(36.0, 34.0)))
                .on_hover_text("Previous (Z)")
                .clicked()
            {
                self.prev_track();
            }
            let icon = if self.audio.status() == PlaybackStatus::Playing {
                "⏸"
            } else {
                "▶"
            };
            if accent_button(
                ui,
                egui::Button::new(RichText::new(icon).size(18.0).color(Color32::WHITE))
                    .min_size(Vec2::new(46.0, 40.0))
                    .corner_radius(CornerRadius::same(20)),
            )
            .on_hover_text("Play / Pause (Space)")
            .clicked()
            {
                self.play_pause();
            }
            if ui
                .add(pill_button(RichText::new("⏹").size(15.0)).min_size(Vec2::new(36.0, 34.0)))
                .on_hover_text("Stop (V)")
                .clicked()
            {
                self.audio.stop();
            }
            if ui
                .add(pill_button(RichText::new("⏭").size(15.0)).min_size(Vec2::new(36.0, 34.0)))
                .on_hover_text("Next (B)")
                .clicked()
            {
                self.next_track();
            }
            ui.add_space(2.0);
            ui.separator();
            if toggle_button(ui, RichText::new("🔀").size(13.0), self.shuffle, true)
                .on_hover_text("Shuffle")
                .clicked()
            {
                self.shuffle = !self.shuffle;
                self.settings.shuffle = self.shuffle;
                self.persist_settings();
            }
            let repeat_label = match self.repeat {
                RepeatMode::Off => "🔁",
                RepeatMode::All => "🔁 All",
                RepeatMode::One => "🔂 One",
            };
            if toggle_button(
                ui,
                RichText::new(repeat_label).size(13.0),
                self.repeat != RepeatMode::Off,
                true,
            )
            .on_hover_text("Repeat")
            .clicked()
            {
                self.repeat = match self.repeat {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };
                self.settings.repeat = self.repeat.as_str().to_string();
                self.persist_settings();
            }
            ui.separator();
            if toggle_button(ui, RichText::new("🎚 EQ").size(13.0), self.show_eq, true)
                .on_hover_text("10-band equalizer (Alt+E)")
                .clicked()
            {
                self.show_eq = !self.show_eq;
            }
            if toggle_button(
                ui,
                RichText::new("📊 VIS").size(13.0),
                self.show_visualizer,
                true,
            )
            .on_hover_text("Visualizer (Alt+D)")
            .clicked()
            {
                self.show_visualizer = !self.show_visualizer;
            }
        });
    }

    fn progress_slider(&mut self, ui: &mut egui::Ui, position_ms: u64, duration_ms: u64) {
        let mut secs = (position_ms / 1000) as f32;
        let total = (duration_ms / 1000) as f32;
        let colors = ui_colors(ui.visuals());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format_duration(position_ms))
                    .size(11.5)
                    .color(colors.subtitle),
            );
            if total > 0.0 {
                let width = (ui.available_width() - 56.0).max(80.0);
                ui.spacing_mut().slider_width = width;
                let slider = egui::Slider::new(&mut secs, 0.0..=total)
                    .show_value(false)
                    .trailing_fill(true);
                if ui.add(slider).changed() {
                    let _ = self.audio.seek(Duration::from_secs_f32(secs));
                }
            } else {
                ui.add(egui::ProgressBar::new(0.0).fill(colors.accent));
            }
            ui.label(
                RichText::new(format_duration(duration_ms))
                    .size(11.5)
                    .color(colors.subtitle),
            );
        });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        let dark = ui.visuals().dark_mode;
        let bg = if dark {
            Color32::from_rgb(0x14, 0x1A, 0x22)
        } else {
            Color32::from_rgb(0xFC, 0xFD, 0xFF)
        };
        let border = if dark {
            Color32::from_rgb(0x28, 0x33, 0x44)
        } else {
            Color32::from_rgb(0xE0, 0xE7, 0xF2)
        };
        egui::Panel::bottom("playerbar")
            .default_size(98.0)
            .min_size(86.0)
            .frame(
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                let np = self.now_playing.lock().unwrap().clone();
                let pos = self.audio.position().as_millis() as u64;
                let dur = self
                    .audio
                    .duration()
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(np.duration_ms);
                let mut volume = self.settings.volume;
                ui.horizontal(|ui| {
                    let right_w = 184.0;
                    let left_w = (ui.available_width() - right_w).max(140.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, 24.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let title = if np.title.is_empty() {
                                "SoundGiraffe"
                            } else {
                                &np.title
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title)
                                        .size(15.0)
                                        .strong()
                                        .color(colors.accent),
                                )
                                .truncate(),
                            );
                            if !np.artist.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("— {}", np.artist))
                                            .size(13.0)
                                            .color(colors.subtitle),
                                    )
                                    .truncate(),
                                );
                            }
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().slider_width = 120.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut volume, 0.0..=1.0)
                                    .show_value(false)
                                    .trailing_fill(true),
                            )
                            .changed()
                        {
                            self.settings.volume = volume;
                            self.audio.set_volume(volume);
                            self.persist_settings();
                        }
                        ui.label(RichText::new("🔊").size(13.0));
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    self.transport(ui);
                    ui.separator();
                    self.progress_slider(ui, pos, dur);
                });
            });
    }

    fn equalizer_panel(&mut self, ui: &mut egui::Ui) {
        card(ui, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("🎚 10-Band Equalizer").size(15.0).strong());
                if toggle_button(
                    ui,
                    RichText::new("ON").size(12.0),
                    self.settings.eq_enabled,
                    true,
                )
                .clicked()
                {
                    self.settings.eq_enabled = !self.settings.eq_enabled;
                    self.apply_mixer();
                }
                if toggle_button(
                    ui,
                    RichText::new("AUTO").size(12.0),
                    self.settings.eq_enabled,
                    true,
                )
                .on_hover_text("Auto-enable EQ while music plays")
                .clicked()
                {
                    self.settings.eq_enabled = !self.settings.eq_enabled;
                    self.apply_mixer();
                }
                egui::ComboBox::from_id_salt("eq-preset")
                    .selected_text("Presets")
                    .show_ui(ui, |ui| {
                        for name in MixerConfig::PRESET_NAMES {
                            if ui.selectable_label(false, *name).clicked()
                                && let Some(bands) = MixerConfig::preset(name)
                            {
                                self.settings.eq_bands = bands;
                                self.settings.eq_enabled = true;
                                self.apply_mixer();
                            }
                        }
                    });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut pre = self.settings.preamp_db;
                if ui
                    .add(egui::Slider::new(&mut pre, -12.0..=12.0).text("Preamp"))
                    .changed()
                {
                    self.settings.preamp_db = pre;
                    self.apply_mixer();
                }
                let mut bal = self.settings.balance;
                if ui
                    .add(egui::Slider::new(&mut bal, -1.0..=1.0).text("Balance"))
                    .changed()
                {
                    self.settings.balance = bal;
                    self.apply_mixer();
                }
                let mut cf = self.settings.crossfade_secs;
                if ui
                    .add(egui::Slider::new(&mut cf, 0..=12).text("Crossfade s"))
                    .changed()
                {
                    self.settings.crossfade_secs = cf;
                    self.apply_mixer();
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let bands = &mut self.settings.eq_bands;
                for (i, gain) in bands.iter_mut().enumerate() {
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Slider::new(gain, -12.0..=12.0)
                                .vertical()
                                .show_value(false),
                        );
                        ui.label(
                            RichText::new(if crate::settings::EQ_BANDS_HZ[i] >= 1000 {
                                format!("{}k", crate::settings::EQ_BANDS_HZ[i] / 1000)
                            } else {
                                format!("{}", crate::settings::EQ_BANDS_HZ[i])
                            })
                            .size(10.5)
                            .color(ui_colors(ui.visuals()).subtitle),
                        );
                    });
                }
            });
        });
    }

    fn apply_mixer(&mut self) {
        self.audio
            .set_mixer(MixerConfig::from_settings(&self.settings));
        self.analyzers = self.audio.analyser().clone();
        self.persist_settings();
    }

    fn fx_meter_bars(&self, ui: &mut egui::Ui, meters: &FxMeters) {
        let (peak_l, peak_r, rms_l, rms_r) = meters.snapshot();
        let colors = ui_colors(ui.visuals());
        ui.label(
            egui::RichText::new("Output Levels (L / R)")
                .small()
                .strong(),
        );
        for (channel, peak, rms) in [("L", peak_l, rms_l), ("R", peak_r, rms_r)] {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(channel).strong());
                ui.vertical(|ui| {
                    ui.add_sized(
                        [260.0, 14.0],
                        egui::ProgressBar::new(peak.clamp(0.0, 1.0))
                            .fill(colors.accent)
                            .text(format!(
                                "peak {:6.1} dBFS",
                                crate::waveform::peak_dbfs(peak)
                            )),
                    );
                    ui.add_sized(
                        [260.0, 12.0],
                        egui::ProgressBar::new(rms.clamp(0.0, 1.0))
                            .text(format!("rms  {:6.1} dBFS", crate::waveform::peak_dbfs(rms))),
                    );
                });
            });
        }
    }

    fn mixer_fx_view(&mut self, ui: &mut egui::Ui) {
        let meters = self.audio.fx_meters();
        card(ui, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("🎛 FX Chain").size(15.0).strong());
                egui::ComboBox::from_id_salt("fx-preset")
                    .selected_text("Apply preset…")
                    .show_ui(ui, |ui| {
                        for name in FxConfig::PRESET_NAMES {
                            if ui
                                .selectable_label(
                                    self.fx_config == FxConfig::from_preset(name),
                                    *name,
                                )
                                .clicked()
                            {
                                self.set_fx_config(FxConfig::from_preset(name));
                                self.status = format!("FX preset: {name}");
                            }
                        }
                    });
                if ui
                    .add(pill_button(RichText::new("Reset Dry").size(13.0)))
                    .clicked()
                {
                    self.set_fx_config(FxConfig::default());
                    self.status = "FX reset to dry".to_string();
                }
            });
            ui.add_space(8.0);
            self.fx_meter_bars(ui, &meters);
        });
        ui.add_space(12.0);
        let mut cfg = self.fx_config;
        card(ui, false, |ui| {
            ui.label(RichText::new("🎚 Master Channel").size(15.0).strong());
            ui.add_space(2.0);
            ui.checkbox(&mut cfg.limiter_enabled, "Brickwall limiter (-0.3 dBFS)");
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut cfg.channel_gain_db, -24.0..=12.0).text("Gain dB"));
                ui.add(egui::Slider::new(&mut cfg.pan, -1.0..=1.0).text("Pan L / R"));
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.checkbox(
                &mut cfg.compressor.enabled,
                RichText::new("🗜 Compressor").size(14.0).strong(),
            );
            ui.add(
                egui::Slider::new(&mut cfg.compressor.threshold_db, -60.0..=0.0)
                    .text("Threshold dB"),
            );
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Slider::new(&mut cfg.compressor.ratio, 1.0..=20.0).text("Ratio"));
                ui.add(
                    egui::Slider::new(&mut cfg.compressor.attack_ms, 0.1..=100.0).text("Attack ms"),
                );
                ui.add(
                    egui::Slider::new(&mut cfg.compressor.release_ms, 10.0..=1000.0)
                        .text("Release ms"),
                );
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.checkbox(
                &mut cfg.delay.enabled,
                RichText::new("🎚 Stereo Ping-Pong Delay")
                    .size(14.0)
                    .strong(),
            );
            ui.add(egui::Slider::new(&mut cfg.delay.time_ms, 1.0..=2000.0).text("Time ms"));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Slider::new(&mut cfg.delay.feedback, 0.0..=0.95).text("Feedback"));
                ui.add(egui::Slider::new(&mut cfg.delay.mix, 0.0..=1.0).text("Mix"));
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.checkbox(
                &mut cfg.reverb.enabled,
                RichText::new("🌌 Schroeder Reverb").size(14.0).strong(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Slider::new(&mut cfg.reverb.room_size, 0.0..=1.0).text("Room"));
                ui.add(egui::Slider::new(&mut cfg.reverb.damping, 0.0..=1.0).text("Damping"));
                ui.add(egui::Slider::new(&mut cfg.reverb.mix, 0.0..=1.0).text("Mix"));
            });
        });
        if cfg != self.fx_config {
            self.set_fx_config(cfg);
        }
    }

    fn next_lane_id(&self) -> String {
        let mut n = self.multitrack.tracks.len() + 1;
        while self
            .multitrack
            .tracks
            .iter()
            .any(|t| t.id == format!("lane-{n}"))
        {
            n += 1;
        }
        format!("lane-{n}")
    }

    fn multitrack_view(&mut self, ui: &mut egui::Ui) {
        card(ui, false, |ui| {
            ui.label(RichText::new("🎼 Session").size(15.0).strong());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Session:");
                ui.text_edit_singleline(&mut self.multitrack.name);
                if ui
                    .add(pill_button(RichText::new("💾 Save").size(13.0)))
                    .clicked()
                {
                    match self.multitrack.save() {
                        Ok(()) => {
                            let path = self
                                .multitrack
                                .path()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            self.status = format!("🎼 Saved session {path}");
                        }
                        Err(e) => {
                            self.status = format!("Session save failed: {e}");
                            self.log.push(format!("[Multitrack] {e}"));
                        }
                    }
                }
                if ui
                    .add(pill_button(RichText::new("📂 Load…").size(13.0)))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("SoundGiraffe Session", &["sgsession"])
                        .pick_file()
                {
                    match MultitrackSession::load_path(&path) {
                        Ok(session) => {
                            self.multitrack = session;
                            self.mt_selected_lane = 0;
                            self.mt_mixdown_report = None;
                            self.status = format!("🎼 Loaded session '{}'", self.multitrack.name);
                        }
                        Err(e) => {
                            self.status = format!("Session load failed: {e}");
                            self.log.push(format!("[Multitrack] {e}"));
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Tempo (BPM):");
                ui.add(
                    egui::DragValue::new(&mut self.multitrack.tempo_bpm)
                        .range(20.0..=300.0)
                        .speed(0.5),
                );
                ui.label("Loop start (ms):");
                ui.add(egui::DragValue::new(&mut self.multitrack.loop_start_ms).range(0..=600_000));
                ui.label("Loop end (ms):");
                ui.add(egui::DragValue::new(&mut self.multitrack.loop_end_ms).range(0..=600_000));
                ui.label("Sample rate:");
                ui.add(
                    egui::DragValue::new(&mut self.multitrack.sample_rate).range(8_000..=192_000),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Clip offset (ms):");
                ui.add(egui::DragValue::new(&mut self.mt_clip_offset_ms).range(0..=600_000));
                if ui
                    .add(pill_button(RichText::new("+ Track Lane").size(13.0)))
                    .clicked()
                {
                    let id = self.next_lane_id();
                    let name = format!("Track {}", self.multitrack.tracks.len() + 1);
                    self.multitrack.tracks.push(TrackLane::new(id, name));
                    self.mt_selected_lane = self.multitrack.tracks.len() - 1;
                }
                if ui
                    .add(pill_button(
                        RichText::new("+ Add Current Track as Clip").size(13.0),
                    ))
                    .clicked()
                {
                    if let Some(track) = self.current_waveform_track() {
                        if self.multitrack.tracks.is_empty() {
                            let id = self.next_lane_id();
                            self.multitrack.tracks.push(TrackLane::new(id, "Track 1"));
                        }
                        let lane_idx = self.mt_selected_lane.min(self.multitrack.tracks.len() - 1);
                        self.multitrack.tracks[lane_idx].clips.push(TrackClip {
                            path: track.path.clone(),
                            offset_ms: self.mt_clip_offset_ms,
                            start_ms: 0,
                            end_ms: None,
                            gain_db: 0.0,
                        });
                        self.mt_selected_lane = lane_idx;
                        self.status = format!(
                            "🎼 Added '{}' to {} @ {} ms",
                            track.display_title(),
                            self.multitrack.tracks[lane_idx].name,
                            self.mt_clip_offset_ms
                        );
                    } else {
                        self.status = "No track in library to add".to_string();
                    }
                }
                if ui
                    .add(pill_button(RichText::new("↶ Remove Lane").size(13.0)))
                    .clicked()
                    && !self.multitrack.tracks.is_empty()
                {
                    let idx = self.mt_selected_lane.min(self.multitrack.tracks.len() - 1);
                    self.multitrack.tracks.remove(idx);
                    self.mt_selected_lane = self.mt_selected_lane.saturating_sub(1);
                }
            });
            let active = self.multitrack.active_tracks().len();
            ui.label(
                egui::RichText::new(format!(
                    "{} lane(s), {} active • arrangement {} ms",
                    self.multitrack.tracks.len(),
                    active,
                    self.multitrack.duration_ms()
                ))
                .small(),
            );
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("🎚 Track Lanes").size(15.0).strong());
            if self.multitrack.tracks.is_empty() {
                ui.label("No lanes yet — add a lane or add the current track as a clip.");
            } else {
                let count = self.multitrack.tracks.len();
                for idx in 0..count {
                    ui.separator();
                    ui.horizontal(|ui| {
                        let lane = &mut self.multitrack.tracks[idx];
                        if ui
                            .selectable_label(self.mt_selected_lane == idx, &lane.name)
                            .clicked()
                        {
                            self.mt_selected_lane = idx;
                        }
                        ui.checkbox(&mut lane.muted, "Mute");
                        ui.checkbox(&mut lane.solo, "Solo");
                        ui.label("Gain:");
                        ui.add(
                            egui::DragValue::new(&mut lane.gain_db)
                                .range(-60.0..=24.0)
                                .speed(0.1)
                                .suffix(" dB"),
                        );
                        ui.label("Pan:");
                        ui.add(
                            egui::DragValue::new(&mut lane.pan)
                                .range(-1.0..=1.0)
                                .speed(0.01),
                        );
                    });
                    let clips: Vec<(usize, String, u64)> = self.multitrack.tracks[idx]
                        .clips
                        .iter()
                        .enumerate()
                        .map(|(c, clip)| {
                            let name = Path::new(&clip.path)
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| clip.path.clone());
                            (c, name, clip.offset_ms)
                        })
                        .collect();
                    for (clip_idx, name, offset_ms) in clips {
                        ui.horizontal(|ui| {
                            ui.label(format!("🎵 {name} @ {offset_ms} ms"));
                            if ui.button("✕").on_hover_text("Remove clip").clicked() {
                                self.multitrack.tracks[idx].clips.remove(clip_idx);
                            }
                        });
                    }
                }
            }
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("🎼 Render Mixdown").size(15.0).strong());
            ui.horizontal_wrapped(|ui| {
                ui.label("Format:");
                for fmt in RecordFormat::ALL {
                    ui.radio_value(&mut self.mt_mixdown_format, fmt, fmt.extension());
                }
                let accent = ui_colors(ui.visuals()).accent;
                if ui
                    .add_enabled(
                        !self.mixdown_active && !self.multitrack.tracks.is_empty(),
                        egui::Button::new(
                            RichText::new("🎼 Render Mixdown")
                                .size(13.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(accent)
                        .corner_radius(CornerRadius::same(14)),
                    )
                    .on_hover_text("Render to <config>/mixdowns/ and add to the library")
                    .clicked()
                {
                    self.start_mixdown();
                }
            });
            ui.label(
                egui::RichText::new(
                    "Saved to <config>/mixdowns/ with track mute/solo/gain/pan, master FX and soft limiting (max 10 min / 64 MiB).",
                )
                .small(),
            );
            if self.mixdown_active {
                ui.label(egui::RichText::new("Mixdown rendering in background…").strong());
            }
            if let Some(report) = &self.mt_mixdown_report {
                ui.separator();
                ui.label(
                    egui::RichText::new(format!("Last mixdown: {}", report.path.display()))
                        .strong(),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} frames • {} ch • {} Hz • {} ms • {} clips • peak {:.3} • {} bytes",
                        report.frames,
                        report.channels,
                        report.sample_rate,
                        report.duration_ms,
                        report.clips_rendered,
                        report.peak,
                        report.bytes
                    ))
                    .small(),
                );
            }
        });
    }

    fn current_waveform_track(&self) -> Option<Track> {
        let np = self.now_playing.lock().unwrap().clone();
        let lib = self.library.lock().unwrap();
        if !np.track_id.is_empty()
            && let Some(track) = lib.track_by_id(&np.track_id)
        {
            return Some(track.clone());
        }
        self.queue
            .get(self.queue_pos)
            .and_then(|id| lib.track_by_id(id))
            .or_else(|| lib.tracks.first())
            .cloned()
    }

    fn waveform_peaks(&mut self, track: &Track) -> Result<WaveformPeaks, String> {
        let key = format!("{}|{}", track.id, track.path);
        if let Some(cached) = self.waveform_cache.get(&key) {
            return cached.clone();
        }
        let result = analyze_file(Path::new(&track.path), WAVEFORM_BUCKETS);
        if self.waveform_cache.len() >= WAVEFORM_CACHE_LIMIT
            && let Some(oldest) = self.waveform_cache.keys().next().cloned()
        {
            self.waveform_cache.remove(&oldest);
        }
        self.waveform_cache.insert(key, result.clone());
        result
    }

    fn waveform_view(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        let Some(track) = self.current_waveform_track() else {
            ui.label(
                RichText::new("Play a track to view its waveform.")
                    .size(13.0)
                    .color(colors.subtitle),
            );
            return;
        };
        let peaks = match self.waveform_peaks(&track) {
            Ok(peaks) => peaks,
            Err(e) => {
                self.status = format!("Waveform: {e}");
                self.log.push(format!("[Waveform] {e}"));
                ui.label(format!("Waveform unavailable: {e}"));
                return;
            }
        };
        let duration_ms = peaks.duration_ms.max(1);
        let pos_ms = self.audio.position().as_millis() as u64;
        card(ui, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("〰  {}", track.display_title()))
                        .size(15.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(timecode(pos_ms, peaks.sample_rate))
                        .size(11.5)
                        .color(colors.subtitle),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for zoom in [1.0, 2.0, 4.0, 8.0] {
                        if toggle_button(
                            ui,
                            RichText::new(format!("{zoom:.0}x")).size(12.0),
                            self.waveform_zoom == zoom,
                            true,
                        )
                        .clicked()
                        {
                            self.waveform_zoom = zoom;
                        }
                    }
                });
            });
            ui.add_space(8.0);
            let canvas_w = ui.available_width().max(120.0) * self.waveform_zoom;
            egui::ScrollArea::horizontal()
                .id_salt("waveform-scroll")
                .show(ui, |ui| {
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(canvas_w, WAVEFORM_HEIGHT),
                        Sense::click_and_drag(),
                    );
                    let painter = ui.painter_at(rect);
                    painter.rect(
                        rect,
                        CornerRadius::same(10),
                        colors.lcd_bg,
                        Stroke::new(1.0, colors.accent.gamma_multiply(0.35)),
                        StrokeKind::Inside,
                    );
                    let wave = Rect::from_min_max(
                        Pos2::new(rect.left(), rect.top() + RULER_HEIGHT),
                        rect.max,
                    );
                    let mut x = 0.0;
                    while x <= rect.width() {
                        let ms = pixel_to_ms(x, rect.width(), 1.0, 0, duration_ms);
                        let px = rect.left() + x;
                        painter.line_segment(
                            [Pos2::new(px, rect.top()), Pos2::new(px, wave.top())],
                            Stroke::new(1.0, colors.subtitle.gamma_multiply(0.6)),
                        );
                        painter.text(
                            Pos2::new(px + 3.0, rect.top() + 2.0),
                            Align2::LEFT_TOP,
                            timecode(ms, peaks.sample_rate),
                            FontId::proportional(9.5),
                            colors.subtitle,
                        );
                        x += 140.0;
                    }
                    if self.loop_region.end_ms > self.loop_region.start_ms {
                        let x1 = rect.left()
                            + ms_to_pixel(
                                self.loop_region.start_ms,
                                rect.width(),
                                1.0,
                                0,
                                duration_ms,
                            );
                        let x2 = rect.left()
                            + ms_to_pixel(
                                self.loop_region.end_ms,
                                rect.width(),
                                1.0,
                                0,
                                duration_ms,
                            );
                        painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(x1, wave.top()),
                                Pos2::new(x2, wave.bottom()),
                            ),
                            4.0,
                            colors.accent_soft,
                        );
                        for edge in [x1, x2] {
                            painter.line_segment(
                                [Pos2::new(edge, wave.top()), Pos2::new(edge, wave.bottom())],
                                Stroke::new(1.5, colors.accent),
                            );
                        }
                    }
                    let mid = wave.center().y;
                    let half = wave.height() * 0.5 - 4.0;
                    let bucket_count = peaks.buckets.len().max(1);
                    let mut prev_ms = 0u64;
                    for px in 0..rect.width().ceil() as usize {
                        let x = px as f32 + 0.5;
                        let ms = pixel_to_ms(x, rect.width(), 1.0, 0, duration_ms);
                        let b0 = (prev_ms as usize * bucket_count / duration_ms as usize)
                            .min(bucket_count - 1);
                        let b1 = (ms as usize * bucket_count / duration_ms as usize)
                            .min(bucket_count - 1);
                        let (mut min, mut max) = (0.0f32, 0.0f32);
                        for b in b0..=b1.min(b0 + 64) {
                            let (lo, hi) = peaks.buckets[b];
                            min = min.min(lo);
                            max = max.max(hi);
                        }
                        prev_ms = ms;
                        let top = mid - max.clamp(-1.0, 1.0) * half;
                        let bottom = (mid - min.clamp(-1.0, 1.0) * half).max(top + 1.0);
                        painter.line_segment(
                            [
                                Pos2::new(rect.left() + x, top),
                                Pos2::new(rect.left() + x, bottom),
                            ],
                            Stroke::new(1.0, colors.accent),
                        );
                    }
                    painter.line_segment(
                        [Pos2::new(wave.left(), mid), Pos2::new(wave.right(), mid)],
                        Stroke::new(1.0, colors.subtitle.gamma_multiply(0.6)),
                    );
                    let play_x =
                        rect.left() + ms_to_pixel(pos_ms, rect.width(), 1.0, 0, duration_ms);
                    painter.line_segment(
                        [
                            Pos2::new(play_x, wave.top()),
                            Pos2::new(play_x, wave.bottom()),
                        ],
                        Stroke::new(2.0, colors.star),
                    );
                    if (response.clicked() || response.dragged())
                        && let Some(pointer) = response.interact_pointer_pos()
                    {
                        let x = (pointer.x - rect.left()).clamp(0.0, rect.width());
                        let ms = pixel_to_ms(x, rect.width(), 1.0, 0, duration_ms);
                        if let Err(e) = self.audio.seek(Duration::from_millis(ms)) {
                            self.status = format!("Seek failed: {e}");
                        } else {
                            self.now_playing.lock().unwrap().position_ms = ms;
                        }
                    }
                });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let pos_ms = self.audio.position().as_millis() as u64;
                if ui
                    .add(pill_button(RichText::new("Set A").size(13.0)))
                    .clicked()
                {
                    self.loop_region.start_ms = pos_ms.min(duration_ms);
                }
                if ui
                    .add(pill_button(RichText::new("Set B").size(13.0)))
                    .clicked()
                {
                    self.loop_region.end_ms = pos_ms.min(duration_ms);
                }
                ui.checkbox(&mut self.loop_region.enabled, "Loop A–B");
                if ui
                    .add(pill_button(RichText::new("Clear A–B").size(13.0)))
                    .clicked()
                {
                    self.loop_region = LoopRegion::default();
                }
                let total_secs = duration_ms as f32 / 1000.0;
                let mut a_secs = self.loop_region.start_ms as f32 / 1000.0;
                let mut b_secs = self.loop_region.end_ms as f32 / 1000.0;
                if ui
                    .add(egui::Slider::new(&mut a_secs, 0.0..=total_secs).text("A s"))
                    .changed()
                {
                    self.loop_region.start_ms = (a_secs * 1000.0) as u64;
                }
                if ui
                    .add(egui::Slider::new(&mut b_secs, 0.0..=total_secs).text("B s"))
                    .changed()
                {
                    self.loop_region.end_ms = (b_secs * 1000.0) as u64;
                }
            });
            ui.label(
                RichText::new(format!(
                    "A–B: {} → {} ({}) • click waveform to seek",
                    timecode(self.loop_region.start_ms, peaks.sample_rate),
                    timecode(self.loop_region.end_ms, peaks.sample_rate),
                    if self.loop_region.enabled {
                        "loop on"
                    } else {
                        "loop off"
                    }
                ))
                .size(11.5)
                .color(colors.subtitle),
            );
        });
    }

    fn radio_view(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        card(ui, false, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.radio_query)
                        .hint_text("Station name…")
                        .desired_width(190.0)
                        .margin(Margin::symmetric(10, 6)),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.radio_tag)
                        .hint_text("Genre / tag…")
                        .desired_width(150.0)
                        .margin(Margin::symmetric(10, 6)),
                );
                if ui
                    .add(pill_button(RichText::new("🔍 Radio Browser").size(13.0)))
                    .clicked()
                {
                    let (name, tag) = (self.radio_query.clone(), self.radio_tag.clone());
                    let tx = self.web_tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.try_send(WebResult::RadioSearch(
                            crate::radio::search_directory(&name, &tag, "", 40),
                        ));
                    });
                    self.status = "Searching Radio Browser…".to_string();
                }
                ui.checkbox(&mut self.radio_only_favorites, "Favorites");
                if ui
                    .add(pill_button(RichText::new("+ Add Station").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::AddStation {
                        name: String::new(),
                        url: String::new(),
                        genre: String::new(),
                    });
                }
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("📻 Stations").size(15.0).strong());
                ui.label(
                    RichText::new(if self.radio_only_favorites {
                        "favorites"
                    } else {
                        "directory & saved"
                    })
                    .size(11.5)
                    .color(colors.subtitle),
                );
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            let mut to_play: Option<Station> = None;
            let mut to_fav: Option<String> = None;
            let mut to_remove: Option<String> = None;
            let mut to_save: Option<Station> = None;
            egui::ScrollArea::vertical()
                .id_salt("radio-list")
                .show(ui, |ui| {
                    let stations: Vec<Station> = if self.radio_only_favorites {
                        let r = self.radio.lock().unwrap();
                        r.favorites
                            .iter()
                            .filter_map(|id| r.station(id).cloned())
                            .collect()
                    } else if !self.radio_results.is_empty() {
                        self.radio_results.clone()
                    } else {
                        self.radio.lock().unwrap().stations.clone()
                    };
                    let favs = self.radio.lock().unwrap().favorites.clone();
                    for s in stations {
                        let fav = favs.contains(&s.id);
                        let active = self.current_station.as_ref().is_some_and(|c| c.id == s.id)
                            && self.audio.status() == PlaybackStatus::Playing;
                        let row_fill = if active {
                            colors.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        };
                        egui::Frame::NONE
                            .fill(row_fill)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let star = if fav { "★" } else { "☆" };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(star).size(15.0).color(if fav {
                                                    colors.star
                                                } else {
                                                    colors.subtitle
                                                }),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("Favorite")
                                        .clicked()
                                    {
                                        to_fav = Some(s.id.clone());
                                    }
                                    let play_label = if active { "⏸" } else { "▶" };
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(play_label).size(13.0))
                                                .corner_radius(CornerRadius::same(14)),
                                        )
                                        .clicked()
                                    {
                                        to_play = Some(s.clone());
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&s.name).strong().size(13.5).color(
                                                if active {
                                                    colors.accent
                                                } else {
                                                    ui.visuals().text_color()
                                                },
                                            ),
                                        )
                                        .truncate(),
                                    );
                                    ui.label(
                                        RichText::new(format!("{} {}", s.genre, s.country))
                                            .size(11.5)
                                            .color(colors.subtitle),
                                    );
                                    if s.bitrate > 0 {
                                        ui.label(
                                            RichText::new(format!("{} kbps", s.bitrate))
                                                .size(11.5)
                                                .color(colors.subtitle),
                                        );
                                    }
                                    if ui
                                        .add(pill_button(RichText::new("Save").size(12.0)))
                                        .clicked()
                                    {
                                        to_save = Some(s.clone());
                                    }
                                    if ui
                                        .add(pill_button(RichText::new("✕").size(12.0)))
                                        .on_hover_text("Remove station")
                                        .clicked()
                                    {
                                        to_remove = Some(s.id.clone());
                                    }
                                });
                            });
                    }
                });
            if let Some(s) = to_play {
                self.play_station(s);
            }
            if let Some(id) = to_fav {
                self.radio.lock().unwrap().toggle_favorite(&id);
                self.persist_radio();
            }
            if let Some(s) = to_save {
                self.radio.lock().unwrap().add(s);
                self.persist_radio();
            }
            if let Some(id) = to_remove {
                self.radio.lock().unwrap().remove(&id);
                self.persist_radio();
            }
        });
    }

    fn podcasts_view(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        card(ui, false, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("🎙 Podcast subscriptions").size(15.0).strong());
                if ui
                    .add(pill_button(RichText::new("+ Add RSS Feed").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::AddPodcast { url: String::new() });
                }
                if ui
                    .add(pill_button(RichText::new("▶ Refresh Feeds").size(13.0)))
                    .clicked()
                {
                    let feeds = crate::podcasts::load_feeds(&crate::podcasts::feeds_file());
                    for url in feeds {
                        match crate::podcasts::fetch_feed(&url) {
                            Ok(feed) => self.log.push(format!(
                                "[Podcast] {}: {} episodes",
                                feed.title,
                                feed.episodes.len()
                            )),
                            Err(e) => self.log.push(format!("[Podcast] {url}: {e}")),
                        }
                    }
                    self.status = format!(
                        "Refreshed {} podcast feed(s)",
                        crate::podcasts::load_feeds(&crate::podcasts::feeds_file()).len()
                    );
                    self.view = View::Plugins;
                }
            });
        });
        ui.add_space(12.0);
        let feeds = crate::podcasts::load_feeds(&crate::podcasts::feeds_file());
        card(ui, false, |ui| {
            ui.label(RichText::new("Subscribed feeds").size(15.0).strong());
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            egui::ScrollArea::vertical()
                .id_salt("podcast-feeds")
                .show(ui, |ui| {
                    if feeds.is_empty() {
                        ui.label(
                            RichText::new(
                                "No podcast feeds yet. Add an RSS URL to browse and play episodes.",
                            )
                            .size(13.0)
                            .color(colors.subtitle),
                        );
                    }
                    for url in feeds {
                        egui::Frame::NONE
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(&url).size(13.0)).truncate(),
                                    );
                                    if ui
                                        .add(pill_button(RichText::new("Remove").size(12.0)))
                                        .clicked()
                                    {
                                        let remaining: Vec<String> = crate::podcasts::load_feeds(
                                            &crate::podcasts::feeds_file(),
                                        )
                                        .into_iter()
                                        .filter(|f| f != &url)
                                        .collect();
                                        let _ = crate::podcasts::save_feeds(
                                            &crate::podcasts::feeds_file(),
                                            &remaining,
                                        );
                                    }
                                    if ui
                                        .add(pill_button(RichText::new("Play episodes").size(12.0)))
                                        .clicked()
                                    {
                                        match crate::podcasts::fetch_feed(&url) {
                                            Ok(feed) => {
                                                let stations: Vec<Station> = feed
                                                    .episodes
                                                    .into_iter()
                                                    .map(|ep| {
                                                        let mut s = Station::new(
                                                            &ep.title, &ep.url, "Podcast", "",
                                                        );
                                                        s.genre = "Podcast".to_string();
                                                        s
                                                    })
                                                    .collect();
                                                self.radio
                                                    .lock()
                                                    .unwrap()
                                                    .stations
                                                    .extend(stations);
                                                self.persist_radio();
                                                self.view = View::Radio;
                                            }
                                            Err(e) => self.status = format!("Podcast error: {e}"),
                                        }
                                    }
                                });
                            });
                    }
                });
        });
    }

    fn plugins_view(&mut self, ui: &mut egui::Ui) {
        let colors = ui_colors(ui.visuals());
        let dark = ui.visuals().dark_mode;
        card(ui, false, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("🧩 Plugins").size(15.0).strong());
                if ui
                    .add(pill_button(RichText::new("▶ Run All Plugins").size(13.0)))
                    .clicked()
                {
                    self.log_plugins();
                }
                if ui
                    .add(pill_button(
                        RichText::new("📂 Load Native Plugin…").size(13.0),
                    ))
                    .clicked()
                {
                    let ext = std::env::consts::DLL_EXTENSION;
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Plugin", &[ext])
                        .pick_file()
                    {
                        match self.plugins.load_native(&path) {
                            Ok(name) => self.log.push(format!("[Plugin] loaded {name}")),
                            Err(e) => self.log.push(format!("[Plugin] {e}")),
                        }
                    }
                }
                if ui
                    .add(pill_button(
                        RichText::new("📂 Load Plugin Directory…").size(13.0),
                    ))
                    .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        for m in self.plugins.load_manifests(&dir) {
                            self.log.push(m);
                        }
                    }
                }
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(2.0);
            let infos: Vec<PluginInfo> = self.plugins.info();
            if infos.is_empty() {
                ui.label(
                    RichText::new("No plugins loaded yet.")
                        .size(13.0)
                        .color(colors.subtitle),
                );
            }
            for (idx, p) in infos.into_iter().enumerate() {
                let row_fill = if idx % 2 == 1 {
                    if dark {
                        Color32::from_rgb(0x1A, 0x22, 0x2F)
                    } else {
                        Color32::from_rgb(0xF3, 0xF7, 0xFC)
                    }
                } else {
                    Color32::TRANSPARENT
                };
                egui::Frame::NONE
                    .fill(row_fill)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let mut enabled = p.enabled;
                            if ui.checkbox(&mut enabled, "").changed() {
                                self.plugins.set_enabled(&p.name, enabled);
                            }
                            ui.label(RichText::new(&p.name).strong().size(13.5));
                            ui.label(
                                RichText::new(format!("{} • {}", p.kind, p.version))
                                    .size(11.5)
                                    .color(colors.subtitle),
                            );
                            if ui
                                .add(pill_button(RichText::new("Run").size(12.0)))
                                .clicked()
                            {
                                let tracks = self.library.lock().unwrap().tracks.clone();
                                match self.plugins.run_named(&p.name, &tracks) {
                                    Ok(lines) => self.log.extend(lines),
                                    Err(e) => self.log.push(format!("[Plugin] {e}")),
                                }
                            }
                        });
                    });
            }
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("Output").size(15.0).strong());
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("plugin-output")
                .max_height(260.0)
                .show(ui, |ui| {
                    for line in self.log.iter().rev().take(80) {
                        ui.label(
                            RichText::new(line)
                                .size(11.5)
                                .color(colors.subtitle)
                                .monospace(),
                        );
                    }
                });
        });
    }

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        if self.is_winamp() {
            let colors = classic_colors(&self.skin_pack.palette);
            let _ = classic_titlebar(ui, colors, "Settings", "settings");
            ui.add_space(2.0);
        }
        let colors = ui_colors(ui.visuals());
        card(ui, false, |ui| {
            ui.label(RichText::new("🎨 Appearance").size(15.0).strong());
            ui.add_space(2.0);
            let pref = preference_from_str(&self.settings.theme);
            let mut theme_val = match pref {
                ThemePreference::System => 0,
                ThemePreference::Dark => 1,
                ThemePreference::Light => 2,
            };
            ui.horizontal_wrapped(|ui| {
                ui.label("Theme:");
                if ui.radio_value(&mut theme_val, 0, "Follow OS").clicked()
                    || ui.radio_value(&mut theme_val, 1, "Dark").clicked()
                    || ui.radio_value(&mut theme_val, 2, "Light").clicked()
                {
                    self.settings.theme = ["system", "dark", "light"][theme_val].to_string();
                    self.persist_settings();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Skin:");
                for s in Skin::ALL {
                    if ui
                        .radio_value(&mut self.skin_name, s.as_str().to_string(), s.label())
                        .changed()
                    {
                        self.skin_pack = if s == Skin::Modern {
                            SkinPack::builtin(SkinPalette::winamp_classic())
                        } else {
                            SkinPack::builtin(classic_palette(s))
                        };
                        self.settings.skin = self.skin_name.clone();
                        self.persist_settings();
                    }
                }
                if ui
                    .add(pill_button(
                        RichText::new("Load .wsz / .sgskin…").size(13.0),
                    ))
                    .clicked()
                {
                    self.dialog = Some(Dialog::LoadSkin {
                        input: String::new(),
                    });
                }
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(
                RichText::new("📚 Library & Web Services")
                    .size(15.0)
                    .strong(),
            );
            ui.add_space(2.0);
            ui.checkbox(
                &mut self.settings.fetch_art_and_lyrics,
                "Fetch cover art & lyrics from web services",
            );
            ui.checkbox(&mut self.settings.show_lyrics, "Show lyrics panel");
            if ui
                .checkbox(
                    &mut self.gapless,
                    "Gapless playback (preload next queue track)",
                )
                .changed()
            {
                self.audio.set_gapless(self.gapless);
                if !self.gapless {
                    self.gapless_next = None;
                }
                self.status = if self.gapless {
                    "Gapless playback enabled".to_string()
                } else {
                    "Gapless playback disabled".to_string()
                };
            }
            if ui
                .checkbox(
                    &mut self.auto_rescan,
                    "Watch music folders (periodic rescan)",
                )
                .changed()
            {
                self.last_scan_check = std::time::Instant::now();
            }
            if ui
                .checkbox(&mut self.settings.normalize, "Loudness normalization")
                .changed()
            {
                self.apply_mixer();
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Organize pattern:");
                ui.text_edit_singleline(&mut self.settings.organize_pattern);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Music folders:");
                if ui
                    .add(pill_button(RichText::new("+ Add").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::AddFolder {
                        input: String::new(),
                    });
                }
            });
            for folder in self.settings.music_folders.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(RichText::new(&folder).size(13.0)).truncate());
                    if ui
                        .add(pill_button(RichText::new("Scan").size(12.0)))
                        .clicked()
                    {
                        self.scan(vec![folder.clone()]);
                    }
                });
            }
            ui.separator();
            ui.label(RichText::new("Library backup").size(13.0).strong());
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(pill_button(RichText::new("💾 Backup Library…").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::Backup {
                        path: crate::paths::config_dir()
                            .join("soundgiraffe-backup.json")
                            .to_string_lossy()
                            .into_owned(),
                        options: BackupOptions::default(),
                        result: None,
                    });
                }
                if ui
                    .add(pill_button(RichText::new("📂 Restore Backup…").size(13.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::Restore {
                        path: String::new(),
                        options: BackupOptions::default(),
                        result: None,
                    });
                }
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("🎉 Party / Auto-DJ").size(15.0).strong());
            ui.add_space(2.0);
            if ui
                .checkbox(
                    &mut self.party.enabled,
                    "Enable intelligent continuous playback",
                )
                .changed()
            {
                self.save_party_config();
                self.status = if self.party.enabled {
                    "🎉 Party mode enabled — intelligent auto-DJ on queue exhaustion".to_string()
                } else {
                    "Party mode disabled".to_string()
                };
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Minimum rating:");
                if ui
                    .add(egui::Slider::new(&mut self.party.min_rating, 0..=5))
                    .changed()
                {
                    self.save_party_config();
                }
                ui.label("Artist gap:");
                if ui
                    .add(egui::DragValue::new(&mut self.party.max_repeat_artist_gap).range(0..=20))
                    .changed()
                {
                    self.save_party_config();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Avoid repeats (ms):");
                if ui
                    .add(egui::DragValue::new(&mut self.party.avoid_recent_ms).range(0..=3_600_000))
                    .changed()
                {
                    self.save_party_config();
                }
                ui.label("History limit:");
                if ui
                    .add(egui::DragValue::new(&mut self.party.history_limit).range(1..=4096))
                    .changed()
                {
                    self.save_party_config();
                }
            });
            if ui
                .checkbox(&mut self.party.genre_variety, "Vary genres")
                .changed()
                || ui
                    .checkbox(
                        &mut self.party.prefer_less_played,
                        "Prefer less-played tracks",
                    )
                    .changed()
            {
                self.save_party_config();
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "History: {} play(s) • saved to party.json",
                        self.party_state.history_len()
                    ))
                    .size(11.5)
                    .color(colors.subtitle),
                );
                if ui
                    .add(pill_button(RichText::new("Clear history").size(12.0)))
                    .clicked()
                {
                    self.party_state.reset();
                    self.status = "Party history cleared".to_string();
                }
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("📱 Android Sync Server").size(15.0).strong());
            ui.add_space(2.0);
            let mut enabled = self.settings.sync_enabled;
            if ui.checkbox(&mut enabled, "Enable sync server").changed() {
                self.settings.sync_enabled = enabled;
                self.persist_settings();
                if enabled {
                    self.start_sync_server();
                } else {
                    self.stop_sync_server();
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Port:");
                if ui
                    .add(egui::DragValue::new(&mut self.settings.sync_port))
                    .changed()
                {
                    self.stop_sync_server();
                    self.persist_settings();
                    if self.settings.sync_enabled {
                        self.start_sync_server();
                    }
                }
                ui.label("Bind:");
                ui.text_edit_singleline(&mut self.settings.sync_bind);
                if ui
                    .add(pill_button(RichText::new("Apply bind").size(12.0)))
                    .clicked()
                {
                    self.stop_sync_server();
                    self.persist_settings();
                    if self.settings.sync_enabled {
                        self.start_sync_server();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Token:");
                ui.add(egui::TextEdit::singleline(&mut self.settings.sync_token).password(true));
                if ui
                    .add(pill_button(RichText::new("Generate").size(12.0)))
                    .clicked()
                {
                    self.settings.sync_token.clear();
                    ensure_sync_token(&mut self.settings);
                    self.persist_settings();
                }
            });
            let addr = self
                .sync_server
                .as_ref()
                .map(|s| s.addr().to_string())
                .unwrap_or_else(|| "stopped".into());
            ui.label(
                RichText::new(format!("Status: {addr}"))
                    .size(11.5)
                    .color(colors.subtitle),
            );
            ui.separator();
            ui.label(
                RichText::new("USB bundle (offline fallback)")
                    .size(11.5)
                    .color(colors.subtitle),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(pill_button(RichText::new("↔ USB Bundle").size(12.0)))
                    .clicked()
                {
                    self.dialog = Some(Dialog::UsbBundle {
                        input: String::new(),
                        mode: UsbBundleMode::Export,
                    });
                }
                ui.label(
                    RichText::new("Export or import a folder bundle on a USB / MTP drive")
                        .size(11.5)
                        .color(colors.subtitle),
                );
            });
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("🎧 Last.fm").size(15.0).strong());
            ui.add_space(2.0);
            if ui
                .checkbox(&mut self.lastfm.enabled, "Enable Last.fm scrobbling")
                .changed()
            {
                self.save_lastfm();
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("API key:");
                if ui.text_edit_singleline(&mut self.lastfm.api_key).changed() {
                    self.save_lastfm();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("API secret:");
                if ui
                    .add(egui::TextEdit::singleline(&mut self.lastfm.api_secret).password(true))
                    .changed()
                {
                    self.save_lastfm();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Session key:");
                if ui
                    .add(egui::TextEdit::singleline(&mut self.lastfm.session_key).password(true))
                    .changed()
                {
                    self.save_lastfm();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Username:");
                if ui.text_edit_singleline(&mut self.lastfm.username).changed() {
                    self.save_lastfm();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Offline scrobble queue: {} entr{}",
                        self.lastfm_queue.len(),
                        if self.lastfm_queue.len() == 1 {
                            "y"
                        } else {
                            "ies"
                        }
                    ))
                    .size(11.5)
                    .color(colors.subtitle),
                );
                if ui
                    .add_enabled(
                        !self.lastfm_queue.is_empty() && self.lastfm_ready(),
                        pill_button(RichText::new("Flush queue").size(12.0)),
                    )
                    .clicked()
                {
                    self.spawn_lastfm_queue_flush();
                    self.status = "Flushing offline Last.fm queue…".to_string();
                }
            });
            ui.label(
                RichText::new(
                    "Credentials are stored in lastfm.json (owner-only permissions on Unix).",
                )
                .size(11.5)
                .color(colors.subtitle),
            );
        });
        ui.add_space(12.0);
        card(ui, false, |ui| {
            ui.label(RichText::new("🎵 Supported formats").size(15.0).strong());
            ui.label(
                RichText::new(
                    crate::formats::FORMATS
                        .iter()
                        .map(|f| f.extension)
                        .collect::<Vec<_>>()
                        .join(", "),
                )
                .size(11.5)
                .color(colors.subtitle),
            );
            if ui
                .add(pill_button(
                    RichText::new("ℹ About SoundGiraffe").size(13.0),
                ))
                .clicked()
            {
                self.dialog = Some(Dialog::About);
            }
        });
    }

    fn winamp_main(&mut self, ui: &mut egui::Ui) {
        let colors = classic_colors(&self.skin_pack.palette);
        let main_bitmap = self
            .skin_pack
            .composited_main(CLASSIC_WIDTH as u32, 116)
            .or_else(|| self.skin_pack.bitmap("MAIN.BMP").cloned());

        ui.style_mut()
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(10.0));
        ui.style_mut()
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(10.0));
        ui.style_mut()
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(9.0));
        ui.style_mut().spacing.item_spacing = egui::vec2(3.0, 2.0);
        ui.style_mut().spacing.button_padding = egui::vec2(4.0, 2.0);

        let was_shaded = classic_shaded(ui, "main");
        classic_frame(ui, colors, |ui| {
            let (shade, close) = classic_titlebar(ui, colors, "Player", "main");
            let shaded_now = if shade {
                let next = !was_shaded;
                ui.data_mut(|d| d.insert_persisted(egui::Id::unique("classic-shade-main"), next));
                next
            } else {
                was_shaded
            };
            if close {
                self.skin_name = "modern".to_string();
                self.settings.skin = "modern".to_string();
                self.persist_settings();
            } else if !shaded_now {
                ui.add_space(2.0);
                if let Some(bmp) = main_bitmap {
                    let key = format!("{}:{}:{}", self.skin_name, bmp.width(), bmp.height());
                    if self.skin_texture_key != key || self.skin_texture.is_none() {
                        let tex = ui.ctx().load_texture(
                            "skin-main",
                            bmp,
                            egui::TextureOptions::default(),
                        );
                        self.skin_texture = Some(tex);
                        self.skin_texture_key = key;
                    }
                    if let Some(tex) = &self.skin_texture {
                        ui.add(
                            egui::Image::new(egui::load::SizedTexture::from_handle(tex))
                                .max_size(Vec2::new(CLASSIC_WIDTH, 116.0)),
                        );
                    }
                }
                self.classic_lcd_deck(ui, colors);
                ui.add_space(3.0);
                self.classic_transport(ui, colors);
                ui.add_space(3.0);
                self.classic_posbar_and_mixer(ui, colors);
            }
        });

        if self.show_visualizer {
            ui.add_space(2.0);
            self.classic_visualizer_window(ui, colors);
        }
        if self.show_eq {
            ui.add_space(2.0);
            self.classic_equalizer_window(ui, colors);
        }
        if self.show_playlist {
            ui.add_space(2.0);
            self.classic_playlist_window(ui, colors);
        }
    }

    fn classic_lcd_deck(&mut self, ui: &mut egui::Ui, colors: ClassicColors) {
        let np = self.now_playing.lock().unwrap().clone();
        let track = self
            .library
            .lock()
            .unwrap()
            .track_by_id(&np.track_id)
            .cloned();
        let pos = self.audio.position().as_secs();
        let total = self
            .audio
            .duration()
            .map(|d| d.as_secs())
            .unwrap_or(np.duration_ms / 1000);

        if self.current_skin() == Skin::Audacity {
            let rect = classic_lcd_rect(ui, colors, Vec2::new(CLASSIC_WIDTH - 6.0, 34.0));
            let p = ui.painter_at(rect);
            let selection = Rect::from_min_max(
                egui::pos2(rect.left() + rect.width() * 0.32, rect.top() + 1.0),
                egui::pos2(rect.left() + rect.width() * 0.72, rect.bottom() - 1.0),
            );
            p.rect_filled(
                selection,
                0.0,
                crate::theme::mix_colors(colors.selection, colors.lcd_bg, 0.45),
            );
            let wave = self.analyzers.waveform();
            if wave.iter().any(|s| s.abs() > 0.001) {
                let points: Vec<Pos2> = wave
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        egui::pos2(
                            rect.left()
                                + 2.0
                                + (i as f32 / wave.len() as f32) * (rect.width() - 4.0),
                            rect.center().y + 2.0 - s * (rect.height() * 0.34),
                        )
                    })
                    .collect();
                p.add(Shape::line(points, Stroke::new(1.5, colors.lcd_fg)));
            }
            p.text(
                rect.left_top() + egui::vec2(4.0, 5.0),
                Align2::LEFT_TOP,
                &format!(
                    "{:02}:{:02} / {:02}:{:02}",
                    pos / 60,
                    pos % 60,
                    total / 60,
                    total % 60
                ),
                FontId::new(9.0, FontFamily::Monospace),
                colors.lcd_fg,
            );
            let label = if np.title.is_empty() {
                "PLAYER"
            } else {
                &np.title
            };
            p.text(
                rect.right_bottom() - egui::vec2(4.0, 2.0),
                Align2::RIGHT_BOTTOM,
                label,
                FontId::new(9.0, FontFamily::Monospace),
                colors.lcd_fg,
            );
            return;
        }

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
            let time_rect = classic_lcd_rect(ui, colors, Vec2::new(62.0, 30.0));
            let p = ui.painter_at(time_rect);
            let digit_rect = Rect::from_min_size(time_rect.left_top(), Vec2::new(62.0, 21.0));
            paint_seven_segment(
                &p,
                digit_rect,
                &format!("{:02}:{:02}", pos / 60, pos % 60),
                colors.lcd_fg,
                crate::theme::mix_colors(colors.lcd_fg, colors.lcd_bg, 0.88),
            );
            p.text(
                time_rect.right_bottom() - egui::vec2(3.0, 2.0),
                Align2::RIGHT_BOTTOM,
                &format!("/{:02}:{:02}", total / 60, total % 60),
                FontId::new(7.0, FontFamily::Monospace),
                colors.lcd_fg,
            );

            let marquee_rect = classic_lcd_rect(ui, colors, Vec2::new(202.0, 30.0));
            let title = if np.title.is_empty() {
                "*** PLAYER ***".to_string()
            } else if np.artist.is_empty() {
                np.title.clone()
            } else {
                format!("{} - {}", np.artist, np.title)
            };
            self.title_scroll += ui.input(|i| i.unstable_dt) * 5.0;
            let chars: Vec<char> = title.chars().collect();
            let marquee = if chars.len() > 34 {
                let period = chars.len() + 7;
                let offset = (self.title_scroll as usize) % period;
                let padded: Vec<char> = format!("{title}   ***   ").chars().collect();
                (0..34)
                    .map(|i| padded[(offset + i) % padded.len()])
                    .collect::<String>()
            } else {
                title
            };
            let p = ui.painter_at(marquee_rect);
            p.text(
                marquee_rect.left_top() + egui::vec2(4.0, 9.0),
                Align2::LEFT_CENTER,
                &marquee,
                FontId::new(11.0, FontFamily::Monospace),
                colors.lcd_fg,
            );
            let kbps = self
                .current_station
                .as_ref()
                .and_then(|s| (s.bitrate > 0).then_some(s.bitrate))
                .or_else(|| {
                    track.as_ref().and_then(|t| {
                        let secs = t.duration_ms / 1000;
                        (secs > 0).then(|| (t.size_bytes.saturating_mul(8) / secs / 1000) as u32)
                    })
                })
                .unwrap_or(0);
            let badge = format!(
                "{:>4} kbps  {}",
                if kbps > 0 {
                    kbps.to_string()
                } else {
                    "---".into()
                },
                if self.settings.balance.abs() > 0.95 {
                    "MONO"
                } else {
                    "STEREO"
                }
            );
            p.text(
                marquee_rect.right_bottom() - egui::vec2(4.0, 2.0),
                Align2::RIGHT_BOTTOM,
                &badge,
                FontId::new(8.0, FontFamily::Monospace),
                colors.lcd_fg,
            );
        });
    }

    fn classic_transport(&mut self, ui: &mut egui::Ui, colors: ClassicColors) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
            let status = self.audio.status();
            if classic_transport_button(
                ui,
                colors,
                ClassicIcon::Prev,
                Vec2::new(21.0, 21.0),
                false,
                "Previous (Z)",
            ) {
                self.prev_track();
            }
            if classic_transport_button(
                ui,
                colors,
                ClassicIcon::Play,
                Vec2::new(24.0, 21.0),
                status == PlaybackStatus::Playing,
                "Play / Pause (Space)",
            ) && status != PlaybackStatus::Playing
            {
                self.play_pause();
            }
            if classic_transport_button(
                ui,
                colors,
                ClassicIcon::Pause,
                Vec2::new(21.0, 21.0),
                status == PlaybackStatus::Paused,
                "Pause (C)",
            ) {
                self.audio.pause();
            }
            if classic_transport_button(
                ui,
                colors,
                ClassicIcon::Stop,
                Vec2::new(21.0, 21.0),
                false,
                "Stop (V)",
            ) {
                self.audio.stop();
            }
            if classic_transport_button(
                ui,
                colors,
                ClassicIcon::Next,
                Vec2::new(21.0, 21.0),
                false,
                "Next (B)",
            ) {
                self.next_track();
            }
            ui.add_space(4.0);
            if classic_button(
                ui,
                colors,
                "SHUF",
                Vec2::new(30.0, 15.0),
                self.shuffle,
                "Shuffle",
            ) {
                self.shuffle = !self.shuffle;
                self.settings.shuffle = self.shuffle;
                self.persist_settings();
            }
            if classic_button(
                ui,
                colors,
                "REP",
                Vec2::new(28.0, 15.0),
                self.repeat != RepeatMode::Off,
                "Repeat",
            ) {
                self.repeat = match self.repeat {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };
                self.settings.repeat = self.repeat.as_str().to_string();
                self.persist_settings();
            }
            ui.add_space(3.0);
            if classic_button(
                ui,
                colors,
                "EQ",
                Vec2::new(20.0, 15.0),
                self.show_eq,
                "10-band equalizer (Alt+E)",
            ) {
                self.show_eq = !self.show_eq;
            }
            if classic_button(
                ui,
                colors,
                "PL",
                Vec2::new(20.0, 15.0),
                self.show_playlist,
                "Playlist (Alt+P)",
            ) {
                self.show_playlist = !self.show_playlist;
            }
            if classic_button(
                ui,
                colors,
                "VIS",
                Vec2::new(24.0, 15.0),
                self.show_visualizer,
                "Visualizer (Alt+D)",
            ) {
                self.show_visualizer = !self.show_visualizer;
            }
        });
    }

    fn classic_posbar_and_mixer(&mut self, ui: &mut egui::Ui, colors: ClassicColors) {
        let np = self.now_playing.lock().unwrap().clone();
        let pos_ms = self.audio.position().as_millis() as u64;
        let dur_ms = self
            .audio
            .duration()
            .map(|d| d.as_millis() as u64)
            .unwrap_or(np.duration_ms);
        let mut secs = (pos_ms / 1000) as f32;
        let total = (dur_ms / 1000) as f32;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
            ui.label(egui::RichText::new("POSBAR").size(9.0).color(colors.text));
            if classic_h_slider(
                ui,
                colors,
                &mut secs,
                0.0,
                total.max(1.0),
                156.0,
                None,
                10,
                "Seek",
            ) {
                let _ = self.audio.seek(Duration::from_secs_f32(secs));
            }
            ui.label(
                egui::RichText::new(format!(
                    "{:02}:{:02}/{:02}:{:02}",
                    pos_ms / 1000 / 60,
                    pos_ms / 1000 % 60,
                    dur_ms / 1000 / 60,
                    dur_ms / 1000 % 60
                ))
                .family(FontFamily::Monospace)
                .size(8.0)
                .color(colors.text),
            );
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
            ui.label(egui::RichText::new("VOL").size(9.0).color(colors.text));
            let mut vol = self.settings.volume;
            let vol_tip = format!("Volume {}%", (vol * 100.0) as u32);
            if classic_h_slider(ui, colors, &mut vol, 0.0, 1.0, 92.0, None, 10, &vol_tip) {
                self.settings.volume = vol;
                self.audio.set_volume(vol);
                self.persist_settings();
            }
            ui.label(egui::RichText::new("BAL").size(9.0).color(colors.text));
            let mut bal = self.settings.balance;
            if classic_h_slider(
                ui,
                colors,
                &mut bal,
                -1.0,
                1.0,
                82.0,
                Some(0.0),
                8,
                "Balance",
            ) {
                self.settings.balance = bal;
                self.apply_mixer();
            }
        });
    }

    fn classic_visualizer_window(&mut self, ui: &mut egui::Ui, colors: ClassicColors) {
        let was_shaded = classic_shaded(ui, "vis");
        classic_frame(ui, colors, |ui| {
            let (shade, close) = classic_titlebar(ui, colors, "Visualizer", "vis");
            let shaded_now = if shade {
                let next = !was_shaded;
                ui.data_mut(|d| d.insert_persisted(egui::Id::unique("classic-shade-vis"), next));
                next
            } else {
                was_shaded
            };
            if close {
                self.show_visualizer = false;
            } else if !shaded_now {
                ui.add_space(2.0);
                let rect = classic_lcd_rect(ui, colors, Vec2::new(CLASSIC_WIDTH - 6.0, 48.0));
                let painter = ui.painter_at(rect);
                if self.vis_scope {
                    let wave = self.analyzers.waveform();
                    if wave.iter().any(|s| s.abs() > 0.001) {
                        let points: Vec<Pos2> = wave
                            .iter()
                            .enumerate()
                            .map(|(i, s)| {
                                egui::pos2(
                                    rect.left()
                                        + 2.0
                                        + (i as f32 / wave.len() as f32) * (rect.width() - 4.0),
                                    rect.center().y - s * (rect.height() * 0.42),
                                )
                            })
                            .collect();
                        painter.add(Shape::line(points, Stroke::new(1.5, colors.lcd_fg)));
                    }
                    painter.line_segment(
                        [
                            egui::pos2(rect.left() + 2.0, rect.center().y),
                            egui::pos2(rect.right() - 2.0, rect.center().y),
                        ],
                        Stroke::new(
                            1.0,
                            crate::theme::mix_colors(colors.lcd_fg, colors.lcd_bg, 0.75),
                        ),
                    );
                } else {
                    let bands = self.analyzers.bands();
                    let bw = (rect.width() - 4.0) / SPECTRUM_BARS as f32;
                    for (i, level) in bands.iter().enumerate() {
                        let x = rect.left() + 2.0 + i as f32 * bw + 1.0;
                        let bar_w = bw - 2.0;
                        let blocks = ((*level * 1.25).clamp(0.0, 1.0) * 12.0).round() as usize;
                        for b in 0..blocks {
                            let y1 = rect.bottom() - 2.0 - b as f32 * 3.5;
                            let bar = Rect::from_min_max(
                                egui::pos2(x, y1 - 2.0),
                                egui::pos2(x + bar_w, y1),
                            );
                            let color = if b >= 10 {
                                Color32::from_rgb(0xFF, 0x40, 0x20)
                            } else if b >= 8 {
                                Color32::from_rgb(0xFF, 0xDD, 0x30)
                            } else {
                                colors.lcd_fg
                            };
                            painter.rect_filled(bar, 0.0, color);
                        }
                    }
                }
                let mode_btn = Rect::from_min_size(
                    rect.right_top() + egui::vec2(-44.0, 2.0),
                    Vec2::new(42.0, 10.0),
                );
                let resp = ui.interact(
                    mode_btn,
                    egui::Id::unique("classic-vis-mode"),
                    egui::Sense::click(),
                );
                if resp.clicked() {
                    self.vis_scope = !self.vis_scope;
                }
                painter.text(
                    mode_btn.center(),
                    Align2::CENTER_CENTER,
                    if self.vis_scope {
                        "OSCILLOSCOPE"
                    } else {
                        "SPECTRUM"
                    },
                    FontId::new(7.0, FontFamily::Monospace),
                    colors.lcd_fg,
                );
            }
        });
    }

    fn classic_equalizer_window(&mut self, ui: &mut egui::Ui, colors: ClassicColors) {
        let was_shaded = classic_shaded(ui, "eq");
        classic_frame(ui, colors, |ui| {
            let (shade, close) = classic_titlebar(ui, colors, "Equalizer", "eq");
            let shaded_now = if shade {
                let next = !was_shaded;
                ui.data_mut(|d| d.insert_persisted(egui::Id::unique("classic-shade-eq"), next));
                next
            } else {
                was_shaded
            };
            if close {
                self.show_eq = false;
            } else if !shaded_now {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
                    if classic_button(
                        ui,
                        colors,
                        "ON",
                        Vec2::new(26.0, 14.0),
                        self.settings.eq_enabled,
                        "Enable EQ",
                    ) {
                        self.settings.eq_enabled = !self.settings.eq_enabled;
                        self.apply_mixer();
                    }
                    if classic_button(
                        ui,
                        colors,
                        "AUTO",
                        Vec2::new(34.0, 14.0),
                        self.settings.eq_enabled,
                        "Auto-enable EQ while music plays",
                    ) {
                        self.settings.eq_enabled = !self.settings.eq_enabled;
                        self.apply_mixer();
                    }
                    let mut chosen: Option<[f32; 10]> = None;
                    egui::ComboBox::from_id_salt("classic-eq-preset")
                        .selected_text("Presets")
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            for name in MixerConfig::PRESET_NAMES {
                                if ui.selectable_label(false, *name).clicked() {
                                    chosen = MixerConfig::preset(name);
                                }
                            }
                        });
                    if let Some(bands) = chosen {
                        self.settings.eq_bands = bands;
                        self.settings.eq_enabled = true;
                        self.apply_mixer();
                    }
                });
                ui.add_space(3.0);
                let mut preamp = self.settings.preamp_db;
                let mut bands = self.settings.eq_bands;
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
                    ui.vertical(|ui| {
                        if classic_v_slider(ui, colors, &mut preamp, -12.0, 12.0, 15.0, 86.0) {
                            changed = true;
                        }
                        ui.label(egui::RichText::new("PREAMP").size(8.0).color(colors.text));
                    });
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        for mark in ["+12", "0", "-12"] {
                            ui.label(
                                egui::RichText::new(mark)
                                    .family(FontFamily::Monospace)
                                    .size(8.0)
                                    .color(colors.text),
                            );
                        }
                    });
                    for (i, gain) in bands.iter_mut().enumerate() {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 1.0);
                            if classic_v_slider(ui, colors, gain, -12.0, 12.0, 15.0, 86.0) {
                                changed = true;
                            }
                            ui.label(
                                egui::RichText::new(EQ_LABELS[i])
                                    .family(FontFamily::Monospace)
                                    .size(8.0)
                                    .color(colors.text),
                            );
                        });
                    }
                });
                if changed {
                    self.settings.preamp_db = preamp;
                    self.settings.eq_bands = bands;
                    self.apply_mixer();
                }
            }
        });
    }

    fn classic_playlist_window(&mut self, ui: &mut egui::Ui, colors: ClassicColors) {
        let was_shaded = classic_shaded(ui, "pl");
        classic_frame(ui, colors, |ui| {
            let (shade, close) = classic_titlebar(ui, colors, "Playlist", "pl");
            let shaded_now = if shade {
                let next = !was_shaded;
                ui.data_mut(|d| d.insert_persisted(egui::Id::unique("classic-shade-pl"), next));
                next
            } else {
                was_shaded
            };
            if close {
                self.show_playlist = false;
            } else if !shaded_now {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
                    if classic_button(ui, colors, "ADD", Vec2::new(36.0, 14.0), false, "Add files")
                    {
                        let exts = crate::formats::extensions();
                        if let Some(files) = rfd::FileDialog::new()
                            .add_filter("Audio", &exts)
                            .pick_files()
                        {
                            let mut lib = self.library.lock().unwrap();
                            for f in &files {
                                if let Ok(t) = crate::library::read_track(f, None) {
                                    lib.tracks.push(t);
                                }
                            }
                            drop(lib);
                            self.persist_library();
                        }
                    }
                    if classic_button(
                        ui,
                        colors,
                        "REM",
                        Vec2::new(36.0, 14.0),
                        false,
                        "Remove selected",
                    ) {
                        if !self.selected.is_empty() {
                            if self.queue.is_empty() {
                                self.library
                                    .lock()
                                    .unwrap()
                                    .tracks
                                    .retain(|t| !self.selected.contains(&t.id));
                                self.persist_library();
                            } else {
                                self.queue.retain(|id| !self.selected.contains(id));
                            }
                            self.selected.clear();
                        }
                    }
                    if classic_button(
                        ui,
                        colors,
                        "SEL",
                        Vec2::new(36.0, 14.0),
                        false,
                        "Select / deselect all",
                    ) {
                        let ids: Vec<String> = {
                            let lib = self.library.lock().unwrap();
                            if self.queue.is_empty() {
                                lib.tracks.iter().take(200).map(|t| t.id.clone()).collect()
                            } else {
                                self.queue
                                    .iter()
                                    .filter(|id| lib.track_by_id(id).is_some())
                                    .cloned()
                                    .collect()
                            }
                        };
                        if self.selected.is_empty() {
                            self.selected.extend(ids);
                        } else {
                            self.selected.clear();
                        }
                    }
                    if classic_button(
                        ui,
                        colors,
                        "LOAD",
                        Vec2::new(36.0, 14.0),
                        false,
                        "Load M3U playlist",
                    ) && let Some(path) = rfd::FileDialog::new()
                        .add_filter("M3U", &["m3u", "m3u8"])
                        .pick_file()
                        && let Ok(text) = std::fs::read_to_string(&path)
                    {
                        let base = path.parent().unwrap_or(Path::new("."));
                        let (name, ids) = {
                            let mut lib = self.library.lock().unwrap();
                            lib.import_m3u(&text, base)
                        };
                        self.push_undo(format!("Import playlist {name}"));
                        self.library
                            .lock()
                            .unwrap()
                            .create_playlist(&name, ids.clone());
                        self.persist_library();
                        self.queue = ids;
                    }
                    if classic_button(
                        ui,
                        colors,
                        "SAVE",
                        Vec2::new(36.0, 14.0),
                        false,
                        "Save M3U playlist",
                    ) {
                        let ids = if self.queue.is_empty() {
                            self.library
                                .lock()
                                .unwrap()
                                .tracks
                                .iter()
                                .map(|t| t.id.clone())
                                .collect()
                        } else {
                            self.queue.clone()
                        };
                        let text = self.library.lock().unwrap().export_m3u(&ids, "Playlist");
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("soundgiraffe.m3u")
                            .save_file()
                        {
                            let _ = std::fs::write(path, text);
                        }
                    }
                    ui.menu_button(egui::RichText::new("MISC").size(9.0), |ui| {
                        if ui.button("Clear playlist").clicked() {
                            self.queue.clear();
                            ui.close();
                        }
                        if ui.button("Shuffle playlist").clicked() {
                            shuffle_in_place(&mut self.queue);
                            ui.close();
                        }
                        if ui.button("Sort by title").clicked() {
                            let lib = self.library.lock().unwrap();
                            self.queue.sort_by(|a, b| {
                                let ta = lib
                                    .track_by_id(a)
                                    .map(|t| t.display_title().to_lowercase())
                                    .unwrap_or_default();
                                let tb = lib
                                    .track_by_id(b)
                                    .map(|t| t.display_title().to_lowercase())
                                    .unwrap_or_default();
                                ta.cmp(&tb)
                            });
                            ui.close();
                        }
                        if ui.button("Select none").clicked() {
                            self.selected.clear();
                            ui.close();
                        }
                    });
                });
                ui.add_space(3.0);
                let np_id = self.now_playing.lock().unwrap().track_id.clone();
                let rows: Vec<(String, String, String, String)> = {
                    let lib = self.library.lock().unwrap();
                    if self.queue.is_empty() {
                        lib.tracks
                            .iter()
                            .take(200)
                            .map(|t| {
                                (
                                    t.id.clone(),
                                    t.display_artist().to_string(),
                                    t.display_title().to_string(),
                                    format_duration(t.duration_ms),
                                )
                            })
                            .collect()
                    } else {
                        self.queue
                            .iter()
                            .filter_map(|id| {
                                lib.track_by_id(id).map(|t| {
                                    (
                                        t.id.clone(),
                                        t.display_artist().to_string(),
                                        t.display_title().to_string(),
                                        format_duration(t.duration_ms),
                                    )
                                })
                            })
                            .collect()
                    }
                };
                let all_ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
                egui::Frame::NONE
                    .fill(Color32::BLACK)
                    .stroke(Stroke::new(1.0, colors.bevel_dark))
                    .inner_margin(egui::Margin::symmetric(3, 2))
                    .show(ui, |ui| {
                        ui.style_mut().visuals.widgets.inactive.weak_bg_fill = Color32::BLACK;
                        ui.style_mut().visuals.widgets.hovered.weak_bg_fill =
                            Color32::from_rgb(0x00, 0x2A, 0x00);
                        ui.style_mut().visuals.widgets.active.weak_bg_fill =
                            Color32::from_rgb(0x00, 0x50, 0x00);
                        ui.style_mut().visuals.widgets.inactive.fg_stroke.color = colors.lcd_fg;
                        ui.style_mut().visuals.widgets.hovered.fg_stroke.color = colors.lcd_fg;
                        ui.style_mut().visuals.widgets.active.fg_stroke.color = Color32::BLACK;
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                for (idx, (id, artist, title, dur)) in rows.iter().enumerate() {
                                    let active = *id == np_id;
                                    let selected = self.selected.contains(id);
                                    let active_fg = if colors.selection.g() > 180 {
                                        Color32::BLACK
                                    } else {
                                        Color32::WHITE
                                    };
                                    let fg = if active { active_fg } else { colors.lcd_fg };
                                    let bg = if active {
                                        colors.selection
                                    } else if selected {
                                        crate::theme::mix_colors(
                                            colors.selection,
                                            Color32::BLACK,
                                            0.70,
                                        )
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let text = if artist.is_empty() {
                                        format!("{:02}. {}", idx + 1, title)
                                    } else {
                                        format!("{:02}. {} - {}", idx + 1, artist, title)
                                    };
                                    let resp = ui.add_sized(
                                        [206.0, 13.0],
                                        egui::Button::new(
                                            egui::RichText::new(&text)
                                                .family(FontFamily::Monospace)
                                                .size(10.0)
                                                .color(fg),
                                        )
                                        .frame(false)
                                        .fill(bg),
                                    );
                                    ui.label(
                                        egui::RichText::new(dur)
                                            .family(FontFamily::Monospace)
                                            .size(9.0)
                                            .color(fg),
                                    );
                                    if resp.clicked() {
                                        let ctrl =
                                            ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
                                        if ctrl {
                                            if selected {
                                                self.selected.remove(id);
                                            } else {
                                                self.selected.insert(id.clone());
                                            }
                                        } else {
                                            self.set_queue(all_ids.clone(), idx);
                                        }
                                    }
                                }
                            });
                    });
            }
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let mut keep: Option<Dialog> = None;
        let mut open = true;
        let mut close = false;
        match dialog {
            Dialog::AddFolder { mut input } => {
                egui::Window::new("Add Music Folder")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut input);
                            if ui.button("Browse").clicked()
                                && let Some(p) = rfd::FileDialog::new().pick_folder()
                            {
                                input = p.to_string_lossy().into_owned();
                            }
                        });
                        if ui.button("Scan Folder").clicked() && !input.trim().is_empty() {
                            self.settings.music_folders.push(input.clone());
                            self.persist_settings();
                            self.scan(vec![input.clone()]);
                            close = true;
                        }
                    });
                if !close {
                    keep = Some(Dialog::AddFolder { input });
                }
            }
            Dialog::NewPlaylist {
                mut name,
                from_selection,
            } => {
                egui::Window::new("New Playlist")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.text_edit_singleline(&mut name);
                        if ui.button("Create").clicked() && !name.trim().is_empty() {
                            let ids = if from_selection {
                                self.selected.iter().cloned().collect()
                            } else {
                                Vec::new()
                            };
                            self.push_undo(format!("Create playlist {}", name.trim()));
                            let id = self
                                .library
                                .lock()
                                .unwrap()
                                .create_playlist(name.trim(), ids);
                            self.persist_library();
                            self.nav = NavSelection::Playlist(id);
                            self.view = View::Playlists;
                            close = true;
                        }
                    });
                if !close {
                    keep = Some(Dialog::NewPlaylist {
                        name,
                        from_selection,
                    });
                }
            }
            Dialog::AutoPlaylist {
                mut name,
                mut rules,
            } => {
                egui::Window::new("New Autoplaylist")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.label("Tracks matching all filled-in rules are included automatically:");
                        ui.horizontal(|ui| {
                            ui.label("Name:");
                            ui.text_edit_singleline(&mut name);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Artist:");
                            ui.text_edit_singleline(&mut rules.artist_contains);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Album:");
                            ui.text_edit_singleline(&mut rules.album_contains);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Genre:");
                            ui.text_edit_singleline(&mut rules.genre_contains);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Title:");
                            ui.text_edit_singleline(&mut rules.title_contains);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Min rating:");
                            ui.add(egui::Slider::new(&mut rules.min_rating, 0..=5));
                            ui.label("Year from:");
                            ui.add(egui::DragValue::new(&mut rules.year_from));
                            ui.label("to:");
                            ui.add(egui::DragValue::new(&mut rules.year_to));
                        });
                        if ui.button("Create Autoplaylist").clicked() && !name.trim().is_empty() {
                            self.push_undo(format!("Create autoplaylist {}", name.trim()));
                            let id = self
                                .library
                                .lock()
                                .unwrap()
                                .create_autoplaylist(name.trim(), rules.clone());
                            self.persist_library();
                            self.nav = NavSelection::Playlist(id);
                            self.view = View::Playlists;
                            close = true;
                        }
                    });
                if !close {
                    keep = Some(Dialog::AutoPlaylist { name, rules });
                }
            }
            Dialog::OrganizeFiles {
                mut template,
                mut preview,
                mut result,
            } => {
                egui::Window::new("Organize Files").open(&mut open).collapsible(false).default_size([640.0, 420.0]).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Pattern:");
                        if ui.text_edit_singleline(&mut template).changed() {
                            let ids: Vec<String> = self.selected.iter().cloned().collect();
                            preview = self.library.lock().unwrap().organize_preview(&template, &ids);
                        }
                    });
                    ui.label(egui::RichText::new("Placeholders: <Artist> <AlbumArtist> <Album> <Title> <Track> <Year> <Genre> <Disc>").small());
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (src, dst) in &preview {
                            ui.label(egui::RichText::new(format!("{} → {}", src.display(), dst.display())).small());
                        }
                    });
                    if let Some(summary) = &result {
                        ui.separator();
                        ui.label(egui::RichText::new(summary).strong());
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Execute Move / Rename").clicked() {
                            let ids: Vec<String> = self.selected.iter().cloned().collect();
                            self.push_undo("Organize files");
                            let outcome: Result<(crate::library::OrganizeReport, Vec<(String, String)>), String> = {
                                let mut lib = self.library.lock().unwrap();
                                let plan = lib.organize_plan(&template, &ids);
                                let items = match plan {
                                    Ok(items) => items,
                                    Err(_) => lib
                                        .organize_preview(&template, &ids)
                                        .into_iter()
                                        .map(|(source, destination)| OrganizeItem {
                                            source,
                                            destination,
                                            sidecar: None,
                                        })
                                        .collect(),
                                };
                                let moves: Vec<(String, String)> = items
                                    .iter()
                                    .filter(|item| item.source != item.destination)
                                    .map(|item| {
                                        (
                                            crate::library::track_id(&item.source.to_string_lossy()),
                                            crate::library::track_id(
                                                &item.destination.to_string_lossy(),
                                            ),
                                        )
                                    })
                                    .collect();
                                lib.execute_organize(&items).map(|report| (report, moves))
                            };
                            match outcome {
                                Ok((report, moves)) => {
                                    if !moves.is_empty() {
                                        let moved_bookmarks =
                                            self.bookmarks.remap_after_organize(&moves);
                                        if moved_bookmarks > 0 {
                                            self.save_bookmarks();
                                        }
                                        for (old_id, new_id) in &moves {
                                            for item in &mut self.queue {
                                                if item == old_id {
                                                    *item = new_id.clone();
                                                }
                                            }
                                            if self.selected.remove(old_id) {
                                                self.selected.insert(new_id.clone());
                                            }
                                            let np_id = self.now_playing.lock().unwrap().track_id.clone();
                                            if np_id == *old_id {
                                                self.now_playing.lock().unwrap().track_id =
                                                    new_id.clone();
                                            }
                                        }
                                    }
                                    self.persist_library();
                                    self.save_session();
                                    preview = self.library.lock().unwrap().organize_preview(
                                        &template,
                                        &self.selected.iter().cloned().collect::<Vec<_>>(),
                                    );
                                    let summary = format!(
                                        "Organize report: {} moved, {} sidecar(s), {} skipped",
                                        report.moved, report.sidecars_moved, report.skipped
                                    );
                                    self.status = summary.clone();
                                    self.log.push(format!("[Organize] {summary}"));
                                    result = Some(summary);
                                }
                                Err(e) => {
                                    let message = format!("Organize failed: {e}");
                                    self.status = message.clone();
                                    self.log.push(format!("[Organize] {e}"));
                                    result = Some(message);
                                }
                            }
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
                if !close {
                    keep = Some(Dialog::OrganizeFiles {
                        template,
                        preview,
                        result,
                    });
                }
            }
            Dialog::Duplicates {
                groups,
                mut result,
            } => {
                egui::Window::new("Duplicate Tracks")
                    .open(&mut open)
                    .collapsible(false)
                    .default_size([720.0, 480.0])
                    .show(ctx, |ui| {
                        ui.label(format!(
                            "{} duplicate group(s) — keep the first track and remove the rest from the library.",
                            groups.len()
                        ));
                        if let Some(message) = &result {
                            ui.label(egui::RichText::new(message).strong());
                        }
                        ui.separator();
                        if groups.is_empty() {
                            ui.label("No duplicate tracks found.");
                            return;
                        }
                        let details: Vec<Vec<(String, String)>> = {
                            let lib = self.library.lock().unwrap();
                            groups
                                .iter()
                                .map(|group| {
                                    group
                                        .iter()
                                        .map(|id| {
                                            let label = lib
                                                .track_by_id(id)
                                                .map(|t| {
                                                    format!(
                                                        "{} — {} ({})",
                                                        t.display_title(),
                                                        t.display_artist(),
                                                        t.path
                                                    )
                                                })
                                                .unwrap_or_else(|| id.clone());
                                            (id.clone(), label)
                                        })
                                        .collect()
                                })
                                .collect()
                        };
                        let mut remove_group: Option<usize> = None;
                        egui::ScrollArea::vertical()
                            .id_salt("duplicates-scroll")
                            .max_height(310.0)
                            .show(ui, |ui| {
                                for (group_idx, group) in details.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("Group {}", group_idx + 1))
                                                .strong(),
                                        );
                                        if ui
                                            .button("Remove duplicates (keep first)")
                                            .clicked()
                                        {
                                            remove_group = Some(group_idx);
                                        }
                                    });
                                    for (entry_idx, (_, label)) in group.iter().enumerate() {
                                        let marker = if entry_idx == 0 {
                                            "keep"
                                        } else {
                                            "remove"
                                        };
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "  [{marker}] {label}"
                                            ))
                                            .small(),
                                        );
                                    }
                                    ui.separator();
                                }
                            });
                        if let Some(group_idx) = remove_group {
                            let removed = self.remove_duplicate_tracks(&groups[group_idx..=group_idx]);
                            result = Some(format!(
                                "Removed {removed} duplicate track(s) from the library and playlists."
                            ));
                            self.status = result.clone().unwrap_or_default();
                            close = true;
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .button("Remove All Duplicate Tracks (keep first)")
                                .clicked()
                            {
                                let removed = self.remove_duplicate_tracks(&groups);
                                result = Some(format!(
                                    "Removed {removed} duplicate track(s) from the library and playlists."
                                ));
                                self.status = result.clone().unwrap_or_default();
                                close = true;
                            }
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    keep = Some(Dialog::Duplicates { groups, result });
                }
            }
            Dialog::Backup {
                mut path,
                mut options,
                mut result,
            } => {
                egui::Window::new("Backup Library")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Backup file:");
                            ui.text_edit_singleline(&mut path);
                            if ui.button("Browse").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("JSON backup", &["json"])
                                    .set_file_name("soundgiraffe-backup.json")
                                    .save_file()
                            {
                                path = p.to_string_lossy().into_owned();
                            }
                        });
                        ui.checkbox(&mut options.include_audio, "Include audio files");
                        ui.checkbox(&mut options.include_caches, "Include caches (covers/lyrics)");
                        ui.checkbox(
                            &mut options.include_sessions,
                            "Include multitrack sessions (*.sgsession)",
                        );
                        ui.checkbox(
                            &mut options.include_secrets,
                            "Include secrets (sync token, Last.fm credentials)",
                        );
                        if let Some(message) = &result {
                            ui.separator();
                            ui.label(egui::RichText::new(message).strong());
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Create Backup").clicked() && !path.trim().is_empty() {
                                self.persist_library();
                                self.persist_radio();
                                match crate::library::create_backup_with_options(
                                    Path::new(path.trim()),
                                    options,
                                ) {
                                    Ok(backup) => {
                                        let message = format!(
                                            "Backup written: {} track(s), {} playlist(s), {} station(s), {} asset(s), {} session(s), secrets={}",
                                            backup.library.tracks.len(),
                                            backup.library.playlists.len(),
                                            backup.radio.stations.len(),
                                            backup.assets.len(),
                                            backup.sessions.len(),
                                            options.include_secrets
                                        );
                                        self.status = message.clone();
                                        self.log.push(format!("[Backup] {message}"));
                                        result = Some(message);
                                    }
                                    Err(e) => {
                                        let message = format!("Backup failed: {e}");
                                        self.status = message.clone();
                                        self.log.push(format!("[Backup] {e}"));
                                        result = Some(message);
                                    }
                                }
                            }
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    keep = Some(Dialog::Backup {
                        path,
                        options,
                        result,
                    });
                }
            }
            Dialog::Restore {
                mut path,
                mut options,
                mut result,
            } => {
                egui::Window::new("Restore Backup")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Backup file:");
                            ui.text_edit_singleline(&mut path);
                            if ui.button("Browse").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("JSON backup", &["json"])
                                    .pick_file()
                            {
                                path = p.to_string_lossy().into_owned();
                            }
                        });
                        ui.checkbox(&mut options.include_audio, "Restore audio files");
                        ui.checkbox(&mut options.include_caches, "Restore caches");
                        ui.checkbox(
                            &mut options.include_sessions,
                            "Restore multitrack sessions",
                        );
                        ui.checkbox(
                            &mut options.include_secrets,
                            "Restore secrets (sync token, Last.fm credentials)",
                        );
                        if let Some(message) = &result {
                            ui.separator();
                            ui.label(egui::RichText::new(message).strong());
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Restore Backup").clicked() && !path.trim().is_empty() {
                                match self.restore_backup_and_refresh(Path::new(path.trim()), options)
                                {
                                    Ok(message) => {
                                        self.status = message.clone();
                                        self.log.push(format!("[Restore] {message}"));
                                        result = Some(message);
                                    }
                                    Err(e) => {
                                        let message = format!("Restore failed: {e}");
                                        self.status = message.clone();
                                        self.log.push(format!("[Restore] {e}"));
                                        result = Some(message);
                                    }
                                }
                            }
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    keep = Some(Dialog::Restore {
                        path,
                        options,
                        result,
                    });
                }
            }
            Dialog::LoadSkin { mut input } => {
                egui::Window::new("Load Classic Skin").open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label("Supports .wsz / .zip classic skins, skin directories and .sgskin JSON palettes:");
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut input);
                        if ui.button("Browse").clicked()
                            && let Some(p) = rfd::FileDialog::new()
                                .add_filter("Skins", &["wsz", "zip", "sgskin", "json"])
                                .pick_file()
                        { input = p.to_string_lossy().into_owned(); }
                    });
                    if ui.button("Install & Apply").clicked() && !input.trim().is_empty() {
                        match crate::skins::install_skin(Path::new(&input)) {
                            Ok(pack) => {
                                let label = pack.palette.name.clone();
                                let json = pack.to_json().unwrap_or_default();
                                let _ = std::fs::write(crate::paths::config_dir().join("skins").join(format!("{label}.sgskin")), json);
                                self.skin_pack = pack;
                                self.skin_name = label.clone();
                                self.settings.skin = label;
                                self.persist_settings();
                                self.status = format!("Skin loaded: {}", self.skin_name);
                                close = true;
                            }
                            Err(e) => self.status = format!("Skin error: {e}"),
                        }
                    }
                });
                if !close {
                    keep = Some(Dialog::LoadSkin { input });
                }
            }
            Dialog::AddStation {
                mut name,
                mut url,
                mut genre,
            } => {
                egui::Window::new("Add Web Radio Station")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Name:");
                            ui.text_edit_singleline(&mut name);
                        });
                        ui.horizontal(|ui| {
                            ui.label("URL:");
                            ui.text_edit_singleline(&mut url);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Genre:");
                            ui.text_edit_singleline(&mut genre);
                        });
                        if ui.button("Add").clicked()
                            && !name.trim().is_empty()
                            && url.starts_with("http")
                        {
                            let s = Station::new(&name, &url, &genre, "");
                            self.radio.lock().unwrap().add(s);
                            self.persist_radio();
                            close = true;
                        }
                    });
                if !close {
                    keep = Some(Dialog::AddStation { name, url, genre });
                }
            }
            Dialog::TagEditor { id, mut edits } => {
                egui::Window::new("Edit Tags")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        if let Some(title) = edits.title.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Title:");
                                ui.text_edit_singleline(title);
                            });
                        }
                        if let Some(artist) = edits.artist.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Artist:");
                                ui.text_edit_singleline(artist);
                            });
                        }
                        if let Some(album) = edits.album.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Album:");
                                ui.text_edit_singleline(album);
                            });
                        }
                        if let Some(genre) = edits.genre.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Genre:");
                                ui.text_edit_singleline(genre);
                            });
                        }
                        if let Some(year) = edits.year.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Year:");
                                ui.add(egui::DragValue::new(year));
                            });
                        }
                        if let Some(track) = edits.track.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Track:");
                                ui.add(egui::DragValue::new(track));
                            });
                        }
                        if let Some(rating) = edits.rating.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Rating (0–5):");
                                ui.add(egui::Slider::new(rating, 0..=5));
                            });
                        }
                        if let Some(comment) = edits.comment.as_mut() {
                            ui.horizontal(|ui| {
                                ui.label("Comment:");
                                ui.text_edit_multiline(comment);
                            });
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Save to File").clicked() {
                                self.push_undo("Edit tags");
                                let path = self
                                    .library
                                    .lock()
                                    .unwrap()
                                    .track_by_id(&id)
                                    .map(|t| PathBuf::from(&t.path));
                                if let Some(path) = path {
                                    match crate::tagwrite::write_tags(&path, &edits) {
                                        Ok(()) => {
                                            self.scan(Vec::new());
                                            self.status = "Tags saved".to_string();
                                            close = true;
                                        }
                                        Err(e) => self.status = format!("Tag write failed: {e}"),
                                    }
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    keep = Some(Dialog::TagEditor { id, edits });
                }
            }
            Dialog::AddPodcast { mut url } => {
                egui::Window::new("Add Podcast RSS Feed")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("RSS URL:");
                            ui.text_edit_singleline(&mut url);
                        });
                        if ui.button("Subscribe").clicked() && url.starts_with("http") {
                            let mut feeds =
                                crate::podcasts::load_feeds(&crate::podcasts::feeds_file());
                            if !feeds.contains(&url) {
                                feeds.push(url.clone());
                            }
                            let _ =
                                crate::podcasts::save_feeds(&crate::podcasts::feeds_file(), &feeds);
                            close = true;
                        }
                    });
                if !close {
                    keep = Some(Dialog::AddPodcast { url });
                }
            }
            Dialog::UsbBundle {
                mut input,
                mut mode,
            } => {
                egui::Window::new("↔ USB Bundle Sync").open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label("Offline USB/MTP folder bundle (soundgiraffe-sync.json, audio, playlists):");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut mode, UsbBundleMode::Export, "Export to USB");
                        ui.radio_value(&mut mode, UsbBundleMode::Import, "Import from USB");
                    });
                    ui.horizontal(|ui| {
                        ui.label("USB root:");
                        ui.text_edit_singleline(&mut input);
                        if ui.button("Browse").clicked()
                            && let Some(p) = rfd::FileDialog::new().pick_folder()
                        { input = p.to_string_lossy().into_owned(); }
                    });
                    ui.horizontal(|ui| {
                        let action = match mode {
                            UsbBundleMode::Export => "Export Bundle",
                            UsbBundleMode::Import => "Import Bundle",
                        };
                        if ui.button(action).clicked() && !input.trim().is_empty() {
                            self.run_usb_bundle(Path::new(input.trim()), mode);
                            close = true;
                        }
                        if ui.button("Cancel").clicked() { close = true; }
                    });
                });
                if !close {
                    keep = Some(Dialog::UsbBundle { input, mode });
                }
            }
            Dialog::JumpToTime { mut input } => {
                egui::Window::new("Jump to Time")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.label("Time (MM:SS[.mmm], HH:MM:SS, seconds) or relative (+30s, -15s, -1:30):");
                        ui.text_edit_singleline(&mut input);
                        ui.horizontal(|ui| {
                            if ui.button("Jump").clicked() {
                                let spec = input.trim();
                                let target = if spec.starts_with(['+', '-']) {
                                    parse_seek(spec).map(|delta| {
                                        let now = self.audio.position().as_millis() as i64;
                                        (now + delta).max(0) as u64
                                    })
                                } else {
                                    parse_jump_time(spec).map(|d| d.as_millis() as u64)
                                };
                                match target {
                                    Some(ms) => {
                                        let _ = self.audio.seek(Duration::from_millis(ms));
                                        self.status =
                                            format!("Jumped to {}", format_bookmark_time(ms));
                                        close = true;
                                    }
                                    None => self.status = "Invalid time".to_string(),
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    keep = Some(Dialog::JumpToTime { input });
                }
            }
            Dialog::Bookmarks { mut label } => {
                egui::Window::new("⚑ Bookmarks")
                    .open(&mut open)
                    .collapsible(false)
                    .default_size([460.0, 360.0])
                    .show(ctx, |ui| {
                        let np = self.now_playing.lock().unwrap().clone();
                        let track_id = if np.track_id.is_empty() {
                            self.queue.get(self.queue_pos).cloned().unwrap_or_default()
                        } else {
                            np.track_id.clone()
                        };
                        if track_id.is_empty() {
                            ui.label("Play a track to add and jump to bookmarks.");
                        } else {
                            let title = self
                                .library
                                .lock()
                                .unwrap()
                                .track_by_id(&track_id)
                                .map(|t| t.display_title().to_string())
                                .unwrap_or_else(|| track_id.clone());
                            let pos_ms = self.audio.position().as_millis() as u64;
                            ui.label(egui::RichText::new(format!("Track: {title}")).strong());
                            ui.label(format!(
                                "Current position: {}",
                                format_bookmark_time(pos_ms)
                            ));
                            ui.horizontal(|ui| {
                                ui.label("Label:");
                                ui.text_edit_singleline(&mut label);
                                if ui.button("+ Add at position").clicked() {
                                    let text = if label.trim().is_empty() {
                                        format!("Bookmark {}", format_bookmark_time(pos_ms))
                                    } else {
                                        label.trim().to_string()
                                    };
                                    self.bookmarks.add(&track_id, text, pos_ms);
                                    self.save_bookmarks();
                                    self.status = format!(
                                        "⚑ Bookmark added at {}",
                                        format_bookmark_time(pos_ms)
                                    );
                                    label.clear();
                                }
                            });
                            ui.separator();
                            let entries: Vec<(String, String, u64)> = self
                                .bookmarks
                                .for_track(&track_id)
                                .iter()
                                .map(|b| (b.id.clone(), b.label.clone(), b.position_ms))
                                .collect();
                            if entries.is_empty() {
                                ui.label("No bookmarks for this track yet.");
                            } else {
                                egui::ScrollArea::vertical()
                                    .max_height(220.0)
                                    .show(ui, |ui| {
                                        for (id, text, position_ms) in entries {
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .button(format!(
                                                        "{}  {text}",
                                                        format_bookmark_time(position_ms)
                                                    ))
                                                    .clicked()
                                                {
                                                    let _ = self
                                                        .audio
                                                        .seek(Duration::from_millis(position_ms));
                                                    self.status = format!(
                                                        "⚑ Jumped to '{text}' ({})",
                                                        format_bookmark_time(position_ms)
                                                    );
                                                }
                                                if ui
                                                    .button("✕")
                                                    .on_hover_text("Delete bookmark")
                                                    .clicked()
                                                {
                                                    self.bookmarks.remove(&id);
                                                    self.save_bookmarks();
                                                    self.status =
                                                        format!("⚑ Deleted bookmark '{text}'");
                                                }
                                            });
                                        }
                                    });
                            }
                            ui.horizontal(|ui| {
                                if ui.button("⏱ Jump to Time…").clicked() {
                                    self.dialog = Some(Dialog::JumpToTime {
                                        input: String::new(),
                                    });
                                    close = true;
                                }
                                ui.label(egui::RichText::new("Shortcut: J").small());
                            });
                        }
                    });
                if !close {
                    keep = Some(Dialog::Bookmarks { label });
                }
            }
            Dialog::AudioEdit {
                title,
                source,
                mut op,
                mut ms,
                mut db,
                mut target_dbfs,
                mut start_ms,
                mut end_ms,
                mut format,
            } => {
                egui::Window::new(format!("✎ Edit Audio — {title}"))
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.label(egui::RichText::new(source.display().to_string()).small());
                        egui::ComboBox::from_id_salt("audio-edit-op")
                            .selected_text(op.label())
                            .show_ui(ui, |ui| {
                                for kind in AudioEditKind::ALL {
                                    if ui
                                        .selectable_value(&mut op, kind, kind.label())
                                        .clicked()
                                    {
                                        ui.close();
                                    }
                                }
                            });
                        match op {
                            AudioEditKind::FadeIn | AudioEditKind::FadeOut => {
                                ui.horizontal(|ui| {
                                    ui.label("Duration (ms):");
                                    ui.add(egui::DragValue::new(&mut ms).range(0..=600_000));
                                });
                            }
                            AudioEditKind::Normalize => {
                                ui.horizontal(|ui| {
                                    ui.label("Target (dBFS):");
                                    ui.add(
                                        egui::DragValue::new(&mut target_dbfs)
                                            .range(-60.0..=0.0)
                                            .speed(0.1)
                                            .suffix(" dBFS"),
                                    );
                                });
                            }
                            AudioEditKind::Gain => {
                                ui.horizontal(|ui| {
                                    ui.label("Gain (dB):");
                                    ui.add(
                                        egui::DragValue::new(&mut db)
                                            .range(-60.0..=24.0)
                                            .speed(0.1)
                                            .suffix(" dB"),
                                    );
                                });
                            }
                            AudioEditKind::Trim | AudioEditKind::Silence => {
                                ui.horizontal(|ui| {
                                    ui.label("Start (ms):");
                                    ui.add(
                                        egui::DragValue::new(&mut start_ms)
                                            .range(0..=3_600_000)
                                            .suffix(" ms"),
                                    );
                                    ui.label("End (ms):");
                                    ui.add(
                                        egui::DragValue::new(&mut end_ms)
                                            .range(0..=3_600_000)
                                            .suffix(" ms"),
                                    );
                                });
                            }
                            AudioEditKind::Reverse => {}
                        }
                        ui.horizontal(|ui| {
                            ui.label("Output format:");
                            for fmt in RecordFormat::ALL {
                                ui.radio_value(&mut format, fmt, fmt.extension());
                            }
                        });
                        ui.label(egui::RichText::new(
                            "Bounded to 64 MiB; saved to <config>/edited/ and added to the library.",
                        ).small());
                        ui.horizontal(|ui| {
                            if ui.button("Apply Edit").clicked() {
                                let edit_op =
                                    op.to_op(ms, db, target_dbfs, start_ms, end_ms);
                                self.start_audio_edit(source.clone(), edit_op, format);
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    keep = Some(Dialog::AudioEdit {
                        title,
                        source,
                        op,
                        ms,
                        db,
                        target_dbfs,
                        start_ms,
                        end_ms,
                        format,
                    });
                }
            }
            Dialog::Record {
                mut format,
                mut bit_depth,
                mut sample_rate,
                mut channels,
            } => {
                egui::Window::new("Record Audio").open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label("Capture from the system's default input device (bounded to 10 min / 512 MiB).");
                    ui.label(egui::RichText::new("Saved to <config>/recordings/ and added to the library.").small());
                    ui.horizontal(|ui| {
                        ui.label("Format:");
                        for candidate in RecordFormat::ALL {
                            ui.selectable_value(&mut format, candidate, candidate.extension().to_uppercase());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("PCM bit depth:");
                        ui.selectable_value(&mut bit_depth, PcmBitDepth::Sixteen, "16-bit");
                        ui.selectable_value(&mut bit_depth, PcmBitDepth::TwentyFour, "24-bit");
                        if format.is_compressed() {
                            ui.label(egui::RichText::new("(lossy/FLAC encoder; bit depth applies to WAV/AU)").small());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Sample rate:");
                        for rate in [22_050u32, 44_100, 48_000, 96_000] {
                            ui.selectable_value(&mut sample_rate, rate, format!("{rate} Hz"));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Channels:");
                        ui.selectable_value(&mut channels, 1, "Mono");
                        ui.selectable_value(&mut channels, 2, "Stereo");
                    });
                    if self.recording_active {
                        ui.label(egui::RichText::new("Recording in progress…").strong());
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!self.recording_active, egui::Button::new("⏺ Start Recording")).clicked() {
                            self.start_recording(format, bit_depth, sample_rate, channels);
                            close = true;
                        }
                        if ui.button("Cancel").clicked() { close = true; }
                    });
                });
                if !close {
                    keep = Some(Dialog::Record {
                        format,
                        bit_depth,
                        sample_rate,
                        channels,
                    });
                }
            }
            Dialog::About => {
                egui::Window::new("About")
                    .open(&mut open)
                    .collapsible(false)
                    .show(ctx, |ui| {
                        ui.label("SoundGiraffe — music library, player, web radio & classic skins");
                        ui.label("Rust + egui • rodio/lofty • plugins • Android sync");
                        ui.label(format!(
                            "API v{} • {}",
                            crate::sync::API_VERSION,
                            env!("CARGO_PKG_VERSION")
                        ));
                    });
            }
        }
        self.dialog = keep;
    }

    fn add_files_dialog(&mut self) {
        let exts: Vec<&str> = crate::formats::extensions();
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("Audio", &exts)
            .pick_files()
        {
            let folders: Vec<String> = files
                .iter()
                .filter_map(|f| f.parent())
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            self.scan(folders);
            let ids: Vec<String> = files
                .iter()
                .map(|f| crate::library::track_id(&f.to_string_lossy()))
                .collect();
            if !ids.is_empty() {
                self.set_queue(ids, 0);
            }
        }
    }

    fn seek_relative(&mut self, delta_secs: i64) {
        let pos = self.audio.position();
        let target = if delta_secs < 0 {
            pos.saturating_sub(Duration::from_secs(delta_secs.unsigned_abs()))
        } else {
            pos.saturating_add(Duration::from_secs(delta_secs as u64))
        };
        let _ = self.audio.seek(target);
    }

    fn adjust_volume(&mut self, delta_percent: i32) {
        let percent = ((self.settings.volume * 100.0).round() as i32 + delta_percent).clamp(0, 100);
        self.settings.volume = percent as f32 / 100.0;
        self.audio.set_volume(self.settings.volume);
        self.persist_settings();
    }

    fn hotkeys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let pressed = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } = e
                    {
                        Some((*key, *modifiers))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        });
        for (key, modifiers) in pressed {
            if modifiers.alt {
                match key {
                    egui::Key::E => self.show_eq = !self.show_eq,
                    egui::Key::P => self.show_playlist = !self.show_playlist,
                    egui::Key::D => self.show_visualizer = !self.show_visualizer,
                    egui::Key::G => {
                        self.dialog = Some(Dialog::JumpToTime {
                            input: String::new(),
                        })
                    }
                    egui::Key::ArrowLeft => self.seek_relative(-60),
                    egui::Key::ArrowRight => self.seek_relative(60),
                    _ => {}
                }
            } else if modifiers.ctrl {
                match key {
                    egui::Key::Z if modifiers.shift => self.redo_action(),
                    egui::Key::Z => self.undo_action(),
                    egui::Key::Y => self.redo_action(),
                    _ => {}
                }
            } else {
                match key {
                    egui::Key::Space | egui::Key::X => self.play_pause(),
                    egui::Key::Z => self.prev_track(),
                    egui::Key::B => self.next_track(),
                    egui::Key::C => self.audio.pause(),
                    egui::Key::V => self.audio.stop(),
                    egui::Key::L => self.add_files_dialog(),
                    egui::Key::J => {
                        self.dialog = Some(Dialog::Bookmarks {
                            label: String::new(),
                        })
                    }
                    egui::Key::ArrowLeft => {
                        self.seek_relative(if modifiers.shift { -30 } else { -5 })
                    }
                    egui::Key::ArrowRight => {
                        self.seek_relative(if modifiers.shift { 30 } else { 5 })
                    }
                    egui::Key::ArrowUp => self.adjust_volume(5),
                    egui::Key::ArrowDown => self.adjust_volume(-5),
                    _ => {}
                }
            }
        }
    }
}

fn parse_jump_time(input: &str) -> Option<Duration> {
    parse_time(input).map(Duration::from_millis)
}

fn query_has_expression_syntax(query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, ':' | '=' | '<' | '>' | '(' | ')' | '"'))
    {
        return true;
    }
    trimmed.split_whitespace().any(|token| {
        matches!(
            token.to_ascii_uppercase().as_str(),
            "AND" | "OR" | "NOT"
        )
    })
}

fn search_matches_track(track: &Track, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    if query_has_expression_syntax(trimmed) {
        if let Ok(expr) = crate::advanced::parse_query_expr(trimmed) {
            return crate::advanced::matches_expr(track, &expr);
        }
        if trimmed.contains(':') || trimmed.contains(">=") || trimmed.contains("<=") {
            let terms = crate::advanced::parse_query(trimmed);
            if !terms.is_empty() {
                return crate::advanced::matches_terms(track, &terms);
            }
        }
    }
    track.matches(trimmed)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3])
            && let Ok(value) = u8::from_str_radix(hex, 16)
        {
            out.push(value);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn resolve_playlist_path(entry: &str, base: &Path) -> PathBuf {
    let entry = entry.trim();
    let raw = if let Some(rest) = entry.strip_prefix("file://") {
        rest.strip_prefix("localhost").unwrap_or(rest)
    } else {
        entry
    };
    let decoded = percent_decode(raw);
    let path = Path::new(&decoded);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn xspf_title(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let head_end = lower.find("<tracklist").unwrap_or(lower.len());
    let head = &text[..head_end];
    let head_lower = &lower[..head_end];
    let start = head_lower.find("<title>")? + "<title>".len();
    let stop = head_lower[start..].find("</title>")? + start;
    let title = head[start..stop].trim();
    (!title.is_empty()).then(|| title.to_string())
}

fn safe_file_stem(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim();
    if trimmed.is_empty() {
        "playlist".to_string()
    } else {
        trimmed.to_string()
    }
}

fn op_label(op: &EditOp) -> &'static str {
    match op {
        EditOp::FadeIn { .. } => "Fade In",
        EditOp::FadeOut { .. } => "Fade Out",
        EditOp::Normalize { .. } => "Normalize",
        EditOp::Reverse => "Reverse",
        EditOp::Trim { .. } => "Trim",
        EditOp::Gain { .. } => "Gain",
        EditOp::Silence { .. } => "Silence",
    }
}

impl NavSelection {
    fn from_view(view: View, name: &str) -> Self {
        match view {
            View::Artists => NavSelection::Artist(name.to_string()),
            View::Albums => NavSelection::Album(name.to_string()),
            View::Genres => NavSelection::Genre(name.to_string()),
            _ => NavSelection::None,
        }
    }
}

const CLASSIC_WIDTH: f32 = 275.0;
const EQ_LABELS: [&str; 10] = [
    "60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K",
];

#[derive(Clone, Copy)]
enum ClassicIcon {
    Prev,
    Play,
    Pause,
    Stop,
    Next,
}

fn classic_shaded(ui: &egui::Ui, id: &str) -> bool {
    ui.data_mut(|d| {
        d.get_persisted(egui::Id::unique(format!("classic-shade-{id}")))
            .unwrap_or(false)
    })
}

/// Dark navy Winamp 2.x title bar with 1px bevel and tiny square
/// minimize / shade / close buttons. Returns `(shade_clicked, close_clicked)`.
fn classic_titlebar(
    ui: &mut egui::Ui,
    colors: ClassicColors,
    title: &str,
    id: &str,
) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(CLASSIC_WIDTH, 15.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.titlebar);
    draw_bevel(&painter, rect, colors, true);
    painter.text(
        rect.left_top() + egui::vec2(4.0, 7.5),
        Align2::LEFT_CENTER,
        title,
        FontId::new(9.0, FontFamily::Monospace),
        colors.titlebar_text,
    );
    let mut shade = false;
    let mut close = false;
    for (i, (glyph, tip)) in [("_", "Minimize"), ("▤", "Shade"), ("✕", "Close")]
        .iter()
        .enumerate()
    {
        let btn = Rect::from_min_size(
            egui::pos2(rect.right() - 35.0 + i as f32 * 11.0, rect.top() + 2.5),
            Vec2::splat(10.0),
        );
        let resp = ui
            .interact(
                btn,
                egui::Id::unique(format!("classic-tb-{id}-{i}")),
                egui::Sense::click(),
            )
            .on_hover_text(*tip);
        let fill = if resp.is_pointer_button_down_on() {
            colors.panel
        } else {
            colors.chrome
        };
        painter.rect_filled(btn, 0.0, fill);
        draw_bevel(&painter, btn, colors, true);
        painter.text(
            btn.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::new(8.0, FontFamily::Proportional),
            colors.text,
        );
        if resp.clicked() {
            if i == 1 {
                shade = true;
            } else {
                close = true;
            }
        }
    }
    (shade, close)
}

fn classic_button(
    ui: &mut egui::Ui,
    colors: ClassicColors,
    label: &str,
    size: Vec2,
    active: bool,
    tooltip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);
    let pressed = active || resp.is_pointer_button_down_on();
    let fill = if pressed { colors.panel } else { colors.chrome };
    painter.rect_filled(rect, 0.0, fill);
    draw_bevel(&painter, rect, colors, !pressed);
    let fg = if active { colors.lcd_fg } else { colors.text };
    let text_x = if active {
        rect.left() + 6.0
    } else {
        rect.center().x
    };
    if active {
        let led = Rect::from_min_size(rect.left_top() + egui::vec2(2.5, 3.5), Vec2::splat(3.0));
        painter.rect_filled(led, 0.0, colors.selection);
    }
    painter.text(
        egui::pos2(text_x, rect.center().y),
        Align2::CENTER_CENTER,
        label,
        FontId::new(9.0, FontFamily::Proportional),
        fg,
    );
    resp.on_hover_text(tooltip).clicked()
}

fn classic_transport_button(
    ui: &mut egui::Ui,
    colors: ClassicColors,
    icon: ClassicIcon,
    size: Vec2,
    active: bool,
    tooltip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);
    let pressed = active || resp.is_pointer_button_down_on();
    painter.rect_filled(
        rect,
        0.0,
        if pressed { colors.panel } else { colors.chrome },
    );
    draw_bevel(&painter, rect, colors, !pressed);
    let fg = if active { colors.lcd_fg } else { colors.text };
    let c = rect.center();
    let h = rect.height() * 0.40;
    let w = h * 0.72;
    let tri = |pts: Vec<Pos2>| {
        painter.add(Shape::convex_polygon(pts, fg, Stroke::NONE));
    };
    match icon {
        ClassicIcon::Play => tri(vec![
            egui::pos2(c.x - w * 0.45, c.y - h),
            egui::pos2(c.x - w * 0.45, c.y + h),
            egui::pos2(c.x + w * 0.9, c.y),
        ]),
        ClassicIcon::Pause => {
            for dx in [-h * 0.55, h * 0.20] {
                painter.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(c.x + dx, c.y - h),
                        Vec2::new(h * 0.32, h * 2.0),
                    ),
                    0.0,
                    fg,
                );
            }
        }
        ClassicIcon::Stop => {
            painter.rect_filled(Rect::from_center_size(c, Vec2::splat(h * 1.6)), 0.0, fg);
        }
        ClassicIcon::Prev => {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(c.x - h * 1.05, c.y - h),
                    Vec2::new(h * 0.25, h * 2.0),
                ),
                0.0,
                fg,
            );
            for dx in [-h * 0.55, h * 0.20] {
                tri(vec![
                    egui::pos2(c.x + dx + w * 0.85, c.y - h),
                    egui::pos2(c.x + dx + w * 0.85, c.y + h),
                    egui::pos2(c.x + dx, c.y),
                ]);
            }
        }
        ClassicIcon::Next => {
            for dx in [-h * 0.65, h * 0.05] {
                tri(vec![
                    egui::pos2(c.x + dx, c.y - h),
                    egui::pos2(c.x + dx, c.y + h),
                    egui::pos2(c.x + dx + w * 0.85, c.y),
                ]);
            }
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(c.x + h * 0.95, c.y - h),
                    Vec2::new(h * 0.25, h * 2.0),
                ),
                0.0,
                fg,
            );
        }
    }
    resp.on_hover_text(tooltip).clicked()
}

fn classic_lcd_rect(ui: &mut egui::Ui, colors: ClassicColors, size: Vec2) -> Rect {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.lcd_bg);
    draw_bevel(&painter, rect, colors, false);
    rect
}

/// Seven-segment LCD digits (`MM:SS`) with dim unlit segments.
fn paint_seven_segment(painter: &Painter, rect: Rect, text: &str, on: Color32, off: Color32) {
    const SEGMENTS: [[bool; 7]; 10] = [
        [true, true, true, true, true, true, false],
        [false, true, true, false, false, false, false],
        [true, true, false, true, true, false, true],
        [true, true, true, true, false, false, true],
        [false, true, true, false, false, true, true],
        [true, false, true, true, false, true, true],
        [true, false, true, true, true, true, true],
        [true, true, true, false, false, false, false],
        [true, true, true, true, true, true, true],
        [true, true, true, true, false, true, true],
    ];
    let digit_w = rect.height() * 0.50;
    let digit_h = rect.height() - 4.0;
    let gap = 2.0;
    let step = digit_w + gap;
    let colon_w = gap * 2.5;
    let total_w = 4.0 * digit_w + 3.0 * gap + colon_w;
    let mut x = rect.left() + (rect.width() - total_w) / 2.0;
    let top = rect.top() + 2.0;
    let t = digit_w * 0.24;
    let inset = t * 0.5;
    let poly = |pts: Vec<Pos2>, lit: bool| {
        painter.add(Shape::convex_polygon(
            pts,
            if lit { on } else { off },
            Stroke::NONE,
        ));
    };
    for ch in text.chars() {
        if ch == ':' {
            let cx = x + colon_w * 0.5;
            painter.circle_filled(egui::pos2(cx, top + digit_h * 0.32), t * 0.60, on);
            painter.circle_filled(egui::pos2(cx, top + digit_h * 0.72), t * 0.60, on);
            x += colon_w;
            continue;
        }
        let d = ch.to_digit(10).unwrap_or(0) as usize;
        let lit = SEGMENTS[d];
        let l = x;
        let r = x + digit_w;
        let m = top + digit_h * 0.5;
        let b = top + digit_h;
        // a top, d bottom, g middle (chamfered horizontal bars)
        poly(
            vec![
                egui::pos2(l + inset, top),
                egui::pos2(r - inset, top),
                egui::pos2(r - t, top + t),
                egui::pos2(l + t, top + t),
            ],
            lit[0],
        );
        poly(
            vec![
                egui::pos2(l + t, b - t),
                egui::pos2(r - t, b - t),
                egui::pos2(r - inset, b),
                egui::pos2(l + inset, b),
            ],
            lit[3],
        );
        poly(
            vec![
                egui::pos2(l + inset, m - t * 0.5),
                egui::pos2(r - inset, m - t * 0.5),
                egui::pos2(r - t, m + t * 0.5),
                egui::pos2(l + t, m + t * 0.5),
            ],
            lit[6],
        );
        // f top-left, b top-right, e bottom-left, c bottom-right
        poly(
            vec![
                egui::pos2(l, top + inset),
                egui::pos2(l + t, top + t),
                egui::pos2(l + t, m - t),
                egui::pos2(l, m - inset),
            ],
            lit[5],
        );
        poly(
            vec![
                egui::pos2(r, top + inset),
                egui::pos2(r, m - inset),
                egui::pos2(r - t, m - t),
                egui::pos2(r - t, top + t),
            ],
            lit[1],
        );
        poly(
            vec![
                egui::pos2(l, m + inset),
                egui::pos2(l + t, m + t),
                egui::pos2(l + t, b - t),
                egui::pos2(l, b - inset),
            ],
            lit[4],
        );
        poly(
            vec![
                egui::pos2(r, m + inset),
                egui::pos2(r - t, m + t),
                egui::pos2(r - t, b - t),
                egui::pos2(r, b - inset),
            ],
            lit[2],
        );
        x += step;
    }
}

fn classic_h_slider(
    ui: &mut egui::Ui,
    colors: ClassicColors,
    value: &mut f32,
    min: f32,
    max: f32,
    width: f32,
    origin: Option<f32>,
    ticks: usize,
    tooltip: &str,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width, 10.0), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.panel);
    draw_bevel(&painter, rect, colors, false);
    let track = rect.shrink(2.0);
    let norm = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let zero = origin
        .map(|o| ((o - min) / (max - min)).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    let x = track.left() + norm * track.width();
    let x0 = track.left() + zero * track.width();
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(x0.min(x), track.top()),
            egui::pos2(x0.max(x), track.bottom()),
        ),
        0.0,
        colors.selection,
    );
    for i in 1..ticks {
        let tx = track.left() + i as f32 / ticks as f32 * track.width();
        painter.line_segment(
            [
                egui::pos2(tx, rect.top() + 1.0),
                egui::pos2(tx, rect.bottom() - 1.0),
            ],
            Stroke::new(1.0, colors.bevel_dark),
        );
    }
    let thumb = Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(8.0, 12.0));
    painter.rect_filled(thumb, 0.0, colors.chrome);
    draw_bevel(&painter, thumb, colors, true);
    let mut changed = false;
    let pointer = if resp.dragged() || resp.clicked() {
        resp.interact_pointer_pos()
    } else {
        None
    };
    if let Some(pos) = pointer {
        let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let next = min + t * (max - min);
        if (next - *value).abs() > 0.0001 {
            *value = next;
            changed = true;
        }
    }
    resp.on_hover_text(tooltip);
    changed
}

fn classic_v_slider(
    ui: &mut egui::Ui,
    colors: ClassicColors,
    value: &mut f32,
    min: f32,
    max: f32,
    width: f32,
    height: f32,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.panel);
    draw_bevel(&painter, rect, colors, false);
    let track = rect.shrink(2.0);
    let norm = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let y = track.bottom() - norm * track.height();
    let zero = track.bottom() - 0.5 * track.height();
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(track.left(), y),
            egui::pos2(track.right(), zero.max(y)),
        ),
        0.0,
        colors.selection,
    );
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(track.left(), zero.min(y)),
            egui::pos2(track.right(), zero),
        ),
        0.0,
        colors.selection,
    );
    for i in 1..8 {
        let ty = track.top() + i as f32 / 8.0 * track.height();
        painter.line_segment(
            [
                egui::pos2(rect.left() + 1.0, ty),
                egui::pos2(rect.right() - 1.0, ty),
            ],
            Stroke::new(1.0, colors.bevel_dark),
        );
    }
    let thumb = Rect::from_center_size(egui::pos2(rect.center().x, y), Vec2::new(width + 2.0, 6.0));
    painter.rect_filled(thumb, 0.0, colors.chrome);
    draw_bevel(&painter, thumb, colors, true);
    let mut changed = false;
    let pointer = if resp.dragged() || resp.clicked() {
        resp.interact_pointer_pos()
    } else {
        None
    };
    if let Some(pos) = pointer {
        let t = ((track.bottom() - pos.y) / track.height()).clamp(0.0, 1.0);
        let next = min + t * (max - min);
        if (next - *value).abs() > 0.0001 {
            *value = next;
            changed = true;
        }
    }
    resp.on_hover_text(format!("{:+.1} dB", *value));
    changed
}

fn shuffle_in_place(items: &mut [String]) {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut seed = crate::library::now_secs();
    for i in (1..items.len()).rev() {
        let mut h = DefaultHasher::new();
        seed.hash(&mut h);
        seed = h.finish();
        let j = (seed as usize) % (i + 1);
        items.swap(i, j);
    }
}

impl eframe::App for SoundGiraffeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(rect) = ui.ctx().input(|i| i.viewport().inner_rect) {
            let w = rect.width().round().max(1.0) as u32;
            let h = rect.height().round().max(1.0) as u32;
            if w != self.settings.window_w || h != self.settings.window_h {
                self.settings.window_w = w;
                self.settings.window_h = h;
                self.persist_settings();
            }
        }
        let session_before = self.session_key();
        let theme_pref = preference_from_str(&self.settings.theme);
        if self.is_winamp() {
            apply_theme(
                &ctx,
                ThemePreference::Light,
                self.system_theme,
                self.current_skin(),
            );
        } else {
            apply_theme(&ctx, theme_pref, self.system_theme, Skin::Modern);
        }
        let skin = self.current_skin();
        if skin.is_classic() {
            if self.skin_pack.source.as_os_str().is_empty()
                && matches!(
                    self.skin_name.as_str(),
                    "chrome"
                        | "winamp-classic"
                        | "winamp-90s"
                        | "winamp-midnight"
                        | "xmms"
                        | "audacity"
                )
            {
                self.skin_pack = SkinPack::builtin(classic_palette(skin));
            }
            let visuals = if skin == Skin::Chrome && self.skin_pack.source.as_os_str().is_empty() {
                crate::skins::visuals_for_pack(&self.skin_pack)
            } else {
                classic_visuals(&self.skin_pack.palette)
            };
            ctx.set_visuals_of(
                if visuals.dark_mode {
                    Theme::Dark
                } else {
                    Theme::Light
                },
                visuals,
            );
        }
        ui.set_style(ctx.global_style());
        self.hotkeys(&ctx);
        if let Some(deadline) = self.sleep_until
            && std::time::Instant::now() >= deadline
        {
            self.gapless_next = None;
            self.audio.stop();
            self.sleep_until = None;
            self.save_sleep_timer();
            self.status = "Sleep timer stopped playback".to_string();
        }
        if self.auto_rescan
            && self.last_scan_check.elapsed() > Duration::from_secs(30)
            && self.audio.status() != PlaybackStatus::Playing
        {
            self.last_scan_check = std::time::Instant::now();
            if !self.settings.music_folders.is_empty()
                && self.library.lock().unwrap().folders.is_empty()
            {
                let folders = self.settings.music_folders.clone();
                self.scan(folders);
            }
        }
        let playback_finished = self.audio.poll();
        let playback_boundary = self.audio.take_playback_ended();
        if playback_finished {
            self.gapless_next = None;
            match self.repeat {
                RepeatMode::One => {
                    if let Some(id) = self.queue.get(self.queue_pos).cloned() {
                        self.play_id(&id);
                    }
                }
                _ => self.next_track(),
            }
        } else if playback_boundary && self.gapless_next.is_some() {
            self.advance_gapless();
        }
        if self.loop_region.enabled
            && self.loop_region.end_ms > self.loop_region.start_ms
            && self.audio.status() == PlaybackStatus::Playing
            && self.audio.position().as_millis() as u64 >= self.loop_region.end_ms
        {
            let _ = self
                .audio
                .seek(Duration::from_millis(self.loop_region.start_ms));
        }
        self.poll_web();
        if self.lastfm_flush_check.elapsed() >= Duration::from_secs(60) {
            self.lastfm_flush_check = std::time::Instant::now();
            if self.lastfm_ready() && !self.lastfm_queue.is_empty() && !self.lastfm_flush_active {
                self.spawn_lastfm_queue_flush();
            }
        }
        if self.dirty {
            self.dirty = false;
            self.persist_library();
        }
        let live_stream_title = self.audio.stream_title();
        let station_name = self.current_station.as_ref().map(|s| s.name.clone());
        {
            let mut np = self.now_playing.lock().unwrap();
            np.position_ms = self.audio.position().as_millis() as u64;
            np.playing = self.audio.status() == PlaybackStatus::Playing;
            if np.source == "radio"
                && let Some(title) = live_stream_title
                && !title.trim().is_empty()
                && np.title != title
            {
                np.title = title;
                if let Some(station) = station_name {
                    np.artist = station;
                }
            }
        }
        self.maybe_scrobble();
        ctx.request_repaint_after(Duration::from_millis(250));
        self.header(ui);
        if !self.is_winamp() {
            self.sidebar(ui);
        }
        self.main_panel(ui);
        if !self.is_winamp() {
            self.bottom_bar(ui);
        }
        self.dialogs(&ctx);
        if self.session_key() != session_before {
            self.save_session();
        }
        let _ = preference_to_str(theme_pref);
    }

    fn on_exit(&mut self) {
        self.stop_sync_server();
        self.save_session();
        self.save_sleep_timer();
        self.save_party_state();
        self.save_lastfm_queue();
        let _ = self.settings.save(&crate::settings::path_from_env());
        let _ = self.library.lock().unwrap().save(&Library::path());
        let _ = self.radio.lock().unwrap().save(&RadioLibrary::path());
    }
}
