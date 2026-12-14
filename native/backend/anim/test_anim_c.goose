// test_anim_c.goose -- standalone harness for the C exports in
// anim_c.goose. Drives the EXPORT functions (v1_anims_*) with handles,
// not the internal anims_* API, through the same Goose process a C
// host's goose_init would start. Prints PASS/FAIL per check, exits
// nonzero if any check fails.
// Run: goose build test_anim_c.goose && ./test_anim_c

import anim_c;

var failures: i64 = 0;
var checks:   i64 = 0;

fn absf(x: f32) -> f32 {
    if x < 0.0 {
        return -x;
    }
    return x;
}

fn check(ok: bool, name: const u8[:]) {
    checks += 1;
    if ok {
        print("PASS ", name);
    } else {
        failures += 1;
        print("FAIL ", name);
    }
}

fn main() {
    // Spring through the exports settles to exactly 1.0, and back.
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_spring(h, "t", 0, 0.0, 220.0);
        check(v1_anims_dt(h) == 1.0 / 60.0, "exports: dt after begin");
        var last: f32  = 0.0;
        var over: bool = false;
        var i:    i64  = 0;
        while i < 240 {
            v1_anims_begin(h, 1.0 / 60.0);
            last = v1_anims_spring(h, "t", 0, 1.0, 220.0);
            if last > 1.0 {
                over = true;
            }
            i += 1;
        }
        check(last == 1.0, "exports: spring settles to exactly 1.0");
        if last != 1.0 {
            print("  last = ", last);
        }
        check(!over, "exports: spring never overshoots 1.0");
        check(v1_anims_moving(h) == 0, "exports: not moving once settled");
        var back: f32 = 0.0;
        var j:    i64 = 0;
        while j < 240 {
            v1_anims_begin(h, 1.0 / 60.0);
            back = v1_anims_spring(h, "t", 0, 0.0, 220.0);
            j += 1;
        }
        check(back == 0.0, "exports: spring settles back to exactly 0.0");
        if back != 0.0 {
            print("  back = ", back);
        }
        v1_anims_free(h);
    }

    // Damped export settles too (ratio 1 == critically damped).
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_spring_damped(h, "d", 0, 0.0, 420.0, 1.0);
        var last: f32 = 0.0;
        var i:    i64 = 0;
        while i < 240 {
            v1_anims_begin(h, 1.0 / 60.0);
            last = v1_anims_spring_damped(h, "d", 0, 1.0, 420.0, 1.0);
            i += 1;
        }
        check(last == 1.0, "exports: spring_damped settles to exactly 1.0");
        if last != 1.0 {
            print("  last = ", last);
        }
        v1_anims_free(h);
    }

    // Toggle and pop smoke through the exports.
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_toggle(h, "h", 0, 0, 900.0);
        var last: f32 = 0.0;
        var i:    i64 = 0;
        while i < 240 {
            v1_anims_begin(h, 1.0 / 60.0);
            last = v1_anims_toggle(h, "h", 0, 1, 900.0);
            i += 1;
        }
        check(last == 1.0, "exports: toggle on settles to exactly 1.0");
        if last != 1.0 {
            print("  last = ", last);
        }
        check(v1_anims_toggle(h, "h", 0, 0, 900.0) < 1.0, "exports: toggle off starts back down");
        v1_anims_free(h);
    }
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_pop(h, "p", 0, 0);
        var peak: f32 = 0.0;
        var last: f32 = 0.0;
        var i:    i64 = 0;
        while i < 120 {
            v1_anims_begin(h, 1.0 / 60.0);
            last = v1_anims_pop(h, "p", 0, 1);
            if last > peak {
                peak = last;
            }
            i += 1;
        }
        check(peak > 1.02 && peak < 1.2, "exports: pop overshoots a little (peak in 1.02..1.2)");
        if !(peak > 1.02 && peak < 1.2) {
            print("  peak = ", peak);
        }
        check(last == 1.0, "exports: pop settles to exactly 1.0");
        if last != 1.0 {
            print("  last = ", last);
        }
        v1_anims_free(h);
    }

    // Value: not-ok for an unseen key, ok after snap/spring.
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        let miss = v1_anims_value(h, "nope", 7);
        check(miss.ok == 0, "exports: value of unseen key is not ok");
        check(miss.value == 0.0, "exports: value of unseen key is 0.0");
        v1_anims_snap(h, "s", 3, 0.25);
        let hit = v1_anims_value(h, "s", 3);
        check(hit.ok == 1, "exports: value after snap is ok");
        check(hit.value == 0.25, "exports: value after snap is the snapped value");
        if hit.value != 0.25 {
            print("  value = ", hit.value);
        }
        v1_anims_spring(h, "s2", 0, 2.5, 420.0);
        let sprung = v1_anims_value(h, "s2", 0);
        check(sprung.ok == 1 && sprung.value == 2.5, "exports: new spring reads back at its target");
        v1_anims_free(h);
    }

    // Moving flag follows an in-flight spring.
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_spring(h, "m", 0, 0.0, 220.0);
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_spring(h, "m", 0, 1.0, 220.0);
        check(v1_anims_moving(h) == 1, "exports: moving while a spring is in flight");
        v1_anims_free(h);
    }

    // Freeing and recreating forgets: a settled key is unseen again.
    {
        let h = v1_anims_new();
        v1_anims_snap(h, "s", 3, 0.25);
        v1_anims_free(h);
        let h2 = v1_anims_new();
        let gone = v1_anims_value(h2, "s", 3);
        check(gone.ok == 0, "exports: v1_anims_new forgets previous springs");
        v1_anims_free(h2);
    }

    // Multiple instances coexist: same (name, index), different
    // targets and stiffness evolve independently; freeing one does
    // not affect the other; handle 0 (and freed handles) are inert.
    {
        let h1 = v1_anims_new();
        let h2 = v1_anims_new();
        check(h1 != 0 && h2 != 0 && h1 != h2, "multi: two handles are distinct and nonzero");
        v1_anims_begin(h1, 1.0 / 60.0);
        v1_anims_spring(h1, "t", 0, 0.0, 220.0);
        v1_anims_begin(h2, 1.0 / 60.0);
        v1_anims_spring(h2, "t", 0, 0.0, 900.0);
        var i: i64 = 0;
        while i < 10 {
            v1_anims_begin(h1, 1.0 / 60.0);
            v1_anims_spring(h1, "t", 0, 1.0, 220.0);
            v1_anims_begin(h2, 1.0 / 60.0);
            v1_anims_spring(h2, "t", 0, 5.0, 900.0);
            i += 1;
        }
        let mid1 = v1_anims_value(h1, "t", 0);
        let mid2 = v1_anims_value(h2, "t", 0);
        check(mid1.ok == 1 && mid2.ok == 1 && mid1.value != mid2.value, "multi: same key evolves independently mid-flight");
        if mid1.value == mid2.value {
            print("  h1 = ", mid1.value, " h2 = ", mid2.value);
        }
        var j: i64 = 0;
        while j < 240 {
            v1_anims_begin(h1, 1.0 / 60.0);
            v1_anims_spring(h1, "t", 0, 1.0, 220.0);
            v1_anims_begin(h2, 1.0 / 60.0);
            v1_anims_spring(h2, "t", 0, 5.0, 900.0);
            j += 1;
        }
        let end1 = v1_anims_value(h1, "t", 0);
        let end2 = v1_anims_value(h2, "t", 0);
        check(end1.ok == 1 && end1.value == 1.0, "multi: first instance settles at its own target 1.0");
        check(end2.ok == 1 && end2.value == 5.0, "multi: second instance settles at its own target 5.0");
        v1_anims_free(h1);
        let after_free = v1_anims_value(h2, "t", 0);
        check(after_free.ok == 1 && after_free.value == 5.0, "multi: freeing one instance does not affect the other");
        let freed = v1_anims_value(h1, "t", 0);
        check(freed.ok == 0 && v1_anims_spring(h1, "t", 0, 9.0, 220.0) == 0.0, "multi: freed handle is inert");
        // Handle 0 calls are inert for every export shape.
        let zero = v1_anims_value(0, "t", 0);
        v1_anims_begin(0, 1.0 / 60.0);
        v1_anims_snap(0, "t", 0, 9.0);
        check(zero.ok == 0 && zero.value == 0.0, "multi: handle 0 value is not ok");
        check(v1_anims_spring(0, "t", 0, 9.0, 220.0) == 0.0 && v1_anims_moving(0) == 0 && v1_anims_dt(0) == 0.0, "multi: handle 0 spring/moving/dt are inert");
        let still = v1_anims_value(h2, "t", 0);
        check(still.ok == 1 && still.value == 5.0, "multi: handle 0 calls do not affect a live instance");
        v1_anims_free(h2);
        v1_anims_free(0);
    }

    // Rust-exact: a_pop_overshoots_a_little_then_settles (anim.rs).
    // 120 pop frames at dt=1/60; peak in (1.02, 1.2), values[11]
    // within 0.1 of 1.0, last exactly 1.0.
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_pop(h, "p", 0, 0);
        var peak: f32 = 0.0;
        var at11: f32 = 0.0;
        var last: f32 = 0.0;
        var i:    i64 = 0;
        while i < 120 {
            v1_anims_begin(h, 1.0 / 60.0);
            last = v1_anims_pop(h, "p", 0, 1);
            if i == 11 {
                at11 = last;
            }
            if last > peak {
                peak = last;
            }
            i += 1;
        }
        check(peak > 1.02 && peak < 1.2, "rust/pop: peak in (1.02, 1.2)");
        if !(peak > 1.02 && peak < 1.2) {
            print("  peak = ", peak);
        }
        check(absf(at11 - 1.0) < 0.1, "rust/pop: values[11] within 0.1 of 1.0");
        if !(absf(at11 - 1.0) < 0.1) {
            print("  values[11] = ", at11);
        }
        check(last == 1.0, "rust/pop: settles to exactly 1.0");
        v1_anims_free(h);
    }

    // Rust-exact: a_reversal_turns_around_without_a_jump (anim.rs).
    // RATE_SMOOTH is 220.0 in both anim.goose and Rust rate::SMOOTH:
    // 8 frames springing to 1.0, then 1 frame to 0.0; the step across
    // the reversal is no larger than the last normal step (+ 1e-4).
    {
        let h = v1_anims_new();
        v1_anims_begin(h, 1.0 / 60.0);
        v1_anims_spring(h, "t", 0, 0.0, 220.0);
        var up6:  f32 = 0.0;
        var up7:  f32 = 0.0;
        var turn: f32 = 0.0;
        var i:    i64 = 0;
        while i < 8 {
            v1_anims_begin(h, 1.0 / 60.0);
            let v = v1_anims_spring(h, "t", 0, 1.0, 220.0);
            if i == 6 {
                up6 = v;
            }
            if i == 7 {
                up7 = v;
            }
            i += 1;
        }
        v1_anims_begin(h, 1.0 / 60.0);
        turn = v1_anims_spring(h, "t", 0, 0.0, 220.0);
        check(absf(turn - up7) <= absf(up7 - up6) + 0.0001, "rust/reversal: step across reversal <= |up[7]-up[6]| + 1e-4");
        if !(absf(turn - up7) <= absf(up7 - up6) + 0.0001) {
            print("  up[6] = ", up6, " up[7] = ", up7, " turn = ", turn);
        }
        v1_anims_free(h);
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
