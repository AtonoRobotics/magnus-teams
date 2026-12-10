//! Guessing invitation and recovery tokens is held off per address, on a
//! count of its own: it never stops sign-ins from there.

use super::{may_begin, RateWindow, MAX_PASSWORD_REQUESTS_PER_IP, MAX_TOKEN_PAGE_REQUESTS, MAX_TRACKED_RATE_IPS, SIGN_IN_BEGIN_WINDOW_SECS};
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

#[test]
fn rate_window_bounds_ip_cardinality_while_preserving_hot_attacker_limits() {
    let mut w = RateWindow::default();
    let now = std::time::Instant::now();
    let hot: std::net::IpAddr = "203.0.113.99".parse().unwrap();
    for _ in 0..10 {
        assert!(w.allow(hot, 10, SIGN_IN_BEGIN_WINDOW_SECS, now));
    }
    assert!(!w.allow(hot, 10, SIGN_IN_BEGIN_WINDOW_SECS, now));

    for i in 0..5500u32 {
        let ip = std::net::IpAddr::V4(std::net::Ipv4Addr::from(0x0a00_0000 + i));
        let ts = now + std::time::Duration::from_millis((i + 1) as u64);
        assert!(w.allow(ip, 10, SIGN_IN_BEGIN_WINDOW_SECS, ts));
        assert!(w.entries.len() <= MAX_TRACKED_RATE_IPS);
    }
    let last_ts = now + std::time::Duration::from_millis(6000);
    assert!(!w.allow(hot, 10, SIGN_IN_BEGIN_WINDOW_SECS, last_ts), "hot attacker was evicted before unsaturated spoofed IPs");
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_and_choose_password_rate_limit_per_ip() {
    let s = server_with("", |_| Router::new()).await;
    let http = reqwest::Client::new();
    let from = "203.0.113.81";
    for n in 0..MAX_PASSWORD_REQUESTS_PER_IP {
        let st = http
            .post(format!("{}/v1/sign-in", s.base))
            .header("cf-connecting-ip", from)
            .json(&json!({ "person": "nobody", "password": "wrong-password" }))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16();
        assert_ne!(st, 429, "sign-in rate-limited early at {n}");
    }
    let blocked_sign_in = http
        .post(format!("{}/v1/sign-in", s.base))
        .header("cf-connecting-ip", from)
        .json(&json!({ "person": "nobody", "password": "wrong-password" }))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16();
    assert_eq!(blocked_sign_in, 429);

    let blocked_choose = http
        .post(format!("{}/v1/password", s.base))
        .header("cf-connecting-ip", from)
        .json(&json!({ "person": "nobody", "password": "temp", "new_password": "a-long-enough-password" }))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16();
    assert_eq!(blocked_choose, 429);

    let other_ip = http
        .post(format!("{}/v1/sign-in", s.base))
        .header("cf-connecting-ip", "203.0.113.82")
        .json(&json!({ "person": "nobody", "password": "wrong-password" }))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16();
    assert_ne!(other_ip, 429);
    s.done().await;
}
