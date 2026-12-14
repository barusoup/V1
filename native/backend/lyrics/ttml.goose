// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only
//
// Goose port of crates/yt-lyrics/src/ttml.rs. The line is the <p>; its
// time is the begin on the <p>, or the nearest enclosing <div>'s begin
// when the <p> has none; the text is every text node inside the <p> at
// any depth, whitespace-squashed. Word timing is not kept.
//
// Goose stdlib has no XML reader (docs/stdlib.md lists none), so this is
// a small scanner mirroring the quick-xml event semantics ttml.rs uses:
// Start/End/Text/GeneralRef events, with end-name checking on. Where the
// scanner's tolerance differs from quick-xml, it is listed here:
//
//  * Empty elements (<p/>, <div/>, <span/>): quick-xml reports Event::Empty
//    and ttml.rs ignores it, so <p/> makes NO line and <div/> pushes no
//    begin. Mirrored exactly, not "fixed".
//  * CDATA sections: quick-xml reports Event::CData, which ttml.rs also
//    ignores (even inside a <p>, the bytes are dropped). Mirrored: the
//    section is skipped, content and all.
//  * Comments, processing instructions and DOCTYPE/other <!...> decls are
//    skipped as quick-xml's ignored events. A DOCTYPE internal subset is
//    skipped by bracket depth (quotes respected); an unterminated one is
//    an error, as an unterminated comment/PI/CDATA is.
//  * Truncated markup (EOF inside a tag, quote, comment, CDATA or PI) is
//    an error, matching quick-xml's UnexpectedEof from read_event.
//  * End-tag checking: an end tag must match the innermost open element
//    (full qualified name), and a stray end tag with nothing open is an
//    error, matching quick-xml's default check_end_names. But EOF with
//    elements still open is NOT an error: quick-xml returns Event::Eof
//    regardless, and an unfinished <p> is dropped, never emitted.
//  * A '<' that does not start a name, '/', '!', '?' (e.g. "< p>" or a
//    trailing "<") is an error here; quick-xml likewise fails to parse
//    it as a tag. A raw '<' inside text therefore ends the document in
//    error unless it forms a tag, same as XML.
//  * Entities: only the five predefined names and numeric character
//    references are resolved, inside <p> text only (outside a <p> the
//    bytes are never decoded, so a bad reference there is not an error,
//    matching ttml.rs). An unknown named reference is kept literally as
//    "&name;" (ttml.rs:96). A numeric reference that is not a valid Rust
//    char (0 is allowed by char::from_u32... surrogates and > U+10FFFF
//    are not, and neither is a non-numeric body) is an error, as
//    resolve_char_ref errors. A '&' with no ';' before the next '<' or
//    EOF is an error; quick-xml surfaces that as an error too, though
//    its message differs. Char refs producing control characters are
//    kept (char::from_u32 allows them; squash treats most as spaces).
//  * Attribute values are NOT entity-decoded: ttml.rs reads the raw
//    attribute bytes (try_get_attribute(...).value), so begin="&#49;"
//    is the literal text "&#49;" and fails parse_time. Mirrored.
//  * Malformed attributes (unquoted value, missing '=', stray '/'):
//    quick-xml reports the error lazily from try_get_attribute, which
//    begin_of turns into None via .ok()?, so the element still counts
//    with no begin and parsing continues. Mirrored: on the first
//    malformed attribute the scanner stops reading attributes for that
//    tag (keeping any begin already found) and scans, quote-aware, to
//    the closing '>'.
//  * Duplicate begin attributes: the first wins (quick-xml returns the
//    first match). Mirrored.
//  * Element names match on the local part (after the first ':'), as
//    quick-xml's local_name() does; end-tag matching uses the full
//    qualified name, as check_end_names does.
//  * Line-ending normalization: XML turns CRLF/CR into LF before parsing;
//    quick-xml does not normalize text it returns... but squash()
//    collapses every whitespace run (including CR and LF) to one space,
//    so the difference is unobservable in the output. Not mirrored.
//  * A nested <p> start overwrites the <p> being read, dropping its text
//    so far (ttml.rs:33-36 assigns current unconditionally). Mirrored.
//    </p> with no open <p> pushes nothing. Mirrored (ttml.rs:44-46).

import std;
import math;
import model;

// Parse a TTML document (ttml.rs:20-78). Returns (lyrics, has, err):
// err=true is Rust's Err (not XML); has=false with err=false is Ok(None)
// — no text anywhere. Lines keep document order; lyrics_synced sorts.

fn ttml_parse(source: Source, xml: const u8[:]) -> Lyrics, bool, bool {
    // Open elements (full qualified names, slices into xml) for
    // end-name checking, and per-open-<div> begins (ttml.rs:23).
    var stack:   const u8[:][>..] = [];
    var div_has: bool[>..<]       = [];
    var div_ms:  u64[>..<]        = [];
    // The <p> being read (ttml.rs:25): begin (own or div's), text so far.
    var cur_open = false;
    var cur_has = false;
    var cur_ms:  u64     = 0;
    var cur_buf: u8[>..] = [];
    // Finished <p> lines (ttml.rs:26), as TimedLine + parallel has-begin.
    var raw_lines: TimedLine[>..] = [];
    var raw_has:   bool[>..<]     = [];

    var pos: i64 = 0;
    var err = false;
    while pos < xml.len && !err {
        if xml[pos] == '<' {
            if starts_with_bytes(xml[pos..], "<!--") {
                let e = find_sub(xml, pos + 4, "-->");
                if e < 0 { err = true; }
                else { pos = e + 3; }
            } else if starts_with_bytes(xml[pos..], "<![CDATA[") {
                // Event::CData is ignored by ttml.rs, even inside a <p>.
                let e = find_sub(xml, pos + 9, "]]>");
                if e < 0 { err = true; }
                else { pos = e + 3; }
            } else if starts_with_bytes(xml[pos..], "<?") {
                let e = find_sub(xml, pos + 2, "?>");
                if e < 0 { err = true; }
                else { pos = e + 2; }
            } else if starts_with_bytes(xml[pos..], "<!") {
                // DOCTYPE or other declaration: skip, bracket-aware.
                let e = scan_decl(xml, pos + 2);
                if e < 0 { err = true; }
                else { pos = e + 1; }
            } else if starts_with_bytes(xml[pos..], "</") {
                // End tag: name, optional ws, '>'.
                var i: i64 = pos + 2;
                let name_start: i64 = i;
                while i < xml.len && !is_name_end(xml[i]) { i++; }
                let qname = xml[name_start..i];
                while i < xml.len && is_xml_space(xml[i]) { i++; }
                if i >= xml.len || xml[i] != '>' || qname.len == 0 {
                    err = true;
                } else {
                    pos = i + 1;
                    // check_end_names: must match the innermost open tag.
                    if stack.len == 0 {
                        err = true;
                    } else {
                        let top = stack[stack.len - 1];
                        if top != qname {
                            err = true;
                        } else {
                            stack.pop();
                            let local = local_name(qname);
                            if local == "div" {
                                if div_has.len > 0 {
                                    div_has.pop();
                                    div_ms.pop();
                                }
                            } else if local == "p" {
                                if cur_open {
                                    raw_lines.push(ttml_timed_line(cur_ms, cur_buf));
                                    raw_has.push(cur_has);
                                    cur_open = false;
                                    cur_buf.clear();
                                }
                            }
                        }
                    }
                }
            } else {
                // Start or empty-element tag.
                var i: i64 = pos + 1;
                let name_start: i64 = i;
                while i < xml.len && !is_name_end(xml[i]) { i++; }
                let qname = xml[name_start..i];
                if qname.len == 0 {
                    err = true;
                } else {
                    let local = local_name(qname);
                    // Attributes: begin is the only one ttml.rs reads.
                    var has_begin = false;
                    var begin_ms: u64 = 0;
                    var empty_tag = false;
                    let after, ok_tag = scan_tag_attrs(xml, i, has_begin, begin_ms, empty_tag);
                    // (Goose & writes through the references above; the
                    // rebinds keep the checker satisfied on all paths.)
                    if !ok_tag {
                        err = true;
                    } else {
                        pos = after;
                        if !empty_tag {
                            stack.push(qname);
                            if local == "div" {
                                div_has.push(has_begin);
                                div_ms.push(begin_ms);
                            } else if local == "p" {
                                cur_open = true;
                                cur_buf.clear();
                                if has_begin {
                                    cur_has = true;
                                    cur_ms = begin_ms;
                                } else {
                                    // Nearest enclosing div with a begin (ttml.rs:34).
                                    cur_has = false;
                                    cur_ms = 0;
                                    var d: i64 = div_has.len - 1;
                                    while d >= 0 {
                                        if div_has[d] {
                                            cur_has = true;
                                            cur_ms = div_ms[d];
                                            break;
                                        }
                                        d--;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            // Text run up to the next '<' (or EOF).
            var i: i64 = pos;
            while i < xml.len && xml[i] != '<' { i++; }
            if cur_open {
                let ok_text = append_decoded(cur_buf, xml[pos..i]);
                if !ok_text { err = true; }
            }
            pos = i;
        }
    }
    if err {
        return empty_lyrics(source, BodyKind.Synced), false, true;
    }

    // Timed lines: have a begin and non-empty squashed text (ttml.rs:64-71).
    var timed: TimedLine[>..] = [];
    var li:    i64            = 0;
    while li < raw_lines.len {
        if raw_has[li] {
            let text = line_text(raw_lines[li]);
            if !is_blank_text(text) {
                timed.push(ttml_timed_line(raw_lines[li].time_ms, text));
            }
        }
        li++;
    }
    if timed.len > 0 {
        let ly, ok = lyrics_synced(source, copy(timed));
        return ly, ok, false;
    }
    // No timing anywhere: the words are plain text (ttml.rs:76-77).
    var plain: TimedLine[>..] = [];
    li = 0;
    while li < raw_lines.len {
        let text = line_text(raw_lines[li]);
        plain.push(ttml_timed_line(0, text));
        li++;
    }
    let ly2, ok2 = lyrics_plain(source, copy(plain));
    return ly2, ok2, false;
}

// Build a TimedLine whose text is the squashed form of a raw <p> text
// buffer (ttml.rs:67 squash, applied when a line is finished).
fn ttml_timed_line(time_ms: u64, raw: const u8[:]) -> TimedLine {
    var buf: u8[>..] = [];
    squash_into(buf, raw);
    return timed_line(time_ms, buf);
}

// Collapse every whitespace run to one space, trimming ends (ttml.rs:102-104,
// Rust split_whitespace, Unicode whitespace).
fn squash_into(out: u8[>..]&, text: const u8[:]) {
    var i: i64 = 0;
    var words_seen = false;
    var in_word = false;
    while i < text.len {
        let cp, n = decode_cp(text, i);
        if is_rust_space(cp) {
            in_word = false;
            i += n;
        } else {
            if !in_word && words_seen { out.push(' '); }
            words_seen = true;
            in_word = true;
            out.append(text[i..i + n]);
            i += n;
        }
    }
}

// XML whitespace inside a tag (space, tab, CR, LF).
fn is_xml_space(b: u8) -> bool {
    return b == ' ' || b == '\t' || b == '\r' || b == '\n';
}

// Bytes that end an element name in a tag.
fn is_name_end(b: u8) -> bool {
    return is_xml_space(b) || b == '>' || b == '/';
}

// The part of a qualified name after the first ':' (quick-xml local_name).
fn local_name(qname: const u8[:]) -> const u8[:] {
    var i: i64 = 0;
    while i < qname.len {
        if qname[i] == ':' { return qname[i + 1..]; }
        i++;
    }
    return qname;
}

// First index of sub in s at or after `from`, or -1.
fn find_sub(s: const u8[:], from: i64, sub: const u8[:]) -> i64 {
    if sub.len == 0 { return from; }
    var i: i64 = from;
    while i + sub.len <= s.len {
        if starts_with_bytes(s[i..], sub) { return i; }
        i++;
    }
    return -1;
}

// Skip a <!...> declaration starting after "<!": returns the index of the
// closing '>' (bracket- and quote-aware for DOCTYPE internal subsets),
// or -1 when unterminated.
fn scan_decl(s: const u8[:], from: i64) -> i64 {
    var i:     i64 = from;
    var depth: i64 = 0;
    var quote: u8  = 0;
    while i < s.len {
        let c: u8 = s[i];
        if quote != 0 {
            if c == quote { quote = 0; }
        } else if c == '"' || c == '\'' {
            quote = c;
        } else if c == '[' {
            depth++;
        } else if c == ']' {
            if depth > 0 { depth--; }
        } else if c == '>' && depth == 0 {
            return i;
        }
        i++;
    }
    return -1;
}

// Scan a start tag's attribute region from `from` (just after the name)
// to the closing '>'. Writes the first begin attribute's parsed time
// (has_begin/begin_ms) and whether the tag was empty-element form.
// Returns (index just past '>', ok). ok=false only for EOF inside the
// tag or quote; malformed attributes stop attribute reading (begin
// stays unset unless already seen) and scan quote-aware to '>', as
// documented in the header.
fn scan_tag_attrs(s: const u8[:], from: i64, has_begin: bool&, begin_ms: u64&, empty_tag: bool&) -> i64, bool {
    var i: i64 = from;
    var malformed = false;
    while i < s.len {
        while i < s.len && is_xml_space(s[i]) { i++; }
        if i >= s.len { return 0, false; }
        let c: u8 = s[i];
        if c == '>' {
            empty_tag = false;
            return i + 1, true;
        }
        if c == '/' {
            // Empty-element close: '/' then (skipped ws aside) '>'.
            var j: i64 = i + 1;
            while j < s.len && is_xml_space(s[j]) { j++; }
            if j < s.len && s[j] == '>' {
                empty_tag = true;
                return j + 1, true;
            }
            malformed = true;
            break;
        }
        if malformed { break; }
        // Attribute name: up to ws, '=', '>' or '/'.
        let name_start: i64 = i;
        while i < s.len && !is_xml_space(s[i]) && s[i] != '=' && s[i] != '>' && s[i] != '/' { i++; }
        let aname = s[name_start..i];
        if aname.len == 0 {
            malformed = true;
            break;
        }
        while i < s.len && is_xml_space(s[i]) { i++; }
        if i >= s.len || s[i] != '=' {
            malformed = true;
            break;
        }
        i++;
        while i < s.len && is_xml_space(s[i]) { i++; }
        if i >= s.len || (s[i] != '"' && s[i] != '\'') {
            malformed = true;
            break;
        }
        let quote: u8 = s[i];
        i++;
        let val_start: i64 = i;
        while i < s.len && s[i] != quote { i++; }
        if i >= s.len { return 0, false; }
        let value = s[val_start..i];  // raw bytes: not entity-decoded
        i++;
        if aname == "begin" && !has_begin {
            let ms, ok_ms = ttml_parse_time(value);
            has_begin = ok_ms;
            if ok_ms { begin_ms = ms; }
        }
    }
    // Malformed (or EOF handled above): scan quote-aware to '>'.
    while i < s.len {
        let c: u8 = s[i];
        if c == '"' || c == '\'' {
            let quote: u8 = c;
            i++;
            while i < s.len && s[i] != quote { i++; }
            if i >= s.len { return 0, false; }
        } else if c == '>' {
            empty_tag = false;
            return i + 1, true;
        }
        i++;
    }
    return 0, false;
}

// Append a text run to buf, resolving entities (ttml.rs:50-59, 85-98).
// Returns false on a bad numeric reference or a '&' with no ';' — the
// cases where resolve_char_ref / the parser error out in Rust.
fn append_decoded(buf: u8[>..]&, text: const u8[:]) -> bool {
    var i: i64 = 0;
    while i < text.len {
        if text[i] != '&' {
            buf.push(text[i]);
            i++;
        } else {
            let semi = find_byte(text[i + 1..], ';');
            if semi < 0 { return false; }
            let ent = text[i + 1..i + 1 + semi];
            if ent.len > 1 && ent[0] == '#' && (ent[1] == 'x' || ent[1] == 'X') {
                let cp, ok = parse_char_ref(ent[2..], 16);
                if !ok { return false; }
                push_utf8(buf, cp);
            } else if ent.len > 0 && ent[0] == '#' {
                let cp, ok = parse_char_ref(ent[1..], 10);
                if !ok { return false; }
                push_utf8(buf, cp);
            } else if ent == "amp" {
                buf.push('&');
            } else if ent == "lt" {
                buf.push('<');
            } else if ent == "gt" {
                buf.push('>');
            } else if ent == "quot" {
                buf.push('"');
            } else if ent == "apos" {
                buf.push('\'');
            } else {
                // Unknown entity: kept as written (ttml.rs:96).
                buf.push('&');
                buf.append(ent);
                buf.push(';');
            }
            i = i + 1 + semi + 1;
        }
    }
    return true;
}

// A numeric character reference body (decimal or hex) as a code point.
// Mirrors char::from_u32: surrogates and values past U+10FFFF fail, and
// so does any non-digit. Empty body fails.
fn parse_char_ref(digits: const u8[:], base: i64) -> i64, bool {
    if digits.len == 0 { return 0, false; }
    var v: u64 = 0;
    var i: i64 = 0;
    while i < digits.len {
        let d: u64 = ascii::hex_value(digits[i]) as! u64;
        if digits[i] >= '0' && digits[i] <= '9' {
            // (hex_value agrees for 0-9; fall through with d.)
        }
        if d >= base as! u64 { return 0, false; }
        if v > (0x10FFFF - d) / base as! u64 {
            // Would exceed U+10FFFF: from_u32 fails. (Huge refs error too.)
            return 0, false;
        }
        v = v * base as! u64 + d;
        i++;
    }
    let cp: u64 = v;
    if cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF) { return 0, false; }
    return cp as! i64, true;
}

// Round a float of milliseconds to u64, the way Rust's `as u64` cast of
// the rounded f64 saturates: negative and NaN become 0, huge finite
// values clamp at u64::MAX. (ttml.rs:110 casts without a sign check.)
fn f64_ms_to_u64(v: f64) -> u64 {
    let r = round(v);
    if !(r > 0.0) { return 0; }
    if !is_finite(r) || r >= 18446744073709551616.0 { return 18446744073709551615; }
    return r as u64;
}

// A TTML clock value as milliseconds (ttml.rs:107-130):
// hh:mm:ss.fff, mm:ss.fff, 12.5s, 1500ms or 12.5. ok=false is None.
fn ttml_parse_time(value: const u8[:]) -> u64, bool {
    let v = trim_bytes(value);
    // "ms" suffix first (ttml.rs:109-111): no sign check on this branch.
    if ends_with_bytes(v, "ms") {
        let num, ok = parse_flt(trim_bytes(v[..v.len - 2]));
        if !ok { return 0, false; }
        return f64_ms_to_u64(num), true;
    }
    var seconds: f64 = 0.0;
    if ends_with_bytes(v, "s") {
        let num, ok = parse_flt(trim_bytes(v[..v.len - 1]));
        if !ok { return 0, false; }
        seconds = num;
    } else if find_byte(v, ':') >= 0 {
        // Clock form: mm:ss or hh:mm:ss, each field an f64 (ttml.rs:115-125).
        var parts: const u8[:][>..] = [];
        var start: i64              = 0;
        var i:     i64              = 0;
        while i <= v.len {
            if i == v.len || v[i] == ':' {
                parts.push(v[start..i]);
                start = i + 1;
            }
            i++;
        }
        if parts.len == 2 {
            let m, ok_m = parse_flt(parts[0]);
            let s2, ok_s = parse_flt(parts[1]);
            if !ok_m || !ok_s { return 0, false; }
            seconds = m * 60.0 + s2;
        } else if parts.len == 3 {
            let h, ok_h = parse_flt(parts[0]);
            let m, ok_m = parse_flt(parts[1]);
            let s2, ok_s = parse_flt(parts[2]);
            if !ok_h || !ok_m || !ok_s { return 0, false; }
            seconds = h * 3600.0 + m * 60.0 + s2;
        } else {
            return 0, false;
        }
    } else {
        let num, ok = parse_flt(v);
        if !ok { return 0, false; }
        seconds = num;
    }
    // (ttml.rs:129) negative or non-finite seconds are not a time.
    if !(seconds >= 0.0 && is_finite(seconds)) { return 0, false; }
    return f64_ms_to_u64(seconds * 1000.0), true;
}

fn ends_with_bytes(s: const u8[:], suf: const u8[:]) -> bool {
    if suf.len > s.len { return false; }
    var i: i64 = 0;
    while i < suf.len {
        if s[s.len - suf.len + i] != suf[i] { return false; }
        i++;
    }
    return true;
}

fn main() {}
