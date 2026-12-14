// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! Frame timing for the UI's clocks.
//!
//! Every spring, tween and scroll glide advances by the frame's `dt`. The clock turns the wall-clock
//! gap between frames into that `dt`, smoothed so one slow frame does not make motion stutter.
//!
//! The clock has to tell a steady frame from a wake. While anything is moving the host polls, so
//! frames follow one another within a few tens of milliseconds. A longer gap means the app was
//! parked with nothing in flight, and the frame that ends the pause is not a frame time. Blending
//! that gap into the smoothed value would hand the first frames back a step near twice the nominal
//! one, decaying over the next ten or so frames: the stutter after a pause.

use std::time::Instant;

/// The step a frame takes when there is no history to measure. A wake frame uses it too.
pub const NOMINAL_DT: f32 = 1.0 / 60.0;
/// A gap longer than this is a wake, not a frame.
const WAKE_GAP: f32 = 0.1;
/// Steady gaps are clamped to this before smoothing, so a long stall is never a large step.
const MAX_STEP: f32 = 0.1;
/// Weight of the newest frame in the smoothed step.
const WEIGHT: f32 = 0.2;

/// Goose-backed step (feature `goose-clock`).
///
/// The Goose export used here is the STATELESS `v1_frame_clock_step`:
/// it computes one tick from `(last_ns, now_ns, smoothed)` and returns
/// the new stored smoothed value, so per-instance Rust state stays
/// authoritative and any number of clocks (including parallel tests)
/// can interleave freely. Calls are funnelled through one dedicated
/// thread that owns `goose_init`; on transport failure the pure-Rust
/// step below runs instead.
#[cfg(feature = "goose-clock")]
mod goose_ffi {
    use std::ffi::{c_char, c_int, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    // Dynamic loading, not import-lib linking: every Goose DLL exports
    // `goose_init`, and MSVC binds all modules' goose_init references
    // to the first DLL defining it, leaving other runtimes
    // uninitialized when several Goose DLLs share one binary.
    type FnInit = unsafe extern "C" fn(c_int, *mut *mut c_char);

    #[derive(Clone, Copy)]
    struct Native {
        init: FnInit,
        v1_frame_clock_step: unsafe extern "C" fn(i64, i64, f32) -> f32,
    }

    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
        fn GetProcAddress(
            module: *mut std::ffi::c_void,
            name: *const c_char,
        ) -> *mut std::ffi::c_void;
    }

    static NATIVE: OnceLock<Native> = OnceLock::new();

    fn load() -> Option<Native> {
        unsafe {
            let name: Vec<u16> = "v1clock.dll"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let h = LoadLibraryW(name.as_ptr());
            if h.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal, $t:ty) => {{
                    let p = GetProcAddress(h, concat!($name, "\0").as_ptr() as *const c_char);
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut std::ffi::c_void, $t>(p)
                }};
            }
            Some(Native {
                init: sym!("goose_init", FnInit),
                v1_frame_clock_step: sym!(
                    "v1_frame_clock_step",
                    unsafe extern "C" fn(i64, i64, f32) -> f32
                ),
            })
        }
    }

    fn native() -> Native {
        *NATIVE.get().expect("goose thread sets Native before serving jobs")
    }

    type Job = Box<dyn FnOnce() + Send>;
    static TX: OnceLock<Sender<Job>> = OnceLock::new();

    fn tx() -> Sender<Job> {
        TX.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            thread::spawn(move || {
                let Some(native) = load() else {
                    return;
                };
                let _ = NATIVE.set(native);
                let args: Vec<CString> = std::env::args()
                    .map(|a| CString::new(a).unwrap_or_default())
                    .collect();
                let mut ptrs: Vec<*mut c_char> =
                    args.iter().map(|a| a.as_ptr() as *mut c_char).collect();
                // Safety: args/ptrs outlive the call; Goose copies what
                // it keeps. This thread is the only goose_init caller.
                unsafe { (native.init)(ptrs.len() as c_int, ptrs.as_mut_ptr()) };
                while let Ok(job) = rx.recv() {
                    job();
                }
            });
            tx
        })
        .clone()
    }

    pub fn step(last_ns: i64, now_ns: i64, smoothed: f32) -> Option<f32> {
        let (reply_tx, reply_rx) = channel();
        tx().send(Box::new(move || {
            // Safety: plain scalars, no pointers.
            let _ = reply_tx.send(unsafe { (native().v1_frame_clock_step)(last_ns, now_ns, smoothed) });
        }))
        .ok()?;
        reply_rx.recv().ok()
    }
}

/// The UI's frame clock. Owned by the host; one [`FrameClock::tick`] per frame.
pub struct FrameClock {
    last: Instant,
    smoothed: f32,
    /// Anchor for the nanosecond timestamps fed to the Goose step.
    #[cfg(feature = "goose-clock")]
    epoch: Instant,
}

impl FrameClock {
    pub fn new(now: Instant) -> FrameClock {
        FrameClock {
            last: now,
            smoothed: NOMINAL_DT,
            #[cfg(feature = "goose-clock")]
            epoch: now,
        }
    }

    /// Advance to `now` and return this frame's step in seconds. Always positive.
    #[cfg(feature = "goose-clock")]
    pub fn tick(&mut self, now: Instant) -> f32 {
        let last_ns = self.last.saturating_duration_since(self.epoch).as_nanos() as i64;
        let now_ns = now.saturating_duration_since(self.epoch).as_nanos() as i64;
        match goose_ffi::step(last_ns, now_ns, self.smoothed) {
            Some(smoothed) => {
                self.last = now;
                self.smoothed = smoothed;
                self.smoothed.max(0.001)
            }
            None => self.tick_rust(now),
        }
    }

    #[cfg(not(feature = "goose-clock"))]
    pub fn tick(&mut self, now: Instant) -> f32 {
        self.tick_rust(now)
    }

    fn tick_rust(&mut self, now: Instant) -> f32 {
        let gap = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        self.smoothed = if gap > WAKE_GAP {
            NOMINAL_DT
        } else {
            self.smoothed + (gap.min(MAX_STEP) - self.smoothed) * WEIGHT
        };
        self.smoothed.max(0.001)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// Steady 60 Hz frames settle to the nominal step.
    #[test]
    fn steady_frames_measure_their_own_gap() {
        let start = Instant::now();
        let mut clock = FrameClock::new(start);
        let mut now = start;
        let mut last = 0.0;
        for _ in 0..60 {
            now += ms(17);
            last = clock.tick(now);
        }
        assert!((last - 0.017).abs() < 0.001, "steady step {last}");
    }

    /// The frame that ends a long pause takes the nominal step, not the pause and not a blend of it.
    #[test]
    fn a_wake_takes_the_nominal_step() {
        let start = Instant::now();
        let mut clock = FrameClock::new(start);
        let mut now = start;
        for _ in 0..60 {
            now += ms(17);
            clock.tick(now);
        }
        now += Duration::from_secs(3);
        assert_eq!(clock.tick(now), NOMINAL_DT);
    }

    /// After a wake the next frames run at the normal rate at once. Nothing decays from a spike.
    #[test]
    fn nothing_decays_after_a_wake() {
        let start = Instant::now();
        let mut clock = FrameClock::new(start);
        let mut now = start + Duration::from_secs(5);
        clock.tick(now);
        for _ in 0..12 {
            now += ms(17);
            let step = clock.tick(now);
            assert!((step - 0.017).abs() < 0.0015, "post-wake step {step}");
        }
    }

    /// A slow frame during motion (shorter than a wake) is still smoothed, not reset to nominal.
    #[test]
    fn a_slow_frame_is_blended_not_reset() {
        let start = Instant::now();
        let mut clock = FrameClock::new(start);
        let mut now = start;
        for _ in 0..60 {
            now += ms(17);
            clock.tick(now);
        }
        now += ms(50);
        let step = clock.tick(now);
        let expected = NOMINAL_DT + (0.05 - NOMINAL_DT) * WEIGHT;
        assert!((step - expected).abs() < 0.001, "blended step {step}");
    }

    /// Two ticks at the same instant must not produce a zero or negative step.
    #[test]
    fn the_step_is_never_zero() {
        let start = Instant::now();
        let mut clock = FrameClock::new(start);
        for _ in 0..200 {
            assert!(clock.tick(start) > 0.0);
        }
    }
}
