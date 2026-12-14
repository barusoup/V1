// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Goose port of crates/yt-lyrics/src/model.rs (pure timing core only).
//
// Representation differences from Rust, forced by Goose layout rules and
// recorded here rather than hidden:
//
//  * Rust `Body` is an adjacently tagged enum (Synced(Vec<TimedLine>) /
//    Plain(Vec<String>) / Instrumental). Goose cannot hold two resizable
//    arrays in one ordinary struct, so `Lyrics` is a struct with a
//    `BodyKind` tag enum plus ONE lines slice. Plain lines live in that
//    same slice with time_ms == 0 and only their text read, so the slice
//    is the synced lines for Synced and the text lines for Plain.
//    `lyrics_plain` therefore takes TimedLine values (time ignored)
//    where Rust takes Vec<String>.
//  * Rust `TimedLine.text` is an unbounded String. A Goose struct holding
//    a variable-size `u8[]` cannot be an array element that callers can
//    index or sort (spec 3.3), so text is a fixed `u8[..2048]` buffer
//    plus `text_len`. Text longer than TEXT_CAP bytes is truncated when
//    a line is built (a truncation could split a multi-byte code point
//    at the cap; real lyric lines are far below it). This is the one
//    place this port is not byte-identical to Rust for oversized input.
//  * `time_ms` stays u64 exactly as in Rust (no end_ms field exists in
//    Rust; a line's end is the next line's start, see active_line).
//  * Option<T> returns are (value, ok) pairs, false = None (the port
//    convention from range.goose). Option<f64> on Query is a
//    has_duration flag beside the value; Option<String> album likewise.
//  * Rust `str::trim` / `trim_end` (Unicode White_Space) are reimplemented
//    on code points below, because Goose std trim is ASCII-only. It is
//    the same helper set as range.goose's.

import std;
import math;

// Bytes of stored text per line. See the header note on truncation.
let TEXT_CAP = 2048;

// Where a lyric came from. Mirrors Rust Source (model.rs:11-14).
enum Source {
    Boidu,
    Lrclib,
}

// Attribution the UI shows (model.rs:17-22).
fn source_name(s: Source) -> const u8[:] {
    match s {
        Boidu => "Boidu",
        Lrclib => "LRCLIB",
    }
}

// One line of synced lyrics. Empty text is a pause (model.rs:27-30).
struct TimedLine {
    time_ms:  u64,
    text_len: i64,
    text:     u8[..2048],
}

// The shape of a lyric (model.rs:36-43), as a tag beside the lines slice.
enum BodyKind {
    Synced,
    Plain,
    Instrumental,
}

// A lyric and where it came from (model.rs:47-50).
struct Lyrics {
    source: Source,
    kind:   BodyKind,
    lines:  TimedLine[>..],
}

// What is known about a track (model.rs:117-125). Album/duration Options
// become has_album/has_duration flags beside the values.
struct Query {
    video_id:      u8[],
    title:         u8[],
    artist:        u8[],
    has_album:     bool,
    album:         u8[],
    has_duration:  bool,
    duration_secs: f64,
}

// ---- shared byte helpers (mirroring range.goose) --------------------------

// Decode one UTF-8 code point at s[i..]. Returns (code point, byte length).
// Invalid or truncated sequences decode as the single raw byte.
fn decode_cp(s: const u8[:], i: i64) -> u64, i64 {
    let b0: u64 = s[i];
    if b0 < 0x80 { return b0, 1; }
    var n:      i64 = 0;
    var cp:     u64 = 0;
    var min_cp: u64 = 0;
    if b0 >= 0xC2 && b0 <= 0xDF { n = 2; cp = b0 & 0x1F; min_cp = 0x80; }
    else if b0 >= 0xE0 && b0 <= 0xEF { n = 3; cp = b0 & 0x0F; min_cp = 0x800; }
    else if b0 >= 0xF0 && b0 <= 0xF4 { n = 4; cp = b0 & 0x07; min_cp = 0x10000; }
    else { return b0, 1; }
    if i + n > s.len { return b0, 1; }
    var k: i64 = 1;
    while k < n {
        let bx: u64 = s[i + k];
        if bx < 0x80 || bx > 0xBF { return b0, 1; }
        cp = (cp << 6) | (bx & 0x3F);
        k += 1;
    }
    if cp < min_cp || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF) { return b0, 1; }
    return cp, n;
}

// Rust char::is_whitespace (the Unicode White_Space property).
fn is_rust_space(cp: u64) -> bool {
    if cp >= 0x09 && cp <= 0x0D { return true; }
    if cp == 0x20 || cp == 0x85 || cp == 0xA0 || cp == 0x1680 { return true; }
    if cp >= 0x2000 && cp <= 0x200A { return true; }
    if cp == 0x2028 || cp == 0x2029 || cp == 0x202F { return true; }
    return cp == 0x205F || cp == 0x3000;
}

// Rust str::trim (both ends, Unicode whitespace).
fn trim_bytes(s: const u8[:]) -> const u8[:] {
    var lo: i64 = 0;
    while lo < s.len {
        let cp, n = decode_cp(s, lo);
        if !is_rust_space(cp) { break; }
        lo += n;
    }
    var hi: i64 = lo;
    var i:  i64 = lo;
    while i < s.len {
        let cp, n = decode_cp(s, i);
        i += n;
        if !is_rust_space(cp) { hi = i; }
    }
    return s[lo..hi];
}

fn trim_start_bytes(s: const u8[:]) -> const u8[:] {
    var lo: i64 = 0;
    while lo < s.len {
        let cp, n = decode_cp(s, lo);
        if !is_rust_space(cp) { break; }
        lo += n;
    }
    return s[lo..];
}

fn trim_end_bytes(s: const u8[:]) -> const u8[:] {
    var hi: i64 = 0;
    var i:  i64 = 0;
    while i < s.len {
        let cp, n = decode_cp(s, i);
        i += n;
        if !is_rust_space(cp) { hi = i; }
    }
    return s[..hi];
}

// True when every code point is Rust whitespace (Rust `text.trim().is_empty()`).
fn is_blank_text(s: const u8[:]) -> bool {
    var i: i64 = 0;
    while i < s.len {
        let cp, n = decode_cp(s, i);
        if !is_rust_space(cp) { return false; }
        i += n;
    }
    return true;
}

// Rust str::parse::<u64>: optional leading '+', ASCII digits, whole
// string, no overflow.
fn parse_u64_rust(s: const u8[:]) -> u64, bool {
    var i: i64 = 0;
    if s.len > 0 && s[0] == '+' { i = 1; }
    if i >= s.len { return 0, false; }
    let max: u64 = 18446744073709551615;
    var v: u64 = 0;
    while i < s.len {
        let c: u64 = s[i];
        let d: u64 = c - 48;
        if d > 9 { return 0, false; }
        if v > (max - d) / 10 { return 0, false; }
        v = v * 10 + d;
        i += 1;
    }
    return v, true;
}

// Rust str::parse::<i64>: optional '+' or '-', ASCII digits, whole string,
// no overflow. Used for the LRC [offset:] tag.
fn parse_i64_rust(s: const u8[:]) -> i64, bool {
    var i: i64 = 0;
    var neg = false;
    if s.len > 0 && (s[0] == '+' || s[0] == '-') {
        neg = s[0] == '-';
        i = 1;
    }
    if i >= s.len { return 0, false; }
    let limit_pos: u64 = 9223372036854775807;
    let limit_neg: u64 = 9223372036854775808;
    let limit:     u64 = if neg { limit_neg } else { limit_pos };
    var v: u64 = 0;
    while i < s.len {
        let c: u64 = s[i];
        let d: u64 = c - 48;
        if d > 9 { return 0, false; }
        if v > (limit - d) / 10 { return 0, false; }
        v = v * 10 + d;
        i += 1;
    }
    if neg {
        if v == limit_neg { return -9223372036854775808, true; }
        return -(v as! i64), true;
    }
    return v as! i64, true;
}

// First index of byte b in s, or -1.
fn find_byte(s: const u8[:], b: u8) -> i64 {
    var i: i64 = 0;
    while i < s.len {
        if s[i] == b { return i; }
        i += 1;
    }
    return -1;
}

// True when s starts with prefix p.
fn starts_with_bytes(s: const u8[:], p: const u8[:]) -> bool {
    if p.len > s.len { return false; }
    var i: i64 = 0;
    while i < p.len {
        if s[i] != p[i] { return false; }
        i += 1;
    }
    return true;
}

// ---- TimedLine construction ------------------------------------------------

// Build a TimedLine from a text slice, truncating at TEXT_CAP bytes
// (see the header note). Rust `TimedLine { time_ms, text: text.into() }`.
fn timed_line(time_ms: u64, text: const u8[:]) -> TimedLine {
    var buf: u8[..2048] = [];
    buf.resize(2048, 0);
    var n: i64 = text.len;
    if n > TEXT_CAP { n = TEXT_CAP; }
    var i: i64 = 0;
    while i < n {
        buf[i] = text[i];
        i++;
    }
    return TimedLine { time_ms: time_ms, text_len: n, text: buf };
}

// The stored text of a line, as a slice of the line's own buffer.
fn line_text(ln: TimedLine&) -> const u8[:] {
    return ln.text[..ln.text_len];
}

// True when the line's stored text is all whitespace (Rust trim().is_empty()).
fn line_is_blank(ln: TimedLine&) -> bool {
    return is_blank_text(line_text(ln));
}

// ---- Lyrics constructors and queries (model.rs:52-103) ---------------------

fn empty_lyrics(source: Source, kind: BodyKind) -> Lyrics {
    var lines: TimedLine[>..] = [];
    return Lyrics { source: source, kind: kind, lines: lines };
}

// model.rs:53-55.
fn lyrics_is_synced(l: Lyrics&) -> bool {
    return l.kind == BodyKind.Synced;
}

// model.rs:58-60: synced words, or an instrumental verdict, settle it.
fn lyrics_settles(l: Lyrics&) -> bool {
    return l.kind == BodyKind.Synced || l.kind == BodyKind.Instrumental;
}

// model.rs:62-67.
fn lyrics_instrumental(source: Source) -> Lyrics {
    return empty_lyrics(source, BodyKind.Instrumental);
}

// model.rs:92-103. `lines` carries the text (time_ms ignored, stored 0).
// ok=false is Rust's None: nothing left after dropping outer blank lines.
fn lyrics_plain(source: Source, lines: TimedLine[>..]) -> Lyrics, bool {
    // trim_end every line (model.rs:93).
    var i: i64 = 0;
    while i < lines.len {
        let t = trim_end_bytes(line_text(lines[i]));
        lines[i] = timed_line(0, t);
        i++;
    }
    // Drop trailing blank lines (model.rs:94-96).
    var end: i64 = lines.len;
    while end > 0 && line_is_blank(lines[end - 1]) {
        end--;
    }
    // First non-blank line (model.rs:97); none means None overall.
    var start: i64 = 0;
    var found = false;
    while start < end {
        if !line_is_blank(lines[start]) {
            found = true;
            break;
        }
        start++;
    }
    if !found { return empty_lyrics(source, BodyKind.Plain), false; }
    var out: TimedLine[>..] = [];
    out.append(lines[start..end]);
    return Lyrics { source: source, kind: BodyKind.Plain, lines: out }, true;
}

// model.rs:74-88. ok=false is Rust's None (no text at all). Lines whose
// sung text is all at one moment become plain, via lyrics_plain.
fn lyrics_synced(source: Source, lines: TimedLine[>..]) -> Lyrics, bool {
    // None when every line's text is blank (model.rs:75-77).
    var any_text = false;
    for ln in lines {
        if !line_is_blank(ln) { any_text = true; }
    }
    if !any_text { return empty_lyrics(source, BodyKind.Synced), false; }
    // Sort by time_ms (model.rs:78). Rust sort_by_key is stable; the std
    // stable_sort matches, including equal-time order.
    stable_sort(lines) { a, b => a.time_ms < b.time_ms };
    // First sung (non-blank) line's time (model.rs:79-81).
    var first_time: u64 = 0;
    var have_first = false;
    var all_same = true;
    for ln in lines {
        if !line_is_blank(ln) {
            if !have_first {
                first_time = ln.time_ms;
                have_first = true;
            } else if ln.time_ms != first_time {
                all_same = false;
            }
        }
    }
    if all_same {
        // One moment only: untimed text stamped 0, shown plain (model.rs:82).
        return lyrics_plain(source, copy(lines));
    }
    return Lyrics { source: source, kind: BodyKind.Synced, lines: lines }, true;
}

// model.rs:108-112: the last line that has started. -1 is Rust's None
// (before the first line, or no lines). `lines` must be sorted by time.
fn active_line(lines: TimedLine[:], position_ms: u64) -> i64 {
    // partition_point(|line| line.time_ms <= position_ms), minus one.
    var lo: i64 = 0;
    var hi: i64 = lines.len;
    while lo < hi {
        let mid: i64 = lo + (hi - lo) / 2;
        if lines[mid].time_ms <= position_ms {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    return lo - 1;
}

// model.rs:129-131: the track length, when known and usable.
// ok=false is Rust's None.
fn query_length(q: Query&) -> f64, bool {
    if q.has_duration && is_finite(q.duration_secs) && q.duration_secs > 0.0 {
        return q.duration_secs, true;
    }
    return 0.0, false;
}

// ---- C export surface: paper design only (report, not built) --------------
// A root struct cannot cross C, so Goose keeps a table of root Lyrics
// owners and hands the shell an index handle (slot 0 = invalid), called
// only from the goose_init/goose_call thread. Flat scalars only:
//
//   root struct LyricsState { has: bool = false, ly: Lyrics }
//   var table: LyricsState&[>..] = [];
//
//   i64 v1ly_new()                                   -> handle, 0 on failure
//   void v1ly_free(i64 h)                            -> drop handle
//   i64 v1ly_load_lrc(i64 h, const u8* p, i64 n, i64 source) -> has 1/0
//        source: 0 = Boidu, 1 = Lrclib (model.rs:11-14 order)
//   i64 v1ly_load_ttml(i64 h, const u8* p, i64 n, i64 source)
//        -> 1 has lyrics, 0 parsed but no lyrics, -1 malformed XML
//   i64 v1ly_kind(i64 h)   -> 0 none, 1 synced, 2 plain, 3 instrumental
//   i64 v1ly_settles(i64 h) -> 1/0
//   i64 v1ly_count(i64 h)  -> line count (synced or plain), 0 if none
//   i64 v1ly_line_time(i64 h, i64 idx, u64* out_ms) -> ok 1/0
//   i64 v1ly_line_text_len(i64 h, i64 idx) -> bytes, -1 if idx invalid
//   i64 v1ly_line_text(i64 h, i64 idx, u8* buf, i64 cap) -> bytes copied
//        (truncated to cap; never NUL-terminated by Goose)
//   i64 v1ly_active_line(i64 h, u64 position_ms, u64* out_idx) -> ok 1/0
//        -1 semantics become ok=0 (before first line / not synced)
//   i64 v1ly_source(i64 h) -> 0 Boidu, 1 Lrclib, -1 none

fn main() {}
