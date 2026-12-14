// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// The spectrum behind the lyric page: the sound being output, through an FFT, folded into
// log-spaced bands with meter-like ballistics.
//
// Port of crates/v1-app/src/spectrum.rs (220 lines). Line citations below are to that file.
// Same FFT algorithm and sign convention (negative exponent, twiddle = (cos, sin) of
// -TAU*k/N, Rust lines 54-59 and 119-136), same Hann window (lines 60-63), same band
// edges (lines 146-152), same smoothing constants (lines 21-27, 101-109).
//
// This is a scalar CPU kernel by design: one 4096-point FFT per audio frame is far too
// small for thread or GPU dispatch overhead, so there are deliberately no thread_fn
// workers here. band_targets is kept as a pure per-band reduction over the finished FFT
// (each band reads only re/im and writes only its own slot), so it could be parallelised
// across bands later by splitting the band loop without changing any result.

import std;
import math;

// Rust line 13: FFT length. At 48 kHz this is 85 ms of sound and 11.7 Hz per bin.
let FFT_LEN: i64 = 4096;
// Rust line 15: number of bands, low to high.
let BANDS: i64 = 36;
// Rust line 17: low edge of the band span, Hz.
let LOW_HZ: f32 = 35.0;
// Rust line 18: high edge of the band span, Hz.
let HIGH_HZ: f32 = 16000.0;
// Rust line 21: tilt in dB per octave, pivoting at 1 kHz (line 167).
let TILT_DB_PER_OCTAVE: f32 = 3.5;
// Rust lines 23-24: display range, dBFS (after tilt) mapped onto 0..1 (line 168).
let FLOOR_DB: f32 = -64.0;
let CEIL_DB:  f32 = -14.0;
// Rust lines 26-27: ballistics -- near-instant rise, short fall (lines 103-104).
let ATTACK_S:  f32 = 0.008;
let RELEASE_S: f32 = 0.06;
// Rust line 9: std::f32::consts::TAU, as f32 (math.TAU in Goose stdlib is f64).
let TAUF: f32 = 6.283185307179586;

// Rust lines 29-40. Fixed-size arrays: a Spectrum is one flat block, no allocation after
// construction (Rust: "Everything is preallocated", line 7). Passed by reference
// (Spectrum&) everywhere, because a by-value fixed-size struct would copy silently.
struct Spectrum {
    window:   f32[4096],
    re:       f32[4096],
    im:       f32[4096],
    reversed: i64[4096],
    tw_re:    f32[2048],
    tw_im:    f32[2048],
    levels:   f32[36],
    samples:  f32[4096],
}

// Rust lines 49-73 (new). Bit reversal: Rust line 52 is
// i.reverse_bits() >> (32 - bits) with bits = trailing_zeros(4096) = 12 (line 50);
// the loop below is that permutation computed directly.
fn new_spectrum() -> Spectrum {
    var s = Spectrum { .. };
    var i: i64 = 0;
    while i < 4096 {
        var r: i64 = 0;
        var x = i;
        var b: i64 = 0;
        while b < 12 {
            r = (r << 1) | (x & 1);
            x >>= 1;
            b += 1;
        }
        s.reversed[i] = r;
        i += 1;
    }
    // Twiddles (Rust lines 54-59): (-TAU * k / FFT_LEN).sin_cos() -> (cos, sin).
    var k: i64 = 0;
    while k < 2048 {
        let ang: f32 = -TAUF * k / 4096.0;
        s.tw_re[k] = cos(ang);
        s.tw_im[k] = sin(ang);
        k += 1;
    }
    // Hann window (Rust lines 60-63).
    i = 0;
    while i < 4096 {
        s.window[i] = 0.5 - 0.5 * cos(TAUF * i / 4095.0);
        i += 1;
    }
    return s;
}

// Rust lines 80-82: whether anything is still showing (rising, or falling back to rest).
fn active(s: Spectrum&) -> bool {
    var i: i64 = 0;
    while i < 36 {
        if s.levels[i] > 0.002 { return true; }
        i += 1;
    }
    return false;
}

// Rust lines 85-89: analyse samples at `rate` Hz, advancing the bands by `dt` seconds.
// Rust does rate.max(1) (line 87) before converting to f32.
fn analyse(s: Spectrum&, rate: u32, dt: f32) {
    let r: u32 = if rate < 1 { 1 } else { rate };
    let targets = band_targets(s, r);
    advance(s, targets, dt);
}

// Rust lines 92-94: let everything fall back to rest, as if the sound had stopped.
fn decay(s: Spectrum&, dt: f32) {
    var targets: f32[36] = [0.0; 36];
    advance(s, targets, dt);
}

// Rust lines 97-99: set the bands directly (for --shot, which has no sound).
fn set_levels(s: Spectrum&, levels: f32[36]) {
    s.levels = levels;
}

// Rust lines 101-109: exponential attack/release smoothing, dt clamped to [0, 0.1].
fn advance(s: Spectrum&, targets: f32[36], dt_in: f32) {
    let dt = clamp(dt_in, 0.0, 0.1);
    let attack = 1.0 - exp(-dt / ATTACK_S);
    let release = 1.0 - exp(-dt / RELEASE_S);
    var i: i64 = 0;
    while i < 36 {
        let k = if targets[i] > s.levels[i] { attack } else { release };
        s.levels[i] += k * (targets[i] - s.levels[i]);
        i += 1;
    }
}

// Rust lines 142-145: magnitude of one bin, clamped to the last bin below Nyquist
// (nyquist_bin = FFT_LEN/2 - 1, line 141), normalised so a full-scale sine reads as 1.
fn magnitude(s: Spectrum&, bin_in: i64, norm: f32) -> f32 {
    var bin = bin_in;
    if bin > 2047 { bin = 2047; }
    return sqrt(s.re[bin] * s.re[bin] + s.im[bin] * s.im[bin]) * norm;
}

// Rust lines 112-170: window, in-place radix-2 FFT, then fold bins into 36 log bands.
// Cast note: Rust `as usize` on the floored values (lines 151-152, 157) truncates toward
// zero. Goose `as i64` from f32 also truncates toward zero (docs/reference.md, "Casts"),
// and is range-checked only in debug builds; the values here are floors of non-negative
// quotients well inside i64, so `as i64` is the faithful conversion. Where a plain int
// index is merely re-typed (already proved in range by construction), `as!` is used in
// the test harness only.
fn band_targets(s: Spectrum&, rate: f32) -> f32[36] {
    var out: f32[36] = [0.0; 36];
    // Window then FFT in place, bit-reversed order (Rust lines 114-118).
    var i: i64 = 0;
    while i < 4096 {
        let j = s.reversed[i];
        s.re[j] = s.samples[i] * s.window[i];
        s.im[j] = 0.0;
        i += 1;
    }
    // Iterative Cooley-Tukey butterflies (Rust lines 119-136).
    var size: i64 = 2;
    while size <= 4096 {
        let half = size / 2;
        let step = 4096 / size;
        var start: i64 = 0;
        while start < 4096 {
            var k: i64 = 0;
            while k < half {
                let wr = s.tw_re[k * step];
                let wi = s.tw_im[k * step];
                let a = start + k;
                let b = start + k + half;
                let tr = s.re[b] * wr - s.im[b] * wi;
                let ti = s.re[b] * wi + s.im[b] * wr;
                s.re[b] = s.re[a] - tr;
                s.im[b] = s.im[a] - ti;
                s.re[a] += tr;
                s.im[a] += ti;
                k += 1;
            }
            start += size;
        }
        size *= 2;
    }

    // Rust lines 138-145. norm: Hann coherent gain is 0.5, hence 2.0 / (4096 * 0.5).
    let norm:   f32 = 2.0 / (4096.0 * 0.5);
    let bin_hz: f32 = rate / 4096.0;
    let ratio:  f32 = HIGH_HZ / LOW_HZ;
    // Per-band fold (Rust lines 147-169). Each band depends only on re/im and its own
    // slot, which is what would make this loop parallelisable later (see header note).
    var band: i64 = 0;
    while band < 36 {
        let lo_hz:     f32 = LOW_HZ * pow(ratio, (band as f32) / 36.0);
        let hi_hz:     f32 = LOW_HZ * pow(ratio, ((band + 1) as f32) / 36.0);
        let centre_hz: f32 = sqrt(lo_hz * hi_hz);
        let lo = floor(lo_hz / bin_hz) as i64;
        let hi = ceil(hi_hz / bin_hz) as i64;
        var amplitude: f32 = 0.0;
        if hi <= lo + 1 {
            // Band narrower than a bin: interpolate at the centre (Rust lines 155-160).
            let pos: f32 = centre_hz / bin_hz;
            let bi = floor(pos) as i64;
            let f: f32 = pos - bi;
            amplitude = magnitude(s, bi, norm) * (1.0 - f) + magnitude(s, bi + 1, norm) * f;
        } else {
            // Widest bin in the band (Rust lines 161-165).
            var bin = lo;
            while bin < hi {
                let m = magnitude(s, bin, norm);
                if m > amplitude { amplitude = m; }
                bin += 1;
            }
        }
        let amp = if amplitude > 0.000000001 { amplitude } else { 0.000000001 };
        let db: f32 = 20.0 * log10(amp) + TILT_DB_PER_OCTAVE * log2(centre_hz / 1000.0);
        out[band] = clamp((db - FLOOR_DB) / (CEIL_DB - FLOOR_DB), 0.0, 1.0);
        band += 1;
    }
    return out;
}

// ---- C export surface -------------------------------------------------------
// Exports cannot take builders and flat fixed-size structs return by value, so the
// 36 smoothed levels travel in one flat struct. Smoothing state is threaded through
// the caller: pass the previous call's levels back in as `prev` (all zero at first),
// exactly as Rust keeps `levels` inside the Spectrum (Rust lines 36-37, 101-109).
// `samples` shorter than 4096 is zero-padded; longer is truncated -- Rust always has
// exactly FFT_LEN samples (line 71). Note this one-shot export rebuilds the window
// and twiddle tables per call (4096 cosines); the Rust shell's long-lived Spectrum
// does not. A stateful C handle would be the next step if this is called per frame.

struct V1Bands { v: f32[36] }

export "v1_spectrum_bands" fn v1_spectrum_bands(
    samples: const f32[:],
    rate:    u32,
    prev:    V1Bands,
    dt:      f32,
) -> V1Bands {
    var s = new_spectrum();
    s.levels = prev.v;
    var i: i64 = 0;
    while i < 4096 && i < samples.len {
        s.samples[i] = samples[i];
        i += 1;
    }
    analyse(s, rate, dt);
    return V1Bands { v: s.levels };
}

fn main() {}
