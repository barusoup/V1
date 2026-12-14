// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// End-to-end exercise of the C export surface (playlist_c.goose) from
// Goose: handles, transitions, queries, the history cap, and invalid
// handles. Cases mirror key expectations from test_playlist.goose
// (the Rust playlist.rs tests cited there). Prints PASS/FAIL per case
// and exits nonzero on any failure.

import playlist_c;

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

fn is(r: V1PlResult, id: u64) -> bool {
    return r.ok == 1 && r.id == id;
}

fn none(r: V1PlResult) -> bool {
    return r.ok == 0 && r.id == 0;
}

// New handle, play list[0], let it start. Returns the handle.
fn playing(list: u64[>..]) -> i64 {
    let h = v1pl_new();
    assert(h != 0);
    let r = v1pl_play_from(h, list, 0);
    assert(is(r, list[0]));
    assert(is(v1pl_started(h, r.id), list[0]));
    return h;
}

fn main() {
    // next_files_the_song_that_was_playing (R253)
    {
        let h = playing([1, 2, 3]);
        let r = v1pl_next(h);
        var good = is(r, 2) && v1pl_is_loading(h) == 1;
        good = good && is(v1pl_started(h, 2), 2);
        let c = v1pl_current(h);
        let ha = v1pl_history_at(h, 0);
        let qa = v1pl_queue_at(h, 0);
        good = good && is(c, 2) && v1pl_history_len(h) == 1 && is(ha, 1)
            && v1pl_queue_len(h) == 1 && is(qa, 3) && v1pl_is_loading(h) == 0;
        report("c_next_files_the_song_that_was_playing", good);
        v1pl_free(h);
    }

    // back_goes_to_the_previous_song_and_next_returns (R263)
    {
        let h = playing([1, 2, 3]);
        assert(is(v1pl_started(h, v1pl_next(h).id), 2));
        let rb = v1pl_back(h, false);
        var good = is(rb, 1) && is(v1pl_started(h, 1), 1);
        let c = v1pl_current(h);
        good = good && is(c, 1) && v1pl_history_len(h) == 0
            && v1pl_queue_len(h) == 2 && is(v1pl_queue_at(h, 0), 2);
        let rn = v1pl_next(h);
        good = good && is(v1pl_started(h, rn.id), 2);
        good = good && is(v1pl_current(h), 2) && is(v1pl_history_at(h, 0), 1);
        report("c_back_then_next_roundtrip", good);
        v1pl_free(h);
    }

    // back_restarts_when_past_start (R282)
    {
        let h = playing([1, 2]);
        assert(is(v1pl_started(h, v1pl_next(h).id), 2));
        let r = v1pl_back(h, true);
        report("c_back_past_start_restarts",
            none(r) && v1pl_is_loading(h) == 0 && is(v1pl_current(h), 2)
                && is(v1pl_history_at(h, 0), 1));
        v1pl_free(h);
    }

    // finishing_with_empty_queue_files_and_stops (R428)
    {
        let h = playing([1]);
        let r = v1pl_finished(h);
        var good = none(r) && none(v1pl_current(h))
            && v1pl_history_len(h) == 1 && is(v1pl_history_at(h, 0), 1);
        let rb = v1pl_back(h, false);
        good = good && is(v1pl_started(h, rb.id), 1) && is(v1pl_current(h), 1);
        report("c_finished_empty_queue_files_then_back", good);
        v1pl_free(h);
    }

    // a_reply_for_a_superseded_load_is_ignored (R372) + failed load (R383)
    {
        let h = playing([1, 2, 3]);
        let r1 = v1pl_next(h); // 2 loading
        let r2 = v1pl_next(h); // 3 loading, 2 dropped
        var good = is(r1, 2) && is(r2, 3);
        good = good && none(v1pl_started(h, 2)) && v1pl_load_failed(h, 2) == 0;
        let lid = v1pl_loading_id(h);
        good = good && is(lid, 3) && is(v1pl_current(h), 1);
        let h2 = playing([1, 2, 3]);
        assert(is(v1pl_next(h2), 2));
        good = good && v1pl_load_failed(h2, 2) == 1 && v1pl_is_loading(h2) == 0
            && is(v1pl_current(h2), 1) && v1pl_history_len(h2) == 0
            && is(v1pl_queue_at(h2, 0), 3);
        report("c_superseded_and_failed_loads", good);
        v1pl_free(h);
        v1pl_free(h2);
    }

    // enqueue, remove_queued, move_queued (R394/R408/R417)
    {
        let h = playing([1, 2, 3, 4]);
        v1pl_enqueue(h, 17);
        var good = v1pl_queue_len(h) == 4 && is(v1pl_queue_at(h, 3), 17);
        v1pl_move_queued(h, 0, 2);
        good = good && is(v1pl_queue_at(h, 0), 3) && is(v1pl_queue_at(h, 2), 2);
        let rm = v1pl_remove_queued(h, 0);
        good = good && is(rm, 3) && none(v1pl_remove_queued(h, 9))
            && is(v1pl_current(h), 1);
        report("c_enqueue_move_remove_queued", good);
        v1pl_free(h);
    }

    // play_one leaves queue alone (R440); stopped does not file (R458);
    // skip_to drops entries before the target (R313)
    {
        let h = playing([1, 2]);
        let r = v1pl_play_one(h, 19);
        var good = is(r, 19) && is(v1pl_started(h, 19), 19);
        good = good && v1pl_queue_len(h) == 1 && is(v1pl_queue_at(h, 0), 2)
            && is(v1pl_history_at(h, 0), 1);
        let h2 = playing([1, 2]);
        v1pl_stopped(h2);
        good = good && none(v1pl_current(h2)) && v1pl_history_len(h2) == 0;
        let h3 = playing([1, 2, 3, 4]);
        let rs = v1pl_skip_to(h3, 1);
        good = good && is(v1pl_started(h3, rs.id), 3) && is(v1pl_current(h3), 3)
            && is(v1pl_queue_at(h3, 0), 4) && is(v1pl_history_at(h3, 0), 1);
        report("c_play_one_stopped_skip_to", good);
        v1pl_free(h);
        v1pl_free(h2);
        v1pl_free(h3);
    }

    // play_from out of range leaves a pending load untouched (R88)
    {
        let h = playing([1, 2, 3]);
        assert(is(v1pl_next(h), 2)); // 2 loading
        let bad = v1pl_play_from(h, [7, 8], 5);
        let lid = v1pl_loading_id(h);
        var good = none(bad) && is(lid, 2);
        good = good && is(v1pl_started(h, 2), 2);
        report("c_play_from_out_of_range_keeps_pending_load", good);
        v1pl_free(h);
    }

    // history_is_capped at 100 (R466)
    {
        let h = playing([1]);
        var id: u64 = 2;
        while id <= 105 {
            v1pl_enqueue(h, id);
            id++;
        }
        var i = 0;
        var good = true;
        while i < 104 {
            let r = v1pl_next(h);
            good = good && is(v1pl_started(h, r.id), r.id);
            i++;
        }
        good = good && v1pl_history_len(h) == 100 && is(v1pl_history_at(h, 0), 5);
        report("c_history_is_capped", good);
        v1pl_free(h);
    }

    // Rust-exact: moving_a_queue_entry_reorders_the_queue_and_keeps_the_rest
    // (playlist.rs): play_from [1,2,3,4] at 0 via exports (1 playing,
    // queue [2,3,4]); move_queued(0,2) -> [3,4,2]; move_queued(2,0)
    // -> [2,3,4]; out-of-range and same-index moves are no-ops.
    {
        let h = playing([1, 2, 3, 4]);
        v1pl_move_queued(h, 0, 2);
        var good = v1pl_queue_len(h) == 3 && is(v1pl_queue_at(h, 0), 3)
            && is(v1pl_queue_at(h, 1), 4) && is(v1pl_queue_at(h, 2), 2);
        v1pl_move_queued(h, 2, 0);
        good = good && v1pl_queue_len(h) == 3 && is(v1pl_queue_at(h, 0), 2)
            && is(v1pl_queue_at(h, 1), 3) && is(v1pl_queue_at(h, 2), 4);
        v1pl_move_queued(h, 0, 9);
        v1pl_move_queued(h, 1, 1);
        good = good && v1pl_queue_len(h) == 3 && is(v1pl_queue_at(h, 0), 2)
            && is(v1pl_queue_at(h, 1), 3) && is(v1pl_queue_at(h, 2), 4)
            && is(v1pl_current(h), 1);
        report("c_rust_move_queued_reorders_and_noops", good);
        v1pl_free(h);
    }

    // Invalid and freed handles are inert; slots are reused.
    {
        var good = none(v1pl_next(0)) && none(v1pl_current(0))
            && v1pl_queue_len(0) == 0 && v1pl_is_loading(4242) == 0
            && none(v1pl_queue_at(0, 0)) && none(v1pl_history_at(0, 0));
        let h = playing([1, 2]);
        v1pl_free(h);
        good = good && none(v1pl_next(h)) && none(v1pl_current(h));
        let h2 = v1pl_new();
        good = good && h2 == h && none(v1pl_current(h2));
        report("c_invalid_and_freed_handles", good);
        v1pl_free(h2);
    }

    print("----");
    print(total, " cases, ", failures, " failures");
    if failures > 0 {
        exit(1);
    }
}
