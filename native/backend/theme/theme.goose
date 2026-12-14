// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// theme.goose -- Goose port of the pure colour kernels of
// crates/v1-app/src/theme.rs: rgb_to_hsl / hsl_to_rgb, luminance,
// rgb_to_hsv / hsv_to_rgb, the palette builders that use them
// (Palette::default / from_colors / from_theme, with mix), fade,
// ease_out, and interesting_color (the album-cover dominant-colour
// picker). Anything needing dream::ui::Color or the global palette
// (RwLock state, palette()/set_palette(), the per-surface readers)
// is skipped.
//
// dream::ui::Color is represented by the flat Rgba struct; the Rust
// (f32, f32, f32) tuples become the flat Hsl / Hsv structs, field for
// field. Colour::rgb in Rust is opaque, so rgb() here sets a = 255.
//
// Rounding matches Rust exactly: hsl_to_rgb / hsv_to_rgb / fade / mix
// round (half away from zero -- C roundf, which Goose's math round()
// binds) and only then cast to u8 by truncation, exactly like Rust's
// `.round() ... as u8`; luminance and the conversions are f32
// arithmetic throughout, as in Rust.
//
// The exported v1_* functions are the C surface for the Rust shell.

import math;

struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

struct Hsl {
    h: f32,
    s: f32,
    l: f32,
}

struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    return Rgba { r: r, g: g, b: b, a: 255 };
}

fn rgba_eq(a: Rgba, b: Rgba) -> bool {
    return a.r == b.r && a.g == b.g && a.b == b.b && a.a == b.a;
}

// ---- small f32 helpers (Rust .clamp / .abs / .rem_euclid(1.0)) -------------

fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo { return lo; }
    if x > hi { return hi; }
    return x;
}

fn absf(x: f32) -> f32 {
    if x < 0.0 { return -x; }
    return x;
}

// Rust f32::rem_euclid(1.0): result in [0, 1).
fn rem_euclid_1(x: f32) -> f32 {
    var r = x % 1.0;
    if r < 0.0 { r += 1.0; }
    return r;
}

// ---- rgb_to_hsl / hsl_to_rgb ------------------------------------------------

// Convert an sRGB colour to (hue 0..1, saturation 0..1, lightness 0..1).
fn rgb_to_hsl(c: Rgba) -> Hsl {
    let r: f32 = c.r / 255.0;
    let g: f32 = c.g / 255.0;
    let b: f32 = c.b / 255.0;
    var max = r;
    if g > max { max = g; }
    if b > max { max = b; }
    var min = r;
    if g < min { min = g; }
    if b < min { min = b; }
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 { return Hsl { h: 0.0, s: 0.0, l: l }; }
    let denom = 1.0 - absf(2.0 * l - 1.0);
    var s_denom = denom;
    if s_denom < 1e-5 { s_denom = 1e-5; }
    let s = d / s_denom;
    var h: f32 = 0.0;
    if absf(max - r) < 1e-5 {
        h = (g - b) / d;
        if g < b { h += 6.0; }
    } else if absf(max - g) < 1e-5 {
        h = (b - r) / d + 2.0;
    } else {
        h = (r - g) / d + 4.0;
    }
    h /= 6.0;
    return Hsl { h: rem_euclid_1(h), s: clampf(s, 0.0, 1.0), l: clampf(l, 0.0, 1.0) };
}

fn hsl_chan(p: f32, q: f32, t: f32) -> u8 {
    let t = rem_euclid_1(t);
    var c: f32 = p;
    if t < 1.0 / 6.0 {
        c = p + (q - p) * 6.0 * t;
    } else if t < 0.5 {
        c = q;
    } else if t < 2.0 / 3.0 {
        c = p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    return clampf(round(c * 255.0), 0.0, 255.0) as u8;
}

// Convert (hue 0..1, saturation 0..1, lightness 0..1) to an opaque colour.
fn hsl_to_rgb(h_in: f32, s_in: f32, l_in: f32) -> Rgba {
    let h = rem_euclid_1(h_in);
    let s = clampf(s_in, 0.0, 1.0);
    let l = clampf(l_in, 0.0, 1.0);
    if s < 1e-5 {
        let v = round(l * 255.0) as u8;
        return rgb(v, v, v);
    }
    var q: f32 = 0.0;
    if l < 0.5 {
        q = l * (1.0 + s);
    } else {
        q = l + s - l * s;
    }
    let p = 2.0 * l - q;
    return rgb(hsl_chan(p, q, h + 1.0 / 3.0), hsl_chan(p, q, h), hsl_chan(p, q, h - 1.0 / 3.0));
}

// ---- luminance ---------------------------------------------------------------

// How bright a colour reads, 0 to 1.
fn luminance(c: Rgba) -> f32 {
    return (0.2126 * (c.r) + 0.7152 * (c.g) + 0.0722 * (c.b)) / 255.0;
}

// ---- rgb_to_hsv / hsv_to_rgb --------------------------------------------------

fn rgb_to_hsv(c: Rgba) -> Hsv {
    let r: f32 = c.r / 255.0;
    let g: f32 = c.g / 255.0;
    let b: f32 = c.b / 255.0;
    var max = r;
    if g > max { max = g; }
    if b > max { max = b; }
    var min = r;
    if g < min { min = g; }
    if b < min { min = b; }
    let d = max - min;
    let v = max;
    var s: f32 = 0.0;
    if max >= 1e-5 { s = d / max; }
    var h: f32 = 0.0;
    if d >= 1e-5 {
        if absf(max - r) < 1e-5 {
            h = (g - b) / d;
            if g < b { h += 6.0; }
            h /= 6.0;
        } else if absf(max - g) < 1e-5 {
            h = ((b - r) / d + 2.0) / 6.0;
        } else {
            h = ((r - g) / d + 4.0) / 6.0;
        }
    }
    return Hsv { h: rem_euclid_1(h), s: clampf(s, 0.0, 1.0), v: clampf(v, 0.0, 1.0) };
}

// Convert (hue 0..1, saturation 0..1, value 0..1) to an opaque colour.
fn hsv_to_rgb(h_in: f32, s_in: f32, v_in: f32) -> Rgba {
    let h = rem_euclid_1(h_in) * 6.0;
    let s = clampf(s_in, 0.0, 1.0);
    let v = clampf(v_in, 0.0, 1.0);
    let i: i32 = floor(h) as i32;
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    var m = i % 6;
    if m < 0 { m += 6; }
    var r: f32 = v;
    var g: f32 = v;
    var b: f32 = v;
    if m == 0 { r = v; g = t; b = p; }
    else if m == 1 { r = q; g = v; b = p; }
    else if m == 2 { r = p; g = v; b = t; }
    else if m == 3 { r = p; g = q; b = v; }
    else if m == 4 { r = t; g = p; b = v; }
    else { r = v; g = p; b = q; }
    return rgb(
        clampf(round(r * 255.0), 0.0, 255.0) as u8,
        clampf(round(g * 255.0), 0.0, 255.0) as u8,
        clampf(round(b * 255.0), 0.0, 255.0) as u8,
    );
}

// The close button's glyph on hover. A system warning colour, not a theme colour.
let CLOSE_RED: Rgba = Rgba { r: 0xe8, g: 0x4b, b: 0x4b, a: 255 };

// ---- fade / mix / ease_out -----------------------------------------------------

// The same colour at `amount` of its alpha. `amount` is clamped to 0..=1.
fn fade(c: Rgba, amount: f32) -> Rgba {
    let a = round(c.a * clampf(amount, 0.0, 1.0)) as u8;
    return Rgba { r: c.r, g: c.g, b: c.b, a: a };
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    // f32 intermediates first: (b - a) in u8 would wrap when b < a.
    let af: f32 = a;
    let bf: f32 = b;
    return round(af + (bf - af) * t) as u8;
}

// Linear blend between two colours.
fn mix(from: Rgba, to: Rgba, t_in: f32) -> Rgba {
    let t = clampf(t_in, 0.0, 1.0);
    return Rgba {
        r: lerp_u8(from.r, to.r, t),
        g: lerp_u8(from.g, to.g, t),
        b: lerp_u8(from.b, to.b, t),
        a: lerp_u8(from.a, to.a, t),
    };
}

// Ease-out cubic: fast start, long soft landing.
fn ease_out(t_in: f32) -> f32 {
    let t = clampf(t_in, 0.0, 1.0);
    let u = 1.0 - t;
    return 1.0 - u * u * u;
}

// ---- Palette -------------------------------------------------------------------
// VisualizerColor becomes two flat fields: kind 0 = AlbumArt (Rust default),
// 1 = Accent, 2 = Custom (colour in visualizer_color).

struct Palette {
    bg:               Rgba,
    panel:            Rgba,
    raised:           Rgba,
    hover:            Rgba,
    select:           Rgba,
    press:            Rgba,
    panel_hover:      Rgba,
    panel_select:     Rgba,
    panel_press:      Rgba,
    raised_top:       Rgba,
    track:            Rgba,
    thumb:            Rgba,
    thumb_hot:        Rgba,
    fg:               Rgba,
    muted:            Rgba,
    faint:            Rgba,
    accent:           Rgba,
    on_accent:        Rgba,
    lyrics_fg:        Rgba,
    lyrics_outline:   Rgba,
    visualizer_kind:  u8,
    visualizer_color: Rgba,
}

// The black-and-grey palette the app shipped with (Rust Palette::default).
fn palette_default() -> Palette {
    return Palette {
        bg:               rgb(0x00, 0x00, 0x00),
        panel:            rgb(0x0e, 0x0e, 0x0e),
        raised:           rgb(0x1a, 0x1a, 0x1a),
        hover:            rgb(0x14, 0x14, 0x14),
        select:           rgb(0x1c, 0x1c, 0x1c),
        press:            rgb(0x24, 0x24, 0x24),
        panel_hover:      rgb(0x1a, 0x1a, 0x1a),
        panel_select:     rgb(0x22, 0x22, 0x22),
        panel_press:      rgb(0x2c, 0x2c, 0x2c),
        raised_top:       rgb(0x33, 0x33, 0x33),
        track:            rgb(0x2e, 0x2e, 0x2e),
        thumb:            rgb(0x34, 0x34, 0x34),
        thumb_hot:        rgb(0x5c, 0x5c, 0x5c),
        fg:               rgb(0xec, 0xec, 0xec),
        muted:            rgb(0x8a, 0x8a, 0x8a),
        faint:            rgb(0x52, 0x52, 0x52),
        accent:           rgb(0xec, 0xec, 0xec),
        on_accent:        rgb(0x00, 0x00, 0x00),
        lyrics_fg:        rgb(0xec, 0xec, 0xec),
        lyrics_outline:   rgb(0x00, 0x00, 0x00),
        visualizer_kind:  0,
        visualizer_color: rgb(0x00, 0x00, 0x00),
    };
}

fn surf(h: f32, s_surf: f32, lightness: f32, sat_scale: f32) -> Rgba {
    return hsl_to_rgb(h, clampf(s_surf * sat_scale, 0.0, 0.85), clampf(lightness, 0.0, 0.92));
}

// A palette built from all theme colours. The has_* flags are Rust's
// Option<Color>: lyrics_fg / lyrics_outline are used only when set.
fn palette_from_theme(
    primary:            Rgba,
    secondary:          Rgba,
    accent:             Rgba,
    lyrics_fg:          Rgba,
    has_lyrics_fg:      bool,
    lyrics_outline:     Rgba,
    has_lyrics_outline: bool,
    visualizer_kind:    u8,
    visualizer_color:   Rgba,
) -> Palette {
    let hsl = rgb_to_hsl(primary);
    let h = hsl.h;
    let s = hsl.s;
    let l = hsl.l;
    var s_surf = s;
    if s >= 0.06 { s_surf = clampf(s, 0.26, 0.72); }
    var bg_l: f32 = 0.0;
    if !(primary.r == 0 && primary.g == 0 && primary.b == 0) {
        bg_l = clampf(l, 0.085, 0.165);
    }

    let bg = surf(h, s_surf, bg_l, 1.0);
    let panel = surf(h, s_surf, bg_l + 0.055, 0.96);
    let raised = surf(h, s_surf, bg_l + 0.105, 0.90);

    // Keep ink crisp and readable over rich coloured surfaces.
    var fg = secondary;
    if luminance(secondary) < 0.45 {
        fg = mix(secondary, rgb(0xf4, 0xf4, 0xf6), 0.78);
    }

    var l_fg = fg;
    if has_lyrics_fg { l_fg = lyrics_fg; }
    var l_outline = rgb(0x00, 0x00, 0x00);
    if has_lyrics_outline { l_outline = lyrics_outline; }

    var on_accent = rgb(0xf4, 0xf4, 0xf4);
    if luminance(accent) > 0.52 { on_accent = rgb(0x0a, 0x0a, 0x0a); }

    return Palette {
        bg:               bg,
        panel:            panel,
        raised:           raised,
        hover:            surf(h, s_surf, bg_l + 0.038, 0.96),
        select:           mix(surf(h, s_surf, bg_l + 0.075, 0.92), accent, 0.14),
        press:            surf(h, s_surf, bg_l + 0.120, 0.88),
        panel_hover:      surf(h, s_surf, bg_l + 0.098, 0.92),
        panel_select:     mix(surf(h, s_surf, bg_l + 0.090, 0.90), accent, 0.24),
        panel_press:      surf(h, s_surf, bg_l + 0.150, 0.86),
        raised_top:       surf(h, s_surf, bg_l + 0.190, 0.82),
        track:            surf(h, s_surf, bg_l + 0.155, 0.75),
        thumb:            surf(h, s_surf, bg_l + 0.195, 0.70),
        thumb_hot:        mix(surf(h, s_surf, bg_l + 0.310, 0.65), accent, 0.28),
        fg:               fg,
        muted:            mix(fg, panel, 0.40),
        faint:            mix(fg, panel, 0.64),
        accent:           accent,
        on_accent:        on_accent,
        lyrics_fg:        l_fg,
        lyrics_outline:   l_outline,
        visualizer_kind:  visualizer_kind,
        visualizer_color: visualizer_color,
    };
}

// A palette built from a theme's three colours (Rust Palette::from_colors).
fn palette_from_colors(primary: Rgba, secondary: Rgba, accent: Rgba) -> Palette {
    var none = rgb(0, 0, 0);
    return palette_from_theme(primary, secondary, accent, none, false, none, false, 0, none);
}

// ---- interesting_color -----------------------------------------------------------
// Buckets are a fixed 4096-slot table keyed by the same 4-bit-per-channel
// key Rust hashes; slots are scanned in key order. Rust iterates its
// HashMap in arbitrary order, so an exact score tie can pick a different
// bucket than Rust on a given run; distinct scores always agree.

struct Bucket {
    count: u32,
    sr:    u64,
    sg:    u64,
    sb:    u64,
}

// Extract the most visually "interesting" (vibrant, non-extreme,
// well-represented) colour from an RGBA8 image. ok=false is Rust's None.
fn interesting_color(data: const u8[:], width: u32, height: u32) -> Rgba, bool {
    var none = rgb(0, 0, 0);
    if width == 0 || height == 0 { return none, false; }
    let w: i64 = width;
    let h: i64 = height;
    if data.len < w * h * 4 { return none, false; }
    var mx: i64 = w;
    if h > mx { mx = h; }
    var step: i64 = mx / 48;
    if step < 1 { step = 1; }

    var buckets: Bucket[4096] = [Bucket { count: 0, sr: 0, sg: 0, sb: 0 }; 4096];
    var total:   u32          = 0;
    var y:       i64          = 0;
    while y < h {
        let row = y * w * 4;
        var x: i64 = 0;
        while x < w {
            let i = row + x * 4;
            let a: u64 = data[i + 3];
            if a >= 128 {
                let r:   u64 = data[i];
                let g:   u64 = data[i + 1];
                let b:   u64 = data[i + 2];
                let key: i64 = (((r >> 4) as i64) << 8) | (((g >> 4) as i64) << 4) | ((b >> 4) as i64);
                buckets[key].count += 1;
                buckets[key].sr += r;
                buckets[key].sg += g;
                buckets[key].sb += b;
                total += 1;
            }
            x += step;
        }
        y += step;
    }
    if total == 0 { return none, false; }

    var has_vibrant = false;
    var best_score: f32 = 0.0;
    var v_h:        f32 = 0.0;
    var v_s:        f32 = 0.0;
    var v_l:        f32 = 0.0;
    var has_fallback = false;
    var best_count: u32 = 0;
    var f_h:        f32 = 0.0;
    var f_s:        f32 = 0.0;
    var f_l:        f32 = 0.0;

    var key: i64 = 0;
    while key < 4096 {
        let bk = buckets[key];
        if bk.count > 0 {
            let n: u64 = bk.count;
            let centroid = rgb((bk.sr / n) as u8, (bk.sg / n) as u8, (bk.sb / n) as u8);
            let hsl = rgb_to_hsl(centroid);
            let hue = hsl.h;
            let sat = hsl.s;
            let lit = hsl.l;
            var pop: f32 = bk.count;
            pop /= total;

            if !has_fallback || bk.count > best_count {
                has_fallback = true;
                best_count = bk.count;
                f_h = hue;
                f_s = sat;
                f_l = lit;
            }

            // Skip near-black, near-white, desaturated greys, and sub-0.4% specks.
            if sat >= 0.16 && lit >= 0.14 && lit <= 0.88 && pop >= 0.004 {
                let exp125:    f32 = 1.25;
                let sat_score: f32 = pow(clampf((sat - 0.12) / 0.88, 0.0, 1.0), exp125);
                let dl = (lit - 0.52) / 0.40;
                var light_score = 1.0 - dl * dl;
                if light_score < 0.0 { light_score = 0.0; }
                var pop_weight = sqrt(pop);
                if pop_weight < 0.08 { pop_weight = 0.08; }
                let score = (0.65 * sat_score + 0.35 * light_score) * pop_weight;
                if !has_vibrant || score > best_score {
                    has_vibrant = true;
                    best_score = score;
                    v_h = hue;
                    v_s = sat;
                    v_l = lit;
                }
            }
        }
        key += 1;
    }

    var hue = f_h;
    var sat = f_s;
    var lit = f_l;
    if has_vibrant {
        hue = v_h;
        sat = v_s;
        lit = v_l;
    }

    // Keep the chosen hue vivid and readable against dark UI surfaces.
    let tuned_l = clampf(lit, 0.48, 0.72);
    var tuned_s = sat;
    if sat >= 0.16 && tuned_s < 0.42 { tuned_s = 0.42; }
    return hsl_to_rgb(hue, tuned_s, tuned_l), true;
}

// ---- C export surface ---------------------------------------------------------------
// Packed colour: r | g<<8 | b<<16 | a<<24 (little-endian RGBA bytes).
// v1_interesting_color returns 0 for Rust's None; a real opaque pick has
// a = 255, so 0 stays unambiguous. Width/height are the image's pixel
// dimensions and data must hold width*height*4 bytes (shorter is None).

fn pack_rgba(c: Rgba) -> u32 {
    return c.r | ((c.g as u32) << 8) | ((c.b as u32) << 16) | ((c.a as u32) << 24);
}

export "v1_interesting_color" fn v1_interesting_color(data: const u8[:], width: u32, height: u32) -> u32 {
    let c, ok = interesting_color(data, width, height);
    if !ok { return 0; }
    return pack_rgba(c);
}

export "v1_luminance" fn v1_luminance(r: u8, g: u8, b: u8) -> f32 {
    return luminance(rgb(r, g, b));
}

export "v1_hsl_to_rgb" fn v1_hsl_to_rgb(h: f32, s: f32, l: f32) -> u32 {
    return pack_rgba(hsl_to_rgb(h, s, l));
}

export "v1_rgb_to_hsv_packed" fn v1_rgb_to_hsv_packed(r: u8, g: u8, b: u8) -> u32 {
    let hsv = rgb_to_hsv(rgb(r, g, b));
    return pack_rgba(hsv_to_rgb(hsv.h, hsv.s, hsv.v));
}

fn main() {}
