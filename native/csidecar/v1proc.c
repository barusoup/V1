// Bounded child-process runner for the Goose backend (see v1proc.h).
// Windows only (CreateProcessW + pipes), matching V1's platform scope.

#include "v1proc.h"

#include <windows.h>
#include <stdlib.h>
#include <string.h>

// --- UTF-8 to wide -------------------------------------------------------

static wchar_t *utf8_to_wide(const char *s) {
    int need = MultiByteToWideChar(CP_UTF8, 0, s, -1, NULL, 0);
    if (need <= 0) return NULL;
    wchar_t *w = (wchar_t *)malloc((size_t)need * sizeof(wchar_t));
    if (!w) return NULL;
    if (!MultiByteToWideChar(CP_UTF8, 0, s, -1, w, need)) {
        free(w);
        return NULL;
    }
    return w;
}

// --- command line building (standard quoting) ----------------------------

static int needs_quotes(const wchar_t *s) {
    for (; *s; s++) {
        if (*s == L' ' || *s == L'\t' || *s == L'"') return 1;
    }
    return 0;
}

static size_t quoted_len(const wchar_t *s) {
    size_t n = 2; // surrounding quotes
    size_t backslashes = 0;
    for (; *s; s++) {
        if (*s == L'\\') {
            backslashes++;
        } else if (*s == L'"') {
            n += backslashes + 2; // doubled backslashes + escaped quote
            backslashes = 0;
            continue;
        } else {
            backslashes = 0;
        }
        n += 1;
    }
    n += backslashes; // trailing backslashes are doubled before close quote
    return n;
}

static wchar_t *append_quoted(wchar_t *dst, const wchar_t *s) {
    size_t backslashes = 0;
    *dst++ = L'"';
    for (; *s; s++) {
        if (*s == L'\\') {
            *dst++ = *s;
            backslashes++;
        } else if (*s == L'"') {
            for (size_t i = 0; i < backslashes; i++) *dst++ = L'\\';
            *dst++ = L'\\';
            *dst++ = L'"';
            backslashes = 0;
        } else {
            backslashes = 0;
            *dst++ = *s;
        }
    }
    for (size_t i = 0; i < backslashes; i++) *dst++ = L'\\';
    *dst++ = L'"';
    return dst;
}

static wchar_t *build_command_line(const char *const *argv) {
    size_t total = 0;
    int argc = 0;
    for (int i = 0; argv[i]; i++) {
        wchar_t *w = utf8_to_wide(argv[i]);
        if (!w) return NULL;
        total += needs_quotes(w) ? quoted_len(w) : wcslen(w);
        total += 1; // separator space
        free(w);
        argc++;
    }
    wchar_t *line = (wchar_t *)malloc((total + 1) * sizeof(wchar_t));
    if (!line) return NULL;
    wchar_t *p = line;
    for (int i = 0; argv[i]; i++) {
        wchar_t *w = utf8_to_wide(argv[i]);
        if (!w) {
            free(line);
            return NULL;
        }
        if (i > 0) *p++ = L' ';
        if (needs_quotes(w)) {
            p = append_quoted(p, w);
        } else {
            size_t len = wcslen(w);
            memcpy(p, w, len * sizeof(wchar_t));
            p += len;
        }
        free(w);
    }
    *p = L'\0';
    (void)argc;
    return line;
}

// --- drain helper --------------------------------------------------------

// Reads what's available from a pipe without blocking. Returns bytes read
// into buf (0 = nothing right now), or -1 at EOF.
static int drain_pipe(HANDLE pipe, uint8_t *buf, uint32_t cap) {
    DWORD avail_dword = 0;
    if (!PeekNamedPipe(pipe, NULL, 0, NULL, &avail_dword, NULL)) return -1;
    uint32_t avail = (uint32_t)avail_dword;
    if (avail == 0) return 0;
    uint32_t want = avail < cap ? avail : cap;
    DWORD got_dword = 0;
    if (!ReadFile(pipe, buf, want, &got_dword, NULL)) return -1;
    return (int)got_dword;
}

int v1proc_run_capture(const char *const *argv, uint32_t timeout_ms,
                       uint8_t *out, uint32_t out_cap,
                       uint32_t *out_len, int32_t *exit_code) {
    if (!argv || !argv[0] || argv[0][0] == '\0') return -1;
    if (out_cap > 0 && !out) return -1;
    if (out_len) *out_len = 0;
    if (exit_code) *exit_code = -1;

    wchar_t *cmdline = build_command_line(argv);
    if (!cmdline) return -1;

    HANDLE out_read = NULL, out_write = NULL;
    HANDLE err_read = NULL, err_write = NULL;
    SECURITY_ATTRIBUTES sa;
    sa.nLength = sizeof(sa);
    sa.bInheritHandle = TRUE;
    sa.lpSecurityDescriptor = NULL;
    if (!CreatePipe(&out_read, &out_write, &sa, 0) ||
        !CreatePipe(&err_read, &err_write, &sa, 0)) {
        free(cmdline);
        return 1;
    }
    SetHandleInformation(out_read, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(err_read, HANDLE_FLAG_INHERIT, 0);

    HANDLE devnull = CreateFileW(L"NUL", GENERIC_READ, FILE_SHARE_READ |
                                 FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0,
                                 NULL);
    if (devnull == INVALID_HANDLE_VALUE) devnull = NULL;

    STARTUPINFOW si;
    ZeroMemory(&si, sizeof(si));
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = devnull ? devnull : GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = out_write;
    si.hStdError = err_write;

    PROCESS_INFORMATION pi;
    ZeroMemory(&pi, sizeof(pi));
    BOOL spawned = CreateProcessW(NULL, cmdline, NULL, NULL, TRUE,
                                  CREATE_NO_WINDOW, NULL, NULL, &si, &pi);
    free(cmdline);
    CloseHandle(out_write);
    CloseHandle(err_write);
    if (devnull) CloseHandle(devnull);
    if (!spawned) {
        CloseHandle(out_read);
        CloseHandle(err_read);
        return 1;
    }

    uint8_t scratch[4096];
    uint32_t produced = 0;
    int result = 0; // 0 finished, 2 timeout, 3 overflow
    ULONGLONG deadline = timeout_ms ? GetTickCount64() + timeout_ms : 0;
    int out_eof = 0, err_eof = 0;

    for (;;) {
        if (!out_eof) {
            int n = drain_pipe(out_read, scratch, sizeof(scratch));
            if (n < 0) {
                out_eof = 1;
            } else if (n > 0) {
                if (out && produced < out_cap) {
                    uint32_t room = out_cap - produced;
                    uint32_t take = (uint32_t)n < room ? (uint32_t)n : room;
                    memcpy(out + produced, scratch, take);
                }
                produced += (uint32_t)n;
                if (produced > out_cap && out_cap > 0) {
                    result = 3;
                    break;
                }
                // out_cap == 0 means discard mode: never overflows.
                if (out_cap == 0 && out) {
                    result = 3;
                    break;
                }
            }
        }
        if (!err_eof) {
            int n = drain_pipe(err_read, scratch, sizeof(scratch));
            if (n < 0) err_eof = 1;
            // stderr bytes are drained and discarded.
        }
        DWORD wr = WaitForSingleObject(pi.hProcess, 5);
        if (wr == WAIT_OBJECT_0) {
            // Child exited: drain whatever remains buffered, bounded.
            for (int spins = 0; spins < 200 && result == 0; spins++) {
                int progress = 0;
                if (!out_eof) {
                    int n = drain_pipe(out_read, scratch, sizeof(scratch));
                    if (n < 0) out_eof = 1;
                    else if (n > 0) {
                        if (out && produced < out_cap) {
                            uint32_t room = out_cap - produced;
                            uint32_t take = (uint32_t)n < room ? (uint32_t)n : room;
                            memcpy(out + produced, scratch, take);
                        }
                        produced += (uint32_t)n;
                        if (produced > out_cap && out_cap > 0) result = 3;
                        progress = 1;
                    }
                }
                if (!err_eof && drain_pipe(err_read, scratch, sizeof(scratch)) < 0)
                    err_eof = 1;
                if (!progress) break;
            }
            break;
        }
        if (deadline && GetTickCount64() >= deadline) {
            result = 2;
            break;
        }
    }

    if (result != 0) {
        TerminateProcess(pi.hProcess, 1);
    }
    WaitForSingleObject(pi.hProcess, 5000);
    if (result == 0 && exit_code) {
        DWORD code = 0;
        if (GetExitCodeProcess(pi.hProcess, &code))
            *exit_code = (int32_t)code;
    }
    if (out_len) *out_len = produced;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(out_read);
    CloseHandle(err_read);
    return result;
}
