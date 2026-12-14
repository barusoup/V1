// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: AGPL-3.0-only

//! Bounded HTTP GET for cover images.
//!
//! With `--features goose-http` the fetch goes through the C sidecar in
//! `native/csidecar/v1http.c` (WinHTTP/Schannel, built by `build.rs`); a
//! sidecar failure falls back to the reqwest path for that call, matching
//! the other Goose modules' transport-failure rule. Without the feature
//! only the reqwest path exists.
//!
//! Both paths return `Some(body)` only on a 2xx status with a body of at
//! most `cap` bytes, and `None` otherwise — the contract the cover callers
//! already had through their `.ok()?` chains. Divergences under the
//! feature: timeouts are WinHTTP's per-phase values (5s resolve, 10s
//! connect/send/receive-idle) instead of reqwest's 30s total, proxying is
//! WinHTTP's automatic system proxy instead of reqwest's environment
//! handling, and a body over `cap` fails the sidecar call (the reqwest
//! fallback then applies the same cap). GET only, no request headers;
//! servers that gzip anyway return the compressed bytes, which fail image
//! decoding exactly as an undecodable body does today.

/// Fetch `url` with a body cap. `http` is the fallback client and the only
/// transport without the feature.
pub(crate) async fn get_capped(
    http: &reqwest::Client,
    url: &str,
    cap: usize,
) -> Option<Vec<u8>> {
    #[cfg(all(feature = "goose-http", windows))]
    {
        let owned = url.to_owned();
        let sidecar = tokio::task::spawn_blocking(move || get_sidecar(&owned, cap))
            .await
            .ok()
            .flatten();
        if sidecar.is_some() {
            return sidecar;
        }
    }
    get_reqwest(http, url, cap).await
}

async fn get_reqwest(http: &reqwest::Client, url: &str, cap: usize) -> Option<Vec<u8>> {
    let response = http.get(url).send().await.ok()?;
    let response = response.error_for_status().ok()?;
    let bytes = response.bytes().await.ok()?;
    (bytes.len() <= cap).then(|| bytes.to_vec())
}

#[cfg(all(feature = "goose-http", windows))]
fn get_sidecar(url: &str, cap: usize) -> Option<Vec<u8>> {
    use std::ffi::{c_char, c_int, c_uchar, CString};

    unsafe extern "C" {
        fn v1http_get(
            url: *const c_char,
            headers: *const c_char,
            out: *mut c_uchar,
            out_cap: u32,
            out_len: *mut u32,
            status: *mut c_int,
        ) -> c_int;
    }

    // An interior NUL cannot be a real URL; CString failing means fall back.
    let url_c = CString::new(url).ok()?;
    // One spare byte so a body of exactly `cap` bytes still succeeds.
    let alloc = u32::try_from(cap.checked_add(1)?).ok()?;
    let mut buf = vec![0u8; alloc as usize];
    let mut out_len: u32 = 0;
    let mut status: c_int = 0;
    let rc = unsafe {
        v1http_get(
            url_c.as_ptr(),
            std::ptr::null(),
            buf.as_mut_ptr(),
            alloc,
            &mut out_len,
            &mut status,
        )
    };
    if rc != 0 || !(200..300).contains(&status) {
        return None;
    }
    if out_len as usize > cap {
        return None;
    }
    buf.truncate(out_len as usize);
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Serve one canned HTTP response on a loopback port and return its URL.
    fn serve_once(status_line: &str, body: &[u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback bind");
        let port = listener.local_addr().expect("local addr").port();
        let head = format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let body = body.to_vec();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut sink = [0u8; 1024];
                let _ = stream.read(&mut sink);
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        format!("http://127.0.0.1:{port}/cover.jpg")
    }

    fn run(fetch: impl std::future::Future<Output = Option<Vec<u8>>>) -> Option<Vec<u8>> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        runtime.block_on(fetch)
    }

    #[test]
    fn a_2xx_body_within_the_cap_comes_back() {
        let client = reqwest::Client::new();
        let url = serve_once("200 OK", b"hello");
        let got = run(get_capped(&client, &url, 1024));
        assert_eq!(got.as_deref(), Some(b"hello".as_slice()));
    }

    #[test]
    fn a_body_over_the_cap_is_none() {
        let client = reqwest::Client::new();
        let url = serve_once("200 OK", b"hello");
        let got = run(get_capped(&client, &url, 4));
        assert_eq!(got, None);
    }

    #[test]
    fn a_non_2xx_status_is_none() {
        let client = reqwest::Client::new();
        let url = serve_once("404 Not Found", b"nope");
        let got = run(get_capped(&client, &url, 1024));
        assert_eq!(got, None);
    }
}
