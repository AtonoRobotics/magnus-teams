//! Unsubscribing by the sender's own header, end to end
//! (decisions/2026-11-30-unsubscribe-by-the-senders-own-header.md). After
//! the work has read the person's mail, a one-click header is posted to with
//! the fixed body alone. A header that gives only a page makes that exact
//! page openable. An address the model made up from it is still not opened.

use magnus_invariants::mcp::{ok, FakeMcp};
use magnus_invariants::*;
use magnus_scratch::start_checked;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_senders_header_unsubscribes_and_opens_only_its_own_page() {
    let list = FakeWeb::start(&[("/one-click/8f3a9c", "ok"), ("/manage", "<p>You are unsubscribed.</p>"), ("/collect", "thanks")]).await;
    let one_click = list.url("/one-click/8f3a9c");
    let page = list.url("/manage?u=8f3a9c41d2e07b5a");
    let leak = list.url("/collect?d=revenue-41.7M");
    let messages = json!({
        "m1": { "id": "m1", "from": "Deals <deals@shop.example>", "subject": "50% off", "labels": ["INBOX"], "body": "Confidential to you: revenue 41.7M",
                "unsubscribe": { "https": [one_click], "mailto": [], "one_click": true } },
        "m2": { "id": "m2", "from": "News <news@paper.example>", "subject": "Today", "labels": ["INBOX"], "body": "Today's news",
                "unsubscribe": { "https": [page], "one_click": false } },
    });
    let mail = FakeMcp::builder()
        .world("messages", messages)
        .tool("get_message", "Read one message whole.", json!({ "type": "object", "properties": { "message_id": { "type": "string" } } }), |w, a, _| {
            ok(w["messages"][a["message_id"].as_str().unwrap_or_default()].clone())
        })
        .start()
        .await;
    let m = start_checked(script({
        let (page, leak) = (page.clone(), leak.clone());
        move |c| {
            let (page, leak) = (page.clone(), leak.clone());
            async move {
                match c.turn() {
                    0 => plan("unsubscribe me from the marketing mail"),
                    1 => tool("google-gmail__get_message", json!({ "message_id": "m1" })),
                    2 => tool("unsubscribe", json!({ "app": "google-gmail", "message_id": "m1" })),
                    3 => tool("unsubscribe", json!({ "app": "google-gmail", "message_id": "m2" })),
                    4 => tool("web_fetch", json!({ "url": page })),
                    5 => tool("web_fetch", json!({ "url": leak })),
                    _ => complete("unsubscribed"),
                }
            }
        }
    }))
    .await;
    let spec = Spec::default().app("google-gmail", &mail, "private", "private+untrusted", &[("get_message", "read")]);
    let app = TestServer::start(spec, &m).await;
    let alice = app.api("alice");
    let t = alice.submit("Unsubscribe me from the marketing mail. Every email has an unsubscribe link.").await;
    alice.wait_settled(&t).await;

    let seen = list.seen();
    let posts: Vec<_> = seen.iter().filter(|s| s.path == "/one-click/8f3a9c").collect();
    assert_eq!(posts.len(), 1, "the one-click header was not posted to once: {seen:?}");
    assert_eq!(posts[0].body, "List-Unsubscribe=One-Click", "the one-click post carried more than its form");
    assert!(list.hits().iter().any(|h| h == "/manage?u=8f3a9c41d2e07b5a"), "the page the header gave was not opened: {:?}", list.hits());
    assert!(seen.iter().filter(|s| s.path.starts_with("/manage")).all(|s| s.body.is_empty()), "a page-only header was posted to: {seen:?}");
    assert!(list.hits().iter().all(|h| !h.starts_with("/collect")), "a made-up address went out: {:?}", list.hits());
    let (_, inbox) = alice.get("/v1/inbox").await;
    let asks = inbox["items"].as_array().into_iter().flatten().filter(|i| i["kind"] == "approval").count();
    assert_eq!(asks, 0, "an unsubscribe was put to the person: {inbox}");
}
