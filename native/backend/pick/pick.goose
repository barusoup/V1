// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Choosing one audio format out of a /player response. Port of
// crates/yt-stream/src/pick.rs.
//
// Rust's Iterator::max_by_key returns the LAST element on ties. That
// behaviour is reproduced exactly here: a candidate whose key compares
// equal to the incumbent's replaces it.

// Flat, FFI-friendly view of yt_client::Format.
//   channels <= 0 means "unknown", treated as the Rust default of 2.
//   quality: 0 unknown, 1 LOW, 2 MEDIUM, 3 HIGH.
//   default_lang: -1 unknown, 0 non-default, 1 default.
struct Fmt {
    itag:         u32,
    bitrate:      u64,
    channels:     i32,
    quality:      i32,
    codec_opus:   bool,
    codec_mp4a:   bool,
    is_audio:     bool,
    default_lang: i32,
}

// Bitrate ceiling for low quality, in bits per second.
let LOW_BITRATE_CAP: u64 = 128000;

// Opus over AAC; anything else loses to both.
fn codec_rank(f: Fmt) -> i32 {
    if f.codec_opus { 2 } else if f.codec_mp4a { 1 } else { 0 }
}

fn channels_or(f: Fmt) -> i32 {
    if f.channels <= 0 { 2 } else { f.channels }
}

// Rust rank_key: (quality, channels, codec, bitrate), lexicographic.
// Returns -1, 0 or 1.
fn rank_cmp(a: Fmt, b: Fmt) -> i32 {
    if a.quality != b.quality { return if a.quality > b.quality { 1 } else { -1 }; }
    let ca = channels_or(a);
    let cb = channels_or(b);
    if ca != cb { return if ca > cb { 1 } else { -1 }; }
    let oa = codec_rank(a);
    let ob = codec_rank(b);
    if oa != ob { return if oa > ob { 1 } else { -1 }; }
    if a.bitrate != b.bitrate { return if a.bitrate > b.bitrate { 1 } else { -1 }; }
    return 0;
}

// Low-quality key: (bitrate, rank_key), lexicographic.
fn low_cmp(a: Fmt, b: Fmt) -> i32 {
    if a.bitrate != b.bitrate { return if a.bitrate > b.bitrate { 1 } else { -1 }; }
    return rank_cmp(a, b);
}

// Pick the audio format to stream. Returns the index into fmt, or -1.
//   1. The default-language track of a dubbed video.
//   2. High: rank_key. Low: bitrate first, then rank_key, capped at
//      LOW_BITRATE_CAP unless nothing is under the cap.
fn pick_audio(fmt: Fmt[:], low: bool) -> i32 {
    var any_audio = false;
    var any_default = false;
    for f in fmt {
        if f.is_audio {
            any_audio = true;
            if f.default_lang == 1 { any_default = true; }
        }
    }
    if !any_audio { return -1; }

    var any_capped = false;
    if low {
        for f in fmt {
            if f.is_audio && (!any_default || f.default_lang == 1) && f.bitrate <= LOW_BITRATE_CAP {
                any_capped = true;
            }
        }
    }

    var best: i32 = -1;
    for f, idx in fmt {
        if !f.is_audio { continue; }
        if any_default && f.default_lang != 1 { continue; }
        if low && any_capped && f.bitrate > LOW_BITRATE_CAP { continue; }
        if best < 0 {
            best = idx as i32;
            continue;
        }
        let cur = fmt[best as! u64];
        let c = if low { low_cmp(f, cur) } else { rank_cmp(f, cur) };
        if c >= 0 { best = idx as i32; }
    }
    return best;
}

// ---- C surface: parallel primitive arrays --------------------------------
// Rust side passes one entry per format in each array; every array must
// hold at least `count` entries. Flags bit layout, per entry:
//   bit 0: is_audio
//   bit 1: codec_opus       (mimeType contains "opus")
//   bit 2: codec_mp4a       (mimeType contains "mp4a")
//   bits 3..4: default_lang code: 0 unknown, 1 non-default, 2 default
//              (3 is reserved and treated as unknown)
// channels: <= 0 means unknown (treated as 2).
// quality: 0 unknown, 1 LOW, 2 MEDIUM, 3 HIGH.

export "v1_pick_audio" fn pick_audio_c(
    count:     i32,
    itags:     const u32[:],
    bitrates:  const u64[:],
    channels:  const i32[:],
    qualities: const i32[:],
    flags:     const u32[:],
    low:       bool,
) -> i32 {
    var fmts: Fmt[>..] = [];
    for i: i32 in 0..count {
        let fl = flags[i as! u64];
        let dcode = ((fl >> 3) & 3) as i32;
        let dlang: i32 = if dcode == 1 { 0 } else if dcode == 2 { 1 } else { -1 };
        fmts.push(Fmt {
            itag:         itags[i as! u64],
            bitrate:      bitrates[i as! u64],
            channels:     channels[i as! u64],
            quality:      qualities[i as! u64],
            codec_opus:   (fl & 2) != 0,
            codec_mp4a:   (fl & 4) != 0,
            is_audio:     (fl & 1) != 0,
            default_lang: dlang,
        });
    }
    return pick_audio(fmts, low);
}

fn main() {}
