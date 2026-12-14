// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! The order of songs: what is playing, what is up next, and what played before it.
//!
//! This holds the rules and no playback, so every transition can be tested without audio or the
//! network. The screen calls into it and then starts or stops the player to match.
//!
//! The rules:
//! - Moving forward (Next, a pick from a list, or the end of a song) files the song that was
//!   playing into the history. Only a song that actually started is filed.
//! - Going back takes the newest history entry and files the song being left at the front of the
//!   queue, so Next walks back to it and the queue keeps its order.
//! - Back restarts the current song instead when it is past its first few seconds, or when there
//!   is no history.
//! - A load can be superseded before it starts. A skipped song is dropped. A song that was being
//!   loaded by going back returns to the history, and one loaded forward returns to the queue
//!   when a back takes over, so nothing is lost by pressing buttons quickly.
//! - A song that fails to load is dropped without being filed, because it never played.

use std::collections::VecDeque;

#[cfg(feature = "goose-playlist")]
use std::collections::HashMap;

use yt_client::SongHit;

/// Songs kept in the history. Older ones fall off the front.
pub const HISTORY_LIMIT: usize = 100;

/// Which way a song is being loaded. It decides where the song that was playing goes once the
/// new one starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Back,
}

/// The original pure-Rust playlist, kept verbatim as the fallback and as
/// the reference the Goose port is tested against. Under `goose-playlist`
/// the public [`Playlist`] mirrors its fields from Goose after every call
/// and only runs this when Goose is unavailable (see the `Playlist` impl).
#[derive(Debug, Default)]
struct PlaylistRust {
    queue: VecDeque<SongHit>,
    history: VecDeque<SongHit>,
    current: Option<SongHit>,
    loading: Option<(SongHit, Direction)>,
}

/// Rust-side state for the Goose-backed playlist. Goose owns the order and
/// the transitions and tracks songs only as interned `u64` ids; this side
/// keeps the freshest [`SongHit`] clone per id and resolves ids back to
/// hits. `handle == 0` (or `use_rust`) means pure-Rust fallback permanently.
#[cfg(feature = "goose-playlist")]
#[derive(Debug, Default)]
struct GooseState {
    handle: i64,
    store: HashMap<u64, SongHit>,
    by_video: HashMap<String, u64>,
    next_id: u64,
    use_rust: bool,
    loading_dir: Option<Direction>,
}

#[derive(Debug)]
pub struct Playlist {
    /// Up next, in order. Kept in sync with the backing playlist after
    /// every method call: `ui.rs` and the tests read (and demo seeding
    /// writes) these fields directly, so they must stay the real view.
    pub queue: VecDeque<SongHit>,
    /// What played before the current song, oldest first. Back takes from the end.
    pub history: VecDeque<SongHit>,
    /// The song that is audible, once it has started.
    pub current: Option<SongHit>,
    /// A song asked for and not yet started (mirror of the backing one).
    loading: Option<(SongHit, Direction)>,
    /// The pure-Rust fallback, always kept ready to take over.
    rust: PlaylistRust,
    /// Last synced `(queue, history, current)`, to spot direct field
    /// writes from outside (demo seeding, tests) at the next method call.
    synced: (VecDeque<SongHit>, VecDeque<SongHit>, Option<SongHit>),
    #[cfg(feature = "goose-playlist")]
    goose: GooseState,
}

impl Default for Playlist {
    fn default() -> Self {
        #[cfg(feature = "goose-playlist")]
        let goose = GooseState {
            handle: goose_ffi::new_playlist().unwrap_or(0),
            ..GooseState::default()
        };
        Self {
            queue: VecDeque::new(),
            history: VecDeque::new(),
            current: None,
            loading: None,
            rust: PlaylistRust::default(),
            synced: (VecDeque::new(), VecDeque::new(), None),
            #[cfg(feature = "goose-playlist")]
            goose,
        }
    }
}

impl PlaylistRust {
    /// The video id of the song being loaded, so a backend reply can be matched to it.
    pub fn loading_id(&self) -> Option<&str> {
        self.loading.as_ref().map(|(hit, _)| hit.video_id.as_str())
    }

    /// Fill in what the songs here are missing from fresher copies of them (see
    /// [`crate::library::fill_gaps`]): the queue, the history, and the current and loading song.
    pub fn fill_in<'a>(&mut self, hits: impl IntoIterator<Item = &'a SongHit>) {
        let by_id: std::collections::HashMap<&str, &SongHit> = hits
            .into_iter()
            .map(|hit| (hit.video_id.as_str(), hit))
            .collect();
        if by_id.is_empty() {
            return;
        }
        let songs = self
            .queue
            .iter_mut()
            .chain(self.history.iter_mut())
            .chain(self.current.as_mut())
            .chain(self.loading.as_mut().map(|(hit, _)| hit));
        for song in songs {
            if let Some(other) = by_id.get(song.video_id.as_str()) {
                crate::library::fill_gaps(song, other);
            }
        }
    }

    /// Play `results[index]`. The songs after it become the queue. Returns the song to load.
    pub fn play_from(&mut self, results: &[SongHit], index: usize) -> Option<SongHit> {
        let hit = results.get(index)?.clone();
        self.cancel(Direction::Forward);
        self.queue = results[index + 1..].iter().cloned().collect();
        Some(self.begin(hit, Direction::Forward))
    }

    /// Play one song on its own, as a single pick from a search: the queue is left as it is.
    pub fn play_one(&mut self, hit: SongHit) -> SongHit {
        self.cancel(Direction::Forward);
        self.begin(hit, Direction::Forward)
    }

    /// Next: skip whatever is loading and take the head of the queue.
    pub fn next(&mut self) -> Option<SongHit> {
        self.cancel(Direction::Forward);
        self.advance()
    }

    /// Pick the queue entry at `index`; the entries before it are skipped.
    pub fn skip_to(&mut self, index: usize) -> Option<SongHit> {
        for _ in 0..index.min(self.queue.len()) {
            self.queue.pop_front();
        }
        self.next()
    }

    /// Add a song to the end of the queue. Nothing starts: the queue only waits for Next.
    pub fn enqueue(&mut self, hit: SongHit) {
        self.queue.push_back(hit);
    }

    /// Take the queue entry at `index` out of the queue, so it will not play.
    pub fn remove_queued(&mut self, index: usize) -> Option<SongHit> {
        self.queue.remove(index)
    }

    /// Move the queue entry at `from` so it ends up at `to`; the others keep their order.
    pub fn move_queued(&mut self, from: usize, to: usize) {
        let len = self.queue.len();
        if from == to || from >= len || to >= len {
            return;
        }
        if let Some(hit) = self.queue.remove(from) {
            self.queue.insert(to, hit);
        }
    }

    /// Back to the previous song. `None` means there is nothing to go back to, or the current song
    /// is far enough in that it should restart: the caller restarts it.
    pub fn back(&mut self, past_start: bool) -> Option<SongHit> {
        self.cancel(Direction::Back);
        if past_start || self.history.is_empty() {
            return None;
        }
        let hit = self.history.pop_back()?;
        Some(self.begin(hit, Direction::Back))
    }

    /// The song at `video_id` has started, so it becomes current and the song it replaces is filed.
    /// Returns the song, or `None` when that load was superseded.
    pub fn started(&mut self, video_id: &str) -> Option<SongHit> {
        if self.loading_id() != Some(video_id) {
            return None;
        }
        let (hit, direction) = self.loading.take()?;
        if let Some(old) = self.current.replace(hit.clone()) {
            match direction {
                Direction::Forward => self.file(old),
                Direction::Back => self.queue.push_front(old),
            }
        }
        Some(hit)
    }

    /// The load for `video_id` failed, so the song is dropped. Returns whether it was the one
    /// loading; a reply for a superseded load is ignored.
    pub fn load_failed(&mut self, video_id: &str) -> bool {
        if self.loading_id() == Some(video_id) {
            self.loading = None;
            true
        } else {
            false
        }
    }

    /// The current song ended and nothing is loading: file it and move on to the queue head.
    pub fn finished(&mut self) -> Option<SongHit> {
        if let Some(old) = self.current.take() {
            self.file(old);
        }
        self.next()
    }

    /// Playback stopped on its own (the stream failed mid-song). The song is not filed.
    pub fn stopped(&mut self) {
        self.current = None;
    }

    fn begin(&mut self, hit: SongHit, direction: Direction) -> SongHit {
        self.loading = Some((hit.clone(), direction));
        hit
    }

    fn advance(&mut self) -> Option<SongHit> {
        let hit = self.queue.pop_front()?;
        Some(self.begin(hit, Direction::Forward))
    }

    /// Undo a load that has not started, because the user moved on before it did.
    fn cancel(&mut self, incoming: Direction) {
        let Some((hit, direction)) = self.loading.take() else {
            return;
        };
        match (direction, incoming) {
            (Direction::Forward, Direction::Forward) => {}
            (Direction::Forward, Direction::Back) => self.queue.push_front(hit),
            (Direction::Back, _) => self.history.push_back(hit),
        }
    }

    fn file(&mut self, hit: SongHit) {
        self.history.push_back(hit);
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop_front();
        }
    }
}

/// Goose-backed playlist exports (feature `goose-playlist`).
///
/// Copied from `crates/yt-proxy/src/range.rs`: the Goose DLL's exports may
/// only be called from the thread that ran `goose_init`, so every call is
/// funnelled through one dedicated thread that owns the runtime for the
/// life of the process. `call` returns `None` when that thread is gone
/// (transport failure); the caller then falls back to [`PlaylistRust`]
/// permanently, seeded from the pre-call mirror, and re-runs the operation
/// there once, so the observable result is the same either way.
#[cfg(feature = "goose-playlist")]
mod goose_ffi {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    #[repr(C)]
    struct SlU64 {
        data: *const u64,
        len: i64,
    }

    // Layout mirrors native/build/v1playlist.h (`V1PlResult_g`: two u64
    // fields in a packed struct, so repr(C) agrees field for field).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct PlResult {
        pub ok: u64,
        pub id: u64,
    }

    // The DLL is loaded at runtime (LoadLibraryW/GetProcAddress) rather
    // than bound through an import library: every Goose DLL exports its
    // own `goose_init`, and with import libraries the linker binds every
    // module's references to the first DLL that defines it, leaving the
    // other modules' runtimes uninitialized. Resolving each symbol from
    // this module's own handle keeps each export tied to its own DLL.
    type FnInit = unsafe extern "C" fn(i32, *mut *mut c_char);

    struct Native {
        init: FnInit,
        v1pl_new: unsafe extern "C" fn() -> i64,
        v1pl_free: unsafe extern "C" fn(i64),
        v1pl_play_from: unsafe extern "C" fn(i64, SlU64, i64) -> PlResult,
        v1pl_play_one: unsafe extern "C" fn(i64, u64) -> PlResult,
        v1pl_next: unsafe extern "C" fn(i64) -> PlResult,
        v1pl_back: unsafe extern "C" fn(i64, u8) -> PlResult,
        v1pl_skip_to: unsafe extern "C" fn(i64, i64) -> PlResult,
        v1pl_finished: unsafe extern "C" fn(i64) -> PlResult,
        v1pl_started: unsafe extern "C" fn(i64, u64) -> PlResult,
        v1pl_load_failed: unsafe extern "C" fn(i64, u64) -> i64,
        v1pl_enqueue: unsafe extern "C" fn(i64, u64),
        v1pl_remove_queued: unsafe extern "C" fn(i64, i64) -> PlResult,
        v1pl_move_queued: unsafe extern "C" fn(i64, i64, i64),
        v1pl_stopped: unsafe extern "C" fn(i64),
        v1pl_is_loading: unsafe extern "C" fn(i64) -> i64,
        v1pl_loading_id: unsafe extern "C" fn(i64) -> PlResult,
        v1pl_current: unsafe extern "C" fn(i64) -> PlResult,
        v1pl_queue_len: unsafe extern "C" fn(i64) -> i64,
        v1pl_queue_at: unsafe extern "C" fn(i64, i64) -> PlResult,
        v1pl_history_len: unsafe extern "C" fn(i64) -> i64,
        v1pl_history_at: unsafe extern "C" fn(i64, i64) -> PlResult,
    }

    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(m: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    fn load() -> Option<Native> {
        // Safety: the handle is used only to resolve this module's
        // exports; any missing symbol (or a failed load) fails the whole
        // load, so callers fall back to pure Rust.
        unsafe {
            let name: Vec<u16> = "v1playlist.dll\0".encode_utf16().collect();
            let h = LoadLibraryW(name.as_ptr());
            if h.is_null() {
                return None;
            }
            macro_rules! sym {
                ($n:expr, $t:ty) => {{
                    let p = GetProcAddress(h, CString::new($n).ok()?.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, $t>(p)
                }};
            }
            Some(Native {
                init: sym!("goose_init", FnInit),
                v1pl_new: sym!("v1pl_new", unsafe extern "C" fn() -> i64),
                v1pl_free: sym!("v1pl_free", unsafe extern "C" fn(i64)),
                v1pl_play_from: sym!(
                    "v1pl_play_from",
                    unsafe extern "C" fn(i64, SlU64, i64) -> PlResult
                ),
                v1pl_play_one: sym!("v1pl_play_one", unsafe extern "C" fn(i64, u64) -> PlResult),
                v1pl_next: sym!("v1pl_next", unsafe extern "C" fn(i64) -> PlResult),
                v1pl_back: sym!("v1pl_back", unsafe extern "C" fn(i64, u8) -> PlResult),
                v1pl_skip_to: sym!("v1pl_skip_to", unsafe extern "C" fn(i64, i64) -> PlResult),
                v1pl_finished: sym!("v1pl_finished", unsafe extern "C" fn(i64) -> PlResult),
                v1pl_started: sym!("v1pl_started", unsafe extern "C" fn(i64, u64) -> PlResult),
                v1pl_load_failed: sym!("v1pl_load_failed", unsafe extern "C" fn(i64, u64) -> i64),
                v1pl_enqueue: sym!("v1pl_enqueue", unsafe extern "C" fn(i64, u64)),
                v1pl_remove_queued: sym!(
                    "v1pl_remove_queued",
                    unsafe extern "C" fn(i64, i64) -> PlResult
                ),
                v1pl_move_queued: sym!("v1pl_move_queued", unsafe extern "C" fn(i64, i64, i64)),
                v1pl_stopped: sym!("v1pl_stopped", unsafe extern "C" fn(i64)),
                v1pl_is_loading: sym!("v1pl_is_loading", unsafe extern "C" fn(i64) -> i64),
                v1pl_loading_id: sym!("v1pl_loading_id", unsafe extern "C" fn(i64) -> PlResult),
                v1pl_current: sym!("v1pl_current", unsafe extern "C" fn(i64) -> PlResult),
                v1pl_queue_len: sym!("v1pl_queue_len", unsafe extern "C" fn(i64) -> i64),
                v1pl_queue_at: sym!("v1pl_queue_at", unsafe extern "C" fn(i64, i64) -> PlResult),
                v1pl_history_len: sym!("v1pl_history_len", unsafe extern "C" fn(i64) -> i64),
                v1pl_history_at: sym!(
                    "v1pl_history_at",
                    unsafe extern "C" fn(i64, i64) -> PlResult
                ),
            })
        }
    }

    type Job = Box<dyn FnOnce(&Native) + Send>;
    static TX: OnceLock<Sender<Job>> = OnceLock::new();

    fn tx() -> Sender<Job> {
        TX.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            thread::spawn(move || {
                // On failure return at once, dropping rx so senders
                // fail fast and callers take the pure-Rust fallback.
                let Some(native) = load() else {
                    return;
                };
                let args: Vec<CString> = std::env::args()
                    .map(|a| CString::new(a).unwrap_or_default())
                    .collect();
                let mut ptrs: Vec<*mut c_char> =
                    args.iter().map(|a| a.as_ptr() as *mut c_char).collect();
                // Safety: args/ptrs outlive the call; Goose copies what
                // it keeps. This thread is the only goose_init caller.
                unsafe { (native.init)(ptrs.len() as c_int, ptrs.as_mut_ptr()) };
                while let Ok(job) = rx.recv() {
                    job(&native);
                }
            });
            tx
        })
        .clone()
    }

    fn call<T: Send + 'static>(f: impl FnOnce(&Native) -> T + Send + 'static) -> Option<T> {
        let (reply_tx, reply_rx) = channel();
        tx().send(Box::new(move |n: &Native| {
            let _ = reply_tx.send(f(n));
        }))
        .ok()?;
        reply_rx.recv().ok()
    }

    fn sl(ids: &[u64]) -> SlU64 {
        SlU64 {
            data: ids.as_ptr(),
            len: ids.len() as i64,
        }
    }

    pub fn new_playlist() -> Option<i64> {
        call(|n| {
            // Safety: no arguments.
            let handle = unsafe { (n.v1pl_new)() };
            (handle > 0).then_some(handle)
        })
        .flatten()
    }

    pub fn free_playlist(handle: i64) {
        if handle > 0 {
            let _ = call(move |n| {
                // Safety: the handle came from v1pl_new on this thread.
                unsafe { (n.v1pl_free)(handle) };
            });
        }
    }

    pub fn play_from(handle: i64, ids: Vec<u64>, index: usize) -> Option<PlResult> {
        call(move |n| {
            // Safety: ids outlives the call; the slice is read-only.
            unsafe { (n.v1pl_play_from)(handle, sl(&ids), index as i64) }
        })
    }

    pub fn play_one(handle: i64, id: u64) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_play_one)(handle, id) }
        })
    }

    pub fn next(handle: i64) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_next)(handle) }
        })
    }

    pub fn back(handle: i64, past_start: bool) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_back)(handle, u8::from(past_start)) }
        })
    }

    pub fn skip_to(handle: i64, index: usize) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_skip_to)(handle, index as i64) }
        })
    }

    pub fn finished(handle: i64) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_finished)(handle) }
        })
    }

    pub fn started(handle: i64, id: u64) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_started)(handle, id) }
        })
    }

    pub fn load_failed(handle: i64, id: u64) -> Option<bool> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_load_failed)(handle, id) != 0 }
        })
    }

    pub fn enqueue(handle: i64, id: u64) -> Option<()> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_enqueue)(handle, id) };
        })
    }

    pub fn remove_queued(handle: i64, index: usize) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_remove_queued)(handle, index as i64) }
        })
    }

    pub fn move_queued(handle: i64, from: usize, to: usize) -> Option<()> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_move_queued)(handle, from as i64, to as i64) };
        })
    }

    pub fn stopped(handle: i64) -> Option<()> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_stopped)(handle) };
        })
    }

    pub fn is_loading(handle: i64) -> Option<bool> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_is_loading)(handle) != 0 }
        })
    }

    pub fn loading_id(handle: i64) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_loading_id)(handle) }
        })
    }

    pub fn current(handle: i64) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_current)(handle) }
        })
    }

    pub fn queue_len(handle: i64) -> Option<usize> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            let len = unsafe { (n.v1pl_queue_len)(handle) };
            usize::try_from(len.max(0)).unwrap_or(0)
        })
    }

    pub fn queue_at(handle: i64, index: usize) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_queue_at)(handle, index as i64) }
        })
    }

    pub fn history_len(handle: i64) -> Option<usize> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            let len = unsafe { (n.v1pl_history_len)(handle) };
            usize::try_from(len.max(0)).unwrap_or(0)
        })
    }

    pub fn history_at(handle: i64, index: usize) -> Option<PlResult> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1pl_history_at)(handle, index as i64) }
        })
    }
}

/// Free the Goose playlist when the public struct is dropped. The handle
/// is only ever touched on the dedicated Goose thread, via the channel.
#[cfg(feature = "goose-playlist")]
impl Drop for Playlist {
    fn drop(&mut self) {
        if self.goose.handle > 0 {
            goose_ffi::free_playlist(self.goose.handle);
            self.goose.handle = 0;
        }
    }
}

impl Playlist {
    /// Whether the public fields were written directly since the last
    /// sync (demo seeding in `ui.rs`, `push_back` in tests). There is no
    /// Goose export that replaces queue/history wholesale, so a diverged
    /// field set is adopted by the Rust fallback permanently.
    fn diverged(&self) -> bool {
        self.queue != self.synced.0
            || self.history != self.synced.1
            || self.current != self.synced.2
    }

    fn seed_rust(&mut self) {
        self.rust.queue.clone_from(&self.queue);
        self.rust.history.clone_from(&self.history);
        self.rust.current.clone_from(&self.current);
        self.rust.loading.clone_from(&self.loading);
    }

    fn sync_from_rust(&mut self) {
        self.queue.clone_from(&self.rust.queue);
        self.history.clone_from(&self.rust.history);
        self.current.clone_from(&self.rust.current);
        self.loading.clone_from(&self.rust.loading);
        self.synced = (
            self.rust.queue.clone(),
            self.rust.history.clone(),
            self.rust.current.clone(),
        );
    }

    /// Run one operation on the Rust fallback and mirror the result back
    /// into the public fields. Direct field writes are seeded in first.
    fn run_rust<T>(&mut self, op: impl FnOnce(&mut PlaylistRust) -> T) -> T {
        // Always seed from the public fields: they hold the current
        // state (mirrored from Goose, or directly written), while the
        // fallback struct may be stale from before the last Goose call.
        // Seeding only on divergence let guard-path calls (out-of-range
        // move) overwrite the real queue with the stale empty fallback.
        let diverged = self.diverged();
        self.seed_rust();
        if diverged {
            #[cfg(feature = "goose-playlist")]
            if self.goose_active() {
                self.goose.use_rust = true;
            }
        }
        let out = op(&mut self.rust);
        self.sync_from_rust();
        out
    }

    #[cfg(feature = "goose-playlist")]
    fn goose_active(&self) -> bool {
        self.goose.handle > 0 && !self.goose.use_rust
    }

    /// Intern a hit: the freshest clone per video id wins, and the id is
    /// stable for that video id for the life of this playlist.
    #[cfg(feature = "goose-playlist")]
    fn intern(&mut self, hit: &SongHit) -> u64 {
        if let Some(&id) = self.goose.by_video.get(&hit.video_id) {
            self.goose.store.insert(id, hit.clone());
            return id;
        }
        let next = self.goose.next_id.saturating_add(1);
        let id = if next == 0 { 1 } else { next };
        self.goose.next_id = id;
        self.goose.by_video.insert(hit.video_id.clone(), id);
        self.goose.store.insert(id, hit.clone());
        id
    }

    #[cfg(feature = "goose-playlist")]
    fn resolve(&self, id: u64) -> Option<SongHit> {
        self.goose.store.get(&id).cloned()
    }

    /// Rebuild the public fields from Goose (queue/history via the
    /// `*_len`/`*_at` exports, current and loading via their exports).
    /// Builds into locals first, so on transport failure the fields still
    /// hold the pre-call state the Rust fallback is seeded from. Returns
    /// false on any transport failure or unresolvable id.
    #[cfg(feature = "goose-playlist")]
    fn mirror(&mut self) -> bool {
        let handle = self.goose.handle;
        let Some(queue_len) = goose_ffi::queue_len(handle) else {
            return false;
        };
        let mut queue = VecDeque::with_capacity(queue_len);
        for index in 0..queue_len {
            let Some(at) = goose_ffi::queue_at(handle, index) else {
                return false;
            };
            if at.ok == 0 {
                return false;
            }
            let Some(hit) = self.resolve(at.id) else {
                return false;
            };
            queue.push_back(hit);
        }
        let Some(history_len) = goose_ffi::history_len(handle) else {
            return false;
        };
        let mut history = VecDeque::with_capacity(history_len);
        for index in 0..history_len {
            let Some(at) = goose_ffi::history_at(handle, index) else {
                return false;
            };
            if at.ok == 0 {
                return false;
            }
            let Some(hit) = self.resolve(at.id) else {
                return false;
            };
            history.push_back(hit);
        }
        let Some(cur) = goose_ffi::current(handle) else {
            return false;
        };
        let current = if cur.ok == 0 {
            None
        } else {
            match self.resolve(cur.id) {
                Some(hit) => Some(hit),
                None => return false,
            }
        };
        let Some(load) = goose_ffi::loading_id(handle) else {
            return false;
        };
        let loading = if load.ok == 0 {
            self.goose.loading_dir = None;
            None
        } else {
            match self.resolve(load.id) {
                Some(hit) => Some((hit, self.goose.loading_dir.unwrap_or(Direction::Forward))),
                None => return false,
            }
        };
        self.queue = queue;
        self.history = history;
        self.current = current;
        self.loading = loading;
        self.synced = (
            self.queue.clone(),
            self.history.clone(),
            self.current.clone(),
        );
        true
    }

    /// After `fill_in`, copy the freshened field clones back into the
    /// store so later mirrors resolve to the filled-in hits.
    #[cfg(feature = "goose-playlist")]
    fn refresh_store_from_fields(&mut self) {
        let mut hits: Vec<SongHit> = self
            .queue
            .iter()
            .chain(self.history.iter())
            .cloned()
            .collect();
        if let Some(hit) = &self.current {
            hits.push(hit.clone());
        }
        if let Some((hit, _)) = &self.loading {
            hits.push(hit.clone());
        }
        for hit in hits {
            if let Some(&id) = self.goose.by_video.get(&hit.video_id) {
                self.goose.store.insert(id, hit);
            }
        }
    }

    /// The video id of the song being loaded, so a backend reply can be matched to it.
    pub fn loading_id(&self) -> Option<&str> {
        // The signature borrows from `self`, so this must read the mirrored
        // loading song; it is refreshed after every Goose call.
        self.loading.as_ref().map(|(hit, _)| hit.video_id.as_str())
    }

    pub fn is_loading(&self) -> bool {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() {
            if let Some(loading) = goose_ffi::is_loading(self.goose.handle) {
                return loading;
            }
        }
        self.loading.is_some()
    }

    /// Fill in what the songs here are missing from fresher copies of them (see
    /// [`crate::library::fill_gaps`]): the queue, the history, and the current and loading song.
    ///
    /// Goose side this only refreshes the interned-hit store: Goose tracks
    /// ids, and the Rust body only rewrites hit fields in place, so the
    /// observable Rust state after re-resolving ids from the refreshed
    /// store is identical.
    pub fn fill_in<'a>(&mut self, hits: impl IntoIterator<Item = &'a SongHit>) {
        self.run_rust(|rust| rust.fill_in(hits));
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() {
            self.refresh_store_from_fields();
        }
    }

    /// The song being loaded, so the bar can show its details before it starts.
    pub fn loading_song(&self) -> Option<&SongHit> {
        // Borrowed return, so this reads the mirror refreshed (via the
        // `v1pl_loading_id` export) after every Goose call.
        self.loading.as_ref().map(|(hit, _)| hit)
    }

    /// Play `results[index]`. The songs after it become the queue. Returns the song to load.
    pub fn play_from(&mut self, results: &[SongHit], index: usize) -> Option<SongHit> {
        // Rust returns None on an out-of-range index before touching any
        // state, so check that first and never call Goose for it.
        if results.get(index).is_none() {
            return None;
        }
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            let handle = self.goose.handle;
            let ids: Vec<u64> = results.iter().map(|hit| self.intern(hit)).collect();
            match goose_ffi::play_from(handle, ids, index) {
                Some(res) if res.ok != 0 => {
                    let hit = self.resolve(res.id);
                    self.goose.loading_dir = Some(Direction::Forward);
                    if hit.is_some() && self.mirror() {
                        return hit;
                    }
                    self.goose.use_rust = true;
                }
                // ok == 0 for a valid index, any transport failure, or a
                // failed mirror: fall through to the Rust fallback below,
                // seeded from the still pre-call fields, and abandon Goose.
                _ => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.play_from(results, index))
    }

    /// Play one song on its own, as a single pick from a search: the queue is left as it is.
    pub fn play_one(&mut self, hit: SongHit) -> SongHit {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            let handle = self.goose.handle;
            let id = self.intern(&hit);
            match goose_ffi::play_one(handle, id) {
                Some(res) if res.ok != 0 => {
                    let out = self.resolve(res.id);
                    self.goose.loading_dir = Some(Direction::Forward);
                    if let Some(out) = out {
                        if self.mirror() {
                            return out;
                        }
                    }
                    self.goose.use_rust = true;
                }
                _ => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.play_one(hit))
    }

    /// Next: skip whatever is loading and take the head of the queue.
    pub fn next(&mut self) -> Option<SongHit> {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            match goose_ffi::next(self.goose.handle) {
                Some(res) => {
                    let out = if res.ok == 0 {
                        None
                    } else {
                        self.goose.loading_dir = Some(Direction::Forward);
                        self.resolve(res.id)
                    };
                    let done = res.ok == 0 || out.is_some();
                    if done && self.mirror() {
                        return out;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.next())
    }

    /// Pick the queue entry at `index`; the entries before it are skipped.
    pub fn skip_to(&mut self, index: usize) -> Option<SongHit> {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            match goose_ffi::skip_to(self.goose.handle, index) {
                Some(res) => {
                    let out = if res.ok == 0 {
                        None
                    } else {
                        self.goose.loading_dir = Some(Direction::Forward);
                        self.resolve(res.id)
                    };
                    let done = res.ok == 0 || out.is_some();
                    if done && self.mirror() {
                        return out;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.skip_to(index))
    }

    /// Add a song to the end of the queue. Nothing starts: the queue only waits for Next.
    pub fn enqueue(&mut self, hit: SongHit) {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            let handle = self.goose.handle;
            let id = self.intern(&hit);
            match goose_ffi::enqueue(handle, id) {
                Some(()) if self.mirror() => return,
                _ => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.enqueue(hit));
    }

    /// Take the queue entry at `index` out of the queue, so it will not play.
    pub fn remove_queued(&mut self, index: usize) -> Option<SongHit> {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            match goose_ffi::remove_queued(self.goose.handle, index) {
                Some(res) => {
                    let out = if res.ok == 0 {
                        None
                    } else {
                        self.resolve(res.id)
                    };
                    let done = res.ok == 0 || out.is_some();
                    if done && self.mirror() {
                        return out;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.remove_queued(index))
    }

    /// Move the queue entry at `from` so it ends up at `to`; the others keep their order.
    pub fn move_queued(&mut self, from: usize, to: usize) {
        // The Rust guard first: an out-of-range or no-op move changes
        // nothing, so Goose is not called for it either.
        if self.diverged() || (from == to) || from >= self.queue.len() || to >= self.queue.len() {
            // Guard hit, or diverged fields for run_rust to adopt.
            self.run_rust(|rust| rust.move_queued(from, to));
            return;
        }
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() {
            match goose_ffi::move_queued(self.goose.handle, from, to) {
                Some(()) if self.mirror() => return,
                _ => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.move_queued(from, to));
    }

    /// Back to the previous song. `None` means there is nothing to go back to, or the current song
    /// is far enough in that it should restart: the caller restarts it.
    pub fn back(&mut self, past_start: bool) -> Option<SongHit> {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            match goose_ffi::back(self.goose.handle, past_start) {
                Some(res) => {
                    let out = if res.ok == 0 {
                        None
                    } else {
                        self.goose.loading_dir = Some(Direction::Back);
                        self.resolve(res.id)
                    };
                    let done = res.ok == 0 || out.is_some();
                    if done && self.mirror() {
                        return out;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.back(past_start))
    }

    /// The song at `video_id` has started, so it becomes current and the song it replaces is filed.
    /// Returns the song, or `None` when that load was superseded.
    pub fn started(&mut self, video_id: &str) -> Option<SongHit> {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            // Unknown id: Rust would miss the loading check and return
            // None without changing state, so do the same, no Goose call.
            let Some(&id) = self.goose.by_video.get(video_id) else {
                return None;
            };
            match goose_ffi::started(self.goose.handle, id) {
                Some(res) => {
                    let out = if res.ok == 0 {
                        None
                    } else {
                        self.goose.loading_dir = None;
                        self.resolve(res.id)
                    };
                    let done = res.ok == 0 || out.is_some();
                    if done && self.mirror() {
                        return out;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.started(video_id))
    }

    /// The load for `video_id` failed, so the song is dropped. Returns whether it was the one
    /// loading; a reply for a superseded load is ignored.
    pub fn load_failed(&mut self, video_id: &str) -> bool {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            // Unknown id: Rust returns false without changing state.
            let Some(&id) = self.goose.by_video.get(video_id) else {
                return false;
            };
            match goose_ffi::load_failed(self.goose.handle, id) {
                Some(was_loading) => {
                    if was_loading {
                        self.goose.loading_dir = None;
                    }
                    if self.mirror() {
                        return was_loading;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.load_failed(video_id))
    }

    /// The current song ended and nothing is loading: file it and move on to the queue head.
    pub fn finished(&mut self) -> Option<SongHit> {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            match goose_ffi::finished(self.goose.handle) {
                Some(res) => {
                    let out = if res.ok == 0 {
                        None
                    } else {
                        self.goose.loading_dir = Some(Direction::Forward);
                        self.resolve(res.id)
                    };
                    let done = res.ok == 0 || out.is_some();
                    if done && self.mirror() {
                        return out;
                    }
                    self.goose.use_rust = true;
                }
                None => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.finished())
    }

    /// Playback stopped on its own (the stream failed mid-song). The song is not filed.
    pub fn stopped(&mut self) {
        #[cfg(feature = "goose-playlist")]
        if self.goose_active() && !self.diverged() {
            match goose_ffi::stopped(self.goose.handle) {
                Some(()) if self.mirror() => return,
                _ => self.goose.use_rust = true,
            }
        }
        self.run_rust(|rust| rust.stopped());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> SongHit {
        SongHit {
            video_id: id.to_owned(),
            title: id.to_owned(),
            artists: Vec::new(),
            album: None,
            duration: None,
            thumbnail: None,
            artist_id: None,
            album_id: None,
            artist_ids: Vec::new(),
        }
    }

    fn ids(songs: &VecDeque<SongHit>) -> Vec<&str> {
        songs.iter().map(|hit| hit.video_id.as_str()).collect()
    }

    /// Play a list of songs starting at `a`, and let it start: the usual opening.
    fn playing(list: &[&str]) -> Playlist {
        let results: Vec<SongHit> = list.iter().map(|id| song(id)).collect();
        let mut playlist = Playlist::default();
        let first = playlist.play_from(&results, 0).expect("first song");
        assert!(playlist.started(&first.video_id).is_some());
        playlist
    }

    fn load(playlist: &mut Playlist, hit: Option<SongHit>) {
        let hit = hit.expect("a song to load");
        assert!(playlist.started(&hit.video_id).is_some());
    }

    #[test]
    fn next_files_the_song_that_was_playing() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["c"]);
    }

    #[test]
    fn back_goes_to_the_previous_song_and_next_returns_to_the_one_left() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);

        let hit = playlist.back(false);
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(playlist.history.is_empty());
        assert_eq!(ids(&playlist.queue), ["b", "c"]);

        let hit = playlist.next();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["c"]);
    }

    #[test]
    fn back_restarts_when_the_song_is_past_its_start() {
        let mut playlist = playing(&["a", "b"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        assert!(playlist.back(true).is_none());
        assert!(!playlist.is_loading());
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
    }

    #[test]
    fn back_with_no_history_restarts() {
        let mut playlist = playing(&["a", "b"]);
        assert!(playlist.back(false).is_none());
        assert!(!playlist.is_loading());
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert_eq!(ids(&playlist.queue), ["b"]);
    }

    #[test]
    fn a_playlist_pick_files_the_current_song_too() {
        let results: Vec<SongHit> = ["a", "b", "c", "d"].iter().map(|id| song(id)).collect();
        let mut playlist = playing(&["a"]);
        let hit = playlist.play_from(&results, 2).expect("c");
        load(&mut playlist, Some(hit));
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["d"]);
    }

    #[test]
    fn skipping_a_queue_entry_drops_the_ones_before_it() {
        let mut playlist = playing(&["a", "b", "c", "d"]);
        let hit = playlist.skip_to(1);
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(ids(&playlist.queue), ["d"]);
    }

    #[test]
    fn next_while_loading_skips_the_loading_song() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        assert_eq!(hit.map(|hit| hit.video_id), Some("b".to_owned()));
        let hit = playlist.next();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "c");
        assert_eq!(ids(&playlist.history), ["a"]);
        assert!(playlist.queue.is_empty());
    }

    #[test]
    fn back_while_loading_forward_returns_the_pending_song_to_the_queue() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        // `c` is loading forward: it has left the queue but has not started.
        let hit = playlist.next();
        assert_eq!(hit.map(|hit| hit.video_id), Some("c".to_owned()));
        // Going back takes over: `c` returns to the queue and `a` loads from the history.
        let hit = playlist.back(false);
        assert_eq!(hit.map(|hit| hit.video_id), Some("a".to_owned()));
        assert_eq!(ids(&playlist.queue), ["c"]);
        load(&mut playlist, Some(song("a")));
        // `b`, which was playing, goes to the front of the queue so Next returns to it.
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert_eq!(ids(&playlist.queue), ["b", "c"]);
        assert!(playlist.history.is_empty());
    }

    #[test]
    fn repeated_back_while_loading_asks_for_the_same_song_again() {
        let mut playlist = playing(&["a", "b", "c"]);
        let hit = playlist.next();
        load(&mut playlist, hit);
        let hit = playlist.next();
        load(&mut playlist, hit);
        // History is a and b, c is playing. Back asks for b.
        let hit = playlist.back(false);
        assert_eq!(hit.map(|hit| hit.video_id), Some("b".to_owned()));
        // Back again before b has started: b returns to the history and is asked for again,
        // so the same song is loaded and nothing is lost.
        let hit = playlist.back(false);
        assert_eq!(hit.map(|hit| hit.video_id), Some("b".to_owned()));
        assert_eq!(ids(&playlist.history), ["a"]);
        assert_eq!(playlist.loading_id(), Some("b"));
    }

    #[test]
    fn a_reply_for_a_superseded_load_is_ignored() {
        let mut playlist = playing(&["a", "b", "c"]);
        let _ = playlist.next(); // `b` loading
        let _ = playlist.next(); // `c` loading, `b` skipped
        assert!(playlist.started("b").is_none());
        assert!(!playlist.load_failed("b"));
        assert_eq!(playlist.loading_id(), Some("c"));
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
    }

    #[test]
    fn a_failed_load_is_dropped_and_not_filed() {
        let mut playlist = playing(&["a", "b", "c"]);
        let _ = playlist.next(); // `b` loading
        assert!(playlist.load_failed("b"));
        assert!(!playlist.is_loading());
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(playlist.history.is_empty());
        assert_eq!(ids(&playlist.queue), ["c"]);
    }

    #[test]
    fn moving_a_queue_entry_reorders_the_queue_and_keeps_the_rest() {
        let mut playlist = playing(&["a", "b", "c", "d"]);
        playlist.move_queued(0, 2);
        assert_eq!(ids(&playlist.queue), ["c", "d", "b"]);
        playlist.move_queued(2, 0);
        assert_eq!(ids(&playlist.queue), ["b", "c", "d"]);
        // Out of range, or no move: nothing changes.
        playlist.move_queued(0, 9);
        playlist.move_queued(1, 1);
        assert_eq!(ids(&playlist.queue), ["b", "c", "d"]);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
    }

    #[test]
    fn enqueueing_appends_and_leaves_the_playing_song_alone() {
        let mut playlist = playing(&["a", "b"]);
        playlist.enqueue(song("c"));
        assert_eq!(ids(&playlist.queue), ["b", "c"]);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(!playlist.is_loading());
    }

    #[test]
    fn removing_a_queue_entry_leaves_the_playing_song_alone() {
        let mut playlist = playing(&["a", "b", "c"]);
        let removed = playlist.remove_queued(0).expect("b");
        assert_eq!(removed.video_id, "b");
        assert_eq!(ids(&playlist.queue), ["c"]);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
        assert!(playlist.history.is_empty());
        assert!(playlist.remove_queued(5).is_none());
    }

    #[test]
    fn finishing_with_an_empty_queue_files_the_song_and_stops() {
        let mut playlist = playing(&["a"]);
        assert!(playlist.finished().is_none());
        assert!(playlist.current.is_none());
        assert_eq!(ids(&playlist.history), ["a"]);
        // Back can still reach it.
        let hit = playlist.back(false);
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "a");
    }

    #[test]
    fn playing_one_search_result_leaves_the_queue_alone() {
        let mut playlist = playing(&["a", "b"]);
        playlist.enqueue(song("q"));
        let hit = playlist.play_one(song("s"));
        assert!(playlist.started(&hit.video_id).is_some());
        assert_eq!(ids(&playlist.queue), ["b", "q"]);
    }

    #[test]
    fn finishing_moves_on_to_the_queue() {
        let mut playlist = playing(&["a", "b"]);
        let hit = playlist.finished();
        load(&mut playlist, hit);
        assert_eq!(playlist.current.as_ref().unwrap().video_id, "b");
        assert_eq!(ids(&playlist.history), ["a"]);
    }

    #[test]
    fn a_failure_mid_song_does_not_file_it() {
        let mut playlist = playing(&["a", "b"]);
        playlist.stopped();
        assert!(playlist.current.is_none());
        assert!(playlist.history.is_empty());
    }

    #[test]
    fn history_is_capped() {
        let list: Vec<String> = (0..HISTORY_LIMIT + 5).map(|i| format!("s{i}")).collect();
        let refs: Vec<&str> = list.iter().map(String::as_str).collect();
        let mut playlist = playing(&refs[..1]);
        for id in &refs[1..] {
            playlist.queue.push_back(song(id));
        }
        for _ in 1..refs.len() {
            let hit = playlist.next();
            load(&mut playlist, hit);
        }
        // 104 songs were filed; the oldest four fell off.
        assert_eq!(playlist.history.len(), HISTORY_LIMIT);
        assert_eq!(playlist.history.front().unwrap().video_id, "s4");
    }
}
