// test_range.goose -- standalone harness for range.goose.
// Every case from the Rust #[cfg(test)] module in
// crates/yt-proxy/src/range.rs (lines 77-170), plus a few edge cases
// the Rust module implies. Prints PASS/FAIL per case, exits nonzero
// if any case fails. Run: goose build test_range.goose && ./test_range

import range;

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

fn is_full(w: Want) -> bool {
    match w {
        Full => true,
        Range r => false,
    }
}

fn is_range(w: Want, start: u64, has_end: bool, end: u64) -> bool {
    match w {
        Full => false,
        Range r => r.start == start && r.has_end == has_end && r.end == end,
    }
}

fn window_is(w: Want, total: u64, start: u64, end: u64) -> bool {
    let s, e, ok = resolve_window(w, total);
    return ok && s == start && e == end;
}

fn window_none(w: Want, total: u64) -> bool {
    let s, e, ok = resolve_window(w, total);
    return !ok;
}

fn cr_is(value: const u8[:], first: u64, last: u64, total: u64) -> bool {
    let f, l, t, ok = parse_content_range(value);
    return ok && f == first && l == last && t == total;
}

fn cr_none(value: const u8[:]) -> bool {
    let f, l, t, ok = parse_content_range(value);
    return !ok;
}

fn rng(start: u64) -> Want {
    return Want.Range { start: start, has_end: false, end: 0 };
}

fn rng_end(start: u64, end: u64) -> Want {
    return Want.Range { start: start, has_end: true, end: end };
}

fn main() {
    // parse_range: parses_the_forms_players_send
    check(is_full(parse_range_opt("", false)), "parse_range(None) == Full");
    check(is_range(parse_range("bytes=0-"), 0, false, 0), "parse_range(bytes=0-)");
    check(is_range(parse_range("bytes=10-19"), 10, true, 19), "parse_range(bytes=10-19)");
    check(is_full(parse_range("bytes=0-1,5-6")), "parse_range(multi-range) == Full");
    check(is_full(parse_range("items=0-")), "parse_range(items=0-) == Full");

    // resolve_window: windows_clamp_to_the_file
    check(window_is(Want.Full, 100, 0, 99), "resolve_window(Full, 100)");
    check(window_is(rng(90), 100, 90, 99), "resolve_window(90-, 100)");
    check(window_is(rng_end(90, 500), 100, 90, 99), "resolve_window(90-500, 100)");
    check(window_none(rng(100), 100), "resolve_window(100-, 100) == None");
    check(window_none(rng_end(5, 2), 100), "resolve_window(5-2, 100) == None");

    // parse_content_range: reads_all_three_numbers_from_content_range
    check(cr_is("bytes 4194304-8388607/582623249", 4194304, 8388607, 582623249), "parse_content_range(big)");
    check(cr_none("bytes */1000"), "parse_content_range(bytes */1000) == None");
    check(cr_none("bytes 0-9/*"), "parse_content_range(bytes 0-9/*) == None");
    check(cr_none("items 0-9/10"), "parse_content_range(items 0-9/10) == None");

    // total_from_content_range: reads_the_total_from_content_range
    let tot, tot_ok = total_from_content_range("bytes 0-0/582623249");
    check(tot_ok && tot == 582623249, "total_from_content_range(bytes 0-0/582623249)");
    let tot2, tot2_ok = total_from_content_range("bytes */*");
    check(!tot2_ok, "total_from_content_range(bytes */*) == None");

    // Edge cases implied by the Rust semantics.
    check(is_full(parse_range("")), "parse_range(empty) == Full");
    check(is_full(parse_range("bytes=18446744073709551616-")), "parse_range(u64 overflow start) == Full");
    check(is_full(parse_range("bytes=1-18446744073709551616")), "parse_range(u64 overflow end) == Full");
    check(is_range(parse_range("bytes=+5-9"), 5, true, 9), "parse_range(bytes=+5-9) Rust '+'");
    check(is_range(parse_range("  bytes=5-9  "), 5, true, 9), "parse_range(padded)");
    check(is_range(parse_range("bytes= 5 - 9"), 5, true, 9), "parse_range(spaces around dash)");
    check(is_full(parse_range("bytes=-9")), "parse_range(bytes=-9) == Full");
    check(is_full(parse_range("bytes=5")), "parse_range(no dash) == Full");
    check(window_none(Want.Full, 0), "resolve_window(Full, 0) == None");
    check(window_none(rng(0), 0), "resolve_window(0-, 0) == None");
    check(window_is(rng(0), 1, 0, 0), "resolve_window(0-, 1)");
    let ovf, ovf_ok = total_from_content_range("bytes 0-0/18446744073709551616");
    check(!ovf_ok, "total_from_content_range(u64 overflow) == None");
    check(cr_is("bytes 0-9/10", 0, 9, 10), "parse_content_range(small)");

    // C export surface.
    let pr = v1_parse_range("bytes=10-19");
    check(pr.kind == 1 && pr.start == 10 && pr.has_end == 1 && pr.end == 19, "v1_parse_range(bytes=10-19)");
    let pr0 = v1_parse_range("");
    check(pr0.kind == 0, "v1_parse_range(empty) == Full");
    let wr = v1_resolve_window(1, 90, 0, 0, 100);
    check(wr.ok == 1 && wr.start == 90 && wr.end == 99, "v1_resolve_window(90-, 100)");
    let wr_full = v1_resolve_window(0, 0, 0, 0, 100);
    check(wr_full.ok == 1 && wr_full.start == 0 && wr_full.end == 99, "v1_resolve_window(Full, 100)");
    let cr = v1_parse_content_range("bytes 0-9/*");
    check(cr.ok == 0, "v1_parse_content_range(bytes 0-9/*) not ok");
    check(v1_total_from_content_range("bytes 0-0/582623249") == 582623249, "v1_total_from_content_range(ok)");
    check(v1_total_from_content_range("bytes */*") == -1, "v1_total_from_content_range(invalid) == -1");

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
