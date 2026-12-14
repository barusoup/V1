#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// v1proc_run_capture: run a child process with CREATE_NO_WINDOW, capture
// its stdout (bounded), drain and discard its stderr, and enforce a
// deadline. This is the C sidecar behind the Goose `extern fn` process
// layer and the future Rust dream-media replacement; it mirrors the
// guarantees of vendor/dream-media/src/process.rs (no window, bounded
// output, kill on deadline).
//
// argv:        NULL-terminated array of UTF-8 strings; argv[0] is the
//              executable (PATH-searched like CreateProcessW).
// timeout_ms:  0 waits forever; otherwise the child is terminated once
//              the deadline passes.
// out/out_cap: capture buffer for stdout; bytes beyond the cap are
//              counted but not stored, and exceeding the cap kills the
//              child (return 3). NULL/0 discards stdout.
// out_len:     total stdout bytes produced (may exceed out_cap; on
//              return 3 it is > out_cap). May be NULL.
// exit_code:   child exit code when return is 0. May be NULL.
//
// Returns: 0 = child finished (see *exit_code)
//          1 = spawn failed
//          2 = timeout, child terminated
//          3 = output exceeded cap, child terminated
//         -1 = invalid arguments
int v1proc_run_capture(const char *const *argv, uint32_t timeout_ms,
                       uint8_t *out, uint32_t out_cap,
                       uint32_t *out_len, int32_t *exit_code);

#ifdef __cplusplus
}
#endif
