// Bounded HTTPS GET client for the Goose backend (see v1http.h).
// Windows only (WinHTTP/Schannel), matching V1's platform scope.
// Links winhttp.lib via pragma so callers need no extra link flags.

#include "v1http.h"

#include <windows.h>
#include <winhttp.h>
#include <stdlib.h>
#include <string.h>
#include <wctype.h>

#pragma comment(lib, "winhttp.lib")

#define V1HTTP_USER_AGENT L"V1/0.2.9"
#define V1HTTP_TIMEOUT_RESOLVE_MS 5000
#define V1HTTP_TIMEOUT_CONNECT_MS 10000
#define V1HTTP_TIMEOUT_SEND_MS 10000
#define V1HTTP_TIMEOUT_RECEIVE_MS 10000
#define V1HTTP_READ_CHUNK 8192

// --- UTF-8 to wide (same helper shape as v1proc.c) -----------------------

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

static wchar_t *dup_wide_range(const wchar_t *s, DWORD len) {
    wchar_t *w = (wchar_t *)malloc(((size_t)len + 1) * sizeof(wchar_t));
    if (!w) return NULL;
    memcpy(w, s, (size_t)len * sizeof(wchar_t));
    w[len] = L'\0';
    return w;
}

// Case-insensitive prefix test on a wide string.
static int wide_starts_with_ci(const wchar_t *s, const wchar_t *prefix) {
    while (*prefix) {
        if (!*s) return 0;
        if (towlower(*s) != towlower(*prefix)) return 0;
        s++;
        prefix++;
    }
    return 1;
}

// Does a CRLF-separated header block already carry Accept-Encoding?
static int headers_have_accept_encoding(const wchar_t *headers) {
    const wchar_t *line = headers;
    while (*line) {
        while (*line == L' ' || *line == L'\t') line++;
        if (wide_starts_with_ci(line, L"Accept-Encoding:")) return 1;
        const wchar_t *eol = line;
        while (*eol && *eol != L'\r' && *eol != L'\n') eol++;
        if (!*eol) break;
        line = (*eol == L'\r' && eol[1] == L'\n') ? eol + 2 : eol + 1;
    }
    return 0;
}

// Build the wide header block to send: default Accept-Encoding unless
// the caller supplied one, then the caller's headers verbatim, with a
// trailing CRLF added if missing. Caller frees.
static wchar_t *build_headers(const char *headers) {
    static const wchar_t kDefault[] = L"Accept-Encoding: identity\r\n";
    wchar_t *caller = NULL;
    if (headers && headers[0]) {
        caller = utf8_to_wide(headers);
        if (!caller) return NULL;
    }
    size_t default_len = 0;
    if (!caller || !headers_have_accept_encoding(caller))
        default_len = wcslen(kDefault);
    size_t caller_len = caller ? wcslen(caller) : 0;
    // Suffix to append so the block ends with CRLF: 0 if already CRLF
    // terminated, 1 for a lone trailing CR (add LF), else 2.
    size_t tail = 0;
    if (caller_len >= 2 && caller[caller_len - 2] == L'\r' &&
        caller[caller_len - 1] == L'\n')
        tail = 0;
    else if (caller_len >= 1 && caller[caller_len - 1] == L'\r')
        tail = 1;
    else if (caller_len >= 1)
        tail = 2;

    wchar_t *block =
        (wchar_t *)malloc((default_len + caller_len + tail + 1) *
                          sizeof(wchar_t));
    if (!block) {
        free(caller);
        return NULL;
    }
    wchar_t *p = block;
    if (default_len) {
        memcpy(p, kDefault, default_len * sizeof(wchar_t));
        p += default_len;
    }
    if (caller_len) {
        memcpy(p, caller, caller_len * sizeof(wchar_t));
        p += caller_len;
    }
    if (tail == 1) {
        *p++ = L'\n';
    } else if (tail == 2) {
        *p++ = L'\r';
        *p++ = L'\n';
    }
    *p = L'\0';
    free(caller);
    return block;
}

static int map_winhttp_error(void) {
    DWORD err = GetLastError();
    if (err == ERROR_WINHTTP_TIMEOUT) return 2;
    return 1;
}

int v1http_get(const char *url, const char *headers,
               uint8_t *out, uint32_t out_cap,
               uint32_t *out_len, int32_t *status) {
    if (!url || url[0] == '\0') return -1;
    if (out_cap > 0 && !out) return -1;
    if (out_len) *out_len = 0;
    if (status) *status = 0;

    int result = 1;
    wchar_t *wide_url = NULL;
    wchar_t *object_name = NULL;
    wchar_t *header_block = NULL;
    wchar_t *scheme = NULL;
    wchar_t *host = NULL;
    HINTERNET session = NULL;
    HINTERNET connect = NULL;
    HINTERNET request = NULL;
    uint32_t produced = 0;
    int overflow = 0;

    wide_url = utf8_to_wide(url);
    if (!wide_url) goto done;

    // Parse up front: unparseable or non-http(s) URLs are return 1
    // (WinHTTP error), not -1; -1 is reserved for NULL/empty args.
    {
        URL_COMPONENTSW comp;
        ZeroMemory(&comp, sizeof(comp));
        comp.dwStructSize = sizeof(comp);
        comp.dwSchemeLength = (DWORD)-1;
        comp.dwHostNameLength = (DWORD)-1;
        comp.dwUrlPathLength = (DWORD)-1;
        comp.dwExtraInfoLength = (DWORD)-1;
        if (!WinHttpCrackUrl(wide_url, 0, 0, &comp)) goto done;
        if (comp.dwHostNameLength == 0) goto done;
        int is_http = comp.dwSchemeLength == 4 &&
                      wide_starts_with_ci(comp.lpszScheme, L"http");
        int is_https = comp.dwSchemeLength == 5 &&
                       wide_starts_with_ci(comp.lpszScheme, L"https");
        if (!is_http && !is_https) goto done;
        scheme = dup_wide_range(comp.lpszScheme, comp.dwSchemeLength);
        host = dup_wide_range(comp.lpszHostName, comp.dwHostNameLength);
        if (!scheme || !host) goto done;
        // Object name = path + extra info (query/fragment part is
        // returned separately by CrackUrl; WinHTTP wants it appended).
        size_t obj_len = (size_t)comp.dwUrlPathLength +
                         (size_t)comp.dwExtraInfoLength + 1;
        object_name =
            (wchar_t *)malloc(obj_len * sizeof(wchar_t));
        if (!object_name) goto done;
        memcpy(object_name, comp.lpszUrlPath,
               (size_t)comp.dwUrlPathLength * sizeof(wchar_t));
        memcpy(object_name + comp.dwUrlPathLength, comp.lpszExtraInfo,
               (size_t)comp.dwExtraInfoLength * sizeof(wchar_t));
        object_name[obj_len - 1] = L'\0';
        INTERNET_PORT url_port = comp.nPort;
        header_block = build_headers(headers);
        if (!header_block) goto done;

        session = WinHttpOpen(V1HTTP_USER_AGENT,
                              WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                              WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS,
                              0);
        if (!session) {
            result = map_winhttp_error();
            goto done;
        }
        // This SDK has no WINHTTP_OPTION_TIMEOUTS constant; the
        // equivalent WinHttpSetTimeouts sets the same four timeouts.
        WinHttpSetTimeouts(session, V1HTTP_TIMEOUT_RESOLVE_MS,
                           V1HTTP_TIMEOUT_CONNECT_MS, V1HTTP_TIMEOUT_SEND_MS,
                           V1HTTP_TIMEOUT_RECEIVE_MS);
        connect = WinHttpConnect(session, host, url_port, 0);
        if (!connect) {
            result = map_winhttp_error();
            goto done;
        }
        {
            DWORD flags = is_https ? WINHTTP_FLAG_SECURE : 0;
            request = WinHttpOpenRequest(connect, L"GET", object_name, NULL,
                                         WINHTTP_NO_REFERER,
                                         WINHTTP_DEFAULT_ACCEPT_TYPES, flags);
        }
        if (!request) {
            result = map_winhttp_error();
            goto done;
        }
        // Redirects: always follow (best-effort on both handles; a
        // failure here does not abort, the send below still works).
        {
            DWORD policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
            WinHttpSetOption(session, WINHTTP_OPTION_REDIRECT_POLICY,
                             &policy, sizeof(policy));
            WinHttpSetOption(request, WINHTTP_OPTION_REDIRECT_POLICY,
                             &policy, sizeof(policy));
        }
        if (!WinHttpSendRequest(request, header_block,
                                (DWORD)-1L, WINHTTP_NO_REQUEST_DATA, 0, 0, 0)) {
            result = map_winhttp_error();
            goto done;
        }
        if (!WinHttpReceiveResponse(request, NULL)) {
            result = map_winhttp_error();
            goto done;
        }
        {
            DWORD code = 0;
            DWORD code_len = sizeof(code);
            if (WinHttpQueryHeaders(request,
                                    WINHTTP_QUERY_STATUS_CODE |
                                        WINHTTP_QUERY_FLAG_NUMBER,
                                    WINHTTP_HEADER_NAME_BY_INDEX, &code,
                                    &code_len, WINHTTP_NO_HEADER_INDEX)) {
                if (status) *status = (int32_t)code;
            }
        }
        for (;;) {
            uint8_t chunk[V1HTTP_READ_CHUNK];
            DWORD got = 0;
            if (!WinHttpReadData(request, chunk, sizeof(chunk), &got)) {
                result = map_winhttp_error();
                goto done;
            }
            if (got == 0) break;
            if (out && produced < out_cap) {
                uint32_t room = out_cap - produced;
                uint32_t take = got < room ? got : room;
                memcpy(out + produced, chunk, take);
            }
            produced += got;
            // Keep draining so *out_len is the total received; the
            // caller learns of overflow from return 3 + *out_len.
            if (out_cap == 0 && out && produced > 0) overflow = 1;
            if (out_cap > 0 && produced > out_cap) overflow = 1;
        }
        result = overflow ? 3 : 0;
    }

done:
    if (out_len) *out_len = produced;
    if (request) WinHttpCloseHandle(request);
    if (connect) WinHttpCloseHandle(connect);
    if (session) WinHttpCloseHandle(session);
    free(header_block);
    free(object_name);
    free(host);
    free(scheme);
    free(wide_url);
    return result;
}
