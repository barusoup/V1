// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
#include "v1js.h"

#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "quickjs/quickjs.h"

struct v1js_ctx {
    JSRuntime *rt;
    JSContext *js;
    clock_t deadline; // 0 = disarmed; else clock() value at which to interrupt
    int interrupted;  // set by handler when it fires
};

static int v1js_interrupt(JSContext *ctx, void *opaque) {
    v1js_ctx *self = (v1js_ctx *)opaque;
    (void)ctx;
    if (self->deadline != 0 && clock() >= self->deadline) {
        self->interrupted = 1;
        return 1;
    }
    return 0;
}

static void v1js_copy_err(v1js_ctx *self, char *errbuf, size_t errcap) {
    if (errbuf == NULL || errcap == 0) return;
    errbuf[0] = '\0';
    if (self->interrupted) {
        const char *m = "interrupted: deadline exceeded";
        size_t n = strlen(m);
        if (n >= errcap) n = errcap - 1;
        memcpy(errbuf, m, n);
        errbuf[n] = '\0';
        return;
    }
    JSValue exc = JS_GetException(self->js);
    const char *s = JS_ToCString(self->js, exc);
    if (s != NULL) {
        size_t n = strlen(s);
        if (n >= errcap) n = errcap - 1;
        memcpy(errbuf, s, n);
        errbuf[n] = '\0';
        JS_FreeCString(self->js, s);
    }
    JS_FreeValue(self->js, exc);
}

static int v1js_classify(v1js_ctx *self, JSValue v, char *errbuf, size_t errcap) {
    if (!JS_IsException(v)) return V1JS_OK;
    int rc = self->interrupted ? V1JS_EINTERRUPTED : V1JS_EEXCEPTION;
    v1js_copy_err(self, errbuf, errcap);
    self->interrupted = 0;
    return rc;
}

static int v1js_take_string(v1js_ctx *self, JSValue v,
                            char *out, size_t out_cap, size_t *out_len,
                            char *errbuf, size_t errcap) {
    int rc = v1js_classify(self, v, errbuf, errcap);
    if (rc != V1JS_OK) { JS_FreeValue(self->js, v); return rc; }
    if (!JS_IsString(v)) {
        if (out_len != NULL) *out_len = 0;
        if (errbuf != NULL && errcap > 0) {
            const char *m = "result is not a string";
            size_t n = strlen(m);
            if (n >= errcap) n = errcap - 1;
            memcpy(errbuf, m, n);
            errbuf[n] = '\0';
        }
        JS_FreeValue(self->js, v);
        return V1JS_ETYPE;
    }
    size_t len = 0;
    const char *s = JS_ToCStringLen(self->js, &len, v);
    JS_FreeValue(self->js, v);
    if (s == NULL) { v1js_copy_err(self, errbuf, errcap); return V1JS_ENOMEM; }
    if (out_len != NULL) *out_len = len;
    if (out == NULL || out_cap < len + 1) {
        JS_FreeCString(self->js, s);
        return V1JS_EBUFFER;
    }
    memcpy(out, s, len);
    out[len] = '\0';
    JS_FreeCString(self->js, s);
    return V1JS_OK;
}

v1js_ctx *v1js_create(size_t mem_limit_bytes) {
    v1js_ctx *self = (v1js_ctx *)calloc(1, sizeof(*self));
    if (self == NULL) return NULL;
    self->rt = JS_NewRuntime();
    if (self->rt == NULL) { free(self); return NULL; }
    JS_SetMemoryLimit(self->rt, mem_limit_bytes != 0 ? mem_limit_bytes
                                                     : (size_t)512 * 1024 * 1024);
    JS_SetInterruptHandler(self->rt, v1js_interrupt, self);
    self->js = JS_NewContext(self->rt);
    if (self->js == NULL) { JS_FreeRuntime(self->rt); free(self); return NULL; }
    return self;
}

void v1js_free(v1js_ctx *ctx) {
    if (ctx == NULL) return;
    JS_FreeContext(ctx->js);
    JS_FreeRuntime(ctx->rt);
    free(ctx);
}

void v1js_set_deadline_ms(v1js_ctx *ctx, uint64_t ms) {
    if (ctx == NULL) return;
    ctx->deadline = (ms == 0) ? (clock_t)0
                              : clock() + (clock_t)((ms * (uint64_t)CLOCKS_PER_SEC) / 1000);
    ctx->interrupted = 0;
}

// JS_Eval requires input[input_len] == '\0' (the lexer reads the sentinel).
// Callers pass Rust string slices, which are not NUL-terminated, so copy the
// source into a terminated buffer first. Returns NULL on OOM.
static char *v1js_terminated(const char *src, size_t len) {
    char *copy = (char *)malloc(len + 1);
    if (copy == NULL) return NULL;
    memcpy(copy, src, len);
    copy[len] = '\0';
    return copy;
}

int v1js_eval(v1js_ctx *ctx, const char *src, size_t len,
              char *errbuf, size_t errcap) {
    if (ctx == NULL || src == NULL) return V1JS_EINVAL;
    if (errbuf != NULL && errcap > 0) errbuf[0] = '\0';
    char *copy = v1js_terminated(src, len);
    if (copy == NULL) return V1JS_ENOMEM;
    JSValue v = JS_Eval(ctx->js, copy, len, "<v1js>", JS_EVAL_TYPE_GLOBAL);
    free(copy);
    int rc = v1js_classify(ctx, v, errbuf, errcap);
    JS_FreeValue(ctx->js, v);
    return rc;
}

int v1js_eval_string(v1js_ctx *ctx, const char *expr, size_t len,
                     char *out, size_t out_cap, size_t *out_len,
                     char *errbuf, size_t errcap) {
    if (ctx == NULL || expr == NULL || out == NULL || out_cap == 0)
        return V1JS_EINVAL;
    if (errbuf != NULL && errcap > 0) errbuf[0] = '\0';
    char *copy = v1js_terminated(expr, len);
    if (copy == NULL) return V1JS_ENOMEM;
    JSValue v = JS_Eval(ctx->js, copy, len, "<v1js-expr>", JS_EVAL_TYPE_GLOBAL);
    free(copy);
    return v1js_take_string(ctx, v, out, out_cap, out_len, errbuf, errcap);
}

int v1js_call_global(v1js_ctx *ctx, const char *name,
                     const char *const *args, const size_t *arg_lens,
                     size_t nargs,
                     char *out, size_t out_cap, size_t *out_len,
                     char *errbuf, size_t errcap) {
    if (ctx == NULL || name == NULL || out == NULL || out_cap == 0)
        return V1JS_EINVAL;
    if (nargs > 0 && (args == NULL || arg_lens == NULL)) return V1JS_EINVAL;
    if (errbuf != NULL && errcap > 0) errbuf[0] = '\0';

    JSValue global = JS_GetGlobalObject(ctx->js);
    JSValue fn = JS_GetPropertyStr(ctx->js, global, name);
    JS_FreeValue(ctx->js, global);
    if (JS_IsException(fn)) {
        int rc = v1js_classify(ctx, fn, errbuf, errcap);
        JS_FreeValue(ctx->js, fn);
        return rc;
    }
    if (!JS_IsFunction(ctx->js, fn)) {
        if (errbuf != NULL && errcap > 0) {
            const char *m = "global is not a function";
            size_t n = strlen(m);
            if (n >= errcap) n = errcap - 1;
            memcpy(errbuf, m, n);
            errbuf[n] = '\0';
        }
        JS_FreeValue(ctx->js, fn);
        return V1JS_EEXCEPTION;
    }

    JSValue *argv = NULL;
    if (nargs > 0) {
        argv = (JSValue *)calloc(nargs, sizeof(JSValue));
        if (argv == NULL) { JS_FreeValue(ctx->js, fn); return V1JS_ENOMEM; }
        for (size_t i = 0; i < nargs; i++) {
            argv[i] = (args[i] == NULL)
                ? JS_NULL
                : JS_NewStringLen(ctx->js, args[i], arg_lens[i]);
        }
    }
    JSValue v = JS_Call(ctx->js, fn, JS_UNDEFINED, (int)nargs, argv);
    for (size_t i = 0; i < nargs; i++) JS_FreeValue(ctx->js, argv[i]);
    free(argv);
    JS_FreeValue(ctx->js, fn);
    return v1js_take_string(ctx, v, out, out_cap, out_len, errbuf, errcap);
}
