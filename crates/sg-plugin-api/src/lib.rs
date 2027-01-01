//! C-ABI bindings for authoring native SoundGiraffe plugins (ABI v1).
//!
//! Include this crate as a dependency of a `cdylib` and export
//! `soundgiraffe_plugin_entry` using [`plugin_entry`]. The host supplies
//! borrowed UTF-8 track views and a caller-owned output buffer; plugins must
//! never return pointers into their own heap.

#![no_std]

use core::ffi::{CStr, c_char, c_int};

pub const ABI_VERSION: u32 = 1;
pub const MAX_PLUGIN_OUTPUT: usize = 64 * 1024;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SgTrackView {
    pub path: *const c_char,
    pub title: *const c_char,
    pub artist: *const c_char,
    pub album: *const c_char,
    pub genre: *const c_char,
    pub rating: u8,
}

pub type SgPluginRunFn = unsafe extern "C" fn(
    tracks: *const SgTrackView,
    count: usize,
    out_buf: *mut u8,
    cap: usize,
) -> c_int;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SgPluginDescriptor {
    pub abi_version: u32,
    pub name: *const c_char,
    pub version: *const c_char,
    pub run: Option<SgPluginRunFn>,
}

// SAFETY: descriptors exported by plugins are static, read-only C structures.
unsafe impl Sync for SgPluginDescriptor {}

/// Export a plugin descriptor with C linkage under the required symbol name.
///
/// `NAME` and `VERSION` must be NUL-terminated byte string literals.
#[macro_export]
macro_rules! plugin_entry {
    ($name:expr, $version:expr, $run:expr) => {
        static SG_DESCRIPTOR: $crate::SgPluginDescriptor = $crate::SgPluginDescriptor {
            abi_version: $crate::ABI_VERSION,
            name: $name.as_ptr() as *const core::ffi::c_char,
            version: $version.as_ptr() as *const core::ffi::c_char,
            run: Some($run),
        };

        #[no_mangle]
        pub extern "C" fn soundgiraffe_plugin_entry() -> *const $crate::SgPluginDescriptor {
            &SG_DESCRIPTOR
        }
    };
}

/// Append one UTF-8 line to the caller-owned output buffer, returning the new
/// byte offset (bounded by `cap`). Safe to call from a `run` callback.
pub unsafe fn emit_line(buf: &mut [u8], offset: usize, line: &str) -> usize {
    if buf.is_empty() || offset >= buf.len() - 1 {
        return offset;
    }
    let available = buf.len() - 1 - offset;
    let take = line.len().min(available);
    buf[offset..offset + take].copy_from_slice(&line.as_bytes()[..take]);
    let mut next = offset + take;
    if next + 1 < buf.len() {
        buf[next] = b'\n';
        next += 1;
    }
    buf[next] = 0;
    next
}

/// Read a borrowed track field as a UTF-8 string, defaulting to empty.
pub unsafe fn field(ptr: *const c_char) -> &'static str {
    if ptr.is_null() {
        return "";
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().unwrap_or("")
}

/// Safe wrapper around the raw track slice passed to a `run` callback.
pub unsafe fn track_slice<'a>(tracks: *const SgTrackView, count: usize) -> &'a [SgTrackView] {
    if tracks.is_null() || count == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(tracks, count) }
    }
}
