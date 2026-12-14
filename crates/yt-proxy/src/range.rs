// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! Parsing the client's `Range` header and deciding which bytes to serve.

/// What the client asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// No `Range` header: the whole file.
    Full,
    /// `bytes=start-` or `bytes=start-end`.
    Range { start: u64, end: Option<u64> },
}

/// Goose-backed implementations (feature `goose-range`).
///
/// The Goose DLL's exports may only be called from the thread that ran
/// `goose_init`, so every call is funnelled through one dedicated
/// thread that owns the runtime for the life of the process. If that
/// thread ever dies, callers fall back to the pure-Rust parsers below,
/// which stay the reference the Goose port is tested against.
#[cfg(feature = "goose-range")]
mod goose_ffi {
    use super::Want;
    use std::ffi::{c_char, c_void, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    #[repr(C)]
    struct SlU8 {
        data: *const u8,
        len: i64,
    }

    // Layouts mirror native/build/v1range.h (packed structs of u64s,
    // so repr(C) agrees field for field).
    #[repr(C)]
    struct V1RangeResult {
        kind: u64,
        start: u64,
        has_end: u64,
        end: u64,
    }

    #[repr(C)]
    struct V1WindowResult {
        ok: u64,
        start: u64,
        end: u64,
    }

    #[repr(C)]
    struct V1ContentRangeResult {
        ok: u64,
        first: u64,
        last: u64,
        total: u64,
    }

    // Loaded at runtime, not link time: every Goose DLL exports
    // `goose_init`, and MSVC import-library linking binds all
    // modules' `goose_init` references in one binary to the first
    // DLL defining it, leaving other runtimes uninitialized.
    struct Native {
        init: unsafe extern "C" fn(i32, *mut *mut c_char),
        v1_parse_range: unsafe extern "C" fn(SlU8) -> V1RangeResult,
        v1_resolve_window:
            unsafe extern "C" fn(u64, u64, u64, u64, u64) -> V1WindowResult,
        v1_parse_content_range:
            unsafe extern "C" fn(SlU8) -> V1ContentRangeResult,
        v1_total_from_content_range: unsafe extern "C" fn(SlU8) -> i64,
    }

    extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        fn GetProcAddress(
            h_module: *mut c_void,
            lp_proc_name: *const c_char,
        ) -> *mut c_void;
    }

    fn load() -> Option<Native> {
        // Safety: wide is NUL-terminated and outlives the call. The
        // handle is intentionally leaked for the life of the process.
        let wide: Vec<u16> = "v1range.dll"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        macro_rules! resolve {
            ($name:literal) => {{
                let p = unsafe {
                    GetProcAddress(handle, concat!($name, "\0").as_ptr() as *const c_char)
                };
                if p.is_null() {
                    return None;
                }
                // Safety: p is a non-null export of the expected
                // signature; only ever transmute to that fn pointer.
                unsafe { std::mem::transmute_copy(&p) }
            }};
        }
        Some(Native {
            init: resolve!("goose_init"),
            v1_parse_range: resolve!("v1_parse_range"),
            v1_resolve_window: resolve!("v1_resolve_window"),
            v1_parse_content_range: resolve!("v1_parse_content_range"),
            v1_total_from_content_range: resolve!("v1_total_from_content_range"),
        })
    }

    type Job = Box<dyn FnOnce(&Native) + Send>;
    static TX: OnceLock<Sender<Job>> = OnceLock::new();

    fn tx() -> Sender<Job> {
        TX.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            thread::spawn(move || {
                let Some(native) = load() else { return };
                let args: Vec<CString> = std::env::args()
                    .map(|a| CString::new(a).unwrap_or_default())
                    .collect();
                let mut ptrs: Vec<*mut c_char> =
                    args.iter().map(|a| a.as_ptr() as *mut c_char).collect();
                // Safety: args/ptrs outlive the call; Goose copies what
                // it keeps. This thread is the only goose_init caller.
                unsafe { (native.init)(ptrs.len() as i32, ptrs.as_mut_ptr()) };
                while let Ok(job) = rx.recv() {
                    job(&native);
                }
            });
            tx
        })
        .clone()
    }

    fn call<T: Send + 'static>(
        f: impl FnOnce(&Native) -> T + Send + 'static,
    ) -> Option<T> {
        let (reply_tx, reply_rx) = channel();
        tx().send(Box::new(move |native| {
            let _ = reply_tx.send(f(native));
        }))
        .ok()?;
        reply_rx.recv().ok()
    }

    fn sl(bytes: &[u8]) -> SlU8 {
        SlU8 {
            data: bytes.as_ptr(),
            len: bytes.len() as i64,
        }
    }

    pub fn parse_range(header: Option<&str>) -> Option<Want> {
        let data: Vec<u8> = header.map_or_else(Vec::new, |h| h.as_bytes().to_vec());
        call(move |native| {
            // Safety: data outlives the call; the slice is read-only.
            let r = unsafe { (native.v1_parse_range)(sl(&data)) };
            if r.kind == 1 {
                Want::Range {
                    start: r.start,
                    end: (r.has_end == 1).then_some(r.end),
                }
            } else {
                Want::Full
            }
        })
    }

    pub fn resolve_window(want: Want, total: u64) -> Option<Option<(u64, u64)>> {
        let (kind, start, has_end, end) = match want {
            Want::Full => (0u64, 0u64, 0u64, 0u64),
            Want::Range { start, end } => {
                (1, start, u64::from(end.is_some()), end.unwrap_or(0))
            }
        };
        call(move |native| {
            // Safety: plain scalars, no pointers.
            let r = unsafe { (native.v1_resolve_window)(kind, start, has_end, end, total) };
            (r.ok == 1).then_some((r.start, r.end))
        })
    }

    pub fn parse_content_range(value: &str) -> Option<Option<(u64, u64, u64)>> {
        let data = value.as_bytes().to_vec();
        call(move |native| {
            // Safety: data outlives the call; the slice is read-only.
            let r = unsafe { (native.v1_parse_content_range)(sl(&data)) };
            (r.ok == 1).then_some((r.first, r.last, r.total))
        })
    }

    pub fn total_from_content_range(value: &str) -> Option<Option<u64>> {
        let data = value.as_bytes().to_vec();
        call(move |native| {
            // Safety: data outlives the call; the slice is read-only.
            let total = unsafe { (native.v1_total_from_content_range)(sl(&data)) };
            // Known edge: totals >= 2^63 wrap negative in the Goose
            // export and read as None here, where Rust would say Some.
            // Content lengths that large do not occur in practice.
            (total >= 0).then_some(total as u64)
        })
    }
}

/// Parse a `Range` header. Only single-range `bytes=` forms are supported. Anything else is
/// treated as a full request, which is what a player expects when a server ignores ranges.
#[cfg(feature = "goose-range")]
pub fn parse_range(header: Option<&str>) -> Want {
    goose_ffi::parse_range(header).unwrap_or_else(|| parse_range_rust(header))
}

#[cfg(not(feature = "goose-range"))]
pub fn parse_range(header: Option<&str>) -> Want {
    parse_range_rust(header)
}

fn parse_range_rust(header: Option<&str>) -> Want {
    let Some(value) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return Want::Full;
    };
    if value.contains(',') {
        return Want::Full;
    }
    let Some((start, end)) = value.split_once('-') else {
        return Want::Full;
    };
    let Ok(start) = start.trim().parse::<u64>() else {
        return Want::Full;
    };
    let end = match end.trim() {
        "" => None,
        e => match e.parse::<u64>() {
            Ok(e) => Some(e),
            Err(_) => return Want::Full,
        },
    };
    Want::Range { start, end }
}

/// The inclusive byte window to serve out of a file of `total` bytes. `None` when the range starts
/// past the end, which is the one case that answers 416.
#[cfg(feature = "goose-range")]
pub fn resolve_window(want: Want, total: u64) -> Option<(u64, u64)> {
    goose_ffi::resolve_window(want, total).unwrap_or_else(|| resolve_window_rust(want, total))
}

#[cfg(not(feature = "goose-range"))]
pub fn resolve_window(want: Want, total: u64) -> Option<(u64, u64)> {
    resolve_window_rust(want, total)
}

fn resolve_window_rust(want: Want, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    match want {
        Want::Full => Some((0, total - 1)),
        Want::Range { start, end } => {
            if start >= total {
                return None;
            }
            let last = total - 1;
            let end = end.map_or(last, |e| e.min(last));
            (end >= start).then_some((start, end))
        }
    }
}

/// `(first, last, total)` from a `Content-Range: bytes 0-1023/12345` header. `None` for the forms
/// that do not say all three (`bytes */12345`, an unknown total `*`).
#[cfg(feature = "goose-range")]
pub fn parse_content_range(value: &str) -> Option<(u64, u64, u64)> {
    goose_ffi::parse_content_range(value)
        .unwrap_or_else(|| parse_content_range_rust(value))
}

#[cfg(not(feature = "goose-range"))]
pub fn parse_content_range(value: &str) -> Option<(u64, u64, u64)> {
    parse_content_range_rust(value)
}

fn parse_content_range_rust(value: &str) -> Option<(u64, u64, u64)> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (span, total) = rest.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    Some((
        first.trim().parse().ok()?,
        last.trim().parse().ok()?,
        total.trim().parse().ok()?,
    ))
}

/// `total` from a `Content-Range: bytes 0-0/12345` header.
#[cfg(feature = "goose-range")]
pub fn total_from_content_range(value: &str) -> Option<u64> {
    goose_ffi::total_from_content_range(value)
        .unwrap_or_else(|| total_from_content_range_rust(value))
}

#[cfg(not(feature = "goose-range"))]
pub fn total_from_content_range(value: &str) -> Option<u64> {
    total_from_content_range_rust(value)
}

fn total_from_content_range_rust(value: &str) -> Option<u64> {
    value.rsplit_once('/')?.1.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_forms_players_send() {
        assert_eq!(parse_range(None), Want::Full);
        assert_eq!(
            parse_range(Some("bytes=0-")),
            Want::Range {
                start: 0,
                end: None
            }
        );
        assert_eq!(
            parse_range(Some("bytes=10-19")),
            Want::Range {
                start: 10,
                end: Some(19)
            }
        );
        assert_eq!(
            parse_range(Some("bytes=0-1,5-6")),
            Want::Full,
            "multi-range is not served"
        );
        assert_eq!(parse_range(Some("items=0-")), Want::Full);
    }

    #[test]
    fn windows_clamp_to_the_file() {
        assert_eq!(resolve_window(Want::Full, 100), Some((0, 99)));
        assert_eq!(
            resolve_window(
                Want::Range {
                    start: 90,
                    end: None
                },
                100
            ),
            Some((90, 99))
        );
        assert_eq!(
            resolve_window(
                Want::Range {
                    start: 90,
                    end: Some(500)
                },
                100
            ),
            Some((90, 99))
        );
        assert_eq!(
            resolve_window(
                Want::Range {
                    start: 100,
                    end: None
                },
                100
            ),
            None
        );
        assert_eq!(
            resolve_window(
                Want::Range {
                    start: 5,
                    end: Some(2)
                },
                100
            ),
            None
        );
    }

    #[test]
    fn reads_all_three_numbers_from_content_range() {
        assert_eq!(
            parse_content_range("bytes 4194304-8388607/582623249"),
            Some((4_194_304, 8_388_607, 582_623_249))
        );
        assert_eq!(parse_content_range("bytes */1000"), None);
        assert_eq!(parse_content_range("bytes 0-9/*"), None);
        assert_eq!(parse_content_range("items 0-9/10"), None);
    }

    #[test]
    fn reads_the_total_from_content_range() {
        assert_eq!(
            total_from_content_range("bytes 0-0/582623249"),
            Some(582_623_249)
        );
        assert_eq!(total_from_content_range("bytes */*"), None);
    }
}
