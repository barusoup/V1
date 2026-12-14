// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Mirrors the four Rust tests in crates/yt-stream/src/pick.rs, plus a
// tie-break case proving Rust max_by_key last-maximum semantics, plus
// one call through the C parallel-arrays surface.

import .pick;

var failures: i32 = 0;

fn mk(itag: u32, bitrate: u64, quality: i32, opus: bool, mp4a: bool, audio: bool, dlang: i32) -> Fmt {
    return Fmt {
        itag:         itag,
        bitrate:      bitrate,
        channels:     2,
        quality:      quality,
        codec_opus:   opus,
        codec_mp4a:   mp4a,
        is_audio:     audio,
        default_lang: dlang,
    };
}

// want_itag is -1 when no pick is expected.
fn expect(label: u8[:], fmts: Fmt[:], low: bool, want_itag: i32) {
    let idx = pick_audio(fmts, low);
    var got: i32 = -1;
    if idx >= 0 { got = fmts[idx as! u64].itag as i32; }
    if got == want_itag {
        print("PASS ", label, ": picked itag ", got);
    } else {
        failures++;
        print("FAIL ", label, ": got itag ", got, " (index ", idx, "), want ", want_itag);
    }
}

fn main() {
    // 1. High prefers quality, then opus, then bitrate (Rust test 1).
    let t1: Fmt[] = [
        mk(140, 131000, 2, false, true, true, -1),
        mk(251, 150000, 2, true, false, true, -1),
        mk(249, 55000, 1, true, false, true, -1),
    ];
    expect("high_prefers_quality_then_opus_then_bitrate", t1, false, 251);

    // 2. Dubs lose to the default language at any bitrate (Rust test 2).
    let t2: Fmt[] = [
        mk(251, 160000, 2, true, false, true, 0),
        mk(250, 70000, 2, true, false, true, 1),
    ];
    expect("dubs_lose_to_the_default_language", t2, false, 250);

    // 3. Low stays under the 128k cap when it can (Rust test 3).
    let t3: Fmt[] = [
        mk(251, 150000, 2, true, false, true, -1),
        mk(249, 55000, 1, true, false, true, -1),
    ];
    expect("low_stays_under_the_cap", t3, true, 249);

    // 4. No audio means no pick (Rust test 4).
    let t4: Fmt[] = [mk(137, 0, 0, false, false, false, -1)];
    expect("no_audio_means_no_pick", t4, false, -1);

    // 5. Tie-break: identical rank keys, Rust max_by_key keeps the LAST.
    let t5: Fmt[] = [
        mk(600, 100000, 2, true, false, true, -1),
        mk(601, 100000, 2, true, false, true, -1),
    ];
    expect("tiebreak_last_max_wins_high", t5, false, 601);
    expect("tiebreak_last_max_wins_low", t5, true, 601);

    // 6. C surface over parallel arrays, same data as case 1.
    //    flags: bit0 audio, bit1 opus, bit2 mp4a, bits 3..4 dlang (0 unknown).
    let itags:     u32[] = [140, 251, 249];
    let bitrates:  u64[] = [131000, 150000, 55000];
    let channels:  i32[] = [2, 2, 2];
    let qualities: i32[] = [2, 2, 1];
    let flags:     u32[] = [5, 3, 3];
    let cidx = pick_audio_c(3, itags, bitrates, channels, qualities, flags, false);
    if cidx == 1 && itags[cidx as! u64] == 251 {
        print("PASS c_surface_parallel_arrays: picked index ", cidx, " itag 251");
    } else {
        failures++;
        print("FAIL c_surface_parallel_arrays: got index ", cidx, ", want 1");
    }

    if failures > 0 {
        print(failures, " FAILURE(S)");
        exit(1);
    }
    print("ALL PASS");
}
