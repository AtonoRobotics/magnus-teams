//! An ask in a shared project's chat is the asker's own agent, on the
//! model they picked.

use crate::admin_app::tests::server_with;
use axum::Router;
use serde_json::json;

/// Everything in the workspace is seen by the shared project (owner, 2026-11-13), and
/// a read of it reaches only the shared project. A member's private work goes to
/// their own agent.
#[tokio::test(flavor = "multi_thread")]
async fn posting_in_the_team_workspace_asks_no_one() {
    let s = server_with("", |_| Router::new()).await;
    for tool in ["team_read_knowledge", "web_fetch"] {
        assert!(!crate::boundary::facts(&s.k, tool).unwrap().reaches_self, "{tool} reaches only the shared project");
    }
    s.done().await;
}

/// An ask runs on the model the member picked in the composer, as a
/// personal message does; a model no adapter offers is refused before
/// anything is posted.
#[tokio::test(flavor = "multi_thread")]
async fn an_ask_runs_on_the_model_its_member_picked() {
    let s = server_with("", |_| Router::new()).await;
    let sam = s.token("sam").await;
    let (_, v) = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await;
    let ws = v["id"].as_str().unwrap().to_string();
    let channel = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    let path = format!("/v1/workspaces/{ws}/channels/{channel}/messages");
    let (st, v) = s.post(&sam, &path, json!({ "text": "plan it", "agent": true, "model": { "adapter": "nowhere", "model": "none" } })).await;
    assert_eq!(st, 400, "a model no adapter offers was taken: {v}");
    assert!(s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.is_empty()), "the refused message was posted");
    let (adapter, model) = s.k.default_model();
    let (st, v) = s.post(&sam, &path, json!({ "text": "plan it", "agent": true, "model": { "adapter": adapter, "model": model } })).await;
    assert_eq!(st, 200, "{v}");
    assert!(v["task_id"].is_string(), "shared chat ask did not start a personal-agent reply: {v}");
    let run_id = v["run_id"].as_str().unwrap();
    let personal_run = s.k.read(|st| st.runs.get(run_id).cloned()).unwrap();
    assert_eq!(personal_run.person, "sam", "the reply did not run as the requester's personal agent");
    assert_eq!((personal_run.config.adapter, personal_run.config.model), (adapter, model));
    let picked = ("other".to_string(), "picked-model".to_string());
    let (_, picked_run_id) = s.k.reply_in_room(&ws, &channel, "sam", "plan it", None, crate::say::Pick { model: Some(picked.clone()), reasoning: None }, false).await.unwrap();
    let picked_run = s.k.read(|st| st.runs.get(&picked_run_id).cloned().unwrap());
    assert_eq!((picked_run.config.adapter, picked_run.config.model), picked, "the picked model was not the ask's");
    s.done().await;
}

/// An ask whose run was stopped (its person's Stop, their removal) posts
/// nothing: its person is told why, and nothing reaches the conversation.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_ask_posts_nothing() {
    let s = server_with("", |_| Router::new()).await;
    let sam = s.token("sam").await;
    let (_, v) = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await;
    let ws = v["id"].as_str().unwrap().to_string();
    let channel = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    let (task, run) = s.k.reply_in_room(&ws, &channel, "sam", "plan it", None, Default::default(), false).await.unwrap();
    s.k.emit("person:sam", crate::events::Ev::Cancelled { run: run.clone(), source: Some("button".into()), turn: None }).await.unwrap();
    for _ in 0..200 {
        let w = s.k.read(|st| st.shared.whisper_of(&task).cloned()).unwrap();
        assert!(!w.shared, "a stopped ask was posted into the conversation");
        if let Some(why) = w.held {
            assert!(why.contains("stopped before it finished"), "{why}");
            assert!(s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.iter().all(|m| m.sender == "sam")));
            return s.done().await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the stopped ask never ended");
}
