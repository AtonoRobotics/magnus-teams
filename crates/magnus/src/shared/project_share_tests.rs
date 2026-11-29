//! Sharing a personal project is one call, and any member renames the shared
//! project (2026-11-28-projects-without-hoops). sam owns the server; mo is a
//! server member.

use crate::admin_app::tests::server_with;
use axum::Router;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_project_is_shared_in_one_call_and_any_member_renames_it() {
    let s = server_with("", |_| Router::new()).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let (st, v) = s.post(&sam, "/v1/projects", json!({ "name": "Launch", "instructions": "Be brief." })).await;
    assert_eq!(st, 201, "{v}");
    let project = v["id"].as_str().unwrap().to_string();

    assert_eq!(s.post(&mo, &format!("/v1/projects/{project}/share"), json!({ "people": [] })).await.0, 404, "mo shared sam's project");
    assert_eq!(s.post(&sam, &format!("/v1/projects/{project}/share"), json!({ "people": ["nobody"] })).await.0, 404, "a share named no one real");
    let (st, v) = s.post(&sam, &format!("/v1/projects/{project}/share"), json!({ "people": ["mo"] })).await;
    assert_eq!(st, 200, "{v}");
    let ws = v["workspace"].as_str().unwrap().to_string();

    let (st, home) = s.get(&mo, &format!("/v1/workspaces/{ws}")).await;
    assert_eq!(st, 200, "mo was not added: {home}");
    assert_eq!(home["name"], "Launch");
    assert_eq!(home["members"]["mo"], "member");
    assert_eq!(home["members"]["sam"], "owner");
    assert_eq!(home["channels"].as_array().map(Vec::len), Some(1), "the shared project has no conversation to talk in: {home}");
    let instructions = s.k.read(|st| st.shared.workspace(&ws).and_then(|w| w.instructions.clone()));
    assert_eq!(instructions.as_deref(), Some("Be brief."), "the instructions did not come along");

    let (st, v) = s.call(&mo, reqwest::Method::PATCH, &format!("/v1/workspaces/{ws}"), Some(json!({ "name": "Launch v2" }))).await;
    assert_eq!(st, 200, "a member could not rename: {v}");
    assert_eq!(s.get(&sam, &format!("/v1/workspaces/{ws}")).await.1["name"], "Launch v2");
    assert_eq!(s.call(&mo, reqwest::Method::PATCH, &format!("/v1/workspaces/{ws}"), Some(json!({ "name": " " }))).await.0, 400, "a blank name was taken");
    s.done().await;
}

/// A project shared in place is the shared project from then on: listed as
/// that one, its files moved into it (and still in the person's Files), new
/// chats and files refused in the personal one, and sharing it again the
/// same shared project. An older copy shared before becomes it with `into`.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_shared_in_place_is_the_shared_one() {
    let s = server_with("", |_| Router::new()).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let project = s.post(&sam, "/v1/projects", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    let file = json!({ "name": "plan.md", "media_type": "text/markdown", "data_b64": "IyBQbGFu", "project": project });
    let (st, f) = s.post(&sam, "/v1/files", file.clone()).await;
    assert_eq!(st, 201, "{f}");
    let ws = s.post(&sam, &format!("/v1/projects/{project}/share"), json!({ "people": ["mo"] })).await.1["workspace"].as_str().unwrap().to_string();

    let listed = s.get(&sam, "/v1/projects").await.1;
    assert!(listed["projects"].as_array().unwrap().iter().all(|p| p["id"] != project.as_str()), "a shared project is listed twice: {listed}");
    assert_eq!(s.get(&sam, &format!("/v1/projects/{project}")).await.1["shared_as"], ws.as_str());
    assert!(s.k.read(|st| st.shared.workspace(&ws).unwrap().files.contains_key("plan.md")), "its file did not move into the shared project");
    assert_eq!(s.get(&sam, &format!("/v1/files?project={project}")).await.1["files"].as_array().map(Vec::len), Some(0), "its file is in both");
    assert!(s.get(&sam, "/v1/files").await.1["files"].as_array().unwrap().iter().any(|x| x["id"] == f["id"]), "its file left the person's Files");

    assert_eq!(s.post(&sam, "/v1/files", file).await.0, 409, "a file went into the personal project after it was shared");
    let chat = s.post(&sam, "/v1/files", json!({ "name": "x.txt", "media_type": "text/plain", "data_b64": "eA==" })).await.1["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, "/v1/moves", json!({ "item": chat, "project": project })).await.0, 409, "something moved into it after it was shared");
    let again = s.post(&sam, &format!("/v1/projects/{project}/share"), json!({ "people": [] })).await.1;
    assert_eq!(again["workspace"], ws.as_str(), "sharing again made another");

    let older = s.post(&sam, "/v1/projects", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&mo, &format!("/v1/projects/{older}/share"), json!({ "into": ws })).await.0, 404, "mo shared sam's project");
    let mine = s.post(&mo, "/v1/projects", json!({ "name": "Mine" })).await.1["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&mo, &format!("/v1/projects/{mine}/share"), json!({ "into": ws })).await.0, 404, "a member made their project another's shared one");
    let (st, v) = s.post(&sam, &format!("/v1/projects/{older}/share"), json!({ "into": ws })).await;
    assert_eq!((st, v["workspace"].as_str()), (200, Some(ws.as_str())), "{v}");
    assert_eq!(s.get(&sam, &format!("/v1/projects/{older}")).await.1["shared_as"], ws.as_str());
    let workspaces = s.k.read(|st| st.shared.of("sam").len());
    assert_eq!(workspaces, 1, "into made another shared project");
    s.done().await;
}
