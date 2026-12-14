// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// store.goose -- Goose port of the pure string/clock helpers of
// crates/v1-app/src/store.rs (Rust lines cited as "R<n>").
//
// Ported: cover_key (R121-128, FNV-1a hex), safe_id (R132-138), now_secs
// (R113-117) and the temporary-file naming of Job::apply (R35-37, as
// tmp_path).
//
// Not ported: Writer (R53-110) and Job::apply. They are a thread, a
// channel and fs::rename -- the Rust shell keeps owning them, exactly as
// it owns the settings.json writes in prefs.rs. The batch-folding rule
// (only the last job per path in a burst survives, R65-77) stays with
// that thread; there is no deterministic scalar to port.
//
// Paper C export design. Handle-free and exportable now (implemented at
// the end of this file):
//
//   i64 v1_safe_id(const u8* data, i64 len)      -> 1/0, the Rust bool
//   i64 v1_now_secs(void)                        -> seconds since epoch
//
// cover_key is paper-designed only, because no sibling module exports a
// Goose string yet (range/theme/anim export scalars and flat structs):
//
//   i64 v1_cover_key(const u8* url, i64 len, char* out, i64 cap)
//       -> 16 (bytes the key needs, excluding any NUL) always; the
//          shell passes a 17-byte buffer, or cap 0 to size its own.
//          Two-call sizing keeps the exported surface free of Goose
//          slice ownership crossing into C.
//
// tmp_path follows the same two-call shape if the shell ever needs it;
// today the shell builds "<path>.tmp" itself where it renames.

import os;

// Seconds since the Unix epoch (R113-117). Rust maps a clock before the
// epoch to 0; time_ns() < 0 is that case.
fn now_secs() -> u64 {
    let ns = time_ns();
    if ns < 0 { return 0; }
    return (ns / 1000000000) as u64;
}

// The file name a kept cover is stored under: a hash of its URL that does
// not change between runs (R119-120). FNV-1a over the URL's bytes, the
// same wrapping u64 arithmetic as Rust (built without --debug overflow
// checks, as every sibling module is). Rust formats `{hash:016x}`:
// exactly 16 lowercase hex digits, zero-padded.
fn cover_key(url: const u8[:]) -> u8[>..] {
    var hash: u64 = 0xcbf29ce484222325;
    for b in url {
        hash ^= b;
        hash *= 0x100000001b3;
    }
    var out:   u8[>..] = [];
    var shift: i64     = 60;
    while shift >= 0 {
        let nib = ((hash >> shift) & 15) as i64;
        out.push("0123456789abcdef"[nib]);
        shift -= 4;
    }
    return out;
}

// Whether `id` is safe to use as a file name (R130-131): non-empty, at
// most 64 BYTES (Rust `id.len()` is a byte count, and so is Goose's on a
// byte slice), every byte ASCII alphanumeric, '-' or '_'. Any byte
// >= 0x80 fails the alphanumeric test, as non-ASCII does in Rust.
fn safe_id(id: const u8[:]) -> bool {
    if id.len == 0 || id.len > 64 { return false; }
    for b in id {
        if !(b >= '0' && b <= '9' || b >= 'A' && b <= 'Z' || b >= 'a' && b <= 'z' || b == '-' || b == '_') {
            return false;
        }
    }
    return true;
}

// The temporary name Job::apply writes beside `path` before renaming it
// into place (R35-37): the path with ".tmp" appended.
fn tmp_path(path: const u8[:]) -> u8[>..] {
    var out: u8[>..] = [];
    out.append(path);
    out.append(".tmp");
    return out;
}

// ---- C export surface (handle-free scalars; see header) ---------------------

export "v1_safe_id" fn v1_safe_id(data: const u8[:]) -> i64 {
    return if safe_id(data) { 1 } else { 0 };
}

export "v1_now_secs" fn v1_now_secs() -> i64 {
    return now_secs() as i64;
}

fn main() {}
