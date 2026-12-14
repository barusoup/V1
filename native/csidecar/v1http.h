#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// v1http_get: blocking HTTP/HTTPS GET via WinHTTP (Schannel TLS),
// Windows-only. This is the C sidecar behind the Goose `extern fn`
// network layer (Goose stdlib has no networking/TLS); see v1proc.h
// for the sibling process sidecar and its return-code conventions,
// which this header mirrors.
//
// url:         UTF-8 absolute URL, http:// or https:// (scheme and
//              host required; anything else is a WinHTTP error, 1).
// headers:     Optional extra request headers, CRLF-separated, or
//              NULL. Appended verbatim (UTF-8 converted) to the
//              request; a trailing CRLF is added if missing. If the
//              caller supplies an Accept-Encoding header (any case),
//              the default "Accept-Encoding: identity" is omitted;
//              otherwise that default is sent. WinHTTP does NOT
//              decompress gzip automatically: a gzipped body is
//              returned as-is unless the caller handles it.
// out/out_cap: Buffer for the response body; bytes beyond the cap
//              are counted but not stored. NULL out with out_cap 0
//              is discard mode (count only, never overflows);
//              non-NULL out with out_cap 0 overflows on any body
//              byte (mirrors v1proc_run_capture).
// out_len:     Total body bytes received (may exceed out_cap; on
//              return 3 it is > out_cap). May be NULL.
// status:      Final HTTP status code (after redirects) when the
//              request completed; left 0 on error returns. May be
//              NULL.
//
// Timeouts (WinHttpSetTimeouts, no threads): resolve 5s,
// connect 10s, send 10s, receive 10s idle (per read, not total).
//
// Returns: 0 = completed (see *status; any HTTP status, incl. 4xx/5xx)
//          1 = WinHTTP error (bad URL, DNS, connect, TLS, send/read)
//          2 = timeout (WinHTTP timeout error)
//          3 = body exceeded out_cap (body truncated in buffer,
//              *out_len is the full received length)
//         -1 = invalid arguments (NULL/empty url, or NULL out with
//              out_cap > 0)
int v1http_get(const char *url, const char *headers,
               uint8_t *out, uint32_t out_cap,
               uint32_t *out_len, int32_t *status);

#ifdef __cplusplus
}
#endif
