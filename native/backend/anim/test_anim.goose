// test_anim.goose -- standalone harness for anim.goose.
// Mirrors all 6 tests from the Rust #[cfg(test)] module in
// crates/v1-app/src/anim.rs (lines 166-270): same sequences, same
// values, same tolerances and exact-equality asserts as the Rust.
// Prints PASS/FAIL per check, exits nonzero if any check fails.
// Run: goose build test_anim.goose && ./test_anim

import anim;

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

// Rust helper `run`: run `frames` frames of `dt` seconds toward
// `target`, returning every value seen.
fn run_spring(a: Anims&, target: f32, stiffness: f32, frames: i64, dt: f32) -> f32[>..] {
    var out: f32[>..] = [];
    var i:   i64      = 0;
    while i < frames {
        anims_begin(a, dt);
        out.push(anims_spring(a, "t", 0, target, stiffness));
        i += 1;
    }
    return out;
}

fn main() {
    // springs_nobody_asks_about_are_forgotten_and_the_ones_in_use_are_kept
    {
        var a = Anims {};
        anims_begin(a, 1.0 / 60.0);
        // A thousand covers drawn once, and one hover drawn every frame.
        var index: u32 = 0;
        while index < 1000 {
            anims_toggle(a, "cover", index, true, RATE_QUICK);
            index += 1;
        }
        var i: i64 = 0;
        while i < (FORGET_AFTER + 2 * FORGET_EVERY) as i64 {
            anims_begin(a, 1.0 / 60.0);
            anims_toggle(a, "hover", 0, true, RATE_SNAP);
            i += 1;
        }
        check(anims_len(a) == 1, "forgotten: only the spring still in use remains (len==1)");
        if anims_len(a) != 1 {
            print("  len = ", anims_len(a));
        }
        // A forgotten spring comes back at its target, as a new one does.
        anims_begin(a, 1.0 / 60.0);
        let back: f32 = anims_toggle(a, "cover", 5, true, RATE_QUICK);
        check(back == 1.0, "forgotten: cover 5 returns at target 1.0");
        if back != 1.0 {
            print("  value = ", back);
        }
    }

    // a_new_spring_starts_at_its_target
    {
        var a = Anims {};
        anims_begin(a, 1.0 / 60.0);
        let v: f32 = anims_spring(a, "t", 0, 1.0, RATE_SMOOTH);
        check(v == 1.0, "new spring starts at its target (== 1.0)");
        check(!anims_moving(a), "new spring is not moving");
    }

    // it_settles_exactly_and_never_overshoots
    {
        var a = Anims {};
        anims_begin(a, 1.0 / 60.0);
        anims_spring(a, "t", 0, 0.0, RATE_SMOOTH);
        let stiffs: f32[3] = [RATE_SNAP, RATE_QUICK, RATE_SMOOTH];
        for stiffness in stiffs {
            let values = run_spring(a, 1.0, stiffness, 240, 1.0 / 60.0);
            var no_over: bool = true;
            var mono:    bool = true;
            var i:       i64  = 0;
            while i < values.len {
                if values[i] > 1.0 {
                    no_over = false;
                }
                if i > 0 && values[i] < values[i - 1] - 0.000001 {
                    mono = false;
                }
                i += 1;
            }
            check(no_over, "settles: never overshoots 1.0");
            if !no_over {
                print("  stiffness = ", stiffness);
            }
            check(mono, "settles: monotonic within 1e-6");
            if !mono {
                print("  stiffness = ", stiffness);
            }
            let last: f32 = values[values.len - 1];
            check(last == 1.0, "settles: last value == 1.0 exactly");
            if last != 1.0 {
                print("  stiffness = ", stiffness, " last = ", last);
            }
            let back = run_spring(a, 0.0, stiffness, 240, 1.0 / 60.0);
            var no_under: bool = true;
            var j:        i64  = 0;
            while j < back.len {
                if back[j] < 0.0 {
                    no_under = false;
                }
                j += 1;
            }
            check(no_under, "settles back: never undershoots 0.0");
            if !no_under {
                print("  stiffness = ", stiffness);
            }
            let blast: f32 = back[back.len - 1];
            check(blast == 0.0, "settles back: last value == 0.0 exactly");
            if blast != 0.0 {
                print("  stiffness = ", stiffness, " last = ", blast);
            }
        }
    }

    // a_pop_overshoots_a_little_then_settles
    {
        var a = Anims {};
        anims_begin(a, 1.0 / 60.0);
        anims_pop(a, "p", 0, false);
        var values: f32[>..] = [];
        var i:      i64      = 0;
        while i < 120 {
            anims_begin(a, 1.0 / 60.0);
            values.push(anims_pop(a, "p", 0, true));
            i += 1;
        }
        var peak: f32 = 0.0;
        var j:    i64 = 0;
        while j < values.len {
            peak = max(peak, values[j]);
            j += 1;
        }
        check(peak > 1.02 && peak < 1.2, "pop: peak in (1.02, 1.2)");
        if !(peak > 1.02 && peak < 1.2) {
            print("  peak = ", peak);
        }
        let last: f32 = values[values.len - 1];
        check(last == 1.0, "pop: last value == 1.0 exactly");
        if last != 1.0 {
            print("  last = ", last);
        }
        // Quick: within 10% of rest inside a fifth of a second.
        let v11: f32 = values[11];
        check(abs(v11 - 1.0) < 0.1, "pop: values[11] within 0.1 of 1.0");
        if !(abs(v11 - 1.0) < 0.1) {
            print("  values[11] = ", v11);
        }
    }

    // a_reversal_turns_around_without_a_jump
    {
        var a = Anims {};
        anims_begin(a, 1.0 / 60.0);
        anims_spring(a, "t", 0, 0.0, RATE_SMOOTH);
        let up = run_spring(a, 1.0, RATE_SMOOTH, 8, 1.0 / 60.0);
        let turn: f32 = run_spring(a, 0.0, RATE_SMOOTH, 1, 1.0 / 60.0)[0];
        // The step across the reversal is as small as a normal frame
        // step: no snap.
        let normal_step: f32 = up[7] - up[6];
        let ok = abs(turn - up[7]) <= abs(normal_step) + 0.0001;
        check(ok, "reversal: step across reversal <= normal step + 1e-4");
        if !ok {
            print("  turn = ", turn, " up[7] = ", up[7], " normal_step = ", normal_step);
        }
    }

    // frame_rate_does_not_change_the_motion
    {
        var a = Anims {};
        var b = Anims {};
        anims_begin(a, 0.016);
        anims_spring(a, "t", 0, 0.0, RATE_SMOOTH);
        anims_begin(b, 0.016);
        anims_spring(b, "t", 0, 0.0, RATE_SMOOTH);
        let at_60:  f32 = run_spring(a, 1.0, RATE_SMOOTH, 12, 1.0 / 60.0)[11];
        let at_120: f32 = run_spring(b, 1.0, RATE_SMOOTH, 24, 1.0 / 120.0)[23];
        let ok = abs(at_60 - at_120) < 0.01;
        check(ok, "frame rate: 60 Hz and 120 Hz agree within 0.01");
        if !ok {
            print("  at_60 = ", at_60, " at_120 = ", at_120);
        }
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
