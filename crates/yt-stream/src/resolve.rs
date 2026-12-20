// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! Turning a video id into a playable audio URL.
//!
//! Order of work, and why:
//! 1. Cache first. A URL with enough life left needs no network at all.
//! 2. Skip any client that is known to fail for lack of a prerequisite (signature timestamp,
//!    PoToken). Calling it would only return UNPLAYABLE.
//! 3. Try the clients in order. For each one: `/player`, pick a format, make the URL playable,
//!    then HEAD it with the headers the player will send. The first URL that passes wins.
//! 4. Cache the winner with its own expiry, so the next play skips steps 2 to 4.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use yt_client::{Auth, ClientKind, ClientSpec, InnerTube, LoginUse, PlayerRequest, PoTokenNeed};

use crate::cache::UrlCache;
use crate::pick::{pick_audio, Quality};
use crate::probe::Prober;
use crate::scripts::PlayerScripts;

/// What a successful resolve hands to the playback layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resolved {
    pub video_id: String,
    /// The URL to fetch audio from.
    pub url: String,
    /// Headers the URL needs. The player must send these.
    pub headers: Vec<(String, String)>,
    /// The identity that produced the URL.
    pub client: ClientKind,
    pub itag: u32,
    pub mime_type: String,
    /// Total size in bytes, when YouTube says.
    pub content_length: Option<u64>,
    /// After this Unix time (seconds) the URL is dead.
    pub expires_at_unix: u64,
    /// YouTube's loudness measurement, for volume normalisation.
    pub loudness_db: Option<f64>,
    /// URL to ping so the play counts in the account's watch history.
    pub tracking_ping: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub length_seconds: Option<u64>,
    pub thumbnail: Option<String>,
}

/// Why one client in the chain did not produce a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub client: ClientKind,
    pub reason: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("no playable stream for {video_id}")]
    NoStream {
        video_id: String,
        tried: Vec<Attempt>,
    },

    /// `/player` says the id is a video, not a song. The app plays songs only.
    #[error("{video_id} is a video ({kind}), not a song")]
    IsVideo { video_id: String, kind: String },

    #[error(transparent)]
    Client(#[from] yt_client::Error),
}

#[derive(Debug, Clone)]
pub struct ResolverConfig {
    pub quality: Quality,
    /// A cached URL with less life left than this is fetched again.
    pub min_remaining: Duration,
    /// Clients to try, in order.
    pub chain: Vec<ClientKind>,
    /// Whether stream requests carry the account.
    pub auth: Auth,
}

impl Default for ResolverConfig {
    fn default() -> Self {
        ResolverConfig {
            quality: Quality::High,
            min_remaining: Duration::from_secs(120),
            chain: ClientSpec::CHAIN.to_vec(),
            auth: Auth::Anonymous,
        }
    }
}

/// Used when YouTube does not say how long a URL lasts. Real URLs last about six hours.
const FALLBACK_LIFETIME: Duration = Duration::from_secs(6 * 3600);

pub struct Resolver<S, P, C> {
    tube: InnerTube,
    scripts: S,
    prober: P,
    cache: C,
    config: ResolverConfig,
}

impl<S: PlayerScripts, P: Prober, C: UrlCache> Resolver<S, P, C> {
    pub fn new(tube: InnerTube, scripts: S, prober: P, cache: C, config: ResolverConfig) -> Self {
        Resolver {
            tube,
            scripts,
            prober,
            cache,
            config,
        }
    }

    pub fn cache(&self) -> &C {
        &self.cache
    }

    /// A playable stream for `video_id`.
    pub async fn resolve(&self, video_id: &str) -> Result<Resolved, ResolveError> {
        let now = now_unix();
        if let Some(hit) = self.cache.get(video_id) {
            if hit.expires_at_unix > now + self.config.min_remaining.as_secs() {
                tracing::debug!(video_id, "stream URL from cache");
                return Ok(hit);
            }
            self.cache.remove(video_id);
        }

        let session = self.tube.session.snapshot();
        let sts = self.scripts.signature_timestamp().await;
        // The PoToken is fetched lazily: minting one is only worth it for a client that
        // needs one up front, or when a client's URL is refused without one (below).
        // `None` is "not fetched yet"; `Some(None)` is "fetched, none available".
        let mut fetched_pot: Option<Option<String>> = None;

        let mut tried = Vec::new();
        let chain = self.config.chain.clone();
        for &kind in &chain {
            let spec = ClientSpec::of(kind);
            let needs_pot = match spec.po_token {
                PoTokenNeed::Never => false,
                PoTokenNeed::Always => true,
                // Only a signed-in Premium account is exempt, and this client has no account
                // path yet, so treat it as required.
                PoTokenNeed::UnlessPremium => true,
            };

            if spec.needs_sts && sts.is_none() {
                tried.push(attempt(kind, "no signature timestamp"));
                continue;
            }
            let mut request_pot: Option<String> = None;
            if needs_pot {
                request_pot = match &fetched_pot {
                    Some(cached) => cached.clone(),
                    None => {
                        let fetched = match session.visitor_data.as_deref() {
                            Some(v) => self.scripts.po_token(v).await,
                            None => None,
                        };
                        fetched_pot = Some(fetched.clone());
                        fetched
                    }
                };
                if request_pot.is_none() {
                    tried.push(attempt(kind, "no PoToken"));
                    continue;
                }
            }

            let req = PlayerRequest {
                video_id,
                playlist_id: None,
                signature_timestamp: if spec.needs_sts { sts } else { None },
                po_token: if needs_pot { request_pot.as_deref() } else { None },
            };
            let resp = match self.tube.player(kind, self.config.auth, req).await {
                Ok(r) => r,
                Err(e) => {
                    tried.push(attempt(kind, &format!("request failed: {e}")));
                    continue;
                }
            };

            if !resp.playability_status.is_ok() {
                let status = &resp.playability_status.status;
                let reason = resp.playability_status.reason.clone().unwrap_or_default();
                tried.push(attempt(kind, &format!("{status}: {reason}")));
                continue;
            }

            // A backstop behind the parsers, which never hand out a video id: if `/player` says
            // this is a video, stop here rather than try other clients.
            if let Some(details) = resp.video_details.as_ref().filter(|d| d.is_video()) {
                return Err(ResolveError::IsVideo {
                    video_id: video_id.to_owned(),
                    kind: details.music_video_type.clone().unwrap_or_default(),
                });
            }

            let Some(streaming) = resp.streaming_data.as_ref() else {
                tried.push(attempt(kind, "no streaming data"));
                continue;
            };
            let formats = if streaming.adaptive_formats.is_empty() {
                &streaming.formats
            } else {
                &streaming.adaptive_formats
            };
            let Some(format) = pick_audio(formats, self.config.quality) else {
                tried.push(attempt(kind, "no audio format"));
                continue;
            };
            let Some(mut url) = self.scripts.playable_url(format, kind).await else {
                tried.push(attempt(kind, "URL could not be made playable"));
                continue;
            };
            let mut used_pot = false;
            if needs_pot {
                if let Some(token) = &request_pot {
                    url = with_query(&url, "pot", token);
                    used_pot = true;
                }
            }

            let headers = stream_headers(&spec, &session);
            if !self.prober.probe(&url, &headers).await {
                // googlevideo caps an unattested URL at the first MiB, and some identities'
                // URLs are refused outright without one. The probe reads past the cap, so a
                // refusal there is exactly the case a PoToken fixes: retry once with one
                // before giving up on this identity.
                let token = if used_pot {
                    None
                } else {
                    match &fetched_pot {
                        Some(cached) => cached.clone(),
                        None => {
                            let fetched = match session.visitor_data.as_deref() {
                                Some(v) => self.scripts.po_token(v).await,
                                None => None,
                            };
                            fetched_pot = Some(fetched.clone());
                            fetched
                        }
                    }
                };
                match token {
                    Some(token) => {
                        let with_pot = with_query(&url, "pot", &token);
                        if self.prober.probe(&with_pot, &headers).await {
                            url = with_pot;
                        } else {
                            tried.push(attempt(kind, "URL refused on probe, with and without a PoToken"));
                            continue;
                        }
                    }
                    None => {
                        tried.push(attempt(kind, "URL refused on probe"));
                        continue;
                    }
                }
            }

            let lifetime = streaming
                .expires_in_seconds
                .map(Duration::from_secs)
                .unwrap_or(FALLBACK_LIFETIME);
            let details = resp.video_details.as_ref();
            let resolved = Resolved {
                video_id: video_id.to_owned(),
                url,
                headers,
                client: kind,
                itag: format.itag,
                mime_type: format.mime_type.clone(),
                content_length: format.content_length,
                expires_at_unix: now + lifetime.as_secs(),
                loudness_db: resp.loudness_db(),
                tracking_ping: resp.tracking_ping().map(str::to_owned),
                title: details.and_then(|d| d.title.clone()),
                author: details.and_then(|d| d.author.clone()),
                length_seconds: details.and_then(|d| d.length_seconds),
                thumbnail: details
                    .and_then(|d| d.thumbnail.as_ref())
                    .and_then(|t| t.thumbnails.last())
                    .map(|t| t.url.clone()),
            };
            tracing::info!(video_id, client = ?kind, itag = resolved.itag, "resolved");
            self.cache.put(resolved.clone());
            return Ok(resolved);
        }

        self.cache.sweep(now);
        Err(ResolveError::NoStream {
            video_id: video_id.to_owned(),
            tried,
        })
    }
}

fn attempt(client: ClientKind, reason: &str) -> Attempt {
    Attempt {
        client,
        reason: reason.to_owned(),
    }
}

/// The headers a stream request must carry for `spec`: the identity's user agent, and the cookie
/// only where the identity supports login and the session has one.
fn stream_headers(spec: &ClientSpec, session: &yt_client::Session) -> Vec<(String, String)> {
    let mut headers = vec![("User-Agent".to_owned(), spec.user_agent.to_owned())];
    if spec.login == LoginUse::Supported {
        if let Some(jar) = &session.cookies {
            headers.push(("Cookie".to_owned(), jar.header()));
        }
    }
    headers
}

fn with_query(url: &str, key: &str, value: &str) -> String {
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{key}={value}")
}

pub(crate) fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use yt_client::{Format, Session, SharedSession, TransportConfig};

    /// A one-endpoint fake InnerTube: every POST answers the same playable song.
    fn fake_player_base() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = vec![0u8; 8192];
                let mut seen = Vec::new();
                // Read headers, then the body they announce (best effort: one read usually
                // has both, the loop just drains a slow client).
                let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            seen.extend_from_slice(&buf[..n]);
                            if seen.windows(4).any(|w| w == b"\r\n\r\n") && seen.len() > 512 {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let body = r#"{"playabilityStatus":{"status":"OK"},"streamingData":{"expiresInSeconds":3600,"adaptiveFormats":[{"itag":251,"mimeType":"audio/webm; codecs=\"opus\"","bitrate":150000,"audioQuality":"AUDIO_QUALITY_MEDIUM","audioChannels":2,"contentLength":"3000000","url":"https://example.com/a?x=1"}]},"videoDetails":{"title":"Song","author":"Artist","lengthSeconds":"200","musicVideoType":"MUSIC_VIDEO_TYPE_ATV"}}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    #[derive(Clone, Default)]
    struct FakeScripts {
        pot: Option<String>,
        pot_calls: std::sync::Arc<AtomicUsize>,
    }

    impl PlayerScripts for FakeScripts {
        async fn signature_timestamp(&self) -> Option<u32> {
            None
        }
        async fn po_token(&self, _visitor_data: &str) -> Option<String> {
            self.pot_calls.fetch_add(1, Ordering::SeqCst);
            self.pot.clone()
        }
        async fn playable_url(&self, format: &Format, _client: ClientKind) -> Option<String> {
            format.url.clone()
        }
    }

    struct FakeProber {
        accept: std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>,
    }

    impl Prober for FakeProber {
        async fn probe(&self, url: &str, _headers: &[(String, String)]) -> bool {
            (self.accept)(url)
        }
    }

    fn resolver(
        scripts: FakeScripts,
        accept: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Resolver<FakeScripts, FakeProber, crate::cache::MemoryCache> {
        let config = TransportConfig {
            base_url: fake_player_base(),
            ..Default::default()
        };
        let session = SharedSession::new(Session {
            visitor_data: Some("visitor".to_owned()),
            ..Default::default()
        });
        let tube = InnerTube::new(config, session).expect("tube");
        Resolver::new(
            tube,
            scripts,
            FakeProber { accept: std::sync::Arc::new(accept) },
            crate::cache::MemoryCache::default(),
            ResolverConfig {
                chain: vec![ClientKind::VisionOs],
                ..Default::default()
            },
        )
    }

    #[tokio::test]
    async fn a_refused_url_is_retried_with_a_potoken() {
        // The shape googlevideo has now: an unattested URL dies past the first MiB, where
        // the probe reads. With `pot=` appended it serves the whole stream.
        let scripts = FakeScripts {
            pot: Some("tok123".to_owned()),
            ..Default::default()
        };
        let calls = scripts.pot_calls.clone();
        let resolver = resolver(scripts, |url| url.contains("pot=tok123"));
        let resolved = resolver.resolve("abc123").await.expect("resolved");
        assert!(resolved.url.contains("pot=tok123"), "url: {}", resolved.url);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the token is minted once");
    }

    #[tokio::test]
    async fn an_accepted_url_never_asks_for_a_potoken() {
        // Lazy fetching: a stream that probes fine unattested (VisionOS on a good day)
        // must not pay for a token it does not use.
        let scripts = FakeScripts {
            pot: Some("tok123".to_owned()),
            ..Default::default()
        };
        let calls = scripts.pot_calls.clone();
        let resolver = resolver(scripts, |_| true);
        let resolved = resolver.resolve("abc123").await.expect("resolved");
        assert!(!resolved.url.contains("pot="), "url: {}", resolved.url);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_url_refused_even_with_a_potoken_fails_the_identity() {
        let scripts = FakeScripts {
            pot: Some("tok123".to_owned()),
            ..Default::default()
        };
        let resolver = resolver(scripts, |_| false);
        match resolver.resolve("abc123").await {
            Err(ResolveError::NoStream { tried, .. }) => {
                assert_eq!(tried.len(), 1);
                assert!(
                    tried[0].reason.contains("PoToken"),
                    "reason: {}",
                    tried[0].reason
                );
            }
            other => panic!("expected NoStream, got {other:?}"),
        }
    }
}
