//! SoundGiraffe: a music library manager and player.
//!
//! The crate is split by concern so the GUI, the headless CLI, the plugin host
//! and the Android sync server share one implementation of every workflow:
//!
//! - [`library`]: track metadata, scanning, playlists, autoplaylists, ratings, M3U.
//! - [`audio`]: rodio playback engine with queue, seek, volume, shuffle and repeat.
//! - [`web`]: cover art and lyrics providers, with bounded HTTPS requests and caching.
//! - [`radio`]: internet radio stations, Radio Browser search and stream playback.
//! - [`plugins`]: built-in, declarative and native C-ABI plugins (`*.sgplugin`).
//! - [`sync`]: authenticated local HTTP sync API for the Android companion app.
//! - [`settings`], [`theme`], [`desktop`], [`paths`]: host integration.

pub mod advanced;
pub mod app;
pub mod audio;
pub mod audio_edit;
pub mod audacity_exec;
pub mod bookmarks;
pub mod compat;
pub mod desktop;
pub mod dsp;
pub mod effect_hosts;
pub mod formats;
pub mod fx;
pub mod id3;
pub mod lastfm;
pub mod library;
pub mod mcp;
pub mod midi;
pub mod multitrack;
pub mod multitrack_edit;
pub mod party;
pub mod paths;
pub mod plugins;
pub mod podcasts;
pub mod queue;
pub mod radio;
pub mod recorder;
pub mod replaygain;
pub mod session;
pub mod settings;
pub mod sgpl;
pub mod skin_layout;
pub mod skins;
pub mod sync;
pub mod tagwrite;
pub mod theme;
pub mod undo;
pub mod usb_sync;
pub mod waveform;
pub mod web;
