// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Goose port of crates/v1-app/src/vault.rs (saved artists), Rust lines cited
// as "R<n>". Deterministic in-memory decisions only; the disk is modeled as
// records (see below), so tests need no tempdir.
//
// Representation notes (all forced by Goose layout rules, recorded here):
//
//  * Ids are u64, never 0 (0 = absent). Rust String ids ("UC...") are
//    interned to u64 by the shell/library (lib_intern in library.goose);
//    ArtistPageRec.id / ArtistEntry.id here are those u64s.
//  * String fields are fixed u8[..256] buffers plus a length (the lyrics
//    port does the same: a struct holding a variable-size u8[] cannot be
//    an array element). Text longer than 256 bytes is truncated on store.
//  * Option<String> is a has_* flag beside the buffer; Option returns are
//    (value, ok) pairs, ok=false = None.
//  * now_secs() (R30 in store.rs) is injected: callers pass `now` (epoch
//    seconds) to save/refresh/stale, where Rust reads the wall clock.
//  * The disk is modeled, not touched: `disk_pages` stands in for the
//    per-artist page files and the index file. vault_save/refresh/remove
//    update disk_pages exactly where Rust writes/removes those files, so
//    the warm-set eviction and cold read-back decisions are exercised
//    identically without a filesystem. vault_open_index_json parses the
//    index text Rust would read from index.json and prewarms PREWARM
//    pages from disk_pages (seeded by the caller), mirroring R83-116.
//    Real file IO (os.read_file/write_file_atomic) is left to the shell,
//    which feeds this module JSON text and takes JSON text back:
//    vault_index_json / vault_page_json emit, vault_parse_index /
//    vault_parse_page accept. See library.goose header for the shapes.
//  * ArtistPage songs/shelves are NOT carried: no vault transition reads
//    them (save reads browse_id/name/thumbnail only, R172-192), so an
//    ArtistPageRec is id+name+thumbnail+songs_title. Page JSON therefore
//    emits "songs":[] and "shelves":[] (documented scope cut).
//  * Rust list() returns a cached slice rebuilt only when dirty; here the
//    cache (order/order_dirty) is kept and rebuilt on the same occasions.
//
// Paper C export design (NOT implemented this round; exports must be
// called only from the goose_init/goose_call thread, which the Rust
// backend thread owns). A root struct cannot cross C, so Goose keeps a
// table of them, like playlist.goose:
//
//   var table: ArtistVault&[>..] = [];   // root refs, slot 0 = invalid
//
//   i64  v1v_new()                                   -> handle, 0 on failure
//   void v1v_free(i64 h)                             -> drop handle
//   void v1v_save(i64 h, u64 id, const u8[:] name, i64 has_thumb,
//                 const u8[:] thumb, i64 now)        -> 1 if cover returned
//   void v1v_refresh(i64 h, u64 id, const u8[:] name, const u8[:] thumb,
//                    i64 has_thumb, i64 now)
//   void v1v_remove(i64 h, u64 id)
//   i64  v1v_contains(i64 h, u64 id) -> 1/0
//   i64  v1v_len(i64 h) / v1v_list_at(i64 h, i64 i, u64* out_id) -> ok
//   i64  v1v_stale(i64 h, i64 now, i64 limit, u64* out_ids, i64 cap) -> n
//   i64  v1v_get(i64 h, u64 id, u8[:] name_buf, i64 name_cap,
//                u8[:] thumb_buf, i64 thumb_cap) -> bytes used, -1 absent
//   i64  v1v_index_json(i64 h, u8[:] buf, i64 cap) -> bytes needed
//   i64  v1v_open_index(i64 h, const u8[:] text) -> ok
//
// The shell interns UC... strings to u64 ids and hands over JSON text;
// page/songs JSON beyond the fields above stays shell-side.

import std;
import json;

// How many artist pages are held in memory at once. (R29)
let WARM_MAX = 24;
// How many artists are read ahead at launch. (R31)
let PREWARM = 8;
// A page older than this is due a refresh: 14 days. (R33)
let STALE_SECS: u64 = 1209600;
// How many stale pages are refreshed per launch. (R35)
let REFRESH_PER_LAUNCH = 3;
// Stored string capacity; longer text truncates (see header).
let STR_CAP = 256;

// --- fixed-buffer string helpers (shared with library.goose) -------------

// Fixed u8[..256] buffers are grow-to-capacity: they start at length 0
// and are grown by push/clear here (index assignment alone would be
// out of bounds). blen always mirrors b.len after these helpers.
fn buf_set(b: u8[..256]&, blen: i64&, s: const u8[:]) {
    b.clear();
    var i = 0;
    while i < s.len && b.len < STR_CAP { b.push(s[i]); i++; }
    blen = b.len;
}

fn buf_eq(b: u8[..256], blen: i64, s: const u8[:]) -> bool {
    if blen != s.len { return false; }
    var i = 0;
    while i < blen {
        if b[i] != s[i] { return false; }
        i++;
    }
    return true;
}

fn buf_slice(b: u8[..256]&, blen: i64) -> const u8[:] {
    return b[..blen];
}

// -1/0/+1 lexicographic compare of a0 with b0, then by length.
fn buf_cmp(a: u8[..256], alen: i64, b: u8[..256], blen: i64) -> i64 {
    var n = alen;
    if blen < n { n = blen; }
    var i = 0;
    while i < n {
        if a[i] != b[i] {
            if a[i] < b[i] { return -1; }
            return 1;
        }
        i++;
    }
    if alen < blen { return -1; }
    if alen > blen { return 1; }
    return 0;
}

fn buf_copy(dst: u8[..256]&, dlen: i64&, src: u8[..256], slen: i64) {
    dst.clear();
    var i = 0;
    while i < slen && dst.len < STR_CAP { dst.push(src[i]); i++; }
    dlen = dst.len;
}

// safe_id (store.rs R132-138): non-empty, <= 64 bytes, [A-Za-z0-9_-].
fn safe_id_text(s: const u8[:]) -> bool {
    if s.len == 0 || s.len > 64 { return false; }
    var i = 0;
    while i < s.len {
        let c = s[i];
        let ok = (c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z')
            || (c >= 'a' && c <= 'z') || c == '-' || c == '_';
        if !ok { return false; }
        i++;
    }
    return true;
}

// --- records mirroring Rust field-for-field -------------------------------

// ArtistEntry (R39-45). thumbnail Option -> has_thumb beside the buffer.
struct ArtistEntry {
    id:         u64,
    name:       u8[..256],
    name_len:   i64,
    has_thumb:  bool,
    thumbnail:  u8[..256],
    thumb_len:  i64,
    saved_at:   u64,
    fetched_at: u64,
}

// ArtistPage (yt-client pages.rs R20-29), cut to the fields the vault
// logic reads (see header): browse_id, name, thumbnail, songs_title.
struct ArtistPageRec {
    id:              u64,
    name:            u8[..256],
    name_len:        i64,
    has_thumb:       bool,
    thumbnail:       u8[..256],
    thumb_len:       i64,
    songs_title:     u8[..256],
    songs_title_len: i64,
}

// Warm (R52-55): a page held in memory with its last-used clock tick.
struct Warm {
    page: ArtistPageRec,
    used: u64,
}

// The vault (R57-67). `disk_pages` models the page files on disk (see
// header); has_disk mirrors dir.is_some() (None = in-memory vault).
// A root struct because it holds several resizable fields.
root struct ArtistVault {
    has_disk:    bool,
    entries:     ArtistEntry[>..],
    warm:        Warm[>..],
    disk_pages:  ArtistPageRec[>..],
    clock:       u64,
    order:       ArtistEntry[>..],
    order_dirty: bool,
}

// Root refs cannot be returned from a function (they are rooted in the
// caller) nor nested in another root struct, so vaults live in a global
// table (the handle-table pattern from playlist.goose) and callers keep
// the i64 slot. Slot 0 is never issued (0 = no vault).
var vault_table: ArtistVault&[>..] = [];
var vault_live:  u64[>..]          = [];
var vpool0 = ArtistVault { .. };
var vpool1 = ArtistVault { .. };
var vpool2 = ArtistVault { .. };
var vpool3 = ArtistVault { .. };
var vpool4 = ArtistVault { .. };
var vpool5 = ArtistVault { .. };
var vpool6 = ArtistVault { .. };
var vpool7 = ArtistVault { .. };
var vpool8 = ArtistVault { .. };
var vpool9 = ArtistVault { .. };
var vpool10 = ArtistVault { .. };
var vpool11 = ArtistVault { .. };
var vpool12 = ArtistVault { .. };
var vpool13 = ArtistVault { .. };
var vpool14 = ArtistVault { .. };
var vpool15 = ArtistVault { .. };
var vpool16 = ArtistVault { .. };
var vpool17 = ArtistVault { .. };
var vpool18 = ArtistVault { .. };
var vpool19 = ArtistVault { .. };
var vpool20 = ArtistVault { .. };
var vpool21 = ArtistVault { .. };
var vpool22 = ArtistVault { .. };
var vpool23 = ArtistVault { .. };
var vpool24 = ArtistVault { .. };
var vpool25 = ArtistVault { .. };
var vpool26 = ArtistVault { .. };
var vpool27 = ArtistVault { .. };
var vpool28 = ArtistVault { .. };
var vpool29 = ArtistVault { .. };
var vpool30 = ArtistVault { .. };
var vpool31 = ArtistVault { .. };

fn vault_build() {
    if vault_table.len != 0 { return; }
    vault_table.push(vpool0); vault_live.push(0);
    vault_table.push(vpool1); vault_live.push(0);
    vault_table.push(vpool2); vault_live.push(0);
    vault_table.push(vpool3); vault_live.push(0);
    vault_table.push(vpool4); vault_live.push(0);
    vault_table.push(vpool5); vault_live.push(0);
    vault_table.push(vpool6); vault_live.push(0);
    vault_table.push(vpool7); vault_live.push(0);
    vault_table.push(vpool8); vault_live.push(0);
    vault_table.push(vpool9); vault_live.push(0);
    vault_table.push(vpool10); vault_live.push(0);
    vault_table.push(vpool11); vault_live.push(0);
    vault_table.push(vpool12); vault_live.push(0);
    vault_table.push(vpool13); vault_live.push(0);
    vault_table.push(vpool14); vault_live.push(0);
    vault_table.push(vpool15); vault_live.push(0);
    vault_table.push(vpool16); vault_live.push(0);
    vault_table.push(vpool17); vault_live.push(0);
    vault_table.push(vpool18); vault_live.push(0);
    vault_table.push(vpool19); vault_live.push(0);
    vault_table.push(vpool20); vault_live.push(0);
    vault_table.push(vpool21); vault_live.push(0);
    vault_table.push(vpool22); vault_live.push(0);
    vault_table.push(vpool23); vault_live.push(0);
    vault_table.push(vpool24); vault_live.push(0);
    vault_table.push(vpool25); vault_live.push(0);
    vault_table.push(vpool26); vault_live.push(0);
    vault_table.push(vpool27); vault_live.push(0);
    vault_table.push(vpool28); vault_live.push(0);
    vault_table.push(vpool29); vault_live.push(0);
    vault_table.push(vpool30); vault_live.push(0);
    vault_table.push(vpool31); vault_live.push(0);
}

fn vault_new(has_disk: bool) -> i64 {
    vault_build();
    var i = 0;
    while i < vault_table.len {
        if vault_live[i] == 0 {
            vault_live[i] = 1;
            vault_init(vault_table[i], has_disk);
            return i + 1;
        }
        i++;
    }
    return 0;
}

fn vault_free_slot(slot: i64) {
    if slot >= 1 && slot <= vault_table.len { vault_live[slot - 1] = 0; }
}

fn vault_at(slot: i64) -> ArtistVault& {
    return vault_table[slot - 1];
}

fn vault_init(v: ArtistVault&, has_disk: bool) {
    v.has_disk = has_disk;
    v.entries.clear();
    v.warm.clear();
    v.disk_pages.clear();
    v.clock = 0;
    v.order.clear();
    v.order_dirty = true;
}

fn vault_entry_index(v: ArtistVault&, id: u64) -> i64 {
    var i = 0;
    while i < v.entries.len {
        if v.entries[i].id == id { return i; }
        i++;
    }
    return -1;
}

fn vault_disk_index(v: ArtistVault&, id: u64) -> i64 {
    var i = 0;
    while i < v.disk_pages.len {
        if v.disk_pages[i].id == id { return i; }
        i++;
    }
    return -1;
}

fn vault_warm_index(v: ArtistVault&, id: u64) -> i64 {
    var i = 0;
    while i < v.warm.len {
        if v.warm[i].page.id == id { return i; }
        i++;
    }
    return -1;
}

// R119-121.
fn vault_contains(v: ArtistVault&, id: u64) -> bool {
    return vault_entry_index(v, id) >= 0;
}

// R123-125.
fn vault_len(v: ArtistVault&) -> i64 {
    return v.entries.len;
}

// R127-129: the saved ids (Rust iterates the HashMap keys).
fn vault_ids(v: ArtistVault&) -> u64[>..] {
    var out: u64[>..] = [];
    var i = 0;
    while i < v.entries.len { out.push(v.entries[i].id); i++; }
    return out;
}

// R132-143: every saved artist, newest saved first, name tie-break.
fn vault_list(v: ArtistVault&) -> ArtistEntry[>..] {
    if v.order_dirty {
        v.order.clear();
        var i = 0;
        while i < v.entries.len { v.order.push(v.entries[i]); i++; }
        // Insertion sort: saved_at desc, then name asc. (R135-139)
        var a = 1;
        while a < v.order.len {
            let key = v.order[a];
            var b = a - 1;
            while b >= 0 {
                let x = v.order[b];
                var before = false;
                if key.saved_at > x.saved_at { before = true; }
                else if key.saved_at == x.saved_at
                    && buf_cmp(key.name, key.name_len, x.name, x.name_len) < 0 { before = true; }
                if !before { break; }
                v.order[b + 1] = v.order[b];
                b--;
            }
            v.order[b + 1] = key;
            a++;
        }
        v.order_dirty = false;
    }
    var out: ArtistEntry[>..] = [];
    out.append(v.order[..]);
    return out;
}

// R243-265: hold page in memory, evicting least recently used past
// WARM_MAX. An in-memory vault (no disk) keeps everything.
fn vault_warm_page(v: ArtistVault&, page: ArtistPageRec) {
    v.clock += 1;
    let idx = vault_warm_index(v, page.id);
    if idx >= 0 {
        v.warm[idx].page = page;
        v.warm[idx].used = v.clock;
    } else {
        v.warm.push(Warm { page: page, used: v.clock });
    }
    while v.has_disk && v.warm.len > WARM_MAX {
        var coldest = 0;
        var i = 1;
        while i < v.warm.len {
            if v.warm[i].used < v.warm[coldest].used { coldest = i; }
            i++;
        }
        let gone = v.warm[coldest];
        var j = coldest;
        while j + 1 < v.warm.len { v.warm[j] = v.warm[j + 1]; j++; }
        v.warm.pop();
        guard gone.page.id != 0 else { break; }
    }
}

// R170-192: save an artist. Returns true when a cover URL came back (the
// caller's cue to keep the picture); the URL itself is page.thumbnail.
// `now` replaces Rust's now_secs() (R176) for determinism.
fn vault_save(v: ArtistVault&, page: ArtistPageRec, now: u64) -> bool {
    // safe_id already gate-kept when the u64 was interned; an id of 0 is
    // the absent/invalid id and is refused here.
    if page.id == 0 { return false; }
    var e: ArtistEntry = ArtistEntry { id: page.id, name: page.name,
        name_len:  page.name_len, has_thumb: page.has_thumb,
        thumbnail: page.thumbnail, thumb_len: page.thumb_len,
        saved_at: now, fetched_at: now };
    let idx = vault_entry_index(v, page.id);
    if idx >= 0 { v.entries[idx] = e; } else { v.entries.push(e); }
    v.order_dirty = true;
    // write_page + write_index (R188-189): modeled as disk_pages upkeep.
    let di = vault_disk_index(v, page.id);
    if di >= 0 { v.disk_pages[di] = page; } else { v.disk_pages.push(page); }
    vault_warm_page(v, page);
    return page.has_thumb;
}

// R194-210: a fresh page for a saved artist replaces the old one.
fn vault_refresh(v: ArtistVault&, page: ArtistPageRec, now: u64) {
    let idx = vault_entry_index(v, page.id);
    if idx < 0 { return; }
    v.entries[idx].fetched_at = now;
    if page.name_len > 0 { buf_copy(v.entries[idx].name, v.entries[idx].name_len, page.name, page.name_len); }
    if page.has_thumb { buf_copy(v.entries[idx].thumbnail, v.entries[idx].thumb_len, page.thumbnail, page.thumb_len); v.entries[idx].has_thumb = true; }
    v.order_dirty = true;
    let di = vault_disk_index(v, page.id);
    if di >= 0 { v.disk_pages[di] = page; } else { v.disk_pages.push(page); }
    vault_warm_page(v, page);
}

// R212-222.
fn vault_remove(v: ArtistVault&, id: u64) {
    let idx = vault_entry_index(v, id);
    if idx < 0 { return; }
    var i = idx;
    while i + 1 < v.entries.len { v.entries[i] = v.entries[i + 1]; i++; }
    v.entries.pop();
    let wi = vault_warm_index(v, id);
    if wi >= 0 {
        var j = wi;
        while j + 1 < v.warm.len { v.warm[j] = v.warm[j + 1]; j++; }
        v.warm.pop();
    }
    v.order_dirty = true;
    let di = vault_disk_index(v, id);
    if di >= 0 {
        var k = di;
        while k + 1 < v.disk_pages.len { v.disk_pages[k] = v.disk_pages[k + 1]; k++; }
        v.disk_pages.pop();
    }
}

// R225-239: the saved page, warm if held, else read back from the modeled
// disk (disk_pages) and warmed. Unknown id -> (page, false).
fn vault_get(v: ArtistVault&, id: u64) -> ArtistPageRec, bool {
    var blank: ArtistPageRec = ArtistPageRec { id: 0, name: [], name_len: 0,
        has_thumb: false, thumbnail: [], thumb_len: 0, songs_title: [], songs_title_len: 0 };
    if !vault_contains(v, id) { return blank, false; }
    v.clock += 1;
    let wi = vault_warm_index(v, id);
    if wi >= 0 {
        v.warm[wi].used = v.clock;
        return v.warm[wi].page, true;
    }
    if !v.has_disk { return blank, false; }
    let di = vault_disk_index(v, id);
    if di < 0 { return blank, false; }
    let page = v.disk_pages[di];
    vault_warm_page(v, page);
    return page, true;
}

// R267-277: ids whose pages are oldest past the stale mark, at most
// limit, oldest fetched_at first. `now` replaces now_secs() (R269).
fn vault_stale(v: ArtistVault&, now: u64, limit: i64) -> u64[>..] {
    var due: ArtistEntry[>..] = [];
    var i = 0;
    while i < v.entries.len {
        let age = now - v.entries[i].fetched_at;  // saturating_sub in Rust
        if age > STALE_SECS { due.push(v.entries[i]); }
        i++;
    }
    // Insertion sort by fetched_at ascending. (R275)
    var a = 1;
    while a < due.len {
        let key = due[a];
        var b = a - 1;
        while b >= 0 && due[b].fetched_at > key.fetched_at {
            due[b + 1] = due[b];
            b--;
        }
        due[b + 1] = key;
        a++;
    }
    var out: u64[>..] = [];
    var k = 0;
    while k < due.len && k < limit { out.push(due[k].id); k++; }
    return out;
}

// --- JSON: index (Vec<ArtistEntry>, sorted by id, R149-158) and page
// (Stored { page }, R48-50 / R160-168). Ids cross JSON as strings through
// the one shared intern table below (vault_intern / vault_id_text), which
// library.goose also uses, so vault and library u64 ids always agree.

// One process-wide intern table shared by vault and library (the u64 a
// Rust String id becomes): sequential u64 from 1 per distinct text.
// vault_id_strs holds the texts NUL-separated, in id order.
var vault_id_texts: u64[>..] = [];
var vault_id_strs:  u8[>..]  = [];

fn vault_intern(text: const u8[:]) -> u64 {
    var id: u64 = 1;
    while id <= vault_id_texts.len {
        if vault_id_text(id) == text { return id; }
        id++;
    }
    let new_id: u64 = (vault_id_texts.len + 1) as u64;
    vault_id_texts.push(new_id);
    vault_id_strs.append(text);
    vault_id_strs.push(0);
    return new_id;
}

fn vault_id_text(id: u64) -> const u8[:] {
    // vault_id_strs is text entries separated by a 0 byte, in id order.
    var want = id;
    var seen: u64 = 0;
    var start = 0;
    var i = 0;
    while i < vault_id_strs.len {
        if vault_id_strs[i] == 0 {
            seen++;
            if seen == want { return vault_id_strs[start..i]; }
            start = i + 1;
        }
        i++;
    }
    return "";
}

// Emit the index exactly as R155-157 writes it: entries sorted by id.
// String fields come from the intern table above.
fn vault_index_json(v: ArtistVault&) -> u8[>..] {
    var entries: ArtistEntry[>..] = [];
    var i = 0;
    while i < v.entries.len { entries.push(v.entries[i]); i++; }
    var a = 1;
    while a < entries.len {
        let key = entries[a];
        var b = a - 1;
        while b >= 0 && entries[b].id > key.id { entries[b + 1] = entries[b]; b--; }
        entries[b + 1] = key;
        a++;
    }
    var out: u8[>..] = [];
    out.push('[');
    var k = 0;
    while k < entries.len {
        if k > 0 { out.push(','); }
        let e = entries[k];
        out.push('{');
        json::format_key(out, "id"); json::format_string(out, vault_id_text(e.id));
        out.push(','); json::format_key(out, "name"); json::format_string(out, buf_slice(e.name, e.name_len));
        out.push(','); json::format_key(out, "thumbnail");
        if e.has_thumb { json::format_string(out, buf_slice(e.thumbnail, e.thumb_len)); } else { out.append("null"); }
        out.push(','); json::format_key(out, "saved_at"); json::format_int(out, e.saved_at as! i64);
        out.push(','); json::format_key(out, "fetched_at"); json::format_int(out, e.fetched_at as! i64);
        out.push('}');
        k++;
    }
    out.push(']');
    return out;
}

// Emit one page file: {"page":{...}} (Stored, R48-50). songs/shelves are
// emitted empty (see header scope cut).
fn vault_page_json(page: ArtistPageRec) -> u8[>..] {
    var out: u8[>..] = [];
    out.append("{\"page\":{");
    json::format_key(out, "browse_id"); json::format_string(out, vault_id_text(page.id));
    out.push(','); json::format_key(out, "name"); json::format_string(out, buf_slice(page.name, page.name_len));
    out.push(','); json::format_key(out, "thumbnail");
    if page.has_thumb { json::format_string(out, buf_slice(page.thumbnail, page.thumb_len)); } else { out.append("null"); }
    out.push(','); json::format_key(out, "songs_title"); json::format_string(out, buf_slice(page.songs_title, page.songs_title_len));
    out.append(",\"songs\":[],\"shelves\":[]}}");
    return out;
}

fn json_opt_string(n: json::Node?) -> const u8[:], bool {
    let s, ok = json::as_string(n);
    return s, ok;
}

// Parse an index array (the inverse of vault_index_json). Entries whose
// id text is not safe_id are dropped (R89-92). False on malformed JSON
// (Rust: unreadable index -> empty vault, R87-88). Replaces entries.
fn vault_parse_index(v: ArtistVault&, text: const u8[:]) -> bool {
    var doc:     json::Node[>..] = [];
    var decoded: u8[>..]         = [];
    let root, err = json::parse(text, doc, decoded);
    if !root { return false; }
    v.entries.clear();
    json::each(root) { item =>
        let id_text, named = json_opt_string(json::member(item, "id"));
        if named && safe_id_text(id_text) {
            var e: ArtistEntry = ArtistEntry { id: vault_intern(id_text),
                name: [], name_len: 0, has_thumb: false, thumbnail: [], thumb_len: 0,
                saved_at: 0, fetched_at: 0 };
            let nm, has_nm = json_opt_string(json::member(item, "name"));
            if has_nm { buf_set(e.name, e.name_len, nm); }
            let th, has_th = json_opt_string(json::member(item, "thumbnail"));
            if has_th { buf_set(e.thumbnail, e.thumb_len, th); e.has_thumb = true; }
            let sa, ok_sa = json::as_i64(json::member(item, "saved_at"));
            if ok_sa { e.saved_at = sa as u64; }
            let fa, ok_fa = json::as_i64(json::member(item, "fetched_at"));
            if ok_fa { e.fetched_at = fa as u64; }
            v.entries.push(e);
        }
    };
    v.order_dirty = true;
    return true;
}

// Parse one page file (Stored). False on malformed JSON.
fn vault_parse_page(text: const u8[:]) -> ArtistPageRec, bool {
    var blank: ArtistPageRec = ArtistPageRec { id: 0, name: [], name_len: 0,
        has_thumb: false, thumbnail: [], thumb_len: 0, songs_title: [], songs_title_len: 0 };
    var doc:     json::Node[>..] = [];
    var decoded: u8[>..]         = [];
    let root, err = json::parse(text, doc, decoded);
    if !root { return blank, false; }
    let page_node = json::member(root, "page");
    var page = blank;
    let id_text, named = json_opt_string(json::member(page_node, "browse_id"));
    if named { page.id = vault_intern(id_text); }
    let nm, has_nm = json_opt_string(json::member(page_node, "name"));
    if has_nm { buf_set(page.name, page.name_len, nm); }
    let th, has_th = json_opt_string(json::member(page_node, "thumbnail"));
    if has_th { buf_set(page.thumbnail, page.thumb_len, th); page.has_thumb = true; }
    let st, has_st = json_opt_string(json::member(page_node, "songs_title"));
    if has_st { buf_set(page.songs_title, page.songs_title_len, st); }
    return page, true;
}

// Open from index text (R83-116 minus the directory sweep, which has no
// in-memory counterpart): parse entries, then read ahead the newest
// PREWARM pages from the modeled disk (disk_pages must be seeded first).
fn vault_open_index(v: ArtistVault&, text: const u8[:]) -> bool {
    if !vault_parse_index(v, text) { return false; }
    let listed = vault_list(v);
    var n = listed.len;
    if n > PREWARM { n = PREWARM; }
    var i = 0;
    while i < n {
        let p, ok = vault_get(v, listed[i].id);
        i++;
    }
    return true;
}

fn main() {}
