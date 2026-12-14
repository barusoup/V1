// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// lyrics_c.goose -- the C export surface for the Goose lyrics port
// (model.goose + lrc.goose + ttml.goose). Implements the paper design
// sketched at the end of model.goose, adapted to what compiles under
// docs/reference.md section 24 (export fn: top-level, non-generic,
// explicit types, at most one typed result; no builders, defaults or
// pools at the boundary).
//
// Conventions, and where they differ from the paper sketch:
//
//  * Handles: Goose owns the state; C holds only the i64 index.
//    Slot 0 is the invalid handle and is never reused. Freed slots
//    are recycled by v1ly_new.
//  * Storage shape, forced by Goose layout rules: the paper sketch
//    held a table of root Lyrics owners, but a root owner must be a
//    single local/global declaration and cannot be created per
//    handle, and a resizable struct (Lyrics, whose last field is a
//    growable slice) may never be an array element. So the table
//    holds fixed-size LyricsState values (live/has flags, source
//    and kind codes, and a start/count range), and every line of
//    every handle lives in one flat Goose-owned TimedLine pool;
//    a handle's lines are pool[start .. start+count]. Clearing a
//    handle whose range ends exactly at the pool tail pops that
//    range back off; clearing a non-tail range abandons its pool
//    space until process exit (the pool never shrinks otherwise).
//    The normal one-track-at-a-time shell pattern hits the tail
//    case on every load/free.
//  * A state is `live` from v1ly_new until v1ly_free. `has` says a
//    load succeeded and the range is meaningful. Any load that
//    returns 0 (no lyrics) or -1 (malformed TTML) clears the state,
//    so a failed reload never leaves previous lyrics queryable.
//  * Pointer out-parameters DO cross cleanly (probed before writing
//    this file): a `u64&` export parameter is emitted in the header
//    as a plain `uint64_t *`-style pointer (typedef r_u64), and a
//    mutable `u8[:]` arrives as the usual {data, len} slice struct
//    whose data pointer is the caller's buffer, so writes land in
//    caller memory. v1ly_line_time / v1ly_active_line therefore
//    keep the sketched (h, ..., u64 *out) shape. Out-pointers must
//    be non-NULL; they are written only on a 1 (ok) return.
//  * Const byte inputs use `const u8[:]`, emitted as {data, len}
//    structs (sl_u8): no NUL termination, length is authoritative.
//  * v1ly_line_text copies into the caller's buffer and returns the
//    byte count copied: min(cap, buf.len, stored text length). It
//    returns -1 for an invalid handle or index, matching
//    v1ly_line_text_len. cap <= 0 copies nothing and returns 0.
//    Goose never NUL-terminates; the caller owns termination.
//  * Kind codes: 0 none, 1 synced, 2 plain, 3 instrumental, checked
//    against BodyKind in model.goose (Synced, Plain, Instrumental).
//  * Source codes: 0 Boidu, 1 Lrclib (model.rs order). Any other
//    value is treated as Boidu.
//  * Line text is capped at TEXT_CAP (2048) bytes by the ported
//    model (see model.goose header): longer lines are truncated at
//    parse time, exactly as the Goose port already behaves. This
//    surface does not change that.
//  * Exported functions are not thread-safe (reference section 24):
//    call them only from the thread that called goose_init.
//  * Plain lyrics report time_ms 0 for every line, and
//    v1ly_active_line answers ok=0 unless the body is Synced, per
//    the paper sketch (model.rs active_line is over synced lines).

import std;
import model;
import lrc;
import ttml;

// One handle-table slot: fixed-size, so it may be an element of the
// growable table array. `source`/`kind` are the C codes above and
// are meaningful only while `has` is true.
struct LyricsState {
    live:   bool,
    has:    bool,
    source: i64,
    kind:   i64,
    start:  i64,
    count:  i64,
}

var v1ly_table: LyricsState[>..] = [];
var v1ly_pool:  TimedLine[>..]   = [];

// Guarantee slot 0 exists. Called at the top of every export.
fn v1ly_ensure_table() {
    if v1ly_table.len == 0 {
        // Slot 0: born live=true as a never-valid sentinel; every
        // lookup also requires h >= 1, so it is unreachable.
        v1ly_table.push(LyricsState { live: true, has: false, source: 0, kind: 0, start: 0, count: 0 });
    }
}

// True when h names a live slot (loaded or not). h == 0 never does.
fn v1ly_live(h: i64) -> bool {
    v1ly_ensure_table();
    return h >= 1 && h < v1ly_table.len && v1ly_table[h].live;
}

// True when h names a live slot holding lyrics.
fn v1ly_has(h: i64) -> bool {
    return v1ly_live(h) && v1ly_table[h].has;
}

// True when idx names a stored line of a has-lyrics handle.
fn v1ly_line_ok(h: i64, idx: i64) -> bool {
    return v1ly_has(h) && idx >= 0 && idx < v1ly_table[h].count;
}

// Map the C source code to the ported Source enum.
fn v1ly_source_of(source: i64) -> Source {
    if source == 1 { return Source.Lrclib; }
    return Source.Boidu;
}

// Map the ported BodyKind to the C kind code (0 is reserved for none).
fn v1ly_kind_of(kind: BodyKind) -> i64 {
    return match kind {
        Synced => 1,
        Plain => 2,
        Instrumental => 3,
    };
}

// Clear a live slot's lyrics (the slot stays live and reusable),
// returning its pool range when it sits at the pool tail.
fn v1ly_clear(h: i64) {
    let s = v1ly_table[h];
    if s.has && s.start + s.count == v1ly_pool.len && s.count > 0 {
        v1ly_pool.pop_n(s.count);
    }
    v1ly_table[h] = LyricsState { live: true, has: false, source: 0, kind: 0, start: 0, count: 0 };
}

// Store a successful parse in slot h, replacing any previous lyrics.
fn v1ly_store(h: i64, ly: Lyrics&) {
    v1ly_clear(h);
    let start: i64 = v1ly_pool.len;
    var i: i64 = 0;
    while i < ly.lines.len {
        v1ly_pool.push(ly.lines[i]);
        i++;
    }
    v1ly_table[h] = LyricsState {
        live:   true,
        has:    true,
        source: if ly.source == Source.Lrclib { 1 } else { 0 },
        kind:   v1ly_kind_of(ly.kind),
        start:  start,
        count:  ly.lines.len,
    };
}

export "v1ly_new" fn v1ly_new() -> i64 {
    v1ly_ensure_table();
    // Recycle the first freed slot, if any.
    var i: i64 = 1;
    while i < v1ly_table.len {
        if !v1ly_table[i].live {
            v1ly_table[i] = LyricsState { live: true, has: false, source: 0, kind: 0, start: 0, count: 0 };
            return i;
        }
        i++;
    }
    v1ly_table.push(LyricsState { live: true, has: false, source: 0, kind: 0, start: 0, count: 0 });
    return v1ly_table.len - 1;
}

export "v1ly_free" fn v1ly_free(h: i64) {
    if v1ly_live(h) {
        v1ly_clear(h);
        v1ly_table[h].live = false;
    }
}

// 1 when lyrics were parsed and stored, 0 when there are none (or
// the handle is invalid). A 0 clears any previous lyrics.
export "v1ly_load_lrc" fn v1ly_load_lrc(h: i64, data: const u8[:], source: i64) -> i64 {
    if !v1ly_live(h) { return 0; }
    let ly, ok = lrc_parse(v1ly_source_of(source), data);
    if !ok {
        v1ly_clear(h);
        return 0;
    }
    v1ly_store(h, ly);
    return 1;
}

// 1 = lyrics stored, 0 = parsed but no lyrics, -1 = malformed XML.
// 0 and -1 clear any previous lyrics.
export "v1ly_load_ttml" fn v1ly_load_ttml(h: i64, data: const u8[:], source: i64) -> i64 {
    if !v1ly_live(h) { return 0; }
    let ly, has, err = ttml_parse(v1ly_source_of(source), data);
    if err {
        v1ly_clear(h);
        return -1;
    }
    if !has {
        v1ly_clear(h);
        return 0;
    }
    v1ly_store(h, ly);
    return 1;
}

// Store caller-supplied lines directly (the shell's already-parsed
// form). `times` and `text_lens` have the same length; the texts are
// `texts` split at those lengths (they must sum to texts.len).
// `kind` is the C kind code (1 synced, 2 plain, 3 instrumental).
// Returns 1 when stored. 0 (invalid handle, kind outside 1..=3,
// length mismatch, or any line over TEXT_CAP) clears the handle's
// previous lyrics, like a failed load. Rust guards oversized lines
// before calling; Goose refuses them too rather than truncating.
export "v1ly_load_lines" fn v1ly_load_lines(h: i64, times: const u64[:], text_lens: const u64[:], texts: const u8[:], source: i64, kind: i64) -> i64 {
    if !v1ly_live(h) { return 0; }
    if kind < 1 || kind > 3 || times.len != text_lens.len {
        v1ly_clear(h);
        return 0;
    }
    var total: u64 = 0;
    var i: i64 = 0;
    while i < text_lens.len {
        if text_lens[i] > TEXT_CAP {
            v1ly_clear(h);
            return 0;
        }
        total += text_lens[i];
        i++;
    }
    if total != texts.len as u64 {
        v1ly_clear(h);
        return 0;
    }
    v1ly_clear(h);
    let start: i64 = v1ly_pool.len;
    var off: i64 = 0;
    i = 0;
    while i < times.len {
        v1ly_pool.push(timed_line(times[i], texts[off..off + (text_lens[i] as i64)]));
        off += text_lens[i] as i64;
        i++;
    }
    v1ly_table[h] = LyricsState {
        live:   true,
        has:    true,
        source: if source == 1 { 1 } else { 0 },
        kind:   kind,
        start:  start,
        count:  times.len,
    };
    return 1;
}

// 0 none, 1 synced, 2 plain, 3 instrumental.
export "v1ly_kind" fn v1ly_kind(h: i64) -> i64 {
    if !v1ly_has(h) { return 0; }
    return v1ly_table[h].kind;
}

// 1 when the lyrics settle the question (synced or instrumental).
export "v1ly_settles" fn v1ly_settles(h: i64) -> i64 {
    if !v1ly_has(h) { return 0; }
    if v1ly_table[h].kind == 1 || v1ly_table[h].kind == 3 { return 1; }
    return 0;
}

// Stored line count (synced pauses included); 0 when none.
export "v1ly_count" fn v1ly_count(h: i64) -> i64 {
    if !v1ly_has(h) { return 0; }
    return v1ly_table[h].count;
}

// 1 with *out_ms set to the line's start; 0 leaves *out_ms untouched.
export "v1ly_line_time" fn v1ly_line_time(h: i64, idx: i64, out_ms: u64&) -> i64 {
    if !v1ly_line_ok(h, idx) { return 0; }
    out_ms = v1ly_pool[v1ly_table[h].start + idx].time_ms;
    return 1;
}

// Stored text byte length of a line, or -1 when invalid.
export "v1ly_line_text_len" fn v1ly_line_text_len(h: i64, idx: i64) -> i64 {
    if !v1ly_line_ok(h, idx) { return -1; }
    return v1ly_pool[v1ly_table[h].start + idx].text_len;
}

// Copy the line's text into buf, at most cap bytes (and never past
// buf.len). Returns the byte count copied, or -1 when invalid.
export "v1ly_line_text" fn v1ly_line_text(h: i64, idx: i64, buf: u8[:], cap: i64) -> i64 {
    if !v1ly_line_ok(h, idx) { return -1; }
    var n: i64 = v1ly_pool[v1ly_table[h].start + idx].text_len;
    if cap < n { n = cap; }
    if buf.len < n { n = buf.len; }
    if n <= 0 { return 0; }
    let text = line_text(v1ly_pool[v1ly_table[h].start + idx]);
    var i: i64 = 0;
    while i < n {
        buf[i] = text[i];
        i++;
    }
    return n;
}

// 1 with *out_idx set to the last line started at position_ms;
// 0 before the first line, when not synced, or when invalid.
export "v1ly_active_line" fn v1ly_active_line(h: i64, position_ms: u64, out_idx: u64&) -> i64 {
    if !v1ly_has(h) { return 0; }
    if v1ly_table[h].kind != 1 { return 0; }
    let s = v1ly_table[h];
    let a = active_line(v1ly_pool[s.start..s.start + s.count], position_ms);
    if a < 0 { return 0; }
    out_idx = a as u64;
    return 1;
}

// 0 Boidu, 1 Lrclib, -1 when the handle holds no lyrics.
export "v1ly_source" fn v1ly_source(h: i64) -> i64 {
    if !v1ly_has(h) { return -1; }
    return v1ly_table[h].source;
}

fn main() {}
