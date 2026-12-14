// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Goose port of crates/yt-lyrics/src/lrc.rs. Same stamps, same tolerance:
// repeated stamps repeat the line, metadata tags are skipped, a positive
// [offset:] shifts stamps earlier (clamped at 0), bracketed non-time words
// stay as text, a stamp with no words is a kept pause, and a BOM, CRLF
// ends and 1-to-3 fraction digits are accepted. ok=false is Rust's None:
// no timestamped line at all, so the caller can try the plain text.
//
// Rust `str::lines()` splits on '\n' and strips one trailing '\r' per
// line (and a final line with no '\n' is still a line); the loop below
// does exactly that. Text is copied into each TimedLine by timed_line,
// so nothing here borrows the input slice after the call.

import model;

// Parse LRC (lrc.rs:16-58).
fn lrc_parse(source: Source, text: const u8[:]) -> Lyrics, bool {
    var body = text;
    // Strip a UTF-8 byte-order mark if present (lrc.rs:17).
    if body.len >= 3 && body[0] == 0xEF && body[1] == 0xBB && body[2] == 0xBF {
        body = body[3..];
    }
    var offset_ms: i64 = 0;
    // (stamp_ms as i64, line) pairs, before the offset is applied (lrc.rs:53-56).
    var stamp_ms: i64[>..<]      = [];
    var stamped:  TimedLine[>..] = [];

    var pos: i64 = 0;
    while pos <= body.len {
        // One raw line: up to the next '\n', or the rest of the input.
        var line_end: i64         = find_byte(body[pos..], '\n');
        var raw:      const u8[:] = body[pos..];
        if line_end >= 0 {
            raw = body[pos..pos + line_end];
            pos = pos + line_end + 1;
        } else {
            pos = body.len + 1;
        }
        // Rust lines() drops a trailing '\r' (the CRLF case).
        if raw.len > 0 && raw[raw.len - 1] == '\r' {
            raw = raw[..raw.len - 1];
        }

        var rest = trim_bytes(raw);
        var stamps: u64[>..<] = [];
        // Consume leading [tag] groups while they are time stamps (lrc.rs:24-40).
        while rest.len > 0 && rest[0] == '[' {
            let close = find_byte(rest[1..], ']');
            if close < 0 { break; }
            let tag = rest[1..1 + close];
            let ms, is_stamp = lrc_parse_stamp(tag);
            if is_stamp {
                stamps.push(ms);
                rest = trim_start_bytes(rest[1 + close + 1..]);
            } else {
                // Not a time: metadata tag, [offset:], or bracketed words
                // that belong to the text. The first non-stamp tag ends
                // stamp consumption either way (lrc.rs:30-39).
                if starts_with_bytes(tag, "offset:") {
                    let v, ok_v = parse_i64_rust(trim_bytes(tag[7..]));
                    if ok_v { offset_ms = v; }
                }
                break;
            }
        }
        var s: i64 = 0;
        while s < stamps.len {
            // Rust `ms as i64` wraps for absurd stamps; mirrored with as!.
            stamp_ms.push(stamps[s] as! i64);
            stamped.push(timed_line(0, rest));
            s++;
        }
        if line_end < 0 { break; }
    }

    if stamped.len == 0 {
        return empty_lyrics(source, BodyKind.Synced), false;
    }
    // A positive offset makes lyrics come sooner, so it comes off (lrc.rs:49-56).
    var i: i64 = 0;
    while i < stamped.len {
        var shifted: i64 = stamp_ms[i] - offset_ms;
        if shifted < 0 { shifted = 0; }
        let t = line_text(stamped[i]);
        stamped[i] = timed_line(shifted as u64, t);
        i++;
    }
    return lyrics_synced(source, copy(stamped));
}

// `mm:ss`, `mm:ss.x`, `mm:ss.xx` or `mm:ss.xxx` as milliseconds (lrc.rs:60-85).
// ok=false mirrors Rust's None.
fn lrc_parse_stamp(tag: const u8[:]) -> u64, bool {
    let colon = find_byte(tag, ':');
    if colon < 0 { return 0, false; }
    let minutes, ok_min = parse_u64_rust(trim_bytes(tag[..colon]));
    if !ok_min { return 0, false; }
    let rest = tag[colon + 1..];
    // Seconds, with an optional fraction after the first '.'.
    var seconds_s:  const u8[:] = rest;
    var fraction_s: const u8[:] = rest[..0];
    var has_fraction = false;
    let dot = find_byte(rest, '.');
    if dot >= 0 {
        seconds_s = rest[..dot];
        fraction_s = rest[dot + 1..];
        has_fraction = true;
    }
    let seconds, ok_sec = parse_u64_rust(trim_bytes(seconds_s));
    if !ok_sec { return 0, false; }
    var millis: u64 = 0;
    if has_fraction {
        // Leading ASCII digits of the fraction (lrc.rs:72-81).
        var ndig: i64 = 0;
        while ndig < fraction_s.len && fraction_s[ndig] >= '0' && fraction_s[ndig] <= '9' {
            ndig++;
        }
        if ndig == 0 { return 0, false; }
        var take: i64 = ndig;
        if take > 3 { take = 3; }
        let value, ok_val = parse_u64_rust(fraction_s[..take]);
        if !ok_val { return 0, false; }
        if take == 1 { millis = value * 100; }
        else if take == 2 { millis = value * 10; }
        else { millis = value; }
    }
    return (minutes * 60 + seconds) * 1000 + millis, true;
}

fn main() {}
