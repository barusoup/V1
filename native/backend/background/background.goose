// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// The background frost pipeline: three-pass separable box blur plus adaptive
// luminance shade (frost), and the BC7 Mode 6 encoder that compresses the
// frosted RGBA8 frame to 1 byte/pixel for the GPU texture.
//
// Port of crates/v1-app/src/background.rs. Line citations below are to that
// file. Semantics parity (checked against the Rust source, not re-derived):
//
//   - frost(rgba:&mut [u8], width:u32, height:u32, strength:f32) (L1018):
//     strength clamped to [0,1]; sigma = strength * MAX_SIGMA (26.0, L33);
//     blur runs only when sigma >= 0.6; radii are boxes_for_gauss(sigma, 3)
//     (L1057), each r > 0 pass applied in order; then adaptive shade from the
//     L1034-L1053 block (see shade_factor/shade_serial). Alpha forced to 255.
//     No padding or cropping anywhere: width/height are the exact pixel dims
//     and the buffer is w*h*4 bytes (callers: still decode L714/L771, live
//     stream_animated frame L991, all on the decoded size capped by
//     MAX_SIDE=1280 / PLAYBACK_MAX_SIDE=720 long edge, L23/L25).
//   - box_blur_pass (L1078): separable, horizontal into temp then vertical
//     back into rgba; span = 2r+1, half = span/2 (integer), output =
//     (sum+half)/span with clamped (replicated) edge indices; only R,G,B are
//     blurred, temp alpha is written 255 (L1100-L1102) and the vertical pass
//     leaves alpha untouched, so after a pass alpha also reads 255.
//   - encode_bc7_rgba(rgba:&[u8], width:u32, height:u32) -> Vec<u8> (L1126):
//     bw=ceil(w/4), bh=ceil(h/4), out len = bw*bh*16; per 4x4 block edge
//     pixels replicate the last row/column (min(s, dim-1), L1138/L1140);
//     principal-axis endpoint fit and Mode 6 packing exactly as L1157-L1254.
//     Rust packs into u128; Goose has no u128, so the block is packed into
//     two u64 words (lo = bits 0..63, hi = bits 64..127) and emitted
//     little-endian, byte-identical to Rust's to_le_bytes() (L1254).
//     Rust test (L1315): 7x5 solid (120,180,240,255) -> 64 bytes, every
//     block byte0 & 0x7f == 0x40. The harness repeats that check.
//
// Threading (docs/reference.md section 22): workers are separate programs
// with their own copies of the globals; nothing is shared. Every job below
// therefore carries its own pixel band as a flat queue copy (struct BandJob
// holds a frozen u8[] like the mandelbrot sample's Row; a resizable-tail
// struct may never be an array element, so jobs are queued directly and
// results come back as BandResult values, reassembled by band
// index on the main program. Band height is BAND_ROWS (32) pixel rows for
// the blur/shade phases and BC7_BAND_ROWS (8 block rows = 32 pixel rows)
// for BC7 -- fat bands, never one row per job. The vertical blur phase
// carries a halo of `radius` rows above and below the band, replicated at
// the image edges exactly as the serial clamp does, so a band's output is
// independent of its neighbours and byte-equals the serial pass. One
// worker pool is spawned per threaded call and reused across frost's
// passes; quit sentinels (kind == -1, one per worker) end it. Threaded
// programs must be built with `goose build` (the JIT/TinyCC backend cannot
// place thread-local worker storage).
//
// ---- C export surface: paper design (not built; see report) ---------------
// Flat C functions for the Rust shell, callable once the host has run
// goose_init on its backend thread (exports are not thread-safe across
// threads, as in the other backend modules):
//
//   void v1_frost_rgba(uint8_t *rgba, uint32_t w, uint32_t h, float strength);
//     In-place, exactly Rust frost() (L1018). rgba holds w*h*4 bytes.
//   uint32_t v1_bc7_rgba(const uint8_t *rgba, uint32_t w, uint32_t h,
//                        uint8_t *out);
//     Writes ceil(w/4)*ceil(h/4)*16 BC7 bytes into the caller buffer `out`
//     and returns that byte count (0 when w or h is 0). Rust
//     encode_bc7_rgba() returns a Vec; the caller-buffer form matches the
//     other modules' flat-boundary rule (exports cannot hand back builders).
//
// Threaded kernels behind exports: PROBED WORKING. A temporary export
// wrapping frost_threads was built with `goose build --shared` (compiles
// and links with thread_fn workers present) and a small C host loaded the
// DLL, ran goose_init, and called the export twice on a 64x64 pattern:
// both calls returned the identical byte sum, so thread_spawn works from
// an export call on the host's goose_init thread. The exports above can
// therefore call frost_threads/bc7_threads directly; the serial kernels
// remain the golden reference and the fallback for tiny images.

import std;
import math;

// Rust L33: maximum Gaussian sigma at full frost strength, in working pixels.
let MAX_SIGMA: f32 = 26.0;
// Threaded band heights: blur/shade bands are this many pixel rows; BC7
// bands are this many 4x4 block rows (= BC7_BAND_ROWS*4 pixel rows).
let BAND_ROWS:     i64 = 32;
let BC7_BAND_ROWS: i64 = 8;

// ---- small helpers ----------------------------------------------------------

fn clamp_i64(v: i64, lo: i64, hi: i64) -> i64 {
    if v < lo { return lo; }
    if v > hi { return hi; }
    return v;
}

fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo { return lo; }
    if v > hi { return hi; }
    return v;
}

fn ceil_div(a: i64, b: i64) -> i64 {
    return (a + b - 1) / b;
}

// ---- serial kernels (mirror the Rust exactly) -------------------------------

// Rust L1057-L1076: Kovesi radii for 3 passes approximating a Gaussian.
fn boxes_for_gauss(sigma: f32, n: i64) -> i64[3] {
    var out: i64[3] = [0; 3];
    let w_ideal: f32 = sqrt((12.0 * sigma * sigma / n) + 1.0);
    var wl = floor(w_ideal) as i64;
    if wl % 2 == 0 { wl -= 1; }
    let wu = wl + 2;
    let m_ideal: f32 = (12.0 * sigma * sigma
        - (n as f32) * (wl as f32) * (wl as f32)
        - 4.0 * (n as f32) * (wl as f32)
        - 3.0 * (n as f32))
        / ((-4.0 * (wl as f32)) - 4.0);
    let m = round(m_ideal) as i64;
    var i: i64 = 0;
    while i < n && i < 3 {
        let w = if i < m { wl } else { wu };
        var r = (w - 1) / 2;
        if r < 0 { r = 0; }
        out[i] = r;
        i += 1;
    }
    return out;
}

// Rust L1078-L1122. Horizontal pass rgba -> temp, vertical pass temp -> rgba.
// Direct per-pixel sums (the Rust sliding window sums the same clamped
// terms, so the integer results are identical).
fn box_blur_serial(rgba: u8[>..]&, temp: u8[>..]&, width: u32, height: u32, radius: u32) {
    let w = width as i64;
    let h = height as i64;
    if w <= 0 || h <= 0 { return; }
    let r = radius as i64;
    temp.resize(w * h * 4, 0);
    let span = 2 * r + 1;
    let half = span / 2;
    // Horizontal (Rust L1083-L1103).
    var y: i64 = 0;
    while y < h {
        let row = y * w * 4;
        var x: i64 = 0;
        while x < w {
            var c: i64 = 0;
            while c < 3 {
                var sum: i64 = 0;
                var i = 0 - r;
                while i <= r {
                    let sx = clamp_i64(x + i, 0, w - 1);
                    sum += rgba[row + sx * 4 + c] as i64;
                    i += 1;
                }
                temp[row + x * 4 + c] = ((sum + half) / span) as u8;
                c += 1;
            }
            temp[row + x * 4 + 3] = 255;
            x += 1;
        }
        y += 1;
    }
    // Vertical (Rust L1104-L1121).
    let stride = w * 4;
    var x: i64 = 0;
    while x < w {
        var c: i64 = 0;
        while c < 3 {
            var yy: i64 = 0;
            while yy < h {
                var sum: i64 = 0;
                var i = 0 - r;
                while i <= r {
                    let sy = clamp_i64(yy + i, 0, h - 1);
                    sum += temp[sy * stride + x * 4 + c] as i64;
                    i += 1;
                }
                rgba[yy * stride + x * 4 + c] = ((sum + half) / span) as u8;
                yy += 1;
            }
            c += 1;
        }
        x += 1;
    }
}

// Rust L1034-L1047: adaptive shade from the every-16th-pixel luma mean.
// Weights 2126/7152/722 over 255*10000 (u64 in Rust; i64 here, same range).
fn shade_factor(rgba: const u8[:]) -> f32 {
    var luma_sum: i64 = 0;
    var samples:  i64 = 0;
    var px:       i64 = 0;
    while px + 2 < rgba.len {
        luma_sum += 2126 * (rgba[px] as i64) + 7152 * (rgba[px + 1] as i64)
            + 722 * (rgba[px + 2] as i64);
        samples += 1;
        px += 64;    // step_by(16) pixels = 64 bytes (Rust L1037)
    }
    var avg_luma: f32 = 0.5;
    if samples > 0 {
        avg_luma = (luma_sum as f32) / ((samples as f32) * 2550000.0);
    }
    return clamp_f32(0.68 - avg_luma * 0.30, 0.38, 0.68);
}

// Rust L1048-L1053: apply the shade to R,G,B (round, cap 255); alpha = 255.
fn shade_serial(rgba: u8[>..]&, shade: f32) {
    var px: i64 = 0;
    while px + 3 < rgba.len {
        var c: i64 = 0;
        while c < 3 {
            var v = round((rgba[px + c] as f32) * shade);
            if v > 255.0 { v = 255.0; }
            rgba[px + c] = v as u8;
            c += 1;
        }
        rgba[px + 3] = 255;
        px += 4;
    }
}

// Rust L1018-L1054: frost(rgba:&mut [u8], width, height, strength), in place.
fn frost_serial(rgba: u8[>..]&, width: u32, height: u32, strength: f32) {
    if width == 0 || height == 0 { return; }
    let strength = clamp_f32(strength, 0.0, 1.0);
    let sigma = strength * MAX_SIGMA;
    if sigma >= 0.6 {
        let radii = boxes_for_gauss(sigma, 3);
        var temp: u8[>..] = [];
        var i:    i64     = 0;
        while i < 3 {
            if radii[i] > 0 {
                box_blur_serial(rgba, temp, width, height, radii[i] as u32);
            }
            i += 1;
        }
    }
    let shade = shade_factor(rgba);
    shade_serial(rgba, shade);
}

// ---- BC7 Mode 6 --------------------------------------------------------------

// Rust L1218-L1221: quantize an endpoint channel to 7 bits + P-bit.
// Returns the pair packed as (v7 << 1) | p in one i64 for compactness.
fn q7(v: f32) -> i64 {
    var v8 = round(v) as i64;
    if v8 < 0 { v8 = 0; }
    if v8 > 255 { v8 = 255; }
    return ((v8 >> 1) << 1) | (v8 & 1);
}

// Encode one 4x4 block (Rust L1133-L1254) into out[dst..dst+16].
// `pix` holds pixel rows starting at global row band_y0, each row w*4 bytes;
// w/h are the full image dims, so edge replication clamps as in Rust.
fn bc7_block(pix: const u8[:], w: i64, h: i64, band_y0: i64,
             bx: i64, by: i64, out: u8[>..]&, dst: i64) {
    var blk:  f32[48] = [0.0; 48];   // 16 pixels x (r,g,b), Rust L1135
    var mean: f32[3]  = [0.0; 3];
    var py:   i64     = 0;
    while py < 4 {
        var sy = by * 4 + py;
        if sy > h - 1 { sy = h - 1; }
        var px: i64 = 0;
        while px < 4 {
            var sx = bx * 4 + px;
            if sx > w - 1 { sx = w - 1; }
            let off = ((sy - band_y0) * w + sx) * 4;
            let k = (py * 4 + px) * 3;
            blk[k] = pix[off] as f32;
            blk[k + 1] = pix[off + 1] as f32;
            blk[k + 2] = pix[off + 2] as f32;
            mean[0] += blk[k];
            mean[1] += blk[k + 1];
            mean[2] += blk[k + 2];
            px += 1;
        }
        py += 1;
    }
    mean[0] /= 16.0;
    mean[1] /= 16.0;
    mean[2] /= 16.0;

    // Farthest-from-mean, then farthest-from-that (Rust L1158-L1177).
    var far0:  i64 = 0;
    var max_d: f32 = -1.0;
    var i:     i64 = 0;
    while i < 16 {
        let d0 = blk[i * 3] - mean[0];
        let d1 = blk[i * 3 + 1] - mean[1];
        let d2 = blk[i * 3 + 2] - mean[2];
        let d = d0 * d0 + d1 * d1 + d2 * d2;
        if d > max_d { max_d = d; far0 = i; }
        i += 1;
    }
    var far1 = far0;
    max_d = -1.0;
    i = 0;
    while i < 16 {
        let d0 = blk[i * 3] - blk[far0 * 3];
        let d1 = blk[i * 3 + 1] - blk[far0 * 3 + 1];
        let d2 = blk[i * 3 + 2] - blk[far0 * 3 + 2];
        let d = d0 * d0 + d1 * d1 + d2 * d2;
        if d > max_d { max_d = d; far1 = i; }
        i += 1;
    }

    let dir0 = blk[far1 * 3] - blk[far0 * 3];
    let dir1 = blk[far1 * 3 + 1] - blk[far0 * 3 + 1];
    let dir2 = blk[far1 * 3 + 2] - blk[far0 * 3 + 2];
    let len_sq = dir0 * dir0 + dir1 * dir1 + dir2 * dir2;

    var ep0:     f32[3] = [blk[far0 * 3], blk[far0 * 3 + 1], blk[far0 * 3 + 2]];
    var ep1:     f32[3] = [blk[far1 * 3], blk[far1 * 3 + 1], blk[far1 * 3 + 2]];
    var indices: u8[16] = [0; 16];

    if len_sq > 0.0001 {
        var ts: f32[16] = [0.0; 16];
        // Seed min/max with t[0]; Rust seeds with +/-INFINITY (L1187-L1188),
        // which the first iteration always overwrites.
        var min_t: f32 = ((blk[0] - mean[0]) * dir0
            + (blk[1] - mean[1]) * dir1
            + (blk[2] - mean[2]) * dir2) / len_sq;
        var max_t = min_t;
        i = 0;
        while i < 16 {
            let t = ((blk[i * 3] - mean[0]) * dir0
                + (blk[i * 3 + 1] - mean[1]) * dir1
                + (blk[i * 3 + 2] - mean[2]) * dir2) / len_sq;
            ts[i] = t;
            if t < min_t { min_t = t; }
            if t > max_t { max_t = t; }
            i += 1;
        }
        ep0[0] = clamp_f32(mean[0] + min_t * dir0, 0.0, 255.0);
        ep0[1] = clamp_f32(mean[1] + min_t * dir1, 0.0, 255.0);
        ep0[2] = clamp_f32(mean[2] + min_t * dir2, 0.0, 255.0);
        ep1[0] = clamp_f32(mean[0] + max_t * dir0, 0.0, 255.0);
        ep1[1] = clamp_f32(mean[1] + max_t * dir1, 0.0, 255.0);
        ep1[2] = clamp_f32(mean[2] + max_t * dir2, 0.0, 255.0);
        var span = max_t - min_t;
        if span < 0.00001 { span = 0.00001; }
        i = 0;
        while i < 16 {
            var q = round(((ts[i] - min_t) / span) * 15.0) as i64;
            if q < 0 { q = 0; }
            if q > 15 { q = 15; }
            indices[i] = q as u8;
            i += 1;
        }
    }

    // Anchor pixel 0 must have MSB 0 (Rust L1210-L1216).
    if indices[0] >= 8 {
        var c: i64 = 0;
        while c < 3 {
            let t = ep0[c];
            ep0[c] = ep1[c];
            ep1[c] = t;
            c += 1;
        }
        i = 0;
        while i < 16 {
            indices[i] = 15 - indices[i];
            i += 1;
        }
    }

    // Pack Mode 6, Rust L1222-L1254, as two u64 words instead of u128.
    let r0p = q7(ep0[0]);
    let g0p = q7(ep0[1]);
    let b0p = q7(ep0[2]);
    let r1p = q7(ep1[0]);
    let g1p = q7(ep1[1]);
    let b1p = q7(ep1[2]);
    var lo: u64 = 0x40;
    lo |= ((r0p >> 1) as u64) << 7;
    lo |= ((r1p >> 1) as u64) << 14;
    lo |= ((g0p >> 1) as u64) << 21;
    lo |= ((g1p >> 1) as u64) << 28;
    lo |= ((b0p >> 1) as u64) << 35;
    lo |= ((b1p >> 1) as u64) << 42;
    lo |= 127 << 49;                    // A0 (Rust L1229)
    lo |= 127 << 56;                    // A1 (Rust L1230)
    lo |= ((r0p & 1) as u64) << 63;     // P0
    var hi: u64 = (r1p & 1) as u64;     // P1 at bit 64
    hi |= ((indices[0] & 7) as u64) << 1;
    i = 1;
    while i < 16 {
        hi |= ((indices[i] & 15) as u64) << (4 + (i - 1) * 4);
        i += 1;
    }
    var b: i64 = 0;
    while b < 8 {
        out[dst + b] = (lo >> (b * 8)) as u8;
        out[dst + 8 + b] = (hi >> (b * 8)) as u8;
        b += 1;
    }
}

// Rust L1126: encode_bc7_rgba(rgba:&[u8], width, height) -> Vec<u8>.
fn bc7_serial(rgba: const u8[:], width: u32, height: u32) -> u8[>..] {
    let w = width as i64;
    let h = height as i64;
    let bw = ceil_div(w, 4);
    let bh = ceil_div(h, 4);
    var out: u8[>..] = [];
    out.resize(bw * bh * 16, 0);
    var by: i64 = 0;
    while by < bh {
        var bx: i64 = 0;
        while bx < bw {
            bc7_block(rgba, w, h, 0, bx, by, out, (by * bw + bx) * 16);
            bx += 1;
        }
        by += 1;
    }
    return out;
}

// ---- threaded kernels --------------------------------------------------------
// One job type for every phase; `kind` selects the work:
//   0 horizontal box-blur rows y0..y1 (pixels = those rows of the source)
//   1 vertical box-blur rows y0..y1   (pixels = halo rows src_y0..src_y1 of
//                                      the horizontally blurred image)
//   2 shade rows y0..y1               (pixels = those rows, shade field)
//   3 BC7 block rows y0..y1           (pixels = pixel rows y0*4..min(h,y1*4))
//  -1 quit sentinel (one per worker)
// Results carry the job's band index; the caller places band i's bytes at
// the offset its own band layout dictates, so arrival order does not matter.

struct BandJob {
    kind:   i64,
    idx:    i64,
    w:      i64,
    h:      i64,
    y0:     i64,
    y1:     i64,
    src_y0: i64,
    radius: i64,
    shade:  f32,
    pixels: u8[>..],
}

struct BandResult { idx: i64, pixels: u8[>..] }

// Horizontal blur of whole rows held in `pix` (rows are w*4 bytes).
fn horiz_rows(pix: const u8[:], w: i64, rows: i64, radius: i64) -> u8[>..] {
    var out: u8[>..] = [];
    out.resize(rows * w * 4, 0);
    let span = 2 * radius + 1;
    let half = span / 2;
    var y: i64 = 0;
    while y < rows {
        let row = y * w * 4;
        var x: i64 = 0;
        while x < w {
            var c: i64 = 0;
            while c < 3 {
                var sum: i64 = 0;
                var i = 0 - radius;
                while i <= radius {
                    let sx = clamp_i64(x + i, 0, w - 1);
                    sum += pix[row + sx * 4 + c] as i64;
                    i += 1;
                }
                out[row + x * 4 + c] = ((sum + half) / span) as u8;
                c += 1;
            }
            out[row + x * 4 + 3] = 255;
            x += 1;
        }
        y += 1;
    }
    return out;
}

// Vertical blur for output rows y0..y1 from halo rows starting at src_y0.
// Global clamping (0..h-1) matches the serial pass at the image edges; in
// the interior the halo supplies every row the sum touches.
fn vert_rows(pix: const u8[:], w: i64, h: i64, y0: i64, y1: i64,
             src_y0: i64, radius: i64) -> u8[>..] {
    var out: u8[>..] = [];
    out.resize((y1 - y0) * w * 4, 0);
    let span = 2 * radius + 1;
    let half = span / 2;
    var y = y0;
    while y < y1 {
        let orow = (y - y0) * w * 4;
        var x: i64 = 0;
        while x < w {
            var c: i64 = 0;
            while c < 3 {
                var sum: i64 = 0;
                var i = 0 - radius;
                while i <= radius {
                    let sy = clamp_i64(y + i, 0, h - 1);
                    sum += pix[(sy - src_y0) * w * 4 + x * 4 + c] as i64;
                    i += 1;
                }
                out[orow + x * 4 + c] = ((sum + half) / span) as u8;
                c += 1;
            }
            x += 1;
        }
        y += 1;
    }
    return out;
}

// Shade whole rows held in `pix`; same arithmetic as shade_serial.
fn shade_rows(pix: const u8[:], shade: f32) -> u8[>..] {
    var out: u8[>..] = [];
    out.resize(pix.len, 0);
    var px: i64 = 0;
    while px + 3 < pix.len {
        var c: i64 = 0;
        while c < 3 {
            var v = round((pix[px + c] as f32) * shade);
            if v > 255.0 { v = 255.0; }
            out[px + c] = v as u8;
            c += 1;
        }
        out[px + 3] = 255;
        px += 4;
    }
    return out;
}

// BC7 for block rows y0..y1; `pix` starts at global pixel row y0*4.
fn bc7_rows(pix: const u8[:], w: i64, h: i64, y0: i64, y1: i64) -> u8[>..] {
    let bw = ceil_div(w, 4);
    var out: u8[>..] = [];
    out.resize((y1 - y0) * bw * 16, 0);
    var by = y0;
    while by < y1 {
        var bx: i64 = 0;
        while bx < bw {
            bc7_block(pix, w, h, y0 * 4, bx, by, out, ((by - y0) * bw + bx) * 16);
            bx += 1;
        }
        by += 1;
    }
    return out;
}

thread_fn band_worker() {
    loop {
        let job = qget<BandJob>();
        if job.kind < 0 { break; }
        var out: u8[>..] = [];
        if job.kind == 0 {
            out = horiz_rows(job.pixels, job.w, job.y1 - job.y0, job.radius);
        } else if job.kind == 1 {
            out = vert_rows(job.pixels, job.w, job.h, job.y0, job.y1,
                            job.src_y0, job.radius);
        } else if job.kind == 2 {
            out = shade_rows(job.pixels, job.shade);
        } else {
            out = bc7_rows(job.pixels, job.w, job.h, job.y0, job.y1);
        }
        qput(BandResult { idx: job.idx, pixels: copy(out) });
    }
}

fn pool_start() -> i64[>..] {
    var ids: i64[>..] = [];
    var n = hardware_threads();
    if n < 1 { n = 1; }
    var i: i64 = 0;
    while i < n {
        ids.push(thread_spawn(band_worker));
        i += 1;
    }
    return ids;
}

fn pool_stop(ids: const i64[:]) {
    var i: i64 = 0;
    while i < ids.len {
        qput(BandJob { kind: -1, idx: 0, w: 0, h: 0, y0: 0, y1: 0,
                       src_y0: 0, radius: 0, shade: 0.0, pixels: [] });
        i += 1;
    }
    i = 0;
    while i < ids.len {
        thread_wait(ids[i]);
        i += 1;
    }
}

// Collect `njobs` results (jobs are queued directly by the caller, since a
// resizable-tail struct may never be an array element). Results land in one
// flat buffer in arrival order; order/lens map band index to its segment.
fn collect(njobs: i64) -> u8[>..], i64[>..], i64[>..] {
    var buf:   u8[>..]  = [];
    var order: i64[>..] = [];
    var lens:  i64[>..] = [];
    order.resize(njobs, -1);
    lens.resize(njobs, 0);
    var i: i64 = 0;
    while i < njobs {
        let r = qget<BandResult>();
        order[r.idx] = buf.len;
        lens[r.idx] = r.pixels.len;
        buf.append(r.pixels);
        i += 1;
    }
    return buf, order, lens;
}

// Copy band b's collected segment into dst at byte offset off.
fn place(dst: u8[>..]&, buf: const u8[:], order: const i64[:], lens: const i64[:], b: i64, off: i64) {
    copy_from(dst[off..off + lens[b]], buf[order[b]..order[b] + lens[b]]);
}

fn band_copy(band: const u8[:], a: i64, b: i64) -> u8[>..] {
    var out: u8[>..] = [];
    if b > a { out.append(band[a..b]); }
    return out;
}

// One box-blur pass on an existing pool: horizontal bands rgba -> temp,
// then vertical bands (with radius halos) temp -> rgba. Same spans and
// clamps as Rust L1078-L1122.
fn box_blur_bands(rgba: u8[>..]&, temp: u8[>..]&, w: i64, h: i64, r: i64) {
    // The serial vertical pass never writes alpha (Rust L1107-L1120 touches
    // channels 0..3 only), so rgba's alpha survives a pass untouched. The
    // banded vertical results carry no alpha; save and restore it here.
    var saved_alpha: u8[>..] = [];
    saved_alpha.append(rgba);
    temp.resize(w * h * 4, 0);
    let nb = ceil_div(h, BAND_ROWS);
    var b: i64 = 0;
    while b < nb {
        let y0 = b * BAND_ROWS;
        var y1 = y0 + BAND_ROWS;
        if y1 > h { y1 = h; }
        qput(BandJob { kind: 0, idx: b, w: w, h: h, y0: y0, y1: y1,
                       src_y0: 0, radius: r, shade: 0.0,
                       pixels: band_copy(rgba, y0 * w * 4, y1 * w * 4) });
        b += 1;
    }
    var buf, order, lens = collect(nb);
    b = 0;
    while b < nb {
        place(temp, buf, order, lens, b, b * BAND_ROWS * w * 4);
        b += 1;
    }
    b = 0;
    while b < nb {
        let y0 = b * BAND_ROWS;
        var y1 = y0 + BAND_ROWS;
        if y1 > h { y1 = h; }
        var src_y0 = y0 - r;
        if src_y0 < 0 { src_y0 = 0; }
        var src_y1 = y1 + r;
        if src_y1 > h { src_y1 = h; }
        qput(BandJob { kind: 1, idx: b, w: w, h: h, y0: y0, y1: y1,
                       src_y0: src_y0, radius: r, shade: 0.0,
                       pixels: band_copy(temp, src_y0 * w * 4, src_y1 * w * 4) });
        b += 1;
    }
    buf, order, lens = collect(nb);
    b = 0;
    while b < nb {
        place(rgba, buf, order, lens, b, b * BAND_ROWS * w * 4);
        b += 1;
    }
    var px: i64 = 3;
    while px < rgba.len {
        rgba[px] = saved_alpha[px];
        px += 4;
    }
}

// Rust L1078 box_blur_pass(), threaded (spawns and stops its own pool).
fn box_blur_threads(rgba: u8[>..]&, temp: u8[>..]&, width: u32, height: u32, radius: u32) {
    let w = width as i64;
    let h = height as i64;
    if w <= 0 || h <= 0 { return; }
    let ids = pool_start();
    box_blur_bands(rgba, temp, w, h, radius as i64);
    pool_stop(ids);
}

// Rust L1018 frost(), threaded: same radii and shade factor as the serial
// version; the shade mean is a small serial reduction on the main program
// (Rust L1034-L1047), the blur passes and the shade apply run in bands.
fn frost_threads(rgba: u8[>..]&, width: u32, height: u32, strength: f32) {
    if width == 0 || height == 0 { return; }
    let w = width as i64;
    let h = height as i64;
    let strength = clamp_f32(strength, 0.0, 1.0);
    let sigma = strength * MAX_SIGMA;
    var temp: u8[>..] = [];
    let ids = pool_start();
    if sigma >= 0.6 {
        let radii = boxes_for_gauss(sigma, 3);
        var i: i64 = 0;
        while i < 3 {
            if radii[i] > 0 {
                box_blur_bands(rgba, temp, w, h, radii[i]);
            }
            i += 1;
        }
    }
    let shade = shade_factor(rgba);
    let nb = ceil_div(h, BAND_ROWS);
    var b: i64 = 0;
    while b < nb {
        let y0 = b * BAND_ROWS;
        var y1 = y0 + BAND_ROWS;
        if y1 > h { y1 = h; }
        qput(BandJob { kind: 2, idx: b, w: w, h: h, y0: y0, y1: y1,
                       src_y0: 0, radius: 0, shade: shade,
                       pixels: band_copy(rgba, y0 * w * 4, y1 * w * 4) });
        b += 1;
    }
    var buf, order, lens = collect(nb);
    b = 0;
    while b < nb {
        place(rgba, buf, order, lens, b, b * BAND_ROWS * w * 4);
        b += 1;
    }
    pool_stop(ids);
}

// Rust L1126 encode_bc7_rgba(), threaded over block-row bands of
// BC7_BAND_ROWS block rows (32 pixel rows). Each job carries its pixel rows.
fn bc7_threads(rgba: const u8[:], width: u32, height: u32) -> u8[>..] {
    let w = width as i64;
    let h = height as i64;
    if w <= 0 || h <= 0 { return []; }
    let bw = ceil_div(w, 4);
    let bh = ceil_div(h, 4);
    let nb = ceil_div(bh, BC7_BAND_ROWS);
    let ids = pool_start();
    var b: i64 = 0;
    while b < nb {
        let y0 = b * BC7_BAND_ROWS;
        var y1 = y0 + BC7_BAND_ROWS;
        if y1 > bh { y1 = bh; }
        var py1 = y1 * 4;
        if py1 > h { py1 = h; }
        qput(BandJob { kind: 3, idx: b, w: w, h: h, y0: y0, y1: y1,
                       src_y0: 0, radius: 0, shade: 0.0,
                       pixels: band_copy(rgba, y0 * 4 * w * 4, py1 * w * 4) });
        b += 1;
    }
    var buf, order, lens = collect(nb);
    pool_stop(ids);
    var out: u8[>..] = [];
    out.resize(bw * bh * 16, 0);
    b = 0;
    while b < nb {
        place(out, buf, order, lens, b, b * BC7_BAND_ROWS * bw * 16);
        b += 1;
    }
    return out;
}

fn main() {}
