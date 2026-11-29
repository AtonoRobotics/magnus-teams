//! Who is in a shared project: its owner is the one who shared it, anyone
//! in it adds people, the owner alone removes someone else, anyone leaves,
//! and the owner hands the project on to a member before they go. sam owns
//! the project; mo, ana and lee are people on the server.

use super::membership::refuse;
use super::{Change, Ledger, Role};
use crate::admin_app::tests::server_with;
use axum::Router;
use reqwest::Method;
use serde_json::json;

fn ledger(members: &[(&str, Role)]) -> Ledger {
    let mut l = Ledger::default();
    l.apply(&Change::Created { workspace: "w".into(), name: "T".into(), owner: "sam".into() });
    for (p, r) in members {
        l.apply(&Change::Member { workspace: "w".into(), person: p.to_string(), role: *r });
    }
    l
}

#[test]
fn a_shared_project_keeps_one_owner_and_nobody_reaches_above_their_role() {
    let l = ledger(&[("mo", Role::Member), ("ana", Role::Member), ("gus", Role::Guest)]);
    let w = l.workspace("w").unwrap();
    assert!(refuse(w, "mo", Role::Member, "sam", None).is_some(), "a member removed the owner");
    assert!(refuse(w, "mo", Role::Member, "sam", Some(Role::Member)).is_some(), "a member demoted the owner");
    assert!(refuse(w, "mo", Role::Member, "ana", None).is_some(), "a member removed a peer");
    assert!(refuse(w, "mo", Role::Member, "ana", Some(Role::Owner)).is_some(), "a member made an owner");
    assert!(refuse(w, "sam", Role::Owner, "sam", None).is_some(), "the only owner left");
    assert!(refuse(w, "sam", Role::Owner, "sam", Some(Role::Member)).is_some(), "the only owner stepped down");
    assert!(refuse(w, "sam", Role::Owner, "gus", Some(Role::Owner)).is_some(), "a guest was handed the project");
    assert!(refuse(w, "sam", Role::Owner, "lee", Some(Role::Owner)).is_some(), "someone outside it was handed the project");
    assert_eq!(refuse(w, "sam", Role::Owner, "ana", Some(Role::Owner)), None, "the owner could not hand it on");
    assert_eq!(refuse(w, "sam", Role::Owner, "ana", None), None, "the owner could not remove a member");
    assert_eq!(refuse(w, "ana", Role::Member, "ana", None), None, "a member could not leave");
    assert!(refuse(w, "ana", Role::Member, "mo", Some(Role::Guest)).is_some(), "a member made a peer a guest");
    assert_eq!(refuse(w, "ana", Role::Member, "mo", Some(Role::Member)), None, "a member could not keep a peer's role");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_removes_anyone_leaves_and_the_owner_hands_it_on_to_go() {
    let s = server_with("", |_| Router::new()).await;
    let (sam, mo, ana) = (s.token("sam").await, s.token("mo").await, s.token("ana").await);
    let ws = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    let base = format!("/v1/workspaces/{ws}");
    let role = |p: &str| s.k.read(|st| st.shared.role(&ws, p));

    let (st, people) = s.get(&sam, &format!("{base}/people")).await;
    assert_eq!(st, 200, "{people}");
    let ids: Vec<&str> = people.as_array().unwrap().iter().filter_map(|p| p["id"].as_str()).collect();
    assert!(ids.contains(&"mo") && ids.contains(&"lee") && !ids.contains(&"sam"), "{people}");
    assert!(people.to_string().find('@').is_none(), "an address reached the list: {people}");

    // An older app asking for an admin gets a member: there is no admin.
    assert_eq!(s.post(&sam, &format!("{base}/members"), json!({ "person": "mo", "role": "admin" })).await.0, 200);
    assert_eq!(role("mo"), Some(Role::Member));
    assert_eq!(s.post(&sam, &format!("{base}/members"), json!({ "person": "ana", "role": "member" })).await.0, 200);
    // Peers add each other (the role is a member's), and only the owner
    // removes anyone or hands the project on.
    let (st, ana_people) = s.get(&ana, &format!("{base}/people")).await;
    assert_eq!(st, 200, "a collaborator could not list server people: {ana_people}");
    assert!(ana_people.to_string().find('@').is_none(), "an address reached the list: {ana_people}");
    assert_eq!(s.post(&ana, &format!("{base}/members"), json!({ "person": "lee" })).await.0, 200, "a collaborator could not add a peer");
    assert_eq!(role("lee"), Some(Role::Member));
    assert_eq!(s.post(&ana, &format!("{base}/members"), json!({ "person": "lee", "role": "owner" })).await.0, 403, "a member handed the project on");
    assert_eq!(s.call(&ana, Method::DELETE, &format!("{base}/members/mo"), None).await.0, 403, "a member removed someone");
    assert_eq!(s.call(&mo, Method::DELETE, &format!("{base}/members/sam"), None).await.0, 403, "a member removed the owner");
    assert_eq!(s.call(&sam, Method::DELETE, &format!("{base}/members/sam"), None).await.0, 403, "the only owner left");

    let (st, v) = s.call(&ana, Method::DELETE, &format!("{base}/members/ana"), None).await;
    assert_eq!(st, 200, "a member could not leave: {v}");
    assert_eq!(s.get(&ana, &format!("{base}/home")).await.0, 404, "who left still reads the workspace");
    assert_eq!(s.call(&sam, Method::DELETE, &format!("{base}/members/lee"), None).await.0, 200, "the owner could not remove a member");
    assert_eq!(s.get(&s.token("lee").await, &format!("{base}/home")).await.0, 404, "a removed member still reads the workspace");

    // Handed on, the old owner is a member and may go; the project keeps one owner.
    assert_eq!(s.post(&sam, &format!("{base}/members"), json!({ "person": "mo", "role": "owner" })).await.0, 200);
    assert_eq!((role("mo"), role("sam")), (Some(Role::Owner), Some(Role::Member)), "handing it on left two owners");
    assert_eq!(s.call(&sam, Method::DELETE, &format!("{base}/members/mo"), None).await.0, 403, "the old owner still removes people");
    assert_eq!(s.call(&sam, Method::DELETE, &format!("{base}/members/sam"), None).await.0, 200);
    assert_eq!(role("mo"), Some(Role::Owner));
    s.done().await;
}

/// "Removing a member revokes their grants, ends their running tasks and
/// leaves shared files in place" (spec, Team shared workspace › Membership
/// changes): their own agent's work in the workspace stops at once, what
/// they put in the workspace stays, and they can ask in it no more.
#[tokio::test(flavor = "multi_thread")]
async fn removing_a_member_ends_their_running_tasks_and_leaves_shared_files() {
    let s = server_with("", |_| Router::new()).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let ws = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    let base = format!("/v1/workspaces/{ws}");
    assert_eq!(s.post(&sam, &format!("{base}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    let put = reqwest::Client::new().put(format!("{}{base}/files/plan.txt", s.base)).bearer_auth(&mo).body("the plan").send().await.unwrap();
    assert_eq!(put.status().as_u16(), 200, "mo could not add a shared file");
    let channel = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    let (st, asked) = s.post(&mo, &format!("{base}/channels/{channel}/messages"), json!({ "text": "@Magnus draft the launch note" })).await;
    assert_eq!(st, 200, "{asked}");
    let task = asked["task_id"].as_str().unwrap_or_else(|| panic!("the ask started no run: {asked}")).to_string();
    let run_of = || s.k.read(|st| st.runs.get(&st.tasks[&task].run_id).map(|r| r.status.terminal()));

    assert_eq!(s.call(&sam, Method::DELETE, &format!("{base}/members/mo"), None).await.0, 200);
    assert_eq!(run_of(), Some(true), "mo's ask still runs after mo was removed");
    assert!(s.k.read(|st| st.shared.workspace(&ws).unwrap().files.contains_key("plan.txt")), "mo's shared file left with mo");
    assert_eq!(s.get(&sam, &format!("{base}/files/plan.txt")).await.0, 200, "the other members cannot read the file mo left");
    assert_eq!(s.get(&mo, &format!("{base}/files/plan.txt")).await.0, 404, "a removed member still reads a shared file");
    assert_eq!(s.post(&mo, &format!("{base}/channels/{channel}/messages"), json!({ "text": "@Magnus one more thing" })).await.0, 404, "a removed member still asks Magnus there");
    s.done().await;
}

/// Deleting a shared project ends the asks still running in its chats, as
/// removing their asker does. Before, it ended only the retired team
/// agent's runs, and an ask went on in a project that no longer existed.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_shared_project_ends_the_asks_running_in_it() {
    let s = server_with("", |_| Router::new()).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let ws = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    let base = format!("/v1/workspaces/{ws}");
    assert_eq!(s.post(&sam, &format!("{base}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    let channel = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    let (st, asked) = s.post(&mo, &format!("{base}/channels/{channel}/messages"), json!({ "text": "@Magnus draft the launch note" })).await;
    assert_eq!(st, 200, "{asked}");
    let task = asked["task_id"].as_str().unwrap_or_else(|| panic!("the ask started no run: {asked}")).to_string();
    let status = || s.k.read(|st| st.runs.get(&st.tasks[&task].run_id).map(|r| r.status));
    assert!(status().is_some_and(|x| !x.terminal()), "the ask ended before the project was deleted: {:?}", status());
    assert_eq!(s.call(&sam, Method::DELETE, &base, None).await.0, 200);
    assert_eq!(status(), Some(crate::state::Status::Cancelled), "mo's ask went on in a deleted project");
    s.done().await;
}
