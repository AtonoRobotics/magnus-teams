//! What the app learns of the person and the server at sign-in: the phone
//! approvals link is on the server's public address, never the page the
//! desktop app runs in, and there is none without a public address.

use crate::admin_app::tests::server_with_lines;
use axum::Router;
use serde_json::Value;

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_link_is_on_the_servers_public_address() {
    let s = server_with_lines("public_url = \"https://teams.example.com\"", "", |_| Router::new()).await;
    let (st, me) = s.get(&s.token("mo").await, "/v1/me").await;
    assert_eq!(st, 200, "{me}");
    assert_eq!(me["approve_url"], "https://teams.example.com/#/approve", "{me}");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_public_address_there_is_no_phone_link() {
    let s = server_with_lines("", "", |_| Router::new()).await;
    let (_, me) = s.get(&s.token("mo").await, "/v1/me").await;
    assert_eq!(me["approve_url"], Value::Null, "{me}");
    s.done().await;
}
