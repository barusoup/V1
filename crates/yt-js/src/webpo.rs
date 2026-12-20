// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! `webpo`: minting a Web Proof of Origin (PoToken) the way a browser does.
//!
//! Why this exists: googlevideo now caps unattested stream URLs at the first MiB (and some
//! clients refuse them outright), so a URL with no `pot=` parameter is not playable to the end
//! of the song. The attestation is BotGuard: the homepage carries a challenge
//! (`window.ytAtN(...)`), whose VM script is fetched and run here in QuickJS inside browser
//! stubs. A snapshot of that VM is exchanged at the `GenerateIT` endpoint for an integrity
//! token, from which the VM mints a token bound to a content binding (our visitor data).
//! This is a Rust port of the flow in BgUtils (LuanRT/BgUtils); see that project for the
//! reference implementation this follows step for step.
//!
//! Failure is always an `Err` the caller may degrade from: without a token the resolver's
//! other identities still work wherever YouTube lets them.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use rquickjs::{Context, Runtime};
use tokio::sync::oneshot;

const SHIM: &str = include_str!("webpo_shim.js");
const DRIVER: &str = include_str!("webpo_driver.js");

/// The user agent BotGuard is served to, and the one the integrity calls are made with.
const USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36(KHTML, like Gecko)";
const HOMEPAGE: &str = "https://www.youtube.com";
const GENERATE_IT: &str = "https://www.youtube.com/api/jnn/v1/GenerateIT";
/// The integrity request key for WebPO minting (the same key bgutil-pot and BgUtils use).
const REQUEST_KEY: &str = "O43z0dpjhgX20SCx4KAo";
/// The public API key the integrity endpoints expect.
const GOOG_API_KEY: &str = "AIzaSyDyT5W0Jh49F30Pqqtyfdf7pDLFKLJoAnw";

#[derive(Debug, thiserror::Error)]
pub enum WebPoError {
    #[error("network: {0}")]
    Http(#[from] reqwest::Error),
    #[error("YouTube answered {status} for the {what}")]
    Status { what: &'static str, status: u16 },
    #[error("the homepage carries no BotGuard attestation challenge")]
    NoChallenge,
    #[error("the attestation challenge is incomplete: missing {0}")]
    IncompleteChallenge(&'static str),
    #[error("could not parse the attestation challenge: {0}")]
    Parse(String),
    #[error("BotGuard failed: {0}")]
    BotGuard(String),
    #[error("the integrity token request failed: {0}")]
    GenerateIt(String),
    #[error("the BotGuard engine stopped")]
    Stopped,
}

/// A BotGuard VM loaded and primed with an integrity token, ready to mint PoTokens.
#[derive(Clone)]
pub struct WebPoMinter {
    engine: Engine,
    ttl: Duration,
}

impl WebPoMinter {
    /// Fetch the challenge from the homepage, load its VM, take a snapshot, exchange it for
    /// an integrity token at GenerateIT, and set up the minter. Any step failing is an `Err`;
    /// nothing here has side effects beyond those requests.
    pub async fn create(http: &reqwest::Client) -> Result<WebPoMinter, WebPoError> {
        let html = fetch_text(http, HOMEPAGE, "homepage").await?;
        let (yt_config, challenge) = parse_challenge(&html)?;
        let interpreter_src = fetch_text(
            http,
            &normalize_url(&challenge.interpreter_url),
            "interpreter script",
        )
        .await?;
        let engine = Engine::spawn(
            interpreter_src,
            yt_config,
            challenge.program,
            challenge.global_name,
        )?;
        let botguard_response = engine.snapshot().await?;
        let (integrity_token, ttl) = generate_it(http, &botguard_response).await?;
        let token_bytes = b64_decode(&integrity_token).map_err(WebPoError::GenerateIt)?;
        engine.setup_minter(token_bytes).await?;
        Ok(WebPoMinter {
            engine,
            ttl: Duration::from_secs(ttl),
        })
    }

    /// How long the integrity token behind this minter is expected to stay usable.
    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    /// Mint a PoToken bound to `content_binding` (for stream URLs: the session visitor data).
    pub async fn mint(&self, content_binding: &str) -> Result<String, WebPoError> {
        let bytes = self.engine.mint(content_binding.as_bytes().to_vec()).await?;
        Ok(b64_encode_urlsafe(&bytes))
    }
}

/// The BotGuard challenge carried in the homepage's `window.ytAtN(...)` attestation.
struct Challenge {
    program: String,
    global_name: String,
    interpreter_url: String,
}

/// A "cold-start" PoToken: BgUtils' unsigned packet, where the binding is the only payload
/// and the tail is XORed with two key bytes. Not a proof of anything, but the TV identities
/// accept it today (their stream protection has not yet reached the signed-only state), and
/// it costs nothing to mint, so it serves until the real minter above is warm.
pub fn cold_start_token(binding: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let keys = [(now.as_nanos() & 0xff) as u8, ((now.as_nanos() >> 8) & 0xff) as u8];
    let mut payload = Vec::with_capacity(8 + binding.len());
    payload.push(keys[0]);
    payload.push(keys[1]);
    payload.push(0);
    payload.push(1);
    payload.extend_from_slice(&(now.as_secs() as u32).to_be_bytes());
    payload.extend_from_slice(binding.as_bytes());
    for i in 2..payload.len() {
        payload[i] ^= keys[i % keys.len()];
    }
    let mut packet = Vec::with_capacity(payload.len() + 2);
    packet.push(34);
    packet.push(payload.len() as u8);
    packet.extend_from_slice(&payload);
    b64_encode_urlsafe(&packet)
}

/// The visitor id inside a visitor-data string: bytes 2..13 of its base64 decoding.
pub fn visitor_id(visitor_data: &str) -> Option<String> {
    let decoded = b64_decode(&percent_decode(visitor_data)).ok()?;
    let bytes = decoded.get(2..13)?;
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn b64_encode_urlsafe(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(n >> 6) as usize & 63] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[n as usize & 63] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for &c in s.as_bytes() {
        if c == b'=' {
            break;
        }
        let v = val(c).ok_or_else(|| format!("invalid base64 character {:?}", c as char))?;
        acc = (acc << 6) | v;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Ok(out)
}

fn parse_challenge(html: &str) -> Result<(String, Challenge), WebPoError> {
    let cfg_obj = call_object_start(html, "ytcfg.set(").ok_or(WebPoError::NoChallenge)?;
    let cfg_end = matching_brace(html, cfg_obj).ok_or(WebPoError::NoChallenge)?;
    let yt_config = html[cfg_obj..=cfg_end].to_owned();

    let att_obj =
        call_object_start(html, "window.ytAtN(").ok_or(WebPoError::NoChallenge)?;
    let att_end = matching_brace(html, att_obj).ok_or(WebPoError::NoChallenge)?;
    let att = parse_loose_json(&html[att_obj..=att_end]).ok_or(WebPoError::NoChallenge)?;
    let r_text = att
        .get("R")
        .and_then(|v| v.as_str())
        .ok_or(WebPoError::IncompleteChallenge("R"))?;
    let r: serde_json::Value =
        serde_json::from_str(r_text).map_err(|e| WebPoError::Parse(e.to_string()))?;
    let challenge = r
        .get("bgChallenge")
        .ok_or(WebPoError::IncompleteChallenge("bgChallenge"))?;
    let text = |key: &str| {
        challenge
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .ok_or(WebPoError::IncompleteChallenge(Box::leak(key.to_owned().into_boxed_str())))
    };
    let program = text("program")?;
    let global_name = text("globalName")?;
    let interpreter_url = challenge
        .get("interpreterUrl")
        .and_then(|u| u.get("privateDoNotAccessOrElseTrustedResourceUrlWrappedValue"))
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .ok_or(WebPoError::IncompleteChallenge("interpreterUrl"))?;
    Ok((
        yt_config,
        Challenge {
            program,
            global_name,
            interpreter_url,
        },
    ))
}

/// The index of the `{` opening the first `needle` call whose first argument is an object.
/// Both `ytcfg.set('key', ...)` calls and a no-argument `window.ytAtN()` appear on the
/// homepage before the object forms this parser needs, so matching must skip them.
fn call_object_start(html: &str, needle: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(rel) = html[from..].find(needle) {
        let after = from + rel + needle.len();
        let rest = &html[after..];
        let trimmed = rest.trim_start();
        if let Some(stripped) = trimmed.strip_prefix('{') {
            let bracket = after + (rest.len() - trimmed.len());
            let _ = stripped;
            return Some(bracket);
        }
        from = after;
    }
    None
}

/// The index of the `}` matching the `{` at `start`, honouring quoted strings.
fn matching_brace(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == b'\\' {
                    i += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// Parse the loose JSON `window.ytAtN` carries: single-quoted strings and `\xNN` escapes
/// on top of plain JSON. Returns `None` on anything else malformed.
fn parse_loose_json(s: &str) -> Option<serde_json::Value> {
    let mut parser = LooseParser {
        bytes: s.as_bytes(),
        pos: 0,
    };
    let value = parser.value()?;
    parser.skip_ws();
    if parser.pos == parser.bytes.len() {
        Some(value)
    } else {
        None
    }
}

struct LooseParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl LooseParser<'_> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && (self.bytes[self.pos] as char).is_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn value(&mut self) -> Option<serde_json::Value> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' | b'\'' => self.string().map(serde_json::Value::String),
            b't' => self.literal("true", serde_json::Value::Bool(true)),
            b'f' => self.literal("false", serde_json::Value::Bool(false)),
            b'n' => self.literal("null", serde_json::Value::Null),
            _ => self.number(),
        }
    }

    fn literal(&mut self, text: &str, value: serde_json::Value) -> Option<serde_json::Value> {
        if self.bytes[self.pos..].starts_with(text.as_bytes()) {
            self.pos += text.len();
            Some(value)
        } else {
            None
        }
    }

    fn object(&mut self) -> Option<serde_json::Value> {
        self.pos += 1;
        let mut map = serde_json::Map::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(serde_json::Value::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let value = self.value()?;
            map.insert(key, value);
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        break;
                    }
                }
                b'}' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(serde_json::Value::Object(map))
    }

    fn array(&mut self) -> Option<serde_json::Value> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(serde_json::Value::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        break;
                    }
                }
                b']' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(serde_json::Value::Array(items))
    }

    fn string(&mut self) -> Option<String> {
        let quote = self.peek()?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.bytes.get(self.pos)?;
            self.pos += 1;
            match c {
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'x' => {
                            let hi = self.hex_digit()?;
                            let lo = self.hex_digit()?;
                            out.push((hi << 4) | lo);
                        }
                        b'u' => {
                            let mut code = 0u32;
                            for _ in 0..4 {
                                code = (code << 4) | self.hex_digit()? as u32;
                            }
                            let ch = char::from_u32(code)?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                c if c == quote => break,
                c => out.push(c),
            }
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    fn hex_digit(&mut self) -> Option<u8> {
        let c = *self.bytes.get(self.pos)?;
        self.pos += 1;
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<serde_json::Value> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E' => self.pos += 1,
                _ => break,
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        if let Ok(int) = text.parse::<i64>() {
            return Some(serde_json::Value::Number(int.into()));
        }
        let float: f64 = text.parse().ok()?;
        serde_json::Number::from_f64(float).map(serde_json::Value::Number)
    }
}

async fn fetch_text(
    http: &reqwest::Client,
    url: &str,
    what: &'static str,
) -> Result<String, WebPoError> {
    let resp = http
        .get(url)
        .header("accept", "*/*")
        .header("accept-language", "en-US,en;q=0.7")
        .header("user-agent", USER_AGENT)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(WebPoError::Status {
            what,
            status: status.as_u16(),
        });
    }
    Ok(resp.text().await?)
}

/// Exchange a BotGuard snapshot for an integrity token at the GenerateIT endpoint.
async fn generate_it(
    http: &reqwest::Client,
    botguard_response: &str,
) -> Result<(String, u64), WebPoError> {
    let payload = [REQUEST_KEY, botguard_response];
    let body_text = serde_json::to_string(&payload)
        .map_err(|e| WebPoError::GenerateIt(e.to_string()))?;
    let resp = http
        .post(GENERATE_IT)
        .header("content-type", "application/json+protobuf")
        .header("x-goog-api-key", GOOG_API_KEY)
        .header("x-user-agent", "grpc-web-javascript/0.1")
        .header("user-agent", USER_AGENT)
        .body(body_text)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(WebPoError::Status {
            what: "integrity token",
            status: status.as_u16(),
        });
    }
    let body: serde_json::Value = resp.json().await?;
    let parts = body.as_array().ok_or_else(|| {
        WebPoError::GenerateIt("the integrity response was not an array".into())
    })?;
    let token = parts
        .first()
        .and_then(|v| v.as_str())
        .ok_or_else(|| WebPoError::GenerateIt("no integrityToken in the response".into()))?
        .to_owned();
    let ttl = parts
        .get(1)
        .and_then(|v| v.as_u64())
        .unwrap_or(12 * 60 * 60);
    Ok((token, ttl))
}

fn normalize_url(url: &str) -> String {
    match url.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_owned(),
    }
}

/// The BotGuard VM on its own thread: QuickJS contexts are not `Send`, so the engine lives
/// on a dedicated worker thread behind a channel. Cloning an `Engine` clones the sender.
#[derive(Clone)]
struct Engine {
    tx: mpsc::Sender<Request>,
}

enum Request {
    Snapshot {
        reply: oneshot::Sender<Result<String, WebPoError>>,
    },
    SetupMinter {
        integrity_token: Vec<u8>,
        reply: oneshot::Sender<Result<(), WebPoError>>,
    },
    Mint {
        binding: Vec<u8>,
        reply: oneshot::Sender<Result<Vec<u8>, WebPoError>>,
    },
}

impl Engine {
    fn spawn(
        interpreter_src: String,
        yt_config: String,
        program: String,
        global_name: String,
    ) -> Result<Engine, WebPoError> {
        let (tx, rx) = mpsc::channel::<Request>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), WebPoError>>();
        std::thread::Builder::new()
            .name("webpo-botguard".into())
            .spawn(move || {
                match Worker::new(interpreter_src, yt_config, program, global_name) {
                    Ok(worker) => {
                        let _ = ready_tx.send(Ok(()));
                        worker.run(rx);
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                    }
                }
            })
            .map_err(|e| WebPoError::BotGuard(e.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Engine { tx }),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(WebPoError::Stopped),
        }
    }

    async fn snapshot(&self) -> Result<String, WebPoError> {
        let (reply, result) = oneshot::channel();
        self.tx
            .send(Request::Snapshot { reply })
            .map_err(|_| WebPoError::Stopped)?;
        result.await.map_err(|_| WebPoError::Stopped)?
    }

    async fn setup_minter(&self, integrity_token: Vec<u8>) -> Result<(), WebPoError> {
        let (reply, result) = oneshot::channel();
        self.tx
            .send(Request::SetupMinter {
                integrity_token,
                reply,
            })
            .map_err(|_| WebPoError::Stopped)?;
        result.await.map_err(|_| WebPoError::Stopped)?
    }

    async fn mint(&self, binding: Vec<u8>) -> Result<Vec<u8>, WebPoError> {
        let (reply, result) = oneshot::channel();
        self.tx
            .send(Request::Mint { binding, reply })
            .map_err(|_| WebPoError::Stopped)?;
        result.await.map_err(|_| WebPoError::Stopped)?
    }
}

/// The QuickJS side of the engine. It only ever runs on its own thread (see `Engine`).
struct Worker {
    _runtime: Runtime,
    context: Context,
}

impl Worker {
    fn new(
        interpreter_src: String,
        yt_config: String,
        program: String,
        global_name: String,
    ) -> Result<Worker, WebPoError> {
        let runtime = Runtime::new().map_err(|e| WebPoError::BotGuard(e.to_string()))?;
        runtime.set_memory_limit(512 * 1024 * 1024);
        let context =
            Context::full(&runtime).map_err(|e| WebPoError::BotGuard(e.to_string()))?;
        let params = format!(
            "globalThis.__webpo_params = {{program: {}, globalName: {}}};",
            js_string(&program),
            js_string(&global_name)
        );
        let yt = format!("globalThis.yt = {{config_: {yt_config}}};");
        context.with(|ctx| {
            ctx.eval::<(), _>(SHIM)
                .map_err(|e| WebPoError::BotGuard(js_error(&ctx, e)))?;
            ctx.eval::<(), _>(yt.as_str())
                .map_err(|e| WebPoError::BotGuard(js_error(&ctx, e)))?;
            ctx.eval::<(), _>(interpreter_src.as_str())
                .map_err(|e| WebPoError::BotGuard(js_error(&ctx, e)))?;
            ctx.eval::<(), _>(params.as_str())
                .map_err(|e| WebPoError::BotGuard(js_error(&ctx, e)))?;
            ctx.eval::<(), _>(DRIVER)
                .map_err(|e| WebPoError::BotGuard(js_error(&ctx, e)))?;
            Ok::<_, WebPoError>(())
        })?;
        let worker = Worker {
            _runtime: runtime,
            context,
        };
        worker.pump_until("loaded")?;
        Ok(worker)
    }

    fn run(self, rx: mpsc::Receiver<Request>) {
        for request in rx {
            match request {
                Request::Snapshot { reply } => {
                    let _ = reply.send(self.snapshot());
                }
                Request::SetupMinter {
                    integrity_token,
                    reply,
                } => {
                    let _ = reply.send(self.setup_minter(&integrity_token));
                }
                Request::Mint { binding, reply } => {
                    let _ = reply.send(self.mint(&binding));
                }
            }
        }
    }

    fn snapshot(&self) -> Result<String, WebPoError> {
        self.eval::<()>("globalThis.__webpo_snapshot()")?;
        self.pump_until("snapshot-done")?;
        // The VM may register its minter from work it schedules around the snapshot
        // (a timer or a later job), which the browser event loop would run while the
        // caller awaited the response. Give that work a bounded grace period to land.
        self.wait_for_signal()?;

        let signal_len: u32 = self.eval("__webpo.signal.length")?;
        if signal_len == 0 {
            return Err(WebPoError::BotGuard(
                "the VM produced no minter signal".to_owned(),
            ));
        }
        self.eval::<String>("globalThis.__webpo.response")
    }

    fn setup_minter(&self, integrity_token: &[u8]) -> Result<(), WebPoError> {
        let expr = format!("globalThis.__webpo_setup_minter({})", bytes_literal(integrity_token));
        self.eval::<()>(&expr)?;
        self.pump_until("mint-ready")
    }

    fn mint(&self, binding: &[u8]) -> Result<Vec<u8>, WebPoError> {
        let expr = format!("globalThis.__webpo_mint({})", bytes_literal(binding));
        self.eval::<()>(&expr)?;
        self.pump_until("minted")?;
        let json: String = self.eval("JSON.stringify(globalThis.__webpo.mintResult ? Array.from(globalThis.__webpo.mintResult) : null)")?;
        serde_json::from_str::<Vec<u8>>(&json)
            .map_err(|e| WebPoError::BotGuard(format!("minting gave no token bytes: {e}")))
    }

    /// Keep pumping jobs and due timers until the VM registers its minter signal, or a
    /// bounded grace period passes (in which case the caller reports the empty signal).
    fn wait_for_signal(&self) -> Result<(), WebPoError> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.context.with(|ctx| {
                while ctx.execute_pending_job() {}
                ctx.run_gc();
            });
            let _ = self.eval::<u32>("globalThis.__webpo_run_timers()");
            let len: u32 = self.eval("globalThis.__webpo.signal.length")?;
            if len > 0 || Instant::now() >= deadline {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Drive QuickJS jobs and the shim timer queue until the driver reports `wanted`.
    /// BotGuard's steps are promise-based (or plain calls queued behind them), and QuickJS
    /// runs no event loop of its own, so this pump is that loop. A driver error surfaces at
    /// once; going quiet for a while with work outstanding is a timeout, not a hang.
    fn pump_until(&self, wanted: &str) -> Result<(), WebPoError> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut idle_rounds = 0u32;
        loop {
            let mut progressed = false;
            self.context.with(|ctx| {
                while ctx.execute_pending_job() {
                    progressed = true;
                }
                ctx.run_gc();
            });
            let state: String = self.eval("globalThis.__webpo.state")?;
            if state == "error" {
                let message: String = self
                    .eval("globalThis.__webpo.error")
                    .unwrap_or_default();
                return Err(WebPoError::BotGuard(message));
            }
            if state == wanted {
                return Ok(());
            }
            let timers_ran: u32 = self.eval("globalThis.__webpo_run_timers()")?;
            if !progressed && timers_ran == 0 {
                idle_rounds += 1;
                if idle_rounds > 150 || Instant::now() >= deadline {
                    return Err(WebPoError::BotGuard(format!(
                        "timed out waiting for BotGuard state '{wanted}' (still '{state}')"
                    )));
                }
                std::thread::sleep(Duration::from_millis(2));
            } else {
                idle_rounds = 0;
            }
        }
    }

    fn eval<T>(&self, expr: &str) -> Result<T, WebPoError>
    where
        T: for<'js> rquickjs::FromJs<'js>,
    {
        self.context.with(|ctx| {
            ctx.eval::<T, _>(expr)
                .map_err(|e| WebPoError::BotGuard(js_error(&ctx, e)))
        })
    }
}

fn bytes_literal(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 + 2);
    out.push('[');
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&b.to_string());
    }
    out.push(']');
    out
}

/// A JavaScript string literal (JSON strings are valid JS string literals).
fn js_string(s: &str) -> String {
    serde_json::to_string(s).expect("a string always serialises")
}

/// The message of the exception the engine last threw, or the engine's own error text.
fn js_error(ctx: &rquickjs::Ctx<'_>, err: rquickjs::Error) -> String {
    match ctx.catch().as_exception() {
        Some(ex) => ex.message().unwrap_or_else(|| err.to_string()),
        None => err.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_and_urlsafe_alphabet() {
        assert_eq!(b64_encode_urlsafe(b""), "");
        assert_eq!(b64_encode_urlsafe(b"f"), "Zg==");
        assert_eq!(b64_encode_urlsafe(b"fo"), "Zm8=");
        assert_eq!(b64_encode_urlsafe(b"foo"), "Zm9v");
        assert_eq!(b64_encode_urlsafe(&[0xff, 0xee]), "_-4=");
        assert_eq!(b64_decode("_-4=").unwrap(), vec![0xff, 0xee]);
        assert_eq!(b64_decode("/+4=").unwrap(), vec![0xff, 0xee]);
        assert_eq!(b64_decode("Zm9v").unwrap(), b"foo");
        let data: Vec<u8> = (0u8..=255).collect();
        assert_eq!(b64_decode(&b64_encode_urlsafe(&data)).unwrap(), data);
    }

    #[test]
    fn loose_json_reads_the_homepage_attestation_shape() {
        // The shape `window.ytAtN({...})` carries on the homepage: a single-quoted object
        // whose `R` is a `\xNN`-escaped JSON string containing the challenge.
        let inner = r#"{"bgChallenge":{"program":"prog","globalName":"vm","interpreterUrl":{"privateDoNotAccessOrElseTrustedResourceUrlWrappedValue":"//x.test/vm.js"}}}"#;
        let escaped: String = inner
            .chars()
            .map(|c| format!("\\x{:02x}", c as u32))
            .collect();
        let html = format!(
            "ytcfg.set({{\"EVENT_ID\":\"eid\"}});window.ytAtN({{'R': '{escaped}'}});"
        );
        let (config, challenge) = parse_challenge(&html).expect("challenge");
        assert_eq!(config, "{\"EVENT_ID\":\"eid\"}");
        assert_eq!(challenge.program, "prog");
        assert_eq!(challenge.global_name, "vm");
        assert_eq!(challenge.interpreter_url, "//x.test/vm.js");
        assert_eq!(normalize_url(&challenge.interpreter_url), "https://x.test/vm.js");
    }

    #[test]
    fn cold_start_token_carries_its_binding() {
        // The packet shape BgUtils documents: [34, len, k0, k1, 0, state, ts(4), binding],
        // the tail XORed with the two key bytes.
        let token = cold_start_token("JlertRNPkaE");
        let packet = b64_decode(&token).expect("decodes");
        assert_eq!(packet[0], 34);
        assert_eq!(packet[1] as usize, packet.len() - 2);
        let keys = [packet[2], packet[3]];
        let mut payload = packet[2..].to_vec();
        for i in 2..payload.len() {
            payload[i] ^= keys[i % keys.len()];
        }
        assert_eq!(payload[2], 0);
        assert_eq!(payload[3], 1);
        assert_eq!(&payload[8..], b"JlertRNPkaE");
    }

    #[test]
    fn the_visitor_id_is_bytes_2_to_13_of_the_decoding() {
        // A visitor-data shaped value: version bytes, the id, then padding data.
        let mut raw = vec![0x0a, 0x1e];
        raw.extend_from_slice(b"JlertRNPkaE");
        raw.extend_from_slice(&[0xf0, 0x00]);
        let encoded = b64_encode_urlsafe(&raw).replace('=', "%3D");
        assert_eq!(visitor_id(&encoded).as_deref(), Some("JlertRNPkaE"));
        assert_eq!(visitor_id("not base64 at all!!!"), None);
    }

    #[test]
    fn a_page_without_attestation_is_an_error_not_a_default() {
        assert!(matches!(
            parse_challenge("<html></html>"),
            Err(WebPoError::NoChallenge)
        ));
    }
}