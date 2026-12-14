// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Frame timing for the UI's clocks.
//
// Every spring, tween and scroll glide advances by the frame's `dt`.
// The clock turns the wall-clock gap between frames into that `dt`,
// smoothed so one slow frame does not make motion stutter.
//
// The clock has to tell a steady frame from a wake. While anything is
// moving the host polls, so frames follow one another within a few
// tens of milliseconds. A longer gap means the app was parked with
// nothing in flight, and the frame that ends the pause is not a frame
// time. Blending that gap into the smoothed value would hand the
// first frames back a step near twice the nominal one, decaying over
// the next ten or so frames: the stutter after a pause.
//
// Goose port of crates/v1-app/src/clock.rs. Rust uses std::time::Instant;
// Goose's stdlib `os` has a monotonic high-resolution clock
// (`os.clock_ns`, nanoseconds), so this port keeps the same shape: the
// caller passes a timestamp in nanoseconds on every tick. `tick_now`
// reads the Goose clock directly for callers that do not carry their
// own timestamp. Passing the timestamp explicitly (as Rust tests do
// with synthetic Instants) keeps the harness deterministic.

import std;
import os;

// The step a frame takes when there is no history to measure. A wake
// frame uses it too.
let NOMINAL_DT: f32 = 1.0 / 60.0;
// A gap longer than this is a wake, not a frame.
let WAKE_GAP: f32 = 0.1;
// Steady gaps are clamped to this before smoothing, so a long stall
// is never a large step.
let MAX_STEP: f32 = 0.1;
// Weight of the newest frame in the smoothed step.
let WEIGHT: f32 = 0.2;

// The UI's frame clock. Owned by the host; one tick per frame.
// `last_ns` is a monotonic nanosecond timestamp (Goose os.clock_ns,
// or any monotonic source the host chooses, e.g. Rust's Instant
// elapsed nanoseconds fed across the FFI boundary).
struct FrameClock {
    last_ns:  i64,
    smoothed: f32,
}

fn frame_clock_new(now_ns: i64) -> FrameClock {
    return FrameClock { last_ns: now_ns, smoothed: NOMINAL_DT };
}

// Goose's monotonic clock, in nanoseconds.
fn frame_clock_now_ns() -> i64 {
    return clock_ns();
}

// A clock seeded from Goose's monotonic clock right now.
fn frame_clock_new_now() -> FrameClock {
    return frame_clock_new(frame_clock_now_ns());
}

// Advance to `now_ns` and return this frame's step in seconds.
// Always positive. A timestamp at or before the previous one is a
// zero gap (Rust saturating_duration_since), never negative.
fn frame_clock_tick(c: FrameClock&, now_ns: i64) -> f32 {
    var gap_ns: i64 = 0;
    if now_ns > c.last_ns {
        gap_ns = now_ns - c.last_ns;
    }
    // Rust Duration::as_secs_f32, computed via f64 so long gaps do
    // not lose the seconds to f32 rounding before the wake test.
    let gap: f32 = (gap_ns / 1000000000.0) as f32;
    c.last_ns = now_ns;
    if gap > WAKE_GAP {
        c.smoothed = NOMINAL_DT;
    } else {
        let clamped: f32 = min(gap, MAX_STEP);
        c.smoothed = c.smoothed + (clamped - c.smoothed) * WEIGHT;
    }
    return max(c.smoothed, 0.001);
}

// Advance using Goose's monotonic clock right now.
fn frame_clock_tick_now(c: FrameClock&) -> f32 {
    return frame_clock_tick(c, frame_clock_now_ns());
}

fn main() {}
