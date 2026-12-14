// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// library_c.goose -- the real C export surface for the Goose library+vault
// port (library.goose + vault.goose). Implements the paper designs in
// both file headers as far as they cross flatly (docs/reference.md
// section 24: export fn is top-level, non-generic, explicit types, at
// most one typed result). All transition logic is the ported code,
// untouched; this file only adapts shapes.
//
// Handles. A root Library cannot live in an array or be returned, so
// (like playlist.goose) sixteen global Library owners form a pool and
// the table holds references plus an alive flag; handle = slot+1,
// handle 0 invalid, v1lib_new returns 0 when the pool is exhausted, and
// v1lib_free frees the handle's vault slot (vault.goose's own 32-slot
// pool, handed over by lib_init) before clearing the Library. The
// standalone v1v_* exports use vault slots directly as handles
// (vault_new already returns that 1-based slot; 0 = pool exhausted).
//
// Strings cross flatly, and only flatly: inputs are `const u8[:]` (no
// NUL termination, the length is authoritative), outputs copy into a
// caller buffer capped by both cap and the buffer's own .len and
// return the total byte length needed (snprintf style), so cap 0 is a
// pure sizing query; never NUL-terminated, the caller owns that.
// Ids are u64 everywhere (interned text ids; see vault.goose).
// Bool-shaped inputs are i64 1/0, matching the paper sketches.
//
// Where the paper design cannot cross flatly it is replaced by
// count+at-index scalar queries, per the task brief:
//  * Effects (downloads+covers) cannot be returned nested, so every
//    mutating export that produces them (save_song, save_album,
//    save_artist, tick, resume) stashes them in a one-deep pending
//    slot owned by the handle that produced them, readable via
//    v1lib_job_count/v1lib_job_at and v1lib_cover_count/v1lib_cover_at.
//    Drain before the next mutating call on any handle. tick/resume
//    also copy due ids into a caller u64 array and return the total.
//  * song_list/albums_between/vault list/stale orderings cross as
//    count + at-index (ghosts ride in as a const u64[:]; each at-index
//    call re-derives the -- cached -- ordering, so it stays cheap).
//  * SongHit metadata arrives flat: v1lib_put_hit stages one hit per
//    handle (v1lib_album_add_track stages album tracks the same way),
//    then v1lib_save_song(h, id, now) / v1lib_save_album(h, id, now)
//    consume the stage. The artists text is the SEP-joined form the
//    port stores internally (byte 31 between names; the shell joins
//    Rust Vec<String> with 31). artist_ids ride as const u64[:].
//  * v1v_get crosses with out-params for the lengths and has_thumb
//    flag (a record return cannot); v1v_page_json covers the page.
//  * Vault time: the standalone v1v_* take `now` explicitly; through
//    the library, lib.now_secs is set with v1lib_set_now and used by
//    lib_save_artist/lib_refresh_artist exactly as Rust now_secs().
//
// Conventions: an invalid or freed handle changes nothing; queries
// return 0 / -1 as documented per function (index/id_text/page_json
// use -1 for invalid handle or absent page; *at-index out-params are
// written only on a 1 return). Exports are not thread-safe: call only
// from the thread that called goose_init (the Rust backend thread).
// Scope cuts inherited from the ports are unchanged: 256-byte string
// caps, modeled filesystem records (lib.files), vault 32-slot pool
// (and this file's 16-slot library pool, 0 on exhaustion).

import library;
import vault;
import std;

let LIB_POOL: i64 = 16;

var libpool0 = Library { .. };
var libpool1 = Library { .. };
var libpool2 = Library { .. };
var libpool3 = Library { .. };
var libpool4 = Library { .. };
var libpool5 = Library { .. };
var libpool6 = Library { .. };
var libpool7 = Library { .. };
var libpool8 = Library { .. };
var libpool9 = Library { .. };
var libpool10 = Library { .. };
var libpool11 = Library { .. };
var libpool12 = Library { .. };
var libpool13 = Library { .. };
var libpool14 = Library { .. };
var libpool15 = Library { .. };

var lib_table:     Library&[>..]     = [];
var lib_alive:     bool[>..]         = [];
var staged_hits:   SongHitRec[>..]   = [];
var staged_albums: AlbumPageRec[>..] = [];

// One-deep pending Effects of the last mutating export (see header).
var pend_handle: i64           = 0;
var pend_jobs:   Job[>..]      = [];
var pend_covers: CoverRec[>..] = [];

fn blank_hit() -> SongHitRec {
    return SongHitRec { video_id: 0, title: [], title_len: 0,
        artists:       [], artists_len: 0, artists_count: 0, has_album: false,
        album:         [], album_len: 0, has_duration: false, duration: [], duration_len: 0,
        has_thumbnail: false, thumbnail: [], thumb_len: 0, has_artist_id: false,
        artist_id: 0, has_album_id: false, album_id: 0, artist_ids: [], artist_ids_count: 0 };
}

fn blank_album() -> AlbumPageRec {
    return AlbumPageRec { browse_id: 0, title: [], title_len: 0,
        artist: [], artist_len: 0, has_artist_id: false, artist_id: 0,
        meta:   [], meta_len: 0, has_thumbnail: false, thumbnail: [], thumb_len: 0,
        tracks: [], tracks_count: 0 };
}

fn lib_ensure() {
    if lib_table.len != 0 { return; }
    lib_table.push(libpool0); lib_alive.push(false);
    lib_table.push(libpool1); lib_alive.push(false);
    lib_table.push(libpool2); lib_alive.push(false);
    lib_table.push(libpool3); lib_alive.push(false);
    lib_table.push(libpool4); lib_alive.push(false);
    lib_table.push(libpool5); lib_alive.push(false);
    lib_table.push(libpool6); lib_alive.push(false);
    lib_table.push(libpool7); lib_alive.push(false);
    lib_table.push(libpool8); lib_alive.push(false);
    lib_table.push(libpool9); lib_alive.push(false);
    lib_table.push(libpool10); lib_alive.push(false);
    lib_table.push(libpool11); lib_alive.push(false);
    lib_table.push(libpool12); lib_alive.push(false);
    lib_table.push(libpool13); lib_alive.push(false);
    lib_table.push(libpool14); lib_alive.push(false);
    lib_table.push(libpool15); lib_alive.push(false);
    var i = 0;
    while i < LIB_POOL { staged_hits.push(blank_hit()); staged_albums.push(blank_album()); i++; }
}

fn lib_get(h: i64) -> Library&, bool {
    lib_ensure();
    if h < 1 || h > lib_table.len || !lib_alive[h - 1] { return lib_table[0], false; }
    return lib_table[h - 1], true;
}

// Stash an Effects outcome for the job/cover queries (see header).
fn stash_fx(h: i64, fx: Effects&) {
    pend_handle = h;
    pend_jobs.clear();
    pend_covers.clear();
    var i = 0;
    while i < fx.downloads.len { pend_jobs.push(fx.downloads[i]); i++; }
    var k = 0;
    while k < fx.covers_count { pend_covers.push(fx.covers[k]); k++; }
}

// Copy a fixed-buffer string into a caller buffer; returns total length.
fn copy_fixed_out(buf: u8[:], cap: i64, text: u8[..256], len: i64) -> i64 {
    var n = len;
    if cap < n { n = cap; }
    if buf.len < n { n = buf.len; }
    var i = 0;
    while i < n { buf[i] = text[i]; i++; }
    return len;
}

// Copy a slice into a caller buffer; returns total length needed.
fn copy_slice_out(buf: u8[:], cap: i64, src: const u8[:]) -> i64 {
    var n = src.len;
    if cap < n { n = cap; }
    if buf.len < n { n = buf.len; }
    var i = 0;
    while i < n { buf[i] = src[i]; i++; }
    return src.len;
}

// Copy ids into a caller array; returns the total count.
fn copy_ids_out(out: u64[:], cap: i64, ids: u64[:]) -> i64 {
    var n = ids.len;
    if cap < n { n = cap; }
    if out.len < n { n = out.len; }
    var i = 0;
    while i < n { out[i] = ids[i]; i++; }
    return ids.len;
}

// Build one SongHitRec from the flat put_hit/track fields. The artists
// text is SEP-joined (see header); its count is re-derived from what
// actually fit the 256-byte buffer.
fn make_hit_flat(id: u64, title: const u8[:], artists: const u8[:],
    album:         const u8[:], duration: const u8[:], thumbnail: const u8[:],
    has_album:     bool, has_duration: bool, has_thumbnail: bool,
    has_artist_id: bool, artist_id: u64, has_album_id: bool, album_id: u64,
    artist_ids: const u64[:]) -> SongHitRec {
    var hit = blank_hit();
    hit.video_id = id;
    buf_set(hit.title, hit.title_len, title);
    buf_set(hit.artists, hit.artists_len, artists);
    if hit.artists_len > 0 {
        hit.artists_count = 1;
        var i = 0;
        while i < hit.artists_len {
            if hit.artists[i] == SEP { hit.artists_count++; }
            i++;
        }
    }
    if has_album { buf_set(hit.album, hit.album_len, album); hit.has_album = true; }
    if has_duration { buf_set(hit.duration, hit.duration_len, duration); hit.has_duration = true; }
    if has_thumbnail { buf_set(hit.thumbnail, hit.thumb_len, thumbnail); hit.has_thumbnail = true; }
    if has_artist_id { hit.has_artist_id = true; hit.artist_id = artist_id; }
    if has_album_id { hit.has_album_id = true; hit.album_id = album_id; }
    var k = 0;
    while k < artist_ids.len && k < ARTIST_IDS_CAP {
        hit.artist_ids.resize(hit.artist_ids_count + 1, 0);
        hit.artist_ids[hit.artist_ids_count] = artist_ids[k];
        hit.artist_ids_count++;
        k++;
    }
    return hit;
}

fn make_artist_page(id: u64, name: const u8[:], thumb: const u8[:],
    has_thumb: bool) -> ArtistPageRec {
    var p: ArtistPageRec = ArtistPageRec { id: id, name: [], name_len: 0,
        has_thumb: false, thumbnail: [], thumb_len: 0, songs_title: [], songs_title_len: 0 };
    buf_set(p.name, p.name_len, name);
    if has_thumb { buf_set(p.thumbnail, p.thumb_len, thumb); p.has_thumb = true; }
    return p;
}

// ---- lifecycle -----------------------------------------------------------

export fn v1lib_new(has_disk: i64) -> i64 {
    lib_ensure();
    var i = 0;
    while i < lib_table.len {
        if !lib_alive[i] {
            lib_init(lib_table[i], has_disk != 0);
            staged_hits[i] = blank_hit();
            staged_albums[i] = blank_album();
            lib_alive[i] = true;
            return i + 1;
        }
        i++;
    }
    return 0;
}

export fn v1lib_free(h: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    vault_free_slot(lib.vault_slot);
    lib.songs.clear(); lib.albums.clear(); lib.limbo.clear(); lib.retry.clear();
    lib.inflight.clear(); lib.files.clear(); lib.removed_files.clear();
    lib_alive[h - 1] = false;
    if pend_handle == h { pend_handle = 0; pend_jobs.clear(); pend_covers.clear(); }
}

// ---- clock, ids, version -------------------------------------------------

export fn v1lib_set_now(h: i64, now_secs: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib.now_secs = now_secs as u64;
}

// Intern text to a u64 id; 0 when the handle is invalid or the text is
// not a safe id (empty, >64 bytes, or outside [A-Za-z0-9_-]).
export fn v1lib_intern(h: i64, text: const u8[:]) -> i64 {
    let lib, ok = lib_get(h);
    if !ok || !safe_id_text(text) { return 0; }
    return vault_intern(text) as i64;
}

// Copy an interned id's text out; total bytes needed, -1 invalid handle.
export fn v1lib_id_text(h: i64, id: u64, buf: u8[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return -1; }
    return copy_slice_out(buf, cap, vault_id_text(id));
}

// Index-write version (lib.version); -1 on an invalid handle.
export fn v1lib_version(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return -1; }
    return lib.version as i64;
}

// ---- staging: hits and album pages ----------------------------------------

// Stage the hit the next v1lib_save_song consumes. 1 on a live handle.
export fn v1lib_put_hit(h: i64, id: u64, title: const u8[:], artists: const u8[:],
    album:         const u8[:], duration: const u8[:], thumbnail: const u8[:],
    has_album:     i64, has_duration: i64, has_thumbnail: i64,
    has_artist_id: i64, artist_id: u64, has_album_id: i64, album_id: u64,
    artist_ids: const u64[:]) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    staged_hits[h - 1] = make_hit_flat(id, title, artists, album, duration, thumbnail,
        has_album != 0, has_duration != 0, has_thumbnail != 0,
        has_artist_id != 0, artist_id, has_album_id != 0, album_id, artist_ids);
    return 1;
}

// Save the staged hit under id (the staged video_id is replaced by id).
// Returns the download count enqueued; the jobs/covers are pending.
export fn v1lib_save_song(h: i64, id: u64, now: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    var hit = staged_hits[h - 1];
    hit.video_id = id;
    let fx = lib_save_song(lib, hit, now);
    stash_fx(h, fx);
    return fx.downloads.len;
}

export fn v1lib_unsave_song(h: i64, id: u64, now: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_unsave_song(lib, id, now);
}

// Stage an album page head (no tracks); tracks follow via add_track.
export fn v1lib_put_album(h: i64, id: u64, title: const u8[:], artist: const u8[:],
    meta: const u8[:], thumbnail: const u8[:], has_thumb: i64,
    has_artist_id: i64, artist_id: u64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    var p = blank_album();
    p.browse_id = id;
    buf_set(p.title, p.title_len, title);
    buf_set(p.artist, p.artist_len, artist);
    buf_set(p.meta, p.meta_len, meta);
    if has_thumb != 0 { buf_set(p.thumbnail, p.thumb_len, thumbnail); p.has_thumbnail = true; }
    if has_artist_id != 0 { p.has_artist_id = true; p.artist_id = artist_id; }
    staged_albums[h - 1] = p;
    return 1;
}

// Append one track (flat hit fields, as put_hit) to the staged album.
export fn v1lib_album_add_track(h: i64, id: u64, title: const u8[:], artists: const u8[:],
    album:         const u8[:], duration: const u8[:], thumbnail: const u8[:],
    has_album:     i64, has_duration: i64, has_thumbnail: i64,
    has_artist_id: i64, artist_id: u64, has_album_id: i64, album_id: u64,
    artist_ids: const u64[:]) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    if staged_albums[h - 1].tracks_count >= TRACKS_CAP { return 0; }
    let hit = make_hit_flat(id, title, artists, album, duration, thumbnail,
        has_album != 0, has_duration != 0, has_thumbnail != 0,
        has_artist_id != 0, artist_id, has_album_id != 0, album_id, artist_ids);
    staged_albums[h - 1].tracks.resize(staged_albums[h - 1].tracks_count + 1, hit);
    staged_albums[h - 1].tracks_count++;
    return 1;
}

// Save the staged album under id (staged browse_id replaced by id).
// Returns the download count enqueued; jobs/covers are pending.
export fn v1lib_save_album(h: i64, id: u64, now: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    var page = staged_albums[h - 1];
    page.browse_id = id;
    let fx = lib_save_album(lib, page, now);
    stash_fx(h, fx);
    return fx.downloads.len;
}

export fn v1lib_unsave_album(h: i64, id: u64, now: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_unsave_album(lib, id, now);
}

// ---- artists through the library's vault ----------------------------------

// Save an artist (page fields flat; now_secs from v1lib_set_now).
// Returns 1 when a cover URL came back (pending covers hold it).
export fn v1lib_save_artist(h: i64, id: u64, name: const u8[:],
    has_thumb: i64, thumb: const u8[:]) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    let fx = lib_save_artist(lib, make_artist_page(id, name, thumb, has_thumb != 0));
    stash_fx(h, fx);
    if fx.covers_count > 0 { return 1; }
    return 0;
}

export fn v1lib_unsave_artist(h: i64, id: u64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_unsave_artist(lib, id);
}

export fn v1lib_refresh_artist(h: i64, id: u64, name: const u8[:],
    has_thumb: i64, thumb: const u8[:]) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_refresh_artist(lib, make_artist_page(id, name, thumb, has_thumb != 0));
}

// ---- downloads -------------------------------------------------------------

export fn v1lib_downloaded(h: i64, id: u64, has_loud: i64, loud: f64,
    has_dur: i64, dur: f64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    lib_downloaded(lib, id, has_loud != 0, loud, has_dur != 0, dur);
    return 1;
}

export fn v1lib_download_failed(h: i64, id: u64, now: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_download_failed(lib, id, now);
}

// Run one tick at `now`: copy due job ids into out (at most cap), stash
// the jobs, and return the total number due.
export fn v1lib_tick(h: i64, now: i64, out: u64[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    let fx = lib_tick(lib, now);
    stash_fx(h, fx);
    var ids: u64[>..] = [];
    var i = 0;
    while i < fx.downloads.len { ids.push(fx.downloads[i].video_id); i++; }
    return copy_ids_out(out, cap, ids);
}

// Seconds until the next limbo sweep or retry; -1 when none/invalid.
export fn v1lib_next_wake(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return -1; }
    return lib_next_wake(lib);
}

export fn v1lib_set_downloading(h: i64, enabled: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_set_downloading(lib, enabled != 0);
}

export fn v1lib_clear_downloads(h: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_clear_downloads(lib);
}

// Resume pending downloads: copy job ids into out, stash jobs, return total.
export fn v1lib_resume(h: i64, out: u64[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    let fx = lib_resume(lib);
    stash_fx(h, fx);
    var ids: u64[>..] = [];
    var i = 0;
    while i < fx.downloads.len { ids.push(fx.downloads[i].video_id); i++; }
    return copy_ids_out(out, cap, ids);
}

export fn v1lib_settle(h: i64) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_settle(lib);
}

// ---- pending job/cover queries (see header) --------------------------------

export fn v1lib_job_count(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok || pend_handle != h { return 0; }
    return pend_jobs.len;
}

// 1 with outs set (texts copied to cap, lengths are totals, has_album
// 1/0); 0 leaves outs untouched. Out-pointers must be non-NULL.
export fn v1lib_job_at(h: i64, idx: i64, out_id: u64&, out_has_album: i64&,
    title_buf: u8[:], title_cap: i64, artist_buf: u8[:], artist_cap: i64,
    album_buf: u8[:], album_cap: i64,
    out_title_len: i64&, out_artist_len: i64&, out_album_len: i64&) -> i64 {
    let lib, ok = lib_get(h);
    if !ok || pend_handle != h || idx < 0 || idx >= pend_jobs.len { return 0; }
    let j = pend_jobs[idx];
    out_id = j.video_id;
    if j.has_album { out_has_album = 1; } else { out_has_album = 0; }
    out_title_len = copy_fixed_out(title_buf, title_cap, j.title, j.title_len);
    out_artist_len = copy_fixed_out(artist_buf, artist_cap, j.artist, j.artist_len);
    out_album_len = copy_fixed_out(album_buf, album_cap, j.album, j.album_len);
    return 1;
}

export fn v1lib_cover_count(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok || pend_handle != h { return 0; }
    return pend_covers.len;
}

// Copy cover idx out; total bytes needed, -1 when invalid/out of range.
export fn v1lib_cover_at(h: i64, idx: i64, buf: u8[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok || pend_handle != h || idx < 0 || idx >= pend_covers.len { return -1; }
    return copy_fixed_out(buf, cap, pend_covers[idx].text, pend_covers[idx].text_len);
}

// ---- queries: saved/exists/lists --------------------------------------------

export fn v1lib_song_saved(h: i64, id: u64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    if lib_song_saved(lib, id) { return 1; }
    return 0;
}

export fn v1lib_song_exists(h: i64, id: u64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    if lib_song_exists(lib, id) { return 1; }
    return 0;
}

export fn v1lib_local_ok(h: i64, id: u64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    if lib_local_ok(lib, id) { return 1; }
    return 0;
}

// Stored song count (saved plus album-held, not limbo).
export fn v1lib_song_count(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return lib.songs.len;
}

export fn v1lib_album_count(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return lib_album_count(lib);
}

// Copy ids of the direct-saved songs (insertion order); returns total.
export fn v1lib_ids_songs(h: i64, out: u64[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return copy_ids_out(out, cap, lib_ids_songs(lib));
}

export fn v1lib_ids_albums(h: i64, out: u64[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return copy_ids_out(out, cap, lib_ids_albums(lib));
}

export fn v1lib_ids_artists(h: i64, out: u64[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return copy_ids_out(out, cap, lib_ids_artists(lib));
}

// song_list ordering size for the given ghost ids; 0 on invalid handle.
export fn v1lib_song_list_count(h: i64, ghosts: const u64[:]) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return lib_song_list(lib, ghosts).len;
}

// 1 with *out set to the idx-th song_list id; 0 leaves it untouched.
export fn v1lib_song_list_at(h: i64, ghosts: const u64[:], idx: i64, out: u64&) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    let ids = lib_song_list(lib, ghosts);
    if idx < 0 || idx >= ids.len { return 0; }
    out = ids[idx];
    return 1;
}

export fn v1lib_album_order_count(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    return lib_album_order(lib).len;
}

export fn v1lib_album_order_at(h: i64, idx: i64, out: u64&) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    let ids = lib_album_order(lib);
    if idx < 0 || idx >= ids.len { return 0; }
    out = ids[idx];
    return 1;
}

// Fill a saved song's gaps from the staged hit; 1 on a live handle.
export fn v1lib_fill_in(h: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    var hits: SongHitRec[>..] = [staged_hits[h - 1]];
    lib_fill_in(lib, hits);
    return 1;
}

export fn v1lib_set_length(h: i64, id: u64, text: const u8[:]) {
    let lib, ok = lib_get(h);
    if !ok { return; }
    lib_set_length(lib, id, text);
}

// ---- index JSON --------------------------------------------------------------

// Copy the library index JSON out; total bytes needed (cap 0 sizes
// only), -1 on an invalid handle. Never NUL-terminated.
export fn v1lib_index_json(h: i64, buf: u8[:], cap: i64) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return -1; }
    return copy_slice_out(buf, cap, lib_index_json(lib));
}

// Parse library index JSON text in (replaces songs/albums, as
// lib_parse_index). 1 parsed, 0 malformed or invalid handle.
export fn v1lib_open_index(h: i64, text: const u8[:]) -> i64 {
    let lib, ok = lib_get(h);
    if !ok { return 0; }
    if lib_parse_index(lib, text) { return 1; }
    return 0;
}

// ---- standalone vault (v1v_*): handle is the vault.goose slot -------------

fn v1v_get_vault(h: i64) -> ArtistVault&, bool {
    vault_build();
    if h < 1 || h > vault_table.len { return vault_table[0], false; }
    return vault_at(h), true;
}

export fn v1v_new(has_disk: i64) -> i64 {
    return vault_new(has_disk != 0);
}

export fn v1v_free(h: i64) {
    let v, ok = v1v_get_vault(h);
    if !ok { return; }
    vault_free_slot(h);
}

// Returns 1 when a cover URL came back (page thumbnail).
export fn v1v_save(h: i64, id: u64, name: const u8[:], has_thumb: i64,
    thumb: const u8[:], now: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    if vault_save(v, make_artist_page(id, name, thumb, has_thumb != 0), now as u64) { return 1; }
    return 0;
}

export fn v1v_refresh(h: i64, id: u64, name: const u8[:], has_thumb: i64,
    thumb: const u8[:], now: i64) {
    let v, ok = v1v_get_vault(h);
    if !ok { return; }
    vault_refresh(v, make_artist_page(id, name, thumb, has_thumb != 0), now as u64);
}

export fn v1v_remove(h: i64, id: u64) {
    let v, ok = v1v_get_vault(h);
    if !ok { return; }
    vault_remove(v, id);
}

export fn v1v_contains(h: i64, id: u64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    if vault_contains(v, id) { return 1; }
    return 0;
}

export fn v1v_len(h: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    return vault_len(v);
}

// Saved-artist list ordering size (newest saved first).
export fn v1v_list_count(h: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    return vault_list(v).len;
}

export fn v1v_list_at(h: i64, idx: i64, out: u64&) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    let ids = vault_list(v);
    if idx < 0 || idx >= ids.len { return 0; }
    out = ids[idx].id;
    return 1;
}

export fn v1v_stale_count(h: i64, now: i64, limit: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    return vault_stale(v, now as u64, limit).len;
}

export fn v1v_stale_at(h: i64, now: i64, limit: i64, idx: i64, out: u64&) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    let ids = vault_stale(v, now as u64, limit);
    if idx < 0 || idx >= ids.len { return 0; }
    out = ids[idx];
    return 1;
}

// Copy stale ids into out (at most cap); returns the total count.
export fn v1v_stale(h: i64, now: i64, limit: i64, out: u64[:], cap: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    return copy_ids_out(out, cap, vault_stale(v, now as u64, limit));
}

// 1 with name/thumb copied (length outs are totals, has_thumb 1/0);
// 0 (absent artist or invalid handle) leaves outs untouched.
export fn v1v_get(h: i64, id: u64, name_buf: u8[:], name_cap: i64,
    thumb_buf: u8[:], thumb_cap: i64,
    out_name_len: i64&, out_thumb_len: i64&, out_has_thumb: i64&) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    let page, got = vault_get(v, id);
    if !got { return 0; }
    out_name_len = copy_fixed_out(name_buf, name_cap, page.name, page.name_len);
    out_thumb_len = copy_fixed_out(thumb_buf, thumb_cap, page.thumbnail, page.thumb_len);
    if page.has_thumb { out_has_thumb = 1; } else { out_has_thumb = 0; }
    return 1;
}

// Copy the vault index JSON out; total bytes needed, -1 invalid handle.
export fn v1v_index_json(h: i64, buf: u8[:], cap: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return -1; }
    return copy_slice_out(buf, cap, vault_index_json(v));
}

// Parse vault index JSON text in (prewarms from the modeled disk, as
// vault_open_index). 1 parsed, 0 malformed or invalid handle.
export fn v1v_open_index(h: i64, text: const u8[:]) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return 0; }
    if vault_open_index(v, text) { return 1; }
    return 0;
}

// Copy one artist's page JSON (Stored shape) out; total bytes needed,
// -1 when the handle is invalid or the artist is absent.
export fn v1v_page_json(h: i64, id: u64, buf: u8[:], cap: i64) -> i64 {
    let v, ok = v1v_get_vault(h);
    if !ok { return -1; }
    let page, got = vault_get(v, id);
    if !got { return -1; }
    return copy_slice_out(buf, cap, vault_page_json(page));
}

fn main() {}
