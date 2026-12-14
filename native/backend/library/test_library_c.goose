// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// test_library_c.goose -- harness for the C export surface in
// library_c.goose. Drives the exported v1lib_*/v1v_* functions exactly
// as the Rust shell will through the generated header: handle from
// v1lib_new, ids from v1lib_intern, flat put_hit/album staging,
// pending job/cover drains, caller-buffer copies, then free. Prints
// PASS/FAIL per case and exits nonzero if any case fails.
// Run: goose build test_library_c.goose && ./test_library_c

import library_c;
import std;

var failures: i64 = 0;
var checks:   i64 = 0;

fn check(ok: bool, name: const u8[:]) {
    checks += 1;
    if ok {
        print("PASS ", name);
    } else {
        failures += 1;
        print("FAIL ", name);
    }
}

fn no_artists() -> u64[>..] {
    var xs: u64[>..] = [];
    return xs;
}

// Single-callsite wrappers: passing both literals and growable vars
// straight to an export fn gives it two concrete signatures, so every
// such export is called from exactly one wrapper with a local buffer.
fn intern_id(h: i64, text: const u8[:]) -> u64 {
    var t: u8[>..] = [];
    t.append(text);
    return v1lib_intern(h, t) as u64;
}

fn sl_count(h: i64, ghosts: const u64[:]) -> i64 {
    var g: u64[>..] = [];
    g.append(ghosts);
    return v1lib_song_list_count(h, g);
}

fn sl_at(h: i64, ghosts: const u64[:], idx: i64, out: u64&) -> i64 {
    var g: u64[>..] = [];
    g.append(ghosts);
    return v1lib_song_list_at(h, g, idx, out);
}

fn open_idx(h: i64, text: const u8[:]) -> i64 {
    var t: u8[>..] = [];
    t.append(text);
    return v1lib_open_index(h, t);
}

// Stage and save one simple hit: title as given, one artist "Someone",
// duration "3:00", thumbnail https://example.test/<id-text implicit>.
fn save_simple(h: i64, id_text: const u8[:], title: const u8[:], now: i64) -> i64 {
    let id = intern_id(h, id_text);
    var url: u8[>..] = [];
    url.append("https://example.test/");
    url.append(title);
    var title_v: u8[>..] = [];
    title_v.append(title);
    var artists_v: u8[>..] = [];
    artists_v.append("Someone");
    var album_v: u8[>..] = [];
    var dur_v:   u8[>..] = [];
    dur_v.append("3:00");
    var aids_v: u64[>..] = [];
    v1lib_put_hit(h, id, title_v, artists_v, album_v, dur_v, url,
        0, 1, 1, 0, 0, 0, 0, aids_v);
    return v1lib_save_song(h, id, now);
}

fn main() {
    // ---- invalid handles answer safe codes, change nothing ----
    {
        var out_id: u64     = 777;
        var buf:    u8[>..] = [];
        buf.resize(16, 0);
        var ids: u64[>..] = [];
        ids.resize(4, 0);
        var ok = v1lib_song_saved(0, 1) == 0 && v1lib_song_exists(0, 1) == 0
            && v1lib_song_count(0) == 0 && v1lib_album_count(0) == 0
            && v1lib_next_wake(0) == -1 && v1lib_version(0) == -1
            && intern_id(0, "aaa") == 0 && v1lib_id_text(0, 1, buf, 16) == -1
            && v1lib_save_song(0, 1, 1000) == 0 && v1lib_job_count(0) == 0
            && v1lib_cover_at(0, 0, buf, 16) == -1
            && v1lib_index_json(0, buf, 16) == -1
            && open_idx(0, "{}") == 0
            && v1lib_tick(0, 1000, ids, 4) == 0
            && sl_at(0, no_artists(), 0, out_id) == 0 && out_id == 777
            && v1v_len(0) == 0 && v1v_contains(0, 1) == 0 && v1v_index_json(0, buf, 16) == -1;
        v1lib_free(0);
        v1v_free(0);
        check(ok, "invalid_handle_zero_is_safe");
    }

    // ---- save song -> pending job/cover -> downloaded -> local ----
    let h = v1lib_new(1);
    {
        var ok = h != 0;
        v1lib_set_now(h, 1000);
        let aid = intern_id(h, "UCa");
        let bid = intern_id(h, "MPREb_disc");
        ok = ok && aid != 0 && bid != 0;
        var idb: u8[>..] = [];
        idb.resize(16, 0);
        let need = v1lib_id_text(h, aid, idb, 16);
        ok = ok && need == 3 && idb[..need] == "UCa"
            && v1lib_id_text(h, aid, idb, 2) == 3 && idb[..2] == "UC"
            && v1lib_id_text(h, aid, idb, 0) == 3;
        ok = ok && intern_id(h, "bad id!") == 0 && intern_id(h, "") == 0;
        var ab: u8[>..] = [];
        ab.append("Someone");
        ab.push(31);
        ab.append("Other");
        var artist_ids: u64[>..] = [aid];
        var title1:     u8[>..]  = [];
        title1.append("Song a");
        var album1: u8[>..] = [];
        album1.append("Discovery");
        var dur1: u8[>..] = [];
        dur1.append("3:00");
        var thumb1: u8[>..] = [];
        thumb1.append("https://example.test/aaa");
        ok = ok && v1lib_put_hit(h, intern_id(h, "aaa"), title1, ab,
            album1, dur1, thumb1,
            1, 1, 1, 1, aid, 1, bid, artist_ids) == 1;
        let n = v1lib_save_song(h, intern_id(h, "aaa"), 1000);
        ok = ok && n == 1 && v1lib_job_count(h) == 1
            && v1lib_song_saved(h, intern_id(h, "aaa")) == 1
            && v1lib_song_exists(h, intern_id(h, "aaa")) == 1
            && v1lib_local_ok(h, intern_id(h, "aaa")) == 0
            && v1lib_cover_count(h) == 1;
        var jid:       u64     = 0;
        var has_album: i64     = 0;
        var tl:        i64     = 0;
        var al:        i64     = 0;
        var bl:        i64     = 0;
        var tb:        u8[>..] = [];
        tb.resize(64, 0);
        var arb: u8[>..] = [];
        arb.resize(64, 0);
        var alb: u8[>..] = [];
        alb.resize(64, 0);
        ok = ok && v1lib_job_at(h, 0, jid, has_album, tb, 64, arb, 64, alb, 64, tl, al, bl) == 1
            && jid == intern_id(h, "aaa") && has_album == 1
            && tl == 6 && tb[..tl] == "Song a"
            && arb[..al] == "Someone, Other"
            && bl == 9 && alb[..bl] == "Discovery";
        var spent: u64 = 42;
        ok = ok && v1lib_job_at(h, 5, spent, has_album, tb, 64, arb, 64, alb, 64, tl, al, bl) == 0
            && spent == 42;
        var cb: u8[>..] = [];
        cb.resize(64, 0);
        let cn = v1lib_cover_at(h, 0, cb, 64);
        ok = ok && cn == 24 && cb[..cn] == "https://example.test/aaa";
        ok = ok && v1lib_downloaded(h, intern_id(h, "aaa"), 1, -9.5, 1, 180.0) == 1
            && v1lib_local_ok(h, intern_id(h, "aaa")) == 1;
        check(ok, "save_song_job_cover_downloaded");
    }

    // ---- album save: refcounted tracks, unsave takes back only its own ----
    {
        v1lib_set_now(h, 2000);
        save_simple(h, "alb_b", "Song alb_b", 2000);
        let alb = intern_id(h, "MPREb_x");
        var atitle: u8[>..] = [];
        atitle.append("An Album");
        var aartist: u8[>..] = [];
        aartist.append("Someone");
        var ameta: u8[>..] = [];
        ameta.append("Album  ·  2001");
        var athumb: u8[>..] = [];
        athumb.append("https://example.test/disc");
        var ok = v1lib_put_album(h, alb, atitle, aartist, ameta,
            athumb, 1, 0, 0) == 1;
        var t = 0;
        while t < 3 {
            var tid_text: u8[>..] = [];
            tid_text.append("alb_");
            if t == 0 { tid_text.append("a"); }
            if t == 1 { tid_text.append("b"); }
            if t == 2 { tid_text.append("c"); }
            let tid = intern_id(h, tid_text);
            var title_text: u8[>..] = [];
            title_text.append("Song ");
            title_text.append(tid_text);
            var tartists: u8[>..] = [];
            tartists.append("Someone");
            var talbum: u8[>..] = [];
            var tdur:   u8[>..] = [];
            tdur.append("3:00");
            var tthumb: u8[>..]  = [];
            var taids:  u64[>..] = [];
            ok = ok && v1lib_album_add_track(h, tid, title_text, tartists, talbum,
                tdur, tthumb, 0, 1, 0, 0, 0, 0, 0, taids) == 1;
            t++;
        }
        // "alb_b" is already direct-saved: two new downloads (a, c).
        let dl = v1lib_save_album(h, alb, 2000);
        ok = ok && dl == 2 && v1lib_job_count(h) == 2 && v1lib_album_count(h) == 1
            && v1lib_song_exists(h, intern_id(h, "alb_a")) == 1
            && v1lib_song_saved(h, intern_id(h, "alb_a")) == 0
            && v1lib_song_saved(h, intern_id(h, "alb_b")) == 1;
        var ids: u64[>..] = [];
        ids.resize(8, 0);
        ok = ok && v1lib_ids_albums(h, ids, 8) == 1 && ids[0] == alb;
        v1lib_unsave_album(h, alb, 2000);
        ok = ok && v1lib_album_count(h) == 0
            && v1lib_song_exists(h, intern_id(h, "alb_a")) == 0
            && v1lib_song_exists(h, intern_id(h, "alb_c")) == 0
            && v1lib_song_saved(h, intern_id(h, "alb_b")) == 1;
        check(ok, "album_refcount_unsave");
    }

    // ---- retry timing through tick/next_wake with injected now ----
    {
        let t0: i64 = 100000;
        v1lib_set_now(h, t0);
        save_simple(h, "retry_a", "Song retry_a", t0);
        let rid = intern_id(h, "retry_a");
        v1lib_download_failed(h, rid, t0);
        var ids: u64[>..] = [];
        ids.resize(4, 0);
        var ok = v1lib_tick(h, t0 + 10, ids, 4) == 0
            && v1lib_next_wake(h) == t0 + 120;
        ok = ok && v1lib_tick(h, t0 + 121, ids, 4) == 1 && ids[0] == rid
            && v1lib_job_count(h) == 1;
        v1lib_downloaded(h, rid, 0, 0.0, 0, 0.0);
        ok = ok && v1lib_tick(h, t0 + 99999, ids, 4) == 0;
        check(ok, "retry_timing_tick_next_wake");
    }

    // ---- song_list ghosts through count+at ----
    {
        let t0: i64 = 200000;
        v1lib_set_now(h, t0);
        save_simple(h, "ghost_a", "Song ghost_a", t0);
        save_simple(h, "ghost_b", "Song ghost_b", t0 + 1);
        let ga = intern_id(h, "ghost_a");
        let gb = intern_id(h, "ghost_b");
        v1lib_unsave_song(h, ga, t0 + 2);
        var first: u64 = 0;
        var ok = sl_count(h, no_artists()) >= 1
            && sl_at(h, no_artists(), 0, first) == 1 && first == gb;
        var ghosts: u64[>..] = [ga];
        var second: u64      = 0;
        ok = ok && sl_count(h, ghosts) == sl_count(h, no_artists()) + 1
            && sl_at(h, ghosts, 0, second) == 1 && second == ga
            && sl_at(h, ghosts, 1, second) == 1 && second == gb;
        check(ok, "song_list_ghosts_count_at");
        v1lib_settle(h);
    }

    // ---- index JSON out (bytes needed) and in, through the exports ----
    {
        var buf: u8[>..] = [];
        var ok = v1lib_index_json(h, buf, 0) > 0;
        let need = v1lib_index_json(h, buf, 0);
        buf.resize(need, 0);
        let got = v1lib_index_json(h, buf, need);
        ok = ok && got == need && buf[..10] == "{\"songs\":[";
        var small: u8[>..] = [];
        small.resize(8, 0);
        ok = ok && v1lib_index_json(h, small, 8) == need && small[..8] == "{\"songs\"";
        let h2 = v1lib_new(1);
        var empty_ids: u64[>..] = [];
        empty_ids.resize(2, 0);
        ok = ok && h2 != 0 && open_idx(h2, buf) == 1
            && v1lib_song_exists(h2, intern_id(h2, "aaa")) == 1
            && v1lib_song_saved(h2, intern_id(h, "aaa")) == 1
            && v1lib_song_count(h2) == v1lib_song_count(h)
            && open_idx(h2, "not json") == 0
            && v1lib_song_count(h2) == 0;
        v1lib_free(h2);
        check(ok, "index_json_round_trip");
    }

    // ---- artist through the library vault + standalone vault stale/get ----
    {
        v1lib_set_now(h, 5000);
        let uc = intern_id(h, "UC1");
        var ok = v1lib_save_artist(h, uc, "Artist One", 1, "https://example.test/UC1") == 1
            && v1lib_cover_count(h) == 1;
        var ids: u64[>..] = [];
        ids.resize(4, 0);
        ok = ok && v1lib_ids_artists(h, ids, 4) == 1 && ids[0] == uc;
        v1lib_refresh_artist(h, uc, "Artist One Renamed", 0, "");
        v1lib_unsave_artist(h, uc);
        ok = ok && v1lib_ids_artists(h, ids, 4) == 0;

        let vh = v1v_new(0);
        let old_id = intern_id(h, "UCold");
        let new_id = intern_id(h, "UCnew");
        v1v_save(vh, old_id, "Old", 1, "https://example.test/UCold", 1000);
        v1v_save(vh, new_id, "New", 0, "", 5000);
        let stale_now: i64 = 5000 + 1209600 + 5000;
        var s0: u64 = 0;
        var s1: u64 = 0;
        ok = ok && vh != 0 && v1v_len(vh) == 2 && v1v_contains(vh, old_id) == 1
            && v1v_stale_count(vh, stale_now, 3) == 2
            && v1v_stale_at(vh, stale_now, 3, 0, s0) == 1 && s0 == old_id
            && v1v_stale_at(vh, stale_now, 3, 1, s1) == 1 && s1 == new_id
            && v1v_stale_at(vh, 5000 + 1209600, 3, 0, s0) == 1 && s0 == old_id;
        v1v_refresh(vh, old_id, "Old Renamed", 0, "", stale_now);
        ok = ok && v1v_stale_count(vh, stale_now, 3) == 1;
        var nb: u8[>..] = [];
        nb.resize(64, 0);
        var tb: u8[>..] = [];
        tb.resize(64, 0);
        var nl:  i64 = 0;
        var tl2: i64 = 0;
        var ht:  i64 = 0;
        ok = ok && v1v_get(vh, old_id, nb, 64, tb, 64, nl, tl2, ht) == 1
            && nb[..nl] == "Old Renamed" && ht == 0;
        let pneed = v1v_page_json(vh, old_id, nb, 0);
        ok = ok && pneed > 0 && v1v_page_json(vh, old_id, nb, 64) == pneed
            && v1v_page_json(vh, 999999, nb, 64) == -1;
        var absent_nl: i64 = 55;
        ok = ok && v1v_get(vh, 999999, nb, 64, tb, 64, absent_nl, tl2, ht) == 0
            && absent_nl == 55;
        // Vault index JSON out -> fresh vault in.
        let vneed = v1v_index_json(vh, nb, 0);
        var vb: u8[>..] = [];
        vb.resize(vneed, 0);
        let vh2 = v1v_new(0);
        ok = ok && v1v_index_json(vh, vb, vneed) == vneed
            && v1v_open_index(vh2, vb) == 1 && v1v_len(vh2) == 2
            && v1v_contains(vh2, new_id) == 1;
        v1v_free(vh2);
        v1v_free(vh);
        check(ok, "vault_save_refresh_stale_get_index");
    }

    // ---- reuse after free ----
    {
        v1lib_free(h);
        var ebuf: u8[>..] = [];
        var ok = h != 0 && v1lib_song_count(h) == 0 && v1lib_index_json(h, ebuf, 0) == -1;
        let h3 = v1lib_new(1);
        ok = ok && h3 != 0 && save_simple(h3, "back_a", "Song back_a", 7000) == 1
            && v1lib_song_saved(h3, intern_id(h3, "back_a")) == 1;
        v1lib_free(h3);
        check(ok, "reuse_after_free");
    }

    print("---");
    print(checks, " checks, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
