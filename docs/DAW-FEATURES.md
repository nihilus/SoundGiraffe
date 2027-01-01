# DAW-inspired features: implementation map and gaps

Source audit of the audio-workstation features on desktop and Android, inspired
by digital audio workstation workflows. The primary sources are `src/waveform.rs`, `src/fx.rs`, `src/recorder.rs`, `src/replaygain.rs`,
`src/undo.rs`, `src/dsp.rs`, `src/audio.rs`, `src/app.rs`, `src/main.rs`,
`src/mcp.rs`, and
`android/app/src/main/java/com/soundgiraffe/app/ui/screens/MixerConsoleScreen.kt`,
`android/app/src/main/java/com/soundgiraffe/app/ui/screens/WaveformScreen.kt` and
`android/app/src/main/java/com/soundgiraffe/app/MainActivity.kt`. Integration tests
in `tests/waveform.rs`, `tests/fx.rs`, `tests/recorder.rs`, `tests/replaygain.rs`,
`tests/undo.rs` and `tests/dsp.rs` were read to confirm the observed behaviour.
This document only describes what the code does; no source files were changed.

**Status** is **implemented** when the feature is live in the playback or UI path,
**library-only** when the Rust API or Kotlin composable exists but is not yet
connected to the running player or navigation, and **partial** when behaviour is
present but reduced or simulated. Desktop and Android are graded separately: a
feature wired on one platform can still be library-only or partial on the other.

## Feature map

| Feature | Where it lives | Status |
| --- | --- | --- |
| Peak-envelope analysis, loop regions, zoom/pixel↔time conversion, musical timecode, dBFS | `src/waveform.rs` (`WaveformPeaks`, `LoopRegion`, `analyze_samples`, `analyze_file`, `pixel_to_ms`, `ms_to_pixel`, `timecode`, `peak_dbfs`); desktop caller `src/app.rs` (`waveform_peaks`, `waveform_view`) | Implemented on desktop; Android waveform screen does not decode peaks |
| Desktop waveform timeline view: real peaks, zoom, ruler, playhead, click-to-seek, A–B loop | `src/app.rs` (`View::Waveform`, `waveform_peaks`, `waveform_view`, `update` loop enforcement) | Implemented |
| Android waveform timeline screen: zoom, ruler, playhead, click-to-seek, drag-to-pan, A–B loop | `android/.../ui/screens/WaveformScreen.kt` (`WaveformScreen`, `WaveformCanvas`, `peakAmplitude`, `waveformSeed`) | Partial (simulated peak bars; screen not in `MainActivity` navigation) |
| Post-FX chain: compressor, stereo ping-pong delay, Schroeder reverb, gain, pan, limiter, peak/RMS meters | `src/fx.rs` (`FxChain`, `FxConfig`, `FxMeters`, `FxState`, `brickwall`, `compressor_makeup_db`); `src/audio.rs` (`AudioEngine::play_inner`, `set_fx`, `fx_meters`); `src/app.rs` (`mixer_fx_view`, `fx_meter_bars`, `fx.json`) | Implemented on desktop; not wired in Android |
| 10-band EQ, preamp, balance, crossfade, normalization, FFT spectrum / oscilloscope | `src/dsp.rs` (`MixerSource`, `MixerConfig`, `Analyser`, `FftState`, `Biquad`, `NormFollower`) | Implemented on desktop |
| Mixer console with master strip, channel strips, gain/pan/mute/solo, segmented meters | `android/.../ui/screens/MixerConsoleScreen.kt` (`MixerConsoleScreen`, `ChannelStrip`, `VerticalFader`, `MeterBar`); reachable from `MainActivity.Destination.MIXER`; desktop master channel in `src/app.rs` (`mixer_fx_view`) | Partial (Android strip controls and meters are UI state only; EQ and bass boost reach `PlaybackService`; desktop has no per-track strips) |
| Bounded microphone capture and multi-format encoding (WAV/AU 16/24-bit PCM, FLAC, Ogg/MP3/AAC) | `src/recorder.rs` (`RecorderConfig`, `PcmBitDepth`, `RecordFormat`, `Recording`, `record_default_input`, `encode_audio_with_depth`, `write_audio_with_depth`, `encode_wav_compressed`, `encode_flac_data`, `encode_with_ffmpeg`); `src/app.rs` (`Dialog::Record`, `start_recording`, `finish_recording`) | Implemented on desktop (format, bit depth, sample rate and channels selectable; Ogg/MP3/AAC require `ffmpeg`); no Android or CLI UI |
| Loudness / ReplayGain analysis (report only) | `src/replaygain.rs` (`LoudnessReport`, `integrated_lufs`, `momentary_lufs`, `short_term_lufs`, `analyze_samples`, `analyze_file`), `src/main.rs` (`--analyze-loudness`), `src/mcp.rs` (`loudness_analyze`) | Implemented as CLI/MCP JSON report; no GUI panel, ReplayGain tag writing or automatic playback gain |
| Bounded undo/redo history | `src/undo.rs` (`UndoManager`, `UndoEntry`, `DEFAULT_LIMIT`); `src/app.rs` (`UndoManager<Library>`, `push_undo`, `undo_action`, `redo_action`, `↶ Edit` menu) | Implemented on desktop; no Android undo or hotkeys |
| Transport, progress seeking, repeat/shuffle, hotkeys | `src/app.rs` (`play_pause`, `next_track`, `prev_track`, `transport`, `progress_slider`, `classic_transport`, `hotkeys`), `src/audio.rs` (`AudioEngine`), [KEYBOARD-SHORTCUTS.md](KEYBOARD-SHORTCUTS.md) | Implemented |

---

## 1. Waveform timeline

### Rust core (`src/waveform.rs`)

- `WaveformPeaks` holds `sample_rate`, `channels`, `buckets: Vec<(f32, f32)>`
  (one `(min, max)` amplitude pair per horizontal bucket) and `duration_ms`.
  `compute_peaks` maps each finite sample to its nearest bucket centre and leaves
  empty buckets at `(0.0, 0.0)`; non-finite samples are skipped. `duration_ms`
  is computed from `samples.len() / channels.max(1)` with saturating arithmetic.
- `analyze_samples(samples, buckets, sample_rate)` builds an envelope from
  mono or interleaved `f32` samples, always returning at least one bucket even
  for empty input or `buckets == 0`.
- `analyze_file(path, buckets)` decodes any format supported by `rodio::Decoder`
  into interleaved `f32` samples and reduces them with `compute_peaks`. It
  rejects files above `MAX_FILE_BYTES` (128 MiB) and stops decoding after
  `MAX_TOTAL_SAMPLES` (16,000,000 samples), so a corrupt or oversized file
  cannot exhaust memory.
- `LoopRegion` is a half-open range `[start_ms, end_ms)` with an `enabled` flag:
  `contains(ms)` requires `enabled`, `end_ms > start_ms` and containment;
  `clamp(ms)` bounds `ms` independently of `enabled` and collapses degenerate
  or inverted ranges to `start_ms`; `duration_ms()` uses `saturating_sub`.
- `pixel_to_ms(x, width, zoom, scroll_ms, duration_ms)` and
  `ms_to_pixel(ms, width, zoom, scroll_ms, duration_ms)` are the click-to-seek
  and playhead-position conversions. `timeline_zoom` floors `zoom` at
  `MIN_ZOOM` (`0.001`) and falls back to `1.0` for non-finite or non-positive
  input; results are clamped to `[0, duration_ms]` and `[0, width]` respectively,
  and both return zero when `width <= 0.0 || duration_ms == 0`.
- `timecode(ms, sample_rate)` formats `bars:beats:ticks  MM:SS.mmm` at 120 BPM
  in 4/4 with 480 ticks per beat, 1-based bars/beats, falling back to 48 kHz
  when `sample_rate == 0`. `peak_dbfs(amplitude)` converts a linear amplitude
  to dBFS, flooring silence at −120 dBFS (`MIN_AMPLITUDE = 1e-6`).

### Desktop view (`src/app.rs`)

`View::Waveform` ("Waveform" in the sidebar) calls `waveform_peaks`, which caches
up to `WAVEFORM_CACHE_LIMIT = 4` results from `analyze_file(path,
WAVEFORM_BUCKETS)` with `WAVEFORM_BUCKETS = 6000`, keyed by track id and path.
`waveform_view` draws a `WAVEFORM_HEIGHT = 190` timeline with a
`RULER_HEIGHT = 22` ruler labelled with `timecode`, a centre line and
min/max peak bars from the decoded `WaveformPeaks`, a shaded A–B region with
edge lines, and a playhead positioned with `ms_to_pixel`. Zoom buttons select
`1x`, `2x`, `4x` or `8x` via a horizontal `egui::ScrollArea` canvas width.
Clicking or dragging on the canvas maps the pointer with `pixel_to_ms` and calls
`audio.seek`. `Set A`, `Set B`, `Loop A–B`, `Clear A–B` and A/B second sliders
edit `loop_region: LoopRegion`; `update` polls `audio.position()` and seeks back
to `loop_region.start_ms` when the position passes `end_ms` while enabled.
`peak_dbfs` formats the FX meter readings elsewhere in the app.

### Android screen (`android/.../ui/screens/WaveformScreen.kt`)

- `WaveformScreen(controller, repository, onBack)` shows the current title and
  status in `LcdPanel`, with `ZOOM_LEVELS = [1, 2, 4, 8]`, ruler tick spacing
  from `RULER_STEPS_SECONDS` (1 s to 1 h), `Zoom -` / `Zoom +` / level buttons
  and `Reset View`. `setZoom` keeps the viewport centre fixed when changing
  zoom; `visibleStartMs` and `visibleDurationMs` derive from `scrollOffsetPx`.
- `timeToX` / `xToTime` implement click-to-seek and playhead positioning. The
  canvas `pointerInput` uses `awaitEachGesture` with `WAVEFORM_CLICK_SLOP_DP =
  6f` to distinguish a click (seek to `startX`) from a drag: dragging near the
  playhead (`PLAYHEAD_GRAB_DP = 18f`) scrubs, otherwise it pans the scroll
  offset when zoomed. A `LaunchedEffect` follows the playhead by recentring the
  view when it leaves the viewport.
- `WaveformCanvas` draws a time ruler, played/unplayed peak bars with vertical
  gradients, blue A–B region shading and `A`/`B` markers, a playhead line with
  a triangular handle and position label, and the zoom factor.
- Transport row: `-5s`, `Play`/`Pause`, `+5s` (`SCRUB_STEP_MS = 5_000L`),
  `Set A`, `Set B`, `Clear Loop`. The loop watcher polls every
  `LOOP_WATCH_INTERVAL_MS = 100L` and calls `controller.seekTo(a)` when a valid
  `loopA < loopB` exists and `position >= b`. Loop markers reset on track
  change. `durationMs` falls back to the library duration when the player does
  not report one, and `seekTo` clamps to `[0, durationMs]`.

**Pending / honest limits:** on Android, `WaveformCanvas` does **not** decode
audio; its bar amplitudes come from `waveformSeed(mediaId, durationMs)` and
`peakAmplitude(seed, index, ratio)` — deterministic pseudo-random bars with a
sinusoidal envelope and beat modulation. `WaveformScreen` is not referenced by
`MainActivity`'s `Destination` enum or bottom navigation, so there is no route
to it in the shipped phone UI. On desktop, the waveform view covers one track
at a time (no multi-track timeline), and A–B looping is frame-polled in
`update` (around the 250 ms repaint interval) rather than sample-accurate.

## 2. FX chain and live analysis

### Post-FX chain (`src/fx.rs`)

`FxChain<S>` is a `rodio::Source` adapter over `S: Source<Item = f32>` that
preserves the source's channel count and sample rate and emits one sample per
input sample. `FxChain::new`, `FxChain::with_meters` (alias
`new_with_meters`), `meters()`, `config()`, `set_config()` and
`reset_meters()` are the public entry points; `set_config` rebuilds
sample-rate-dependent state from `FxState::new`. `FxState::process` applies
the chain in fixed order:

1. **Feed-forward soft-knee compressor** (`Compressor`, `CompressorConfig`):
   `threshold_db`, `ratio`, `attack_ms`, `release_ms`, 6 dB knee (`KNEE_DB`),
   automatic make-up gain from `compressor_makeup_db` capped at +6 dB, and
   sample-rate-derived attack/release coefficients.
2. **Stereo ping-pong delay** (`PingPongDelay`, `DelayConfig`): `time_ms`,
   `feedback`, `mix`, using two ring buffers with cross-fed taps; mono input
   gets a single-tap echo.
3. **Schroeder reverb** (`SchroederReverb`, `ReverbConfig`): `room_size`,
   `damping`, `mix`, with four damped combs and two allpass stages per channel,
   slightly different comb/allpass spreads for left and right, and lengths
   scaled from `REVERB_REF_RATE` (44.1 kHz).
4. **Channel gain** (`channel_gain_db`) and **constant-power pan** (`pan`,
   unity centre gain, applied only for stereo).
5. **Brickwall limiter** (`brickwall`, `limiter_enabled`) with a soft-knee
   tanh asymptote at `LIMITER_CEILING` (−0.3 dBFS); when disabled, samples are
   clamped to `[-1.0, 1.0]` instead. Non-finite samples become `0.0`.

`FxMeters` publishes `peak_l`, `peak_r`, `rms_l`, `rms_r` as non-negative `f32`
bit patterns in `Arc<AtomicU32>` for lock-free UI reads (`peak_l()`,
`peak_r()`, `rms_l()`, `rms_r()`, `snapshot()`, `reset()`). Peaks use
`fetch_max` (hold until `reset_meters`), while RMS uses a 0.15 s decay window
(`RMS_WINDOW_SECS`). `FxConfig::PRESET_NAMES` and `FxConfig::preset` /
`from_preset` provide five case-insensitive presets: *Vocal Polish*,
*Warm Master*, *Broadcast Loudness*, *Ambient Space*, *Dry*.

### Existing desktop DSP (`src/dsp.rs`, `src/audio.rs`)

- `MixerSource<S>` (already wired into `AudioEngine::play_inner`) applies 10
  RBJ peaking biquads (`Biquad::peaking`, `BAND_HZ`, `MixerConfig::preset`),
  preamp, stereo balance, optional `NormFollower` loudness normalization,
  crossfade fade-in and final `[-1.0, 1.0]` clamp. The analyser receives every
  output sample.
- `Analyser` plus `FftState` run a 64-point Hann-window radix-2 FFT into 24
  log-spaced spectrum bars, a 128-sample oscilloscope ring buffer
  (`Analyser::waveform`) and a peak hold, shared with egui via atomics.
- `AudioEngine::play_inner` appends `FxChain::with_meters(mixer_source,
  &self.fx, (*self.fx_meters).clone())` after `MixerSource::new(...)` before
  handing it to `Player::append`. `AudioEngine` stores `fx: FxConfig` and
  `fx_meters: Arc<FxMeters>`; `set_fx`, `fx` and `fx_meters` expose them.
  `set_fx` resets the meters and restarts the current source at its saved
  position and pause state, like `set_mixer`. Crossfade overlap is handled by
  `FadingOut` and `update_outgoing`.

### Desktop Mixer / FX UI (`src/app.rs`)

`SoundGiraffeApp::init` loads `FxConfig` from `crate::paths::file("fx.json")`
via `StoredFxConfig` (with `#[serde(default)]`, falling back to
`FxConfig::default()` on missing or malformed JSON) and applies it with
`audio.set_fx`. `set_fx_config` updates the config, calls `audio.set_fx` and
saves the flat `StoredFxConfig` fields back to `fx.json` as pretty JSON.

`View::MixerFx` ("Mixer / FX" in the sidebar) renders `mixer_fx_view`:

- **FX Presets**: the five `FxConfig::PRESET_NAMES` (*Vocal Polish*, *Warm
  Master*, *Broadcast Loudness*, *Ambient Space*, *Dry*) in a combo box and a
  `Reset Dry` button.
- **Output Levels (L / R)**: `fx_meter_bars` reads `FxMeters::snapshot()` and
  draws per-channel peak and RMS `ProgressBar`s labelled with `peak_dbfs`.
- **Master Channel**: limiter enable checkbox, gain (`−24..12` dB) and pan
  (`−1..1` L/R) sliders.
- **Compressor**: enable checkbox, threshold dB, ratio, attack ms, release ms.
- **Stereo Ping-Pong Delay**: enable checkbox, time ms, feedback, mix.
- **Schroeder Reverb**: enable checkbox, room, damping, mix.

Any slider or checkbox change calls `set_fx_config` immediately.

**Pending / honest limits:** the FX chain runs on desktop only; `src/mcp.rs`
and the Android app do not construct `FxChain` or read `FxMeters`. Compressor,
delay, reverb and limiter each have an enable checkbox, but there is no
user-defined insert order, per-effect bypass automation or named custom
preset slots — only the five built-in presets and `fx.json`. `set_fx` restarts
the playback source instead of updating coefficients live on the running source.
`tests/fx.rs` covers the DSP
behaviour directly (compression, limiter ceiling, echo tail, ping-pong, reverb
decay, pan law, meters, presets, mono/stereo, determinism, reconfiguration).

### Loudness / ReplayGain analysis (`src/replaygain.rs`)

- `integrated_lufs` implements ITU-R BS.1770 / EBU R128 gated loudness:
  K-weighting (shelf pre-filter plus RLB high-pass), 400 ms blocks with 75 %
  overlap, an absolute gate at −70 LUFS and a relative gate at −10 LU; returns
  `None` for under 400 ms of audio or silence. `momentary_lufs` reports the
  maximum ungated 400 ms window and `short_term_lufs` the maximum 3 s window.
- `replay_gain_db(lufs, target_lufs)` returns the gain to reach the target,
  clamped to ±24 dB (`GAIN_LIMIT_DB`); `DEFAULT_TARGET_LUFS = -18.0` and
  `EBU_R128_TARGET_LUFS = -23.0`. `peak_dbfs` floors silence at −120 dBFS and
  `sample_peak_gain_db` clamps its gain to ±24 dB.
- `analyze_samples` returns `LoudnessReport { integrated_lufs, peak_dbfs,
  track_gain_db, track_peak, ebu_gain_db }`; `analyze_file` decodes through
  `audio_edit::decode_samples` capped at `MAX_ANALYSIS_SAMPLES = 32_000_000`.
- Entry points: CLI `soundgiraffe --analyze-loudness FILE` prints the report as
  pretty JSON using the default target; MCP `loudness_analyze` accepts
  `track_id` or `path` and optional `target_lufs`, and returns the JSON report.

**Pending / honest limits:** analysis is report-only. There is no GUI panel,
no ReplayGain tag writing and no automatic playback application of the
measured gain (`apply_gain` exists as a library helper but is not called from
the GUI or engine); playback normalization remains the separate simplified
RMS/peak `NormFollower` AGC. Android has no loudness analysis. `tests/replaygain.rs`
covers loudness scaling, gating, windows, gain clamping, peaks, file analysis
and `apply_gain`.

## 3. Mixer console

### Android (`android/.../ui/screens/MixerConsoleScreen.kt`)

`MixerConsoleScreen(controller, state, repository)` is exposed in
`MainActivity.kt` as `Destination.MIXER` ("Mixer") on the bottom navigation bar
and persists its settings in `SharedPreferences` (`"soundgiraffe"`).

- **Master strip**: master volume slider (`controller.setVolume`), 10-band
  master EQ (`MiniEqBar` with `VerticalFader`, `BAND_MIN_DB = -12`,
  `BAND_MAX_DB = 12`, labels 60–16k Hz), eight EQ presets matching
  `MixerConfig::PRESET_NAMES`, bass boost (0–1000), Normalize switch and
  crossfade slider (0–12 s). Band changes send
  `PlaybackService.EQ_BAND_COMMAND` with `level_mb = db * 100`; presets send
  `EQ_PRESET_COMMAND`; bass boost sends `BASS_BOOST_COMMAND`.
- **Channel strips** (`ChannelStrip`): `rememberMixerChannels` builds one strip
  per `MediaController` queue item, or up to `FALLBACK_CHANNELS = 8` local
  tracks when the queue is empty. Each strip has a vertical gain fader
  (`0..MAX_GAIN`, `MAX_GAIN = 1.5f`), pan slider (`-1f..1f`, formatted as
  `C`/`L<n>`/`R<n>`), `M` (mute) and `S` (solo) buttons, a `→ MASTER` routing
  indicator and a 16-segment `MeterBar`. Solo logic:
  `anySolo = channels.any { it.solo }` and
  `routed = !muted && (!anySolo || solo)`; the LCD status shows `SOLO` and the
  strip header shows `SOLO ACTIVE` or `ALL TO MASTER`.
- **Persistence**: `loadBands`/`saveBands` and `loadStrips`/`saveStrips` store
  EQ bands and per-channel `ChannelSettings(gain, pan, muted, solo)` as JSON,
  clamping loaded gain to `[0, 1.5]` and pan to `[-1, 1]` and falling back to
  defaults on malformed JSON.

**Pending / honest limits:** the strip gain, pan, mute and solo values are
stored in `SharedPreferences` and only affect the strip's routing indicator and
visual meter; they are **not** sent to `PlaybackService` or applied to the audio
stream. `MeterBar` is driven by `rememberInfiniteTransition` and a `sin`
envelope (`meterLevel`), not by `audiofx.Visualizer` or `FxMeters` — the same
decorative approach as `SpectrumBars` noted in [FEATURE-MATRIX.md](FEATURE-MATRIX.md).
`Normalize` and `Crossfade` switches are saved to preferences but do not send a
command to `PlaybackService`. Desktop `src/app.rs` has no per-track channel
strips either: `mixer_fx_view` controls the global `MixerSource` and `FxChain`
master channel only.

## 4. Bounded multi-format recording (`src/recorder.rs`)

- `RecorderConfig::default()` requests `max_seconds = 600`, `sample_rate =
  44_100`, `channels = 2`, `format = RecordFormat::Wav`, `bit_depth =
  PcmBitDepth::Sixteen` and `compression = WavCompression::Pcm16`
  (`DEFAULT_MAX_SECONDS`, `DEFAULT_SAMPLE_RATE`, `DEFAULT_CHANNELS`).
- `RecordFormat::ALL` lists six formats: `.wav` (RIFF/WAVE), `.au` (Sun/NeXT),
  `.flac`, `.ogg` (Ogg Vorbis), `.mp3` and `.aac` (ADTS). `PcmBitDepth` is
  16-bit or 24-bit signed PCM and applies to WAV and AU; `WavCompression` adds
  library-only WAV encodings IMA ADPCM 4-bit, G.711 µ-law and A-law 8-bit.
- `record_default_input(config)` opens the default input via
  `rodio::microphone::MicrophoneBuilder` (requires rodio's `recording`
  feature, enabled by default; `RECORDING_FEATURE_HINT` reports the fix if
  missing). It tries the requested sample rate and channel count, falls back to
  the device's default config when unsupported, computes `max_samples` from
  the 10-minute/512 MiB bound in `u128`, and captures via
  `mic.take_duration(duration).take(max_samples)`. The returned `Recording`
  stores interleaved `f32` samples plus the actual `sample_rate` and `channels`,
  with `duration_ms()` and `peak()` helpers.
- `encode_audio_with_depth(samples, channels, sample_rate, format, depth)`
  dispatches by format: WAV and AU are pure Rust 16/24-bit PCM (little-endian
  RIFF/WAVE or big-endian AU, symmetric scaling, non-finite → `0`); FLAC uses
  pure Rust `flacenc` with 16-bit PCM (zero-padded to the encoder block size);
  Ogg/MP3/AAC pipe s16le PCM to external `ffmpeg` (`libvorbis`/`libmp3lame`/`aac`
  into `ogg`/`mp3`/`adts`), with a 120-second timeout, 64 KiB stderr cap,
  magic-byte validation, temp-directory cleanup and 512 MiB output limit.
  `write_audio_with_depth` creates parent directories and writes the bytes.
  `encode_wav`/`write_wav` remain 16-bit WAV wrappers; `encode_wav_compressed`,
  `write_wav_compressed` and the matching decoders cover the compressed WAV
  modes.

### Desktop Record dialog (`src/app.rs`)

The `⏺ Record` toolbar button opens `Dialog::Record` (defaults WAV, 16-bit,
44.1 kHz, stereo), which states the 10-minute / 512 MiB bound and offers format
selection (`.wav`, `.au`, `.flac`, `.ogg`, `.mp3`, `.aac`), PCM bit depth
selection (16/24-bit, noted in the UI as applying to WAV/AU), sample rate
selection (22,050, 44,100, 48,000 or 96,000 Hz) and channel selection (mono or
stereo), with `⏺ Start Recording` disabled while `recording_active`.
`start_recording` spawns a worker thread that calls
`record_default_input(&RecorderConfig { format, bit_depth, sample_rate,
channels, ..Default::default() })` and
`write_audio_with_depth` to
`<config_dir>/recordings/recording-<epoch_ms>.<ext>`, then sends
`WebResult::Recording` back over `web_tx`. `poll_web` passes the result to
`finish_recording`, which clears `recording_active`, scans the recordings folder
and reports the saved path or error in the status/log.

**Pending / honest limits:** recording is desktop GUI only — no hotkey, CLI
flag, MCP tool or Android screen calls the recorder; `tests/recorder.rs`
exercises the library directly. Recording requires microphone permission and a
default input device, which `record_default_input` validates by returning
descriptive errors. The dialog captures the default input only (no device
choice), FLAC is 16-bit only and the ffmpeg formats always receive 16-bit PCM;
compressed WAV modes are library-only. There is no multi-track recording,
overdub, monitoring, pause/stop/cancel control or take management; a take is
captured for up to 10 minutes before it is written and added to the library.

## 5. Undo/redo history (`src/undo.rs`)

- `UndoEntry<T>` stores `label`, `state` (pre-mutation snapshot) and
  `timestamp_ms` from `now_ms()`.
- `UndoManager<T>` keeps `past` and `future` stacks with a `limit`
  (`DEFAULT_LIMIT = 100` for `UndoManager::default()`). Call `push(label,
  before)` **before** mutating state: it clears the redo branch and evicts the
  oldest past entries when over the limit. `undo(current)` pops `past` and
  pushes `current` to `future`; `redo(current)` does the reverse; both return
  the `UndoEntry` whose `state` should be restored.
- Query helpers: `can_undo`, `can_redo`, `undo_label`, `redo_label`, `len`,
  `is_empty`, `diff_labels` (undoable labels, oldest first), `clear`.

### Desktop integration (`src/app.rs`)

`SoundGiraffeApp` holds `undo: UndoManager<Library>` with
`UNDO_LIMIT = 100`. `push_undo(label)` clones the library before a mutation and
is called for playlist removal, rating, playlist/autoplaylist creation and
import, organize files and tag edits. The `↶ Edit` menu button shows labelled
`↶ Undo: <label>` and `↷ Redo: <label>` actions wired to `undo_action` /
`redo_action` (which restore the `Library` and persist it), plus the ten most
recent `diff_labels()` under a `History` heading.

**Pending / honest limits:** there are no undo/redo hotkeys or dedicated
history dialog, and no undo on Android. Only library mutations listed above are
snapshotted — queue, playback, FX config and settings edits are not undoable.
Snapshots are whole-`Library` clones rather than fine-grained commands.

## 6. Transport and hotkeys

- Desktop `AudioEngine` (`src/audio.rs`) provides `play`, `pause`, `resume`,
  `toggle_pause`, `stop`, `seek`, `set_volume`, `position`, `duration`,
  `status`, `poll` and `take_finished`; `MediaSource` distinguishes local
  files from HTTP streams and `StreamReader` rejects non-current seeks on
  non-seekable radio streams.
- `SoundGiraffeApp` (`src/app.rs`) implements `play_pause`, `next_track`,
  `prev_track`, `transport` and `progress_slider` for the Modern UI and
  `classic_transport` for the Winamp-style deck, with shuffle (`shuffle_in_place`)
  and `RepeatMode::Off | One | All`.
- `SoundGiraffeApp::hotkeys` binds `Space`/`X` play-pause, `Z` previous,
  `B` next, `C` pause, `V` stop, `←`/`→` seek ±5 s, and `Alt+E`/`Alt+P`/`Alt+D`
  for equalizer, playlist and visualizer panels. Fresh presses only, skipped
  whenever any egui widget has focus; no remappable key map or global OS
  hotkeys. Full details and the list of intentionally unbound classic keys are
  in [KEYBOARD-SHORTCUTS.md](KEYBOARD-SHORTCUTS.md).
- Android `WaveformScreen` adds its own `-5s`, `Play`/`Pause` and `+5s`
  transport buttons, and [KEYBOARD-SHORTCUTS.md](KEYBOARD-SHORTCUTS.md) documents
  the Android Auto car transport (−15 s / +15 s, previous/next, shuffle, repeat
  cycle, ratings).

**Pending / honest limits:** no DAW-specific hotkeys exist for recording,
undo/redo, loop A/B, zoom or metronome; `←`/`→` seek has no upper duration
clamp on desktop (seek errors are ignored) and repeat/shuffle are playlist-level
rather than loop-region-level. Desktop A–B looping now seeks back to the loop
start in `update`, but only on the UI's ~250 ms repaint cycle.

## 7. Commercial-grade bounds

Every audio workstation component bounds its inputs, memory and numeric range
so hostile files, extreme controls or long sessions cannot crash or exhaust the
host:

| Component | Bound / guard | Source |
| --- | --- | --- |
| File peak analysis | `MAX_FILE_BYTES = 128 MiB`, decode capped at `MAX_TOTAL_SAMPLES = 16_000_000`, `buckets.max(1)`, skip non-finite samples, saturating `duration_ms` | `src/waveform.rs` (`analyze_file`, `compute_peaks`) |
| Timeline math | `MIN_ZOOM = 0.001`, non-finite/non-positive zoom → `1.0`, pixel and ms results clamped, zero on zero width/duration | `src/waveform.rs` (`timeline_zoom`, `pixel_to_ms`, `ms_to_pixel`) |
| Timecode / dBFS | `FALLBACK_SAMPLE_RATE = 48_000`, `MIN_AMPLITUDE = 1e-6` (−120 dBFS floor), `.max(1)` on `sample_rate` and `samples_per_beat` | `src/waveform.rs` (`timecode`, `peak_dbfs`) |
| Delay / reverb memory | `DELAY_MAX_MS = 2000.0`, `DELAY_MAX_FEEDBACK = 0.95`, mix clamped `0..1`; comb lengths ≥ 8, allpass lengths ≥ 4, feedback derived from clamped `room_size`/`damping` | `src/fx.rs` (`PingPongDelay::new`, `SchroederReverb::new`, `FxState::new`) |
| Compressor gain | `KNEE_DB = 6.0`, ratio ≥ 1, attack/release ≥ 0.1 ms, `COMP_MAX_MAKEUP_DB = 6.0` | `src/fx.rs` (`Compressor::new`, `compressor_makeup_db`) |
| Headroom / sanity | `LIMITER_CEILING ≈ 0.966` (−0.3 dBFS), `LIMITER_KNEE = ceiling * 0.85`, `channel_gain_db` clamped `−60..24`, `pan` clamped `−1..1`, non-finite output → `0.0`, fallback clamp `−1..1` | `src/fx.rs` (`brickwall`, `FxState::new`, `FxState::process`) |
| Audio-thread allocation | `FxChain` allocates its frame buffers at construction and rebuilds DSP state only in `set_config`; `FxMeters` uses `AtomicU32` with `Relaxed` ordering, no locks on the sample path | `src/fx.rs` (`FxChain::with_meters`, `set_config`, `next`, `FxMeters`) |
| Recording length / audio size | `DEFAULT_MAX_SECONDS = 600`, `MAX_AUDIO_BYTES = 512 MiB`, `WAV_HEADER_BYTES = 44`, `AU_HEADER_BYTES = 24`, `max_samples` computed in `u128` then capped by the format/bit-depth frame cap and `take_duration`; zero channels/rate, non-multiple sample count, `u16` block align and `u32` byte rate overflow rejected; ffmpeg capped at 120 s and 64 KiB stderr with magic validation | `src/recorder.rs` (`record_default_input`, `encode_audio_with_depth`, `encode_with_ffmpeg`) |
| Loudness analysis | `MAX_ANALYSIS_SAMPLES = 32_000_000`, absolute/relative gates at −70 LUFS / −10 LU, gain clamped ±24 dB, sample peak floored at −120 dBFS, non-finite samples skipped or zeroed | `src/replaygain.rs` (`analyze_file`, `analyze_samples`, `replay_gain_db`, `peak_dbfs`) |
| Undo history | `DEFAULT_LIMIT = 100`, `push` clears `future` and evicts oldest `past` via `saturating_sub(limit)`, `SystemTime` errors default to epoch; desktop `UNDO_LIMIT = 100` | `src/undo.rs` (`UndoManager::push`, `now_ms`), `src/app.rs` (`UNDO_LIMIT`) |
| Desktop integration | `WAVEFORM_CACHE_LIMIT = 4` decoded peak sets, `WAVEFORM_BUCKETS = 6000`, A/B bounds capped to decoded duration, `StoredFxConfig` is `#[serde(default)]` and falls back to `FxConfig::default()` on malformed `fx.json`, `recording_active` blocks concurrent takes | `src/app.rs` (`waveform_peaks`, `waveform_view`, `load_fx_config`, `start_recording`) |
| Android controls | EQ `−12..+12` dB, gain `0..1.5`, pan `−1..1`, zoom `1x..8x`, loop bounds clamped to duration, seek clamped to `[0, durationMs]`, JSON load coerced and exception-guarded | `MixerConsoleScreen.kt` (`loadBands`, `loadStrips`, `VerticalFader`), `WaveformScreen.kt` (`seekTo`, `setZoom`) |

The wider commercial-grade hygiene gates — bounded HTTP requests
(`src/web.rs::agent`, `get_bounded`), sync-server caps, bounded cover cache and
library scan, CI OS coverage and forbidden competitor names — are checked by
`tools/check-docs.py` and `tools/check-commercial-grade.py`. The DAW modules
follow the same discipline: all hostile-input checks above are covered by
`tests/waveform.rs`, `tests/fx.rs`, `tests/recorder.rs` and `tests/undo.rs`.

## 8. Summary of remaining work

The desktop FX chain, Mixer / FX view, waveform view, Record dialog and
library undo/redo are wired. What remains:

1. Android channel strips: send `ChannelStrip` gain/pan/mute/solo and
   Normalize/Crossfade changes to `PlaybackService` (or the Rust audio engine),
   and replace `MeterBar`'s animated envelope with `FxMeters` /
   `audiofx.Visualizer` readings. Desktop has no per-track strips either.
2. Android waveform: route `WaveformScreen` from `MainActivity`, replace
   `peakAmplitude`'s simulated bars with real decoded peaks, and drive A–B
   looping from `LoopRegion` rather than the 100 ms poll where possible.
3. DAW hotkeys and transport: bind recording, undo/redo, loop A/B, zoom and
   metronome, and clamp desktop forward seek to the known duration; make A–B
   looping sample-accurate rather than frame-polled.
4. Optional depth: multi-track timeline and overdub/take management, named
   custom FX presets and insert ordering, live FX parameter updates without
   restarting the source, undo for queue/FX/settings edits, and Android
   recording and undo UI.
