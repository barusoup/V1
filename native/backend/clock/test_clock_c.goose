// test_clock_c.goose -- standalone harness for the C exports in
// clock_c.goose. Drives the EXPORT functions (v1_frame_clock_*), not
// the internal frame_clock_* API. Prints PASS/FAIL per check, exits
// nonzero if any check fails.
// Run: goose build test_clock_c.goose && ./test_clock_c

import clock_c;
import clock;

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

let MS:    i64 = 1000000;
let START: i64 = 1000000000;

fn main() {
    // Steady 60 Hz frames settle to 0.017 through the exports.
    {
        v1_frame_clock_new(START);
        var now:  i64 = START;
        var last: f32 = 0.0;
        var i:    i64 = 0;
        while i < 60 {
            now += 17 * MS;
            last = v1_frame_clock_tick(now);
            i += 1;
        }
        let ok = abs(last - 0.017) < 0.001;
        check(ok, "exports: steady 60 Hz frames settle to 0.017 within 0.001");
        if !ok {
            print("  last = ", last);
        }
    }

    // A wake frame takes exactly NOMINAL_DT through the exports.
    {
        v1_frame_clock_new(START);
        var now: i64 = START;
        var i:   i64 = 0;
        while i < 60 {
            now += 17 * MS;
            v1_frame_clock_tick(now);
            i += 1;
        }
        now += 3000000000;
        let step: f32 = v1_frame_clock_tick(now);
        let ok = step == NOMINAL_DT;
        check(ok, "exports: wake frame takes exactly NOMINAL_DT");
        if !ok {
            print("  step = ", step, " nominal = ", NOMINAL_DT);
        }
    }

    // Post-wake steps are at 0.017 at once, through the exports.
    {
        v1_frame_clock_new(START);
        v1_frame_clock_tick(START + 5000000000);
        var now:    i64  = START + 5000000000;
        var all_ok: bool = true;
        var worst:  f32  = 0.0;
        var i:      i64  = 0;
        while i < 12 {
            now += 17 * MS;
            let step: f32 = v1_frame_clock_tick(now);
            if !(abs(step - 0.017) < 0.0015) {
                all_ok = false;
                worst = step;
            }
            i += 1;
        }
        check(all_ok, "exports: post-wake steps at 0.017 within 0.0015 at once");
        if !all_ok {
            print("  worst step = ", worst);
        }
    }

    // The step is never zero through the exports.
    {
        v1_frame_clock_new(START);
        var all_ok: bool = true;
        var i:      i64  = 0;
        while i < 200 {
            if !(v1_frame_clock_tick(START) > 0.0) {
                all_ok = false;
            }
            i += 1;
        }
        check(all_ok, "exports: step never zero over 200 same-instant ticks");
    }

    // tick_now / now_ns exports: real monotonic clock, positive steps.
    {
        let t0: i64 = v1_frame_clock_now_ns();
        check(t0 > 0, "exports: now_ns is positive");
        v1_frame_clock_new(t0);
        var all_ok: bool = true;
        var i:      i64  = 0;
        while i < 10 {
            if !(v1_frame_clock_tick_now() > 0.0) {
                all_ok = false;
            }
            i += 1;
        }
        check(all_ok, "exports: tick_now steps are positive");
        check(v1_frame_clock_now_ns() >= t0, "exports: now_ns does not go backwards");
    }

    // Stateless step export: same sequences as the Rust tests, pure.
    {
        var last:     i64 = 0;
        var smoothed: f32 = 1.0 / 60.0;
        var i:        i64 = 0;
        while i < 60 {
            smoothed = frame_clock_step(last, last + 17000000, smoothed);
            last += 17000000;
            i += 1;
        }
        let diff: f32 = smoothed - 0.017;
        check(
            (if diff < 0.0 { -diff } else { diff }) < 0.001,
            "exports: stateless step settles to 0.017",
        );
        let woken: f32 = frame_clock_step(last, last + 3000000000, smoothed);
        check(woken == 1.0 / 60.0, "exports: stateless step wake is nominal");
        // A second interleaved sequence is unaffected (stateless).
        let other: f32 = frame_clock_step(0, 17000000, 1.0 / 60.0);
        check(other > 0.0 && other < 0.02, "exports: stateless step interleaves");
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
