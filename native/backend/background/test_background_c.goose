// test_background_c.goose -- standalone harness for the C exports in
// background_c.goose. Drives the EXPORT functions (v1_frost_rgba /
// v1_bc7_rgba) exactly as a C host will through v1background.h, and
// compares against the internal threaded kernels: frost export ==
// frost_threads byte-equal, BC7 export == bc7_threads bytes, and
// wrong-length calls are safe no-ops (frost buffer untouched, BC7
// returns 0 and writes nothing). Prints PASS/FAIL per check, exits
// nonzero on any failure.
// Run: goose build test_background_c.goose && ./test_background_c
// (threaded kernels require a built executable, not the JIT run.)

import background_c;
import background;
import std;
import os;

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

fn bytes_eq(a: const u8[:], b: const u8[:]) -> bool {
    if a.len != b.len { return false; }
    var i: i64 = 0;
    while i < a.len {
        if a[i] != b[i] { return false; }
        i += 1;
    }
    return true;
}

// Same deterministic gradient + LCG pattern as test_background.goose.
fn pattern(w: i64, h: i64, seed: i64) -> u8[>..] {
    var img: u8[>..] = [];
    var s = seed;
    var y: i64 = 0;
    while y < h {
        var x: i64 = 0;
        while x < w {
            s = (s * 6364136223846793005 + 1442695040888963407) >> 33;
            let n = (s >> 8) & 255;
            img.push(((x * 255) / max(1, w) + n / 3) as u8);
            img.push(((y * 255) / max(1, h) + n / 5) as u8);
            img.push((128 + n / 2) as u8);
            img.push((200 + n / 7) as u8);
            x += 1;
        }
        y += 1;
    }
    return img;
}

fn clone_of(src: const u8[:]) -> u8[>..] {
    var out: u8[>..] = [];
    out.append(src);
    return out;
}

fn frost_export_case(w: i64, h: i64, strength: f32, name: const u8[:]) {
    let base = pattern(w, h, 12345 + w * 100 + h);
    var via_threads = clone_of(base);
    var via_export = clone_of(base);
    frost_threads(via_threads, w as u32, h as u32, strength);
    v1_frost_rgba(via_export, w as u32, h as u32, strength);
    check(bytes_eq(via_threads, via_export), name);
}

fn bc7_export_case(w: i64, h: i64, name: const u8[:]) {
    let img = pattern(w, h, 4242 + w * 7 + h);
    let want = bc7_threads(img, w as u32, h as u32);
    var out: u8[>..] = [];
    out.resize(want.len, 171);
    let n = v1_bc7_rgba(img, w as u32, h as u32, out);
    check(n == want.len as u32 && bytes_eq(want, out), name);
}

fn filled(n: i64, v: u8) -> u8[>..] {
    var buf: u8[>..] = [];
    buf.resize(n, v);
    return buf;
}

fn all_eq(buf: const u8[:], v: u8) -> bool {
    var i: i64 = 0;
    while i < buf.len {
        if buf[i] != v { return false; }
        i += 1;
    }
    return true;
}

fn main() {
    print("hardware_threads() = ", hardware_threads());

    // Frost export == threaded kernel, byte-equal (this also proves the
    // mutable u8[:] slice crosses the ABI: fx is the caller's own
    // resizable buffer, and its bytes change in place).
    frost_export_case(17, 13, 0.7, "exports: frost 17x13 strength 0.7 == frost_threads");
    frost_export_case(64, 64, 0.5, "exports: frost 64x64 strength 0.5 == frost_threads");
    frost_export_case(65, 63, 1.0, "exports: frost 65x63 strength 1.0 == frost_threads");
    frost_export_case(3, 5, 0.0, "exports: frost 3x5 strength 0.0 (shade only) == frost_threads");

    // BC7 export == threaded kernel bytes, return count exact.
    bc7_export_case(17, 13, "exports: bc7 17x13 == bc7_threads");
    bc7_export_case(64, 64, "exports: bc7 64x64 == bc7_threads");
    bc7_export_case(7, 5, "exports: bc7 7x5 == bc7_threads");

    // Wrong-length frost: 16-byte buffer claimed as 8x8 (needs 256).
    // Must be a no-op: bytes untouched, no trap.
    {
        var buf = filled(16, 90);
        v1_frost_rgba(buf, 8, 8, 0.7);
        check(all_eq(buf, 90), "exports: frost wrong-length is a no-op");
    }

    // Zero-dimension frost: no-op.
    {
        var buf = filled(16, 91);
        v1_frost_rgba(buf, 0, 4, 0.7);
        v1_frost_rgba(buf, 4, 0, 0.7);
        check(all_eq(buf, 91), "exports: frost zero-dimension is a no-op");
    }

    // Wrong-length BC7 input: returns 0, out buffer untouched.
    {
        let img = filled(16, 120);
        var out = filled(64, 171);
        let n = v1_bc7_rgba(img, 8, 8, out);
        check(n == 0 && all_eq(out, 171), "exports: bc7 wrong-length input returns 0, out untouched");
    }

    // Too-small BC7 out buffer (7x5 needs 64 bytes; give 63): 0, untouched.
    {
        let img = pattern(7, 5, 99);
        var out = filled(63, 172);
        let n = v1_bc7_rgba(img, 7, 5, out);
        check(n == 0 && all_eq(out, 172), "exports: bc7 too-small out returns 0, out untouched");
    }

    // Zero-dimension BC7: returns 0.
    {
        let img = filled(16, 120);
        var out = filled(64, 173);
        let n = v1_bc7_rgba(img, 0, 4, out);
        check(n == 0 && all_eq(out, 173), "exports: bc7 zero-dimension returns 0");
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
