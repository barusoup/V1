// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// test_theme.goose -- standalone harness for theme.goose. Mirrors the six
// Rust tests in crates/v1-app/src/theme.rs (lines 520-607) exactly, plus
// checks through the C export surface. Prints PASS/FAIL per case and
// exits nonzero if any case fails.
// Run: goose build test_theme.goose && ./test_theme

import theme;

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

fn diff1(a: u8, b: u8) -> i64 {
    var d: i64 = a - b;
    if d < 0 { d = -d; }
    return d;
}

fn main() {
    // 1. the_default_palette_is_the_shipped_black_and_grey
    let palette = palette_default();
    check(rgba_eq(palette.bg, rgb(0x00, 0x00, 0x00)), "default palette bg");
    check(rgba_eq(palette.panel, rgb(0x0e, 0x0e, 0x0e)), "default palette panel");
    check(rgba_eq(palette.fg, rgb(0xec, 0xec, 0xec)), "default palette fg");
    check(rgba_eq(palette.muted, rgb(0x8a, 0x8a, 0x8a)), "default palette muted");

    // 2. a_theme_keeps_its_surfaces_in_order_and_its_ink_readable
    let p2 = palette_from_colors(rgb(0x2b, 0x33, 0x50), rgb(0xe8, 0xed, 0xff), rgb(0x8f, 0xb3, 0xff));
    check(luminance(p2.bg) < luminance(p2.panel), "theme bg < panel luminance");
    check(luminance(p2.panel) < luminance(p2.raised), "theme panel < raised luminance");
    check(luminance(p2.fg) > luminance(p2.muted), "theme fg > muted luminance");
    check(luminance(p2.muted) > luminance(p2.faint), "theme muted > faint luminance");
    check(luminance(p2.fg) > 0.7, "theme fg readable (> 0.7)");
    check(rgba_eq(p2.accent, rgb(0x8f, 0xb3, 0xff)), "theme accent preserved");

    // 3. near_black_text_is_lifted_so_it_can_be_seen_at_all
    let p3 = palette_from_colors(rgb(0xff, 0xff, 0xff), rgb(0x05, 0x05, 0x05), rgb(0xff, 0xff, 0xff));
    check(luminance(p3.fg) > 0.5, "near-black text lifted (fg > 0.5)");
    check(rgba_eq(p3.on_accent, rgb(0x0a, 0x0a, 0x0a)), "on_accent on white accent");

    // 4. interesting_color_prefers_vibrant_accent_over_large_grey_background
    var rgba: u8[>..] = [];
    var y:    i64     = 0;
    while y < 48 {
        var x: i64 = 0;
        while x < 48 {
            // 85% dull grey background, 15% vivid coral-pink accent block.
            if x < 18 && y < 18 {
                rgba.push(240);
                rgba.push(72);
                rgba.push(120);
                rgba.push(255);
            } else {
                rgba.push(42);
                rgba.push(44);
                rgba.push(48);
                rgba.push(255);
            }
            x += 1;
        }
        y += 1;
    }
    let picked, picked_ok = interesting_color(rgba, 48, 48);
    check(picked_ok, "interesting_color extracts a color");
    let picked_hsl = rgb_to_hsl(picked);
    check(picked_hsl.s > 0.5, "interesting_color vibrant (sat > 0.5)");
    check(picked_hsl.l >= 0.45 && picked_hsl.l <= 0.75, "interesting_color lit in 0.45..=0.75");

    // 5. interesting_color_handles_monochrome_and_empty_inputs
    var empty: u8[>..] = [];
    let none_c, none_ok = interesting_color(empty, 0, 0);
    check(!none_ok, "interesting_color(empty, 0, 0) == None");
    var grey: u8[>..] = [];
    var gi:   i64     = 0;
    while gi < 16 * 16 {
        grey.push(90);
        grey.push(90);
        grey.push(90);
        grey.push(255);
        gi += 1;
    }
    let mono, mono_ok = interesting_color(grey, 16, 16);
    check(mono_ok, "interesting_color(monochrome) picks a fallback");
    let mono_hsl = rgb_to_hsl(mono);
    check(mono_hsl.l >= 0.45 && mono_hsl.l <= 0.75, "monochrome lit in 0.45..=0.75");

    // 6. hsv_round_trip_preserves_colors (each channel within 1)
    let c1 = rgb(0xff, 0x00, 0x00);
    let c1h = rgb_to_hsv(c1);
    let c1b = hsv_to_rgb(c1h.h, c1h.s, c1h.v);
    check(diff1(c1.r, c1b.r) <= 1 && diff1(c1.g, c1b.g) <= 1 && diff1(c1.b, c1b.b) <= 1, "hsv round-trip ff0000");
    let c2 = rgb(0x7a, 0xa2, 0xff);
    let c2h = rgb_to_hsv(c2);
    let c2b = hsv_to_rgb(c2h.h, c2h.s, c2h.v);
    check(diff1(c2.r, c2b.r) <= 1 && diff1(c2.g, c2b.g) <= 1 && diff1(c2.b, c2b.b) <= 1, "hsv round-trip 7aa2ff");
    let c3 = rgb(0x2a, 0x8c, 0x55);
    let c3h = rgb_to_hsv(c3);
    let c3b = hsv_to_rgb(c3h.h, c3h.s, c3h.v);
    check(diff1(c3.r, c3b.r) <= 1 && diff1(c3.g, c3b.g) <= 1 && diff1(c3.b, c3b.b) <= 1, "hsv round-trip 2a8c55");
    let c4 = rgb(0xec, 0xec, 0xec);
    let c4h = rgb_to_hsv(c4);
    let c4b = hsv_to_rgb(c4h.h, c4h.s, c4h.v);
    check(diff1(c4.r, c4b.r) <= 1 && diff1(c4.g, c4b.g) <= 1 && diff1(c4.b, c4b.b) <= 1, "hsv round-trip ececec");
    let c5 = rgb(0x00, 0x00, 0x00);
    let c5h = rgb_to_hsv(c5);
    let c5b = hsv_to_rgb(c5h.h, c5h.s, c5h.v);
    check(diff1(c5.r, c5b.r) <= 1 && diff1(c5.g, c5b.g) <= 1 && diff1(c5.b, c5b.b) <= 1, "hsv round-trip 000000");

    // C export surface: same fixture as case 4, packed r|g<<8|b<<16|a<<24.
    let packed = v1_interesting_color(rgba, 48, 48);
    check(packed == pack_rgba(picked), "v1_interesting_color matches interesting_color");
    check((packed >> 24) == 255, "v1_interesting_color opaque alpha");
    check(v1_interesting_color(empty, 0, 0) == 0, "v1_interesting_color(empty) == 0 (None)");
    check(v1_luminance(236, 236, 236) == luminance(rgb(0xec, 0xec, 0xec)), "v1_luminance matches");
    check(v1_hsl_to_rgb(picked_hsl.h, picked_hsl.s, picked_hsl.l) == pack_rgba(hsl_to_rgb(picked_hsl.h, picked_hsl.s, picked_hsl.l)), "v1_hsl_to_rgb matches");
    check(v1_rgb_to_hsv_packed(0x7a, 0xa2, 0xff) == pack_rgba(c2b), "v1_rgb_to_hsv_packed round-trips");

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
