// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// C exports for backend.goose (docs/reference.md §export fn: top-level,
// non-generic, explicit types, at most one typed result).
// Built as a shared library beside v1backend.h:
//
//   goose build --shared --header v1backend.h backend_c.goose -o v1backend.dll
//
// The host (Rust) calls goose_init(argc, argv) once before any export.
// Exports are stateless and not thread-safe across threads: call them
// from the thread that called goose_init, as in the other backend
// modules. Flat C ABI (see v1backend.h for the generated slice structs):
//
//   int64_t v1be_refuse_event(int64_t kind);
//   int64_t v1be_dispatch(int64_t kind);
//   int64_t v1be_gate_limit(int64_t kind);
//   int64_t v1be_retry_wait_ms(int64_t attempt);
//   int64_t v1be_cover_url(const uint8_t *url, int64_t url_len,
//                          uint8_t *out_data, int64_t out_len);
//     Writes the cover URL to fetch into `out` and returns its length,
//     or -1 when `out` is too small.

import backend;

export fn v1be_refuse_event(kind: i64) -> i64 {
    return refuse_event(kind);
}

export fn v1be_dispatch(kind: i64) -> i64 {
    return dispatch(kind);
}

export fn v1be_gate_limit(kind: i64) -> i64 {
    return gate_limit(kind);
}

export fn v1be_retry_wait_ms(attempt: i64) -> i64 {
    return retry_wait_ms(attempt);
}

export fn v1be_cover_url(url: const u8[:], out: u8[:]) -> i64 {
    return cover_url_into(url, out);
}

fn main() {}
