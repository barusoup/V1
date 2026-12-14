// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// C exports for background.goose (docs/reference.md §export fn: top-level,
// non-generic, explicit types, at most one typed result).
// Built as a shared library beside v1background.h:
//
//   goose build --shared --header v1background.h background_c.goose -o v1background.dll
//
// The host (Rust) calls goose_init(argc, argv) once before any export.
// Exports are not thread-safe across threads: call them from the thread
// that called goose_init, as in the other backend modules. The threaded
// kernels (frost_threads / bc7_threads) spawn their own worker pool per
// call and stop it before returning, so no pool state lives here.
//
// Flat C ABI (see v1background.h for the generated slice structs):
//
//   void v1_frost_rgba(uint8_t *data, int64_t len, uint32_t w, uint32_t h,
//                      float strength);
//     In-place frost of a w*h*4-byte RGBA8 buffer. A slice header is
//     passed by value, but its data pointer is shared with the caller,
//     so element writes through it land in the caller's buffer (the
//     lyrics module's v1ly_line_text writes through a u8[:] the same
//     way). No-op when w or h is 0, or when len != w*h*4: lengths are
//     validated before any kernel runs, because a Goose bounds-check
//     failure across the FFI boundary would abort the host process.
//
//   uint32_t v1_bc7_rgba(const uint8_t *data, int64_t len, uint32_t w,
//                        uint32_t h, uint8_t *out_data, int64_t out_len);
//     Encodes w*h*4 RGBA bytes into the caller buffer `out`, which must
//     hold at least ceil(w/4)*ceil(h/4)*16 bytes, and returns that byte
//     count. Returns 0 (writing nothing) when w or h is 0, when the
//     input length is not exactly w*h*4, or when `out` is too small.

import background;

// Overflow-safe expected byte count for a w-by-h RGBA8 image, or -1
// when w*h*4 would overflow i64. Callers compare it against a slice
// length (an i64), so an overflowing size can never match and the
// export becomes a no-op instead of trapping.
fn rgba_bytes(w: u32, h: u32) -> i64 {
    let wi = w as i64;
    let hi = h as i64;
    if wi <= 0 || hi <= 0 { return 0; }
    if wi > 2305843009213693951 / hi { return -1; }
    return wi * hi * 4;
}

// BC7 byte count ceil(w/4)*ceil(h/4)*16, or -1 on i64 overflow.
fn bc7_bytes(w: u32, h: u32) -> i64 {
    let bw = ceil_div(w, 4);
    let bh = ceil_div(h, 4);
    if bw <= 0 || bh <= 0 { return 0; }
    if bw > 576460752303423487 / bh { return -1; }
    return bw * bh * 16;
}

export fn v1_frost_rgba(rgba: u8[:], w: u32, h: u32, strength: f32) {
    let want = rgba_bytes(w, h);
    if want <= 0 || rgba.len != want { return; }
    // frost_threads takes u8[>..]&; a flat u8[:] slice cannot be passed
    // as one (the compiler rejects it). Copy in, run the threaded kernel
    // on the copy, then copy back elementwise: writes through the slice
    // data pointer land in the caller's buffer. One extra copy each way
    // is the price of the flat ABI.
    var work: u8[>..] = [];
    work.append(rgba);
    frost_threads(work, w, h, strength);
    var i: i64 = 0;
    while i < want {
        rgba[i] = work[i];
        i += 1;
    }
}

export fn v1_bc7_rgba(rgba: const u8[:], w: u32, h: u32, out: u8[:]) -> u32 {
    let want_in = rgba_bytes(w, h);
    if want_in <= 0 || rgba.len != want_in { return 0; }
    let want_out = bc7_bytes(w, h);
    if want_out <= 0 || out.len < want_out { return 0; }
    let encoded = bc7_threads(rgba, w, h);
    var i: i64 = 0;
    while i < want_out {
        out[i] = encoded[i];
        i += 1;
    }
    return want_out as u32;
}

fn main() {}
