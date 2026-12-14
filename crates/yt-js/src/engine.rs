// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! The JavaScript engine that runs YouTube's player script.
//!
//! QuickJS is single-threaded, so the engine lives on one thread of its own. Callers send a
//! request and wait for the answer on a oneshot channel, which keeps the engine off every async
//! worker thread.

use std::sync::mpsc;

#[cfg(not(feature = "v1js"))]
use rquickjs::{Context, Runtime};
use tokio::sync::oneshot;

use crate::discover::Entries;

const SHIM: &str = include_str!("shim.js");

/// The closing line of the player's module, as it appears in `base.js`. The exports are placed
/// just before it, so they run inside the closure and can see the player's own functions.
const CLOSURE_TAIL: &str = "})(_yt_player);";

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum EngineError {
    #[error("the player script did not load: {0}")]
    Load(String),
    #[error("deciphering failed: {0}")]
    Call(String),
    #[error("the engine stopped")]
    Stopped,
}

enum Request {
    Build {
        url: String,
        cipher: Option<(String, String)>,
        reply: oneshot::Sender<Result<String, EngineError>>,
    },
    Sig {
        s: String,
        reply: oneshot::Sender<Result<String, EngineError>>,
    },
}

/// Handle to the engine thread.
#[derive(Clone)]
pub struct Engine {
    tx: mpsc::Sender<Request>,
}

impl Engine {
    /// Start the engine thread with `player_src` loaded. Returns once the player has loaded, or
    /// with the reason it did not.
    pub fn spawn(player_src: String, entries: Entries) -> Result<Engine, EngineError> {
        let (tx, rx) = mpsc::channel::<Request>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), EngineError>>();
        std::thread::Builder::new()
            .name("yt-js".to_owned())
            .spawn(move || match Worker::new(&player_src, &entries) {
                Ok(worker) => {
                    let _ = ready_tx.send(Ok(()));
                    for request in rx {
                        match request {
                            Request::Build { url, cipher, reply } => {
                                let _ = reply.send(worker.build(&url, cipher));
                            }
                            Request::Sig { s, reply } => {
                                let _ = reply.send(worker.sig(&s));
                            }
                        }
                    }
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            })
            .map_err(|e| EngineError::Load(e.to_string()))?;
        ready_rx.recv().map_err(|_| EngineError::Stopped)??;
        Ok(Engine { tx })
    }

    /// The URL with its signature set and its `n` transform applied.
    pub async fn build(
        &self,
        url: &str,
        cipher: Option<(&str, &str)>,
    ) -> Result<String, EngineError> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Request::Build {
                url: url.to_owned(),
                cipher: cipher.map(|(s, sp)| (s.to_owned(), sp.to_owned())),
                reply,
            })
            .map_err(|_| EngineError::Stopped)?;
        answer.await.map_err(|_| EngineError::Stopped)?
    }

    /// The signature for a ciphered `s` value, on its own.
    pub async fn sig(&self, s: &str) -> Result<String, EngineError> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Request::Sig {
                s: s.to_owned(),
                reply,
            })
            .map_err(|_| EngineError::Stopped)?;
        answer.await.map_err(|_| EngineError::Stopped)?
    }
}

/// The player source with the exports spliced in before the closure tail, calling the closure
/// with the global as `this` as a browser does. Shared by both engine backends.
fn spliced_body(player_src: &str, entries: &Entries) -> Result<String, EngineError> {
    let idx = player_src
        .rfind(CLOSURE_TAIL)
        .ok_or_else(|| EngineError::Load("the player's closure tail is missing".into()))?;
    let exports = exports_for(entries);
    // Without `this` as the global the player's `var window = this` reads undefined.
    Ok(format!(
        "{}{}}}).call(globalThis, _yt_player);{}",
        &player_src[..idx],
        exports,
        &player_src[idx + CLOSURE_TAIL.len()..]
    ))
}

/// The `sig`/`build` expression strings, identical for both backends: JSON-escaped arguments
/// (see `js_string`) inside the same `globalThis.__ytjs.*` calls the rquickjs path has always
/// evaluated.
fn build_expr(url: &str, cipher: &Option<(String, String)>) -> String {
    let (s, sp) = match cipher {
        Some((s, sp)) => (js_string(s), js_string(sp)),
        None => ("null".to_owned(), "null".to_owned()),
    };
    format!("globalThis.__ytjs.build({}, {s}, {sp})", js_string(url))
}

fn sig_expr(s: &str) -> String {
    format!("globalThis.__ytjs.sig({})", js_string(s))
}

#[cfg(not(feature = "v1js"))]
struct Worker {
    // The runtime must outlive the context. Keep both for the life of the thread.
    _runtime: Runtime,
    context: Context,
}

#[cfg(not(feature = "v1js"))]
impl Worker {
    fn new(player_src: &str, entries: &Entries) -> Result<Worker, EngineError> {
        let body = spliced_body(player_src, entries)?;

        let runtime = Runtime::new().map_err(|e| EngineError::Load(e.to_string()))?;
        runtime.set_memory_limit(512 * 1024 * 1024);
        let context = Context::full(&runtime).map_err(|e| EngineError::Load(e.to_string()))?;

        context.with(|ctx| {
            ctx.eval::<(), _>("var _yt_player = {};")
                .map_err(|e| EngineError::Load(js_error(&ctx, e)))?;
            ctx.eval::<(), _>(SHIM)
                .map_err(|e| EngineError::Load(js_error(&ctx, e)))?;
            ctx.eval::<(), _>(body.as_str())
                .map_err(|e| EngineError::Load(js_error(&ctx, e)))?;
            Ok::<_, EngineError>(())
        })?;

        Ok(Worker {
            _runtime: runtime,
            context,
        })
    }

    fn build(&self, url: &str, cipher: Option<(String, String)>) -> Result<String, EngineError> {
        self.eval_string(&build_expr(url, &cipher))
    }

    fn sig(&self, s: &str) -> Result<String, EngineError> {
        self.eval_string(&sig_expr(s))
    }

    fn eval_string(&self, expr: &str) -> Result<String, EngineError> {
        self.context.with(|ctx| {
            ctx.eval::<String, _>(expr)
                .map_err(|e| EngineError::Call(js_error(&ctx, e)))
        })
    }
}

/// The deadline armed around every v1js operation. The rquickjs path has no deadline at all, so
/// this is new behaviour under `--features v1js`: a player build that loops forever (or a
/// decipher call that hangs) now fails with an interruption after 30s of CPU time instead of
/// hanging the engine thread forever. The clock is `clock()` CPU time, re-armed per operation,
/// so each load step and each `sig`/`build` call gets its own full 30s.
#[cfg(feature = "v1js")]
const V1JS_DEADLINE_MS: u64 = 30_000;

/// Matches the rquickjs path's `runtime.set_memory_limit(512 * 1024 * 1024)`; the C wrapper
/// applies it with `JS_SetMemoryLimit` at creation.
#[cfg(feature = "v1js")]
const V1JS_MEM_LIMIT: usize = 512 * 1024 * 1024;

#[cfg(feature = "v1js")]
mod v1js_ffi {
    use std::ffi::c_void;

    pub const OK: i32 = 0;
    pub const EINVAL: i32 = -1;
    pub const ENOMEM: i32 = -2;
    pub const EEXCEPTION: i32 = -3;
    pub const EINTERRUPTED: i32 = -4;
    pub const EBUFFER: i32 = -5;
    pub const ETYPE: i32 = -6;

    #[repr(C)]
    pub struct Ctx {
        _private: [u8; 0],
        _marker: std::marker::PhantomData<*mut c_void>,
    }

    unsafe extern "C" {
        pub fn v1js_create(mem_limit_bytes: usize) -> *mut Ctx;
        pub fn v1js_free(ctx: *mut Ctx);
        pub fn v1js_set_deadline_ms(ctx: *mut Ctx, ms: u64);
        pub fn v1js_eval(
            ctx: *mut Ctx,
            src: *const u8,
            len: usize,
            errbuf: *mut u8,
            errcap: usize,
        ) -> i32;
        pub fn v1js_eval_string(
            ctx: *mut Ctx,
            expr: *const u8,
            len: usize,
            out: *mut u8,
            out_cap: usize,
            out_len: *mut usize,
            errbuf: *mut u8,
            errcap: usize,
        ) -> i32;
    }
}

/// The C error text if the wrapper copied one, else a named fallback for the code.
#[cfg(feature = "v1js")]
fn v1js_message(rc: i32, errbuf: &[u8]) -> String {
    let end = errbuf.iter().position(|&b| b == 0).unwrap_or(errbuf.len());
    let text = String::from_utf8_lossy(&errbuf[..end]).into_owned();
    if !text.is_empty() {
        return text;
    }
    let name = match rc {
        v1js_ffi::EINVAL => "EINVAL",
        v1js_ffi::ENOMEM => "ENOMEM",
        v1js_ffi::EEXCEPTION => "EEXCEPTION",
        v1js_ffi::EINTERRUPTED => "EINTERRUPTED",
        v1js_ffi::EBUFFER => "EBUFFER",
        v1js_ffi::ETYPE => "ETYPE",
        _ => "unknown error",
    };
    format!("v1js error {rc} ({name})")
}

/// One load step on a raw v1js context, mapping failures to `EngineError::Load` as the
/// rquickjs path does with its three `ctx.eval` steps.
#[cfg(feature = "v1js")]
fn v1js_eval_load(
    ctx: *mut v1js_ffi::Ctx,
    src: &str,
) -> Result<(), EngineError> {
    // SAFETY: `ctx` is a live v1js context owned by the engine thread, used only here.
    unsafe {
        v1js_ffi::v1js_set_deadline_ms(ctx, V1JS_DEADLINE_MS);
        let mut errbuf = [0u8; 4096];
        let rc = v1js_ffi::v1js_eval(
            ctx,
            src.as_ptr(),
            src.len(),
            errbuf.as_mut_ptr(),
            errbuf.len(),
        );
        if rc == v1js_ffi::OK {
            Ok(())
        } else {
            Err(EngineError::Load(v1js_message(rc, &errbuf)))
        }
    }
}

#[cfg(feature = "v1js")]
struct Worker {
    // Raw v1js context. Created, used and freed on the engine thread only (QuickJS is
    // single-threaded); never sent anywhere after creation.
    ctx: *mut v1js_ffi::Ctx,
}

#[cfg(feature = "v1js")]
impl Worker {
    fn new(player_src: &str, entries: &Entries) -> Result<Worker, EngineError> {
        let body = spliced_body(player_src, entries)?;
        // SAFETY: creating a context has no preconditions beyond the call itself.
        let ctx = unsafe { v1js_ffi::v1js_create(V1JS_MEM_LIMIT) };
        if ctx.is_null() {
            return Err(EngineError::Load(
                "v1js_create failed: could not create the QuickJS runtime".into(),
            ));
        }
        // The same three load steps, in the same order, as the rquickjs path.
        for step in ["var _yt_player = {};", SHIM, body.as_str()] {
            if let Err(e) = v1js_eval_load(ctx, step) {
                // SAFETY: `ctx` is still ours and still on this thread.
                unsafe { v1js_ffi::v1js_free(ctx) };
                return Err(e);
            }
        }
        // Disarm until the next call re-arms its own deadline.
        // SAFETY: same as above.
        unsafe { v1js_ffi::v1js_set_deadline_ms(ctx, 0) };
        Ok(Worker { ctx })
    }

    fn build(&self, url: &str, cipher: Option<(String, String)>) -> Result<String, EngineError> {
        self.eval_string(&build_expr(url, &cipher))
    }

    fn sig(&self, s: &str) -> Result<String, EngineError> {
        self.eval_string(&sig_expr(s))
    }

    fn eval_string(&self, expr: &str) -> Result<String, EngineError> {
        // SAFETY: operations on `self.ctx` happen only on this (engine) thread, which owns it.
        unsafe {
            let mut errbuf = [0u8; 4096];
            // Results are short (a signature, a URL), so the first buffer almost always fits.
            // On EBUFFER the wrapper reports the needed length and the expression is simply
            // evaluated again into a correctly sized buffer; sig/build are pure calls.
            let mut cap: usize = 16 * 1024;
            loop {
                v1js_ffi::v1js_set_deadline_ms(self.ctx, V1JS_DEADLINE_MS);
                let mut out = vec![0u8; cap];
                let mut out_len: usize = 0;
                let rc = v1js_ffi::v1js_eval_string(
                    self.ctx,
                    expr.as_ptr(),
                    expr.len(),
                    out.as_mut_ptr(),
                    cap,
                    &mut out_len,
                    errbuf.as_mut_ptr(),
                    errbuf.len(),
                );
                match rc {
                    v1js_ffi::OK => {
                        return String::from_utf8(out[..out_len].to_vec())
                            .map_err(|e| EngineError::Call(e.to_string()));
                    }
                    v1js_ffi::EBUFFER => {
                        let needed = out_len.saturating_add(1);
                        if needed <= cap || needed > 64 * 1024 * 1024 {
                            return Err(EngineError::Call(v1js_message(rc, &errbuf)));
                        }
                        cap = needed;
                    }
                    _ => return Err(EngineError::Call(v1js_message(rc, &errbuf))),
                }
            }
        }
    }
}

#[cfg(feature = "v1js")]
impl Drop for Worker {
    fn drop(&mut self) {
        // SAFETY: `self.ctx` was created on this thread and is freed exactly once, here.
        unsafe { v1js_ffi::v1js_free(self.ctx) };
        self.ctx = std::ptr::null_mut();
    }
}

/// A JavaScript string literal for `s`. JSON strings are valid JavaScript string literals.
fn js_string(s: &str) -> String {
    serde_json::to_string(s).expect("a string always serialises")
}

/// The message of the exception the engine last threw, or the engine's own error text.
#[cfg(not(feature = "v1js"))]
fn js_error(ctx: &rquickjs::Ctx<'_>, err: rquickjs::Error) -> String {
    match ctx.catch().as_exception() {
        Some(ex) => ex.message().unwrap_or_else(|| err.to_string()),
        None => err.to_string(),
    }
}

/// Exports injected inside the player's closure: the signature pipeline and the URL builder.
///
/// The builder is picked at runtime from the URL class's own methods, by asking each one for a
/// URL on a throwaway instance. That keeps the dispatch arguments out of the code entirely.
fn exports_for(e: &Entries) -> String {
    let p = &e.sig;
    format!(
        r#";
globalThis.__ytjs = (function () {{
  var builder = null;
  function pickBuilder() {{
    if (builder) return builder;
    var probe = "https://x.googlevideo.com/videoplayback?itag=140&n=probe";
    var names = Object.getOwnPropertyNames(g.{class}.prototype);
    for (var i = 0; i < names.length; i++) {{
      var name = names[i];
      if (name === "constructor") continue;
      try {{
        var out = new g.{class}(probe, true)[name]();
        if (typeof out === "string" && out.indexOf("videoplayback") >= 0) {{
          builder = name;
          return name;
        }}
      }} catch (err) {{}}
    }}
    throw new Error("no URL builder found on the player's URL class");
  }}
  function sig(s) {{
    return {second}(
      {second_op},
      {second_key},
      {first}({first_op}, {first_key}, {helper}({helper_op}, {helper_key}, s))
    );
  }}
  return {{
    sig: function (s) {{
      return sig(s);
    }},
    build: function (url, s, sp) {{
      var c = new g.{class}(url, true);
      if (s !== null) c.set(sp, sig(s));
      return c[pickBuilder()]();
    }}
  }};
}})();
"#,
        class = e.url_class,
        first = p.first.name,
        first_op = p.first.op,
        first_key = p.first.key,
        second = p.second.name,
        second_op = p.second.op,
        second_key = p.second.key,
        helper = p.helper.name,
        helper_op = p.helper.op,
        helper_key = p.helper.key,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::{Call, SigPipeline};

    /// A minimal player build with the shape the engine splices exports into: a closure
    /// called with `_yt_player`, cipher helpers that append a marker each, and a URL class
    /// whose `build` method returns a `videoplayback` URL carrying the `sig` param.
    const PLAYER: &str = r#"
(function (g) {
  function H(op, key, s) { return s + "H"; }
  function D1(op, key, s) { return s + "1"; }
  function D2(op, key, s) { return s + "2"; }
  function Qv(url, flag) { this.url = url; this.params = {}; }
  Qv.prototype.set = function (k, v) { this.params[k] = v; };
  Qv.prototype.build = function () {
    return this.url + "&sig=" + (this.params.sig || "");
  };
  g.Qv = Qv;
})(_yt_player);
"#;

    fn entries() -> Entries {
        Entries {
            sig: SigPipeline {
                helper: Call { name: "H".into(), op: 4, key: 7316 },
                first: Call { name: "D1".into(), op: 1, key: 898 },
                second: Call { name: "D2".into(), op: 16, key: 4471 },
            },
            url_class: "Qv".into(),
            sts: None,
        }
    }

    /// Runs against whichever backend the crate was built with (rquickjs by default, the
    /// v1js C sidecar under `--features v1js`): both must load the player and decipher
    /// and build identically.
    #[test]
    fn loads_a_player_and_deciphers_and_builds() {
        let worker = Worker::new(PLAYER, &entries()).expect("synthetic player loads");
        assert_eq!(worker.sig("abc").expect("sig runs"), "abcH12");
        let url = "https://x.googlevideo.com/videoplayback?itag=140&n=probe";
        assert_eq!(
            worker
                .build(url, Some(("abc".into(), "sig".into())))
                .expect("build runs"),
            format!("{url}&sig=abcH12")
        );
        assert_eq!(
            worker.build(url, None).expect("build without cipher runs"),
            format!("{url}&sig=")
        );
    }

    #[test]
    fn a_broken_player_fails_at_load() {
        let err = Worker::new("(function (g) { var broken = ; })(_yt_player);", &entries())
            .err()
            .expect("broken player is refused");
        assert!(matches!(err, EngineError::Load(_)), "got: {err}");
    }
}
