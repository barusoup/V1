# C sidecars

Goose's stdlib deliberately has no networking, TLS, or subprocesses.
Those layers are small, auditable C files here, called from Goose via
`extern fn` (sidecar `.build` file) and later from the Rust shell
during migration. Each sidecar is Windows-only, matching V1.

| File | Purpose | State |
|---|---|---|
| `v1proc.{c,h}` | Run a child process (`CreateProcessW`, `CREATE_NO_WINDOW`), capture bounded stdout, drain stderr, enforce deadline, kill on timeout/overflow. Mirrors `vendor/dream-media/src/process.rs` guarantees (deadlines, output caps, kill-on-drop). | Done and bound into dream-media behind `--features v1proc` (bounded captures only; live decode stays Rust). 6-case C host test passes (capture, exit codes, timeout kill, overflow kill, spawn failure, bad args) |
| `v1http.{c,h}` | Blocking HTTPS GET (`WinHttpOpen` automatic proxy, Schannel TLS, redirects always, bounded body with overflow return 3, 5s/10s/10s/10s timeouts). Returns mirror v1proc; `winhttp.lib` linked by pragma. GET only, no cookies/auth, gzip returned as-is. | Done and bound behind v1-app `--features goose-http` for cover GETs (`crates/v1-app/src/httpget.rs`), with reqwest fallback. 5-case host test passes live (`v1http_test.c`) |
| `v1js.{c,h}` + `quickjs/` | Player cipher (`yt-js`) without rquickjs. Vendored quickjs-ng v0.18.0 (2.9 MB, LICENSE included) plus a thin wrapper: eval, eval-string, named calls, 512 MiB default limit, deadline interrupt via `JS_SetInterruptHandler`. The wrapper copies eval sources into a NUL-terminated buffer: QuickJS requires `input[input_len] == '\0'`, which Rust string slices do not guarantee. | Done and bound into yt-js behind `--features v1js` (30s per-call deadline the rquickjs path lacks). Wrapper + host test pass `/W4 /WX` (`v1js_test.c`), including loop interruption at the deadline; identical Rust engine tests pass on both backends |

Build a sidecar object for a quick check:

```powershell
$vc = 'C:\BuildTools\VC\Auxiliary\Build\vcvars64.bat'
cmd /c "`"$vc`" >nul 2>&1 && cl /nologo /W4 /c native/csidecar/v1proc.c /I native/csidecar"
```
