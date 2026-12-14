// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! Choosing one audio format out of a `/player` response.

use yt_client::Format;

/// How good a stream to ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    /// Best available.
    #[default]
    High,
    /// At most 128 kbit/s. Smaller downloads on slow links.
    Low,
}

/// Bitrate ceiling for [`Quality::Low`], in bits per second.
pub const LOW_BITRATE_CAP: u64 = 128_000;

/// Goose-backed implementation (feature `goose-pick`).
///
/// The Goose DLL's exports may only be called from the thread that ran
/// `goose_init`, so every call is funnelled through one dedicated
/// thread that owns the runtime for the life of the process. If that
/// thread ever dies, callers fall back to the pure-Rust implementation
/// below, which stays the reference the Goose port is tested against.
///
/// Encoding (see native/backend/pick/pick.goose): parallel arrays of
/// itag/bitrate/channels/quality/flags. Flags bits: 0 is_audio,
/// 1 opus, 2 mp4a, 3..4 default-language code (0 unknown, 1 not
/// default, 2 default). Channels `<= 0` means unknown (counts as 2);
/// that conflates an explicit `audioChannels: 0` with absent, which
/// YouTube does not send — every other value ranks identically.
#[cfg(feature = "goose-pick")]
mod goose_ffi {
    use super::{Format, Quality};
    use std::ffi::{c_char, c_void, CString};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;
    use std::thread;

    #[repr(C)]
    struct Sl<T> {
        data: *const T,
        len: i64,
    }

    // Loaded at runtime, not link time: every Goose DLL exports
    // `goose_init`, and MSVC import-library linking binds all
    // modules' `goose_init` references in one binary to the first
    // DLL defining it, leaving other runtimes uninitialized.
    struct Native {
        init: unsafe extern "C" fn(i32, *mut *mut c_char),
        v1_pick_audio: unsafe extern "C" fn(
            i32,
            Sl<u32>,
            Sl<u64>,
            Sl<i32>,
            Sl<i32>,
            Sl<u32>,
            u8,
        ) -> i32,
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
        let wide: Vec<u16> = "v1pick.dll"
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
            v1_pick_audio: resolve!("v1_pick_audio"),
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

    fn sl<T>(data: &[T]) -> Sl<T> {
        Sl {
            data: data.as_ptr(),
            len: data.len() as i64,
        }
    }

    /// `Some(Some(i))` = Goose picked index `i`; `Some(None)` = Goose
    /// answered "no pick"; `None` = transport failed (thread dead),
    /// which is the only case the caller falls back on.
    pub fn pick_index(formats: &[Format], quality: Quality) -> Option<Option<usize>> {
        let itags: Vec<u32> = formats.iter().map(|f| f.itag).collect();
        let bitrates: Vec<u64> = formats.iter().map(|f| f.bitrate).collect();
        let channels: Vec<i32> = formats
            .iter()
            .map(|f| f.audio_channels.map_or(0, |c| c as i32))
            .collect();
        let qualities: Vec<i32> = formats
            .iter()
            .map(|f| match f.audio_quality.as_deref() {
                Some("AUDIO_QUALITY_HIGH") => 3,
                Some("AUDIO_QUALITY_MEDIUM") => 2,
                Some("AUDIO_QUALITY_LOW") => 1,
                _ => 0,
            })
            .collect();
        let flags: Vec<u32> = formats
            .iter()
            .map(|f| {
                let dcode = match f.is_default_language() {
                    None => 0,
                    Some(false) => 1,
                    Some(true) => 2,
                };
                u32::from(f.is_audio())
                    | (u32::from(f.is_opus()) << 1)
                    | (u32::from(f.mime_type.contains("mp4a")) << 2)
                    | (dcode << 3)
            })
            .collect();
        let count = formats.len() as i32;
        let low = matches!(quality, Quality::Low);
        let idx = call(move |native| {
            // Safety: every Vec outlives the call (moved into the job)
            // and each slice holds exactly `count` entries.
            unsafe {
                (native.v1_pick_audio)(
                    count,
                    sl(&itags),
                    sl(&bitrates),
                    sl(&channels),
                    sl(&qualities),
                    sl(&flags),
                    u8::from(low),
                )
            }
        })?;
        Some((idx >= 0).then(|| idx as usize))
    }
}

/// Pick the audio format to stream.
///
/// Order of preference:
/// 1. The default-language track of a dubbed video. A dub is never the better stream.
/// 2. Quality rank (`AUDIO_QUALITY_HIGH` > `MEDIUM` > `LOW`).
/// 3. Channel count.
/// 4. Codec: Opus over AAC.
/// 5. Bitrate.
///
/// `Low` drops anything above [`LOW_BITRATE_CAP`] first, unless nothing else exists.
#[cfg(feature = "goose-pick")]
pub fn pick_audio(formats: &[Format], quality: Quality) -> Option<&Format> {
    match goose_ffi::pick_index(formats, quality) {
        Some(Some(i)) => formats.get(i),
        Some(None) => None,
        None => pick_audio_rust(formats, quality),
    }
}

#[cfg(not(feature = "goose-pick"))]
pub fn pick_audio(formats: &[Format], quality: Quality) -> Option<&Format> {
    pick_audio_rust(formats, quality)
}

fn pick_audio_rust(formats: &[Format], quality: Quality) -> Option<&Format> {
    let audio: Vec<&Format> = formats.iter().filter(|f| f.is_audio()).collect();
    if audio.is_empty() {
        return None;
    }

    // Keep only the default-language tracks when YouTube marks any of them.
    let defaults: Vec<&Format> = audio
        .iter()
        .copied()
        .filter(|f| f.is_default_language() == Some(true))
        .collect();
    let pool = if defaults.is_empty() { audio } else { defaults };

    match quality {
        Quality::High => pool.into_iter().max_by_key(|f| rank_key(f)),
        Quality::Low => {
            let capped: Vec<&Format> = pool
                .iter()
                .copied()
                .filter(|f| f.bitrate <= LOW_BITRATE_CAP)
                .collect();
            let pick = if capped.is_empty() { pool } else { capped };
            pick.into_iter().max_by_key(|f| (f.bitrate, rank_key(f)))
        }
    }
}

fn rank_key(f: &Format) -> (u8, u32, u8, u64) {
    let quality = match f.audio_quality.as_deref() {
        Some("AUDIO_QUALITY_HIGH") => 3,
        Some("AUDIO_QUALITY_MEDIUM") => 2,
        Some("AUDIO_QUALITY_LOW") => 1,
        _ => 0,
    };
    let codec = if f.is_opus() {
        2
    } else if f.mime_type.contains("mp4a") {
        1
    } else {
        0
    };
    (quality, f.audio_channels.unwrap_or(2), codec, f.bitrate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(itag: u32, mime: &str, bitrate: u64, quality: &str, default: Option<bool>) -> Format {
        serde_json::from_value(serde_json::json!({
            "itag": itag,
            "mimeType": mime,
            "bitrate": bitrate,
            "audioQuality": quality,
            "audioChannels": 2,
            "url": format!("https://x/{itag}"),
            "audioTrack": default.map(|d| serde_json::json!({ "audioIsDefault": d })),
        }))
        .unwrap()
    }

    #[test]
    fn high_prefers_quality_then_opus_then_bitrate() {
        let formats = vec![
            fmt(
                140,
                "audio/mp4; codecs=\"mp4a.40.2\"",
                131_000,
                "AUDIO_QUALITY_MEDIUM",
                None,
            ),
            fmt(
                251,
                "audio/webm; codecs=\"opus\"",
                150_000,
                "AUDIO_QUALITY_MEDIUM",
                None,
            ),
            fmt(
                249,
                "audio/webm; codecs=\"opus\"",
                55_000,
                "AUDIO_QUALITY_LOW",
                None,
            ),
        ];
        assert_eq!(pick_audio(&formats, Quality::High).unwrap().itag, 251);
    }

    #[test]
    fn dubs_lose_to_the_default_language_at_any_bitrate() {
        let formats = vec![
            fmt(
                251,
                "audio/webm; codecs=\"opus\"",
                160_000,
                "AUDIO_QUALITY_MEDIUM",
                Some(false),
            ),
            fmt(
                250,
                "audio/webm; codecs=\"opus\"",
                70_000,
                "AUDIO_QUALITY_LOW",
                Some(true),
            ),
        ];
        assert_eq!(pick_audio(&formats, Quality::High).unwrap().itag, 250);
    }

    #[test]
    fn low_stays_under_the_cap_when_it_can() {
        let formats = vec![
            fmt(
                251,
                "audio/webm; codecs=\"opus\"",
                150_000,
                "AUDIO_QUALITY_MEDIUM",
                None,
            ),
            fmt(
                249,
                "audio/webm; codecs=\"opus\"",
                55_000,
                "AUDIO_QUALITY_LOW",
                None,
            ),
        ];
        assert_eq!(pick_audio(&formats, Quality::Low).unwrap().itag, 249);
    }

    #[test]
    fn no_audio_means_no_pick() {
        let formats = vec![fmt(137, "video/mp4", 0, "", None)];
        assert!(pick_audio(&formats, Quality::High).is_none());
    }
}
