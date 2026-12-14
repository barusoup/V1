// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! Motion: one primitive, a critically damped spring.
//!
//! Every animated value in the UI (hover washes, the sidebar's width, the search field's reveal,
//! the play button's glyph) is a spring chasing a target. A spring keeps its velocity when the
//! target changes mid-flight, so a hover that is cancelled halfway turns around smoothly instead of
//! restarting, and there is never a frame where something snaps. Springs are critically damped, so
//! nothing overshoots.
//!
//! Values are keyed by `(name, index)` and created on first use *at their target*, so a fresh
//! widget appears in place instead of animating in from zero.

use std::collections::HashMap;

/// Below this distance and speed a spring is considered at rest.
const REST_DIST: f32 = 0.0008;
const REST_SPEED: f32 = 0.02;
/// Fixed integration step; keeps stiff springs stable whatever the frame time.
const STEP: f32 = 1.0 / 240.0;

/// Stiffness presets. Higher is faster; damping is derived so every one is critically damped.
pub mod rate {
    /// Hover washes and press feedback: settles in about 120 ms.
    pub const SNAP: f32 = 900.0;
    /// Brief hover reveals: settles in about 70 ms.
    pub const QUICKER: f32 = 2400.0;
    /// Small reveals (icons, labels): about 200 ms.
    pub const QUICK: f32 = 420.0;
    /// Panels and large shapes (the sidebar's width): about 240 ms.
    pub const PANEL: f32 = 420.0;
    /// Slower, for anything that should feel weighty.
    #[allow(dead_code)]
    pub const SMOOTH: f32 = 220.0;
    /// Pops: stiff, and paired with a damping ratio below 1 so they overshoot slightly and settle.
    #[allow(dead_code)]
    pub const POP: f32 = 900.0;
    /// Damping ratio for a subtle pop (about 8% overshoot).
    #[allow(dead_code)]
    pub const POP_DAMPING: f32 = 0.62;
}

/// A spring nobody has asked about for this many frames is forgotten (about ten seconds at 60 Hz).
/// Widgets key their springs by what they show (a cover's URL, a row's place), so without this every
/// cover and row ever drawn would leave a spring behind for the life of the process. Forgetting is
/// invisible: a spring is created at its target, which is where a resting one was anyway.
const FORGET_AFTER: u64 = 600;
/// How often the forgetting is done.
const FORGET_EVERY: u64 = 256;

#[derive(Clone, Copy)]
struct Slot {
    x: f32,
    v: f32,
    /// The frame this spring was last asked about.
    seen: u64,
}

/// Goose-backed springs (feature `goose-anim`).
///
/// Each `Anims` owns one handle in the Goose anim DLL's table (16
/// slots; the app keeps one instance). Calls are funnelled through
/// one dedicated thread that owns `goose_init`. The Rust shadow state
/// below is maintained on every call alongside the Goose state, so
/// transport failure falls back to a fully-kept-up Rust state rather
/// than a divergent one; the Goose return value wins when it answers.
/// Names cross as pointer+length into the caller's `&'static str`
/// storage, which the Goose dictionary holds — the `'static` bound in
/// the API is load-bearing here.
#[cfg(feature = "goose-anim")]
mod goose_ffi {
    use std::ffi::{c_char, c_int, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    #[repr(C)]
    struct SlU8 {
        data: *const u8,
        len: i64,
    }

    #[repr(C, packed)]
    pub struct V1AnimValue {
        pub ok: u64,
        pub value: f32,
    }

    // Dynamic loading, not import-lib linking: every Goose DLL exports
    // `goose_init`, and MSVC binds all modules' goose_init references
    // to the first DLL defining it, leaving other runtimes
    // uninitialized when several Goose DLLs share one binary.
    type FnInit = unsafe extern "C" fn(c_int, *mut *mut c_char);

    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    struct Native {
        init: FnInit,
        v1_anims_new: unsafe extern "C" fn() -> i64,
        v1_anims_free: unsafe extern "C" fn(i64),
        v1_anims_begin: unsafe extern "C" fn(i64, f32),
        v1_anims_spring: unsafe extern "C" fn(i64, SlU8, u32, f32, f32) -> f32,
        v1_anims_spring_damped: unsafe extern "C" fn(i64, SlU8, u32, f32, f32, f32) -> f32,
        v1_anims_toggle: unsafe extern "C" fn(i64, SlU8, u32, u8, f32) -> f32,
        v1_anims_pop: unsafe extern "C" fn(i64, SlU8, u32, u8) -> f32,
        v1_anims_snap: unsafe extern "C" fn(i64, SlU8, u32, f32),
        v1_anims_value: unsafe extern "C" fn(i64, SlU8, u32) -> V1AnimValue,
        v1_anims_moving: unsafe extern "C" fn(i64) -> u8,
        v1_anims_dt: unsafe extern "C" fn(i64) -> f32,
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
            let name: Vec<u16> = "v1anim.dll"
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
                v1_anims_new: sym!("v1_anims_new", unsafe extern "C" fn() -> i64),
                v1_anims_free: sym!("v1_anims_free", unsafe extern "C" fn(i64)),
                v1_anims_begin: sym!("v1_anims_begin", unsafe extern "C" fn(i64, f32)),
                v1_anims_spring: sym!(
                    "v1_anims_spring",
                    unsafe extern "C" fn(i64, SlU8, u32, f32, f32) -> f32
                ),
                v1_anims_spring_damped: sym!(
                    "v1_anims_spring_damped",
                    unsafe extern "C" fn(i64, SlU8, u32, f32, f32, f32) -> f32
                ),
                v1_anims_toggle: sym!(
                    "v1_anims_toggle",
                    unsafe extern "C" fn(i64, SlU8, u32, u8, f32) -> f32
                ),
                v1_anims_pop: sym!(
                    "v1_anims_pop",
                    unsafe extern "C" fn(i64, SlU8, u32, u8) -> f32
                ),
                v1_anims_snap: sym!(
                    "v1_anims_snap",
                    unsafe extern "C" fn(i64, SlU8, u32, f32)
                ),
                v1_anims_value: sym!(
                    "v1_anims_value",
                    unsafe extern "C" fn(i64, SlU8, u32) -> V1AnimValue
                ),
                v1_anims_moving: sym!("v1_anims_moving", unsafe extern "C" fn(i64) -> u8),
                v1_anims_dt: sym!("v1_anims_dt", unsafe extern "C" fn(i64) -> f32),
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

    fn call<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (reply_tx, reply_rx) = channel();
        tx().send(Box::new(move || {
            let _ = reply_tx.send(f());
        }))
        .ok()?;
        reply_rx.recv().ok()
    }

    fn sl(name: &'static str) -> SlU8 {
        // Goose dictionary slice keys match by POINTER identity, not
        // content (verified with a C probe alternating two equal
        // buffers), while Rust HashMap<(&str, u32)> matches by content
        // and different call sites may hold distinct literals for the
        // same name. Canonicalize each distinct name to one leaked
        // allocation so Goose keys always match. Bounded by the number
        // of distinct animation names in the app (dozens).
        static NAMES: OnceLock<std::sync::Mutex<std::collections::HashMap<String, &'static str>>> =
            OnceLock::new();
        let canonical: &'static str = {
            let mut map = NAMES
                .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
                .lock()
                .unwrap();
            match map.get(name) {
                Some(&s) => s,
                None => {
                    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
                    map.insert(name.to_owned(), leaked);
                    leaked
                }
            }
        };
        SlU8 {
            data: canonical.as_ptr(),
            len: canonical.len() as i64,
        }
    }

    pub fn new() -> Option<i64> {
        call(|| unsafe { (native().v1_anims_new)() }).filter(|h| *h != 0)
    }

    pub fn free(h: i64) {
        if h != 0 {
            let _ = call(move || unsafe { (native().v1_anims_free)(h) });
        }
    }

    pub fn begin(h: i64, dt: f32) -> Option<()> {
        call(move || unsafe { (native().v1_anims_begin)(h, dt) })
    }

    pub fn spring(h: i64, name: &'static str, index: u32, target: f32, stiffness: f32) -> Option<f32> {
        call(move || unsafe { (native().v1_anims_spring)(h, sl(name), index, target, stiffness) })
    }

    pub fn spring_damped(
        h: i64,
        name: &'static str,
        index: u32,
        target: f32,
        stiffness: f32,
        ratio: f32,
    ) -> Option<f32> {
        call(move || unsafe { (native().v1_anims_spring_damped)(h, sl(name), index, target, stiffness, ratio) })
    }

    pub fn toggle(h: i64, name: &'static str, index: u32, on: bool, stiffness: f32) -> Option<f32> {
        call(move || unsafe { (native().v1_anims_toggle)(h, sl(name), index, u8::from(on), stiffness) })
    }

    pub fn pop(h: i64, name: &'static str, index: u32, on: bool) -> Option<f32> {
        call(move || unsafe { (native().v1_anims_pop)(h, sl(name), index, u8::from(on)) })
    }

    pub fn snap(h: i64, name: &'static str, index: u32, value: f32) -> Option<()> {
        call(move || unsafe { (native().v1_anims_snap)(h, sl(name), index, value) })
    }

    pub fn value(h: i64, name: &'static str, index: u32) -> Option<Option<f32>> {
        call(move || {
            let r = unsafe { (native().v1_anims_value)(h, sl(name), index) };
            // Packed read: copy fields out before touching them.
            let (ok, value) = (r.ok, r.value);
            (ok != 0).then_some(value)
        })
    }

    pub fn moving(h: i64) -> Option<bool> {
        call(move || unsafe { (native().v1_anims_moving)(h) != 0 })
    }

    pub fn dt(h: i64) -> Option<f32> {
        call(move || unsafe { (native().v1_anims_dt)(h) })
    }
}

#[derive(Default)]
pub struct Anims {
    slots: HashMap<(&'static str, u32), Slot>,
    dt: f32,
    moving: bool,
    frame: u64,
    #[cfg(feature = "goose-anim")]
    handle: i64,
}

#[cfg(feature = "goose-anim")]
impl Drop for Anims {
    fn drop(&mut self) {
        if self.handle != 0 {
            goose_ffi::free(self.handle);
            self.handle = 0;
        }
    }
}

impl Anims {
    /// Start a frame. `dt` is the frame time in seconds.
    pub fn begin(&mut self, dt: f32) {
        self.begin_rust(dt);
        #[cfg(feature = "goose-anim")]
        if let Some(h) = self.goose_handle() {
            let _ = goose_ffi::begin(h, dt.clamp(0.0, 0.05));
        }
    }

    fn begin_rust(&mut self, dt: f32) {
        self.dt = dt.clamp(0.0, 0.05);
        self.moving = false;
        self.frame += 1;
        if self.frame.is_multiple_of(FORGET_EVERY) {
            let now = self.frame;
            self.slots.retain(|_, slot| now - slot.seen < FORGET_AFTER);
        }
    }

    /// How many springs are being kept.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.slots.len()
    }

    /// This frame's time step, in seconds.
    pub fn dt(&self) -> f32 {
        #[cfg(feature = "goose-anim")]
        if self.handle != 0 {
            if let Some(v) = goose_ffi::dt(self.handle) {
                return v;
            }
        }
        self.dt
    }

    /// Whether any spring moved this frame, so the host keeps presenting.
    pub fn moving(&self) -> bool {
        #[cfg(feature = "goose-anim")]
        if self.handle != 0 {
            if let Some(v) = goose_ffi::moving(self.handle) {
                return v;
            }
        }
        self.moving
    }

    /// Lazily allocate this instance's Goose handle (0 = unavailable).
    #[cfg(feature = "goose-anim")]
    fn goose_handle(&mut self) -> Option<i64> {
        if self.handle == 0 {
            self.handle = goose_ffi::new().unwrap_or(0);
        }
        (self.handle != 0).then_some(self.handle)
    }

    /// Chase `target` and return the current value.
    pub fn spring(&mut self, name: &'static str, index: u32, target: f32, stiffness: f32) -> f32 {
        let shadow = self.spring_damped_rust(name, index, target, stiffness, 1.0);
        #[cfg(feature = "goose-anim")]
        if let Some(h) = self.goose_handle() {
            if let Some(v) = goose_ffi::spring(h, name, index, target, stiffness) {
                return v;
            }
        }
        shadow
    }

    /// A pop: chase `target` and overshoot it slightly before settling. 0 and 1 are the usual
    /// rest values, so the result may briefly leave that range; callers clamp what must not.
    #[allow(dead_code)]
    pub fn pop(&mut self, name: &'static str, index: u32, on: bool) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        let shadow = self.spring_damped_rust(name, index, target, rate::POP, rate::POP_DAMPING);
        #[cfg(feature = "goose-anim")]
        if let Some(h) = self.goose_handle() {
            if let Some(v) = goose_ffi::pop(h, name, index, on) {
                return v;
            }
        }
        shadow
    }

    /// A spring with an explicit damping ratio: 1 is critically damped, below 1 overshoots.
    #[allow(dead_code)]
    pub fn spring_damped(
        &mut self,
        name: &'static str,
        index: u32,
        target: f32,
        stiffness: f32,
        ratio: f32,
    ) -> f32 {
        let shadow = self.spring_damped_rust(name, index, target, stiffness, ratio);
        #[cfg(feature = "goose-anim")]
        if let Some(h) = self.goose_handle() {
            if let Some(v) = goose_ffi::spring_damped(h, name, index, target, stiffness, ratio) {
                return v;
            }
        }
        shadow
    }

    fn spring_damped_rust(
        &mut self,
        name: &'static str,
        index: u32,
        target: f32,
        stiffness: f32,
        ratio: f32,
    ) -> f32 {
        let (dt, frame) = (self.dt, self.frame);
        let slot = self.slots.entry((name, index)).or_insert(Slot {
            x: target,
            v: 0.0,
            seen: frame,
        });
        slot.seen = frame;
        let damping = 2.0 * ratio * stiffness.sqrt();
        let mut left = dt;
        while left > 1e-6 {
            let h = left.min(STEP);
            let accel = stiffness * (target - slot.x) - damping * slot.v;
            slot.v += accel * h;
            slot.x += slot.v * h;
            left -= h;
        }
        if (target - slot.x).abs() < REST_DIST && slot.v.abs() < REST_SPEED {
            slot.x = target;
            slot.v = 0.0;
        } else {
            self.moving = true;
        }
        slot.x
    }

    /// A spring toward 1 when `on`, else 0. The common case: hover, press, open/closed.
    pub fn toggle(&mut self, name: &'static str, index: u32, on: bool, stiffness: f32) -> f32 {
        let shadow =
            self.spring_damped_rust(name, index, if on { 1.0 } else { 0.0 }, stiffness, 1.0);
        #[cfg(feature = "goose-anim")]
        if let Some(h) = self.goose_handle() {
            if let Some(v) = goose_ffi::toggle(h, name, index, on, stiffness) {
                return v;
            }
        }
        shadow
    }

    /// Read a spring's last value without advancing it.
    pub fn value(&self, name: &'static str, index: u32) -> Option<f32> {
        #[cfg(feature = "goose-anim")]
        if self.handle != 0 {
            if let Some(v) = goose_ffi::value(self.handle, name, index) {
                return v;
            }
        }
        self.slots.get(&(name, index)).map(|slot| slot.x)
    }

    /// Set a value outright, with no motion, for a change that must not animate.
    pub fn snap(&mut self, name: &'static str, index: u32, value: f32) {
        self.slots.insert(
            (name, index),
            Slot {
                x: value,
                v: 0.0,
                seen: self.frame,
            },
        );
        #[cfg(feature = "goose-anim")]
        if let Some(h) = self.goose_handle() {
            let _ = goose_ffi::snap(h, name, index, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run `frames` frames of `dt` seconds toward `target`, returning every value seen.
    fn run(anims: &mut Anims, target: f32, stiffness: f32, frames: usize, dt: f32) -> Vec<f32> {
        (0..frames)
            .map(|_| {
                anims.begin(dt);
                anims.spring("t", 0, target, stiffness)
            })
            .collect()
    }

    #[test]
    fn springs_nobody_asks_about_are_forgotten_and_the_ones_in_use_are_kept() {
        let mut anims = Anims::default();
        anims.begin(1.0 / 60.0);
        // A thousand covers drawn once, and one hover that is drawn every frame.
        for index in 0..1000 {
            anims.toggle("cover", index, true, rate::QUICK);
        }
        for _ in 0..(FORGET_AFTER + 2 * FORGET_EVERY) {
            anims.begin(1.0 / 60.0);
            anims.toggle("hover", 0, true, rate::SNAP);
        }
        assert_eq!(anims.len(), 1, "only the spring still in use remains");
        // A forgotten spring comes back at its target, as a new one does.
        anims.begin(1.0 / 60.0);
        assert_eq!(anims.toggle("cover", 5, true, rate::QUICK), 1.0);
    }

    #[test]
    fn a_new_spring_starts_at_its_target() {
        let mut anims = Anims::default();
        anims.begin(1.0 / 60.0);
        assert_eq!(anims.spring("t", 0, 1.0, rate::SMOOTH), 1.0);
        assert!(!anims.moving());
    }

    #[test]
    fn it_settles_exactly_and_never_overshoots() {
        let mut anims = Anims::default();
        anims.begin(1.0 / 60.0);
        anims.spring("t", 0, 0.0, rate::SMOOTH);
        for stiffness in [rate::SNAP, rate::QUICK, rate::SMOOTH] {
            let values = run(&mut anims, 1.0, stiffness, 240, 1.0 / 60.0);
            assert!(values.iter().all(|v| *v <= 1.0), "overshot at {stiffness}");
            assert!(
                values.windows(2).all(|w| w[1] >= w[0] - 1e-6),
                "not monotonic"
            );
            assert_eq!(
                *values.last().unwrap(),
                1.0,
                "did not settle at {stiffness}"
            );
            let back = run(&mut anims, 0.0, stiffness, 240, 1.0 / 60.0);
            assert!(back.iter().all(|v| *v >= 0.0), "undershot at {stiffness}");
            assert_eq!(*back.last().unwrap(), 0.0);
        }
    }

    #[test]
    fn a_pop_overshoots_a_little_then_settles() {
        let mut anims = Anims::default();
        anims.begin(1.0 / 60.0);
        anims.pop("p", 0, false);
        let values: Vec<f32> = (0..120)
            .map(|_| {
                anims.begin(1.0 / 60.0);
                anims.pop("p", 0, true)
            })
            .collect();
        let peak = values.iter().cloned().fold(0.0, f32::max);
        assert!(peak > 1.02 && peak < 1.2, "peak {peak}");
        assert_eq!(*values.last().unwrap(), 1.0);
        // And it is quick: within 10% of rest inside a fifth of a second.
        assert!((values[11] - 1.0).abs() < 0.1, "slow: {}", values[11]);
    }

    #[test]
    fn a_reversal_turns_around_without_a_jump() {
        let mut anims = Anims::default();
        anims.begin(1.0 / 60.0);
        anims.spring("t", 0, 0.0, rate::SMOOTH);
        let up = run(&mut anims, 1.0, rate::SMOOTH, 8, 1.0 / 60.0);
        let turn = run(&mut anims, 0.0, rate::SMOOTH, 1, 1.0 / 60.0)[0];
        // The step across the reversal is as small as a normal frame step: no snap.
        let normal_step = up[7] - up[6];
        assert!((turn - up[7]).abs() <= normal_step.abs() + 1e-4);
    }

    #[test]
    fn frame_rate_does_not_change_the_motion() {
        let (mut a, mut b) = (Anims::default(), Anims::default());
        for anims in [&mut a, &mut b] {
            anims.begin(0.016);
            anims.spring("t", 0, 0.0, rate::SMOOTH);
        }
        let at_60 = run(&mut a, 1.0, rate::SMOOTH, 12, 1.0 / 60.0)[11];
        let at_120 = run(&mut b, 1.0, rate::SMOOTH, 24, 1.0 / 120.0)[23];
        assert!((at_60 - at_120).abs() < 0.01, "{at_60} vs {at_120}");
    }
}
