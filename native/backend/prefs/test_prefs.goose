// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// test_prefs.goose -- standalone harness for prefs.goose and store.goose.
// Mirrors every Rust inline test:
//   prefs.rs: the_volume_survives_a_restart, a_broken_file_is_just_the_
//     defaults, themes_background_and_gains_survive_a_restart,
//     equalizer_values_are_clamped_and_padded,
//     legacy_theme_json_deserializes_with_defaults (5 tests).
//   store.rs has no inline tests; cover_key/safe_id cases are derived
//   from the Rust code (expected FNV-1a hex computed independently).
// "Survives a restart" is stored_to_json -> stored_from_json (+
// normalise_stored, Rust's Prefs::open fix-ups) since file IO stays in
// the Rust shell. Byte comparisons use the exact compact text
// serde_json::to_vec emits for these values. Prints PASS/FAIL per case
// and exits nonzero on any failure.
// Run: goose build test_prefs.goose && ./test_prefs   (from this dir)

import prefs;
import store;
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

fn near(a: f32, b: f32) -> bool {
    var d = a - b;
    if d < 0.0 { d = -d; }
    return d < 1e-6;
}

// The ten stored gains equal `want` exactly (the test values are all
// exactly representable choices Rust compares with assert_eq!).
fn eq_is(s: Stored&, want: const f32[:]) -> bool {
    if s.eq_len != want.len { return false; }
    var i: i64 = 0;
    while i < want.len {
        if s.eq[i] != want[i] { return false; }
        i++;
    }
    return true;
}

fn gains_is(g: f32[10], want: const f32[:]) -> bool {
    var i: i64 = 0;
    while i < 10 {
        if g[i] != want[i] { return false; }
        i++;
    }
    return true;
}

fn main() {
    // ---- Rust test 1: the_volume_survives_a_restart (prefs.rs:352-362) ----
    var p1 = stored_default();
    check(near(p1.volume, DEFAULT_VOLUME), "fresh volume is DEFAULT_VOLUME");
    check(set_volume(p1, 0.35), "set_volume(0.35) reports changed");
    var bytes = stored_to_json(p1);
    var back1, ok1 = stored_from_json(bytes);
    check(ok1, "restart: written JSON parses");
    normalise_stored(back1);
    check(near(back1.volume, 0.35), "volume survives a restart (0.35)");

    // ---- Rust test 2: a_broken_file_is_just_the_defaults (prefs.rs:365-373) ----
    var broken, ok_broken = stored_from_json("not json");
    check(!ok_broken, "broken file: parse reports serde's error");
    var p2 = stored_default();   // Prefs::open's unwrap_or_default (R169)
    if !ok_broken { p2 = copy(broken); }
    normalise_stored(p2);
    check(p2.volume == DEFAULT_VOLUME, "broken file: default volume");
    check(p2.downloads, "broken file: downloads on by default");
    check(eq_is(p2, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "broken file: flat EQ");

    // ---- Rust test 3: themes_background_and_gains_survive_a_restart (prefs.rs:375-405) ----
    var p3 = stored_default();
    check(set_background(p3, true, "C:/pictures/night.png"), "set_background reports changed");
    check(set_background_blur(p3, 0.8), "set_background_blur(0.8) reports changed");
    check(set_downloads(p3, false), "set_downloads(false) reports changed");
    var gains3: f32[10] = [6.0, -3.0, 0.0, 1.5, 9.0, 2.0, -1.5, 0.0, 3.0, 4.5];
    check(set_eq(p3, gains3), "set_eq reports changed");
    var themes3: ThemeRec[>..] = [];
    themes3.push(theme_new("Night", 1780298, 13227775, 8037119));
    var rose = theme_new("Rose", 2756120, 16767458, 16735631);
    rose.favorite = true;
    themes3.push(rose);
    check(set_themes(p3, themes3), "set_themes reports changed");
    check(set_active_theme(p3, true, "Night"), "set_active_theme reports changed");
    var bytes3 = stored_to_json(p3);
    let expect3: const u8[:] = "{\"volume\":0.8,\"background\":\"C:/pictures/night.png\",\"background_enabled\":true,\"background_blur\":0.8,\"background_transparency\":0.38,\"downloads\":false,\"eq\":[6.0,-3.0,0.0,1.5,9.0,2.0,-1.5,0.0,3.0,4.5],\"themes\":[{\"name\":\"Night\",\"primary\":1780298,\"secondary\":13227775,\"accent\":8037119,\"favorite\":false,\"lyrics_fill\":null,\"lyrics_outline\":null,\"visualizer_mode\":\"album_art\",\"visualizer_color\":null,\"background\":null,\"background_blur\":0.55,\"background_transparency\":0.38},{\"name\":\"Rose\",\"primary\":2756120,\"secondary\":16767458,\"accent\":16735631,\"favorite\":true,\"lyrics_fill\":null,\"lyrics_outline\":null,\"visualizer_mode\":\"album_art\",\"visualizer_color\":null,\"background\":null,\"background_blur\":0.55,\"background_transparency\":0.38}],\"active_theme\":\"Night\"}";
    check(bytes3 == expect3, "themes restart: bytes are serde_json's compact output");
    if bytes3 != expect3 {
        print("  got:      ", bytes3);
        print("  expected: ", expect3);
    }
    var back3, ok3 = stored_from_json(bytes3);
    check(ok3, "themes restart: written JSON parses");
    normalise_stored(back3);
    check(back3.has_background && back3.background[..] == "C:/pictures/night.png", "themes restart: background path");
    check(near(back3.background_blur, 0.8), "themes restart: blur 0.8");
    check(!back3.downloads, "themes restart: downloads off");
    check(eq_is(back3, gains3), "themes restart: EQ gains");
    check(back3.themes.len == 2 && theme_eq(back3.themes[0], themes3[0]) && theme_eq(back3.themes[1], themes3[1]), "themes restart: themes equal");
    check(back3.has_active_theme && back3.active_theme[..] == "Night", "themes restart: active theme Night");

    // ---- Rust test 4: equalizer_values_are_clamped_and_padded (prefs.rs:407-418) ----
    var empty_gains: f32[0] = [];
    check(gains_is(normalise_eq(empty_gains), [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "normalise_eq([]) is flat");
    check(gains_is(normalise_eq([40.0]), [12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "normalise_eq([40]) clamps to EQ_RANGE_DB");
    var nan_gains_in: f32[2] = [0.0 / 0.0, -40.0];
    check(gains_is(normalise_eq(nan_gains_in), [0.0, -12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "normalise_eq([NaN,-40]) is [0,-12,0...]");
    var inf_gains_in: f32[1] = [1.0 / 0.0];
    check(gains_is(normalise_eq(inf_gains_in), [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "normalise_eq([inf]) is flat (non-finite -> 0)");

    // ---- Rust test 5: legacy_theme_json_deserializes_with_defaults (prefs.rs:420-430) ----
    var doc: u8[>..] = [];
    doc.append("{\"name\":\"Old\",\"primary\":1779274,\"secondary\":13227775,\"accent\":8037119}");
    var legacy_root_holder: Stored = stored_default();
    let legacy, ok_legacy = stored_from_json("{\"themes\":[{\"name\":\"Old\",\"primary\":1779274,\"secondary\":13227775,\"accent\":8037119}]}");
    check(ok_legacy && legacy.themes.len == 1, "legacy theme JSON parses");
    if ok_legacy && legacy.themes.len == 1 {
        let rec = legacy.themes[0];
        check(rec.name[..] == "Old", "legacy theme: name Old");
        check(rec.primary == 1779274 && rec.secondary == 13227775 && rec.accent == 8037119, "legacy theme: colours");
        check(!rec.has_lyrics_fill && !rec.has_lyrics_outline, "legacy theme: lyrics colours are None");
        check(rec.visualizer_mode == VisualizerColorRec.AlbumArt, "legacy theme: visualizer_mode AlbumArt");
        check(!rec.has_visualizer_color, "legacy theme: visualizer_color is None");
        check(rec.background_blur == DEFAULT_BLUR && rec.background_transparency == DEFAULT_TRANSPARENCY, "legacy theme: blur/transparency defaults");
    }
    check(legacy_root_holder.volume == DEFAULT_VOLUME, "legacy fixture sanity (default volume)");

    // ---- Derived: serde defaults from `{}` and default bytes (R96-136) ----
    var pdef, ok_def = stored_from_json("{}");
    check(ok_def, "{} parses");
    check(pdef.volume == 0.8 && !pdef.has_background && pdef.background_enabled
        && pdef.background_blur == 0.55 && pdef.background_transparency == 0.38
        && pdef.downloads && pdef.eq_len == 0 && pdef.themes.len == 0 && !pdef.has_active_theme,
        "{} is exactly Stored::default");
    var dflt = stored_default();
    let expect_def: const u8[:] = "{\"volume\":0.8,\"background\":null,\"background_enabled\":true,\"background_blur\":0.55,\"background_transparency\":0.38,\"downloads\":true,\"eq\":[],\"themes\":[],\"active_theme\":null}";
    check(stored_to_json(dflt) == expect_def, "Stored::default bytes are serde's");
    // Rust's exact output, spaced, must read back (serde accepts ws).
    var spaced, ok_sp = stored_from_json("{ \"volume\" : 0.25 , \"downloads\" : false }");
    check(ok_sp && near(spaced.volume, 0.25) && !spaced.downloads, "reader accepts spaced JSON");

    // ---- Derived: open-time clamps and blank-theme retention (R175-183) ----
    var hot, ok_hot = stored_from_json("{\"volume\":1.7,\"background_blur\":-2.0,\"background_transparency\":5.0,\"eq\":[40.0,-40.0],\"themes\":[{\"name\":\"  \",\"primary\":1,\"secondary\":2,\"accent\":3},{\"name\":\"Kept\",\"primary\":1,\"secondary\":2,\"accent\":3}]}");
    check(ok_hot, "out-of-range JSON parses (clamping is open's job)");
    normalise_stored(hot);
    check(hot.volume == 1.0 && hot.background_blur == 0.0 && hot.background_transparency == 1.0, "open clamps volume/blur/transparency to 0..1");
    check(eq_is(hot, [12.0, -12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), "open normalises short EQ to 10 clamped gains");
    check(hot.themes.len == 1 && hot.themes[0].name[..] == "Kept", "open drops blank-named themes");

    // ---- Derived: serde rejections (whole read fails -> defaults) ----
    var rej1, ok_r1 = stored_from_json("{\"volume\":\"loud\"}");
    check(!ok_r1, "rejects string volume");
    var rej2, ok_r2 = stored_from_json("{\"volume\":0.5,\"volume\":0.6}");
    check(!ok_r2, "rejects duplicated volume field");
    var rej3, ok_r3 = stored_from_json("{\"themes\":[{\"name\":\"X\",\"primary\":1,\"secondary\":2}]}");
    check(!ok_r3, "rejects theme missing accent");
    var rej4, ok_r4 = stored_from_json("{\"themes\":[{\"name\":\"X\",\"primary\":-1,\"secondary\":2,\"accent\":3}]}");
    check(!ok_r4, "rejects negative u32 colour");
    var rej5, ok_r5 = stored_from_json("{\"themes\":[{\"name\":\"X\",\"primary\":4294967296,\"secondary\":2,\"accent\":3}]}");
    check(!ok_r5, "rejects u32 colour overflow");
    var rej6, ok_r6 = stored_from_json("{\"themes\":[{\"name\":\"X\",\"primary\":1,\"secondary\":2,\"accent\":3,\"visualizer_mode\":\"sparkly\"}]}");
    check(!ok_r6, "rejects unknown visualizer_mode");
    var rej7, ok_r7 = stored_from_json("[1,2,3]");
    check(!ok_r7, "rejects non-object root");
    var unk, ok_unk = stored_from_json("{\"future_field\":123,\"volume\":0.25}");
    check(ok_unk && near(unk.volume, 0.25), "ignores unknown fields (serde default)");

    // ---- Derived: full-field theme round-trip, snake_case variants ----
    var full = theme_new("Full", 1, 2, 3);
    full.favorite = true;
    full.has_lyrics_fill = true;
    full.lyrics_fill = 0xff00ff;
    full.has_lyrics_outline = true;
    full.lyrics_outline = 7;
    full.visualizer_mode = VisualizerColorRec.Custom;
    full.has_visualizer_color = true;
    full.visualizer_color = 0x00ff00;
    full.has_background = true;
    full.background = "bg.png";
    full.background_blur = 0.25;
    full.background_transparency = 1.0;
    var pfull = stored_default();
    var fulls: ThemeRec[>..] = [];
    fulls.push(full);
    set_themes(pfull, fulls);
    var full_bytes = stored_to_json(pfull);
    let expect_full: const u8[:] = "{\"volume\":0.8,\"background\":null,\"background_enabled\":true,\"background_blur\":0.55,\"background_transparency\":0.38,\"downloads\":true,\"eq\":[],\"themes\":[{\"name\":\"Full\",\"primary\":1,\"secondary\":2,\"accent\":3,\"favorite\":true,\"lyrics_fill\":16711935,\"lyrics_outline\":7,\"visualizer_mode\":\"custom\",\"visualizer_color\":65280,\"background\":\"bg.png\",\"background_blur\":0.25,\"background_transparency\":1.0}],\"active_theme\":null}";
    check(full_bytes == expect_full, "full theme bytes are serde's (custom variant)");
    if full_bytes != expect_full {
        print("  got:      ", full_bytes);
        print("  expected: ", expect_full);
    }
    var back_full, ok_full = stored_from_json(full_bytes);
    check(ok_full && back_full.themes.len == 1 && theme_eq(back_full.themes[0], full), "full theme round-trips field for field");
    var acc, ok_acc = stored_from_json("{\"themes\":[{\"name\":\"A\",\"primary\":1,\"secondary\":2,\"accent\":3,\"visualizer_mode\":\"accent\"}]}");
    check(ok_acc && acc.themes.len == 1 && acc.themes[0].visualizer_mode == VisualizerColorRec.Accent, "visualizer_mode accent reads");

    // ---- Derived: setter epsilon guards (R201-205 etc.) ----
    var pe = stored_default();
    check(!set_volume(pe, 0.80005), "set_volume within 1e-4 is a no-op");
    check(pe.volume == 0.8, "no-op set_volume keeps the old value");
    check(set_volume(pe, 1.7) && pe.volume == 1.0, "set_volume clamps to 1.0");
    check(!set_volume(pe, 1.0), "set_volume at same value is a no-op");
    check(!set_downloads(pe, true), "set_downloads same value is a no-op");
    check(!set_active_theme(pe, false, ""), "set_active_theme None->None is a no-op");
    var same_gains: f32[10] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    check(set_eq(pe, same_gains), "set_eq from empty(eq len 0) reports changed");
    check(!set_eq(pe, same_gains), "set_eq identical gains are a no-op");
    var tiny_gains: f32[10] = [0.0005, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    check(!set_eq(pe, tiny_gains), "set_eq within 1e-3 is a no-op");

    // ---- Derived: eq_band_label (R27-33) ----
    check(eq_band_label(0) == "31" && eq_band_label(1) == "62" && eq_band_label(4) == "500", "band labels below 1k");
    check(eq_band_label(5) == "1k" && eq_band_label(9) == "16k", "band labels at/above 1k");
    check(eq_band_label(10).len == 0 && eq_band_label(-1).len == 0, "band label out of range is empty");

    // ---- Derived: ThemeRec::new defaults (R77-92) ----
    let tn = theme_new("N", 10, 20, 30);
    check(!tn.favorite && !tn.has_lyrics_fill && !tn.has_lyrics_outline
        && tn.visualizer_mode == VisualizerColorRec.AlbumArt && !tn.has_visualizer_color
        && !tn.has_background && tn.background_blur == DEFAULT_BLUR
        && tn.background_transparency == DEFAULT_TRANSPARENCY, "theme_new defaults match Rust");

    // ---- Derived: C export scalars ----
    check(v1_prefs_clamp01(1.7) == 1.0 && v1_prefs_clamp01(-0.5) == 0.0, "v1_prefs_clamp01 clamps");
    check(v1_prefs_normalise_eq_gain(40.0) == 12.0 && v1_prefs_normalise_eq_gain(0.0 / 0.0) == 0.0, "v1_prefs_normalise_eq_gain");
    check(v1_prefs_scalar01_changed(0.8, 0.80005) == 0 && v1_prefs_scalar01_changed(0.8, 0.9) == 1, "v1_prefs_scalar01_changed");
    let hz5 = v1_eq_band_hz(5);
    check(hz5.ok == 1 && hz5.hz == 1000.0 && v1_eq_band_hz(10).ok == 0, "v1_eq_band_hz");

    // ---- store.rs derived cases ----
    check(cover_key("") == "cbf29ce484222325", "cover_key(empty) is the FNV offset basis");
    check(cover_key("a") == "af63dc4c8601ec8c", "cover_key(a) FNV-1a vector");
    check(cover_key("https://example.com/cover.jpg") == "f416ef6a9221dfd2", "cover_key(url) FNV-1a vector");
    check(cover_key("dQw4w9WgXcQ") == "a09eed42613321dd", "cover_key(video id) FNV-1a vector");
    check(cover_key("x").len == 16, "cover_key is 16 hex digits");

    check(safe_id("abc123_-XYZ"), "safe_id accepts alnum - _");
    check(safe_id("-") && safe_id("_"), "safe_id accepts lone - and _");
    check(!safe_id(""), "safe_id rejects empty");
    check(safe_id("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), "safe_id accepts 64 bytes");
    check(!safe_id("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), "safe_id rejects 65 bytes");
    check(!safe_id("a/b") && !safe_id("a.b") && !safe_id("a b") && !safe_id("a\\b"), "safe_id rejects slash dot space backslash");
    check(!safe_id("caf\xc3\xa9"), "safe_id rejects non-ASCII bytes");
    check(v1_safe_id("abc-1") == 1 && v1_safe_id("a/b") == 0, "v1_safe_id matches safe_id");
    check(tmp_path("covers/x.jpg") == "covers/x.jpg.tmp", "tmp_path appends .tmp");
    check(v1_now_secs() > 1700000000, "v1_now_secs is a sane epoch value");

    // ---- exponent-layout smoke: f32 digits survive via format_f32_json ----
    var pexp = stored_default();
    pexp.background_blur = 10000000000000000.0;
    var exp_bytes = stored_to_json(pexp);
    var back_exp, ok_exp = stored_from_json(exp_bytes);
    check(ok_exp && back_exp.background_blur == pexp.background_blur, "1e16 f32 blur round-trips semantically");
    print("info: 1e16 written as ", exp_bytes);

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
