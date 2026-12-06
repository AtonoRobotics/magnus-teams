//! Guessing invitation and recovery tokens is held off per address, on a
//! count of its own: it never stops sign-ins from there.

use super::{may_begin, MAX_TOKEN_PAGE_REQUESTS};
use crate::admin_app::tests::server_with;
use axum::Router;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn guessing_tokens_is_held_off_apart_from_sign_ins() {
    let s = server_with("", |_| Router::new()).await;
    let http = reqwest::Client::new();
    // Through the tunnel, each test address is counted on its own.
    let from = "203.0.113.71";
    let accept = || {
        http.post(format!("{}/v1/invites/accept", s.base))
            .header("cf-connecting-ip", from)
            .json(&json!({ "token": "not-a-token", "password": "a-long-enough-password-123" }))
            .send()
    };
    for n in 0..MAX_TOKEN_PAGE_REQUESTS {
        let st = accept().await.unwrap().status().as_u16();
        assert_ne!(st, 429, "held off after {n} tries");
    }
    assert_eq!(accept().await.unwrap().status().as_u16(), 429, "guessing invitation tokens was never held off");
    // The recovery pages share the count: they are guesses at a token too.
    let page = http.get(format!("{}/reset?token=x", s.base)).header("cf-connecting-ip", from).send().await.unwrap();
    assert_eq!(page.status().as_u16(), 429);
    // Another address is not held off.
    let other = http.get(format!("{}/reset?token=x", s.base)).header("cf-connecting-ip", "203.0.113.72").send().await.unwrap();
    assert_eq!(other.status().as_u16(), 200);
    // Signing in from the guessing address is not stopped by it.
    assert!(may_begin(&s.k, from.parse().unwrap()), "guessing tokens stopped sign-ins from the address");
    s.done().await;
}
