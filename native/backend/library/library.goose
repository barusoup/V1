// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Goose port of crates/v1-app/src/library.rs (the collection: saved songs,
// albums, artists and the download/grace state machines), Rust lines cited
// as "R<n>". Deterministic in-memory decisions only; file IO is modeled
// as records so tests are hermetic (no tempdir), mirroring Rust's own
// in-memory test helper (library() at R908-912).
//
// Representation notes (forced by Goose layout rules, recorded here):
//
//  * Ids are u64, never 0, interned from Rust String ids by the shared
//    table in vault.goose (vault_intern / vault_id_text): sequential
//    from 1 in first-seen order. NOTHING may assume numeric order equals
//    Rust's lexicographic String order; the one place Rust compares ids
//    as strings (song_list third tie-break, R311) compares u64s here.
//    Tests here never reach that tie-break (title breaks the tie first).
//  * String fields are fixed u8[..256] buffers plus a length (a struct
//    holding variable-size u8[] cannot be an array element); text longer
//    than 256 bytes truncates on store. Vec<String> artists is one such
//    buffer with artists joined by byte 31 (unit separator), plus an
//    artists_count; Vec equality becomes joined-text equality, and the
//    Job artist string (R509) replaces byte 31 with ", ".
//  * Vec<String> SongRec.albums and SongHit.artist_ids are fixed arrays
//    (16 and 8 slots) plus a count; artist_ids entries are u64 with 0 =
//    None (Vec<Option<String>>, models.rs R202). Option<String> is a
//    has_* flag; Option<f64> likewise. Option returns are (value, ok).
//  * Time is injected instead of Instant/now_secs: `now` parameters are
//    monotonic seconds for grace/retry deadlines, and lib.now_secs is
//    the wall-clock seconds stamped on saved_at (Rust now_secs()).
//  * The disk is modeled, not touched: lib.files is the set of song ids
//    whose .opus file exists in downloads/ (Rust checks path.exists(),
//    R489/R405); lib.removed_files logs every remove_file decision
//    (R445-449) in order. clear_downloads empties lib.files (Rust
//    remove_dir_all, R643). sweep_disk (R217-272) takes the directory
//    listing as a u64[:] argument. The index file itself goes through
//    os in lib_write_index_file / lib_read_index_file (trivial IO), but
//    the harness round-trips JSON as text so it stays hermetic.
//  * The async Writer thread, Arc<SavedIds> sharing, and Drop/settle on
//    scope exit have no Goose counterpart: ids() returns fresh arrays,
//    settle() is an explicit call (R767-773, R776-781), and index writes
//    are content decisions (lib_index_json) the shell persists.
//  * song_order/album_order caches (R133-137) are kept with their keys;
//    refresh_ids (R421-432) is recomputed on demand by lib_ids_*.
//
// JSON index compatibility (library.json, Index/IndexRef R90-104):
// lib_index_json emits {"songs":[...],"albums":[...]} with Rust serde
// field order and snake_case names from SongRec (R71-82), SongHit
// (models.rs R188-203) and AlbumPage (pages.rs R61-70) underneath.
// Differences from serde_json::to_vec, all semantic-preserving:
//  * compact (no spaces); serde_json::to_vec is also compact.
//  * numbers via json::format_number/std, documented in stdlib.md to
//    match serde_json's layout (1.0, 0.1, 1e-7); integers via format_int.
//  * array order: Rust iterates HashMaps (arbitrary order); Goose emits
//    insertion order. Consumers must treat songs/albums as sets keyed
//    by id, which Rust's own reader does (R180-196).
//  * artist_ids is omitted when empty (serde skip_serializing_if,
//    models.rs R201), emitted as string-or-null array otherwise.
// lib_parse_index reads the same shape back (unknown fields skipped,
// missing Vec fields default empty per R92-95 serde(default)); songs
// whose video_id text fails safe_id are dropped (R183) and a None
// hit.duration is backfilled from duration_secs (R186-188).
// Semantic equality is judged on parsed values: the harness parses a
// Rust-shaped literal, re-emits, re-parses, and compares records.
//
// Paper C export design (NOT implemented this round; exports must be
// called only from the goose_init/goose_call thread, which the Rust
// backend thread owns). A root struct cannot cross C, so Goose keeps a
// table of them, like playlist.goose:
//
//   var table: Library&[>..] = [];   // root refs, slot 0 = invalid
//
//   i64  v1lib_new(i64 has_disk) -> handle, 0 on failure
//   void v1lib_free(i64 h)                            -> drop handle
//   i64  v1lib_intern(i64 h, const u8[:] text) -> u64 id (0 if unsafe)
//   i64  v1lib_id_text(i64 h, u64 id, u8[:] buf, i64 cap) -> bytes needed
//   void v1lib_set_now(i64 h, i64 now_secs)
//   i64  v1lib_save_song(i64 h, u64 id, i64 now) -> downloads enqueued 0/1
//        (hit metadata arrives via v1lib_put_hit below)
//   void v1lib_put_hit(i64 h, u64 id, const u8[:] title, ...full SongHit)
//   i64  v1lib_save_album(i64 h, u64 album_id, i64 now) -> n downloads
//        (album page put first via v1lib_put_album, tracks included)
//   void v1lib_unsave_song(i64 h, u64 id, i64 now)
//   void v1lib_unsave_album(i64 h, u64 id, i64 now)
//   void v1lib_save_artist(i64 h, u64 id, i64 now)  -> cover kept 1/0
//   void v1lib_unsave_artist(i64 h, u64 id)
//   void v1lib_refresh_artist(i64 h, u64 id, i64 now)
//   i64  v1lib_song_saved(i64 h, u64 id) -> 1/0
//   i64  v1lib_downloaded(i64 h, u64 id, i64 has_loud, f64 loud,
//                         i64 has_dur, f64 dur)
//   void v1lib_download_failed(i64 h, u64 id, i64 now)
//   i64  v1lib_tick(i64 h, i64 now, u64* out_ids, i64 cap) -> n due jobs
//   i64  v1lib_next_wake(i64 h) -> seconds, -1 none
//   void v1lib_set_downloading(i64 h, i64 enabled)
//   void v1lib_clear_downloads(i64 h)
//   i64  v1lib_resume(i64 h, u64* out_ids, i64 cap) -> n
//   i64  v1lib_song_list(i64 h, u64* ghosts, i64 ng, u64* out, i64 cap) -> n
//   i64  v1lib_index_json(i64 h, u8[:] buf, i64 cap) -> bytes needed
//   i64  v1lib_open_index(i64 h, const u8[:] text) -> ok
//
// Job details (title/artist/album per download) cross via v1lib_job_at
// in the same out-param style; covers via v1lib_cover_at. The shell
// interns String ids, owns the real files, and treats counts/enqueues
// as decisions to act on, exactly as Rust hands back Effects (R47-60).

import vault;
import std;
import json;
import os;

// How long an unsaved song's file is kept in case it is saved again. (R33)
let GRACE: i64 = 60;
// A failed download is tried again after this long. (R35)
let RETRY_FIRST: i64 = 120;
// ...doubling each time up to this. (R36)
let RETRY_MAX: i64 = 3600;
// Fixed slots for SongRec.albums (album browse ids holding the song).
let ALBUMS_CAP = 16;
// Fixed slots for SongHit.artist_ids.
let ARTIST_IDS_CAP = 8;
// Fixed slots for AlbumPageRec.tracks and Effects.covers.
let TRACKS_CAP = 64;
let COVERS_CAP = 64;
// Unit separator joining SongHit.artists inside one buffer (see header).
let SEP: u8 = 31;

// Job (R40-45): a download for the backend to make. album Option -> flag.
struct Job {
    video_id:   u64,
    title:      u8[..256],
    title_len:  i64,
    artist:     u8[..256],
    artist_len: i64,
    has_album:  bool,
    album:      u8[..256],
    album_len:  i64,
}

// One cover URL to keep (Effects.covers entries, R52).
struct CoverRec {
    text:     u8[..256],
    text_len: i64,
}

// Effects (R49-53): downloads to start, covers to keep.
struct Effects {
    covers:       CoverRec[..64],
    covers_count: i64,
    downloads:    Job[>..],
}

fn fx_new() -> Effects {
    var fx: Effects = Effects { covers: [], covers_count: 0, downloads: [] };
    return fx;
}

fn fx_add_cover(fx: Effects&, s: const u8[:]) {
    if fx.covers_count >= COVERS_CAP { return; }
    buf_set(fx.covers[fx.covers_count].text, fx.covers[fx.covers_count].text_len, s);
    fx.covers_count++;
}

fn fx_add_cover_rec(fx: Effects&, text: u8[..256], len: i64) {
    if fx.covers_count >= COVERS_CAP { return; }
    fx.covers.resize(fx.covers_count + 1, CoverRec { text: [], text_len: 0 });
    buf_copy(fx.covers[fx.covers_count].text, fx.covers[fx.covers_count].text_len, text, len);
    fx.covers_count++;
}

fn fx_merge(dst: Effects&, src: Effects) {
    var i = 0;
    while i < src.downloads.len { dst.downloads.push(src.downloads[i]); i++; }
    var k = 0;
    while k < src.covers_count { fx_add_cover_rec(dst, src.covers[k].text, src.covers[k].text_len); k++; }
}

// --- records mirroring Rust field-for-field -------------------------------

// SongHit (yt-client models.rs R188-203). Options -> has_* flags;
// artists -> SEP-joined buffer + count (see header); artist_ids fixed.
struct SongHitRec {
    video_id:         u64,
    title:            u8[..256],
    title_len:        i64,
    artists:          u8[..256],
    artists_len:      i64,
    artists_count:    i64,
    has_album:        bool,
    album:            u8[..256],
    album_len:        i64,
    has_duration:     bool,
    duration:         u8[..256],
    duration_len:     i64,
    has_thumbnail:    bool,
    thumbnail:        u8[..256],
    thumb_len:        i64,
    has_artist_id:    bool,
    artist_id:        u64,
    has_album_id:     bool,
    album_id:         u64,
    artist_ids:       u64[..8],
    artist_ids_count: i64,
}

// SongRec (R71-82). albums: fixed album-id slots holding the song.
struct SongRec {
    hit:            SongHitRec,
    saved_at:       u64,
    direct:         bool,
    albums:         u64[..16],
    albums_count:   i64,
    downloaded:     bool,
    has_loudness:   bool,
    loudness_db:    f64,
    has_duration_s: bool,
    duration_secs:  f64,
}

// AlbumPage (yt-client pages.rs R61-70), tracks capped at TRACKS_CAP.
struct AlbumPageRec {
    browse_id:     u64,
    title:         u8[..256],
    title_len:     i64,
    artist:        u8[..256],
    artist_len:    i64,
    has_artist_id: bool,
    artist_id:     u64,
    meta:          u8[..256],
    meta_len:      i64,
    has_thumbnail: bool,
    thumbnail:     u8[..256],
    thumb_len:     i64,
    tracks:        SongHitRec[..64],
    tracks_count:  i64,
}

// AlbumRec (R85-88).
struct AlbumRec {
    page:     AlbumPageRec,
    saved_at: u64,
}

// Limbo entry (R121): a record plus the monotonic second it goes.
struct LimboRec {
    rec:   SongRec,
    until: i64,
}

// Retry entry (R130): tries so far and the monotonic second to retry.
struct RetryRec {
    id:    u64,
    tries: i64,
    at:    i64,
}

// The collection (R114-138). has_disk mirrors root non-empty (R502):
// an in-memory library makes no jobs. files/removed_files model the
// downloads directory (see header). now_secs is the injected wall clock.
root struct Library {
    has_disk:          bool,
    now_secs:          u64,
    songs:             SongRec[>..],
    albums:            AlbumRec[>..],
    limbo:             LimboRec[>..],
    vault_slot:        i64,
    inflight:          u64[>..],
    downloading:       bool,
    retry:             RetryRec[>..],
    version:           u64,
    song_order:        u64[>..],
    song_order_ver:    u64,
    song_order_ghosts: i64,
    song_order_ok:     bool,
    album_order:       u64[>..],
    album_order_ver:   u64,
    album_order_ok:    bool,
    files:             u64[>..],
    removed_files:     u64[>..],
}

// in_memory (R142-160): call on a fresh `Library { .. }`. Rust's
// Library { vault: ArtistVault } field becomes a slot in vault.goose's
// global table (root structs cannot nest or be returned; see there).
// has_disk=false mirrors the empty root; has_disk=true mirrors Rust's
// test library() (R908-912): behaves as if a disk were behind it.
fn lib_init(lib: Library&, has_disk: bool) {
    lib.has_disk = has_disk;
    lib.now_secs = 0;
    lib.vault_slot = vault_new(has_disk);
    lib.downloading = true;
}

fn lib_song_index(lib: Library&, id: u64) -> i64 {
    var i = 0;
    while i < lib.songs.len {
        if lib.songs[i].hit.video_id == id { return i; }
        i++;
    }
    return -1;
}

fn lib_album_index(lib: Library&, id: u64) -> i64 {
    var i = 0;
    while i < lib.albums.len {
        if lib.albums[i].page.browse_id == id { return i; }
        i++;
    }
    return -1;
}

fn lib_limbo_index(lib: Library&, id: u64) -> i64 {
    var i = 0;
    while i < lib.limbo.len {
        if lib.limbo[i].rec.hit.video_id == id { return i; }
        i++;
    }
    return -1;
}

fn lib_retry_index(lib: Library&, id: u64) -> i64 {
    var i = 0;
    while i < lib.retry.len {
        if lib.retry[i].id == id { return i; }
        i++;
    }
    return -1;
}

fn lib_inflight_has(lib: Library&, id: u64) -> bool {
    var i = 0;
    while i < lib.inflight.len {
        if lib.inflight[i] == id { return true; }
        i++;
    }
    return false;
}

fn lib_inflight_remove(lib: Library&, id: u64) {
    var i = 0;
    while i < lib.inflight.len {
        if lib.inflight[i] == id {
            var j = i;
            while j + 1 < lib.inflight.len { lib.inflight[j] = lib.inflight[j + 1]; j++; }
            lib.inflight.pop();
            return;
        }
        i++;
    }
}

fn lib_file_present(lib: Library&, id: u64) -> bool {
    var i = 0;
    while i < lib.files.len {
        if lib.files[i] == id { return true; }
        i++;
    }
    return false;
}

// remove_file (R445-449): modeled as dropping the id from files and
// logging the decision in removed_files, in order.
fn lib_remove_file(lib: Library&, id: u64) {
    var i = 0;
    while i < lib.files.len {
        if lib.files[i] == id {
            var j = i;
            while j + 1 < lib.files.len { lib.files[j] = lib.files[j + 1]; j++; }
            lib.files.pop();
            break;
        }
        i++;
    }
    lib.removed_files.push(id);
}

// removed-array pop-at helper for songs/albums/limbo/retry removals.
fn pop_at_songs(lib: Library&, idx: i64) {
    var i = idx;
    while i + 1 < lib.songs.len { lib.songs[i] = lib.songs[i + 1]; i++; }
    lib.songs.pop();
}

fn pop_at_limbo(lib: Library&, idx: i64) {
    var i = idx;
    while i + 1 < lib.limbo.len { lib.limbo[i] = lib.limbo[i + 1]; i++; }
    lib.limbo.pop();
}

fn pop_at_retry(lib: Library&, idx: i64) {
    var i = idx;
    while i + 1 < lib.retry.len { lib.retry[i] = lib.retry[i + 1]; i++; }
    lib.retry.pop();
}

// --- pure helpers ---------------------------------------------------------

// length_text (R818-826): seconds as m:ss, or h:mm:ss past the hour.
fn length_text(seconds: f64) -> u8[>..] {
    var s = seconds;
    if s < 0.0 { s = 0.0; }
    let total: u64 = (s + 0.5) as u64;
    let hours = total / 3600;
    let minutes = total / 60 % 60;
    let secs = total % 60;
    var out: u8[>..] = [];
    if hours > 0 {
        format(out, hours);
        out.push(':');
        if minutes < 10 { out.push('0'); }
        format(out, minutes);
        out.push(':');
        if secs < 10 { out.push('0'); }
        format(out, secs);
    } else {
        format(out, minutes);
        out.push(':');
        if secs < 10 { out.push('0'); }
        format(out, secs);
    }
    return out;
}

// Append text to a buffer (for building the SEP-joined artist list);
// the buffer grows by push, and dlen mirrors its length.
fn buf_append_text(dst: u8[..256]&, dlen: i64&, s: const u8[:]) {
    var i = 0;
    while i < s.len && dst.len < STR_CAP { dst.push(s[i]); i++; }
    dlen = dst.len;
}

// fill_gaps (R786-815): copy into song what other (same video_id) knows
// and song does not. Never overwrites. Returns whether anything changed.
fn fill_gaps(song: SongHitRec&, other: SongHitRec) -> bool {
    if song.video_id != other.video_id { return false; }
    var changed = false;
    if !song.has_album_id && other.has_album_id {
        song.has_album_id = true;
        song.album_id = other.album_id;
        // song.album = other.album.or(song.album.take()) (R793)
        if other.has_album {
            buf_copy(song.album, song.album_len, other.album, other.album_len);
            song.has_album = true;
        }
        changed = true;
    }
    if !song.has_album && other.has_album {
        buf_copy(song.album, song.album_len, other.album, other.album_len);
        song.has_album = true;
        changed = true;
    }
    if !song.has_duration && other.has_duration {
        buf_copy(song.duration, song.duration_len, other.duration, other.duration_len);
        song.has_duration = true;
        changed = true;
    }
    if !song.has_artist_id && other.has_artist_id {
        song.has_artist_id = true;
        song.artist_id = other.artist_id;
        changed = true;
    }
    if song.artists_count == 0 && other.artists_count > 0 {
        buf_copy(song.artists, song.artists_len, other.artists, other.artists_len);
        song.artists_count = other.artists_count;
        changed = true;
    }
    // R808: artist links only when the credit lists match exactly.
    if song.artist_ids_count == 0 && other.artist_ids_count > 0
        && buf_eq(song.artists, song.artists_len, buf_slice(other.artists, other.artists_len)) {
        song.artist_ids.resize(other.artist_ids_count, 0);
        var i = 0;
        while i < other.artist_ids_count && i < ARTIST_IDS_CAP {
            song.artist_ids[i] = other.artist_ids[i];
            i++;
        }
        song.artist_ids_count = other.artist_ids_count;
        changed = true;
    }
    if !song.has_thumbnail && other.has_thumbnail {
        buf_copy(song.thumbnail, song.thumb_len, other.thumbnail, other.thumb_len);
        song.has_thumbnail = true;
        changed = true;
    }
    return changed;
}

// --- queries ---------------------------------------------------------------

// changed (R415-419) minus the index write: version bump is the decision;
// persisting lib_index_json is the shell's (see header).
fn lib_changed(lib: Library&) {
    lib.version += 1;
}

// song_saved (R283-285): liked on its own, not merely album-held.
fn lib_song_saved(lib: Library&, id: u64) -> bool {
    let i = lib_song_index(lib, id);
    if i < 0 { return false; }
    return lib.songs[i].direct;
}

fn lib_song_exists(lib: Library&, id: u64) -> bool {
    return lib_song_index(lib, id) >= 0;
}

fn lib_limbo_exists(lib: Library&, id: u64) -> bool {
    return lib_limbo_index(lib, id) >= 0;
}

// album_count (R287-289).
fn lib_album_count(lib: Library&) -> i64 {
    return lib.albums.len;
}

// ids (R277-279 / refresh_ids R421-432): the direct-saved song ids.
fn lib_ids_songs(lib: Library&) -> u64[>..] {
    var out: u64[>..] = [];
    var i = 0;
    while i < lib.songs.len {
        if lib.songs[i].direct { out.push(lib.songs[i].hit.video_id); }
        i++;
    }
    return out;
}

fn lib_ids_albums(lib: Library&) -> u64[>..] {
    var out: u64[>..] = [];
    var i = 0;
    while i < lib.albums.len { out.push(lib.albums[i].page.browse_id); i++; }
    return out;
}

fn lib_ids_artists(lib: Library&) -> u64[>..] {
    // vault_ids takes ArtistVault&; lib.vault is a field of a root struct.
    var out: u64[>..] = [];
    var i = 0;
    while i < vault_at(lib.vault_slot).entries.len { out.push(vault_at(lib.vault_slot).entries[i].id); i++; }
    return out;
}

fn ids_contains(xs: u64[:], id: u64) -> bool {
    var i = 0;
    while i < xs.len {
        if xs[i] == id { return true; }
        i++;
    }
    return false;
}

// song_list (R293-320): liked songs newest first, plus ghosts (just
// unliked, still on screen) from songs and limbo. Cached on
// (version, ghosts.len) exactly as Rust (R294).
fn lib_song_list(lib: Library&, ghosts: u64[:]) -> u64[>..] {
    let key_ok = lib.song_order_ok && lib.song_order_ver == lib.version
        && lib.song_order_ghosts == ghosts.len;
    if !key_ok {
        var recs: SongRec[>..] = [];
        var i = 0;
        while i < lib.songs.len {
            let r = lib.songs[i];
            if r.direct || ids_contains(ghosts, r.hit.video_id) { recs.push(r); }
            i++;
        }
        var k = 0;
        while k < lib.limbo.len {
            let r = lib.limbo[k].rec;
            if ids_contains(ghosts, r.hit.video_id) { recs.push(r); }
            k++;
        }
        // Sort: saved_at desc, title asc, video_id asc. (R307-312)
        var a = 1;
        while a < recs.len {
            let key = recs[a];
            var b = a - 1;
            while b >= 0 {
                let x = recs[b];
                var before = false;
                if key.saved_at > x.saved_at { before = true; }
                else if key.saved_at == x.saved_at {
                    let c = buf_cmp(key.hit.title, key.hit.title_len, x.hit.title, x.hit.title_len);
                    if c < 0 { before = true; }
                    else if c == 0 && key.hit.video_id < x.hit.video_id { before = true; }
                }
                if !before { break; }
                recs[b + 1] = recs[b];
                b--;
            }
            recs[b + 1] = key;
            a++;
        }
        lib.song_order.clear();
        var m = 0;
        while m < recs.len { lib.song_order.push(recs[m].hit.video_id); m++; }
        lib.song_order_ver = lib.version;
        lib.song_order_ghosts = ghosts.len;
        lib.song_order_ok = true;
    }
    var out: u64[>..] = [];
    out.append(lib.song_order[..]);
    return out;
}

// albums (R368-376): album ids, newest first (Goose returns the order;
// the shell reads AlbumRecs by id). Cached variant in albums_between.
fn lib_album_order(lib: Library&) -> u64[>..] {
    var recs: AlbumRec[>..] = [];
    var i = 0;
    while i < lib.albums.len { recs.push(lib.albums[i]); i++; }
    var a = 1;
    while a < recs.len {
        let key = recs[a];
        var b = a - 1;
        while b >= 0 {
            let x = recs[b];
            var before = false;
            if key.saved_at > x.saved_at { before = true; }
            else if key.saved_at == x.saved_at
                && buf_cmp(key.page.title, key.page.title_len, x.page.title, x.page.title_len) < 0 { before = true; }
            if !before { break; }
            recs[b + 1] = recs[b];
            b--;
        }
        recs[b + 1] = key;
        a++;
    }
    var out: u64[>..] = [];
    var m = 0;
    while m < recs.len { out.push(recs[m].page.browse_id); m++; }
    return out;
}

// albums_between (R380-395): ids in [from, to), clamped, from the cached
// ordering rebuilt only when the version changes.
fn lib_albums_between(lib: Library&, from: i64, to: i64) -> u64[>..] {
    if !lib.album_order_ok || lib.album_order_ver != lib.version {
        lib.album_order = lib_album_order(lib);
        lib.album_order_ver = lib.version;
        lib.album_order_ok = true;
    }
    var hi = to;
    if hi > lib.album_order.len { hi = lib.album_order.len; }
    var lo = from;
    if lo > hi { lo = hi; }
    if lo < 0 { lo = 0; }
    var out: u64[>..] = [];
    var i = lo;
    while i < hi { out.push(lib.album_order[i]); i++; }
    return out;
}

// song_hit (R323-328) / song_hits (R331-333) / album_page (R397-399):
// (value, ok) pairs returning copies (Rust returns references).
fn lib_song_hit(lib: Library&, id: u64) -> SongHitRec, bool {
    var blank: SongHitRec = SongHitRec { video_id: 0, title: [], title_len: 0,
        artists:       [], artists_len: 0, artists_count: 0, has_album: false,
        album:         [], album_len: 0, has_duration: false, duration: [], duration_len: 0,
        has_thumbnail: false, thumbnail: [], thumb_len: 0, has_artist_id: false,
        artist_id: 0, has_album_id: false, album_id: 0, artist_ids: [], artist_ids_count: 0 };
    let i = lib_song_index(lib, id);
    if i >= 0 { return lib.songs[i].hit, true; }
    let k = lib_limbo_index(lib, id);
    if k >= 0 { return lib.limbo[k].rec.hit, true; }
    return blank, false;
}

fn lib_album_page(lib: Library&, id: u64) -> AlbumPageRec, bool {
    var blank: AlbumPageRec = AlbumPageRec { browse_id: 0, title: [], title_len: 0,
        artist: [], artist_len: 0, has_artist_id: false, artist_id: 0,
        meta:   [], meta_len: 0, has_thumbnail: false, thumbnail: [], thumb_len: 0,
        tracks: [], tracks_count: 0 };
    let i = lib_album_index(lib, id);
    if i >= 0 { return lib.albums[i].page, true; }
    return blank, false;
}

// local (R402-411): the downloaded file is there to play. Modeled on
// lib.files (see header). (value, ok) = (downloaded-and-present, true).
fn lib_local_ok(lib: Library&, id: u64) -> bool {
    let i = lib_song_index(lib, id);
    if i < 0 || !lib.songs[i].downloaded { return false; }
    return lib_file_present(lib, id);
}

// fill_in (R337-351): fill gaps in saved (and limbo) songs from fresher
// copies. Writes only on a change in Rust; here the version bump (and
// thus the shell's index write) happens on exactly that condition.
// Limbo fills do not count as changed (R343-345), matching Rust.
fn lib_fill_in(lib: Library&, hits: SongHitRec[:]) {
    var changed = false;
    var i = 0;
    while i < hits.len {
        let h = hits[i];
        let si = lib_song_index(lib, h.video_id);
        if si >= 0 {
            if fill_gaps(lib.songs[si].hit, h) { changed = true; }
        }
        let li = lib_limbo_index(lib, h.video_id);
        if li >= 0 { fill_gaps(lib.limbo[li].rec.hit, h); }
        i++;
    }
    if changed { lib_changed(lib); }
}

// set_length (R354-365): kept on a saved song whose list gave no length.
fn lib_set_length(lib: Library&, id: u64, text: const u8[:]) {
    let i = lib_song_index(lib, id);
    if i < 0 { return; }
    if lib.songs[i].hit.has_duration { return; }
    buf_set(lib.songs[i].hit.duration, lib.songs[i].hit.duration_len, text);
    lib.songs[i].hit.has_duration = true;
    lib_changed(lib);
}

// --- changing --------------------------------------------------------------

// job_for (R500-512): a download job unless downloads are off, one is
// already in flight, or there is no disk behind the library.
fn lib_job_for(lib: Library&, rec: SongRec) -> Job, bool {
    var blank: Job = Job { video_id: 0, title: [], title_len: 0, artist: [], artist_len: 0,
        has_album: false, album: [], album_len: 0 };
    let id = rec.hit.video_id;
    if !lib.downloading || lib_inflight_has(lib, id) || !lib.has_disk { return blank, false; }
    lib.inflight.push(id);
    var job: Job = Job { video_id: id, title: rec.hit.title, title_len: rec.hit.title_len,
        artist: [], artist_len: 0, has_album: rec.hit.has_album,
        album: rec.hit.album, album_len: rec.hit.album_len };
    // artists.join(", ") (R509): SEP-joined buffer, SEP -> ", ".
    var ab: u8[>..] = [];
    var i = 0;
    while i < rec.hit.artists_len {
        let c = rec.hit.artists[i];
        if c == SEP { ab.push(','); ab.push(' '); }
        else { ab.push(c); }
        i++;
    }
    buf_set(job.artist, job.artist_len, ab);
    return job, true;
}

// sweep (R714-725): remove files of songs whose minute is up. Exported
// (lib_) because Rust tests call the private sweep from inside the module.
fn lib_sweep(lib: Library&, now: i64) {
    var expired: u64[>..] = [];
    var i = 0;
    while i < lib.limbo.len {
        if lib.limbo[i].until <= now { expired.push(lib.limbo[i].rec.hit.video_id); }
        i++;
    }
    var k = 0;
    while k < expired.len {
        let id = expired[k];
        let idx = lib_limbo_index(lib, id);
        if idx >= 0 { pop_at_limbo(lib, idx); }
        lib_remove_file(lib, id);
        k++;
    }
}

// doom (R515-519): move a song out of the collection into limbo.
fn lib_doom(lib: Library&, id: u64, now: i64) {
    let i = lib_song_index(lib, id);
    if i < 0 { return; }
    let rec = lib.songs[i];
    pop_at_songs(lib, i);
    lib.limbo.push(LimboRec { rec: rec, until: now + GRACE });
}

// insert_song (R452-498): put hit in the collection (not persisted).
// album=0 means no album (Rust Option<&str> None). unsafe id 0 refused
// (Rust safe_id gate, R455; the intern table only yields safe texts).
fn lib_insert_song(lib: Library&, hit: SongHitRec, direct: bool, album: u64) -> Effects {
    var fx = fx_new();
    let id = hit.video_id;
    if id == 0 { return fx; }
    let existing = lib_song_index(lib, id);
    if existing >= 0 {
        if direct { lib.songs[existing].direct = true; }
        if album != 0 {
            var held = false;
            var i = 0;
            while i < lib.songs[existing].albums_count {
                if lib.songs[existing].albums[i] == album { held = true; }
                i++;
            }
            if !held && lib.songs[existing].albums_count < ALBUMS_CAP {
                lib.songs[existing].albums.resize(lib.songs[existing].albums_count + 1, 0);
                lib.songs[existing].albums[lib.songs[existing].albums_count] = album;
                lib.songs[existing].albums_count++;
            }
        }
        return fx;
    }
    var rec: SongRec = SongRec { hit: hit, saved_at: lib.now_secs, direct: direct,
        albums: [], albums_count: 0, downloaded: false, has_loudness: false,
        loudness_db: 0.0, has_duration_s: false, duration_secs: 0.0 };
    let li = lib_limbo_index(lib, id);
    if li >= 0 {
        // Saved again inside the minute: the file is still there (R467-474).
        rec = lib.limbo[li].rec;
        pop_at_limbo(lib, li);
        rec.direct = direct;
        rec.albums_count = 0;
        rec.saved_at = lib.now_secs;
    }
    if album != 0 && rec.albums_count < ALBUMS_CAP {
        rec.albums.resize(rec.albums_count + 1, 0);
        rec.albums[rec.albums_count] = album;
        rec.albums_count++;
    }
    // (R489): a kept file that is no longer there does not count.
    if rec.downloaded && lib.has_disk && !lib_file_present(lib, id) { rec.downloaded = false; }
    if !rec.downloaded {
        let job, ok = lib_job_for(lib, rec);
        if ok { fx.downloads.push(job); }
    }
    if hit.has_thumbnail { fx_add_cover_rec(fx, hit.thumbnail, hit.thumb_len); }
    lib.songs.push(rec);
    return fx;
}

// save_song (R521-526).
fn lib_save_song(lib: Library&, hit: SongHitRec, now: i64) -> Effects {
    lib_sweep(lib, now);
    let fx = lib_insert_song(lib, hit, true, 0);
    lib_changed(lib);
    return fx;
}

// unsave_song (R530-542): unlike; the file stays while an album holds it.
fn lib_unsave_song(lib: Library&, id: u64, now: i64) {
    var held = false;
    let i = lib_song_index(lib, id);
    if i >= 0 {
        lib.songs[i].direct = false;
        held = lib.songs[i].albums_count > 0;
    }
    if !held { lib_doom(lib, id, now); }
    lib_changed(lib);
}

// save_album (R544-572): every track saved (not liked), page stored.
// Re-saving keeps the album's saved_at (R559-562).
fn lib_save_album(lib: Library&, page: AlbumPageRec, now: i64) -> Effects {
    lib_sweep(lib, now);
    var fx = fx_new();
    var t = 0;
    while t < page.tracks_count {
        var hit = page.tracks[t];
        // The page knows the album, link and cover the track may lack.
        if !hit.has_album {
            buf_copy(hit.album, hit.album_len, page.title, page.title_len);
            hit.has_album = true;
        }
        if !hit.has_album_id { hit.has_album_id = true; hit.album_id = page.browse_id; }
        if !hit.has_thumbnail {
            buf_copy(hit.thumbnail, hit.thumb_len, page.thumbnail, page.thumb_len);
            hit.has_thumbnail = page.has_thumbnail;
        }
        fx_merge(fx, lib_insert_song(lib, hit, false, page.browse_id));
        t++;
    }
    if page.has_thumbnail { fx_add_cover_rec(fx, page.thumbnail, page.thumb_len); }
    var saved_at = lib.now_secs;
    let idx = lib_album_index(lib, page.browse_id);
    if idx >= 0 { saved_at = lib.albums[idx].saved_at; }
    var rec: AlbumRec = AlbumRec { page: page, saved_at: saved_at };
    if idx >= 0 { lib.albums[idx] = rec; } else { lib.albums.push(rec); }
    lib_changed(lib);
    return fx;
}

// unsave_album (R575-592): songs saved only for its sake leave too.
fn lib_unsave_album(lib: Library&, id: u64, now: i64) {
    let idx = lib_album_index(lib, id);
    if idx < 0 { return; }
    let rec = lib.albums[idx];
    var i = idx;
    while i + 1 < lib.albums.len { lib.albums[i] = lib.albums[i + 1]; i++; }
    lib.albums.pop();
    var t = 0;
    while t < rec.page.tracks_count {
        let tid = rec.page.tracks[t].video_id;
        let si = lib_song_index(lib, tid);
        var orphan = false;
        if si >= 0 {
            // retain(|a| a != id) (R582)
            var w = 0;
            var r = 0;
            while r < lib.songs[si].albums_count {
                if lib.songs[si].albums[r] != id {
                    lib.songs[si].albums[w] = lib.songs[si].albums[r];
                    w++;
                }
                r++;
            }
            lib.songs[si].albums_count = w;
            orphan = lib.songs[si].albums_count == 0 && !lib.songs[si].direct;
        }
        if orphan { lib_doom(lib, tid, now); }
        t++;
    }
    lib_changed(lib);
}

// save_artist (R594-601): the vault keeps the page; cover comes back.
fn lib_save_artist(lib: Library&, page: ArtistPageRec) -> Effects {
    let has_cover = vault_save(vault_at(lib.vault_slot), page, lib.now_secs);
    lib_changed(lib);
    var fx = fx_new();
    if has_cover { fx_add_cover_rec(fx, page.thumbnail, page.thumb_len); }
    return fx;
}

// unsave_artist (R603-606).
fn lib_unsave_artist(lib: Library&, id: u64) {
    vault_remove(vault_at(lib.vault_slot), id);
    lib_changed(lib);
}

// refresh_artist (R609-616): only a saved artist is refreshed; the id
// set is unchanged so no `changed`, but version still bumps (R615).
fn lib_refresh_artist(lib: Library&, page: ArtistPageRec) {
    if !vault_contains(vault_at(lib.vault_slot), page.id) { return; }
    vault_refresh(vault_at(lib.vault_slot), page, lib.now_secs);
    lib.version += 1;
}

// --- downloads ---------------------------------------------------------------

// set_downloading (R622-631). Turning on fetches nothing by itself.
fn lib_set_downloading(lib: Library&, enabled: bool) {
    if lib.downloading == enabled { return; }
    lib.downloading = enabled;
    if !enabled {
        lib.inflight.clear();
        lib.retry.clear();
    }
}

// clear_downloads (R635-649): final. Limbo goes too; with no disk there
// is no folder, but the in-memory file set is still emptied (R642-644
// guards only the real syscall, which has no modeled counterpart, so
// files/removed state is cleared either way — noted scope difference:
// Rust in-memory library has no files to clear, so this is observably
// identical through lib.files).
fn lib_clear_downloads(lib: Library&) {
    lib.inflight.clear();
    lib.retry.clear();
    lib.limbo.clear();
    var k = 0;
    while k < lib.files.len { lib.removed_files.push(lib.files[k]); k++; }
    lib.files.clear();
    var i = 0;
    while i < lib.songs.len { lib.songs[i].downloaded = false; i++; }
    lib_changed(lib);
}

// resume (R652-665): jobs for every saved song with no file yet.
fn lib_resume(lib: Library&) -> Effects {
    var fx = fx_new();
    if !lib.downloading { return fx; }
    var pending: SongRec[>..] = [];
    var i = 0;
    while i < lib.songs.len {
        if !lib.songs[i].downloaded { pending.push(lib.songs[i]); }
        i++;
    }
    var k = 0;
    while k < pending.len {
        let job, ok = lib_job_for(lib, pending[k]);
        if ok { fx.downloads.push(job); }
        k++;
    }
    return fx;
}

// downloaded (R670-698). has_* pair with the Option<f64> arguments;
// Some replaces, None keeps (R682-683). The modeled file appears in
// lib.files exactly where Rust's download leaves it on disk.
fn lib_downloaded(lib: Library&, id: u64, has_loud: bool, loud: f64, has_dur: bool, dur: f64) {
    lib_inflight_remove(lib, id);
    let ri = lib_retry_index(lib, id);
    if ri >= 0 { pop_at_retry(lib, ri); }
    if !lib.downloading {
        lib_remove_file(lib, id);
        return;
    }
    let i = lib_song_index(lib, id);
    if i >= 0 {
        lib.songs[i].downloaded = true;
        if has_loud { lib.songs[i].loudness_db = loud; lib.songs[i].has_loudness = true; }
        if has_dur { lib.songs[i].duration_secs = dur; lib.songs[i].has_duration_s = true; }
        if !lib.songs[i].hit.has_duration && lib.songs[i].has_duration_s {
            let text = length_text(lib.songs[i].duration_secs);
            buf_set(lib.songs[i].hit.duration, lib.songs[i].hit.duration_len, text);
            lib.songs[i].hit.has_duration = true;
        }
        if !lib_file_present(lib, id) { lib.files.push(id); }
        lib_changed(lib);
        return;
    }
    let li = lib_limbo_index(lib, id);
    if li >= 0 {
        lib.limbo[li].rec.downloaded = true;
        if has_loud { lib.limbo[li].rec.loudness_db = loud; lib.limbo[li].rec.has_loudness = true; }
        if has_dur { lib.limbo[li].rec.duration_secs = dur; lib.limbo[li].rec.has_duration_s = true; }
        if !lib_file_present(lib, id) { lib.files.push(id); }
        return;
    }
    // Nobody wants it any more (R694-697).
    lib_remove_file(lib, id);
}

// download_failed (R701-709): retry after RETRY_FIRST doubling per try,
// capped at RETRY_MAX (wait = min(120 * 2^min(tries,6), 3600)).
fn lib_download_failed(lib: Library&, id: u64, now: i64) {
    lib_inflight_remove(lib, id);
    if lib_song_index(lib, id) < 0 { return; }
    let ri = lib_retry_index(lib, id);
    var tries: i64 = 0;
    if ri >= 0 { tries = lib.retry[ri].tries; }
    var pow2: i64 = 1;
    var e = tries;
    if e > 6 { e = 6; }
    var k = 0;
    while k < e { pow2 *= 2; k++; }
    var wait = RETRY_FIRST * pow2;
    if wait > RETRY_MAX { wait = RETRY_MAX; }
    if ri >= 0 {
        lib.retry[ri].tries = tries + 1;
        lib.retry[ri].at = now + wait;
    } else {
        lib.retry.push(RetryRec { id: id, tries: tries + 1, at: now + wait });
    }
}

// tick (R728-750): sweep expired limbo, then jobs due for retry.
fn lib_tick(lib: Library&, now: i64) -> Effects {
    if lib.limbo.len > 0 { lib_sweep(lib, now); }
    var fx = fx_new();
    if lib.retry.len > 0 {
        var due: u64[>..] = [];
        var i = 0;
        while i < lib.retry.len {
            if lib.retry[i].at <= now && !lib_inflight_has(lib, lib.retry[i].id) {
                due.push(lib.retry[i].id);
            }
            i++;
        }
        var k = 0;
        while k < due.len {
            let id = due[k];
            let si = lib_song_index(lib, id);
            if si >= 0 {
                let job, ok = lib_job_for(lib, lib.songs[si]);
                if ok { fx.downloads.push(job); }
            } else {
                let ri = lib_retry_index(lib, id);
                if ri >= 0 { pop_at_retry(lib, ri); }
            }
            k++;
        }
    }
    return fx;
}

// next_wake (R753-764): earliest limbo deadline or retry time (retries
// already in flight excluded). -1 = None.
fn lib_next_wake(lib: Library&) -> i64 {
    var best: i64 = -1;
    var i = 0;
    while i < lib.limbo.len {
        let u = lib.limbo[i].until;
        if best < 0 || u < best { best = u; }
        i++;
    }
    var k = 0;
    while k < lib.retry.len {
        if !lib_inflight_has(lib, lib.retry[k].id) {
            let at = lib.retry[k].at;
            if best < 0 || at < best { best = at; }
        }
        k++;
    }
    return best;
}

// settle (R767-773): skip every wait; limbo files go now.
fn lib_settle(lib: Library&) {
    var doomed: u64[>..] = [];
    var i = 0;
    while i < lib.limbo.len { doomed.push(lib.limbo[i].rec.hit.video_id); i++; }
    lib.limbo.clear();
    var k = 0;
    while k < doomed.len { lib_remove_file(lib, doomed[k]); k++; }
}

// cover_key (store.rs R121-128): FNV-1a 64 hash of the URL. Rust formats
// it as 16 hex digits; Goose keeps the u64 (formatting is the shell's).
fn cover_key_hash(s: const u8[:]) -> u64 {
    var hash: u64 = 0xcbf29ce484222325;
    var i = 0;
    while i < s.len {
        hash ^= s[i];
        hash *= 0x100000001b3;
        i++;
    }
    return hash;
}

// sweep_disk (R217-272), modeled: present_files is the downloads/
// listing (song ids), present_covers the covers/ listing (cover_key
// hashes). Returns (removed file ids, removed cover hashes) and updates
// lib.files and Downloaded flags as Rust does (R217-247, R248-271).
fn lib_sweep_disk(lib: Library&, present_files: u64[:], present_covers: u64[:])
    -> u64[>..], u64[>..] {
    var removed_files: u64[>..] = [];
    var owned:         u64[>..] = [];
    var i = 0;
    while i < present_files.len {
        let id = present_files[i];
        let si = lib_song_index(lib, id);
        if si >= 0 && lib.songs[si].downloaded {
            owned.push(id);
        } else {
            removed_files.push(id);
        }
        i++;
    }
    var s = 0;
    while s < lib.songs.len {
        if lib.songs[s].downloaded && !ids_contains(owned, lib.songs[s].hit.video_id) {
            lib.songs[s].downloaded = false;
        }
        s++;
    }
    lib.files.clear();
    var k = 0;
    while k < owned.len { lib.files.push(owned[k]); k++; }
    var used: u64[>..] = [];
    var a = 0;
    while a < lib.songs.len {
        let h = lib.songs[a].hit;
        if h.has_thumbnail { used.push(cover_key_hash(buf_slice(h.thumbnail, h.thumb_len))); }
        a++;
    }
    var b = 0;
    while b < lib.albums.len {
        let p = lib.albums[b].page;
        if p.has_thumbnail { used.push(cover_key_hash(buf_slice(p.thumbnail, p.thumb_len))); }
        b++;
    }
    var c = 0;
    while c < vault_at(lib.vault_slot).entries.len {
        let e = vault_at(lib.vault_slot).entries[c];
        if e.has_thumb { used.push(cover_key_hash(buf_slice(e.thumbnail, e.thumb_len))); }
        c++;
    }
    var removed_covers: u64[>..] = [];
    var m = 0;
    while m < present_covers.len {
        if !ids_contains(used, present_covers[m]) { removed_covers.push(present_covers[m]); }
        m++;
    }
    return removed_files, removed_covers;
}

// --- JSON index (see header for compatibility notes) ----------------------

fn json_opt_str(out: u8[>..]&, has: bool, text: u8[..256], len: i64) {
    if has { json::format_string(out, buf_slice(text, len)); }
    else { out.append("null"); }
}

fn json_id(out: u8[>..]&, id: u64) {
    json::format_string(out, vault_id_text(id));
}

fn json_opt_id(out: u8[>..]&, has: bool, id: u64) {
    if has { json_id(out, id); } else { out.append("null"); }
}

fn json_f64_opt(out: u8[>..]&, has: bool, v: f64) {
    if has { json::format_number(out, v); } else { out.append("null"); }
}

fn hit_json(out: u8[>..]&, h: SongHitRec) {
    out.push('{');
    json::format_key(out, "video_id"); json_id(out, h.video_id);
    out.push(','); json::format_key(out, "title"); json::format_string(out, buf_slice(h.title, h.title_len));
    out.push(','); json::format_key(out, "artists");
    out.push('[');
    if h.artists_count > 0 {
        var start = 0;
        var count = 0;
        var i = 0;
        while i <= h.artists_len {
            if i == h.artists_len || h.artists[i] == SEP {
                if count > 0 { out.push(','); }
                json::format_string(out, h.artists[start..i]);
                count++;
                start = i + 1;
            }
            i++;
        }
    }
    out.push(']');
    out.push(','); json::format_key(out, "album"); json_opt_str(out, h.has_album, h.album, h.album_len);
    out.push(','); json::format_key(out, "duration"); json_opt_str(out, h.has_duration, h.duration, h.duration_len);
    out.push(','); json::format_key(out, "thumbnail"); json_opt_str(out, h.has_thumbnail, h.thumbnail, h.thumb_len);
    out.push(','); json::format_key(out, "artist_id"); json_opt_id(out, h.has_artist_id, h.artist_id);
    out.push(','); json::format_key(out, "album_id"); json_opt_id(out, h.has_album_id, h.album_id);
    if h.artist_ids_count > 0 {
        out.push(','); json::format_key(out, "artist_ids");
        out.push('[');
        var k = 0;
        while k < h.artist_ids_count {
            if k > 0 { out.push(','); }
            json_opt_id(out, h.artist_ids[k] != 0, h.artist_ids[k]);
            k++;
        }
        out.push(']');
    }
    out.push('}');
}

fn album_page_json(out: u8[>..]&, p: AlbumPageRec) {
    out.push('{');
    json::format_key(out, "browse_id"); json_id(out, p.browse_id);
    out.push(','); json::format_key(out, "title"); json::format_string(out, buf_slice(p.title, p.title_len));
    out.push(','); json::format_key(out, "artist"); json::format_string(out, buf_slice(p.artist, p.artist_len));
    out.push(','); json::format_key(out, "artist_id"); json_opt_id(out, p.has_artist_id, p.artist_id);
    out.push(','); json::format_key(out, "meta"); json::format_string(out, buf_slice(p.meta, p.meta_len));
    out.push(','); json::format_key(out, "thumbnail"); json_opt_str(out, p.has_thumbnail, p.thumbnail, p.thumb_len);
    out.push(','); json::format_key(out, "tracks");
    out.push('[');
    var t = 0;
    while t < p.tracks_count {
        if t > 0 { out.push(','); }
        hit_json(out, p.tracks[t]);
        t++;
    }
    out.push(']');
    out.push('}');
}

// write_index (R434-443) content: IndexRef { songs, albums } (R100-104).
fn lib_index_json(lib: Library&) -> u8[>..] {
    var out: u8[>..] = [];
    out.append("{\"songs\":[");
    var i = 0;
    while i < lib.songs.len {
        if i > 0 { out.push(','); }
        let r = lib.songs[i];
        out.push('{');
        json::format_key(out, "hit"); hit_json(out, r.hit);
        out.push(','); json::format_key(out, "saved_at"); json::format_int(out, r.saved_at as! i64);
        out.push(','); json::format_key(out, "direct"); json::format_bool(out, r.direct);
        out.push(','); json::format_key(out, "albums");
        out.push('[');
        var k = 0;
        while k < r.albums_count {
            if k > 0 { out.push(','); }
            json_id(out, r.albums[k]);
            k++;
        }
        out.push(']');
        out.push(','); json::format_key(out, "downloaded"); json::format_bool(out, r.downloaded);
        out.push(','); json::format_key(out, "loudness_db"); json_f64_opt(out, r.has_loudness, r.loudness_db);
        out.push(','); json::format_key(out, "duration_secs"); json_f64_opt(out, r.has_duration_s, r.duration_secs);
        out.push('}');
        i++;
    }
    out.append("],\"albums\":[");
    var a = 0;
    while a < lib.albums.len {
        if a > 0 { out.push(','); }
        let r = lib.albums[a];
        out.push('{');
        json::format_key(out, "page"); album_page_json(out, r.page);
        out.push(','); json::format_key(out, "saved_at"); json::format_int(out, r.saved_at as! i64);
        out.push('}');
        a++;
    }
    out.append("]}");
    return out;
}

// --- parsing (inverse of the above; mirrors open() decisions R180-196) ---

fn node_opt_string(n: json::Node?) -> const u8[:], bool {
    return json::as_string(n);
}

fn node_id(n: json::Node?) -> u64 {
    let s, ok = json::as_string(n);
    if !ok { return 0; }
    return vault_intern(s);
}

fn parse_hit(node: json::Node?) -> SongHitRec {
    var h: SongHitRec = SongHitRec { video_id: 0, title: [], title_len: 0,
        artists:       [], artists_len: 0, artists_count: 0, has_album: false,
        album:         [], album_len: 0, has_duration: false, duration: [], duration_len: 0,
        has_thumbnail: false, thumbnail: [], thumb_len: 0, has_artist_id: false,
        artist_id: 0, has_album_id: false, album_id: 0, artist_ids: [], artist_ids_count: 0 };
    h.video_id = node_id(json::member(node, "video_id"));
    let t, ok_t = node_opt_string(json::member(node, "title"));
    if ok_t { buf_set(h.title, h.title_len, t); }
    let arts = json::member(node, "artists");
    if arts {
        json::each(arts) { a =>
            let s, ok_s = json::as_string(a);
            if ok_s {
                if h.artists_count > 0 { buf_append_text(h.artists, h.artists_len, [SEP]); }
                buf_append_text(h.artists, h.artists_len, s);
                h.artists_count++;
            }
        };
    }
    let al, ok_al = node_opt_string(json::member(node, "album"));
    if ok_al { buf_set(h.album, h.album_len, al); h.has_album = true; }
    let du, ok_du = node_opt_string(json::member(node, "duration"));
    if ok_du { buf_set(h.duration, h.duration_len, du); h.has_duration = true; }
    let th, ok_th = node_opt_string(json::member(node, "thumbnail"));
    if ok_th { buf_set(h.thumbnail, h.thumb_len, th); h.has_thumbnail = true; }
    let aid = node_id(json::member(node, "artist_id"));
    if aid != 0 { h.has_artist_id = true; h.artist_id = aid; }
    let bid = node_id(json::member(node, "album_id"));
    if bid != 0 { h.has_album_id = true; h.album_id = bid; }
    let aids = json::member(node, "artist_ids");
    if aids {
        json::each(aids) { a =>
            if h.artist_ids_count < ARTIST_IDS_CAP {
                h.artist_ids.resize(h.artist_ids_count + 1, 0);
                h.artist_ids[h.artist_ids_count] = node_id(a);
                h.artist_ids_count++;
            }
        };
    }
    return h;
}

fn parse_album_page(node: json::Node?) -> AlbumPageRec {
    var p: AlbumPageRec = AlbumPageRec { browse_id: 0, title: [], title_len: 0,
        artist: [], artist_len: 0, has_artist_id: false, artist_id: 0,
        meta:   [], meta_len: 0, has_thumbnail: false, thumbnail: [], thumb_len: 0,
        tracks: [], tracks_count: 0 };
    p.browse_id = node_id(json::member(node, "browse_id"));
    let t, ok_t = node_opt_string(json::member(node, "title"));
    if ok_t { buf_set(p.title, p.title_len, t); }
    let ar, ok_ar = node_opt_string(json::member(node, "artist"));
    if ok_ar { buf_set(p.artist, p.artist_len, ar); }
    let aid = node_id(json::member(node, "artist_id"));
    if aid != 0 { p.has_artist_id = true; p.artist_id = aid; }
    let m, ok_m = node_opt_string(json::member(node, "meta"));
    if ok_m { buf_set(p.meta, p.meta_len, m); }
    let th, ok_th = node_opt_string(json::member(node, "thumbnail"));
    if ok_th { buf_set(p.thumbnail, p.thumb_len, th); p.has_thumbnail = true; }
    let tracks = json::member(node, "tracks");
    if tracks {
        json::each(tracks) { tr =>
            if p.tracks_count < TRACKS_CAP {
                p.tracks.resize(p.tracks_count + 1, parse_hit(tr));
                p.tracks_count++;
            }
        };
    }
    return p;
}

// Parse a library.json text into songs/albums (open(), R164-205 minus the
// disk sweep and vault open, which the shell sequences). False on
// malformed JSON (Rust keeps the bad file aside and starts empty,
// R170-175; the file handling is the shell's, the empty start is here).
fn lib_parse_index(lib: Library&, text: const u8[:]) -> bool {
    var doc:     json::Node[>..] = [];
    var decoded: u8[>..]         = [];
    let root, err = json::parse(text, doc, decoded);
    if !root {
        lib.songs.clear();
        lib.albums.clear();
        return false;
    }
    lib.songs.clear();
    lib.albums.clear();
    let songs = json::member(root, "songs");
    if songs {
        json::each(songs) { sn =>
            var rec: SongRec = SongRec { hit: parse_hit(json::member(sn, "hit")),
                saved_at:   0, direct: false, albums: [], albums_count: 0,
                downloaded: false, has_loudness: false, loudness_db: 0.0,
                has_duration_s: false, duration_secs: 0.0 };
            // safe_id filter on the video_id text (R183).
            let id_text = vault_id_text(rec.hit.video_id);
            if rec.hit.video_id != 0 && safe_id_text(id_text) {
                let sa, ok_sa = json::as_i64(json::member(sn, "saved_at"));
                if ok_sa { rec.saved_at = sa as u64; }
                let d, ok_d = json::as_bool(json::member(sn, "direct"));
                if ok_d { rec.direct = d; }
                let alb = json::member(sn, "albums");
                if alb {
                    json::each(alb) { a =>
                        if rec.albums_count < ALBUMS_CAP {
                            rec.albums.resize(rec.albums_count + 1, 0);
                            rec.albums[rec.albums_count] = node_id(a);
                            rec.albums_count++;
                        }
                    };
                }
                let dl, ok_dl = json::as_bool(json::member(sn, "downloaded"));
                if ok_dl { rec.downloaded = dl; }
                let loud_node = json::member(sn, "loudness_db");
                let loud, ok_loud = json::as_f64(loud_node);
                if ok_loud { rec.loudness_db = loud; rec.has_loudness = true; }
                let dur_node = json::member(sn, "duration_secs");
                let dur_s, ok_dur = json::as_f64(dur_node);
                if ok_dur { rec.duration_secs = dur_s; rec.has_duration_s = true; }
                // Backfill hit.duration from the file length (R186-188).
                if !rec.hit.has_duration && rec.has_duration_s {
                    let text2 = length_text(rec.duration_secs);
                    buf_set(rec.hit.duration, rec.hit.duration_len, text2);
                    rec.hit.has_duration = true;
                }
                lib.songs.push(rec);
            }
        };
    }
    let albums = json::member(root, "albums");
    if albums {
        json::each(albums) { an =>
            var rec: AlbumRec = AlbumRec { page: parse_album_page(json::member(an, "page")),
                saved_at: 0 };
            let sa, ok_sa = json::as_i64(json::member(an, "saved_at"));
            if ok_sa { rec.saved_at = sa as u64; }
            lib.albums.push(rec);
        };
    }
    lib.version += 1;
    return true;
}

// --- trivial os IO (the only real filesystem touch; harness is hermetic
// and does not call these — see header). Paths are the shell's to choose.

// write_index (R434-443) to a real path, atomically.
fn lib_write_index_file(lib: Library&, path: const u8[:]) -> bool {
    let bytes = lib_index_json(lib);
    return write_file_atomic(path, bytes);
}

// Read+parse a real library.json (open(), R167-176): unreadable or
// malformed keeps an empty collection; the .bad rename is the shell's.
fn lib_read_index_file(lib: Library&, path: const u8[:]) -> bool {
    var bytes: u8[>..] = [];
    if !read_file(path, bytes) {
        lib.songs.clear();
        lib.albums.clear();
        return true;
    }
    return lib_parse_index(lib, bytes);
}

fn main() {}
