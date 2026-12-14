// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// C export surface for the playlist port (playlist.goose). All transition
// logic is the ported functions there; this file only adapts shapes.
//
// Handle table: a root struct owner cannot be an array element or be
// created inside a function (docs/reference.md, "Root structs"), so the
// table is a growable array of Playlist& references to a fixed pool of
// global Playlist owners. Handles are i64 indices into the table plus
// one (handle 0 is invalid), valid while the parallel `alive` array
// marks the slot live. v1pl_new returns 0 when the pool is exhausted.
// v1pl_free resets the slot for reuse. Every entry point re-checks the
// handle: an invalid or freed handle changes nothing and reports
// ok=0 / 0. Exports must be called only from the thread that called
// goose_init (the Rust backend thread).
//
// Result convention (one, everywhere): a transition or query that in
// Rust returns Option<SongHit> returns the flat struct V1PlResult by
// value, { ok, id } -- ok is 1 when the Rust value is Some and id is
// the song id, both 0 when it is None. Pure yes/no or count results
// (load_failed, is_loading, queue_len, history_len) return a plain
// i64 (1/0 or the count). Void transitions (enqueue, move_queued,
// stopped, free) return nothing. Song ids are opaque u64s; the shell
// maps them to video_ids.

import playlist;

struct V1PlResult {
    ok: u64,
    id: u64,
}

// Pool size: how many playlists can be live at once. The shell keeps
// one; the pool exists so exhaustion is a clean 0, not a crash.
let PL_POOL: i64 = 16;

var pl_pool0 = Playlist { .. };
var pl_pool1 = Playlist { .. };
var pl_pool2 = Playlist { .. };
var pl_pool3 = Playlist { .. };
var pl_pool4 = Playlist { .. };
var pl_pool5 = Playlist { .. };
var pl_pool6 = Playlist { .. };
var pl_pool7 = Playlist { .. };
var pl_pool8 = Playlist { .. };
var pl_pool9 = Playlist { .. };
var pl_pool10 = Playlist { .. };
var pl_pool11 = Playlist { .. };
var pl_pool12 = Playlist { .. };
var pl_pool13 = Playlist { .. };
var pl_pool14 = Playlist { .. };
var pl_pool15 = Playlist { .. };

var pl_table: Playlist&[>..] = [];
var pl_alive: bool[>..]      = [];

// Build the table on first use, so imports of this module (the test
// harness) work whether or not this module's main ran.
fn pl_ensure() {
    if pl_table.len != 0 {
        return;
    }
    pl_table.push(pl_pool0);
    pl_table.push(pl_pool1);
    pl_table.push(pl_pool2);
    pl_table.push(pl_pool3);
    pl_table.push(pl_pool4);
    pl_table.push(pl_pool5);
    pl_table.push(pl_pool6);
    pl_table.push(pl_pool7);
    pl_table.push(pl_pool8);
    pl_table.push(pl_pool9);
    pl_table.push(pl_pool10);
    pl_table.push(pl_pool11);
    pl_table.push(pl_pool12);
    pl_table.push(pl_pool13);
    pl_table.push(pl_pool14);
    pl_table.push(pl_pool15);
    var i = 0;
    while i < PL_POOL {
        pl_alive.push(false);
        i++;
    }
}

fn pl_reset(p: Playlist&) {
    p.queue.clear();
    p.history.clear();
    p.has_current = false;
    p.current_id = 0;
    p.has_loading = false;
    p.load_id = 0;
    p.load_dir = Direction.Forward;
}

// The playlist behind a live handle. The returned reference is a
// dummy (slot 0) when ok is false; callers must check ok first.
fn pl_get(h: i64) -> Playlist&, bool {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_table[0], false;
    }
    return pl_table[h - 1], true;
}

// Write a mutated playlist copy back into its table slot, field by
// field. Playlist is a root struct: it cannot be copied or assigned
// as a whole, so the field assignments are the write-back (the root
// analogue of an_table[idx] = copy(a) in anim_c.goose).
fn pl_write_back(idx: i64, src: Playlist&) {
    var q = copy(src.queue);
    var hist = copy(src.history);
    let hc = src.has_current;
    let cid = src.current_id;
    let hl = src.has_loading;
    let lid = src.load_id;
    let ldir = src.load_dir;
    pl_table[idx].queue = copy(q);
    pl_table[idx].history = copy(hist);
    pl_table[idx].has_current = hc;
    pl_table[idx].current_id = cid;
    pl_table[idx].has_loading = hl;
    pl_table[idx].load_id = lid;
    pl_table[idx].load_dir = ldir;
}

fn pl_some(id: u64, ok: bool) -> V1PlResult {
    if ok {
        return V1PlResult { ok: 1, id: id };
    }
    return V1PlResult { ok: 0, id: 0 };
}

fn pl_none() -> V1PlResult {
    return V1PlResult { ok: 0, id: 0 };
}

// ---- lifecycle ---------------------------------------------------------

export fn v1pl_new() -> i64 {
    pl_ensure();
    var i = 0;
    while i < pl_table.len {
        if !pl_alive[i] {
            var p = pl_table[i];
            pl_reset(p);
            pl_write_back(i, p);
            pl_alive[i] = true;
            return i + 1;
        }
        i++;
    }
    return 0;
}

export fn v1pl_free(h: i64) {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return;
    }
    var idx = h - 1;
    var p = pl_table[idx];
    pl_reset(p);
    pl_write_back(idx, p);
    pl_alive[idx] = false;
}

// ---- transitions --------------------------------------------------------
// NOTE: every mutator below copies the owner out of pl_table, mutates
// the copy, and writes it back. Writes through a reference to a
// table element do not reliably persist for nested resizable headers,
// so mutating in place silently loses updates.

export fn v1pl_play_from(h: i64, ids: const u64[:], idx: i64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    var results: u64[>..] = [];
    results.append(ids);
    let id, good = play_from(p, results, idx);
    pl_write_back(pidx, p);
    return pl_some(id, good);
}

export fn v1pl_play_one(h: i64, id: u64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let r = play_one(p, id);
    pl_write_back(pidx, p);
    return pl_some(r, true);
}

export fn v1pl_next(h: i64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let id, good = next(p);
    pl_write_back(pidx, p);
    return pl_some(id, good);
}

export fn v1pl_back(h: i64, past_start: bool) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let id, good = back(p, past_start);
    pl_write_back(pidx, p);
    return pl_some(id, good);
}

export fn v1pl_skip_to(h: i64, idx: i64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let id, good = skip_to(p, idx);
    pl_write_back(pidx, p);
    return pl_some(id, good);
}

export fn v1pl_finished(h: i64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let id, good = finished(p);
    pl_write_back(pidx, p);
    return pl_some(id, good);
}

export fn v1pl_started(h: i64, id: u64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let hit, good = started(p, id);
    pl_write_back(pidx, p);
    return pl_some(hit, good);
}

export fn v1pl_load_failed(h: i64, id: u64) -> i64 {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return 0;
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let failed = load_failed(p, id);
    pl_write_back(pidx, p);
    if failed {
        return 1;
    }
    return 0;
}

export fn v1pl_enqueue(h: i64, id: u64) {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return;
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    enqueue(p, id);
    pl_write_back(pidx, p);
}

export fn v1pl_remove_queued(h: i64, idx: i64) -> V1PlResult {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return pl_none();
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    let id, good = remove_queued(p, idx);
    pl_write_back(pidx, p);
    return pl_some(id, good);
}

export fn v1pl_move_queued(h: i64, from: i64, to: i64) {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return;
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    move_queued(p, from, to);
    pl_write_back(pidx, p);
}

export fn v1pl_stopped(h: i64) {
    pl_ensure();
    if h < 1 || h > pl_table.len || !pl_alive[h - 1] {
        return;
    }
    var pidx = h - 1;
    var p = pl_table[pidx];
    stopped(p);
    pl_write_back(pidx, p);
}

// ---- queries -------------------------------------------------------------

export fn v1pl_is_loading(h: i64) -> i64 {
    let p, ok = pl_get(h);
    if !ok {
        return 0;
    }
    if is_loading(p) {
        return 1;
    }
    return 0;
}

export fn v1pl_loading_id(h: i64) -> V1PlResult {
    let p, ok = pl_get(h);
    if !ok {
        return pl_none();
    }
    let id, good = loading_id(p);
    return pl_some(id, good);
}

export fn v1pl_current(h: i64) -> V1PlResult {
    let p, ok = pl_get(h);
    if !ok {
        return pl_none();
    }
    if p.has_current {
        return V1PlResult { ok: 1, id: p.current_id };
    }
    return pl_none();
}

export fn v1pl_queue_len(h: i64) -> i64 {
    let p, ok = pl_get(h);
    if !ok {
        return 0;
    }
    return p.queue.len;
}

export fn v1pl_queue_at(h: i64, idx: i64) -> V1PlResult {
    let p, ok = pl_get(h);
    if !ok {
        return pl_none();
    }
    if idx < 0 || idx >= p.queue.len {
        return pl_none();
    }
    return V1PlResult { ok: 1, id: p.queue[idx] };
}

export fn v1pl_history_len(h: i64) -> i64 {
    let p, ok = pl_get(h);
    if !ok {
        return 0;
    }
    return p.history.len;
}

export fn v1pl_history_at(h: i64, idx: i64) -> V1PlResult {
    let p, ok = pl_get(h);
    if !ok {
        return pl_none();
    }
    if idx < 0 || idx >= p.history.len {
        return pl_none();
    }
    return V1PlResult { ok: 1, id: p.history[idx] };
}

fn main() {}
