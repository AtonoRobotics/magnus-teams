//! Phase 4 multiplayer tests: `shared_report` boundary + scrubber enforcement,
//! live `Work` cards and long-work thread placement on personal-agent channel
//! asks, and `@<Member>'s Magnus` peer asks (`peer_ask` Inbox gate).

use super::chat::Chat;
use super::member_view::MemberView;
use super::post_check_tests::{serve_checks, Says};
use super::{Change, Role};
use crate::admin_app::tests::server_with;
use crate::boundary::{Action, Issuer, Verdict};
use crate::events::Ev;
use axum::Router;
use magnus_adapter_proto::{Block, Usage};
use serde_json::json;

async fn setup_shared() -> (crate::admin_app::tests::Server, String, String, String, String) {
    let s = server_with("", |_| Router::new()).await;
    serve_checks(&s.k, Says::ALLOWING).await;
    let sam = s.token("sam").await;
    let mo = s.token("mo").await;
    let (st, v) = s.post(&sam, "/v1/workspaces", json!({ "name": "Ops" })).await;
    assert_eq!(st, 200, "{v}");
    let ws = v["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    let channel = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    (s, sam, mo, ws, channel)
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_report_posts_clean_reports_scrubs_secrets_and_holds_tainted_runs_in_inbox() {
    let (s, _sam, _mo, ws, channel) = setup_shared().await;
    // Collaborators receive `shared_report`; guests and non-members do not.
    assert!(s.k.shared_report_specs("sam").iter().any(|sp| sp.name == super::report::TOOL));
    assert!(s.k.shared_report_specs("mo").iter().any(|sp| sp.name == super::report::TOOL));
    assert!(s.k.shared_report_specs("stranger").is_empty());
    s.k.emit("person:sam", Ev::Shared(Change::Member { workspace: ws.clone(), person: "guest1".into(), role: Role::Guest })).await.unwrap();
    assert!(s.k.shared_report_specs("guest1").is_empty(), "guests must not be offered shared_report");

    let run_cfg = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" });
    s.k.emit("schedule:sc1", serde_json::from_value(json!({ "kind": "task_created", "task": "t_clean", "run": "r_clean", "person": "sam", "config": run_cfg })).unwrap())
        .await
        .unwrap();

    // Clean report posts into the shared channel as `agent:sam` (`Sam's Magnus`).
    let v_ok =
        s.k.execute(Action {
            run: "r_clean".into(),
            call_id: "c_clean".into(),
            step_id: "s1".into(),
            tool: super::report::TOOL.into(),
            input: json!({ "workspace": ws, "text": "Daily pipeline summary: 4 deals advanced." }),
            issuer: Issuer::Model,
        })
        .await
        .unwrap();
    assert!(matches!(v_ok, Verdict::Done { is_error: false, .. }), "{v_ok:?}");
    let msgs = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.clone());
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].sender, "agent:sam");
    assert_eq!(msgs[0].text, "Daily pipeline summary: 4 deals advanced.");

    // Scrubber blocks a leaked credential from reaching collaborators.
    let v_scrub =
        s.k.execute(Action {
            run: "r_clean".into(),
            call_id: "c_scrub".into(),
            step_id: "s2".into(),
            tool: super::report::TOOL.into(),
            input: json!({ "workspace": ws, "text": "Token is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH" }),
            issuer: Issuer::Model,
        })
        .await
        .unwrap();
    assert!(matches!(v_scrub, Verdict::Done { is_error: true, .. }), "{v_scrub:?}");
    assert_eq!(s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.len()), 1, "scrubber-flagged report must not post");

    // Rule of Two: a routine run holding untrusted + private data suspends on an Inbox approval card for its author (`sam`), never posting unapproved!
    s.k.emit(
        "schedule:sc1",
        serde_json::from_value(json!({
            "kind": "task_created",
            "task": "t_tainted",
            "run": "r_tainted",
            "person": "sam",
            "label": { "untrusted": true, "private": true },
            "explicit_label": true,
            "config": run_cfg
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let v_taint =
        s.k.execute(Action {
            run: "r_tainted".into(),
            call_id: "c_taint".into(),
            step_id: "s1".into(),
            tool: super::report::TOOL.into(),
            input: json!({ "workspace": ws, "text": "Report after untrusted + private read." }),
            issuer: Issuer::Model,
        })
        .await
        .unwrap();
    assert!(matches!(v_taint, Verdict::Suspended), "tainted shared_report must suspend for Inbox approval, got {v_taint:?}");
    assert_eq!(s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.len()), 1);
    let ask_owner = s.k.read(|st| st.inbox.items().values().find(|i| i.run.as_deref() == Some("r_tainted")).map(|i| i.person.clone()));
    assert_eq!(ask_owner.as_deref(), Some("sam"), "approval card must belong exclusively to routine owner sam");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn long_personal_agent_channel_work_surfaces_live_thread_work_and_moves_answer_to_thread() {
    let (s, _sam, _mo, ws, channel) = setup_shared().await;
    let msg_id = "msg_root_1";
    s.k.emit(
        "person:sam",
        Ev::Shared(Change::Message {
            workspace: ws.clone(),
            channel: channel.clone(),
            message: super::Message { id: msg_id.into(), sender: "sam".into(), text: "@Magnus audit all three milestones".into(), thread: None, at: chrono::Utc::now() },
        }),
    )
    .await
    .unwrap();

    let (task, run) = s.k.reply_in_room(&ws, &channel, "sam", "audit all three milestones", None, Default::default(), false).await.unwrap();
    s.k.emit("person:sam", Ev::Shared(Change::Chat { workspace: ws.clone(), chat: Chat::Asked { channel: channel.clone(), message: msg_id.into(), task: task.clone() } }))
        .await
        .unwrap();

    // Emit 3 model replies (>= LONG_WORK_STEPS) so `is_long` flips true while running!
    for step in 0..3u32 {
        s.k.emit(
            "kernel",
            Ev::ModelReply(crate::events::ModelReplyPayload {
                run: run.clone(),
                step,
                blocks: vec![Block::ToolCall { id: format!("tc{step}"), name: "web_search".into(), input: json!({}) }],
                state: None,
                usage: Usage { input_tokens: 0, output_tokens: 0, cache_read_tokens: 0, cache_write_tokens: 0, cost_usd: 0.0 },
                stop: "tool_use".into(),
                served_model: "m".into(),
            }),
        )
        .await
        .unwrap();
    }

    // Collaborator `mo` immediately sees the live `Work` row on `msg_root_1` with `long: true` and `thread: Some("msg_root_1")`.
    let live_work = s.k.read(|st| {
        let view = MemberView::of(st, &ws, "mo").unwrap();
        super::items::timeline(&view, &channel, chrono::Utc::now()).into_iter().find(|i| i.id == msg_id).and_then(|i| i.work)
    });
    let live_work = live_work.expect("asking message carries live Work row for collaborators");
    assert_eq!(live_work.long, Some(true));
    assert_eq!(live_work.thread.as_deref(), Some(msg_id));

    // Complete the run: `spawn_reply_watcher` posts the answer into `thread: Some(msg_id)` instead of cluttering the main channel!
    s.k.emit("kernel", Ev::Completed { run: run.clone(), summary: "All three milestones audited.".into(), view: None, spoken: None }).await.unwrap();
    for _ in 0..200 {
        let posted = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.iter().find(|m| m.sender == "agent:sam").cloned());
        if let Some(ans) = posted {
            assert_eq!(ans.thread.as_deref(), Some(msg_id), "long work answer must land in the asking message's thread");
            assert_eq!(ans.text, "All three milestones audited.");
            s.done().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("long personal-agent reply never posted to the thread");
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_ask_queues_inbox_card_for_target_member_never_runs_unapproved_and_answers_in_thread_when_approved() {
    let (s, sam, mo, ws, channel) = setup_shared().await;
    let runs_before = s.k.read(|st| st.runs.len());

    // Sam mentions `@Mo's Magnus` in the shared channel.
    let (st, v) = s.post(&sam, &format!("/v1/workspaces/{ws}/channels/{channel}/messages"), json!({ "text": "@Mo's Magnus what does Thursday afternoon look like?" })).await;
    assert_eq!(st, 200, "{v}");
    let msg_id = v["id"].as_str().unwrap().to_string();
    assert_eq!(v["peer_asked"], json!(["mo"]), "{v}");

    // Mo's Magnus MUST NOT start unapproved!
    assert_eq!(s.k.read(|st| st.runs.len()), runs_before, "peer ask must never start target collaborator's Magnus before approval");

    // Mo has an open `peer_ask` card in Inbox; Sam cannot respond to it.
    let (_, mo_inbox) = s.get(&mo, "/v1/inbox").await;
    let peer_item = mo_inbox["items"].as_array().unwrap().iter().find(|i| i["kind"] == "peer_ask").expect("mo receives peer_ask Inbox card");
    let item_id = peer_item["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, &format!("/v1/inbox/{item_id}"), json!({ "decision": "answer" })).await.0, 404, "asker must not see or approve target's peer_ask card");

    // Mo approves `"answer"`: Mo's own Magnus starts with `untrusted == true` (collaborator prompt) and posts in `msg_id`'s thread!
    let (rst, rv) = s.post(&mo, &format!("/v1/inbox/{item_id}"), json!({ "decision": "answer" })).await;
    assert_eq!(rst, 200, "{rv}");
    let task_id = rv["task"].as_str().unwrap().to_string();
    let (run_id, person, untrusted) = s.k.read(|st| {
        let t = st.tasks.get(&task_id).unwrap();
        let r = st.runs.get(&t.run_id).unwrap();
        (r.id.clone(), r.person.clone(), r.untrusted)
    });
    assert_eq!(person, "mo", "approved peer ask runs as Mo's personal Magnus");
    assert!(untrusted, "collaborator prompt must mark the run untrusted");

    s.k.emit("kernel", Ev::Completed { run: run_id, summary: "Thursday 2pm–4pm is open.".into(), view: None, spoken: None }).await.unwrap();
    for _ in 0..200 {
        let posted = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels[&channel].messages.iter().find(|m| m.sender == "agent:mo").cloned());
        if let Some(ans) = posted {
            assert_eq!(ans.thread.as_deref(), Some(msg_id.as_str()), "approved peer ask reply posts inside the asking message's thread");
            assert_eq!(ans.text, "Thursday 2pm–4pm is open.");
            s.done().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("approved peer ask reply never posted");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quiet_question_is_followed_up_by_its_askers_own_agent() {
    let (s, _sam, _mo, ws, channel) = setup_shared().await;
    s.k.emit("test", Ev::Shared(Change::Chat { workspace: ws.clone(), chat: Chat::AgentMode { channel: channel.clone(), mode: super::chat::AgentMode::WhenHelpful } }))
        .await
        .unwrap();
    let at = chrono::Utc::now() - chrono::Duration::hours(30);
    let message = super::Message { id: "q1".into(), sender: "mo".into(), text: "Who has the launch deck?".into(), thread: None, at };
    s.k.emit("person:mo", Ev::Shared(Change::Message { workspace: ws.clone(), channel: channel.clone(), message })).await.unwrap();
    s.k.follow_up_quiet_threads().await.unwrap();
    let whispers = s.k.read(|st| st.shared.whispers_by(&ws, &channel, "mo").into_iter().cloned().collect::<Vec<_>>());
    assert_eq!(whispers.len(), 1, "expected one follow-up reply: {whispers:?}");
    assert!(!whispers[0].shared, "a follow-up nobody asked for stays unshared until released");
    s.k.follow_up_quiet_threads().await.unwrap();
    assert_eq!(s.k.read(|st| st.shared.whispers_by(&ws, &channel, "mo").len()), 1, "a quiet thread was followed up twice");
    s.done().await;
}

#[test]
fn retired_shared_routine_events_still_deserialize_and_replay_cleanly() {
    let mut ledger = super::Ledger::default();
    for raw in [
        json!({ "change": "created", "workspace": "w1", "name": "Ops", "owner": "sam" }),
        json!({ "change": "routine", "workspace": "w1", "id": "r1", "routine": { "channel": "c1", "text": "Daily check", "every_hours": 24, "by": "sam" } }),
        json!({ "change": "routine_ran", "workspace": "w1", "id": "r1", "task": "t1", "at": "2026-11-30T08:00:00Z" }),
        json!({ "change": "routine_failed", "workspace": "w1", "id": "r1", "error": "none", "at": "2026-11-30T09:00:00Z" }),
        json!({ "change": "routine_skipped", "workspace": "w1", "id": "r1", "task": "t1", "reason": "open", "at": "2026-11-30T10:00:00Z" }),
        json!({ "change": "routine_stopped", "workspace": "w1", "id": "r1", "reason": "stopped", "at": "2026-11-30T11:00:00Z" }),
        json!({ "change": "routine_removed", "workspace": "w1", "id": "r1" }),
    ] {
        let c: Change = serde_json::from_value(raw).expect("retired routine Change variant deserializes");
        ledger.apply(&c);
    }
    assert_eq!(ledger.workspace("w1").unwrap().name, "Ops");
}
