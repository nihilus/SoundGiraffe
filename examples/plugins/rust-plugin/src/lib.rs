//! Example native SoundGiraffe plugin written in Rust (ABI v1).

use sg_plugin_api::{ABI_VERSION, emit_line, field, plugin_entry, track_slice, SgTrackView};
use std::ffi::c_int;

const _: () = assert!(ABI_VERSION == 1);

unsafe extern "C" fn run(
    tracks: *const SgTrackView,
    count: usize,
    out_buf: *mut u8,
    cap: usize,
) -> c_int {
    if cap == 0 || out_buf.is_null() || (count > 0 && tracks.is_null()) {
        return -1;
    }

    let views = unsafe { track_slice(tracks, count) };
    let rated = views.iter().filter(|t| t.rating >= 4).count();
    let _title = views.first().map(|t| unsafe { field(t.title) });

    let out = unsafe { std::slice::from_raw_parts_mut(out_buf, cap) };
    let mut used = unsafe { emit_line(out, 0, "hello from the native Rust plugin") };
    let summary = format!("rust plugin: {count} tracks, {rated} rated 4+");
    used = unsafe { emit_line(out, used, &summary) };
    if used == 0 {
        return -2;
    }
    used as c_int
}

plugin_entry!(b"Rust Example\0", b"0.1.0\0", run);
