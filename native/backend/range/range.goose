// range.goose -- Goose port of crates/yt-proxy/src/range.rs.
//
// Parses the client's `Range` header and decides which bytes to serve.
// Semantics are identical to the Rust module: single-range only
// (multi-range -> Full), the same trim rules, u64 overflow is invalid
// (like Rust parse::<u64> failing), and resolve_window returns ok=false
// exactly in the Rust `None` (416) cases.
//
// The exported `v1_*` functions are the C surface for the Rust shell.
// All exported structs are flat and made only of u64 fields, so Goose's
// packed layout matches the C header layout field for field.

enum Want {
    Full,
    // `end` is meaningful only when `has_end` is true (Rust Option<u64>).
    Range { start: u64, has_end: bool, end: u64 },
}

// ---- byte helpers ---------------------------------------------------------

// Decode one UTF-8 code point at s[i..]. Returns (code point, byte length).
// Invalid or truncated sequences decode as the single raw byte, so callers
// treat them as ordinary non-space bytes. Callers pass valid UTF-8 (the
// Rust shell passes &str bytes), where this matches Rust char decoding.
fn decode_cp(s: const u8[:], i: i64) -> u64, i64 {
    let b0: u64 = s[i];
    if b0 < 0x80 { return b0, 1; }
    var n:      i64 = 0;
    var cp:     u64 = 0;
    var min_cp: u64 = 0;
    if b0 >= 0xC2 && b0 <= 0xDF { n = 2; cp = b0 & 0x1F; min_cp = 0x80; }
    else if b0 >= 0xE0 && b0 <= 0xEF { n = 3; cp = b0 & 0x0F; min_cp = 0x800; }
    else if b0 >= 0xF0 && b0 <= 0xF4 { n = 4; cp = b0 & 0x07; min_cp = 0x10000; }
    else { return b0, 1; }
    if i + n > s.len { return b0, 1; }
    var k: i64 = 1;
    while k < n {
        let bx: u64 = s[i + k];
        if bx < 0x80 || bx > 0xBF { return b0, 1; }
        cp = (cp << 6) | (bx & 0x3F);
        k += 1;
    }
    if cp < min_cp || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF) { return b0, 1; }
    return cp, n;
}

// Rust char::is_whitespace (the Unicode White_Space property), as used by
// str::trim / trim_start. Goose std's trim is ASCII-only, so it is not used.
fn is_rust_space(cp: u64) -> bool {
    if cp >= 0x09 && cp <= 0x0D { return true; }
    if cp == 0x20 || cp == 0x85 || cp == 0xA0 || cp == 0x1680 { return true; }
    if cp >= 0x2000 && cp <= 0x200A { return true; }
    if cp == 0x2028 || cp == 0x2029 || cp == 0x202F { return true; }
    return cp == 0x205F || cp == 0x3000;
}

fn trim_bytes(s: const u8[:]) -> const u8[:] {
    var lo: i64 = 0;
    while lo < s.len {
        let cp, n = decode_cp(s, lo);
        if !is_rust_space(cp) { break; }
        lo += n;
    }
    var hi: i64 = lo;
    var i:  i64 = lo;
    while i < s.len {
        let cp, n = decode_cp(s, i);
        i += n;
        if !is_rust_space(cp) { hi = i; }
    }
    return s[lo..hi];
}

fn trim_start_bytes(s: const u8[:]) -> const u8[:] {
    var lo: i64 = 0;
    while lo < s.len {
        let cp, n = decode_cp(s, lo);
        if !is_rust_space(cp) { break; }
        lo += n;
    }
    return s[lo..];
}

// Rust str::parse::<u64>: optional leading '+', then ASCII digits, whole
// string, no overflow. Empty, '-', spaces and any non-digit are invalid.
fn parse_u64(s: const u8[:]) -> u64, bool {
    var i: i64 = 0;
    if s.len > 0 && s[0] == '+' { i = 1; }
    if i >= s.len { return 0, false; }
    let max: u64 = 18446744073709551615;
    var v: u64 = 0;
    while i < s.len {
        let c: u64 = s[i];
        let d: u64 = c - 48;
        if d > 9 { return 0, false; }
        if v > (max - d) / 10 { return 0, false; }
        v = v * 10 + d;
        i += 1;
    }
    return v, true;
}

// First index of byte b in s, or -1.
fn find_byte(s: const u8[:], b: u8) -> i64 {
    var i: i64 = 0;
    while i < s.len {
        if s[i] == b { return i; }
        i += 1;
    }
    return -1;
}

// Last index of byte b in s, or -1.
fn rfind_byte(s: const u8[:], b: u8) -> i64 {
    var i: i64 = s.len - 1;
    while i >= 0 {
        if s[i] == b { return i; }
        i -= 1;
    }
    return -1;
}

fn starts_with_bytes(s: const u8[:], p: const u8[:]) -> bool {
    if p.len > s.len { return false; }
    var i: i64 = 0;
    while i < p.len {
        if s[i] != p[i] { return false; }
        i += 1;
    }
    return true;
}

// ---- parse_range -----------------------------------------------------------

// Parse a `Range` header. Only single-range `bytes=` forms are supported.
// Anything else is treated as a full request, which is what a player
// expects when a server ignores ranges. `present` is Rust's Option: false
// (no header) is always Full. An empty header is also Full, so the C
// surface's len==0 case needs no separate signal.
fn parse_range_opt(header: const u8[:], present: bool) -> Want {
    if !present { return Want.Full; }
    let t = trim_bytes(header);
    if !starts_with_bytes(t, "bytes=") { return Want.Full; }
    let value = t[6..];
    // Multi-range is not served.
    if find_byte(value, ',') >= 0 { return Want.Full; }
    let dash = find_byte(value, '-');
    if dash < 0 { return Want.Full; }
    let start_s = trim_bytes(value[..dash]);
    let start, ok_start = parse_u64(start_s);
    if !ok_start { return Want.Full; }
    let end_s = trim_bytes(value[dash + 1..]);
    if end_s.len == 0 {
        return Want.Range { start: start, has_end: false, end: 0 };
    }
    let end, ok_end = parse_u64(end_s);
    if !ok_end { return Want.Full; }
    return Want.Range { start: start, has_end: true, end: end };
}

fn parse_range(header: const u8[:]) -> Want {
    return parse_range_opt(header, true);
}

// ---- resolve_window --------------------------------------------------------

// The inclusive byte window to serve out of a file of `total` bytes.
// ok=false is Rust's None: the one case that answers 416.
fn resolve_window(want: Want, total: u64) -> u64, u64, bool {
    if total == 0 { return 0, 0, false; }
    return window_of(want, total);
}

fn window_of(w: Want.Full, total: u64) -> u64, u64, bool {
    return 0, total - 1, true;
}

fn window_of(r: Want.Range, total: u64) -> u64, u64, bool {
    if r.start >= total { return 0, 0, false; }
    let last: u64 = total - 1;
    var end: u64 = last;
    if r.has_end && r.end < last { end = r.end; }
    if end < r.start { return 0, 0, false; }
    return r.start, end, true;
}

// ---- parse_content_range / total_from_content_range ------------------------

// (first, last, total) from a `Content-Range: bytes 0-1023/12345` header.
// ok=false for the forms that do not say all three (`bytes */12345`, an
// unknown total `*`).
fn parse_content_range(value: const u8[:]) -> u64, u64, u64, bool {
    let t = trim_bytes(value);
    if !starts_with_bytes(t, "bytes") { return 0, 0, 0, false; }
    let rest = trim_start_bytes(t[5..]);
    let slash = find_byte(rest, '/');
    if slash < 0 { return 0, 0, 0, false; }
    let span = rest[..slash];
    let total_s = rest[slash + 1..];
    let dash = find_byte(span, '-');
    if dash < 0 { return 0, 0, 0, false; }
    let first, ok_first = parse_u64(trim_bytes(span[..dash]));
    if !ok_first { return 0, 0, 0, false; }
    let last, ok_last = parse_u64(trim_bytes(span[dash + 1..]));
    if !ok_last { return 0, 0, 0, false; }
    let total, ok_total = parse_u64(trim_bytes(total_s));
    if !ok_total { return 0, 0, 0, false; }
    return first, last, total, true;
}

// total from a `Content-Range: bytes 0-0/12345` header (after the last '/').
fn total_from_content_range(value: const u8[:]) -> u64, bool {
    let slash = rfind_byte(value, '/');
    if slash < 0 { return 0, false; }
    return parse_u64(trim_bytes(value[slash + 1..]));
}

// ---- C export surface -------------------------------------------------------
// kind: 0 = Full, 1 = Range. has_end / ok: 0 or 1.
// Totals are u64 in the structs; v1_total_from_content_range returns i64
// with -1 for invalid, so totals >= 2^63 (never seen for file sizes) would
// wrap -- the Rust shell must not rely on those.

struct V1RangeResult { kind: u64, start: u64, has_end: u64, end: u64 }
struct V1WindowResult { ok: u64, start: u64, end: u64 }
struct V1ContentRangeResult { ok: u64, first: u64, last: u64, total: u64 }

// len==0 (no header, or an empty header) is Full, exactly as in Rust.
export "v1_parse_range" fn v1_parse_range(data: const u8[:]) -> V1RangeResult {
    let w = parse_range(data);
    match w {
        Full => V1RangeResult { kind: 0, start: 0, has_end: 0, end: 0 },
        Range r => V1RangeResult {
            kind:    1,
            start:   r.start,
            has_end: if r.has_end { 1 } else { 0 },
            end:     r.end,
        },
    }
}

export "v1_resolve_window" fn v1_resolve_window(kind: u64, start: u64, has_end: u64, end: u64, total: u64) -> V1WindowResult {
    var w: Want = Want.Full;
    if kind == 1 {
        w = Want.Range { start: start, has_end: has_end != 0, end: end };
    }
    let s, e, ok = resolve_window(w, total);
    return V1WindowResult { ok: if ok { 1 } else { 0 }, start: s, end: e };
}

export "v1_parse_content_range" fn v1_parse_content_range(data: const u8[:]) -> V1ContentRangeResult {
    let first, last, total, ok = parse_content_range(data);
    return V1ContentRangeResult {
        ok:    if ok { 1 } else { 0 },
        first: first,
        last:  last,
        total: total,
    };
}

// -1 when invalid. Valid totals are < 2^63 in practice (file sizes).
export "v1_total_from_content_range" fn v1_total_from_content_range(data: const u8[:]) -> i64 {
    let total, ok = total_from_content_range(data);
    if !ok { return -1; }
    return total as! i64;
}

fn main() {}
