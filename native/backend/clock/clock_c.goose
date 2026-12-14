// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// C exports for clock.goose (docs/reference.md §export fn: top-level,
// non-generic, explicit types, at most one typed result).
// Built as a shared library beside v1clock.h:
//
//   goose build --shared --header v1clock.h clock_c.goose -o v1clock.dll
//
// The host (Rust) calls goose_init(argc, argv) once before any export,
// then v1_frame_clock_new(now_ns) to (re)create the Goose-owned global
// FrameClock seeded at now_ns. Every other export lazily creates it
// seeded from the Goose monotonic clock, so calling
// v1_frame_clock_new first is optional after goose_init. Exports are
// not thread-safe: call them from the thread that called goose_init.
//
// Timestamps are monotonic nanoseconds on whatever clock the host
// chooses (e.g. Rust Instant elapsed nanoseconds), and every tick must
// use the same clock. v1_frame_clock_tick_now and
// v1_frame_clock_now_ns use Goose's os.clock_ns instead.

import clock;

var g_clock: FrameClock;
var g_ready: bool = false;

fn ensure_clock() {
    if !g_ready {
        g_clock = frame_clock_new(frame_clock_now_ns());
        g_ready = true;
    }
}

// (Re)create the global FrameClock seeded at now_ns.
export fn v1_frame_clock_new(now_ns: i64) {
    g_clock = frame_clock_new(now_ns);
    g_ready = true;
}

// Advance to now_ns; returns this frame's step in seconds.
export fn v1_frame_clock_tick(now_ns: i64) -> f32 {
    ensure_clock();
    return frame_clock_tick(g_clock, now_ns);
}

// Advance using Goose's monotonic clock (os.clock_ns) right now.
export fn v1_frame_clock_tick_now() -> f32 {
    ensure_clock();
    return frame_clock_tick_now(g_clock);
}

// Goose's monotonic clock, in nanoseconds (os.clock_ns).
export fn v1_frame_clock_now_ns() -> i64 {
    return frame_clock_now_ns();
}

// Stateless single-step for hosts that keep per-instance clock state
// (the Rust FrameClock): computes the new stored smoothed value for
// one tick from (last_ns, now_ns, smoothed) without touching the
// global clock, so any number of instances and callers can interleave
// freely. The returned value is the STORED smoothed step (before the
// 0.001 floor frame_clock_tick applies to its own return); the host
// applies its own floor when returning the frame step.
export "v1_frame_clock_step" fn frame_clock_step(
    last_ns:  i64,
    now_ns:   i64,
    smoothed: f32,
) -> f32 {
    var c: FrameClock = FrameClock { last_ns: last_ns, smoothed: smoothed };
    frame_clock_tick(c, now_ns);
    return c.smoothed;
}
