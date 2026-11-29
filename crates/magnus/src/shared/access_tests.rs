//! One rule for who reads a project and who posts in its conversations
//! (2026-11-23-one-rule-for-project-and-room-access): a project deleted
//! with its owner opens to no one; and someone taken off a project can no
//! longer share into its conversation. sam owns the workspace and mo is a
//! member.

use crate::admin_app::tests::{server_with, Server};
use crate::events::Ev;
use crate::kernel::NewRun;
use crate::shared::Change;
use axum::Router;
use serde_json::json;

async fn workspace(s: &Server) -> (String, String, String) {
    let sam = s.token("sam").await;
    let (st, v) = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await;
    assert_eq!(st, 200, "{v}");
    let ws = v["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    (ws, sam, s.token("mo").await)
}

/// A project of the caller's, with these people, and a conversation tied to it.
async fn project_room(s: &Server, ws: &str, owner: &str, members: &[&str]) -> (String, String) {
    let (st, v) = s.post(owner, &format!("/v1/workspaces/{ws}/projects"), json!({ "name": "Secret", "members": members })).await;
    assert_eq!(st, 200, "{v}");
    let project = v["id"].as_str().unwrap().to_string();
    let channel = s.post(owner, &format!("/v1/workspaces/{ws}/channels"), json!({ "name": "deal" })).await.1["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(owner, &format!("/v1/workspaces/{ws}/channels/{channel}/project"), json!({ "project": project })).await.0, 200);
    (project, channel)
}

/// Removing a person with their projects deleted untied each project's
/// channels, and a channel, a file or a task naming no project was open to
/// every member: the private project's history fell open to the workspace.
/// Now its channels go with it, and what else names it opens to no one,
/// the workspace's owner included.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_deleted_with_its_owner_opens_to_no_one() {
    let s = server_with("", |_| Router::new()).await;
    let (ws, sam, mo) = workspace(&s).await;
    let (project, channel) = project_room(&s, &ws, &mo, &[]).await;
    assert_eq!(s.post(&mo, &format!("/v1/workspaces/{ws}/channels/{channel}/messages"), json!({ "text": "the price is 4m" })).await.0, 200);
    let put = reqwest::Client::new().put(format!("{}/v1/workspaces/{ws}/files/terms.txt?project={project}", s.base)).bearer_auth(&mo).body("terms").send().await.unwrap();
    assert_eq!(put.status().as_u16(), 200);
    let (st, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/tasks"), json!({ "title": "close the deal", "project": project })).await;
    assert_eq!(st, 200, "{v}");
    let task = v["id"].as_str().unwrap().to_string();

    // What `DELETE /v1/admin/people/mo` with `projects: "delete"` writes.
    let removal = s.k.read(|st| {
        let held = crate::admin_app::remove::held(&st.shared, "mo");
        crate::admin_app::remove::changes(&st.shared, "mo", &held, None)
    });
    assert!(removal.iter().any(|c| matches!(c, Change::ProjectRemoved { .. })), "the removal deletes no project: {removal:?}");
    for c in removal {
        s.k.emit("person:ana", Ev::Shared(c)).await.unwrap();
    }

    let (_, v) = s.get(&sam, &format!("/v1/workspaces/{ws}")).await;
    assert!(!v["channels"].as_array().unwrap().iter().any(|c| c["id"] == channel.as_str()), "the deleted project's channel is listed: {v}");
    assert_eq!(s.get(&sam, &format!("/v1/workspaces/{ws}/channels/{channel}/messages")).await.0, 404, "the deleted project's messages were read");
    let file = reqwest::Client::new().get(format!("{}/v1/workspaces/{ws}/files/terms.txt", s.base)).bearer_auth(&sam).send().await.unwrap();
    assert_eq!(file.status().as_u16(), 404, "the deleted project's file was read");
    let (st, v) = s.call(&sam, reqwest::Method::PUT, &format!("/v1/workspaces/{ws}/tasks/{task}"), Some(json!({ "status": "done" }))).await;
    assert_eq!(st, 404, "the deleted project's task was open: {v}");
    let (_, v) = s.get(&sam, &format!("/v1/workspaces/{ws}/search?q=price")).await;
    assert!(!v.to_string().contains("4m"), "search found the deleted project's words: {v}");
    let (_, v) = s.get(&sam, &format!("/v1/workspaces/{ws}/search?q=deal")).await;
    assert!(!v.to_string().contains("close the deal"), "search found the deleted project's task: {v}");
    s.done().await;
}

/// Sharing a whisper checked only that the room was there, not that its
/// owner could still see it: someone taken off a project still posted into
/// its conversation. It now asks the one room-access check.
#[tokio::test(flavor = "multi_thread")]
async fn someone_taken_off_a_project_no_longer_posts_in_its_conversation() {
    let s = server_with("", |_| Router::new()).await;
    let (ws, sam, mo) = workspace(&s).await;
    let (project, channel) = project_room(&s, &ws, &sam, &["mo"]).await;
    let (task, run) = s.k.create_run("person:mo", "mo", "what does it say".into(), vec![], NewRun::default()).await.unwrap();
    s.k.emit("kernel", Ev::Completed { run, summary: "It says the price is 4m.".into(), view: None, spoken: None }).await.unwrap();
    let whisper = Change::Whisper { workspace: ws.clone(), channel: channel.clone(), thread: None, task: task.clone(), owner: "mo".into(), history: String::new() };
    s.k.emit("person:mo", Ev::Shared(whisper)).await.unwrap();

    assert_eq!(s.call(&sam, reqwest::Method::PUT, &format!("/v1/workspaces/{ws}/projects/{project}"), Some(json!({ "members": [] }))).await.0, 200);
    let (st, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/whispers/{task}/share"), json!({})).await;
    assert_eq!(st, 403, "a whisper was shared by someone off the project: {v}");
    assert!(s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.is_empty()), "someone off the project posted in its conversation");
    s.done().await;
}

/// A workspace project can be deleted by its owner (or workspace creator/admin),
/// and never by another plain member.
#[tokio::test(flavor = "multi_thread")]
async fn a_workspace_project_can_be_deleted_by_its_owner_and_not_by_another_member() {
    let s = server_with("", |_| Router::new()).await;
    let (ws, sam, mo) = workspace(&s).await;
    let (project, _) = project_room(&s, &ws, &sam, &["mo"]).await;
    let path = format!("/v1/workspaces/{ws}/projects/{project}");
    let (st, v) = s.call(&mo, reqwest::Method::DELETE, &path, None).await;
    assert_eq!(st, 403, "a plain member deleted someone else's project: {v}");
    let (st, v) = s.call(&sam, reqwest::Method::DELETE, &path, None).await;
    assert_eq!(st, 200, "the project's owner could not delete it: {v}");
    let (st, _) = s.call(&sam, reqwest::Method::GET, &path, None).await;
    assert_eq!(st, 404, "a deleted project still answers GET");
    s.done().await;
}

/// Seeding a shared channel with `no_agent: true` or mentioning the bare word
/// "Magnus" without `@Magnus` posts the message and never starts a task.
#[tokio::test(flavor = "multi_thread")]
async fn no_agent_and_bare_magnus_never_start_a_task() {
    let s = server_with("", |_| Router::new()).await;
    let (ws, sam, _) = workspace(&s).await;
    let room = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    let runs = s.k.read(|st| st.runs.len());
    let (st, v) = s.post(&sam, &format!("/v1/workspaces/{ws}/channels/{room}/messages"), json!({ "text": "Notes from Magnus about Q4" })).await;
    assert_eq!(st, 200, "posting failed: {v}");
    assert!(v.get("task_id").is_none(), "bare word Magnus started a task: {v}");
    let (st, v) = s.post(&sam, &format!("/v1/workspaces/{ws}/channels/{room}/messages"), json!({ "text": "@Magnus copied summary", "no_agent": true })).await;
    assert_eq!(st, 200, "no_agent posting failed: {v}");
    assert!(v.get("task_id").is_none(), "no_agent message started a task: {v}");
    assert_eq!(s.k.read(|st| st.runs.len()), runs, "unasked messages started a run");
    s.done().await;
}
