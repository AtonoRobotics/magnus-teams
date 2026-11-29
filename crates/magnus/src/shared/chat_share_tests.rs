//! Sharing one chat (decisions/2026-11-28-share-a-chat.md). sam owns the
//! server; ana is an admin, lee an admin, mo a member.

use crate::admin_app::tests::{server_with, Server};
use crate::events::Ev;
use axum::Router;
use serde_json::{json, Value};

fn ev(v: Value) -> Ev {
    serde_json::from_value(v).unwrap()
}

fn turn(task: &str, run: &str, text: &str) -> Ev {
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 1, "max_actions": 1, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
    ev(json!({ "kind": "task_created", "task": task, "run": run, "person": "sam", "text": text, "config": config, "chat": { "thread": "th1", "turn": true } }))
}

/// sam's chat `th1`: one answer from nothing private, one from sam's mail.
async fn chat(s: &Server) {
    let db = crate::log::connect(&s.k.cfg.database.url).await.unwrap();
    db.batch_execute(&crate::log::content_walls_sql("postgres")).await.unwrap();
    s.k.emit("person:sam", turn("t1", "r1", "Plan the launch")).await.unwrap();
    s.k.emit("person:sam", ev(json!({ "kind": "completed", "run": "r1", "summary": "Here is the launch plan." }))).await.unwrap();
    s.k.emit("person:sam", turn("t2", "r2", "What did the supplier say?")).await.unwrap();
    let read = json!({ "kind": "tool_result", "run": "r2", "call_id": "c1", "status": "ok", "text": "yes", "is_error": false, "label": { "untrusted": false, "private": true }, "sources": ["mail"] });
    s.k.emit("person:sam", ev(read)).await.unwrap();
    s.k.emit("person:sam", ev(json!({ "kind": "completed", "run": "r2", "summary": "The supplier wrote that they can deliver." }))).await.unwrap();
}

async fn said(s: &Server, token: &str, ws: &str, channel: &str) -> String {
    let (st, v) = s.get(token, &format!("/v1/workspaces/{ws}/channels/{channel}/messages")).await;
    assert_eq!(st, 200, "{v}");
    v.to_string()
}

/// Shared on its own, a chat lists its private answers first, goes with
/// them left out when asked, is posted with sam's words as sam's and the
/// answers as sam's Magnus, and leaves sam's own list; it is not shared
/// twice, and no more is said in the personal one.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_shared_on_its_own_moves_with_its_private_answers_left_out() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);

    let (st, preview) = s.get(&sam, "/v1/chat/th1/share").await;
    assert_eq!(st, 200, "{preview}");
    let private = preview["private_answers"].as_array().unwrap();
    assert_eq!(private.len(), 1, "{preview}");
    assert!(private[0]["excerpt"].as_str().unwrap().contains("supplier"), "{preview}");
    assert_eq!(private[0]["apps"], json!(["mail"]));
    assert_eq!(s.post(&mo, "/v1/chat/th1/share", json!({ "people": ["sam"] })).await.0, 404, "mo shared sam's chat");
    assert_eq!(s.post(&sam, "/v1/chat/th1/share", json!({ "people": [] })).await.0, 400, "shared with no one");

    let (st, v) = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"], "leave_out": true })).await;
    assert_eq!(st, 200, "{v}");
    let (ws, channel) = (v["workspace"].as_str().unwrap().to_string(), v["channel"].as_str().unwrap().to_string());
    let words = said(&s, &mo, &ws, &channel).await;
    for text in ["Plan the launch", "Here is the launch plan.", "What did the supplier say?", "was left out"] {
        assert!(words.contains(text), "{text} is not in the shared chat: {words}");
    }
    assert!(!words.contains("can deliver"), "a private answer went: {words}");
    assert!(words.contains("agent:sam"), "the answers are not sam's Magnus's: {words}");
    let (_, home) = s.get(&mo, &format!("/v1/workspaces/{ws}")).await;
    assert_eq!((home["members"]["mo"].as_str(), home["members"]["sam"].as_str()), (Some("member"), Some("owner")), "{home}");
    assert_eq!(home["channels"].as_array().map(Vec::len), Some(1), "a shared chat is one conversation: {home}");
    let listed = s.get(&mo, "/v1/workspaces").await.1;
    assert!(listed.as_array().unwrap().iter().any(|w| w["id"] == ws.as_str() && w["chat"] == channel.as_str()), "{listed}");

    let threads = s.get(&sam, "/v1/chat").await.1;
    assert!(threads["threads"].as_array().unwrap().iter().all(|t| t["thread"] != "th1"), "the chat is still in sam's own list: {threads}");
    assert_eq!(s.get(&sam, "/v1/chat/th1").await.1["shared_to"]["channel"], channel.as_str());
    assert_eq!(s.post(&sam, "/v1/chat", json!({ "text": "and then?", "thread": "th1" })).await.0, 409, "more was said in a shared chat's old place");
    assert_eq!(s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["lee"] })).await.0, 409, "a chat was shared twice");
    s.done().await;
}

/// Shared with all its answers, the private one goes too.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_shared_with_its_private_answers_carries_them() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let v = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"] })).await.1;
    let words = said(&s, &mo, v["workspace"].as_str().unwrap(), v["channel"].as_str().unwrap()).await;
    assert!(words.contains("can deliver") && !words.contains("left out"), "{words}");
    s.done().await;
}

/// Someone a chat was shared with does not open it to more people: adding
/// someone asks its owner, who lets them in from Approvals; an invitation
/// is its owner's alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_chat_goes_further_only_with_its_owners_yes() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo, lee) = (s.token("sam").await, s.token("mo").await, s.token("lee").await);
    let ws = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"] })).await.1["workspace"].as_str().unwrap().to_string();

    let (st, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "lee" })).await;
    assert_eq!((st, v["asked"].as_str()), (202, Some("Sam")), "{v}");
    assert_eq!(s.get(&lee, &format!("/v1/workspaces/{ws}")).await.0, 404, "lee was let in without sam");
    assert_eq!(s.post(&mo, &format!("/v1/workspaces/{ws}/invites"), json!({})).await.0, 403, "mo made an invitation to sam's chat");
    let item = s.k.read(|st| st.inbox.items().values().find(|i| i.kind == "reshare_request").map(|i| (i.id.clone(), i.person.clone())));
    let (item, to) = item.expect("sam was not asked");
    assert_eq!(to, "sam");
    assert_eq!(s.post(&mo, &format!("/v1/inbox/{item}"), json!({ "decision": "approve" })).await.0, 404, "mo answered sam's request");
    let (st, v) = s.post(&sam, &format!("/v1/inbox/{item}"), json!({ "decision": "approve" })).await;
    assert!(st < 300, "{st} {v}");
    assert_eq!(s.get(&lee, &format!("/v1/workspaces/{ws}")).await.1["members"]["lee"], "member");

    // Its owner adds people as anyone would.
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "ana" })).await.0, 200);
    s.done().await;
}

/// A chat in a project that was shared goes into that shared project, as one
/// more conversation there for its members.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_in_a_shared_project_goes_into_it() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let project = s.post(&sam, "/v1/projects", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    let (st, v) = s.post(&sam, "/v1/moves", json!({ "item": "th1", "project": project })).await;
    assert!(st < 300, "{st} {v}");
    let ws = s.post(&sam, &format!("/v1/projects/{project}/share"), json!({ "people": ["mo"] })).await.1["workspace"].as_str().unwrap().to_string();
    assert_eq!(s.get(&sam, "/v1/chat/th1/share").await.1["project"]["id"], ws.as_str());
    let before = s.get(&mo, &format!("/v1/workspaces/{ws}")).await.1["channels"].as_array().map(Vec::len);

    let (st, v) = s.post(&sam, "/v1/chat/th1/share", json!({ "into_project": true, "leave_out": true })).await;
    assert_eq!((st, v["workspace"].as_str()), (200, Some(ws.as_str())), "{v}");
    let words = said(&s, &mo, &ws, v["channel"].as_str().unwrap()).await;
    assert!(words.contains("Here is the launch plan.") && words.contains("was left out"), "{words}");
    assert_eq!(s.get(&mo, &format!("/v1/workspaces/{ws}")).await.1["channels"].as_array().map(Vec::len), before.map(|n| n + 1));
    assert_eq!(s.k.read(|st| st.shared.workspace(&ws).and_then(|w| w.chat_of.clone())), None, "a shared project became one chat's");
    s.done().await;
}
