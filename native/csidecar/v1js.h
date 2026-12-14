#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// v1js: thin QuickJS (quickjs-ng) wrapper mirroring crates/yt-js/src/engine.rs.
//
// Contract mirrored from engine.rs Worker:
//  - One JSRuntime + one JSContext per instance, used from ONE thread only
//    (QuickJS is single-threaded; engine.rs pins this to a dedicated thread).
//  - Host evaluates, in order on the same context, with no host globals of
//    its own (browser surface comes from shim.js evaluated as plain JS):
//        var _yt_player = {};
//        <shim.js>
//        <player base.js with exports spliced before "})(_yt_player);">
//  - Host then calls, as expression strings (JSON-escaped by the host):
//        globalThis.__ytjs.sig(<json-string>)
//        globalThis.__ytjs.build(<json-url>, <json-string>|null, <json-string>|null)
//    expecting a JS string back. v1js_eval_string() is that exact call.
//    v1js_call_global() is the named-function equivalent for simple cases.
//  - Memory: engine.rs sets 512 MiB. Pass 0 here for that default.
//  - engine.rs has NO timeout; this wrapper adds one (see deadline below).
//
// Deadlines: v1js_set_deadline_ms(ctx, ms) arms a per-operation deadline
// (0 = disarm). JS_SetInterruptHandler is polled by QuickJS between bytecodes;
// past the deadline the running script is interrupted and the call returns
// V1JS_E_INTERRUPTED promptly. The deadline clock is clock() (CPU time).

typedef struct v1js_ctx v1js_ctx;

enum {
    V1JS_OK = 0,
    V1JS_EINVAL = -1,      // bad argument (NULL ctx/src, cap==0)
    V1JS_ENOMEM = -2,      // allocation / runtime creation failed
    V1JS_EEXCEPTION = -3,  // JS threw (syntax error, throw, missing fn)
    V1JS_EINTERRUPTED = -4, // deadline passed, JS interrupted
    V1JS_EBUFFER = -5,     // out_cap too small; *out_len = needed bytes (+NUL)
    V1JS_ETYPE = -6        // result was not a string (eval_string/call only)
};

// Create runtime+context. mem_limit_bytes==0 => 512 MiB (engine.rs parity).
// Returns NULL on OOM. Not thread-safe across contexts sharing nothing: each
// v1js_ctx must be used from a single thread at a time.
v1js_ctx *v1js_create(size_t mem_limit_bytes);
void v1js_free(v1js_ctx *ctx); // NULL-safe

// Arm (ms>0) or disarm (ms==0) the interrupt deadline for subsequent calls.
void v1js_set_deadline_ms(v1js_ctx *ctx, uint64_t ms);

// Evaluate src[0..len) as a global script (JS_EVAL_TYPE_GLOBAL); result is
// discarded (freed). Mirrors engine.rs ctx.eval::<(),_>(...) load steps.
// src need NOT be NUL-terminated: the wrapper copies it (JS_Eval requires a
// NUL sentinel at input[input_len], which Rust string slices lack).
// On error, copy the JS exception message into errbuf (may be NULL/0).
int v1js_eval(v1js_ctx *ctx, const char *src, size_t len,
              char *errbuf, size_t errcap);

// Evaluate expr[0..len) and require a string result; copy it (with NUL) into
// out[0..out_cap). Mirrors engine.rs ctx.eval::<String,_>(...) for sig/build.
// *out_len (may be NULL) receives result byte length excluding NUL; on
// V1JS_EBUFFER it is the needed length and out content is unspecified.
int v1js_eval_string(v1js_ctx *ctx, const char *expr, size_t len,
                     char *out, size_t out_cap, size_t *out_len,
                     char *errbuf, size_t errcap);

// Call the global named `name` with nargs string args (args[i]==NULL means
// JS null). Result must be a string, copied as above. Use for simple globals
// (e.g. a test harness); dotted paths like "__ytjs.sig" are NOT resolved —
// use v1js_eval_string for engine.rs parity.
int v1js_call_global(v1js_ctx *ctx, const char *name,
                     const char *const *args, const size_t *arg_lens,
                     size_t nargs,
                     char *out, size_t out_cap, size_t *out_len,
                     char *errbuf, size_t errcap);

#ifdef __cplusplus
}
#endif
