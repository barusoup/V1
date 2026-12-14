# V1 native backend: Goose

Most of V1's backend is being rewritten in Goose (aardappel/goose),
compiled to C and linked into the Rust shell as shared libraries.
Rust keeps only what is genuinely the UI framework's: the vendored
Dream/BedFrame immediate-mode UI on Ash/Vulkan plus winit host loop
(`vendor/dream`, `crates/v1-app/src/{main,ui,widgets,gpu}.rs`).

## Why Goose and not Bend 2

Bend 2 was evaluated first and dropped with evidence:

- There is no Windows build. The installer rejects Windows; releases
  are Linux/macOS only. The compiler is TypeScript run by Bun.
- It runs on this machine through Bun for checking and interpreting
  (hello-world and the guide's GPU-marked `pow2!` both print correct
  results), but its emitted C includes `<sys/mman.h>` and does not
  compile with native Windows compilers.
- GPU builds need clang 19 plus the CUDA toolkit inside WSL. There is
  no WSL distro on this machine.
- It has no library/FFI mode: output is a standalone binary or one
  unstable C file, so the Rust shell could only call it through
  helper processes.

Goose v2026.6 runs natively here: JIT (`goose run`), ahead-of-time
builds, threaded workers (the bundled Mandelbrot sample: 24.5 ms
serial vs 4.1 ms on 24 threads), and `goose build --shared --header`
DLLs callable from C/Rust (verified with a C host: scalars and byte
slices cross correctly).

## Shape of the integration

- Each module in `native/backend/<name>/<name>.goose` is a Goose
  library: plain Goose functions internally, `export fn` at the edge.
- `native/build-backends.ps1` builds them into `native/build/` as
  `<name>.dll` + import `.lib` + generated `.h`.
- The Rust shell loads each DLL **at runtime** (`LoadLibraryW` +
  `GetProcAddress` on a dedicated per-module thread that calls
  `goose_init` once and serves all exports). Import-library linking
  does not work with several Goose DLLs in one binary: every DLL
  exports `goose_init`, and MSVC binds all references to the first
  DLL defining it, leaving the others uninitialized (verified in the
  test binary's import table). Build scripts only assert the DLLs
  exist and copy them beside the binaries for the loader path.
- Two Goose runtime behaviours the ports must respect, both found by
  failing Rust tests and fixed in the wiring: mutations through a
  reference to a pool-table element need copy-out/write-back to
  persist, and dictionary slice keys match by pointer identity, so
  Rust canonicalizes animation names to one allocation per distinct
  name.
- Goose's stdlib has no networking, TLS, or subprocesses (by design,
  "they arrive as extern fns"). Those layers get custom low-level C
  sidecars called via `extern fn`/`extern "lib"` when their turn
  comes: WinHTTP/Schannel for HTTPS, CreateProcess for ffmpeg,
  QuickJS C amalgamation for the player cipher.
- GPU parallelism (investigated and measured on this machine):
  Goose's gfx package can dispatch headless compute
  (`embed_shader("comp", ...)`, proven live on the RTX 5080 via
  D3D12), but it creates its own SDL_GPU device — no sharing with
  the Rust shell's Vulkan device, upload + readback per call, main
  thread only. So offline batch kernels (background frost blur,
  BC7 encode) are slated for banded `thread_fn` workers first
  (measured 6.1x on 24 threads for a tiny job; Goose's own image
  sample does ~1 megapixel/ms single-threaded), with headless
  compute as a later option for the largest images. `simd fn`
  multi-versioning is inert under MSVC (needs clang-cl), so CPU
  vectorization is MSVC `-O2` autovectorization for now. The
  spectrum FFT stays scalar: one 4096-point FFT per audio frame
  is far below dispatch/queue overhead. The Vulkan device itself
  stays owned by Dream in Rust.

## Module status

| Goose module | Rust original | State |
|---|---|---|
| `backend/range/range.goose` | `crates/yt-proxy/src/range.rs` | ported (36 checks), DLL wired into yt-proxy behind `--features goose-range` with pure-Rust fallback; Rust tests pass on both paths |
| `backend/pick/pick.goose` | `crates/yt-stream/src/pick.rs` | ported (7 checks), wired into yt-stream behind `--features goose-pick` with fallback; Rust tests pass on both paths |
| `backend/playlist/playlist_c.goose` | `crates/v1-app/src/playlist.rs` | real C exports (handle table, `V1PlResult{ok,id}` convention), wired into v1-app behind `--features goose-playlist` with mirrored public fields + Rust fallback; tests green on both paths |
| `backend/spectrum/spectrum.goose` | `crates/v1-app/src/spectrum.rs` | ported (16 checks), DLL built |
| `backend/anim/anim_c.goose`, `backend/clock/clock_c.goose` | `crates/v1-app/src/{anim,clock}.rs` | real C exports, wired behind `--features goose-anim`/`goose-clock` (`V1AnimValue` is packed(1) — Rust uses `repr(C, packed)`; clock uses the stateless step export); tests green on both paths |
| `backend/theme/theme.goose` | `crates/v1-app/src/theme.rs` color kernels | ported (29 checks), DLL built |
| `backend/lyrics/lyrics_c.goose` | `crates/yt-lyrics/src/{model,lrc,ttml}.rs` | real C exports incl. `v1ly_load_lines`, wired into yt-lyrics behind `--features goose-lyrics` (handle kept only when Goose agrees with Rust on kind/count/source; >2048-byte lines stay Rust); tests green on both paths |
| `backend/background/background_c.goose` | `crates/v1-app/src/background.rs` frost/box-blur/BC7 | threaded `thread_fn` kernels, byte-equal to serial and Rust (23 checks); frost 1080p 988 ms → 146 ms; real exports verified from a C host |
| `backend/prefs/{prefs,store}.goose` | `crates/v1-app/src/{prefs,store}.rs` | ported (86 checks); JSON writer byte-matches serde_json on fixtures; scalar exports wired behind `--features goose-prefs` (full Prefs state still Rust-side) |
| `backend/library/library_c.goose` | `crates/v1-app/src/{library,vault}.rs` | real C exports (`v1lib_*`/`v1v_*`, staged hits/albums, job/cover drain slots, index JSON), wired behind `--features goose-library` with index-JSON mirror sync; `sweep_disk` stays Rust-side over the mirror; tests green on both paths |
| `backend/background/background_c.goose` wiring | `crates/v1-app/src/background.rs` | frost + BC7 wired into v1-app behind `--features goose-background` with pure-Rust fallback; Rust tests pass on both paths |
| ffmpeg process layer | `vendor/dream-media/src/{tools,process,stream,probe}` | C sidecar `native/csidecar/v1proc.c` bound into dream-media behind `--features v1proc` (v1-app `goose-process` forwards it): bounded captures only, live `Stream` decode stays Rust; Rust tests pass on both paths |
| HTTPS client | cover fetches in `crates/v1-app/src/backend.rs` | C sidecar `native/csidecar/v1http.c` bound behind v1-app `--features goose-http` for cover GETs (`httpget.rs`, capped body, reqwest fallback). Lyrics/Boidu and InnerTube stay reqwest: they read response headers/status with total-timeout semantics, and InnerTube is POST. GET-only limits documented in `native/csidecar/README.md` |
| Player cipher JS engine | `crates/yt-js` (rquickjs) | C sidecar `native/csidecar/v1js.c` over vendored quickjs-ng v0.18.0 bound into yt-js behind `--features v1js`, gaining the 30s deadline the rquickjs path lacks; identical synthetic-player tests pass on both backends |
| Backend routing policy | `crates/v1-app/src/backend.rs` decisions | `backend/backend_c.goose` (42 checks) wired behind `--features goose-backend`: refusal-event table, serve-loop dispatch, gate limits, retry backoff, cover-URL rewrite. Tokio execution stays Rust (Goose has no async runtime and no POST HTTP), so this is the policy layer, not the task loop |
| HTTP client + proxy + probe | `yt-client`, `yt-proxy`, `yt-stream` | stays reqwest (POST/InnerTube, range proxy streaming); Goose-side ports exist for range/pick decisions |

All Goose exports and C sidecars are now wired into Rust behind
per-module features (`goose-range`, `goose-pick`, `goose-background`,
`goose-prefs`, `goose-clock`, `goose-anim`, `goose-playlist`,
`goose-library`, `goose-lyrics`, `goose-backend`, `goose-http`,
`goose-process`, `v1proc`, `v1js`), each with the pure-Rust
implementation as fallback; the full v1-app suite (105 tests) and
the yt-lyrics (48), yt-proxy (10), yt-stream (8), yt-js (8) and
dream-media suites pass with all features on and with all off.

What deliberately remains in Rust: the tokio task loop and every
async execution path in `backend.rs` (Goose has no async runtime),
InnerTube POST and the range proxy's streaming (v1http is GET-only),
ffmpeg stream decode (v1proc is bounded capture only), and the
Dream/BedFrame UI shell. One sidecar lesson worth keeping:
vendored QuickJS `JS_Eval` requires `input[input_len] == '\0'`, which
Rust string slices do not guarantee — `v1js.c` now copies the source
into a terminated buffer before evaluating.

## Toolchain

Pinned Goose release lives in `native/.tools/` (gitignored):

```powershell
gh release download v2026.6 --repo aardappel/goose --pattern "*windows*" --dir native/.tools/goose-dl
Expand-Archive native/.tools/goose-dl/goose-v2026.6-windows-x64.zip -DestinationPath native/.tools/goose
```

Verify: `native/.tools/goose/goose-v2026.6-windows-x64/goose.exe version`
prints `goose v2026.6`. `goose toolchain` should find MSVC under
`C:\BuildTools`. No PATH changes are made; scripts call the exe by
full path.

## Build and test

```powershell
# Build all backend DLLs into native/build/
./native/build-backends.ps1

# Per-module standalone tests (Rust unit tests are the oracle)
& native/.tools/goose/goose-v2026.6-windows-x64/goose.exe run native/backend/range/test_range.goose
```
