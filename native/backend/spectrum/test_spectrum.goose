// test_spectrum.goose -- standalone harness for spectrum.goose.
// Both Rust tests from crates/v1-app/src/spectrum.rs (lines 188-219) with the same
// inputs, asserts and tolerances, plus one derived case and a C-export smoke check.
// Prints PASS/FAIL per case, exits nonzero on any failure.
// Run: goose build test_spectrum.goose && ./test_spectrum

import spectrum;
import std;
import math;

var failures: i64 = 0;
var checks:   i64 = 0;

fn check(ok: bool, name: const u8[:]) {
    checks += 1;
    if ok {
        print("PASS ", name);
    } else {
        failures += 1;
        print("FAIL ", name);
    }
}

// Rust tone() helper (lines 177-186): sine at hz, amplitude, rate, analysed 60 times
// at dt = 1/60 so the attack smoother has converged.
fn tone(hz: f32, rate: u32, amplitude: f32) -> Spectrum {
    var s = new_spectrum();
    var i: i64 = 0;
    while i < 4096 {
        s.samples[i] = amplitude * sin(TAUF * hz * i / rate);
        i += 1;
    }
    var n: i64 = 0;
    while n < 60 {
        analyse(s, rate, 1.0 / 60.0);
        n += 1;
    }
    return s;
}

fn loudest_band(s: Spectrum&) -> i64 {
    var best: i64 = 0;
    var i:    i64 = 1;
    while i < 36 {
        if s.levels[i] >= s.levels[best] { best = i; }
        i += 1;
    }
    return best;
}

// Rust lines 192-207 for one tone frequency (band+/-1, loudest > 0.4, far band < 0.05).
fn tone_case(hz: f32, expected: i64, name: const u8[:]) {
    var s = tone(hz, 48000, 0.05);
    let loud = loudest_band(s);
    var diff = loud - expected;
    if diff < 0 { diff = 0 - diff; }
    check(diff <= 1, name);
    if diff > 1 { print("  ", hz, " Hz lit band ", loud, ", expected ", expected, " levels=", s.levels); }
    check(s.levels[loud] > 0.4, name);
    let far: i64 = if loud > 18 { 0 } else { 35 };
    check(s.levels[far] < 0.05, name);
    if s.levels[far] >= 0.05 { print("  ", hz, " Hz leaks: far band ", far, " = ", s.levels[far]); }
}

fn main() {
    // Rust test a_tone_lights_the_band_it_falls_in (lines 189-208): 60, 440, 5000 Hz.
    // Expected band by Rust's formula (line 198), computed here in f32 log (natural):
    //   floor(ln(hz/35) / ln(16000/35) * 36)  ->  60 Hz: 3, 440 Hz: 14, 5000 Hz: 29.
    tone_case(60.0, floor(log(60.0 / 35.0) / log(16000.0 / 35.0) * 36.0) as i64, "tone 60 Hz in expected band (+/-1), loud, far dark");
    tone_case(440.0, floor(log(440.0 / 35.0) / log(16000.0 / 35.0) * 36.0) as i64, "tone 440 Hz in expected band (+/-1), loud, far dark");
    tone_case(5000.0, floor(log(5000.0 / 35.0) / log(16000.0 / 35.0) * 36.0) as i64, "tone 5000 Hz in expected band (+/-1), loud, far dark");

    // Derived extra case (not in Rust): a 200 Hz tone at 48 kHz, amplitude 0.05.
    // Derivation from Rust's band-edge table (lines 146-149, 197-198):
    //   ratio  = HIGH_HZ / LOW_HZ = 16000 / 35 = 457.142857
    //   band   = floor(ln(hz / LOW_HZ) / ln(ratio) * BANDS)
    //          = floor(ln(200 / 35) / ln(457.142857) * 36)
    //          = floor(1.742969 / 6.124683 * 36) = floor(10.2444) = 10
    // So 200 Hz should light band 10 (+/-1, same tolerance as Rust), with the same
    // > 0.4 loudest and < 0.05 far-band asserts.
    let derived = floor(log(200.0 / 35.0) / log(16000.0 / 35.0) * 36.0) as i64;
    check(derived == 10, "derived expected band for 200 Hz is 10");
    tone_case(200.0, derived, "derived tone 200 Hz in band 10 (+/-1), loud, far dark");

    // Rust test silence_is_dark_and_decay_returns_to_rest (lines 210-219).
    var s = tone(440.0, 48000, 0.5);
    check(active(s), "440 Hz at 0.5 is active");
    var i: i64 = 0;
    while i < 4096 {
        s.samples[i] = 0.0;
        i += 1;
    }
    var n: i64 = 0;
    while n < 240 {
        analyse(s, 48000, 1.0 / 60.0);
        n += 1;
    }
    check(!active(s), "silence decays to rest after 240 frames");
    if active(s) { print("  levels=", s.levels); }

    // C export smoke check: thread prev levels through v1_spectrum_bands 60 times
    // with a 440 Hz tone and confirm band 14 (+/-1) lights, as in Rust.
    var raw = new_spectrum();
    i = 0;
    while i < 4096 {
        raw.samples[i] = 0.05 * sin(TAUF * 440.0 * i / 48000.0);
        i += 1;
    }
    var bands = V1Bands { v: [0.0; 36] };
    n = 0;
    while n < 60 {
        bands = v1_spectrum_bands(raw.samples, 48000, bands, 1.0 / 60.0);
        n += 1;
    }
    var best: i64 = 0;
    i = 1;
    while i < 36 {
        if bands.v[i] >= bands.v[best] { best = i; }
        i += 1;
    }
    var d = best - 14;
    if d < 0 { d = 0 - d; }
    check(d <= 1 && bands.v[best] > 0.4, "v1_spectrum_bands 440 Hz lights band 14");

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
