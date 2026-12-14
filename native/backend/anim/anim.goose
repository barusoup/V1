// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Motion: one primitive, a critically damped spring. Every animated value
// in the UI (hover washes, the sidebar's width, the search field's reveal,
// the play button's glyph) is a spring chasing a target. A spring keeps
// its velocity when the target changes mid-flight, so a hover that is
// cancelled halfway turns around smoothly instead of restarting, and
// there is never a frame where something snaps. Springs are critically
// damped, so nothing overshoots.
//
// Values are keyed by (name, index) and created on first use *at their
// target*, so a fresh widget appears in place instead of animating in
// from zero.
//
// Goose port of crates/v1-app/src/anim.rs. All spring state is f32 and
// the integration step is the same semi-implicit Euler at a fixed
// 1/240 s substep as the Rust code, so trajectories match bit for bit
// on any IEEE-754 f32 implementation.

import std;
import dictionary;
import math;

// Below this distance and speed a spring is considered at rest.
let REST_DIST:  f32 = 0.0008;
let REST_SPEED: f32 = 0.02;
// Fixed integration step; keeps stiff springs stable whatever the frame time.
let STEP: f32 = 1.0 / 240.0;

// A spring nobody has asked about for this many frames is forgotten
// (about ten seconds at 60 Hz). Widgets key their springs by what they
// show (a cover's URL, a row's place), so without this every cover and
// row ever drawn would leave a spring behind for the life of the
// process. Forgetting is invisible: a spring is created at its target,
// which is where a resting one was anyway.
let FORGET_AFTER: u64 = 600;
// How often the forgetting is done.
let FORGET_EVERY: u64 = 256;

// Stiffness presets (Rust `rate` module). Higher is faster; damping is
// derived so every one is critically damped, except RATE_POP.
let RATE_SNAP:        f32 = 900.0;  // Hover washes and press feedback: settles in about 120 ms.
let RATE_QUICKER:     f32 = 2400.0; // Brief hover reveals: settles in about 70 ms.
let RATE_QUICK:       f32 = 420.0;  // Small reveals (icons, labels): about 200 ms.
let RATE_PANEL:       f32 = 420.0;  // Panels and large shapes (the sidebar's width): about 240 ms.
let RATE_SMOOTH:      f32 = 220.0;  // Slower, for anything that should feel weighty.
let RATE_POP:         f32 = 900.0;  // Pops: stiff, paired with a damping ratio below 1.
let RATE_POP_DAMPING: f32 = 0.62;   // Damping ratio for a subtle pop (about 8% overshoot).

struct AnimKey {
    name:  const u8[:],
    index: u32,
}

fn hash(k: AnimKey) -> u64 {
    hash_combine(hash(k.name), hash(k.index))
}

struct AnimSlot {
    x:    f32,
    v:    f32,
    seen: u64, // The frame this spring was last asked about.
}

struct Anims {
    dt:     f32                           = 0.0,
    moving: bool                          = false,
    frame:  u64                           = 0,
    slots:  dictionary<AnimKey, AnimSlot> = dictionary<AnimKey, AnimSlot> {},
}

// Rust Anims::default().
fn anims_new() -> Anims {
    return Anims {};
}

// Start a frame. dt is the frame time in seconds, clamped to [0, 0.05]
// exactly as in Rust.
fn anims_begin(a: Anims&, dt: f32) {
    a.dt = clamp(dt, 0.0, 0.05);
    a.moving = false;
    a.frame += 1;
    if a.frame % FORGET_EVERY == 0 {
        let now = a.frame;
        // Rust: slots.retain(|_, slot| now - slot.seen < FORGET_AFTER).
        // Goose's dictionary cannot be mutated mid-`each`, so the dead
        // keys are collected first and removed afterwards.
        var dead: AnimKey[>..] = [];
        a.slots.each() { k, s => if now - s.seen >= FORGET_AFTER { dead.push(k) } };
        for k in dead {
            a.slots.remove(k);
        }
    }
}

// This frame's time step, in seconds.
fn anims_dt(a: Anims&) -> f32 {
    return a.dt;
}

// Whether any spring moved this frame, so the host keeps presenting.
fn anims_moving(a: Anims&) -> bool {
    return a.moving;
}

// How many springs are being kept (Rust `len`, test-only there).
fn anims_len(a: Anims&) -> i64 {
    return a.slots.count;
}

// A spring with an explicit damping ratio: 1 is critically damped,
// below 1 overshoots. Chase target and return the current value.
fn anims_spring_damped(a: Anims&, name: const u8[:], index: u32, target: f32, stiffness: f32, ratio: f32) -> f32 {
    let key = AnimKey { name: name, index: index };
    // Copy the slot out, integrate locally, and insert it back. (Writes
    // through the reference returned by get/get_or_insert did not
    // persist for a dictionary nested in a struct passed by reference;
    // copy-out/insert-back has identical observable semantics.)
    var x: f32 = target;
    var v: f32 = 0.0;
    let existing = a.slots.get(key);
    if existing != null {
        x = existing.x;
        v = existing.v;
    }
    let damping = 2.0 * ratio * sqrt(stiffness);
    var left: f32 = a.dt;
    while left > 0.000001 {
        let h:     f32 = min(left, STEP);
        let accel: f32 = stiffness * (target - x) - damping * v;
        v += accel * h;
        x += v * h;
        left -= h;
    }
    if abs(target - x) < REST_DIST && abs(v) < REST_SPEED {
        x = target;
        v = 0.0;
    } else {
        a.moving = true;
    }
    a.slots.insert(key, AnimSlot { x: x, v: v, seen: a.frame });
    return x;
}

// Chase target and return the current value (critically damped).
fn anims_spring(a: Anims&, name: const u8[:], index: u32, target: f32, stiffness: f32) -> f32 {
    return anims_spring_damped(a, name, index, target, stiffness, 1.0);
}

// A pop: chase target and overshoot it slightly before settling. 0 and
// 1 are the usual rest values, so the result may briefly leave that
// range; callers clamp what must not.
fn anims_pop(a: Anims&, name: const u8[:], index: u32, on: bool) -> f32 {
    let target: f32 = if on { 1.0 } else { 0.0 };
    return anims_spring_damped(a, name, index, target, RATE_POP, RATE_POP_DAMPING);
}

// A spring toward 1 when on, else 0. The common case: hover, press,
// open/closed.
fn anims_toggle(a: Anims&, name: const u8[:], index: u32, on: bool, stiffness: f32) -> f32 {
    let target: f32 = if on { 1.0 } else { 0.0 };
    return anims_spring(a, name, index, target, stiffness);
}

// Read a spring's last value without advancing it. ok=false is Rust's
// None: no spring under this key yet.
fn anims_value(a: Anims&, name: const u8[:], index: u32) -> f32, bool {
    let slot = a.slots.get(AnimKey { name: name, index: index });
    if slot == null {
        return 0.0, false;
    }
    return slot.x, true;
}

// Set a value outright, with no motion, for a change that must not animate.
fn anims_snap(a: Anims&, name: const u8[:], index: u32, value: f32) {
    a.slots.insert(AnimKey { name: name, index: index }, AnimSlot { x: value, v: 0.0, seen: a.frame });
}

fn main() {}
