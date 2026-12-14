// Host test for v1http_get (see v1http.h). Prints PASS/FAIL per case
// and exits nonzero on any failure. Cases 1-2 hit https://example.com
// (network required); 3-5 are local/invalid-input cases.

#include "v1http.h"

#include <windows.h>
#include <stdio.h>
#include <string.h>

static int contains(const uint8_t *buf, uint32_t len, const char *needle) {
    size_t nlen = strlen(needle);
    if (nlen == 0 || (uint32_t)nlen > len) return 0;
    for (uint32_t i = 0; i + (uint32_t)nlen <= len; i++) {
        if (memcmp(buf + i, needle, nlen) == 0) return 1;
    }
    return 0;
}

int main(void) {
    int failures = 0;
    static uint8_t body[1 << 20];
    uint32_t out_len = 0;
    int32_t status = 0;
    int rc;

    // 1. HTTPS GET https://example.com/
    rc = v1http_get("https://example.com/", NULL, body, sizeof(body),
                    &out_len, &status);
    {
        int stored = out_len < sizeof(body) ? (int)out_len : (int)sizeof(body);
        int ok = rc == 0 && status == 200 &&
                 contains(body, (uint32_t)stored, "Example Domain");
        printf("case1 https://example.com/ rc=%d status=%d len=%u : %s\n",
               rc, (int)status, (unsigned)out_len, ok ? "PASS" : "FAIL");
        if (!ok) failures++;
    }

    // 2. Overflow: cap 64 -> rc 3, out_len > 64
    {
        uint8_t small_buf[64];
        out_len = 0;
        status = 0;
        rc = v1http_get("https://example.com/", NULL, small_buf,
                        sizeof(small_buf),
                        &out_len, &status);
        int ok = rc == 3 && out_len > 64;
        printf("case2 overflow cap=64 rc=%d status=%d len=%u : %s\n", rc,
               (int)status, (unsigned)out_len, ok ? "PASS" : "FAIL");
        if (!ok) failures++;
    }

    // 3. Refused connection -> rc 1 quickly (<15s)
    {
        ULONGLONG t0 = GetTickCount64();
        out_len = 0;
        status = 0;
        rc = v1http_get("http://127.0.0.1:9/", NULL, body, sizeof(body),
                        &out_len, &status);
        ULONGLONG elapsed = GetTickCount64() - t0;
        int ok = rc == 1 && elapsed < 15000;
        printf("case3 refused rc=%d status=%d len=%u elapsed_ms=%llu : %s\n",
               rc, (int)status, (unsigned)out_len,
               (unsigned long long)elapsed, ok ? "PASS" : "FAIL");
        if (!ok) failures++;
    }

    // 4. Bad URL -> rc 1 (documented in v1http.h: WinHTTP error,
    //    not -1; -1 is only NULL/empty args)
    out_len = 0;
    status = 0;
    rc = v1http_get("not a url", NULL, body, sizeof(body), &out_len, &status);
    {
        int ok = rc == 1;
        printf("case4 bad-url rc=%d status=%d len=%u : %s\n", rc,
               (int)status, (unsigned)out_len, ok ? "PASS" : "FAIL");
        if (!ok) failures++;
    }

    // 5. Invalid args -> -1 (NULL url; NULL out with cap > 0)
    {
        int rc_null_url = v1http_get(NULL, NULL, body, sizeof(body),
                                     &out_len, &status);
        int rc_null_out = v1http_get("https://example.com/", NULL, NULL, 64,
                                     &out_len, &status);
        int ok = rc_null_url == -1 && rc_null_out == -1;
        printf("case5 invalid-args rc_null_url=%d rc_null_out=%d : %s\n",
               rc_null_url, rc_null_out, ok ? "PASS" : "FAIL");
        if (!ok) failures++;
    }

    printf("v1http_test: %s (%d failure(s))\n",
           failures ? "FAIL" : "PASS", failures);
    return failures ? 1 : 0;
}
