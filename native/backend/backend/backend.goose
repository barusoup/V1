// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// backend.goose -- Goose port of the pure routing policy in
// crates/v1-app/src/backend.rs.
//
// The Rust shell owns the tokio runtime, the tasks and every network
// client; Goose stdlib has no async runtime and no POST-capable HTTP, so
// execution stays in Rust. What moves here is every decision that is a
// pure function of the command kind or the URL:
//
//   - refuse_event: which Event (if any) answers a command that cannot be
//     served yet, so nothing waits on a reply that will never come.
//   - dispatch: how the serve loop runs a command (replace the previous
//     search/play task, spawn an independent task, or shut down).
//   - gate_limit: the concurrency limit per gated command kind.
//   - retry_wait_ms: the bootstrap retry backoff (1s doubling, 15s cap).
//   - cover_url_into: the sized-cover URL rewrite.
//
// Command kinds (shared contract with backend.rs `Command::kind`):
//   0 Search, 1 Play, 2 Preload, 3 Cover, 4 Lyrics, 5 Artist, 6 Album,
//   7 Length, 8 SongMeta, 9 Download, 10 KeepCover, 11 Shutdown.
//
// Refusal event codes (backend.rs builds the typed Event from these):
//   0 SearchFailed, 1 PlayFailed, 2 Lyrics, 3 Artist, 4 Album,
//   5 Length, 6 SongMeta, 7 DownloadFailed, 8 CoverFailed, -1 silent.
//
// Dispatch codes: 0 abort previous search and spawn, 1 abort previous
// play and spawn, 2 spawn an independent task, 3 shut down.

// Which event answers an unservable command of this kind, or -1 when the
// refusal is silent (Preload, KeepCover, Shutdown, unknown kinds).
fn refuse_event(kind: i64) -> i64 {
    if kind == 0 { return 0; }        // Search -> SearchFailed
    if kind == 1 { return 1; }        // Play -> PlayFailed
    if kind == 4 { return 2; }        // Lyrics -> Lyrics(Unavailable)
    if kind == 5 { return 3; }        // Artist -> Artist(Err)
    if kind == 6 { return 4; }        // Album -> Album(Err)
    if kind == 7 { return 5; }        // Length -> Length(None)
    if kind == 8 { return 6; }        // SongMeta -> SongMeta(None)
    if kind == 9 { return 7; }        // Download -> DownloadFailed
    if kind == 3 { return 8; }        // Cover -> CoverFailed
    return -1;
}

// How the serve loop runs a command. Unknown kinds return -1 so the host
// falls back to its own match.
fn dispatch(kind: i64) -> i64 {
    if kind == 0 { return 0; }        // Search: replace previous search
    if kind == 1 { return 1; }        // Play: replace previous play
    if kind == 11 { return 3; }       // Shutdown: break the loop
    if kind >= 0 && kind <= 10 { return 2; }
    return -1;
}

// Concurrency limit for gated kinds, -1 for ungated ones. Mirrors the
// Semaphore sizes in backend.rs (preload 1, covers 8, lengths 4, metadata
// 2, downloads 2).
fn gate_limit(kind: i64) -> i64 {
    if kind == 2 { return 1; }        // Preload
    if kind == 3 { return 8; }        // Cover
    if kind == 7 { return 4; }        // Length
    if kind == 8 { return 2; }        // SongMeta
    if kind == 9 { return 2; }        // Download
    return -1;
}

// Bootstrap retry wait after `attempt` consecutive failures (attempt 0 is
// the first): 1s doubling to a 15s cap, as in connect_with_retry.
fn retry_wait_ms(attempt: i64) -> i64 {
    var ms: i64 = 1000;
    var i: i64 = 0;
    while i < attempt {
        ms *= 2;
        if ms >= 15000 { return 15000; }
        i += 1;
    }
    return ms;
}

// ---- cover URL rewrite ----------------------------------------------------

fn bytes_eq_at(s: const u8[:], at: i64, needle: const u8[:]) -> bool {
    if at < 0 || at + needle.len > s.len { return false; }
    var i: i64 = 0;
    while i < needle.len {
        if s[at + i] != needle[i] { return false; }
        i += 1;
    }
    return true;
}

fn contains_sub(s: const u8[:], needle: const u8[:]) -> bool {
    if needle.len == 0 { return true; }
    var i: i64 = 0;
    while i + needle.len <= s.len {
        if bytes_eq_at(s, i, needle) { return true; }
        i += 1;
    }
    return false;
}

// Index of the last '=' in url, or -1. Byte 61 is '='.
fn last_eq(url: const u8[:]) -> i64 {
    var i: i64 = url.len - 1;
    while i >= 0 {
        if url[i] == 61 { return i; }
        i -= 1;
    }
    return -1;
}

// Copy the cover URL to fetch into `out`, applying the sized-image rewrite:
// on Google image hosts, a trailing "=w..." size spec becomes
// "=w256-h256-l90-rj" (the shell's COVER_SIZE is 256). Returns the written
// length, or -1 when `out` is too small (nothing is guaranteed written).
// Mirrors `cover_url` in backend.rs exactly, including the cases that
// leave the URL unchanged: no '=' at all, '=' with nothing after it, a
// non-Google host, or a size spec not starting with 'w' (byte 119).
fn cover_url_into(url: const u8[:], out: u8[:]) -> i64 {
    let sized = contains_sub(url, "googleusercontent.com") ||
        contains_sub(url, "ggpht.com");
    let at = last_eq(url);
    var rewrite: bool = false;
    if sized && at >= 0 && at + 1 < url.len && url[at + 1] == 119 {
        rewrite = true;
    }
    if !rewrite {
        if out.len < url.len { return -1; }
        var i: i64 = 0;
        while i < url.len {
            out[i] = url[i];
            i += 1;
        }
        return url.len;
    }
    let suffix: const u8[:] = "=w256-h256-l90-rj";
    let need = at + suffix.len;
    if out.len < need { return -1; }
    var i: i64 = 0;
    while i < at {
        out[i] = url[i];
        i += 1;
    }
    var j: i64 = 0;
    while j < suffix.len {
        out[at + j] = suffix[j];
        j += 1;
    }
    return need;
}
