// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// prefs.goose -- Goose port of the pure logic of
// crates/v1-app/src/prefs.rs (Rust lines cited as "R<n>").
//
// Ported: the defaults (R17-35), eq_band_label (R27-33),
// VisualizerColorRec (R40-48) with its serde snake_case names,
// ThemeRec + ThemeRec::new (R53-92), Stored + Default + the serde
// field defaults (R96-152), the clamp/epsilon guards of every setter
// (R175-319), normalise_eq (R323-333) and the open-time normalisation
// and blank-theme retention (R175-183, as normalise_stored).
//
// Not ported: Prefs::open's file read, Prefs::save and the background
// Writer (R154-193). Those stay in the Rust shell: the shell reads
// settings.json, hands the bytes to stored_from_json (ok=false is
// Rust's serde error, which Prefs::open maps to defaults; a missing
// file is the same case on the shell's side), calls normalise_stored,
// and writes stored_to_json's bytes through its existing Writer. The
// ">=-epsilon means do not touch the disk" decisions are ported here
// as the set_* functions returning whether the value changed, so the
// shell saves only on a true return, exactly as Rust saves only past
// its early returns.
//
// Representation, per sibling-module custom: Option<u32> and
// Option<String> become a has_* flag beside the value; the two
// Option<f32>-free Option fields (lyrics_fill, lyrics_outline,
// visualizer_color, background) all carry flags here.
//
// Strings: Goose varint fields are frozen at construction and slices
// would borrow the JSON text, so -- as lyrics/model.goose does with its
// 2048-byte line cap -- owned text lives in capped limited arrays:
// theme names and the active theme name cap at 512 bytes, background
// paths at 4096. Over-cap text is truncated on read/construct/set
// (never aborted on); no Rust-test fixture comes near the caps. This
// also makes ThemeRec fixed-size, so themes can live in an ordinary
// growable array and be indexed. The stored EQ likewise: Rust's Vec
// becomes f32[10] plus eq_len (the gains past the tenth are never read
// -- normalise_eq zips the first ten -- so a file list longer than ten
// is capped at ten here; after open-time normalisation both sides hold
// exactly ten).
//
// JSON compatibility with serde_json (the format of settings.json):
//   - Compact separators, struct field order, `null` for None: the
//     writer emits exactly serde_json::to_vec's layout, and the reader
//     accepts serde_json's output (whitespace included).
//   - Integers (primary/secondary/accent, lyrics colours) go through
//     json::format_int; f32 fields go through format_f32_json below.
//   - The reader rejects, as serde's derive does: a non-object root,
//     a wrong-typed known field, a missing required ThemeRec field,
//     an unknown visualizer_mode variant, an out-of-u32-range colour,
//     and a duplicated known field. Unknown fields are ignored, as
//     serde ignores them by default.
//   - Known divergence, numbers: the reader takes json::as_f64 and
//     narrows to f32, where serde parses straight to f32. The extra
//     f64 rounding can differ from direct f32 parsing only for decimal
//     texts within half an f64 ulp of an f32 midpoint -- no settings
//     value lands there, and every Rust-test fixture round-trips
//     exactly. See format_f32_json for the writer side.
//
// Paper C export design. Handle-free, implemented at the end of this
// file (the scalar rules the shell needs without any state):
//
//   f32 v1_prefs_clamp01(f32 x)                    // Rust clamp(0,1)
//   f32 v1_prefs_normalise_eq_gain(f32 db)         // finite? clamp(-12,12) : 0
//   i64 v1_prefs_scalar01_changed(f32 old, f32 new)// clamp + |diff| >= 1e-4
//   V1EqBandHz v1_eq_band_hz(i64 index)            // {i64 ok; f32 hz}
//
// Full Prefs state is paper-designed only. A Goose value cannot cross
// C by value, so, like playlist.goose, state sits in a table:
//
//   var prefs_table: Stored&[>..] = [];   // slot 0 = invalid
//
//   i64  v1prefs_new(const u8* json, i64 len) -> handle, 0 on failure
//        // stored_from_json + normalise_stored; unparseable text is
//        // the Rust defaults, still a valid handle (Prefs::open).
//   void v1prefs_free(i64 h)
//   f32  v1prefs_volume(i64 h) / background_blur / background_transparency
//   i64  v1prefs_set_volume(i64 h, f32) -> changed 1/0   (ditto blur,
//        transparency; set_downloads/enabled take i64 bool)
//   i64  v1prefs_downloads(i64 h), v1prefs_background_enabled(i64 h)
//   i64  v1prefs_set_background(i64 h, const u8* path, i64 len) -> changed
//        // len < 0 means None.
//   i64  v1prefs_eq(i64 h, f32* out10) -> 1
//   i64  v1prefs_set_eq(i64 h, const f32* in10) -> changed
//   i64  v1prefs_theme_count(i64 h)
//   i64  v1prefs_theme_at(i64 h, i64 i, V1ThemeRec* out) -> ok
//        // V1ThemeRec: {const u8* name; i64 name_len; u64 primary,
//        // secondary, accent; i64 favorite; i64 has_lyrics_fill;
//        // u64 lyrics_fill; i64 has_lyrics_outline; u64 lyrics_outline;
//        // i64 visualizer_kind (0 album_art, 1 accent, 2 custom);
//        // i64 has_visualizer_color; u64 visualizer_color;
//        // i64 has_background; const u8* background; i64 bg_len;
//        // f32 background_blur, background_transparency;}
//        // The name/background slices root at the table slot, so they
//        // stay valid until the next v1prefs_set_themes/v1prefs_free.
//   i64  v1prefs_set_themes(i64 h, const V1ThemeRec* arr, i64 n) -> changed
//   i64  v1prefs_active_theme(i64 h, sl_u8* out) -> ok   (ok=0 is None)
//   i64  v1prefs_set_active_theme(i64 h, const u8* name, i64 len) -> changed
//   i64  v1prefs_to_json(i64 h, sl_u8* out) -> 1
//        // serde-compact bytes; the shell writes them through its
//        // Writer (tmp file + rename), unchanged from Rust.
//
// String-returning exports (eq_band_label, cover_key) are deliberately
// left out of the implemented surface: no sibling module exports a
// Goose string across C yet, so the two-call buffer shape sketched in
// store.goose's header is the design to settle first.

import json;
import math;

// ---- constants and small helpers (R17-35) ------------------------------------

let DEFAULT_VOLUME:       f32 = 0.8;
let DEFAULT_BLUR:         f32 = 0.55;
let DEFAULT_TRANSPARENCY: f32 = 0.38;
let EQ_RANGE_DB:          f32 = 12.0;

const EQ_BANDS: f32[10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

// Rust f32::clamp(lo, hi): lo <= x <= hi wins, and a NaN x stays NaN
// (both comparisons are false), exactly as in theme.goose.
fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo { return lo; }
    if x > hi { return hi; }
    return x;
}

fn absf(x: f32) -> f32 {
    if x < 0.0 { return -x; }
    return x;
}

// How a band's frequency is written on the Settings page (R27-33). An
// out-of-range index is Rust's None: the empty string. The band
// constants are whole numbers, so Rust's `{hz:.0}` text is the integer
// text; `(hz / 1000.0) as u32` truncates, as `as i64` does here.
fn eq_band_label(index: i64) -> u8[>..] {
    var out: u8[>..] = [];
    if index < 0 || index >= 10 { return out; }
    let hz = EQ_BANDS[index];
    if hz >= 1000.0 {
        format(out, (hz / 1000.0) as i64);
        out.append("k");
    } else {
        format(out, hz as i64);
    }
    return out;
}

// Ten gains in dB, clamped to the equalizer's range; a missing or short
// list is flat, a non-finite gain is 0 (R323-333).
fn normalise_eq(values: const f32[:]) -> f32[10] {
    var gains: f32[10] = [0.0; 10];
    var i:     i64     = 0;
    while i < 10 && i < values.len {
        let v = values[i];
        if is_finite(v) { gains[i] = clampf(v, -EQ_RANGE_DB, EQ_RANGE_DB); }
        i++;
    }
    return gains;
}

// ---- VisualizerColorRec (R40-48) -----------------------------------------------

enum VisualizerColorRec {
    AlbumArt,
    Accent,
    Custom,
}

// The serde snake_case name (R39, rename_all = "snake_case").
fn visualizer_mode_name(m: VisualizerColorRec) -> const u8[:] {
    match m {
        AlbumArt => "album_art",
        Accent => "accent",
        Custom => "custom",
    }
}

fn visualizer_mode_from_name(s: const u8[:]) -> VisualizerColorRec, bool {
    if s == "album_art" { return VisualizerColorRec.AlbumArt, true; }
    if s == "accent" { return VisualizerColorRec.Accent, true; }
    if s == "custom" { return VisualizerColorRec.Custom, true; }
    return VisualizerColorRec.AlbumArt, false;
}

// ---- ThemeRec (R53-92) ------------------------------------------------------------

// Copy s into a capped name field (512 bytes; see header).
fn put_name(dst: u8[..512]&, s: const u8[:]) {
    dst.clear();
    var i: i64 = 0;
    while i < s.len && i < 512 { dst.push(s[i]); i++; }
}

// Copy s into a capped background-path field (4096 bytes; see header).
fn put_path(dst: u8[..4096]&, s: const u8[:]) {
    dst.clear();
    var i: i64 = 0;
    while i < s.len && i < 4096 { dst.push(s[i]); i++; }
}

struct ThemeRec {
    name:                    u8[..512],
    primary:                 u32,
    secondary:               u32,
    accent:                  u32,
    favorite:                bool,
    has_lyrics_fill:         bool,
    lyrics_fill:             u32,
    has_lyrics_outline:      bool,
    lyrics_outline:          u32,
    visualizer_mode:         VisualizerColorRec,
    has_visualizer_color:    bool,
    visualizer_color:        u32,
    has_background:          bool,
    background:              u8[..4096],
    background_blur:         f32,
    background_transparency: f32,
}

// ThemeRec::new (R77-92): the serde defaults for everything not named.
fn theme_new(name: const u8[:], primary: u32, secondary: u32, accent: u32) -> ThemeRec {
    var t = ThemeRec {
        name:                    "",
        primary:                 primary,
        secondary:               secondary,
        accent:                  accent,
        favorite:                false,
        has_lyrics_fill:         false,
        lyrics_fill:             0,
        has_lyrics_outline:      false,
        lyrics_outline:          0,
        visualizer_mode:         VisualizerColorRec.AlbumArt,
        has_visualizer_color:    false,
        visualizer_color:        0,
        has_background:          false,
        background:              "",
        background_blur:         DEFAULT_BLUR,
        background_transparency: DEFAULT_TRANSPARENCY,
    };
    put_name(t.name, name);
    return t;
}

// Rust's derived PartialEq, field for field (R52); set_themes' guard.
fn theme_eq(a: ThemeRec&, b: ThemeRec&) -> bool {
    return a.name[..] == b.name[..]
        && a.primary == b.primary && a.secondary == b.secondary && a.accent == b.accent
        && a.favorite == b.favorite
        && a.has_lyrics_fill == b.has_lyrics_fill && a.lyrics_fill == b.lyrics_fill
        && a.has_lyrics_outline == b.has_lyrics_outline && a.lyrics_outline == b.lyrics_outline
        && a.visualizer_mode == b.visualizer_mode
        && a.has_visualizer_color == b.has_visualizer_color && a.visualizer_color == b.visualizer_color
        && a.has_background == b.has_background && a.background[..] == b.background[..]
        && a.background_blur == b.background_blur
        && a.background_transparency == b.background_transparency;
}

// ---- Stored (R96-152) ---------------------------------------------------------------

// Plain struct with themes as the only (hence last) resizable field;
// field values here are Stored::default (R123-136), which are also the
// serde defaults stored_from_json starts from (R97-119).
struct Stored {
    volume:                  f32,
    has_background:          bool,
    background:              u8[..4096],
    background_enabled:      bool,
    background_blur:         f32,
    background_transparency: f32,
    downloads:               bool,
    eq:                      f32[10],
    eq_len:                  i64,
    has_active_theme:        bool,
    active_theme:            u8[..512],
    themes:                  ThemeRec[>..],
}

fn stored_default() -> Stored {
    return Stored {
        volume:                  DEFAULT_VOLUME,
        has_background:          false,
        background:              "",
        background_enabled:      true,
        background_blur:         DEFAULT_BLUR,
        background_transparency: DEFAULT_TRANSPARENCY,
        downloads:               true,
        eq:                      [0.0; 10],
        eq_len:                  0,
        has_active_theme:        false,
        active_theme:            "",
        themes:                  [],
    };
}

// ---- open-time normalisation (R175-183) ----------------------------------------------

fn decode_cp(s: const u8[:], i: i64) -> u64, i64 {
    let b0: u64 = s[i];
    if b0 < 0x80 { return b0, 1; }
    var n:      i64 = 0;
    var cp:     u64 = 0;
    var min_cp: u64 = 0;
    if b0 >= 0xC2 && b0 <= 0xDF { n = 2; cp = b0 & 0x1F; min_cp = 0x80; }
    else if b0 >= 0xE0 && b0 <= 0xEF { n = 3; cp = b0 & 0x0F; min_cp = 0x800; }
    else if b0 >= 0xF0 && b0 <= 0xF4 { n = 4; cp = b0 & 0x07; min_cp = 0x10000; }
    else { return b0, 1; }
    if i + n > s.len { return b0, 1; }
    var k: i64 = 1;
    while k < n {
        let bx: u64 = s[i + k];
        if bx < 0x80 || bx > 0xBF { return b0, 1; }
        cp = (cp << 6) | (bx & 0x3F);
        k += 1;
    }
    if cp < min_cp || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF) { return b0, 1; }
    return cp, n;
}

fn is_rust_space(cp: u64) -> bool {
    if cp >= 0x09 && cp <= 0x0D { return true; }
    if cp == 0x20 || cp == 0x85 || cp == 0xA0 || cp == 0x1680 { return true; }
    if cp >= 0x2000 && cp <= 0x200A { return true; }
    if cp == 0x2028 || cp == 0x2029 || cp == 0x202F { return true; }
    return cp == 0x205F || cp == 0x3000;
}

// Rust `name.trim().is_empty()` (R182): no non-whitespace code point.
fn name_is_blank(name: const u8[:]) -> bool {
    var i: i64 = 0;
    while i < name.len {
        let cp, n = decode_cp(name, i);
        if !is_rust_space(cp) { return false; }
        i += n;
    }
    return true;
}

// Prefs::open's fix-ups (R175-183): clamp the three scalars, normalise
// the EQ to ten gains, drop themes whose name trims to empty. Theme
// blur/transparency are NOT clamped here, in Rust or here.
fn normalise_stored(s: Stored&) {
    s.volume = clampf(s.volume, 0.0, 1.0);
    s.background_blur = clampf(s.background_blur, 0.0, 1.0);
    s.background_transparency = clampf(s.background_transparency, 0.0, 1.0);
    let gains = normalise_eq(s.eq[..s.eq_len]);
    var i: i64 = 0;
    while i < 10 { s.eq[i] = gains[i]; i++; }
    s.eq_len = 10;
    var kept: ThemeRec[>..] = [];
    for t in s.themes {
        if !name_is_blank(t.name[..]) { kept.push(copy(t)); }
    }
    s.themes = copy(kept);
}

// ---- setter guards (R200-319): each returns Rust's "changed, so save" ----------

// The shared 0..1 scalar guard (set_volume R201-205, set_background_blur
// R241-246, set_background_transparency R255-260): clamp, then a change
// under 1e-4 in magnitude does not touch the disk. true = changed.
fn scalar01_changed(old: f32, new: f32) -> bool {
    return absf(clampf(new, 0.0, 1.0) - old) >= 1e-4;
}

fn set_volume(s: Stored&, volume: f32) -> bool {
    let v = clampf(volume, 0.0, 1.0);
    if absf(v - s.volume) < 1e-4 { return false; }
    s.volume = v;
    return true;
}

fn set_background_blur(s: Stored&, blur: f32) -> bool {
    let v = clampf(blur, 0.0, 1.0);
    if absf(v - s.background_blur) < 1e-4 { return false; }
    s.background_blur = v;
    return true;
}

fn set_background_transparency(s: Stored&, transparency: f32) -> bool {
    let v = clampf(transparency, 0.0, 1.0);
    if absf(v - s.background_transparency) < 1e-4 { return false; }
    s.background_transparency = v;
    return true;
}

fn set_background_enabled(s: Stored&, enabled: bool) -> bool {
    if enabled == s.background_enabled { return false; }
    s.background_enabled = enabled;
    return true;
}

// has=false is Rust's None (R226-233).
fn set_background(s: Stored&, has: bool, path: const u8[:]) -> bool {
    if has == s.has_background && (!has || path == s.background[..]) { return false; }
    s.has_background = has;
    if has { put_path(s.background, path); }
    return true;
}

fn set_downloads(s: Stored&, enabled: bool) -> bool {
    if enabled == s.downloads { return false; }
    s.downloads = enabled;
    return true;
}

// set_eq's guard (R281-293): normalised gains within 1e-3 of every
// stored gain (and equal lengths) change nothing.
fn set_eq(s: Stored&, gains_in: const f32[:]) -> bool {
    let gains = normalise_eq(gains_in);
    if s.eq_len == gains.len {
        var same = true;
        var i: i64 = 0;
        while i < gains.len {
            if absf(gains[i] - s.eq[i]) >= 1e-3 { same = false; }
            i++;
        }
        if same { return false; }
    }
    var i: i64 = 0;
    while i < gains.len { s.eq[i] = gains[i]; i++; }
    s.eq_len = gains.len;
    return true;
}

fn set_themes(s: Stored&, themes: ThemeRec[>..]&) -> bool {
    if themes.len == s.themes.len {
        var same = true;
        var i: i64 = 0;
        while i < themes.len {
            if !theme_eq(themes[i], s.themes[i]) { same = false; }
            i++;
        }
        if same { return false; }
    }
    s.themes = copy(themes);
    return true;
}

// has=false is Rust's None (R313-319).
fn set_active_theme(s: Stored&, has: bool, name: const u8[:]) -> bool {
    if has == s.has_active_theme && (!has || name == s.active_theme[..]) { return false; }
    s.has_active_theme = has;
    if has { put_name(s.active_theme, name); }
    return true;
}

// ---- JSON writing: serde_json::to_vec layout (R188) ---------------------------

// An f32 the way serde_json writes one: ryu's shortest digits that read
// back as the same f32, in ryu's layout. Goose's json::format_number
// already lays an f64 out exactly as ryu does, but feeding it a widened
// f32 prints the f64's digits (0.35f32 -> 0.3499999940395355), not
// serde's f32 digits (0.35). So: print Goose's shortest f32 text (the
// same shortest-round-trip digits, in Goose's %g-like layout), parse it
// back to the nearest f64, and let format_number re-lay those digits
// out serde-style. Non-finite values are `null`, as serde_json writes
// them (json::format_number does the same for f64).
fn format_f32_json(out: u8[>..]&, v: f32) {
    if !is_finite(v) { out.append("null"); return; }
    var text: u8[>..] = [];
    format(text, v);
    let d, ok = parse_flt(text);
    if !ok { out.append("null"); return; }
    json::format_number(out, d);
}

fn format_opt_u32(out: u8[>..]&, has: bool, v: u32) {
    if has { json::format_int(out, v); } else { out.append("null"); }
}

fn format_opt_string(out: u8[>..]&, has: bool, v: const u8[:]) {
    if has { json::format_string(out, v); } else { out.append("null"); }
}

fn theme_to_json(out: u8[>..]&, t: ThemeRec&) {
    out.push('{');
    json::format_key(out, "name");
    json::format_string(out, t.name[..]);
    out.push(',');
    json::format_key(out, "primary");
    json::format_int(out, t.primary);
    out.push(',');
    json::format_key(out, "secondary");
    json::format_int(out, t.secondary);
    out.push(',');
    json::format_key(out, "accent");
    json::format_int(out, t.accent);
    out.push(',');
    json::format_key(out, "favorite");
    json::format_bool(out, t.favorite);
    out.push(',');
    json::format_key(out, "lyrics_fill");
    format_opt_u32(out, t.has_lyrics_fill, t.lyrics_fill);
    out.push(',');
    json::format_key(out, "lyrics_outline");
    format_opt_u32(out, t.has_lyrics_outline, t.lyrics_outline);
    out.push(',');
    json::format_key(out, "visualizer_mode");
    json::format_string(out, visualizer_mode_name(t.visualizer_mode));
    out.push(',');
    json::format_key(out, "visualizer_color");
    format_opt_u32(out, t.has_visualizer_color, t.visualizer_color);
    out.push(',');
    json::format_key(out, "background");
    format_opt_string(out, t.has_background, t.background[..]);
    out.push(',');
    json::format_key(out, "background_blur");
    format_f32_json(out, t.background_blur);
    out.push(',');
    json::format_key(out, "background_transparency");
    format_f32_json(out, t.background_transparency);
    out.push('}');
}

// Stored as serde_json::to_vec writes it (R188): compact, fields in
// declaration order (R97-119), None as null.
fn stored_to_json(s: Stored&) -> u8[>..] {
    var out: u8[>..] = [];
    out.push('{');
    json::format_key(out, "volume");
    format_f32_json(out, s.volume);
    out.push(',');
    json::format_key(out, "background");
    format_opt_string(out, s.has_background, s.background[..]);
    out.push(',');
    json::format_key(out, "background_enabled");
    json::format_bool(out, s.background_enabled);
    out.push(',');
    json::format_key(out, "background_blur");
    format_f32_json(out, s.background_blur);
    out.push(',');
    json::format_key(out, "background_transparency");
    format_f32_json(out, s.background_transparency);
    out.push(',');
    json::format_key(out, "downloads");
    json::format_bool(out, s.downloads);
    out.push(',');
    json::format_key(out, "eq");
    out.push('[');
    var i: i64 = 0;
    while i < s.eq_len {
        if i > 0 { out.push(','); }
        format_f32_json(out, s.eq[i]);
        i++;
    }
    out.push(']');
    out.push(',');
    json::format_key(out, "themes");
    out.push('[');
    var j: i64 = 0;
    while j < s.themes.len {
        if j > 0 { out.push(','); }
        theme_to_json(out, s.themes[j]);
        j++;
    }
    out.push(']');
    out.push(',');
    json::format_key(out, "active_theme");
    format_opt_string(out, s.has_active_theme, s.active_theme[..]);
    out.push('}');
    return out;
}

// ---- JSON reading: serde derive semantics (R95-120, R168) ---------------------

fn node_is_null(n: json::Node?) -> bool {
    if !n { return true; }
    match n.val {
        Null => true,
        _ => false,
    }
}

fn count_member(n: json::Node&, key: const u8[:]) -> i64 {
    var c: i64 = 0;
    json::each(n) { m =>
        if m.key == key { c += 1; }
    };
    return c;
}

// A JSON number as f32. ok=false is serde's type error.
fn read_f32(n: json::Node?) -> f32, bool {
    let v, ok = json::as_f64(n);
    if !ok { return 0.0, false; }
    return v as f32, true;
}

// A JSON integer that fits u32 (serde u32: no fraction, no sign, no
// overflow). ok=false on any of those.
fn read_u32(n: json::Node?) -> u32, bool {
    let v, ok = json::as_i64(n);
    if !ok || v < 0 || v > 4294967295 { return 0, false; }
    return v as u32, true;
}

// Option<u32>: absent or null is None; anything else must be a u32.
fn read_opt_u32(n: json::Node?) -> u32, bool, bool {
    if !n || node_is_null(n) { return 0, false, true; }
    let v, ok = read_u32(n);
    return v, ok, ok;
}

// ThemeRec from a JSON object (R53-74): name/primary/secondary/accent
// are required; every other field takes its serde default when absent
// (favorite false, the Options None, visualizer_mode AlbumArt,
// background_blur 0.55, background_transparency 0.38). ok=false is
// serde's error, which fails the whole Stored read (R168).
fn theme_from_json(n: json::Node?) -> ThemeRec, bool {
    var t = theme_new("", 0, 0, 0);
    if !n { return t, false; }
    match n.val {
        Obj o => {},
        _ => { return t, false; },
    }
    // serde's derive rejects a duplicated known field.
    if count_member(n, "name") > 1 || count_member(n, "primary") > 1
        || count_member(n, "secondary") > 1 || count_member(n, "accent") > 1
        || count_member(n, "favorite") > 1 || count_member(n, "lyrics_fill") > 1
        || count_member(n, "lyrics_outline") > 1 || count_member(n, "visualizer_mode") > 1
        || count_member(n, "visualizer_color") > 1 || count_member(n, "background") > 1
        || count_member(n, "background_blur") > 1 || count_member(n, "background_transparency") > 1 {
        return t, false;
    }
    let name_node = json::member(n, "name");
    let name, ok_name = json::as_string(name_node);
    if !ok_name { return t, false; }
    put_name(t.name, name);
    let primary, ok_p = read_u32(json::member(n, "primary"));
    let secondary, ok_s = read_u32(json::member(n, "secondary"));
    let accent, ok_a = read_u32(json::member(n, "accent"));
    if !ok_p || !ok_s || !ok_a { return t, false; }
    t.primary = primary;
    t.secondary = secondary;
    t.accent = accent;

    let fav_node = json::member(n, "favorite");
    if fav_node {
        let v, ok_v = json::as_bool(fav_node);
        if !ok_v { return t, false; }
        t.favorite = v;
    }
    let lf, lf_has, lf_ok = read_opt_u32(json::member(n, "lyrics_fill"));
    let lo, lo_has, lo_ok = read_opt_u32(json::member(n, "lyrics_outline"));
    let vc, vc_has, vc_ok = read_opt_u32(json::member(n, "visualizer_color"));
    if !lf_ok || !lo_ok || !vc_ok { return t, false; }
    t.has_lyrics_fill = lf_has;
    t.lyrics_fill = lf;
    t.has_lyrics_outline = lo_has;
    t.lyrics_outline = lo;
    t.has_visualizer_color = vc_has;
    t.visualizer_color = vc;

    let vm_node = json::member(n, "visualizer_mode");
    if vm_node {
        let s, ok_s2 = json::as_string(vm_node);
        if !ok_s2 { return t, false; }
        let m, ok_m = visualizer_mode_from_name(s);
        if !ok_m { return t, false; }
        t.visualizer_mode = m;
    }
    let bg_node = json::member(n, "background");
    if bg_node && !node_is_null(bg_node) {
        let s, ok_s3 = json::as_string(bg_node);
        if !ok_s3 { return t, false; }
        t.has_background = true;
        put_path(t.background, s);
    }
    let blur_node = json::member(n, "background_blur");
    if blur_node {
        let v, ok_v = read_f32(blur_node);
        if !ok_v { return t, false; }
        t.background_blur = v;
    }
    let tr_node = json::member(n, "background_transparency");
    if tr_node {
        let v, ok_v = read_f32(tr_node);
        if !ok_v { return t, false; }
        t.background_transparency = v;
    }
    return t, true;
}

// Stored from JSON text (R96-120): every field has a serde default, so
// `{}` is the defaults. ok=false is serde's error -- Prefs::open maps
// it, and a missing/unreadable file, to the defaults (R165-169). The
// returned Stored is NOT normalised; normalise_stored is R175-183.
fn stored_from_json(text: const u8[:]) -> Stored, bool {
    var s = stored_default();
    var doc:     json::Node[>..] = [];
    var decoded: u8[>..]         = [];
    let root, err = json::parse(text, doc, decoded);
    if !root { return s, false; }
    match root.val {
        Obj o => {},
        _ => { return s, false; },
    }
    if count_member(root, "volume") > 1 || count_member(root, "background") > 1
        || count_member(root, "background_enabled") > 1 || count_member(root, "background_blur") > 1
        || count_member(root, "background_transparency") > 1 || count_member(root, "downloads") > 1
        || count_member(root, "eq") > 1 || count_member(root, "themes") > 1
        || count_member(root, "active_theme") > 1 {
        return s, false;
    }

    let vol_node = json::member(root, "volume");
    if vol_node {
        let v, ok_v = read_f32(vol_node);
        if !ok_v { return s, false; }
        s.volume = v;
    }
    let bg_node = json::member(root, "background");
    if bg_node && !node_is_null(bg_node) {
        let sv, ok_str = json::as_string(bg_node);
        if !ok_str { return s, false; }
        s.has_background = true;
        put_path(s.background, sv);
    }
    let en_node = json::member(root, "background_enabled");
    if en_node {
        let v, ok_v = json::as_bool(en_node);
        if !ok_v { return s, false; }
        s.background_enabled = v;
    }
    let blur_node = json::member(root, "background_blur");
    if blur_node {
        let v, ok_v = read_f32(blur_node);
        if !ok_v { return s, false; }
        s.background_blur = v;
    }
    let tr_node = json::member(root, "background_transparency");
    if tr_node {
        let v, ok_v = read_f32(tr_node);
        if !ok_v { return s, false; }
        s.background_transparency = v;
    }
    let dl_node = json::member(root, "downloads");
    if dl_node {
        let v, ok_v = json::as_bool(dl_node);
        if !ok_v { return s, false; }
        s.downloads = v;
    }
    let eq_node = json::member(root, "eq");
    if eq_node {
        match eq_node.val {
            Arr a => {},
            _ => { return s, false; },
        }
        var gains: f32[>..] = [];
        var ok_eq = true;
        json::each(eq_node) { el =>
            let v, ok_v = read_f32(el);
            if ok_v { gains.push(v); } else { ok_eq = false; }
        };
        if !ok_eq { return s, false; }
        var n_gains: i64 = gains.len;
        if n_gains > 10 { n_gains = 10; }
        var gi: i64 = 0;
        while gi < n_gains { s.eq[gi] = gains[gi]; gi++; }
        s.eq_len = n_gains;
    }
    let th_node = json::member(root, "themes");
    if th_node {
        match th_node.val {
            Arr a => {},
            _ => { return s, false; },
        }
        var themes: ThemeRec[>..] = [];
        var ok_th = true;
        json::each(th_node) { el =>
            let t, ok_t = theme_from_json(el);
            if ok_t { themes.push(t); } else { ok_th = false; }
        };
        if !ok_th { return s, false; }
        s.themes = copy(themes);
    }
    let at_node = json::member(root, "active_theme");
    if at_node && !node_is_null(at_node) {
        let sv, ok_str = json::as_string(at_node);
        if !ok_str { return s, false; }
        s.has_active_theme = true;
        put_name(s.active_theme, sv);
    }
    return s, true;
}

// ---- C export surface (handle-free scalars; see header) ---------------------

export "v1_prefs_clamp01" fn v1_prefs_clamp01(x: f32) -> f32 {
    return clampf(x, 0.0, 1.0);
}

export "v1_prefs_normalise_eq_gain" fn v1_prefs_normalise_eq_gain(db: f32) -> f32 {
    if !is_finite(db) { return 0.0; }
    return clampf(db, -EQ_RANGE_DB, EQ_RANGE_DB);
}

export "v1_prefs_scalar01_changed" fn v1_prefs_scalar01_changed(old: f32, new: f32) -> i64 {
    return if scalar01_changed(old, new) { 1 } else { 0 };
}

struct V1EqBandHz { ok: i64, hz: f32 }

export "v1_eq_band_hz" fn v1_eq_band_hz(index: i64) -> V1EqBandHz {
    if index < 0 || index >= 10 { return V1EqBandHz { ok: 0, hz: 0.0 }; }
    return V1EqBandHz { ok: 1, hz: EQ_BANDS[index] };
}

fn main() {}
