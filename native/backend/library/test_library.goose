// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// All 15 inline tests from crates/v1-app/src/library.rs (R832-1090) and
// both from crates/v1-app/src/vault.rs (R292-328), translated to Goose
// asserts with the same sequences and expectations, plus three extra
// cases (JSON index round-trip, vault stale/refresh decisions, vault
// index/page JSON) that Rust covers only implicitly. Prints PASS/FAIL
// per named case and exits nonzero on any failure.
//
// Rust String ids become u64s from the shared intern table
// (vault_intern), so "aaa"/"a"/"MPREb_x" intern on first use exactly as
// the shell would. Rust Instant values become i64 seconds (t0 = 1000).
//
// Hermetic substitutions (Rust tempdir/disk -> in-memory records):
//  * vault warm test: Rust opens a tempdir vault, saves 34 artists,
//    drops it, reopens from disk. Here vault_save writes the modeled
//    disk_pages; "reopen" = a fresh vault seeded with those disk_pages
//    plus vault_open_index_json on the emitted index JSON. Same
//    decisions (bounded warm set, prewarm cap, cold read-back), no dir.
//  * library tests: Rust library() (R908-912) already avoids the disk
//    by naming a root that is never written; here has_disk=true plus
//    the modeled lib.files set does the same job (downloaded() adds
//    the id to files; the grace sweep logs removed_files).
//  * JSON round-trip: parses a Rust-shaped library.json literal
//    (field shapes from SongRec/SongHit/AlbumPage serde structs),
//    re-emits, re-parses, and compares parsed record values — never
//    raw bytes (writer differences documented in library.goose).

import library;
import vault;

var failures = 0;
var total = 0;

fn report(name: const u8[:], ok: bool) {
    total++;
    if ok {
        print("PASS ", name);
    } else {
        failures++;
        print("FAIL ", name);
    }
}

fn seq_eq(xs: u64[:], expected: u64[:]) -> bool {
    if xs.len != expected.len { return false; }
    var i = 0;
    while i < xs.len {
        if xs[i] != expected[i] { return false; }
        i++;
    }
    return true;
}

fn contains_text(hay: const u8[:], needle: const u8[:]) -> bool {
    if needle.len == 0 { return true; }
    var i = 0;
    while i + needle.len <= hay.len {
        if hay[i..i + needle.len] == needle { return true; }
        i++;
    }
    return false;
}

// hit(id) (R883-895): Song <id>, artists ["Someone"], duration "3:00",
// thumbnail https://example.test/<id>, album/artist links absent.
fn make_hit(id_text: const u8[:]) -> SongHitRec {
    var h: SongHitRec = SongHitRec { video_id: vault_intern(id_text),
        title:     [], title_len: 0, artists: [], artists_len: 0, artists_count: 0,
        has_album: false, album: [], album_len: 0, has_duration: false,
        duration:  [], duration_len: 0, has_thumbnail: false, thumbnail: [],
        thumb_len: 0, has_artist_id: false, artist_id: 0, has_album_id: false,
        album_id: 0, artist_ids: [], artist_ids_count: 0 };
    var t: u8[>..] = [];
    t.append("Song ");
    t.append(id_text);
    buf_set(h.title, h.title_len, t);
    buf_set(h.artists, h.artists_len, "Someone");
    h.artists_count = 1;
    buf_set(h.duration, h.duration_len, "3:00");
    h.has_duration = true;
    var u: u8[>..] = [];
    u.append("https://example.test/");
    u.append(id_text);
    buf_set(h.thumbnail, h.thumb_len, u);
    h.has_thumbnail = true;
    return h;
}

// album(id, tracks) (R897-904): title "An Album", tracks from hit().
fn make_album(id_text: const u8[:], tracks: SongHitRec[:]) -> AlbumPageRec {
    var p: AlbumPageRec = AlbumPageRec { browse_id: vault_intern(id_text),
        title:         [], title_len: 0, artist: [], artist_len: 0,
        has_artist_id: false, artist_id: 0, meta: [], meta_len: 0,
        has_thumbnail: false, thumbnail: [], thumb_len: 0,
        tracks: [], tracks_count: 0 };
    buf_set(p.title, p.title_len, "An Album");
    var i = 0;
    while i < tracks.len && p.tracks_count < TRACKS_CAP {
        p.tracks.resize(p.tracks_count + 1, tracks[i]);
        p.tracks_count++;
        i++;
    }
    return p;
}

fn page_of(id_text: const u8[:], name: const u8[:]) -> ArtistPageRec {
    var p: ArtistPageRec = ArtistPageRec { id: vault_intern(id_text),
        name: [], name_len: 0, has_thumb: false, thumbnail: [], thumb_len: 0,
        songs_title: [], songs_title_len: 0 };
    buf_set(p.name, p.name_len, name);
    buf_set(p.songs_title, p.songs_title_len, "Songs");
    return p;
}

fn downloaded_of(lib: Library&, id_text: const u8[:]) -> bool {
    let i = lib_song_index(lib, vault_intern(id_text));
    if i < 0 { return false; }
    return lib.songs[i].downloaded;
}

fn main() {
    // ---- library.rs tests ----

    // R833 gaps_are_filled_from_a_fresher_copy_and_nothing_is_overwritten
    {
        var song = make_hit("a");
        song.has_album = false;
        song.has_album_id = false;
        song.has_duration = false;
        var fresher = make_hit("a");
        buf_set(fresher.album, fresher.album_len, "Discovery");
        fresher.has_album = true;
        fresher.has_album_id = true;
        fresher.album_id = vault_intern("MPREb_disc");
        buf_set(fresher.duration, fresher.duration_len, "5:20");
        buf_set(fresher.title, fresher.title_len, "Another title");
        var good = fill_gaps(song, fresher);
        good = good && buf_eq(song.album, song.album_len, "Discovery");
        good = good && song.has_album_id && song.album_id == vault_intern("MPREb_disc");
        good = good && buf_eq(song.duration, song.duration_len, "5:20");
        good = good && buf_eq(song.title, song.title_len, "Song a");
        good = good && !fill_gaps(song, fresher);
        good = good && !fill_gaps(song, make_hit("b"));
        report("gaps_are_filled_from_a_fresher_copy_and_nothing_is_overwritten", good);
    }

    // R859 a_saved_song_learns_its_album_and_length
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        var bare = make_hit("a");
        bare.has_album = false;
        bare.has_album_id = false;
        bare.has_duration = false;
        let fx = lib_save_song(lib, bare, 1000);
        var fresher = bare;
        buf_set(fresher.album, fresher.album_len, "Discovery");
        fresher.has_album = true;
        fresher.has_album_id = true;
        fresher.album_id = vault_intern("MPREb_disc");
        var fresher_list: SongHitRec[>..] = [fresher];
        lib_fill_in(lib, fresher_list);
        lib_set_length(lib, vault_intern("a"), "4:01");
        let saved, ok = lib_song_hit(lib, vault_intern("a"));
        report("a_saved_song_learns_its_album_and_length",
            ok && saved.has_album_id && saved.album_id == vault_intern("MPREb_disc")
                && buf_eq(saved.duration, saved.duration_len, "4:01")
                && fx.downloads.len == 1);
    }

    // R877 lengths_read_like_the_lists
    {
        let t1 = length_text(338.0);
        let t2 = length_text(59.6);
        let t3 = length_text(3723.0);
        report("lengths_read_like_the_lists",
            t1 == "5:38" && t2 == "1:00" && t3 == "1:02:03");
    }

    // R915 saving_a_song_starts_one_download_and_marks_it_saved
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        let fx = lib_save_song(lib, make_hit("aaa"), 1000);
        var good = fx.downloads.len == 1
            && lib_song_saved(lib, vault_intern("aaa"))
            && ids_contains(lib_ids_songs(lib), vault_intern("aaa"));
        let again = lib_save_song(lib, make_hit("aaa"), 1000);
        good = good && again.downloads.len == 0;
        report("saving_a_song_starts_one_download_and_marks_it_saved", good);
    }

    // R929 saving_again_within_a_minute_restores_without_a_second_download
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        let t0: i64 = 1000;
        lib_save_song(lib, make_hit("aaa"), t0);
        lib_downloaded(lib, vault_intern("aaa"), true, 1.0, true, 180.0);
        lib_unsave_song(lib, vault_intern("aaa"), t0);
        var good = !lib_song_saved(lib, vault_intern("aaa"))
            && lib_next_wake(lib) >= 0;
        let fx = lib_save_song(lib, make_hit("aaa"), t0 + 59);
        good = good && fx.downloads.len == 0;
        good = good && downloaded_of(lib, "aaa");
        good = good && lib_next_wake(lib) < 0;
        report("saving_again_within_a_minute_restores_without_a_second_download", good);
    }

    // R947 saving_after_the_minute_downloads_afresh
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        let t0: i64 = 1000;
        lib_save_song(lib, make_hit("aaa"), t0);
        lib_downloaded(lib, vault_intern("aaa"), false, 0.0, false, 0.0);
        lib_unsave_song(lib, vault_intern("aaa"), t0);
        let fx = lib_save_song(lib, make_hit("aaa"), t0 + 61);
        report("saving_after_the_minute_downloads_afresh",
            fx.downloads.len == 1 && !downloaded_of(lib, "aaa"));
    }

    // R960 closing_skips_the_wait
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        lib_save_song(lib, make_hit("aaa"), 1000);
        lib_unsave_song(lib, vault_intern("aaa"), 1000);
        lib_settle(lib);
        report("closing_skips_the_wait", lib_next_wake(lib) < 0);
    }

    // R970 an_album_saves_its_songs_and_unsaving_it_takes_back_only_those
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        lib_save_song(lib, make_hit("b"), 1000);
        var tracks: SongHitRec[>..] = [make_hit("a"), make_hit("b"), make_hit("c")];
        let fx = lib_save_album(lib, make_album("MPREb_x", tracks), 1000);
        var good = fx.downloads.len == 2;
        good = good && lib_song_exists(lib, vault_intern("a"))
            && lib_song_exists(lib, vault_intern("b"))
            && lib_song_exists(lib, vault_intern("c"));
        good = good && !lib_song_saved(lib, vault_intern("a"))
            && !lib_song_saved(lib, vault_intern("c"));
        good = good && lib_song_saved(lib, vault_intern("b"));
        good = good && ids_contains(lib_ids_albums(lib), vault_intern("MPREb_x"));
        lib_unsave_album(lib, vault_intern("MPREb_x"), 1000);
        good = good && !lib_song_exists(lib, vault_intern("a"))
            && !lib_song_exists(lib, vault_intern("c"));
        good = good && lib_song_saved(lib, vault_intern("b"));
        good = good && !ids_contains(lib_ids_albums(lib), vault_intern("MPREb_x"));
        report("an_album_saves_its_songs_and_unsaving_it_takes_back_only_those", good);
    }

    // R994 album_songs_are_not_in_the_songs_list
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        var tracks: SongHitRec[>..] = [make_hit("a"), make_hit("b")];
        lib_save_album(lib, make_album("one", tracks), 1000);
        var none: u64[>..] = [];
        var good = lib_song_list(lib, none).len == 0
            && lib_ids_songs(lib).len == 0;
        lib_save_song(lib, make_hit("a"), 1000);
        good = good && seq_eq(lib_song_list(lib, none), [vault_intern("a")]);
        report("album_songs_are_not_in_the_songs_list", good);
    }

    // R1005 a_song_on_two_saved_albums_stays_until_both_go
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        var t1: SongHitRec[>..] = [make_hit("a")];
        lib_save_album(lib, make_album("one", t1), 1000);
        var t2: SongHitRec[>..] = [make_hit("a")];
        lib_save_album(lib, make_album("two", t2), 1000);
        lib_unsave_album(lib, vault_intern("one"), 1000);
        var good = lib_song_exists(lib, vault_intern("a"));
        lib_unsave_album(lib, vault_intern("two"), 1000);
        good = good && !lib_song_exists(lib, vault_intern("a"));
        report("a_song_on_two_saved_albums_stays_until_both_go", good);
    }

    // R1017 unliking_a_song_keeps_it_while_a_saved_album_holds_it
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        let t0: i64 = 1000;
        var t1: SongHitRec[>..] = [make_hit("a")];
        lib_save_album(lib, make_album("one", t1), t0);
        lib_save_song(lib, make_hit("a"), t0);
        lib_downloaded(lib, vault_intern("a"), false, 0.0, false, 0.0);
        lib_unsave_song(lib, vault_intern("a"), t0);
        var good = !lib_song_saved(lib, vault_intern("a"));
        good = good && downloaded_of(lib, "a");
        good = good && lib_next_wake(lib) < 0;
        lib_sweep(lib, t0 + 61);
        good = good && lib_song_exists(lib, vault_intern("a"));
        lib_unsave_album(lib, vault_intern("one"), t0);
        good = good && lib_next_wake(lib) >= 0;
        report("unliking_a_song_keeps_it_while_a_saved_album_holds_it", good);
    }

    // R1037 unliking_an_album_keeps_songs_that_are_liked
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        lib_save_song(lib, make_hit("a"), 1000);
        var t1: SongHitRec[>..] = [make_hit("a")];
        lib_save_album(lib, make_album("one", t1), 1000);
        lib_unsave_album(lib, vault_intern("one"), 1000);
        report("unliking_an_album_keeps_songs_that_are_liked",
            lib_song_saved(lib, vault_intern("a"))
                && lib_song_exists(lib, vault_intern("a")));
    }

    // R1047 songs_just_unsaved_stay_listed_only_for_the_reader_who_asks_for_them
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        lib_save_song(lib, make_hit("a"), 1000);
        lib_save_song(lib, make_hit("b"), 1000);
        lib_unsave_song(lib, vault_intern("a"), 1000);
        var none: u64[>..] = [];
        var good = lib_song_list(lib, none).len == 1;
        var ghosts: u64[>..] = [vault_intern("a")];
        good = good && lib_song_list(lib, ghosts).len == 2;
        report("songs_just_unsaved_stay_listed_only_for_the_reader_who_asks_for_them", good);
    }

    // R1059 a_failed_download_is_retried_later_and_a_finished_one_is_not
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        let t0: i64 = 1000;
        lib_save_song(lib, make_hit("a"), t0);
        lib_download_failed(lib, vault_intern("a"), t0);
        var good = lib_tick(lib, t0 + 10).downloads.len == 0;
        good = good && lib_tick(lib, t0 + RETRY_FIRST + 1).downloads.len == 1;
        lib_downloaded(lib, vault_intern("a"), false, 0.0, false, 0.0);
        good = good && lib_tick(lib, t0 + 99999).downloads.len == 0;
        report("a_failed_download_is_retried_later_and_a_finished_one_is_not", good);
    }

    // R1082 a_download_finishing_for_a_song_nobody_wants_is_not_kept
    {
        var lib = Library { .. };
        lib_init(lib, true);
        lib.now_secs = 1000;
        let t0: i64 = 1000;
        lib_save_song(lib, make_hit("a"), t0);
        lib_unsave_song(lib, vault_intern("a"), t0);
        lib_sweep(lib, t0 + 61);
        lib_downloaded(lib, vault_intern("a"), false, 0.0, false, 0.0);
        report("a_download_finishing_for_a_song_nobody_wants_is_not_kept",
            !lib_song_saved(lib, vault_intern("a"))
                && ids_contains(lib.removed_files, vault_intern("a")));
    }

    // ---- vault.rs tests ----

    // R293 only_a_few_pages_stay_warm_and_the_rest_come_back_from_disk
    // Rust: tempdir vault, save WARM_MAX+10, drop, reopen. Here the
    // modeled disk_pages carry over and the index rides as JSON text
    // (see harness header). saved_at values increase per save, as
    // Rust's now_secs would over the loop's lifetime.
    {
        let slot1 = vault_new(true);
        let v1 = vault_at(slot1);
        let n_total = WARM_MAX + 10;
        var n = 0;
        while n < n_total {
            var idb: u8[>..] = [];
            idb.append("UC");
            format(idb, n);
            var nameb: u8[>..] = [];
            nameb.append("Artist ");
            nameb.append(idb);
            vault_save(v1, page_of(idb, nameb), (1000 + n) as u64);
            n++;
        }
        var good = v1.warm.len <= WARM_MAX && vault_len(v1) == n_total;
        let index_text = vault_index_json(v1);
        let slot2 = vault_new(true);
        let v2 = vault_at(slot2);
        var di = 0;
        while di < v1.disk_pages.len { v2.disk_pages.push(v1.disk_pages[di]); di++; }
        good = good && vault_open_index(v2, index_text);
        good = good && vault_len(v2) == n_total;
        good = good && v2.warm.len <= PREWARM;
        let cold, ok_cold = vault_get(v2, vault_intern("UC0"));
        good = good && ok_cold && buf_eq(cold.name, cold.name_len, "Artist UC0");
        let miss, ok_miss = vault_get(v2, vault_intern("UCnone"));
        good = good && !ok_miss;
        report("only_a_few_pages_stay_warm_and_the_rest_come_back_from_disk", good);
    }

    // R321 removing_an_artist_forgets_it
    {
        let slot = vault_new(false);
        let v = vault_at(slot);
        vault_save(v, page_of("UCa", "Artist UCa"), 1000);
        var good = vault_contains(v, vault_intern("UCa"));
        vault_remove(v, vault_intern("UCa"));
        let gone, ok_gone = vault_get(v, vault_intern("UCa"));
        good = good && !vault_contains(v, vault_intern("UCa")) && !ok_gone;
        good = good && vault_list(v).len == 0;
        report("removing_an_artist_forgets_it", good);
    }

    // ---- extra cases (no direct Rust inline counterpart) ----

    // Extra: stale() ordering/limit and refresh() fetched_at decisions
    // (vault.rs R195-210, R267-277), which the two Rust vault tests do
    // not exercise. Oldest fetched first; refresh un-stales.
    {
        let slot = vault_new(false);
        let v = vault_at(slot);
        vault_save(v, page_of("UCold", "Old"), 1000);
        vault_save(v, page_of("UCnew", "New"), 5000);
        let stale1 = vault_stale(v, 5000 + STALE_SECS, REFRESH_PER_LAUNCH);
        var good = stale1.len == 1 && stale1[0] == vault_intern("UCold");
        let both = vault_stale(v, 5000 + STALE_SECS + 5000, 3);
        good = good && both.len == 2 && both[0] == vault_intern("UCold")
            && both[1] == vault_intern("UCnew");
        var refreshed = page_of("UCold", "Old Renamed");
        vault_refresh(v, refreshed, (5000 + STALE_SECS + 5000));
        let listed = vault_list(v);
        good = good && listed.len == 2
            && buf_eq(listed[0].name, listed[0].name_len, "New");
        let stale2 = vault_stale(v, 5000 + STALE_SECS + 5000, 3);
        good = good && stale2.len == 1 && stale2[0] == vault_intern("UCnew");
        // refresh of an unsaved artist is a no-op (R196)
        vault_refresh(v, page_of("UCghost", "Ghost"), 999999);
        good = good && !vault_contains(v, vault_intern("UCghost"));
        report("extra_vault_stale_and_refresh_decisions", good);
    }

    // Extra: vault page JSON round-trip (Stored { page }, R48-50) and
    // index entry order (sorted by id, R153-154).
    {
        var p = page_of("UCjson", "Json Artist");
        buf_set(p.thumbnail, p.thumb_len, "https://example.test/UCjson");
        p.has_thumb = true;
        let text = vault_page_json(p);
        let back, ok = vault_parse_page(text);
        var good = ok && back.id == p.id
            && buf_eq(back.name, back.name_len, "Json Artist")
            && back.has_thumb
            && buf_eq(back.thumbnail, back.thumb_len, "https://example.test/UCjson");
        let slot = vault_new(false);
        let v = vault_at(slot);
        vault_save(v, page_of("UCb", "B"), 1000);
        vault_save(v, page_of("UCa", "A"), 1000);
        let idx = vault_index_json(v);
        // "UCa" sorts before "UCb" in the emitted index.
        good = good && contains_text(idx, "\"id\":\"UCa\"");
        var pos_a = -1;
        var pos_b = -1;
        var i = 0;
        while i + 4 <= idx.len {
            if idx[i..i + 4] == "UCa\"" && pos_a < 0 { pos_a = i; }
            if idx[i..i + 4] == "UCb\"" && pos_b < 0 { pos_b = i; }
            i++;
        }
        good = good && pos_a >= 0 && pos_b >= 0 && pos_a < pos_b;
        report("extra_vault_json_round_trip_and_index_order", good);
    }

    // Extra: library.json semantic round-trip. The literal is shaped by
    // the Rust serde structs (SongRec R71-82 over SongHit models.rs
    // R188-203; AlbumRec R85-88 over AlbumPage pages.rs R61-70). Parse,
    // re-emit, re-parse, compare parsed values (never raw bytes).
    // Also covers: duration backfill from duration_secs on open
    // (R186-188) and the safe_id drop (R183) via the "bad id!" song.
    {
        let literal = str("{\"songs\":[", "{\"hit\":{\"video_id\":\"aaa\",\"title\":\"Song a\",\"artists\":[\"Someone\"],", "\"album\":\"Discovery\",\"duration\":\"3:00\",", "\"thumbnail\":\"https://example.test/aaa\",\"artist_id\":\"UCa\",", "\"album_id\":\"MPREb_disc\",\"artist_ids\":[\"UCa\",null]},", "\"saved_at\":111,\"direct\":true,\"albums\":[\"MPREb_disc\"],", "\"downloaded\":true,\"loudness_db\":-9.5,\"duration_secs\":180.0},", "{\"hit\":{\"video_id\":\"bbb\",\"title\":\"Song b\",\"artists\":[\"Someone\"],", "\"album\":null,\"duration\":null,\"thumbnail\":null,\"artist_id\":null,", "\"album_id\":null},", "\"saved_at\":222,\"direct\":true,\"albums\":[],\"downloaded\":false,", "\"loudness_db\":null,\"duration_secs\":338.0},", "{\"hit\":{\"video_id\":\"bad id!\",\"title\":\"Nope\",\"artists\":[],", "\"album\":null,\"duration\":null,\"thumbnail\":null,\"artist_id\":null,", "\"album_id\":null},", "\"saved_at\":333,\"direct\":true,\"albums\":[],\"downloaded\":false,", "\"loudness_db\":null,\"duration_secs\":null}", "],\"albums\":[{\"page\":{\"browse_id\":\"MPREb_disc\",\"title\":\"Discovery\",", "\"artist\":\"Someone\",\"artist_id\":\"UCa\",\"meta\":\"Album  ·  2001\",", "\"thumbnail\":\"https://example.test/disc\",\"tracks\":[", "{\"video_id\":\"aaa\",\"title\":\"Song a\",\"artists\":[\"Someone\"],", "\"album\":null,\"duration\":\"3:00\",\"thumbnail\":null,\"artist_id\":null,", "\"album_id\":null}]},\"saved_at\":444}]}");
        var lib1 = Library { .. };
        lib_init(lib1, true);
        var good = lib_parse_index(lib1, literal);
        good = good && lib1.songs.len == 2 && lib1.albums.len == 1;
        let h1, ok1 = lib_song_hit(lib1, vault_intern("aaa"));
        good = good && ok1 && h1.has_album_id
            && h1.album_id == vault_intern("MPREb_disc")
            && h1.artist_ids_count == 2
            && h1.artist_ids[0] == vault_intern("UCa")
            && h1.artist_ids[1] == 0;
        let h2, ok2 = lib_song_hit(lib1, vault_intern("bbb"));
        // duration backfilled from duration_secs 338.0 -> "5:38" (R186-188)
        good = good && ok2 && buf_eq(h2.duration, h2.duration_len, "5:38");
        let i1 = lib_song_index(lib1, vault_intern("aaa"));
        good = good && i1 >= 0 && lib1.songs[i1].downloaded
            && lib1.songs[i1].has_loudness && lib1.songs[i1].loudness_db == -9.5
            && lib1.songs[i1].albums_count == 1
            && lib1.songs[i1].albums[0] == vault_intern("MPREb_disc");
        let emitted = lib_index_json(lib1);
        good = good && contains_text(emitted, "\"video_id\":\"aaa\"");
        good = good && contains_text(emitted, "\"loudness_db\":-9.5");
        var lib2 = Library { .. };
        lib_init(lib2, true);
        good = good && lib_parse_index(lib2, emitted);
        good = good && lib2.songs.len == 2 && lib2.albums.len == 1;
        let g1, okg1 = lib_song_hit(lib2, vault_intern("aaa"));
        let g2, okg2 = lib_song_hit(lib2, vault_intern("bbb"));
        good = good && okg1 && okg2;
        good = good && buf_eq(g1.title, g1.title_len, "Song a");
        good = good && g1.artist_ids_count == 2
            && g1.artist_ids[0] == vault_intern("UCa") && g1.artist_ids[1] == 0;
        good = good && buf_eq(g2.duration, g2.duration_len, "5:38");
        let j1 = lib_song_index(lib2, vault_intern("aaa"));
        good = good && j1 >= 0 && lib2.songs[j1].saved_at == 111
            && lib2.songs[j1].direct && lib2.songs[j1].downloaded
            && lib2.songs[j1].has_loudness && lib2.songs[j1].loudness_db == -9.5
            && lib2.songs[j1].has_duration_s && lib2.songs[j1].duration_secs == 180.0;
        let alb, okalb = lib_album_page(lib2, vault_intern("MPREb_disc"));
        good = good && okalb && alb.tracks_count == 1
            && alb.tracks[0].video_id == vault_intern("aaa")
            && buf_eq(alb.title, alb.title_len, "Discovery");
        good = good && lib_album_count(lib2) == 1;
        report("extra_library_json_semantic_round_trip", good);
    }

    print("----");
    print(total, " cases, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
