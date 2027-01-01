//! Playback engine backed by `rodio`/`cpal` (ALSA, CoreAudio, WASAPI).
//!
//! One source plays at a time, plus an optional outgoing source fading out
//! during a crossfade. Local files and web-radio streams share one decoder
//! type via a `Read + Seek` adapter; the GUI polls [`AudioEngine::poll`] each
//! frame to advance the queue when a track ends.

use crate::dsp::{Analyser, MixerConfig, MixerSource};
use crate::fx::{FxChain, FxConfig, FxMeters};
use crate::replaygain::gain_linear;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MIN_ICY_METAINT: usize = 1;
const MAX_ICY_METAINT: usize = 65_536;
const MAX_ICY_METADATA_BYTES: usize = 4096 * 16;

/// Outgoing track kept alive so its player and output stream overlap the new
/// track until the fade-out completes.
struct FadingOut {
    // Kept alive for its Drop; dropping it would stop the outgoing stream.
    _sink: MixerDeviceSink,
    player: Player,
    started: Instant,
    duration: Duration,
}

/// Metadata for a source appended to the live `Player` queue ahead of time.
struct PendingTrack {
    source: MediaSource,
    duration: Option<Duration>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaSource {
    File(String),
    Stream(String),
}

impl MediaSource {
    pub fn label(&self) -> &str {
        match self {
            MediaSource::File(s) | MediaSource::Stream(s) => s,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Stopped,
    Playing,
    Paused,
}

pub struct AudioEngine {
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    outgoing: Option<FadingOut>,
    current: Option<MediaSource>,
    status: PlaybackStatus,
    volume: f32,
    duration: Option<Duration>,
    finished: bool,
    error: Option<String>,
    mixer: MixerConfig,
    analyser: Analyser,
    fx: FxConfig,
    fx_meters: Arc<FxMeters>,
    stream_title: Arc<Mutex<Option<String>>>,
    replaygain_gain_db: f32,
    gapless: bool,
    gapless_queued: usize,
    pending_tracks: VecDeque<PendingTrack>,
    playback_ended: bool,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            sink: None,
            player: None,
            outgoing: None,
            current: None,
            status: PlaybackStatus::Stopped,
            volume: 0.75,
            duration: None,
            finished: false,
            error: None,
            mixer: MixerConfig::default(),
            analyser: Analyser::new(),
            fx: FxConfig::default(),
            fx_meters: Arc::new(FxMeters::new()),
            stream_title: Arc::new(Mutex::new(None)),
            replaygain_gain_db: 0.0,
            gapless: true,
            gapless_queued: 0,
            pending_tracks: VecDeque::new(),
            playback_ended: false,
        }
    }

    fn open_device() -> Result<MixerDeviceSink, String> {
        let mut sink = DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("no audio output device: {e}"))?;
        sink.log_on_drop(false);
        Ok(sink)
    }

    fn play_inner(&mut self, source: MediaSource, crossfade: bool) -> Result<(), String> {
        let (decoder, duration) = decode_source(&source, Arc::clone(&self.stream_title))?;

        let sink = Self::open_device()?;
        let player = Player::connect_new(&sink.mixer());
        player.set_volume(self.effective_volume());
        let mixer_source = MixerSource::new(decoder, &self.mixer, self.analyser.clone());
        let fx_chain = FxChain::with_meters(mixer_source, &self.fx, (*self.fx_meters).clone());
        player.append(fx_chain);
        player.play();

        let can_crossfade = crossfade
            && self.mixer.crossfade_secs > 0
            && self.status == PlaybackStatus::Playing
            && self.sink.is_some()
            && self.player.is_some();
        if can_crossfade {
            let old_sink = self.sink.replace(sink).expect("sink present");
            let old_player = self.player.replace(player).expect("player present");
            self.outgoing = Some(FadingOut {
                _sink: old_sink,
                player: old_player,
                started: Instant::now(),
                duration: Duration::from_secs(u64::from(self.mixer.crossfade_secs)),
            });
        } else {
            self.stop_playback();
            self.sink = Some(sink);
            self.player = Some(player);
        }
        self.pending_tracks.clear();
        self.gapless_queued = 0;
        self.playback_ended = false;
        self.current = Some(source);
        self.status = PlaybackStatus::Playing;
        self.duration = duration;
        Ok(())
    }

    pub fn play(&mut self, source: MediaSource) -> Result<(), String> {
        self.finished = false;
        self.stream_title = Arc::new(Mutex::new(None));
        let result = self.play_inner(source, true);
        match &result {
            Ok(()) => self.error = None,
            Err(e) => self.error = Some(e.clone()),
        }
        result
    }

    pub fn pause(&mut self) {
        if let Some(player) = &self.player {
            player.pause();
            self.status = PlaybackStatus::Paused;
        }
        if let Some(fade) = &self.outgoing {
            fade.player.pause();
        }
    }

    pub fn resume(&mut self) {
        if let Some(player) = &self.player {
            player.play();
            self.status = PlaybackStatus::Playing;
        }
        if let Some(fade) = &self.outgoing {
            fade.player.play();
        }
    }

    pub fn toggle_pause(&mut self) {
        match self.status {
            PlaybackStatus::Playing => self.pause(),
            PlaybackStatus::Paused => self.resume(),
            PlaybackStatus::Stopped => {}
        }
    }

    fn stop_playback(&mut self) {
        if let Some(player) = &self.player {
            player.clear();
            player.pause();
        }
        self.outgoing = None;
        self.current = None;
        self.status = PlaybackStatus::Stopped;
        self.duration = None;
        self.pending_tracks.clear();
        self.gapless_queued = 0;
        self.playback_ended = false;
    }

    pub fn stop(&mut self) {
        self.stop_playback();
        self.stream_title = Arc::new(Mutex::new(None));
    }

    pub fn stream_title(&self) -> Option<String> {
        self.stream_title.lock().ok().and_then(|slot| slot.clone())
    }

    pub fn seek(&mut self, pos: Duration) -> Result<(), String> {
        let player = self.player.as_ref().ok_or("no audio device")?;
        player.try_seek(pos).map_err(|e| e.to_string())
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.apply_volume();
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Sets the per-track ReplayGain gain in dB, clamped to ±24 dB, and applies
    /// it together with the user volume to the active player.
    pub fn set_replaygain_gain_db(&mut self, gain_db: f32) {
        self.replaygain_gain_db = if gain_db.is_finite() {
            gain_db.clamp(
                -crate::replaygain::GAIN_LIMIT_DB,
                crate::replaygain::GAIN_LIMIT_DB,
            )
        } else {
            0.0
        };
        self.apply_volume();
    }

    pub fn replaygain_gain_db(&self) -> f32 {
        self.replaygain_gain_db
    }

    pub fn replaygain_gain_linear(&self) -> f32 {
        gain_linear(self.replaygain_gain_db)
    }

    /// Enables or disables gapless playback. When enabled, the caller can
    /// pre-queue the next track with [`AudioEngine::append_gapless`] so rodio
    /// advances directly on the existing output device instead of the app
    /// restarting playback with [`AudioEngine::play`] at the track boundary.
    /// [`AudioEngine::poll`] still returns `true` only when the whole player is
    /// empty; [`AudioEngine::take_playback_ended`] reports individual track
    /// boundaries.
    pub fn set_gapless(&mut self, enabled: bool) {
        self.gapless = enabled;
    }

    pub fn gapless_enabled(&self) -> bool {
        self.gapless
    }

    /// Appends a decoded source to the active player's queue so it begins
    /// sample-consecutively after the current source, using the same mixer and
    /// FX chain. Fails when there is no active player.
    pub fn append_gapless(&mut self, source: MediaSource) -> Result<(), String> {
        let result = self.append_gapless_inner(source);
        match &result {
            Ok(()) => self.error = None,
            Err(e) => self.error = Some(e.clone()),
        }
        result
    }

    fn append_gapless_inner(&mut self, source: MediaSource) -> Result<(), String> {
        if self.status == PlaybackStatus::Stopped || self.player.is_none() {
            return Err("no active player".to_string());
        }
        let (decoder, duration) = decode_source(&source, Arc::clone(&self.stream_title))?;
        let mixer_source = MixerSource::new(decoder, &self.mixer, self.analyser.clone());
        let fx_chain = FxChain::with_meters(mixer_source, &self.fx, (*self.fx_meters).clone());
        let player = self
            .player
            .as_ref()
            .ok_or_else(|| "no active player".to_string())?;
        player.append(fx_chain);
        self.pending_tracks
            .push_back(PendingTrack { source, duration });
        self.gapless_queued += 1;
        Ok(())
    }

    /// Number of pre-queued tracks still waiting behind the current source.
    pub fn gapless_pending(&self) -> usize {
        let live = self
            .player
            .as_ref()
            .map(|player| player.len().saturating_sub(1))
            .unwrap_or(0);
        self.gapless_queued.min(live)
    }

    pub fn status(&self) -> PlaybackStatus {
        self.status
    }

    pub fn current(&self) -> Option<&MediaSource> {
        self.current.as_ref()
    }

    pub fn position(&self) -> Duration {
        self.player
            .as_ref()
            .map(|p| p.get_pos())
            .unwrap_or_default()
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn is_empty(&self) -> bool {
        self.player.as_ref().is_none_or(|p| p.empty())
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn analyser(&self) -> &Analyser {
        &self.analyser
    }

    pub fn set_mixer(&mut self, mixer: MixerConfig) {
        self.mixer = mixer;
        let restart = match self.status {
            PlaybackStatus::Playing | PlaybackStatus::Paused => self.current.clone(),
            PlaybackStatus::Stopped => None,
        };
        if let Some(source) = restart {
            let pos = self.position();
            let was_paused = self.status == PlaybackStatus::Paused;
            match self.play_inner(source, false) {
                Ok(()) => {
                    if !pos.is_zero()
                        && let Err(e) = self.seek(pos)
                    {
                        self.error = Some(format!("mixer update seek: {e}"));
                    }
                    if was_paused {
                        self.pause();
                    }
                }
                Err(e) => self.error = Some(format!("mixer update: {e}")),
            }
        }
        self.apply_volume();
    }

    pub fn mixer(&self) -> &MixerConfig {
        &self.mixer
    }

    pub fn set_fx(&mut self, fx: FxConfig) {
        self.fx = fx;
        self.fx_meters.reset();
        let restart = match self.status {
            PlaybackStatus::Playing | PlaybackStatus::Paused => self.current.clone(),
            PlaybackStatus::Stopped => None,
        };
        if let Some(source) = restart {
            let pos = self.position();
            let was_paused = self.status == PlaybackStatus::Paused;
            match self.play_inner(source, false) {
                Ok(()) => {
                    if !pos.is_zero()
                        && let Err(e) = self.seek(pos)
                    {
                        self.error = Some(format!("fx update seek: {e}"));
                    }
                    if was_paused {
                        self.pause();
                    }
                }
                Err(e) => self.error = Some(format!("fx update: {e}")),
            }
        }
        self.apply_volume();
    }

    pub fn fx(&self) -> &FxConfig {
        &self.fx
    }

    pub fn fx_meters(&self) -> Arc<FxMeters> {
        Arc::clone(&self.fx_meters)
    }

    fn effective_volume(&self) -> f32 {
        self.volume * gain_linear(self.replaygain_gain_db)
    }

    fn apply_volume(&mut self) {
        let effective = self.effective_volume();
        if let Some(player) = &self.player {
            player.set_volume(effective);
        }
        self.update_outgoing();
    }

    fn update_outgoing(&mut self) {
        let finished = self
            .outgoing
            .as_ref()
            .is_some_and(|fade| fade.started.elapsed() >= fade.duration);
        if finished {
            self.outgoing = None;
            return;
        }
        if let Some(fade) = &self.outgoing {
            let remaining =
                1.0 - fade.started.elapsed().as_secs_f32() / fade.duration.as_secs_f32();
            fade.player
                .set_volume(self.effective_volume() * remaining.clamp(0.0, 1.0));
        }
    }

    fn sync_gapless_progress(&mut self) {
        if self.status == PlaybackStatus::Stopped {
            return;
        }
        let Some(player_len) = self.player.as_ref().map(Player::len) else {
            self.gapless_queued = 0;
            self.pending_tracks.clear();
            return;
        };
        let actual_pending = player_len.saturating_sub(1);
        if actual_pending < self.gapless_queued {
            let ended = self.gapless_queued - actual_pending;
            for _ in 0..ended {
                if let Some(next) = self.pending_tracks.pop_front() {
                    self.current = Some(next.source);
                    self.duration = next.duration;
                }
            }
            self.gapless_queued = actual_pending;
            self.playback_ended = true;
        } else if actual_pending > self.gapless_queued {
            self.gapless_queued = actual_pending;
        }
    }

    /// Called once per GUI frame; advances the outgoing fade, updates gapless
    /// track metadata and reports whether the whole player became empty.
    pub fn poll(&mut self) -> bool {
        self.update_outgoing();
        self.sync_gapless_progress();
        if self.status == PlaybackStatus::Playing && self.is_empty() {
            self.status = PlaybackStatus::Stopped;
            self.finished = true;
            self.playback_ended = true;
            true
        } else {
            false
        }
    }

    pub fn take_finished(&mut self) -> bool {
        std::mem::take(&mut self.finished)
    }

    /// Reports whether one or more track boundaries (gapless advance or final
    /// end of playback) occurred since the last call.
    pub fn take_playback_ended(&mut self) -> bool {
        std::mem::take(&mut self.playback_ended)
    }
}

/// Mutex-wrapped reader so `rodio::Decoder` gets `Read + Send + Sync` while
/// still reading live HTTP radio streams incrementally.
struct SyncReader(std::sync::Mutex<Box<dyn Read + Send>>);

impl Read for SyncReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?
            .read(buf)
    }
}

/// `Read + Seek` adapter for both files and live HTTP streams. Continuous radio
/// streams cannot seek backwards; reporting the current position and rejecting
/// other offsets satisfies symphonia's decoder interface without buffering.
struct StreamReader {
    inner: SyncReader,
    pos: u64,
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        match style {
            SeekFrom::Current(0) => Ok(self.pos),
            SeekFrom::Start(p) if p == self.pos => Ok(self.pos),
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "stream is not seekable",
            )),
        }
    }
}

fn decode_source(
    source: &MediaSource,
    stream_title: Arc<Mutex<Option<String>>>,
) -> Result<(Decoder<BufReader<StreamReader>>, Option<Duration>), String> {
    let reader = match source {
        MediaSource::File(path) => {
            let file = File::open(Path::new(path))
                .map_err(|e| format!("{}: {e}", Path::new(path).display()))?;
            StreamReader {
                inner: SyncReader(std::sync::Mutex::new(Box::new(file))),
                pos: 0,
            }
        }
        MediaSource::Stream(url) => open_stream(url, stream_title)?,
    };
    let decoder = Decoder::new(BufReader::new(reader))
        .map_err(|e| format!("{}: cannot decode: {e}", source.label()))?;
    let duration = decoder.total_duration();
    Ok((decoder, duration))
}

fn resolve_stream_url(url: &str) -> Result<String, String> {
    let lower = url.to_ascii_lowercase();
    if !lower.contains(".m3u8") && !lower.contains(".pls") {
        return Ok(url.to_string());
    }
    let body = fetch_bounded(url, 256 * 1024)?;
    for line in body.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let resolved = if line.starts_with("http://") || line.starts_with("https://") {
            line.to_string()
        } else {
            let base = url.rsplit_once('/').map(|(b, _)| b).unwrap_or(url);
            format!("{base}/{line}")
        };
        return Ok(resolved);
    }
    Err("playlist contains no stream URL".to_string())
}

/// Strips ICY inline metadata blocks from a stream and records the latest
/// `StreamTitle` in the shared slot.
pub struct IcyMetadataReader<R: Read> {
    inner: R,
    metaint: usize,
    audio_remaining: usize,
    stream_title: Arc<Mutex<Option<String>>>,
    eof: bool,
}

impl<R: Read> IcyMetadataReader<R> {
    pub fn new(inner: R, metaint: usize, stream_title: Arc<Mutex<Option<String>>>) -> Self {
        let metaint = metaint.clamp(MIN_ICY_METAINT, MAX_ICY_METAINT);
        Self {
            inner,
            metaint,
            audio_remaining: metaint,
            stream_title,
            eof: false,
        }
    }

    fn consume_metadata(&mut self) -> io::Result<()> {
        let mut length_byte = [0u8; 1];
        if read_up_to(&mut self.inner, &mut length_byte)? == 0 {
            self.eof = true;
            return Ok(());
        }
        let length = (usize::from(length_byte[0]) * 16).min(MAX_ICY_METADATA_BYTES);
        if length == 0 {
            return Ok(());
        }
        let mut metadata = vec![0u8; length];
        let got = read_up_to(&mut self.inner, &mut metadata)?;
        if got < length {
            self.eof = true;
        }
        if got == 0 {
            return Ok(());
        }
        metadata.truncate(got);
        if let Some(title) = parse_stream_title(&metadata)
            && let Ok(mut slot) = self.stream_title.lock()
        {
            *slot = Some(title);
        }
        Ok(())
    }
}

impl<R: Read> Read for IcyMetadataReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.eof {
            return Ok(0);
        }
        let limit = buf.len().min(self.audio_remaining);
        let n = self.inner.read(&mut buf[..limit])?;
        if n == 0 {
            self.eof = true;
            return Ok(0);
        }
        self.audio_remaining -= n;
        if self.audio_remaining == 0 {
            self.consume_metadata()?;
            self.audio_remaining = self.metaint;
        }
        Ok(n)
    }
}

fn read_up_to<R: Read>(reader: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

fn decode_icy_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&byte| byte as char).collect(),
    }
}

/// Extract `StreamTitle` from an ICY metadata block.
pub fn parse_stream_title(metadata: &[u8]) -> Option<String> {
    let cleaned: Vec<u8> = metadata.iter().copied().filter(|&b| b != 0).collect();
    let marker = b"StreamTitle=";
    let start = cleaned
        .windows(marker.len())
        .position(|window| window == marker)?;
    let rest = &cleaned[start + marker.len()..];
    let rest = rest.strip_prefix(b"'").unwrap_or(rest);
    let end = rest
        .windows(2)
        .position(|window| window == b"';")
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some(decode_icy_text(&rest[..end]))
}

fn open_stream(
    url: &str,
    stream_title: Arc<Mutex<Option<String>>>,
) -> Result<StreamReader, String> {
    let resolved = resolve_stream_url(url)?;
    let response = crate::web::agent()
        .get(&resolved)
        .header("Icy-MetaData", "1")
        .call()
        .map_err(|e| format!("{resolved}: {e}"))?;
    let metaint = response
        .headers()
        .get("icy-metaint")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|&value| (MIN_ICY_METAINT..=MAX_ICY_METAINT).contains(&value));
    let raw = response.into_body().into_reader();
    let reader: Box<dyn Read + Send> = match metaint {
        Some(metaint) => Box::new(IcyMetadataReader::new(raw, metaint, stream_title)),
        None => Box::new(raw),
    };
    Ok(StreamReader {
        inner: SyncReader(std::sync::Mutex::new(reader)),
        pos: 0,
    })
}

fn fetch_bounded(url: &str, limit: u64) -> Result<String, String> {
    let bytes = crate::web::get_bounded(url, limit)?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
