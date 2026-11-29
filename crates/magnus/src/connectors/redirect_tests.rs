//! A catalog redirect is on the server's own public address: Slack's
//! callback is this server's, never another's, and there is none without
//! a public address.

use crate::admin_app::tests::server_with_lines;
use axum::Router;

const PUBLIC: &str = "https://teams.example.com";

fn slack_redirect(k: &crate::kernel::Kernel) -> Option<String> {
    k.all_connectors().into_iter().find(|(c, _)| c.name == "slack").and_then(|(c, _)| c.redirect_uri)
}

#[tokio::test(flavor = "multi_thread")]
async fn slacks_callback_is_on_this_servers_public_address() {
    let s = server_with_lines(&format!("public_url = \"{PUBLIC}\""), "", |_| Router::new()).await;
    assert_eq!(slack_redirect(&s.k).as_deref(), Some("https://teams.example.com/oauth/slack/callback"));
    assert_eq!(s.k.slack_callback().as_deref(), Some("https://teams.example.com/oauth/slack/callback"));
    let (_, list) = s.get(&s.token("mo").await, "/v1/connectors").await;
    let card = list["connectors"].as_array().unwrap().iter().find(|c| c["name"] == "slack").cloned().unwrap();
    assert_eq!(card["redirect_uri"], "https://teams.example.com/oauth/slack/callback", "{card}");
    // A full address in a manifest stands as written (Asana's loopback).
    assert_eq!(s.k.on_this_server("http://127.0.0.1:17322/callback").as_deref(), Some("http://127.0.0.1:17322/callback"));
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_public_address_slack_has_no_callback() {
    let s = server_with_lines("", "", |_| Router::new()).await;
    assert_eq!(slack_redirect(&s.k), None);
    assert_eq!(s.k.slack_callback(), None);
    s.done().await;
}
