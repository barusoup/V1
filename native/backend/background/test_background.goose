// test_background.goose -- standalone harness for background.goose.
// Golden equivalence: threaded output must byte-equal serial output on odd
// and even sizes, gradient+LCG noise patterns, and frost strengths spanning
// the sigma >= 0.6 blur gate (Rust L1024). BC7 also checked for the Rust
// test's shape (7x5 solid -> 64 bytes, mode bits 0x40) and exact size
// ceil(w/4)*ceil(h/4)*16. Prints PASS/FAIL per case, exits nonzero on any
// failure. Benchmarks print ms and speedup (os.clock_ns).
// Run: goose build test_background.goose && ./test_background
// (threaded kernels require a built executable, not the JIT run.)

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

// Deterministic gradient + LCG noise RGBA pattern (alpha varies too, so the
// box-blur alpha-preservation parity is exercised).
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

fn frost_case(w: i64, h: i64, strength: f32, name: const u8[:]) {
    let base = pattern(w, h, 12345 + w * 100 + h);
    var a = clone_of(base);
    var b = clone_of(base);
    frost_serial(a, w as u32, h as u32, strength);
    frost_threads(b, w as u32, h as u32, strength);
    check(bytes_eq(a, b), name);
}

fn blur_case(w: i64, h: i64, radius: i64, name: const u8[:]) {
    let base = pattern(w, h, 777 + w + h);
    var a = clone_of(base);
    var b = clone_of(base);
    var ta: u8[>..] = [];
    var tb: u8[>..] = [];
    box_blur_serial(a, ta, w as u32, h as u32, radius as u32);
    box_blur_threads(b, tb, w as u32, h as u32, radius as u32);
    check(bytes_eq(a, b), name);
}

fn bc7_case(w: i64, h: i64, name: const u8[:]) {
    let img = pattern(w, h, 4242 + w * 7 + h);
    let a = bc7_serial(img, w as u32, h as u32);
    let b = bc7_threads(img, w as u32, h as u32);
    let want = ceil_div(w, 4) * ceil_div(h, 4) * 16;
    check(bytes_eq(a, b) && a.len == want && a.len > 0, name);
}

fn ms(ns: i64) -> f64 {
    return (ns as f64) / 1000000.0;
}

fn bench_frost(w: i64, h: i64, strength: f32, label: const u8[:]) {
    let base = pattern(w, h, 999);
    var a = clone_of(base);
    let t0 = clock_ns();
    frost_serial(a, w as u32, h as u32, strength);
    let t1 = clock_ns();
    var b = clone_of(base);
    frost_threads(b, w as u32, h as u32, strength);
    let t2 = clock_ns();
    let s_ms = ms(t1 - t0);
    let t_ms = ms(t2 - t1);
    print("BENCH frost ", label, " ", w, "x", h, ": serial ", s_ms,
          " ms, threaded ", t_ms, " ms, speedup ", s_ms / t_ms,
          "x, equal=", bytes_eq(a, b));
    if !bytes_eq(a, b) { failures += 1; }
}

fn bench_bc7(w: i64, h: i64) {
    let img = pattern(w, h, 31337);
    let t0 = clock_ns();
    let a = bc7_serial(img, w as u32, h as u32);
    let t1 = clock_ns();
    let b = bc7_threads(img, w as u32, h as u32);
    let t2 = clock_ns();
    let s_ms = ms(t1 - t0);
    let t_ms = ms(t2 - t1);
    print("BENCH bc7 ", w, "x", h, ": serial ", s_ms,
          " ms, threaded ", t_ms, " ms, speedup ", s_ms / t_ms,
          "x, equal=", bytes_eq(a, b));
    if !bytes_eq(a, b) { failures += 1; }
}

fn bench_blur(w: i64, h: i64, radius: i64) {
    let base = pattern(w, h, 2718);
    var a = clone_of(base);
    var ta: u8[>..] = [];
    let t0 = clock_ns();
    box_blur_serial(a, ta, w as u32, h as u32, radius as u32);
    let t1 = clock_ns();
    var b = clone_of(base);
    var tb: u8[>..] = [];
    box_blur_threads(b, tb, w as u32, h as u32, radius as u32);
    let t2 = clock_ns();
    let s_ms = ms(t1 - t0);
    let t_ms = ms(t2 - t1);
    print("BENCH box_blur r=", radius, " ", w, "x", h, ": serial ", s_ms,
          " ms, threaded ", t_ms, " ms, speedup ", s_ms / t_ms,
          "x, equal=", bytes_eq(a, b));
    if !bytes_eq(a, b) { failures += 1; }
}

fn main() {
    print("hardware_threads() = ", hardware_threads());

    // Odd and even sizes, gradient+LCG pattern.
    frost_case(1, 1, 1.0, "frost 1x1 strength 1.0");
    frost_case(3, 5, 0.5, "frost 3x5 strength 0.5");
    frost_case(17, 13, 0.7, "frost 17x13 strength 0.7");
    frost_case(64, 64, 0.5, "frost 64x64 strength 0.5");
    frost_case(65, 63, 1.0, "frost 65x63 strength 1.0");

    // Frost strength cases around the Rust gates (L1022 clamp, L1024 sigma):
    // 0.0, just under the blur gate (0.02*26=0.52), just over it
    // (0.03*26=0.78), mid, full, and out-of-range clamps.
    frost_case(17, 13, 0.0, "frost 17x13 strength 0.0 (shade only)");
    frost_case(17, 13, 0.02, "frost 17x13 strength 0.02 (sigma<0.6, no blur)");
    frost_case(17, 13, 0.03, "frost 17x13 strength 0.03 (sigma>=0.6, blur)");
    frost_case(17, 13, 0.25, "frost 17x13 strength 0.25");
    frost_case(17, 13, 1.7, "frost 17x13 strength 1.7 (clamped to 1)");
    frost_case(17, 13, -0.5, "frost 17x13 strength -0.5 (clamped to 0)");

    // Box blur radii, including 0 and radius larger than the image.
    blur_case(17, 13, 0, "box_blur 17x13 r=0");
    blur_case(17, 13, 1, "box_blur 17x13 r=1");
    blur_case(3, 5, 5, "box_blur 3x5 r=5 (radius > dims)");
    blur_case(64, 64, 17, "box_blur 64x64 r=17");
    blur_case(1, 1, 3, "box_blur 1x1 r=3");

    // BC7 sizes (odd dims replicate edge pixels, Rust L1138/L1140).
    bc7_case(1, 1, "bc7 1x1");
    bc7_case(3, 5, "bc7 3x5");
    bc7_case(17, 13, "bc7 17x13");
    bc7_case(64, 64, "bc7 64x64");
    bc7_case(7, 5, "bc7 7x5 pattern");

    // Rust test shape (L1315-L1322): solid (120,180,240,255) 7x5 -> 64 bytes,
    // every block's byte0 & 0x7f == 0x40. Serial and threaded.
    var solid: u8[>..] = [];
    var i:     i64     = 0;
    while i < 35 {
        solid.append([120, 180, 240, 255]);
        i += 1;
    }
    let sa = bc7_serial(solid, 7, 5);
    let sb = bc7_threads(solid, 7, 5);
    var mode_ok = sa.len == 64;
    var k: i64 = 0;
    while k + 16 <= sa.len {
        if (sa[k] & 127) != 64 { mode_ok = false; }
        k += 16;
    }
    check(mode_ok, "bc7 Rust solid 7x5: 64 bytes, mode 0x40 per block (serial)");
    check(bytes_eq(sa, sb), "bc7 Rust solid 7x5: threaded == serial");

    // Benchmarks.
    bench_frost(512, 512, 0.7, "strength 0.7");
    bench_bc7(512, 512);
    bench_blur(512, 512, 13);
    bench_frost(1920, 1080, 0.7, "strength 0.7");

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
