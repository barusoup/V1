// test_backend_c.goose -- standalone harness for the C exports in
// backend_c.goose. Drives the EXPORT functions (v1be_*), not the internal
// backend.goose API. Expected values are the Rust backend.rs behaviour:
// the refuse table, the serve-loop dispatch, the semaphore sizes, the
// 1s-doubling retry capped at 15s, and cover_url's rewrite cases.
// Prints PASS/FAIL per check, exits nonzero if any check fails.
// Run: goose run test_backend_c.goose

import backend_c;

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

fn check_eq(got: i64, want: i64, name: const u8[:]) {
    let ok = got == want;
    check(ok, name);
    if !ok {
        print("  got = ", got, " want = ", want);
    }
}

fn slice_eq(a: const u8[:], b: const u8[:]) -> bool {
    if a.len != b.len { return false; }
    var i: i64 = 0;
    while i < a.len {
        if a[i] != b[i] { return false; }
        i += 1;
    }
    return true;
}

fn check_cover(url: const u8[:], want: const u8[:], name: const u8[:]) {
    var buf: u8[512];
    var out: u8[:] = buf[0..512];
    let n = v1be_cover_url(url, out);
    var ok: bool = n == want.len;
    if ok {
        ok = slice_eq(out[0..n], want);
    }
    check(ok, name);
    if !ok {
        print("  got len = ", n, " want len = ", want.len);
    }
}

fn main() {
    // Refusal table: answered kinds, then the silent ones.
    check_eq(v1be_refuse_event(0), 0, "refuse Search -> SearchFailed");
    check_eq(v1be_refuse_event(1), 1, "refuse Play -> PlayFailed");
    check_eq(v1be_refuse_event(4), 2, "refuse Lyrics -> Lyrics");
    check_eq(v1be_refuse_event(5), 3, "refuse Artist -> Artist");
    check_eq(v1be_refuse_event(6), 4, "refuse Album -> Album");
    check_eq(v1be_refuse_event(7), 5, "refuse Length -> Length");
    check_eq(v1be_refuse_event(8), 6, "refuse SongMeta -> SongMeta");
    check_eq(v1be_refuse_event(9), 7, "refuse Download -> DownloadFailed");
    check_eq(v1be_refuse_event(3), 8, "refuse Cover -> CoverFailed");
    check_eq(v1be_refuse_event(2), -1, "refuse Preload is silent");
    check_eq(v1be_refuse_event(10), -1, "refuse KeepCover is silent");
    check_eq(v1be_refuse_event(11), -1, "refuse Shutdown is silent");
    check_eq(v1be_refuse_event(12), -1, "refuse unknown kind is silent");
    check_eq(v1be_refuse_event(-1), -1, "refuse negative kind is silent");

    // Dispatch: search/play replace, everything else spawns, shutdown breaks.
    check_eq(v1be_dispatch(0), 0, "dispatch Search replaces");
    check_eq(v1be_dispatch(1), 1, "dispatch Play replaces");
    check_eq(v1be_dispatch(11), 3, "dispatch Shutdown breaks");
    check_eq(v1be_dispatch(2), 2, "dispatch Preload spawns");
    check_eq(v1be_dispatch(3), 2, "dispatch Cover spawns");
    check_eq(v1be_dispatch(9), 2, "dispatch Download spawns");
    check_eq(v1be_dispatch(12), -1, "dispatch unknown kind falls back");

    // Gate limits mirror the Rust semaphores.
    check_eq(v1be_gate_limit(2), 1, "gate Preload = 1");
    check_eq(v1be_gate_limit(3), 8, "gate Cover = 8");
    check_eq(v1be_gate_limit(7), 4, "gate Length = 4");
    check_eq(v1be_gate_limit(8), 2, "gate SongMeta = 2");
    check_eq(v1be_gate_limit(9), 2, "gate Download = 2");
    check_eq(v1be_gate_limit(0), -1, "gate Search = none");
    check_eq(v1be_gate_limit(1), -1, "gate Play = none");

    // Retry backoff: 1s doubling, 15s cap, no overflow on huge attempts.
    check_eq(v1be_retry_wait_ms(0), 1000, "retry attempt 0 = 1s");
    check_eq(v1be_retry_wait_ms(1), 2000, "retry attempt 1 = 2s");
    check_eq(v1be_retry_wait_ms(2), 4000, "retry attempt 2 = 4s");
    check_eq(v1be_retry_wait_ms(3), 8000, "retry attempt 3 = 8s");
    check_eq(v1be_retry_wait_ms(4), 15000, "retry attempt 4 = 15s cap");
    check_eq(v1be_retry_wait_ms(5), 15000, "retry attempt 5 stays capped");
    check_eq(v1be_retry_wait_ms(100), 15000, "retry attempt 100 stays capped");

    // Cover URL rewrite, the Rust cases.
    check_cover(
        "https://lh3.googleusercontent.com/a/XYZ=w64",
        "https://lh3.googleusercontent.com/a/XYZ=w256-h256-l90-rj",
        "cover sized googleusercontent host rewrites",
    );
    check_cover(
        "https://yt3.ggpht.com/abc=s48",
        "https://yt3.ggpht.com/abc=s48",
        "cover size spec not starting with w is unchanged",
    );
    check_cover(
        "https://example.com/pic=w64",
        "https://example.com/pic=w64",
        "cover non-Google host is unchanged",
    );
    check_cover(
        "https://lh3.googleusercontent.com/a/XYZ",
        "https://lh3.googleusercontent.com/a/XYZ",
        "cover sized host without '=' is unchanged",
    );
    check_cover(
        "https://lh3.googleusercontent.com/a/XYZ=",
        "https://lh3.googleusercontent.com/a/XYZ=",
        "cover trailing '=' is unchanged",
    );
    check_cover("", "", "cover empty URL stays empty");

    // Too-small output buffer reports -1.
    {
        var tiny_buf: u8[3];
        var tiny: u8[:] = tiny_buf[0..3];
        let n = v1be_cover_url("https://example.com/a-long-cover-url", tiny);
        check_eq(n, -1, "cover too-small buffer -> -1");
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
