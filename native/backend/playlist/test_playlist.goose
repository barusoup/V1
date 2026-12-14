// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// All 19 inline tests from crates/v1-app/src/playlist.rs (R216-481),
// translated to Goose asserts. Rust string ids "a","b",... become u64 ids
// 1,2,3,... ("s<i>" in the cap test becomes i+1). Prints PASS/FAIL per
// named case and exits nonzero on any failure.

import playlist;

var failures = 0;
var total = 0;

fn report(name: u8[:], ok: bool) {
    total++;
    if ok {
        print("PASS ", name);
    } else {
        failures++;
        print("FAIL ", name);
    }
}

fn seq_eq(xs: u64[:], expected: u64[:]) -> bool {
    if xs.len != expected.len {
        return false;
    }
    var i = 0;
    while i < xs.len {
        if xs[i] != expected[i] {
            return false;
        }
        i++;
    }
    return true;
}

fn cur_is(p: Playlist&, id: u64) -> bool {
    return p.has_current && p.current_id == id;
}

// R239-245: play list[0] and let it start.
fn playing(p: Playlist&, list: u64[:]) {
    let hit, ok = play_from(p, list, 0);
    assert(ok);
    let h2, ok2 = started(p, hit);
    assert(ok2);
}

// R247-250: a song to load must start.
fn load(p: Playlist&, hit: u64, ok: bool) {
    assert(ok);
    let h2, ok2 = started(p, hit);
    assert(ok2);
}

fn main() {
    // R253 next_files_the_song_that_was_playing
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let hit, ok = next(p);
        load(p, hit, ok);
        report("next_files_the_song_that_was_playing",
            cur_is(p, 2) && seq_eq(p.history, [1]) && seq_eq(p.queue, [3]));
    }

    // R263 back_goes_to_the_previous_song_and_next_returns_to_the_one_left
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let hit, ok = next(p);
        load(p, hit, ok);
        let hit2, ok2 = back(p, false);
        load(p, hit2, ok2);
        var good = cur_is(p, 1) && seq_eq(p.history, []) && seq_eq(p.queue, [2, 3]);
        let hit3, ok3 = next(p);
        load(p, hit3, ok3);
        good = good && cur_is(p, 2) && seq_eq(p.history, [1]) && seq_eq(p.queue, [3]);
        report("back_goes_to_the_previous_song_and_next_returns_to_the_one_left", good);
    }

    // R282 back_restarts_when_the_song_is_past_its_start
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2];
        playing(p, list);
        let hit, ok = next(p);
        load(p, hit, ok);
        let h2, ok2 = back(p, true);
        report("back_restarts_when_the_song_is_past_its_start",
            !ok2 && !is_loading(p) && cur_is(p, 2) && seq_eq(p.history, [1]));
    }

    // R293 back_with_no_history_restarts
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2];
        playing(p, list);
        let h, ok = back(p, false);
        report("back_with_no_history_restarts",
            !ok && !is_loading(p) && cur_is(p, 1) && seq_eq(p.queue, [2]));
    }

    // R302 a_playlist_pick_files_the_current_song_too
    {
        var p = Playlist { .. };
        var one: u64[>..] = [1];
        playing(p, one);
        var results: u64[>..] = [1, 2, 3, 4];
        let hit, ok = play_from(p, results, 2);
        load(p, hit, ok);
        report("a_playlist_pick_files_the_current_song_too",
            ok && cur_is(p, 3) && seq_eq(p.history, [1]) && seq_eq(p.queue, [4]));
    }

    // R313 skipping_a_queue_entry_drops_the_ones_before_it
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3, 4];
        playing(p, list);
        let hit, ok = skip_to(p, 1);
        load(p, hit, ok);
        report("skipping_a_queue_entry_drops_the_ones_before_it",
            cur_is(p, 3) && seq_eq(p.history, [1]) && seq_eq(p.queue, [4]));
    }

    // R323 next_while_loading_skips_the_loading_song
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let hit, ok = next(p);
        var good = ok && hit == 2;
        let hit2, ok2 = next(p);
        load(p, hit2, ok2);
        good = good && cur_is(p, 3) && seq_eq(p.history, [1]) && seq_eq(p.queue, []);
        report("next_while_loading_skips_the_loading_song", good);
    }

    // R335 back_while_loading_forward_returns_the_pending_song_to_the_queue
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let hit, ok = next(p);
        load(p, hit, ok);
        let hitc, okc = next(p);  // 3 loading forward
        var good = okc && hitc == 3;
        let hita, oka = back(p, false);
        good = good && oka && hita == 1 && seq_eq(p.queue, [3]);
        load(p, hita, oka);
        good = good && cur_is(p, 1) && seq_eq(p.queue, [2, 3]) && seq_eq(p.history, []);
        report("back_while_loading_forward_returns_the_pending_song_to_the_queue", good);
    }

    // R354 repeated_back_while_loading_asks_for_the_same_song_again
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let hit, ok = next(p);
        load(p, hit, ok);
        let hit2, ok2 = next(p);
        load(p, hit2, ok2);
        let hitb, okb = back(p, false);
        var good = okb && hitb == 2;
        let hitb2, okb2 = back(p, false);
        let lid, lok = loading_id(p);
        good = good && okb2 && hitb2 == 2 && seq_eq(p.history, [1]) && lok && lid == 2;
        report("repeated_back_while_loading_asks_for_the_same_song_again", good);
    }

    // R372 a_reply_for_a_superseded_load_is_ignored
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let h1, o1 = next(p);   // 2 loading
        let h2, o2 = next(p);   // 3 loading, 2 skipped
        let hs, oks = started(p, 2);
        let lid, lok = loading_id(p);
        report("a_reply_for_a_superseded_load_is_ignored",
            !oks && !load_failed(p, 2) && lok && lid == 3 && cur_is(p, 1));
    }

    // R383 a_failed_load_is_dropped_and_not_filed
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let h, o = next(p);  // 2 loading
        report("a_failed_load_is_dropped_and_not_filed",
            load_failed(p, 2) && !is_loading(p) && cur_is(p, 1)
                && seq_eq(p.history, []) && seq_eq(p.queue, [3]));
    }

    // R394 moving_a_queue_entry_reorders_the_queue_and_keeps_the_rest
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3, 4];
        playing(p, list);
        move_queued(p, 0, 2);
        var good = seq_eq(p.queue, [3, 4, 2]);
        move_queued(p, 2, 0);
        good = good && seq_eq(p.queue, [2, 3, 4]);
        move_queued(p, 0, 9);
        move_queued(p, 1, 1);
        good = good && seq_eq(p.queue, [2, 3, 4]) && cur_is(p, 1);
        report("moving_a_queue_entry_reorders_the_queue_and_keeps_the_rest", good);
    }

    // R408 enqueueing_appends_and_leaves_the_playing_song_alone
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2];
        playing(p, list);
        enqueue(p, 3);
        report("enqueueing_appends_and_leaves_the_playing_song_alone",
            seq_eq(p.queue, [2, 3]) && cur_is(p, 1) && !is_loading(p));
    }

    // R417 removing_a_queue_entry_leaves_the_playing_song_alone
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2, 3];
        playing(p, list);
        let removed, ok = remove_queued(p, 0);
        let r5, ok5 = remove_queued(p, 5);
        report("removing_a_queue_entry_leaves_the_playing_song_alone",
            ok && removed == 2 && seq_eq(p.queue, [3]) && cur_is(p, 1)
                && seq_eq(p.history, []) && !ok5);
    }

    // R428 finishing_with_an_empty_queue_files_the_song_and_stops
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1];
        playing(p, list);
        let hf, okf = finished(p);
        var good = !okf && !p.has_current && seq_eq(p.history, [1]);
        let hit, ok = back(p, false);
        load(p, hit, ok);
        good = good && cur_is(p, 1);
        report("finishing_with_an_empty_queue_files_the_song_and_stops", good);
    }

    // R440 playing_one_search_result_leaves_the_queue_alone
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2];
        playing(p, list);
        enqueue(p, 17);  // "q"
        let hit = play_one(p, 19);  // "s"
        let h2, ok2 = started(p, hit);
        report("playing_one_search_result_leaves_the_queue_alone",
            ok2 && seq_eq(p.queue, [2, 17]));
    }

    // R449 finishing_moves_on_to_the_queue
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2];
        playing(p, list);
        let hit, ok = finished(p);
        load(p, hit, ok);
        report("finishing_moves_on_to_the_queue",
            cur_is(p, 2) && seq_eq(p.history, [1]));
    }

    // R458 a_failure_mid_song_does_not_file_it
    {
        var p = Playlist { .. };
        var list: u64[>..] = [1, 2];
        playing(p, list);
        stopped(p);
        report("a_failure_mid_song_does_not_file_it",
            !p.has_current && seq_eq(p.history, []));
    }

    // R466 history_is_capped (105 songs: ids 1..105 for s0..s104)
    {
        var p = Playlist { .. };
        var first: u64[>..] = [1];
        playing(p, first);
        var id: u64 = 2;  // s1..s104
        while id <= 105 {
            enqueue(p, id);
            id++;
        }
        var i = 0;
        while i < 104 {
            let hit, ok = next(p);
            load(p, hit, ok);
            i++;
        }
        report("history_is_capped",
            p.history.len == HISTORY_LIMIT && p.history[0] == 5);
    }

    print("----");
    print(total, " cases, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
