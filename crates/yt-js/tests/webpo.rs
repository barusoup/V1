// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

//! Live check: mint a real PoToken from YouTube's current attestation challenge.

use std::time::Duration;

#[tokio::test]
#[ignore = "live: talks to www.youtube.com"]
async fn live_webpo_mints_a_token() {
    let http = reqwest::Client::builder()
        .http1_only()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("http");
    let minter = yt_js::WebPoMinter::create(&http)
        .await
        .expect("create minter");
    let token = minter
        .mint("test-content-binding")
        .await
        .expect("mint");
    eprintln!("token len={} ttl={:?}", token.len(), minter.ttl());
    assert!(token.len() > 50, "token too short: {token}");
    // A second binding mints too (the minter is reusable).
    let token2 = minter.mint("another-binding").await.expect("mint again");
    assert_ne!(token, token2);
}
