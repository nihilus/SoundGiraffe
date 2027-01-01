# Multitrack DAW workflow

SoundGiraffe's linear multitrack workflow is inspired by classic audio workstations
such as SAWStudio: place audio clips on timed track lanes, shape them with offline
edits, balance them with mute/solo/gain/pan and a master FX chain, then render an
offline stereo mixdown. The arrangement data, mixdown engine and supporting audio
tools live in [../src/multitrack.rs](../src/multitrack.rs),
[../src/audio_edit.rs](../src/audio_edit.rs),
[../src/waveform.rs](../src/waveform.rs), [../src/fx.rs](../src/fx.rs),
[../src/recorder.rs](../src/recorder.rs), [../src/undo.rs](../src/undo.rs) and
the desktop views in [../src/app.rs](../src/app.rs).

This document describes what the code does today, including parts that are
library APIs rather than GUI controls. See
[DAW-FEATURES.md](DAW-FEATURES.md) for the broader feature audit and
[FEATURE-MATRIX.md](FEATURE-MATRIX.md) for platform status.

## Workflow at a glance

1. **Capture or import audio.** Record a take from the default input in the
   desktop `Record Audio` dialog, or import existing files into the library
   (`⏺ Record`, `Add Files` / folder scan).
2. **Build a `.sgsession` arrangement.** Create a `MultitrackSession`, add
   `TrackLane`s with `TrackClip`s at timeline `offset_ms`, set `start_ms` /
   `end_ms` source trims, `gain_db`, track `muted` / `solo` / `gain_db` / `pan`,
   tempo, time signature, loop range and `master_fx`, then `save()`.
3. **Edit clips offline.** Decode with `decode_samples`, apply an `EditOp` or
   `apply_chain` (fade in/out, normalize, reverse, trim, gain, silence) and write
   the result with `render_to_file` before placing it in the arrangement.
4. **Inspect and navigate.** Use the `Waveform` view for decoded peaks, zoom,
   click-to-seek and A–B looping; use `Mixer / FX` for the master FX chain and
   live peak/RMS meters.
5. **Render.** Call `render_mixdown(&session, out_path)` to sum every active
   track to a stereo file (24-bit WAV by default; `.wav`, `.au`, `.ogg`, `.mp3`,
   `.aac`, `.flac` by extension).
6. **Recover mistakes.** GUI library changes use the bounded `UndoManager`;
   arrangement operations are explicit save/load steps on `MultitrackSession`
   and are not part of that history yet.

## `.sgsession` version 1 project format

Sessions are pretty-printed JSON stored at
`<config>/sessions/<name>.sgsession` (`SESSION_EXTENSION = ".sgsession"`,
`SESSION_FORMAT = "soundgiraffe-multitrack"`, `SESSION_VERSION = 1`).
`MultitrackSession::save` / `save_path` validate the session and write it
atomically through a hidden `.tmp-<pid>-<seq>` sibling file plus `fs::rename`,
so a crash or failed write does not truncate an existing session.

`MultitrackSession::load` resolves a bare name (with or without the
`.sgsession` suffix) to `<config>/sessions/<name>.sgsession`, or uses the given
path directly when it is absolute or contains a directory component;
`load_path` reads an explicit path. Both enforce a `MAX_SESSION_BYTES = 4 MiB`
file cap, reject any `format` other than `soundgiraffe-multitrack`, reject any
`version` other than `1`, and call `validate()` (positive finite `sample_rate`
and `tempo_bpm`, positive `time_signature` numerator/denominator, finite track
and clip `gain_db` / `pan`). Session names used for `path_for` may not be empty,
longer than 128 characters, start or end with `.`, contain `..`, control
characters, `/` or `\`.

### Session fields

| Field | Type | Purpose |
| --- | --- | --- |
| `format` | string | Must be `"soundgiraffe-multitrack"`. |
| `version` | u32 | Must be `1`. |
| `name` | string | Session name; determines `<name>.sgsession`. |
| `sample_rate` | u32 | Mixdown sample rate (default `44_100` Hz). |
| `tempo_bpm` | f32 | Session tempo (default `120.0`); metadata for version 1. |
| `time_signature` | `[u8, u8]` | Numerator/denominator (default `[4, 4]`); metadata for version 1. |
| `loop_start_ms`, `loop_end_ms` | u64 | Saved loop range in milliseconds (`0` when unset); `render_mixdown` does not crop to it. |
| `tracks` | array | Ordered `TrackLane` objects. |
| `master_fx` | `FxConfig` | Master compressor/delay/reverb/limiter/gain/pan settings applied during mixdown (same shape as `fx.json`). |

`FxConfig` fields are `compressor` (`enabled`, `threshold_db`, `ratio`,
`attack_ms`, `release_ms`), `delay` (`enabled`, `time_ms`, `feedback`, `mix`),
`reverb` (`enabled`, `room_size`, `damping`, `mix`), `limiter_enabled`,
`channel_gain_db` and `pan`. Presets are listed under [FX chain](#fx-chain).

### Track and clip fields

`TrackLane`: `id`, `name`, `color` (default `"#4f8ef7"`), `muted`, `solo`,
`gain_db` (default `0.0`), `pan` (`-1.0` hard left, `0.0` centre, `+1.0` hard
right), `clips` (array of `TrackClip`).

`TrackClip`:

| Field | Meaning |
| --- | --- |
| `path` | Audio file path for the clip's source. |
| `offset_ms` | Position of the clip's first sample on the timeline, in milliseconds. |
| `start_ms` | Source trim-in relative to the file start, in milliseconds. |
| `end_ms` | Optional source trim-out relative to the file start; `null` uses the decoded file length. |
| `gain_db` | Per-clip gain applied on top of the track gain. |

`MultitrackSession::duration_ms()` returns the furthest clip end:
`max(offset_ms + clip_duration_ms)` over all clips on all tracks, whether or not
the track is muted; `clip_duration_ms` uses `end_ms - start_ms` when an explicit
`end_ms` exists, otherwise `rodio`'s reported `total_duration()` minus
`start_ms`.

`active_tracks()` implements the mix rules: **mute always wins**. Muted tracks
never render. If at least one track is soloed, only soloed *and* non-muted
tracks render; otherwise all non-muted tracks render.

### Example version 1 session

```json
{
  "format": "soundgiraffe-multitrack",
  "version": 1,
  "name": "Studio Take",
  "sample_rate": 44100,
  "tempo_bpm": 120.0,
  "time_signature": [4, 4],
  "loop_start_ms": 1000,
  "loop_end_ms": 8000,
  "tracks": [
    {
      "id": "t1",
      "name": "Lead",
      "color": "#ff8800",
      "muted": false,
      "solo": false,
      "gain_db": -2.5,
      "pan": 0.25,
      "clips": [
        {
          "path": "/audio/lead.wav",
          "offset_ms": 500,
          "start_ms": 100,
          "end_ms": 2400,
          "gain_db": -3.0
        }
      ]
    }
  ],
  "master_fx": {
    "compressor": { "enabled": false, "threshold_db": -18.0, "ratio": 3.0, "attack_ms": 5.0, "release_ms": 120.0 },
    "delay": { "enabled": false, "time_ms": 250.0, "feedback": 0.35, "mix": 0.2 },
    "reverb": { "enabled": false, "room_size": 0.5, "damping": 0.5, "mix": 0.2 },
    "limiter_enabled": false,
    "channel_gain_db": 0.0,
    "pan": 0.0
  }
}
```

## `render_mixdown` mixdown pipeline

`render_mixdown(&session, out_path) -> Result<MixdownReport, String>` renders the
entire arrangement offline to a stereo file:

1. **Validate and pick the format.** `session.validate()` runs first. The output
   format is inferred from `out_path`'s extension via `RecordFormat::from_extension`;
   a missing extension defaults to `RecordFormat::Wav`. Unknown extensions are
   rejected.
2. **Enforce bounds.** `MAX_MIXDOWN_MS = 10 * 60 * 1000` (10 minutes) and
   `MAX_MIXDOWN_BYTES = 64 MiB` for the stereo `f32` mix buffer. `frames` is
   `duration_ms * sample_rate / 1000`; arrangements over either limit fail
   before any file is written.
3. **Allocate the stereo mix buffer** (`vec![0.0_f32; frames * 2]`).
4. **Decode, trim, resample and sum each clip** on every `active_tracks()`
   entry. `audio_edit::decode_samples` decodes any `rodio`-supported input with
   a 64 MiB file cap and a 32,000,000-sample cap. The source window is
   `[start_ms, end_ms)`, converted to frames at the *clip's* sample rate and
   clamped to the decoded length. `offset_ms` sets the destination frame at the
   *session's* sample rate. When clip and session rates differ, linear
   interpolation resamples to `session.sample_rate`; mono sources are duplicated
   to both stereo channels. Combined gain is
   `track_gain_db + clip_gain_db` (each clamped to `-120..24` dB before linear
   conversion), multiplied by the track's constant-power pan gains (unity at
   centre), then added to the left/right mix buffers. A missing or undecodable
   clip aborts the render with an error naming its track and path.
5. **Apply master FX.** The summed buffer is wrapped in a
   `rodio::buffer::SamplesBuffer` and passed through `FxChain::new(buffer,
   &session.master_fx)` — the same DSP chain used during playback.
6. **Soft limit.** After the FX chain, `soft_limit` applies a `tanh` knee from
   `0.85` to `1.0` (non-finite samples become `0.0`) and records `peak`.
7. **Encode and report.** `recorder::write_audio_with_depth` writes
   `PcmBitDepth::TwentyFour` at `session.sample_rate`, stereo, creating parent
   directories. A `MixdownReport` returns `path`, `frames`, `channels` (`2`),
   `sample_rate`, `duration_ms`, `clips_rendered`, `peak` (linear pre-encoding
   amplitude) and `bytes` (output file size).

### Supported output formats

| Extension | Format | Encoder | Bit depth |
| --- | --- | --- | --- |
| `.wav` | RIFF/WAVE PCM | Pure Rust | 16-bit or 24-bit (24-bit default from `render_mixdown`) |
| `.au` | Sun/NeXT AU PCM | Pure Rust | 16-bit or 24-bit |
| `.ogg` | Ogg Vorbis | `ffmpeg` via piped s16le PCM | 16-bit encoder input |
| `.mp3` | MP3 | `ffmpeg` via piped s16le PCM | 16-bit encoder input |
| `.aac` | ADTS AAC | `ffmpeg` via piped s16le PCM | 16-bit encoder input |
| `.flac` | FLAC | Pure Rust (`flacenc`) | Compressed from `f32` |

`PcmBitDepth` affects uncompressed `.wav` and `.au` only; compressed formats
always receive 16-bit PCM as encoder input. `write_audio` uses 16-bit PCM by
default; `write_audio_with_depth` selects 24-bit. All encoders enforce the
`MAX_AUDIO_BYTES = 512 MiB` output cap, and `ffmpeg` invocations have a 120 s
timeout and bounded stderr capture.

## Offline edits

[../src/audio_edit.rs](../src/audio_edit.rs) works on decoded interleaved `f32`
samples with channel-aligned frames. `decode_samples(path, max_samples)` rejects
files above 64 MiB and stops at `max_samples.min(32_000_000)` rounded down to a
whole frame, returning `(samples, channels, sample_rate)`. `apply_edit` replaces
non-finite samples with `0.0` and clamps time bounds; `apply_chain` applies a
slice of `EditOp`s in order.

| `EditOp` | Behaviour |
| --- | --- |
| `FadeIn { ms }` | Linear gain `frame / n` over the first `n` frames (`n = ms * rate / 1000`, clamped to length). |
| `FadeOut { ms }` | Linear gain `(n - 1 - offset) / n` over the last `n` frames. |
| `Normalize { target_dbfs }` | Scales by `10^(target_dbfs/20) / peak`; silent audio is left untouched; non-finite target or out-of-range gain is an error. |
| `Reverse` | Reverses whole interleaved frames, preserving channel alignment. |
| `Trim { start_ms, end_ms }` | **Keeps `[start, end)` in place and zeroes everything outside**; the sample buffer is not shortened. Inverted bounds zero the whole buffer. |
| `Gain { db }` | Multiplies every sample by `10^(db/20)`; non-finite or out-of-range dB is an error. |
| `Silence { start_ms, end_ms }` | Zeroes `[start, end)` frames when `end > start`; leaves everything else unchanged. |

`render_to_file(samples, channels, sample_rate, path)` selects the encoder from
the file extension (`wav`, `wave`, `au`, `snd`, `ogg`, `oga`, `mp3`, `aac`,
`flac`) through `RecordFormat::from_extension` and delegates to
`recorder::write_audio`.

These operations are library APIs; the desktop GUI does not yet expose a clip
editor panel or menu that invokes `apply_edit` / `apply_chain`.

## Waveform timeline, zoom, A–B loop and click-to-seek

[../src/waveform.rs](../src/waveform.rs) and `View::Waveform` ("Waveform" in the
sidebar) in [../src/app.rs](../src/app.rs) provide a single-track overview:

- `analyze_file(path, buckets)` decodes any `rodio`-supported file into
  interleaved `f32` samples and reduces them to `(min, max)` amplitude pairs per
  horizontal bucket, rejecting files above 128 MiB and capping decoding at
  16,000,000 samples. `compute_peaks` skips non-finite samples, leaves empty
  buckets at `(0.0, 0.0)` and computes `duration_ms` from
  `samples.len() / channels`.
- `waveform_view` uses `WAVEFORM_BUCKETS = 6000` and caches up to
  `WAVEFORM_CACHE_LIMIT = 4` decoded peak sets keyed by `track.id|track.path`.
  The track shown is the now-playing track, falling back to the selected queue
  item or the first library track.
- The timeline is `WAVEFORM_HEIGHT = 190` px tall with a `RULER_HEIGHT = 22` px
  ruler whose labels come from `timecode(ms, sample_rate)`, rendered as
  `bars:beats:ticks  MM:SS.mmm` at **fixed 120 BPM, 4/4, 480 ticks per beat**
  (1-based bars/beats; 48 kHz fallback when `sample_rate == 0`). The screen
  shows a centre line, min/max peak bars, a shaded A–B region with edge lines
  and an orange-red playhead positioned with `ms_to_pixel`.
- `1x`, `2x`, `4x`, `8x` buttons select the zoom factor by scaling the canvas
  width inside a horizontal `egui::ScrollArea`. `pixel_to_ms` and `ms_to_pixel`
  convert pointer/playhead coordinates with `MIN_ZOOM = 0.001`, clamping zoom
  to `[0.001, ∞)` and results to `[0, duration_ms]` / `[0, width]`.
- Clicking or dragging on the waveform maps the pointer through `pixel_to_ms`
  and calls `audio.seek(Duration::from_millis(ms))`, also updating
  `now_playing.position_ms`.
- `LoopRegion` is a half-open `[start_ms, end_ms)` range with an `enabled` flag.
  `Set A` and `Set B` capture the current playback position (clamped to the
  decoded duration), `Loop A–B` toggles looping, `Clear A–B` resets the region,
  and `A s` / `B s` sliders adjust the bounds. `update()` polls
  `audio.position()` and seeks back to `start_ms` when `status == Playing` and
  the position reaches `end_ms`. With a `250 ms` repaint interval, this loop is
  frame-polled rather than sample-accurate.
- `peak_dbfs` converts linear amplitudes to dBFS with a `-120 dBFS` floor
  (`MIN_AMPLITUDE = 1e-6`); `mixer_fx_view` uses it to label the meter bars.

The desktop waveform view covers one track at a time, not a multi-track lane
timeline. On Android, `WaveformScreen.kt` has zoom, click-to-seek and A–B loop
controls but draws deterministic simulated bars rather than decoded peaks and
is not wired into `MainActivity`'s navigation (see
[DAW-FEATURES.md](DAW-FEATURES.md)).

## FX chain

[../src/fx.rs](../src/fx.rs) defines `FxChain<S>`, a `rodio::Source` adapter
that preserves channel count and sample rate and applies the chain in a fixed
order (used both in `AudioEngine::play_inner` and in `render_mixdown`):

1. **Feed-forward soft-knee compressor** (`CompressorConfig`: `enabled`,
   `threshold_db`, `ratio`, `attack_ms`, `release_ms`): 6 dB knee, automatic
   make-up gain from `compressor_makeup_db` capped at +6 dB, sample-rate-derived
   attack/release coefficients.
2. **Stereo ping-pong delay** (`DelayConfig`: `enabled`, `time_ms`, `feedback`,
   `mix`): two cross-fed ring buffers; mono input gets a single-tap echo.
   Time is clamped to `1..2000` ms, feedback to `0..0.95`, mix to `0..1`.
3. **Schroeder reverb** (`ReverbConfig`: `enabled`, `room_size`, `damping`,
   `mix`): four damped combs and two allpass stages per channel, with different
   left/right spreads and lengths scaled from 44.1 kHz.
4. **Channel gain and constant-power pan** (`channel_gain_db`, `pan`): gain
   clamped to `-60..24` dB; pan clamped to `-1..1` with unity centre gain
   (applied to stereo only).
5. **Brickwall limiter** (`limiter_enabled`): soft-knee `tanh` asymptote at
   `-0.3 dBFS` (`LIMITER_CEILING ≈ 0.966`); when disabled, output is clamped to
   `[-1.0, 1.0]`. Non-finite samples become `0.0`.

`FxMeters` publishes `peak_l`, `peak_r`, `rms_l`, `rms_r` via `Arc<AtomicU32>`
(bit-pattern `f32`, `Relaxed` ordering) with peak hold until
`reset_meters()` and a 0.15 s RMS decay window.

Five built-in presets are available in `FxConfig::preset` /
`FxConfig::from_preset`: **Vocal Polish**, **Warm Master**, **Broadcast
Loudness**, **Ambient Space** and **Dry**.

### Mixer / FX GUI (`View::MixerFx`)

`SoundGiraffeApp::init` loads `FxConfig` from `<config>/fx.json` via
`StoredFxConfig` (falling back to `FxConfig::default()` on missing or malformed
JSON) and calls `audio.set_fx`. `mixer_fx_view` offers:

- **FX Presets** combo box with the five presets and a `Reset Dry` button.
- **Output Levels (L / R)** peak and RMS `ProgressBar`s formatted with
  `peak_dbfs` from `fx_meter_bars`.
- **Master Channel**: `Brickwall limiter (-0.3 dBFS)` checkbox, `Gain dB`
  (`-24..12`) and `Pan L / R` (`-1..1`) sliders.
- **Compressor**: checkbox, `Threshold dB` (`-60..0`), `Ratio` (`1..20`),
  `Attack ms` (`0.1..100`), `Release ms` (`10..1000`).
- **Stereo Ping-Pong Delay**: checkbox, `Time ms` (`1..2000`), `Feedback`
  (`0..0.95`), `Mix` (`0..1`).
- **Schroeder Reverb**: checkbox, `Room` (`0..1`), `Damping` (`0..1`), `Mix`
  (`0..1`).

Any change calls `set_fx_config`, which updates `FxConfig`, restarts the
playback source via `audio.set_fx` (resetting meters) and saves `fx.json`.
Effects have fixed insert order, there are no custom named preset slots or
per-track FX inserts, and FX changes are not part of undo history.

## Recording and encoding

[../src/recorder.rs](../src/recorder.rs) captures from the system's default
input with `rodio::microphone::MicrophoneBuilder` (`recording` feature enabled
by default) and encodes with `encode_audio_with_depth` /
`write_audio_with_depth`. `RecorderConfig::default()` requests `max_seconds =
600`, `sample_rate = 44_100`, `channels = 2`; unsupported requested rates or
channel counts fall back to the device's default config. Capture is bounded by
both duration and `MAX_AUDIO_BYTES = 512 MiB`, and non-zero sample rate and
channels are required.

| Format | Extension | Bit depth / encoder |
| --- | --- | --- |
| RIFF/WAVE PCM | `.wav` (also `.wave`) | 16-bit or 24-bit signed PCM, pure Rust |
| Sun/NeXT AU | `.au` (also `.snd`) | 16-bit or 24-bit signed PCM, pure Rust |
| FLAC | `.flac` | Pure Rust `flacenc` |
| Ogg Vorbis | `.ogg` (also `.oga`) | `ffmpeg` piped s16le PCM |
| MP3 | `.mp3` | `ffmpeg` piped s16le PCM |
| ADTS AAC | `.aac` | `ffmpeg` piped s16le PCM |

WAV also supports IMA ADPCM 4-bit and G.711 µ-law/A-law 8-bit through
`WavCompression` in the library. The GUI `Record Audio` dialog
(`⏺ Record` in the header → `⏺ Start Recording`) captures up to 10 minutes and
writes a **16-bit PCM `.wav`** to `<config>/recordings/recording-<epoch_ms>.wav`,
then rescans the folder and adds the take to the library. Concurrent takes are
blocked by `recording_active`. Selecting other output formats, 24-bit capture,
overdubbing, input monitoring, pause/stop and take management are library-level
or not implemented (see [DAW-FEATURES.md](DAW-FEATURES.md)).

## Undo/redo

[../src/undo.rs](../src/undo.rs) implements `UndoManager<T>` with `past` and
`future` stacks and `UndoEntry<T>` (`label`, pre-mutation `state`,
`timestamp_ms`). `push(label, before)` is called *before* a mutation, clears
the redo branch and evicts the oldest entries past `limit` (`DEFAULT_LIMIT =
100`; `UNDO_LIMIT = 100` in `app.rs`). `undo(current)` and `redo(current)`
swap states and return the entry to restore; `can_undo`, `can_redo`,
`undo_label`, `redo_label`, `diff_labels`, `len`, `is_empty` and `clear` query
the history.

The desktop `SoundGiraffeApp` holds `UndoManager<Library>`. The `↶ Edit` menu
shows labelled `↶ Undo: <label>` / `↷ Redo: <label>` actions plus the ten most
recent `diff_labels()`; shortcuts are `Ctrl+Z`, `Ctrl+Y` and `Ctrl+Shift+Z`
(skip widgets with focus, fresh presses only — see
[KEYBOARD-SHORTCUTS.md](KEYBOARD-SHORTCUTS.md)). Only library mutations that
call `push_undo` are snapshotted: playlist removal, rating, playlist/autoplaylist
creation and import, organize files and tag edits. Arrangement, clip, FX and
settings changes are **not** undoable, and there is no undo on Android.

## GUI steps

Desktop workflow using the controls implemented in `src/app.rs`:

1. **Record a source**: click `⏺ Record` in the header, then `⏺ Start Recording`;
   wait for the status/log confirmation that the take was saved under
   `<config>/recordings/` and added to the library. Alternatively, import
   existing audio with the file/folder scan.
2. **Inspect the source**: select or play the track, open `Waveform` from the
   sidebar. Use `1x`–`8x` and the horizontal scroll area to zoom/pan, click or
   drag the waveform to seek, and use `Set A` / `Set B` / `Loop A–B` / `A s` /
   `B s` / `Clear A–B` to audition a passage.
3. **Dial in the master sound**: open `Mixer / FX`, pick a preset or adjust the
   compressor, delay, reverb, gain, pan and limiter controls while watching the
   L/R peak and RMS meters. Settings persist in `<config>/fx.json`.
4. **Arrange and edit clips**: construct a `MultitrackSession` with `TrackLane`
   and `TrackClip` entries (source path, `offset_ms`, `start_ms`, `end_ms`,
   `gain_db`), optionally run `audio_edit` `EditOp`s on source files first, and
   `save()` the session to `<config>/sessions/<name>.sgsession`.
5. **Render the mixdown**: call `render_mixdown(&session, Path::new("mix.wav"))`
   (or any supported extension), then inspect `MixdownReport` for duration,
   rendered clip count, peak and byte size; import the rendered file back into
   the library to audition it in the player/waveform views.
6. **Undo library mistakes**: use `↶ Edit` or `Ctrl+Z` / `Ctrl+Y` /
   `Ctrl+Shift+Z` for snapshotted library changes; re-save the `.sgsession`
   explicitly for arrangement changes.

## Remaining limitations

- **No MIDI**: no MIDI file import, note editing, piano roll, virtual
  instruments or MIDI clock. The session format contains only audio clip paths
  and millisecond offsets; tempo and time signature are stored as metadata and
  do not quantize, warp or snap clips.
- **No real-time multi-track simultaneous playback in the GUI**: `AudioEngine`
  plays one source at a time from the queue with crossfade. Multi-track summing
  (clip gains, track gains, pan, master FX and soft limiting) happens offline in
  `render_mixdown`; the `Waveform` view shows one track's peaks, and there is no
  interactive multi-lane arrangement timeline or transport in the GUI yet.
- **No VST/CLAP/AU audio plugin host**: SoundGiraffe's `*.sgplugin` native C ABI
  hosts application extensions, not DAW audio effects or instruments. Only the
  built-in `FxChain` effects (compressor, ping-pong delay, Schroeder reverb,
  gain, pan, limiter) and the `MixerSource` 10-band EQ are available.
- **Loop and timing fidelity**: A–B looping in `Waveform` is polled on the
  ~250 ms UI repaint cycle, not sample-accurate; `waveform::timecode` is hard
  coded to 120 BPM in 4/4 regardless of `session.tempo_bpm` /
  `session.time_signature`, and `render_mixdown` ignores `loop_start_ms` /
  `loop_end_ms` (it renders from 0 to the arrangement end).
- **Editing scope**: offline edits replace non-finite samples with zero, `Trim`
  zeroes outside the selection rather than shortening the buffer, resampling
  for rate mismatches is linear (no pitch-preserving time stretch), there are
  no clip fades/crossfades stored in `.sgsession`, no automation lanes, no
  per-track FX inserts and no user-defined FX insert order or custom presets.
- **Session portability**: clip `path` values are used verbatim on the machine
  that renders; there is no media bin with embedded audio, no relative-path
  rebasing or "collect files" packaging, and no project backup/version history
  beyond the atomic write. The `4 MiB` session and `10 min` / `64 MiB` mixdown
  caps apply.
