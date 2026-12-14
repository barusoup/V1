// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
#include "v1js.h"

#include <stdio.h>
#include <string.h>
#include <time.h>

static int failures = 0;

static void check(const char *label, int ok) {
    printf("%s: %s\n", ok ? "PASS" : "FAIL", label);
    if (!ok) failures++;
}

static double ms_between(clock_t a, clock_t b) {
    return (double)(b - a) * 1000.0 / (double)CLOCKS_PER_SEC;
}

int main(void) {
    char out[256];
    char err[256];
    size_t out_len = 0;
    int rc;

    v1js_ctx *ctx = v1js_create(0);
    check("create", ctx != NULL);
    if (ctx == NULL) return 1;

    // 1. Pure-JS transform via named global (mirrors __ytjs.sig shape).
    const char *def =
        "globalThis.sigTest = function (x) {"
        "  return x.split('').reverse().join('');"
        "};";
    rc = v1js_eval(ctx, def, strlen(def), err, sizeof(err));
    check("eval definition", rc == V1JS_OK);

    const char *arg = "hello-quickjs";
    const char *args[1] = { arg };
    size_t lens[1] = { strlen(arg) };
    rc = v1js_call_global(ctx, "sigTest", args, lens, 1,
                          out, sizeof(out), &out_len, err, sizeof(err));
    check("call sigTest rc", rc == V1JS_OK);
    check("call sigTest result", rc == V1JS_OK && strcmp(out, "sjkciuq-olleh") == 0);
    printf("  sigTest(\"hello-quickjs\") = \"%s\"\n", rc == V1JS_OK ? out : "<err>");

    // 2. engine.rs-style expression call: globalThis.__ytjs.sig(<json>).
    const char *ns =
        "globalThis.__ytjs = { sig: function (s) { return s + '!'; } };";
    rc = v1js_eval(ctx, ns, strlen(ns), err, sizeof(err));
    const char *expr = "globalThis.__ytjs.sig(\"abc\")";
    rc = (rc == V1JS_OK)
        ? v1js_eval_string(ctx, expr, strlen(expr), out, sizeof(out), &out_len,
                           err, sizeof(err))
        : rc;
    check("eval_string __ytjs.sig", rc == V1JS_OK && strcmp(out, "abc!") == 0);

    // 3. Syntax error -> error code, no crash, context still usable.
    const char *bad = "function broken( {";
    rc = v1js_eval(ctx, bad, strlen(bad), err, sizeof(err));
    check("syntax error returns EEXCEPTION", rc == V1JS_EEXCEPTION);
    printf("  syntax error message: \"%s\"\n", err);
    rc = v1js_call_global(ctx, "sigTest", args, lens, 1,
                          out, sizeof(out), &out_len, err, sizeof(err));
    check("context usable after syntax error",
          rc == V1JS_OK && strcmp(out, "sjkciuq-olleh") == 0);

    // 4. Infinite loop with 200 ms deadline -> interrupted promptly.
    const char *loop = "while (true) {}";
    v1js_set_deadline_ms(ctx, 200);
    clock_t t0 = clock();
    rc = v1js_eval(ctx, loop, strlen(loop), err, sizeof(err));
    clock_t t1 = clock();
    v1js_set_deadline_ms(ctx, 0);
    double elapsed = ms_between(t0, t1);
    check("infinite loop interrupted", rc == V1JS_EINTERRUPTED);
    check("interruption prompt (<2000 ms)", elapsed < 2000.0);
    printf("  loop rc=%d after %.1f ms cpu, err=\"%s\"\n", rc, elapsed, err);

    // 5. Timeout also guards a called function body.
    const char *spin = "globalThis.spin = function () { while (true) {} };";
    rc = v1js_eval(ctx, spin, strlen(spin), err, sizeof(err));
    v1js_set_deadline_ms(ctx, 200);
    t0 = clock();
    rc = (rc == V1JS_OK)
        ? v1js_call_global(ctx, "spin", NULL, NULL, 0,
                           out, sizeof(out), &out_len, err, sizeof(err))
        : rc;
    t1 = clock();
    v1js_set_deadline_ms(ctx, 0);
    elapsed = ms_between(t0, t1);
    check("function-call loop interrupted", rc == V1JS_EINTERRUPTED);
    printf("  spin rc=%d after %.1f ms cpu\n", rc, elapsed);

    // 6. Missing global -> error, not crash.
    rc = v1js_call_global(ctx, "noSuchFn", NULL, NULL, 0,
                          out, sizeof(out), &out_len, err, sizeof(err));
    check("missing global errors", rc != V1JS_OK);

    v1js_free(ctx);
    v1js_free(NULL); // NULL-safe

    printf(failures == 0 ? "ALL PASS\n" : "%d FAILURE(S)\n", failures);
    return failures == 0 ? 0 : 1;
}
