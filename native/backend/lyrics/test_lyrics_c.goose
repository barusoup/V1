// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// test_lyrics_c.goose -- harness for the C export surface in
// lyrics_c.goose. Drives the exported v1ly_* functions exactly as
// the Rust shell will through v1lyrics.h: handle from v1ly_new,
// loads by byte slice, scalar queries, line time/text through
// out-parameters and a caller buffer, then v1ly_free. Prints
// PASS/FAIL per case and exits nonzero if any case fails.
// Run: goose build test_lyrics_c.goose && ./test_lyrics_c

import std;
import lyrics_c;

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

// Copy line idx of handle h into a fresh buffer via the export and
// compare the copied prefix with want. cap < 0 uses a generous cap.
fn text_is(h: i64, idx: i64, cap: i64, want: const u8[:]) -> bool {
    var buf: u8[>..] = [];
    buf.resize(64, 0);
    let n = v1ly_line_text(h, idx, buf, if cap < 0 { 64 } else { cap });
    return n == want.len && buf[..n] == want;
}

fn main() {
    // ---- fresh and invalid handles answer safe codes ----
    {
        let h = v1ly_new();
        var ms: u64 = 777;
        var at: u64 = 888;
        check(h != 0
            && v1ly_kind(h) == 0 && v1ly_settles(h) == 0 && v1ly_count(h) == 0
            && v1ly_source(h) == -1 && v1ly_line_text_len(h, 0) == -1
            && v1ly_line_time(h, 0, ms) == 0 && ms == 777
            && v1ly_active_line(h, 1000, at) == 0 && at == 888,
            "fresh_handle_is_none");
        v1ly_free(h);
    }
    {
        var ms: u64 = 1;
        var at: u64 = 2;
        v1ly_free(0);
        v1ly_free(9999);
        check(v1ly_kind(0) == 0 && v1ly_count(0) == 0 && v1ly_source(0) == -1
            && v1ly_line_text_len(0, 0) == -1 && v1ly_line_time(0, 0, ms) == 0
            && v1ly_active_line(0, 0, at) == 0
            && v1ly_load_lrc(0, "[00:01.00]x", 1) == 0
            && v1ly_load_ttml(0, "<tt/>", 0) == 0,
            "invalid_handle_zero_is_safe");
    }

    // ---- LRC: two timed lines plus a +500ms offset ----
    let h = v1ly_new();
    {
        let r = v1ly_load_lrc(h,
            "[offset:+500]\n[00:02.00]first line\n[00:05.00]second\n", 1);
        var ms0: u64 = 0;
        var ms1: u64 = 0;
        var bad: u64 = 555;
        check(r == 1 && v1ly_kind(h) == 1 && v1ly_settles(h) == 1
            && v1ly_count(h) == 2 && v1ly_source(h) == 1
            && v1ly_line_time(h, 0, ms0) == 1 && ms0 == 1500
            && v1ly_line_time(h, 1, ms1) == 1 && ms1 == 4500
            && v1ly_line_time(h, 2, bad) == 0 && bad == 555
            && v1ly_line_time(h, -1, bad) == 0 && bad == 555,
            "lrc_load_kind_times_source");
        check(v1ly_line_text_len(h, 0) == 10 && v1ly_line_text_len(h, 1) == 6
            && v1ly_line_text_len(h, 2) == -1
            && text_is(h, 0, -1, "first line")
            && text_is(h, 1, -1, "second")
            && text_is(h, 0, 4, "firs")
            && text_is(h, 0, 0, ""),
            "lrc_line_text_and_cap");
        var at: u64 = 999;
        check(v1ly_active_line(h, 0, at) == 0 && at == 999
            && v1ly_active_line(h, 1499, at) == 0 && at == 999
            && v1ly_active_line(h, 1500, at) == 1 && at == 0
            && v1ly_active_line(h, 4499, at) == 1 && at == 0
            && v1ly_active_line(h, 4500, at) == 1 && at == 1
            && v1ly_active_line(h, 500000, at) == 1 && at == 1,
            "lrc_active_line_positions");
    }

    // ---- plain LRC (every stamp at zero): kind 2, never settles ----
    {
        let r = v1ly_load_lrc(h, "[00:00.00]a\n[00:00.00]b", 1);
        var at: u64 = 7;
        check(r == 1 && v1ly_kind(h) == 2 && v1ly_settles(h) == 0
            && v1ly_count(h) == 2 && text_is(h, 1, -1, "b")
            && v1ly_active_line(h, 1000, at) == 0 && at == 7,
            "lrc_plain_kind_and_active");
        check(v1ly_load_lrc(h, "just words\nmore words", 1) == 0
            && v1ly_kind(h) == 0 && v1ly_count(h) == 0 && v1ly_source(h) == -1,
            "lrc_no_stamps_clears_state");
    }

    // ---- TTML: small word-timed document, Boidu source ----
    {
        let r = v1ly_load_ttml(h,
            "<tt><body><div><p begin=\"1\">hello</p><p begin=\"2.5\">world</p></div></body></tt>", 0);
        var ms1: u64 = 0;
        var at:  u64 = 0;
        check(r == 1 && v1ly_kind(h) == 1 && v1ly_settles(h) == 1
            && v1ly_count(h) == 2 && v1ly_source(h) == 0
            && v1ly_line_time(h, 1, ms1) == 1 && ms1 == 2500
            && text_is(h, 0, -1, "hello") && text_is(h, 1, -1, "world")
            && v1ly_active_line(h, 2499, at) == 1 && at == 0
            && v1ly_active_line(h, 2500, at) == 1 && at == 1,
            "ttml_load_kind_times_text_active");
        check(v1ly_load_ttml(h, "<tt><body/></tt>", 0) == 0
            && v1ly_kind(h) == 0 && v1ly_count(h) == 0,
            "ttml_empty_is_zero_and_clears");
        let bad_tri = v1ly_load_ttml(h, "<tt><body><p begin=\"1\">oops</div>", 0);
        check(bad_tri == -1 && v1ly_kind(h) == 0 && v1ly_count(h) == 0
            && v1ly_source(h) == -1 && v1ly_line_text_len(h, 0) == -1,
            "ttml_malformed_is_minus1_and_clears");
    }

    // ---- two live handles keep independent ranges ----
    let h2 = v1ly_new();
    {
        let r1 = v1ly_load_lrc(h, "[00:01.00]one\n[00:02.00]two", 1);
        let r2 = v1ly_load_ttml(h2,
            "<tt><body><div><p>one</p><p>two</p></div></body></tt>", 0);
        check(r1 == 1 && r2 == 1
            && v1ly_kind(h) == 1 && v1ly_kind(h2) == 2
            && v1ly_count(h) == 2 && v1ly_count(h2) == 2
            && text_is(h, 1, -1, "two") && text_is(h2, 0, -1, "one")
            && v1ly_settles(h) == 1 && v1ly_settles(h2) == 0,
            "two_handles_independent");
    }

    // ---- load_lines: caller-supplied synced, plain, instrumental ----
    {
        var times: u64[>..] = [];
        times.push(1500);
        times.push(4500);
        var lens: u64[>..] = [];
        lens.push(5);
        lens.push(6);
        var at: u64 = 999;
        let r = v1ly_load_lines(h, times, lens, "firstsecond", 1, 1);
        check(r == 1 && v1ly_kind(h) == 1 && v1ly_settles(h) == 1
            && v1ly_count(h) == 2 && v1ly_source(h) == 1
            && text_is(h, 0, -1, "first") && text_is(h, 1, -1, "second")
            && v1ly_active_line(h, 1499, at) == 0 && at == 999
            && v1ly_active_line(h, 4500, at) == 1 && at == 1,
            "load_lines_synced");
        // Length mismatch refuses and clears.
        var short_lens: u64[>..] = [];
        short_lens.push(5);
        check(v1ly_load_lines(h, times, short_lens, "firstsecond", 1, 1) == 0
            && v1ly_kind(h) == 0,
            "load_lines_mismatch_clears");
        // Plain (kind 2) over the same lines: times stored, never settles.
        let rp = v1ly_load_lines(h, times, lens, "firstsecond", 0, 2);
        check(rp == 1 && v1ly_kind(h) == 2 && v1ly_settles(h) == 0
            && v1ly_count(h) == 2 && v1ly_source(h) == 0
            && v1ly_active_line(h, 4500, at) == 0 && at == 1,
            "load_lines_plain");
        // Instrumental (kind 3): no lines, settles.
        var no_times: u64[>..] = [];
        var no_lens: u64[>..] = [];
        let ri = v1ly_load_lines(h, no_times, no_lens, "", 0, 3);
        check(ri == 1 && v1ly_kind(h) == 3 && v1ly_settles(h) == 1
            && v1ly_count(h) == 0 && v1ly_line_text_len(h, 0) == -1,
            "load_lines_instrumental");
        check(v1ly_load_lines(h, no_times, no_lens, "", 0, 0) == 0
            && v1ly_kind(h) == 0,
            "load_lines_bad_kind_clears");
    }

    // ---- free, then reuse-after-free answers safe codes ----
    {
        v1ly_free(h);
        var ms:  u64     = 42;
        var at:  u64     = 43;
        var buf: u8[>..] = [];
        buf.resize(8, 0);
        check(v1ly_kind(h) == 0 && v1ly_settles(h) == 0 && v1ly_count(h) == 0
            && v1ly_source(h) == -1 && v1ly_line_text_len(h, 0) == -1
            && v1ly_line_time(h, 0, ms) == 0 && ms == 42
            && v1ly_line_text(h, 0, buf, 8) == -1
            && v1ly_active_line(h, 1000, at) == 0 && at == 43
            && v1ly_load_lrc(h, "[00:01.00]x", 1) == 0
            && v1ly_load_ttml(h, "<tt/>", 0) == 0,
            "reuse_after_free_is_safe");
        // The other handle is untouched by the free.
        check(v1ly_kind(h2) == 2 && text_is(h2, 1, -1, "two"),
            "free_leaves_other_handle");
        v1ly_free(h);  // double free is a no-op
        let h3 = v1ly_new();
        let r3 = v1ly_load_lrc(h3, "[00:01.00]again\n[00:03.00]back", 1);
        check(h3 != 0 && r3 == 1 && v1ly_kind(h3) == 1
            && text_is(h3, 0, -1, "again") && v1ly_count(h3) == 2,
            "new_after_free_works");
        v1ly_free(h3);
    }
    v1ly_free(h2);

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
