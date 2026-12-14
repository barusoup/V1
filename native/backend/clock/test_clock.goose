// test_clock.goose -- standalone harness for clock.goose.
// Mirrors all 5 tests from the Rust #[cfg(test)] module in
// crates/v1-app/src/clock.rs (lines 53-129): same sequences, same
// tolerances and exact-equality asserts as the Rust. Rust adds
// Durations to a synthetic Instant; here the same offsets are added
// to a synthetic monotonic nanosecond timestamp.
// Prints PASS/FAIL per check, exits nonzero if any check fails.
// Run: goose build test_clock.goose && ./test_clock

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
    // steady_frames_measure_their_own_gap
    {
        var clock = frame_clock_new(START);
        var now:  i64 = START;
        var last: f32 = 0.0;
        var i:    i64 = 0;
        while i < 60 {
            now += 17 * MS;
            last = frame_clock_tick(clock, now);
            i += 1;
        }
        let ok = abs(last - 0.017) < 0.001;
        check(ok, "steady 60 Hz frames settle to 0.017 within 0.001");
        if !ok {
            print("  last = ", last);
        }
    }

    // a_wake_takes_the_nominal_step
    {
        var clock = frame_clock_new(START);
        var now: i64 = START;
        var i:   i64 = 0;
        while i < 60 {
            now += 17 * MS;
            frame_clock_tick(clock, now);
            i += 1;
        }
        now += 3000000000;
        let step: f32 = frame_clock_tick(clock, now);
        let ok = step == NOMINAL_DT;
        check(ok, "wake frame takes exactly NOMINAL_DT");
        if !ok {
            print("  step = ", step, " nominal = ", NOMINAL_DT);
        }
    }

    // nothing_decays_after_a_wake
    {
        var clock = frame_clock_new(START);
        var now: i64 = START + 5000000000;
        frame_clock_tick(clock, now);
        var all_ok: bool = true;
        var worst:  f32  = 0.0;
        var i:      i64  = 0;
        while i < 12 {
            now += 17 * MS;
            let step: f32 = frame_clock_tick(clock, now);
            if !(abs(step - 0.017) < 0.0015) {
                all_ok = false;
                worst = step;
            }
            i += 1;
        }
        check(all_ok, "post-wake steps at 0.017 within 0.0015 at once");
        if !all_ok {
            print("  worst step = ", worst);
        }
    }

    // a_slow_frame_is_blended_not_reset
    {
        var clock = frame_clock_new(START);
        var now: i64 = START;
        var i:   i64 = 0;
        while i < 60 {
            now += 17 * MS;
            frame_clock_tick(clock, now);
            i += 1;
        }
        now += 50 * MS;
        let step:     f32 = frame_clock_tick(clock, now);
        let expected: f32 = NOMINAL_DT + (0.05 - NOMINAL_DT) * WEIGHT;
        let ok = abs(step - expected) < 0.001;
        check(ok, "slow frame blended, not reset (within 0.001)");
        if !ok {
            print("  step = ", step, " expected = ", expected);
        }
    }

    // the_step_is_never_zero
    {
        var clock = frame_clock_new(START);
        var all_ok: bool = true;
        var i:      i64  = 0;
        while i < 200 {
            if !(frame_clock_tick(clock, START) > 0.0) {
                all_ok = false;
            }
            i += 1;
        }
        check(all_ok, "step never zero over 200 same-instant ticks");
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
