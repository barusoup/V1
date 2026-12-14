// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Faithful port of crates/v1-app/src/playlist.rs (Rust lines cited as "R<n>").
//
// Finding on the song type: the Rust queue logic only ever reads
// SongHit.video_id (R50-52 loading_id, R149/R165 started/load_failed matching,
// R88-91 play_from identity). Title/artists/duration/thumbnail/album are
// never read by any transition; fill_in (R60-79) is the only other user and
// it copies fields between SongHit copies. So a song here is an opaque u64
// id that the Rust shell resolves to a video_id, and fill_in has no Goose
// counterpart (there are no fields to fill).
//
// Option returns are (value, ok) pairs, Goose custom per docs: the trailing
// bool says whether the value is meaningful (0/false when absent).
// Option<SongHit> current/loading become has_current/current_id and
// has_loading/load_id/load_dir pairs, so id 0 is never a real song.
//
// Paper C export design (not finalized here; exports must be called only
// from the goose_init/goose_call thread, which the Rust backend thread
// owns). A root struct cannot cross C, so Goose keeps a table of them:
//
//   var table: Playlist&[>..] = [];   // root refs, slot 0 = invalid
//
//   i64  v1pl_new()                                  -> handle (index), 0 on failure
//   void v1pl_free(i64 h)                            -> drop handle (null the slot)
//   i64  v1pl_play_from(i64 h, u64 ids, i64 n, i64 idx, u64* out_id) -> ok 1/0
//   i64  v1pl_play_one(i64 h, u64 id, u64* out_id)   -> always out_id
//   i64  v1pl_next(i64 h, u64* out_id) -> ok
//   i64  v1pl_back(i64 h, i64 past_start, u64* out_id) -> ok
//   i64  v1pl_skip_to(i64 h, i64 idx, u64* out_id) -> ok
//   i64  v1pl_finished(i64 h, u64* out_id) -> ok
//   i64  v1pl_started(i64 h, u64 id, u64* out_id) -> ok (id must match loading)
//   i64  v1pl_load_failed(i64 h, u64 id) -> was_loading 1/0
//   void v1pl_enqueue(i64 h, u64 id)
//   i64  v1pl_remove_queued(i64 h, i64 idx, u64* out_id) -> ok
//   void v1pl_move_queued(i64 h, i64 from, i64 to)
//   void v1pl_stopped(i64 h)
//   i64  v1pl_is_loading(i64 h) -> 1/0
//   i64  v1pl_loading_id(i64 h, u64* out_id) -> ok
//   i64  v1pl_current(i64 h, u64* out_id) -> ok
//   i64  v1pl_queue_len / v1pl_history_len / v1pl_history_at(i64 idx, u64* out)
//   i64  v1pl_queue_at(i64 h, i64 idx, u64* out_id) -> ok
//
// The shell maps u64 ids <-> video_id strings in its own table, calls
// started/load_failed with the id of the load that resolved or failed,
// and treats ok=0 from next/finished/back as "nothing to load / restart".

// Songs kept in the history. Older ones fall off the front. (R26)
let HISTORY_LIMIT = 100;

// Which way a song is being loaded. (R31-34)
enum Direction {
    Forward,
    Back,
}

root struct Playlist {
    queue:       u64[>..<] = [],  // Up next, in order. (R39)
    history:     u64[>..<] = [],  // Oldest first; back takes from the end. (R41)
    has_current: bool      = false, // (R43, Option::is_some)
    current_id:  u64       = 0,     // (R43)
    has_loading: bool      = false, // (R45, Option::is_some)
    load_id:     u64       = 0,     // (R45)
    load_dir:    Direction = Direction.Forward, // (R45)
}

// --- deque helpers on the grow-shrink arrays (Rust VecDeque pop_front,
// push_front, remove, insert have no direct Goose member) ---

fn dq_pop_front(xs: u64[>..<]&) -> u64 {
    let v = xs[0];
    var i = 0;
    while i + 1 < xs.len {
        xs[i] = xs[i + 1];
        i++;
    }
    xs.pop();
    return v;
}

fn dq_insert_at(xs: u64[>..<]&, idx: i64, v: u64) {
    xs.resize(xs.len + 1, 0);
    var i = xs.len - 1;
    while i > idx {
        xs[i] = xs[i - 1];
        i--;
    }
    xs[idx] = v;
}

fn dq_remove_at(xs: u64[>..<]&, idx: i64) -> u64 {
    let v = xs[idx];
    var i = idx;
    while i + 1 < xs.len {
        xs[i] = xs[i + 1];
        i++;
    }
    xs.pop();
    return v;
}

// --- helpers (R186-213) ---

// R186-189: begin a load.
fn begin(p: Playlist&, hit: u64, dir: Direction) -> u64 {
    p.has_loading = true;
    p.load_id = hit;
    p.load_dir = dir;
    return hit;
}

// R191-194: take the queue head and begin loading it forward.
fn advance(p: Playlist&) -> u64, bool {
    if p.queue.len == 0 {
        return 0, false;
    }
    let hit = dq_pop_front(p.queue);
    return begin(p, hit, Direction.Forward), true;
}

// R208-213: file into history, dropping oldest past HISTORY_LIMIT.
fn file_song(p: Playlist&, hit: u64) {
    p.history.push(hit);
    while p.history.len > HISTORY_LIMIT {
        dq_pop_front(p.history);
    }
}

// R197-206: undo a load that has not started, because the user moved on.
// (Forward,Forward) drops the pending song; (Forward,Back) returns it to
// the queue front; (Back,_) returns it to the history end. Nothing is lost.
fn cancel(p: Playlist&, incoming: Direction) {
    if !p.has_loading {
        return;
    }
    let hit = p.load_id;
    let dir = p.load_dir;
    p.has_loading = false;
    p.load_id = 0;
    match dir {
        Forward => match incoming {
            Forward => block {},
            Back => dq_insert_at(p.queue, 0, hit),
        },
        Back => p.history.push(hit),
    }
}

// --- queries (R50-56, R82-84) ---

// R50-52: the id being loaded, so a backend reply can be matched to it.
fn loading_id(p: Playlist&) -> u64, bool {
    if p.has_loading {
        return p.load_id, true;
    }
    return 0, false;
}

// R54-56.
fn is_loading(p: Playlist&) -> bool {
    return p.has_loading;
}

// R82-84: the song being loaded (the id here; the shell resolves details).
fn loading_song(p: Playlist&) -> u64, bool {
    return loading_id(p);
}

// --- transitions ---

// R87-92: play results[index]; the songs after it become the queue.
// R88: an out-of-range index returns None BEFORE cancel, so a pending
// load is left untouched.
fn play_from(p: Playlist&, results: u64[:], index: i64) -> u64, bool {
    if index < 0 || index >= results.len {
        return 0, false;
    }
    let hit = results[index];
    cancel(p, Direction.Forward);
    p.queue.clear();
    p.queue.append(results[index + 1..]);
    return begin(p, hit, Direction.Forward), true;
}

// R95-98: play one song alone; the queue is left as it is.
fn play_one(p: Playlist&, hit: u64) -> u64 {
    cancel(p, Direction.Forward);
    return begin(p, hit, Direction.Forward);
}

// R101-104: skip whatever is loading, take the queue head.
fn next(p: Playlist&) -> u64, bool {
    cancel(p, Direction.Forward);
    return advance(p);
}

// R107-112: drop up to index queue-front entries (clamped to len), then next.
fn skip_to(p: Playlist&, index: i64) -> u64, bool {
    var n = index;
    if n > p.queue.len {
        n = p.queue.len;
    }
    var i = 0;
    while i < n {
        dq_pop_front(p.queue);
        i++;
    }
    return next(p);
}

// R115-117: append to the queue; nothing starts.
fn enqueue(p: Playlist&, hit: u64) {
    p.queue.push(hit);
}

// R120-122: remove the queue entry at index, if any.
fn remove_queued(p: Playlist&, index: i64) -> u64, bool {
    if index < 0 || index >= p.queue.len {
        return 0, false;
    }
    return dq_remove_at(p.queue, index), true;
}

// R125-133: move entry from to index to; no-op when from == to or either
// index is out of range (checked against the original length).
fn move_queued(p: Playlist&, from: i64, to: i64) {
    let len = p.queue.len;
    if from == to || from < 0 || from >= len || to < 0 || to >= len {
        return;
    }
    let hit = dq_remove_at(p.queue, from);
    dq_insert_at(p.queue, to, hit);
}

// R137-144: back to the previous song. None means restart the current song:
// past_start, or no history. Note cancel(Back) runs first either way, so a
// forward-pending song returns to the queue front even on a restart (R138).
fn back(p: Playlist&, past_start: bool) -> u64, bool {
    cancel(p, Direction.Back);
    if past_start || p.history.len == 0 {
        return 0, false;
    }
    let hit = p.history.pop();
    return begin(p, hit, Direction.Back), true;
}

// R148-160: id has started; it becomes current. The replaced song is filed
// if the load was forward, or pushed to the queue front if it was back.
// A mismatched (superseded) id changes nothing and returns None.
fn started(p: Playlist&, id: u64) -> u64, bool {
    if !p.has_loading || p.load_id != id {
        return 0, false;
    }
    let hit = p.load_id;
    let dir = p.load_dir;
    p.has_loading = false;
    p.load_id = 0;
    if p.has_current {
        let old = p.current_id;
        p.current_id = hit;
        match dir {
            Forward => file_song(p, old),
            Back => dq_insert_at(p.queue, 0, old),
        }
    } else {
        p.has_current = true;
        p.current_id = hit;
    }
    return hit, true;
}

// R164-171: the load failed; drop it without filing. False when superseded.
fn load_failed(p: Playlist&, id: u64) -> bool {
    if p.has_loading && p.load_id == id {
        p.has_loading = false;
        p.load_id = 0;
        return true;
    }
    return false;
}

// R174-179: current ended: file it, then advance. next() cancels any
// pending load first (the take of current and file happen before that).
fn finished(p: Playlist&) -> u64, bool {
    if p.has_current {
        let old = p.current_id;
        p.has_current = false;
        p.current_id = 0;
        file_song(p, old);
    }
    return next(p);
}

// R182-184: playback stopped on its own; the song is not filed.
fn stopped(p: Playlist&) {
    p.has_current = false;
    p.current_id = 0;
}

fn main() {}
