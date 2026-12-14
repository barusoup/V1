// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// C exports for anim.goose (docs/reference.md §export fn: top-level,
// non-generic, explicit types, at most one typed result; const u8[:]
// crosses as a {data, len} slice; flat structs return by value).
// Built as a shared library beside v1anim.h:
//
//   goose build --shared --header v1anim.h anim_c.goose -o v1anim.dll
//
// The host (Rust) calls goose_init(argc, argv) once before any export,
// then v1_anims_new() to create an Anims instance and get its handle.
// Every other export takes that handle as its first parameter, so the
// Rust shell and parallel tests can each hold independent instances
// that never cross-contaminate. Call v1_anims_free(h) when done with
// an instance; the slot is then reusable. Exports are not thread-safe:
// call them from the thread that called goose_init.
//
// Handle table: a root struct owner cannot be an array element or be
// created inside a function (docs/reference.md, "Root structs"), so the
// table is a growable array of Anims& references to a fixed pool of
// global Anims owners. Handles are i64 indices into the table plus
// one (handle 0 is invalid), valid while the parallel `alive` array
// marks the slot live. v1_anims_new returns 0 when the pool (16 slots)
// is exhausted. v1_anims_free resets the slot for reuse. Every entry
// point re-checks the handle: an invalid or freed handle changes
// nothing and reports 0 / ok=0 (0.0 for value-returning springs).
//
// Conventions:
//   - `on` parameters are u8 (0 = false, any nonzero = true), not
//     Goose bool: u8 crosses as uint8_t in C and u8 in Rust with no
//     width question. v1_anims_moving likewise returns u8 0/1.
//   - v1_anims_value returns the flat struct V1AnimValue {ok, value}
//     by value: ok is u64 0/1 (1 = a spring exists under the key),
//     value is its last value (0.0 when ok is 0).
//
// CRITICAL lifetime rule: anim.goose keys its dictionary by
// AnimKey {name: const u8[:]}, and the dictionary holds the caller's
// slice (pointer + length), it does not copy the bytes. So every name
// Rust passes must be caller-static (outlive the Anims for as long as
// its spring may be read back): pass bytes of a &'static str (or
// otherwise leaked/static storage), never a temporary String or
// Vec<u8> that can be freed and reused while a spring keyed by it
// still exists. Name slices must be caller-static.

import anim;

// Flat result of v1_anims_value, returned by value across the C ABI.
struct V1AnimValue {
    ok:    u64,
    value: f32,
}

// Pool size: how many Anims can be live at once. The shell keeps one;
// the pool exists so exhaustion is a clean 0, not a crash.
let AN_POOL: i64 = 16;

var an_pool0 = Anims { .. };
var an_pool1 = Anims { .. };
var an_pool2 = Anims { .. };
var an_pool3 = Anims { .. };
var an_pool4 = Anims { .. };
var an_pool5 = Anims { .. };
var an_pool6 = Anims { .. };
var an_pool7 = Anims { .. };
var an_pool8 = Anims { .. };
var an_pool9 = Anims { .. };
var an_pool10 = Anims { .. };
var an_pool11 = Anims { .. };
var an_pool12 = Anims { .. };
var an_pool13 = Anims { .. };
var an_pool14 = Anims { .. };
var an_pool15 = Anims { .. };

var an_table: Anims&[>..] = [];
var an_alive: bool[>..]   = [];

// Build the table on first use, so imports of this module (the test
// harness) work whether or not this module's main ran.
fn an_ensure() {
    if an_table.len != 0 {
        return;
    }
    an_table.push(an_pool0);
    an_table.push(an_pool1);
    an_table.push(an_pool2);
    an_table.push(an_pool3);
    an_table.push(an_pool4);
    an_table.push(an_pool5);
    an_table.push(an_pool6);
    an_table.push(an_pool7);
    an_table.push(an_pool8);
    an_table.push(an_pool9);
    an_table.push(an_pool10);
    an_table.push(an_pool11);
    an_table.push(an_pool12);
    an_table.push(an_pool13);
    an_table.push(an_pool14);
    an_table.push(an_pool15);
    var i = 0;
    while i < AN_POOL {
        an_alive.push(false);
        i++;
    }
}

fn an_reset(a: Anims&) {
    a.dt = 0.0;
    a.moving = false;
    a.frame = 0;
    a.slots.clear();
}

// The Anims behind a live handle. The returned reference is a
// dummy (slot 0) when ok is false; callers must check ok first.
fn an_get(h: i64) -> Anims&, bool {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return an_table[0], false;
    }
    return an_table[h - 1], true;
}

// ---- lifecycle ---------------------------------------------------------

// Create an Anims, forgetting nothing else; returns its handle, or 0
// when the pool is exhausted.
export fn v1_anims_new() -> i64 {
    an_ensure();
    var i = 0;
    while i < an_table.len {
        if !an_alive[i] {
            var a = copy(an_table[i]);
            an_reset(a);
            an_table[i] = copy(a);
            an_alive[i] = true;
            return i + 1;
        }
        i++;
    }
    return 0;
}

// Reset an Anims' slot for reuse. Invalid handles are inert.
export fn v1_anims_free(h: i64) {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    an_reset(a);
    an_table[idx] = copy(a);
    an_alive[idx] = false;
}

// ---- transitions -------------------------------------------------------

// NOTE: every mutator below copies the owner out of an_table, mutates
// the copy, and writes it back. Writes through a reference to a
// table element do not reliably persist for nested resizable or
// dictionary headers, so mutating in place silently loses updates.

// Start a frame; dt is clamped to [0, 0.05] by anims_begin.
export fn v1_anims_begin(h: i64, dt: f32) {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    anims_begin(a, dt);
    an_table[idx] = copy(a);
}

// Chase target with a critically damped spring; returns the value.
export fn v1_anims_spring(h: i64, name: const u8[:], index: u32, target: f32, stiffness: f32) -> f32 {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return 0.0;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    let r = anims_spring(a, name, index, target, stiffness);
    an_table[idx] = copy(a);
    return r;
}

// Chase target with an explicit damping ratio (1 = critically damped).
export fn v1_anims_spring_damped(h: i64, name: const u8[:], index: u32, target: f32, stiffness: f32, ratio: f32) -> f32 {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return 0.0;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    let r = anims_spring_damped(a, name, index, target, stiffness, ratio);
    an_table[idx] = copy(a);
    return r;
}

// Chase 1 when on (nonzero) else 0, critically damped.
export fn v1_anims_toggle(h: i64, name: const u8[:], index: u32, on: u8, stiffness: f32) -> f32 {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return 0.0;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    let r = anims_toggle(a, name, index, on != 0, stiffness);
    an_table[idx] = copy(a);
    return r;
}

// Chase 1 when on (nonzero) else 0 with the pop overshoot.
export fn v1_anims_pop(h: i64, name: const u8[:], index: u32, on: u8) -> f32 {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return 0.0;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    let r = anims_pop(a, name, index, on != 0);
    an_table[idx] = copy(a);
    return r;
}

// Set a spring's value outright, with no motion.
export fn v1_anims_snap(h: i64, name: const u8[:], index: u32, value: f32) {
    an_ensure();
    if h < 1 || h > an_table.len || !an_alive[h - 1] {
        return;
    }
    var idx = h - 1;
    var a = copy(an_table[idx]);
    anims_snap(a, name, index, value);
    an_table[idx] = copy(a);
}

// ---- queries -----------------------------------------------------------

// Last value of a spring without advancing it. ok=0 (value 0.0) means
// no spring exists under (name, index) yet.
export fn v1_anims_value(h: i64, name: const u8[:], index: u32) -> V1AnimValue {
    let a, ok = an_get(h);
    if !ok {
        return V1AnimValue { ok: 0, value: 0.0 };
    }
    let v, good = anims_value(a, name, index);
    if good {
        return V1AnimValue { ok: 1, value: v };
    }
    return V1AnimValue { ok: 0, value: v };
}

// 1 if any spring moved this frame, else 0.
export fn v1_anims_moving(h: i64) -> u8 {
    let a, ok = an_get(h);
    if !ok {
        return 0;
    }
    if anims_moving(a) {
        return 1;
    }
    return 0;
}

// This frame's (clamped) time step, in seconds.
export fn v1_anims_dt(h: i64) -> f32 {
    let a, ok = an_get(h);
    if !ok {
        return 0.0;
    }
    return anims_dt(a);
}

fn main() {}
