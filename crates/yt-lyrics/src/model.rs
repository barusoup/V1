// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! What a lookup gives back, whichever provider answered, and what it is asked for.

use serde::{Deserialize, Serialize};

/// Where a lyric came from. [`Source::name`] is the attribution the UI shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Boidu,
    Lrclib,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Boidu => "Boidu",
            Source::Lrclib => "LRCLIB",
        }
    }
}

/// One line of synced lyrics. An empty `text` is a pause, such as an instrumental break.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimedLine {
    pub time_ms: u64,
    pub text: String,
}

/// The shape of a lyric. Each variant is drawn differently, so the UI matches on this.
// Adjacent tagging: internally tagged enums cannot hold a sequence, and both text variants do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "lines", rename_all = "lowercase")]
pub enum Body {
    /// Sorted by `time_ms`. The panel follows the line the playhead is in.
    Synced(Vec<TimedLine>),
    /// Untimed, top to bottom. A blank entry is a stanza break.
    Plain(Vec<String>),
    /// The song has no words. That is an answer, not a missing lyric.
    Instrumental,
}

/// Goose-backed queries (feature `goose-lyrics`).
///
/// The Goose DLL's exports may only be called from the thread that ran
/// `goose_init`, so every call is funnelled through one dedicated
/// thread that owns the runtime for the life of the process. If that
/// thread ever dies, callers fall back to the pure-Rust logic, which
/// stays the reference the Goose port is tested against.
#[cfg(feature = "goose-lyrics")]
mod goose_ffi {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    #[repr(C)]
    struct SlU8 {
        data: *const u8,
        len: i64,
    }

    #[repr(C)]
    struct SlU64 {
        data: *const u64,
        len: i64,
    }

    // Signatures mirror native/build/v1lyrics.h.
    //
    // Loaded at runtime, not linked: every Goose DLL exports
    // `goose_init`, and an MSVC import library would bind all such
    // references in one binary to the first DLL defining it.
    #[allow(dead_code)]
    struct Native {
        init: unsafe extern "C" fn(c_int, *mut *mut c_char),
        v1ly_new: unsafe extern "C" fn() -> i64,
        v1ly_free: unsafe extern "C" fn(i64),
        v1ly_load_lrc: unsafe extern "C" fn(i64, SlU8, i64) -> i64,
        v1ly_load_ttml: unsafe extern "C" fn(i64, SlU8, i64) -> i64,
        v1ly_load_lines: unsafe extern "C" fn(i64, SlU64, SlU64, SlU8, i64, i64) -> i64,
        v1ly_kind: unsafe extern "C" fn(i64) -> i64,
        v1ly_settles: unsafe extern "C" fn(i64) -> i64,
        v1ly_count: unsafe extern "C" fn(i64) -> i64,
        v1ly_line_time: unsafe extern "C" fn(i64, i64, *mut u64) -> i64,
        v1ly_line_text_len: unsafe extern "C" fn(i64, i64) -> i64,
        v1ly_line_text: unsafe extern "C" fn(i64, i64, SlU8, i64) -> i64,
        v1ly_active_line: unsafe extern "C" fn(i64, u64, *mut u64) -> i64,
        v1ly_source: unsafe extern "C" fn(i64) -> i64,
    }

    extern "system" {
        fn LoadLibraryW(filename: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    fn load() -> Option<Native> {
        // Safety: `dll_name` is NUL-terminated UTF-16 for LoadLibraryW
        // and each symbol name is a NUL-terminated string literal for
        // GetProcAddress; each resolved symbol is transmuted to the
        // header's exact function type, and any missing symbol (or a
        // missing DLL) yields `None` so callers keep the Rust path.
        unsafe {
            let dll_name: Vec<u16> = "v1lyrics.dll\0".encode_utf16().collect();
            let module = LoadLibraryW(dll_name.as_ptr());
            if module.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:expr) => {{
                    let name = concat!($name, "\0");
                    let ptr = GetProcAddress(module, name.as_ptr() as *const c_char);
                    if ptr.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, _>(ptr)
                }};
            }
            Some(Native {
                init: sym!("goose_init"),
                v1ly_new: sym!("v1ly_new"),
                v1ly_free: sym!("v1ly_free"),
                v1ly_load_lrc: sym!("v1ly_load_lrc"),
                v1ly_load_ttml: sym!("v1ly_load_ttml"),
                v1ly_load_lines: sym!("v1ly_load_lines"),
                v1ly_kind: sym!("v1ly_kind"),
                v1ly_settles: sym!("v1ly_settles"),
                v1ly_count: sym!("v1ly_count"),
                v1ly_line_time: sym!("v1ly_line_time"),
                v1ly_line_text_len: sym!("v1ly_line_text_len"),
                v1ly_line_text: sym!("v1ly_line_text"),
                v1ly_active_line: sym!("v1ly_active_line"),
                v1ly_source: sym!("v1ly_source"),
            })
        }
    }

    type Job = Box<dyn FnOnce(&Native) + Send>;
    static TX: OnceLock<Sender<Job>> = OnceLock::new();

    fn tx() -> Sender<Job> {
        TX.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            thread::spawn(move || {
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
        tx().send(Box::new(move |native: &Native| {
            let _ = reply_tx.send(f(native));
        }))
        .ok()?;
        reply_rx.recv().ok()
    }

    fn sl8(bytes: &[u8]) -> SlU8 {
        SlU8 {
            data: bytes.as_ptr(),
            len: bytes.len() as i64,
        }
    }

    fn sl64(values: &[u64]) -> SlU64 {
        SlU64 {
            data: values.as_ptr(),
            len: values.len() as i64,
        }
    }

    /// New handle loaded from already-parsed lines, kept only when
    /// Goose agrees on kind, count and source. `None` on disagreement
    /// or when the Goose thread is gone; the caller keeps the Rust path.
    pub fn load_lines_checked(
        times: Vec<u64>,
        text_lens: Vec<u64>,
        texts: Vec<u8>,
        source: i64,
        kind: i64,
        expected_count: i64,
    ) -> Option<i64> {
        call(move |n| {
            // Safety: every slice outlives the call; inputs are read-only.
            unsafe {
                let h = (n.v1ly_new)();
                if h == 0 {
                    return None;
                }
                let ok = (n.v1ly_load_lines)(
                    h,
                    sl64(&times),
                    sl64(&text_lens),
                    sl8(&texts),
                    source,
                    kind,
                ) == 1
                    && (n.v1ly_kind)(h) == kind
                    && (n.v1ly_count)(h) == expected_count
                    && (n.v1ly_source)(h) == source;
                if ok { Some(h) } else { (n.v1ly_free)(h); None }
            }
        })
        .flatten()
    }

    /// New handle loaded from raw LRC or TTML text, kept only when
    /// Goose agrees on kind, count and source with the Rust parse.
    pub fn load_source_checked(
        data: Vec<u8>,
        is_ttml: bool,
        source: i64,
        expected_kind: i64,
        expected_count: i64,
    ) -> Option<i64> {
        call(move |n| {
            // Safety: data outlives the call; the slice is read-only.
            unsafe {
                let h = (n.v1ly_new)();
                if h == 0 {
                    return None;
                }
                let loaded = if is_ttml {
                    (n.v1ly_load_ttml)(h, sl8(&data), source)
                } else {
                    (n.v1ly_load_lrc)(h, sl8(&data), source)
                };
                let ok = loaded == 1
                    && (n.v1ly_kind)(h) == expected_kind
                    && (n.v1ly_count)(h) == expected_count
                    && (n.v1ly_source)(h) == source;
                if ok { Some(h) } else { (n.v1ly_free)(h); None }
            }
        })
        .flatten()
    }

    /// Synchronous, so a freed slot is really free before `v1ly_new`
    /// can recycle it in a later job.
    pub fn free_handle(h: i64) {
        let _ = call(move |n| {
            // Safety: h came from v1ly_new; callers free each handle once.
            unsafe { (n.v1ly_free)(h) }
        });
    }

    pub fn settles(h: i64) -> Option<bool> {
        call(move |n| {
            // Safety: plain scalars, no pointers.
            unsafe { (n.v1ly_settles)(h) == 1 }
        })
    }

    /// Outer `None` is a dead Goose thread; inner `None` is "no line
    /// has started yet" (or the body is not synced).
    pub fn active_line(h: i64, position_ms: u64) -> Option<Option<usize>> {
        call(move |n| {
            let mut out: u64 = 0;
            // Safety: out is a valid, aligned u64 owned by this job.
            let ok = unsafe { (n.v1ly_active_line)(h, position_ms, &mut out) } == 1;
            if ok { Some(out as usize) } else { None }
        })
    }
}

/// Largest line text, in bytes, the Goose side stores (model.goose
/// `TEXT_CAP`). Longer lines keep the handle `None` and stay Rust-side.
#[cfg(feature = "goose-lyrics")]
const GOOSE_TEXT_CAP: usize = 2048;

/// A lyric and where it came from.
#[derive(Debug, Serialize, Deserialize)]
pub struct Lyrics {
    pub source: Source,
    pub body: Body,
    /// Goose handle behind the `goose-lyrics` feature. Never part of
    /// equality or the serialized form; `None` means the Rust path.
    #[cfg(feature = "goose-lyrics")]
    #[serde(skip)]
    pub(crate) goose: Option<i64>,
}

// Manual impls so the handle never affects equality, and so cloning
// under the feature builds a fresh Goose handle (never a shared one
// that two owners would both free).
impl Clone for Lyrics {
    fn clone(&self) -> Self {
#[allow(unused_mut)]
        let mut out = Lyrics::bare(self.source, self.body.clone());
        #[cfg(feature = "goose-lyrics")]
        out.attach_from_body();
        out
    }
}

impl PartialEq for Lyrics {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source && self.body == other.body
    }
}

impl Eq for Lyrics {}

#[cfg(feature = "goose-lyrics")]
impl Drop for Lyrics {
    fn drop(&mut self) {
        if let Some(h) = self.goose.take() {
            goose_ffi::free_handle(h);
        }
    }
}

impl Lyrics {
    /// A lyric with no Goose handle yet. Constructors attach one.
    #[cfg(feature = "goose-lyrics")]
    fn bare(source: Source, body: Body) -> Lyrics {
        Lyrics {
            source,
            body,
            goose: None,
        }
    }

    #[cfg(not(feature = "goose-lyrics"))]
    fn bare(source: Source, body: Body) -> Lyrics {
        Lyrics { source, body }
    }

    pub fn is_synced(&self) -> bool {
        matches!(self.body, Body::Synced(_))
    }

    /// A result that no lower-priority provider can beat: synced words, or an instrumental verdict.
    pub fn settles(&self) -> bool {
        #[cfg(feature = "goose-lyrics")]
        if let Some(h) = self.goose {
            if let Some(settles) = goose_ffi::settles(h) {
                return settles;
            }
        }
        self.settles_rust()
    }

    fn settles_rust(&self) -> bool {
        matches!(self.body, Body::Synced(_) | Body::Instrumental)
    }

    /// The line the playhead is in: the last one that has started. `None` before the first line.
    pub fn active_line(&self, position_ms: u64) -> Option<usize> {
        #[cfg(feature = "goose-lyrics")]
        if let Some(h) = self.goose {
            if let Some(active) = goose_ffi::active_line(h, position_ms) {
                return active;
            }
        }
        self.active_line_rust(position_ms)
    }

    fn active_line_rust(&self, position_ms: u64) -> Option<usize> {
        match &self.body {
            Body::Synced(lines) => active_line(lines, position_ms),
            _ => None,
        }
    }

    /// The C kind code for this body (1 synced, 2 plain, 3 instrumental).
    #[cfg(feature = "goose-lyrics")]
    fn kind_code(&self) -> i64 {
        match self.body {
            Body::Synced(_) => 1,
            Body::Plain(_) => 2,
            Body::Instrumental => 3,
        }
    }

    #[cfg(feature = "goose-lyrics")]
    fn line_count(&self) -> i64 {
        match &self.body {
            Body::Synced(lines) => lines.len() as i64,
            Body::Plain(lines) => lines.len() as i64,
            Body::Instrumental => 0,
        }
    }

    /// True when any stored line text exceeds the Goose cap, so the
    /// Goose side would truncate it. Such lyrics stay Rust-side.
    #[cfg(feature = "goose-lyrics")]
    fn any_oversized(&self) -> bool {
        match &self.body {
            Body::Synced(lines) => lines.iter().any(|l| l.text.len() > GOOSE_TEXT_CAP),
            Body::Plain(lines) => lines.iter().any(|l| l.len() > GOOSE_TEXT_CAP),
            Body::Instrumental => false,
        }
    }

    /// Give this lyric a Goose handle loaded from its own lines.
    /// No-op when it already has one, when a line is oversized, or
    /// when Goose disagrees with the Rust body.
    #[cfg(feature = "goose-lyrics")]
    fn attach_from_body(&mut self) {
        if self.goose.is_some() || self.any_oversized() {
            return;
        }
        let mut times: Vec<u64> = Vec::new();
        let mut text_lens: Vec<u64> = Vec::new();
        let mut texts: Vec<u8> = Vec::new();
        match &self.body {
            Body::Synced(lines) => {
                for line in lines {
                    times.push(line.time_ms);
                    text_lens.push(line.text.len() as u64);
                    texts.extend_from_slice(line.text.as_bytes());
                }
            }
            Body::Plain(lines) => {
                for line in lines {
                    times.push(0);
                    text_lens.push(line.len() as u64);
                    texts.extend_from_slice(line.as_bytes());
                }
            }
            Body::Instrumental => {}
        }
        self.goose = goose_ffi::load_lines_checked(
            times,
            text_lens,
            texts,
            match self.source {
                Source::Boidu => 0,
                Source::Lrclib => 1,
            },
            self.kind_code(),
            self.line_count(),
        );
    }

    /// Replace whatever handle the constructors made with one loaded
    /// from the raw source text (`v1ly_load_lrc`/`v1ly_load_ttml`),
    /// so parse-time queries answer from the same text the Rust
    /// parse read. Kept only when Goose agrees with the Rust result
    /// on kind, count and source; on any disagreement the old handle
    /// is freed, `goose` stays `None`, and Rust answers.
    #[cfg(feature = "goose-lyrics")]
    pub(crate) fn attach_from_source(&mut self, raw: &[u8], is_ttml: bool) {
        if let Some(old) = self.goose.take() {
            goose_ffi::free_handle(old);
        }
        if self.any_oversized() {
            return;
        }
        self.goose = goose_ffi::load_source_checked(
            raw.to_vec(),
            is_ttml,
            match self.source {
                Source::Boidu => 0,
                Source::Lrclib => 1,
            },
            self.kind_code(),
            self.line_count(),
        );
    }

    pub fn instrumental(source: Source) -> Lyrics {
#[allow(unused_mut)]
        let mut lyrics = Lyrics::bare(source, Body::Instrumental);
        #[cfg(feature = "goose-lyrics")]
        lyrics.attach_from_body();
        lyrics
    }

    /// Timed lines, sorted. `None` when there is no text at all.
    ///
    /// Lines whose text is all at one moment have no timing to follow, so they become plain. That
    /// happens with untimed text that a provider stamps `0` on every line, and with LRC files that
    /// stamp every line `[00:00.00]`. Shown as synced, the panel would never move.
    pub fn synced(source: Source, mut lines: Vec<TimedLine>) -> Option<Lyrics> {
        if lines.iter().all(|line| line.text.trim().is_empty()) {
            return None;
        }
        lines.sort_by_key(|line| line.time_ms);
        let mut sung = lines.iter().filter(|line| !line.text.trim().is_empty());
        let first = sung.next().map(|line| line.time_ms);
        if sung.all(|line| Some(line.time_ms) == first) {
            return Lyrics::plain(source, lines.into_iter().map(|line| line.text).collect());
        }
#[allow(unused_mut)]
        let mut lyrics = Lyrics::bare(source, Body::Synced(lines));
        #[cfg(feature = "goose-lyrics")]
        lyrics.attach_from_body();
        Some(lyrics)
    }

    /// Untimed text. Leading and trailing blank lines are dropped; blank lines in the middle stay
    /// as stanza breaks. `None` when nothing is left.
    pub fn plain(source: Source, lines: Vec<String>) -> Option<Lyrics> {
        let mut lines: Vec<String> = lines.into_iter().map(|l| l.trim_end().to_owned()).collect();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        let start = lines.iter().position(|l| !l.trim().is_empty())?;
        lines.drain(..start);
#[allow(unused_mut)]
        let mut lyrics = Lyrics::bare(source, Body::Plain(lines));
        #[cfg(feature = "goose-lyrics")]
        lyrics.attach_from_body();
        Some(lyrics)
    }
}

/// The line the playhead is in: the last one that has started. `None` before the first line.
/// `lines` must be sorted by time, which [`Lyrics::synced`] guarantees.
pub fn active_line(lines: &[TimedLine], position_ms: u64) -> Option<usize> {
    lines
        .partition_point(|line| line.time_ms <= position_ms)
        .checked_sub(1)
}

/// What is known about a track. The length is what keeps fuzzy matching honest: without it, a
/// lookup can land on a different cut of the same song, with lyrics seconds off the audio.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// The YouTube video id. Keys the on-disk cache.
    pub video_id: String,
    pub title: String,
    /// The primary artist. Multi-artist strings like "A, B" miss exact matches elsewhere.
    pub artist: String,
    pub album: Option<String>,
    pub duration_secs: Option<f64>,
}

impl Query {
    /// The track length, when it is known and usable.
    pub fn length(&self) -> Option<f64> {
        self.duration_secs.filter(|d| d.is_finite() && *d > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time_ms: u64, text: &str) -> TimedLine {
        TimedLine {
            time_ms,
            text: text.to_owned(),
        }
    }

    #[test]
    fn one_cue_is_plain_not_synced() {
        let lyrics = Lyrics::synced(
            Source::Lrclib,
            vec![line(0, "a"), line(0, "b"), line(0, "c")],
        )
        .unwrap();
        assert_eq!(
            lyrics.body,
            Body::Plain(vec!["a".into(), "b".into(), "c".into()])
        );
    }

    #[test]
    fn synced_sorts_and_keeps_pauses() {
        let lyrics = Lyrics::synced(
            Source::Boidu,
            vec![line(5000, "later"), line(1000, ""), line(2000, "first")],
        )
        .unwrap();
        assert_eq!(
            lyrics.body,
            Body::Synced(vec![
                line(1000, ""),
                line(2000, "first"),
                line(5000, "later")
            ])
        );
    }

    #[test]
    fn no_text_is_no_lyrics() {
        assert!(Lyrics::synced(Source::Boidu, vec![line(1000, "  ")]).is_none());
        assert!(Lyrics::plain(Source::Lrclib, vec!["".into(), " ".into()]).is_none());
    }

    #[test]
    fn plain_trims_outer_blanks_only() {
        let lyrics = Lyrics::plain(
            Source::Lrclib,
            vec![
                "".into(),
                "verse".into(),
                "".into(),
                "chorus".into(),
                "  ".into(),
            ],
        )
        .unwrap();
        assert_eq!(
            lyrics.body,
            Body::Plain(vec!["verse".into(), "".into(), "chorus".into()])
        );
    }

    #[test]
    fn active_line_is_the_last_one_started() {
        let lines = vec![
            line(1000, "a"),
            line(3000, "b"),
            line(3000, "b2"),
            line(9000, "c"),
        ];
        assert_eq!(active_line(&lines, 0), None);
        assert_eq!(active_line(&lines, 999), None);
        assert_eq!(active_line(&lines, 1000), Some(0));
        assert_eq!(active_line(&lines, 3000), Some(2));
        assert_eq!(active_line(&lines, 500_000), Some(3));
    }

    #[test]
    fn length_must_be_positive_and_finite() {
        let mut q = Query {
            video_id: "v".into(),
            title: "t".into(),
            artist: "a".into(),
            album: None,
            duration_secs: Some(0.0),
        };
        assert_eq!(q.length(), None);
        q.duration_secs = Some(f64::NAN);
        assert_eq!(q.length(), None);
        q.duration_secs = Some(215.4);
        assert_eq!(q.length(), Some(215.4));
    }
}
