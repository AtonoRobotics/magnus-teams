//! "Magnus noticed", against a kernel booted on a fresh database: a
//! proposal rests on two sources or more, each quoted from a mail or event
//! the run read; it is not memory until the person keeps it; Keep makes one
//! fact; Wrong keeps it from coming back from the same sources.

use super::discovery_ids;
use crate::admin_app::tests::{server_with, Server};
use crate::events::Ev;
use crate::state::Status;
use crate::tools_core::tests::{act, idle_run, POLLS, POLL_EVERY};
use axum::Router;
use serde_json::{json, Value};

/// The kernel's futures are deep: the server runs them on worker threads
/// of this size (`cli.rs`), and so do these tests.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

pub(super) async fn boot() -> Server {
    let s = server_with("", |_| Router::new()).await;
    let mail = json!({ "name": "mail", "url": "https://mail.example/mcp", "audience": "internal", "label": "private", "tools": { "search": { "risk": "read" } } });
    s.k.emit("admin:root", serde_json::from_value(json!({ "kind": "connector_added", "connector": mail })).unwrap()).await.unwrap();
    s
}

/// `run` stopped by its driver (this server has no model) and set running
/// again with no driver, so the test's own actions are its next.
pub(super) async fn idle(s: &Server, run: &str) {
    for _ in 0..POLLS {
        if s.k.read(|st| st.runs[run].status != Status::Running) {
            break;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    s.k.emit("kernel", Ev::Resumed { run: run.into() }).await.unwrap();
}

/// mo's discovery, idle.
pub(super) async fn discovery(s: &Server) -> String {
    let o = crate::start::Given { ids: Some(discovery_ids("mo")), ..Default::default() };
    let (_, run) = s.k.start(crate::start::Start::new("mo", crate::run::DISCOVERY_INSTRUCTION, crate::start::Origin::Background).given(o)).await.unwrap();
    idle(s, &run).await;
    run
}

/// The run read `result` from mo's mail, in call `call`.
pub(super) async fn read(s: &Server, run: &str, call: &str, result: Value) {
    let intent = json!({ "kind": "intent", "run": run, "call_id": call, "step_id": call, "key": call, "tool": "mail__search", "input": {}, "issuer": "model" });
    let res = json!({ "kind": "tool_result", "run": run, "call_id": call, "key": call, "status": "done", "text": result.to_string(), "is_error": false, "label": { "untrusted": true, "private": true } });
    for e in [intent, res] {
        s.k.emit("kernel", serde_json::from_value(e).unwrap()).await.unwrap();
    }
}

/// Two of mo's sent mails and a calendar event.
pub(super) async fn read_mail(s: &Server, run: &str) {
    read(
        s,
        run,
        "read1",
        json!({ "messages": [
            { "id": "m1", "subject": "Freight quotes", "body": "I review supplier quotes every Monday morning before 9." },
            { "id": "m2", "subject": "Re: Q1 forwarder", "body": "As usual I'll look at the supplier quotes on Monday morning." }
        ] }),
    )
    .await;
    read(s, run, "read2", json!({ "events": [{ "id": "e1", "summary": "Supplier quotes review", "description": "Weekly: Monday 8:00, supplier quotes." }] })).await;
}

const MONDAYS: &str = "Mo reviews supplier quotes on Monday mornings.";

fn noticing(statement: &str, sources: &[(&str, &str)]) -> Value {
    json!({ "kind": "working_pattern", "statement": statement, "sources": sources.iter().map(|(h, q)| json!({ "handle": h, "quote": q })).collect::<Vec<_>>() })
}

fn two() -> Value {
    noticing(MONDAYS, &[("m1", "supplier quotes every Monday morning"), ("m2", "supplier quotes on Monday morning")])
}

/// A quote that is not in the mail its handle names is refused, as is a
/// handle the run never read; one with its words in both is kept.
#[test]
fn a_quote_not_in_its_source_is_refused() {
    on_big_stacks(async {
        let s = boot().await;
        let run = discovery(&s).await;
        read_mail(&s, &run).await;
        let (text, is_error) = act(&s, &run, 0, "notice_fact", noticing(MONDAYS, &[("m1", "supplier quotes every Monday morning"), ("m2", "every Monday morning before 9")])).await;
        assert!(is_error && text.contains("not in m2"), "a quote from another mail was taken: {text}");
        let (text, is_error) = act(&s, &run, 1, "notice_fact", noticing(MONDAYS, &[("m1", "supplier quotes every Monday morning"), ("m7", "supplier quotes on Monday")])).await;
        assert!(is_error && text.contains("no mail or event this run read"), "{text}");
        assert!(s.k.read(|st| st.onboarding.noticed_of("mo").next().is_none()), "a refused fact was stored");
        let (text, is_error) = act(&s, &run, 2, "notice_fact", noticing(MONDAYS, &[("m1", "SUPPLIER quotes every  Monday morning"), ("e1", "Monday 8:00, supplier quotes")])).await;
        assert!(!is_error, "{text}");
        let n: Vec<_> = s.k.read(|st| st.onboarding.noticed_of("mo").cloned().collect());
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].sources[0].label, "Mail: Freight quotes");
        assert_eq!(n[0].sources[1].label, "Mail: Supplier quotes review");
        s.done().await;
    });
}

/// A pattern Magnus infers needs two sources: one is refused, and so is
/// the same mail named twice.
#[test]
fn one_source_is_refused() {
    on_big_stacks(async {
        let s = boot().await;
        let run = discovery(&s).await;
        read_mail(&s, &run).await;
        let (text, is_error) = act(&s, &run, 0, "notice_fact", noticing(MONDAYS, &[("m1", "supplier quotes every Monday morning")])).await;
        assert!(is_error && text.contains("at least 2 sources"), "{text}");
        let (text, is_error) = act(&s, &run, 1, "notice_fact", noticing(MONDAYS, &[("m1", "supplier quotes every Monday morning"), ("m1", "before 9")])).await;
        assert!(is_error && text.contains("again"), "{text}");
        assert!(s.k.read(|st| st.onboarding.noticed_of("mo").next().is_none()));
        s.done().await;
    });
}

/// Only discovery proposes: the person's own task may not.
#[test]
fn only_discovery_notices() {
    on_big_stacks(async {
        let s = boot().await;
        let run = idle_run(&s).await;
        read_mail(&s, &run).await;
        let (text, is_error) = act(&s, &run, 0, "notice_fact", two()).await;
        assert!(is_error && text.contains("only for"), "{text}");
        s.done().await;
    });
}

/// A proposal is not memory: no run's context holds it and memory_search
/// does not find it, until the person keeps it.
#[test]
fn a_proposal_is_neither_in_context_nor_in_search_until_kept() {
    on_big_stacks(async {
        let s = boot().await;
        let run = discovery(&s).await;
        read_mail(&s, &run).await;
        let (text, is_error) = act(&s, &run, 0, "notice_fact", two()).await;
        assert!(!is_error, "{text}");
        let mine = idle_run(&s).await;
        let context = |s: &Server| {
            let mut r = s.k.read(|st| st.runs[&mine].clone());
            r.created_at = chrono::Utc::now();
            r
        };
        assert!(!s.k.memory_section(&context(&s)).await.unwrap().contains("supplier quotes"), "a proposal was loaded as memory");
        assert!(s.k.memory_hits(&mine, "supplier quotes Monday").await.unwrap().is_empty(), "memory_search found a proposal");
        let mo = s.token("mo").await;
        let (_, list) = s.get(&mo, "/v1/memory/noticed").await;
        let id = list["noticed"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(list["noticed"][0]["statement"], MONDAYS);
        assert_eq!(list["noticed"][0]["kind"], "working_pattern");
        assert_eq!(list["noticed"][0]["sources"][1], json!({ "handle": "m2", "label": "Mail: Re: Q1 forwarder", "quote": "supplier quotes on Monday morning" }));
        let (status, kept) = s.post(&mo, &format!("/v1/memory/noticed/{id}/keep"), json!({})).await;
        assert_eq!(status, 200, "{kept}");
        assert_eq!(kept["fact"]["fact"], MONDAYS);
        assert_eq!(kept["fact"]["by"], "person", "a kept fact is the person's own");
        assert!(s.k.memory_section(&context(&s)).await.unwrap().contains(MONDAYS), "a kept fact is not loaded");
        let hits = s.k.memory_hits(&mine, "supplier quotes Monday").await.unwrap();
        assert_eq!(hits.iter().map(|h| h.entry.id.clone()).collect::<Vec<_>>(), vec![kept["fact"]["id"].as_str().unwrap().to_string()]);
        let (_, list) = s.get(&mo, "/v1/memory/noticed").await;
        assert_eq!(list, json!({ "noticed": [] }), "a kept fact is still open");
        s.done().await;
    });
}

/// Keep makes exactly one fact: twice is refused, and a fact the person
/// already has is the one kept. What is remembered is not proposed.
#[test]
fn keep_makes_one_fact_and_dedups() {
    on_big_stacks(async {
        let s = boot().await;
        let run = discovery(&s).await;
        read_mail(&s, &run).await;
        let (text, is_error) = act(&s, &run, 0, "notice_fact", two()).await;
        assert!(!is_error, "{text}");
        let mo = s.token("mo").await;
        let id = s.k.read(|st| st.onboarding.noticed_of("mo").next().unwrap().id.clone());
        let (status, _) = s.post(&s.token("ana").await, &format!("/v1/memory/noticed/{id}/keep"), json!({})).await;
        assert_eq!(status, 404, "someone else kept mo's");
        let (status, kept) = s.post(&mo, &format!("/v1/memory/noticed/{id}/keep"), json!({})).await;
        assert_eq!(status, 200, "{kept}");
        let (status, _) = s.post(&mo, &format!("/v1/memory/noticed/{id}/keep"), json!({})).await;
        assert_eq!(status, 409);
        let (_, list) = s.get(&mo, "/v1/memory").await;
        assert_eq!(list["memory"].as_array().map(Vec::len), Some(1), "{list}");
        assert_eq!(list["memory"][0], kept["fact"], "Keep returns the fact as /v1/memory does");
        // Remembered, it is not proposed again.
        let (text, is_error) =
            act(&s, &run, 1, "notice_fact", noticing("mo reviews supplier quotes on monday mornings", &[("m1", "every Monday morning before 9"), ("e1", "Weekly: Monday 8:00")]))
                .await;
        assert!(is_error && text.contains("already remembered"), "{text}");
        // The person told Magnus the same after it was proposed: keeping it is
        // the fact they already have, not a second one.
        let lunch = "Mo takes lunch at noon with the buyers.";
        read(&s, &run, "read3", json!({ "messages": [{ "id": "m4", "body": "Lunch at noon as always, with the buyers" }, { "id": "m5", "body": "see you at lunch at noon" }] }))
            .await;
        let (text, is_error) = act(&s, &run, 2, "notice_fact", noticing(lunch, &[("m4", "Lunch at noon as always"), ("m5", "lunch at noon")])).await;
        assert!(!is_error, "{text}");
        let (_, told) = s.post(&mo, "/v1/memory", json!({ "fact": "mo takes lunch at noon with the buyers" })).await;
        let lunch_id = s.k.read(|st| st.onboarding.noticed_of("mo").find(|n| n.statement == lunch).unwrap().id.clone());
        let (status, kept) = s.post(&mo, &format!("/v1/memory/noticed/{lunch_id}/keep"), json!({})).await;
        assert_eq!(status, 200, "{kept}");
        assert_eq!(kept["fact"]["id"], told["id"], "Keep made a second fact of one the person has");
        let (_, list) = s.get(&mo, "/v1/memory").await;
        assert_eq!(list["memory"].as_array().map(Vec::len), Some(2), "{list}");
        s.done().await;
    });
}

/// Wrong keeps it from coming back from the same sources; other sources may
/// show it again. An open one is not proposed twice.
#[test]
fn wrong_prevents_re_proposal() {
    on_big_stacks(async {
        let s = boot().await;
        let run = discovery(&s).await;
        read_mail(&s, &run).await;
        let (_, is_error) = act(&s, &run, 0, "notice_fact", two()).await;
        assert!(!is_error);
        let (text, is_error) = act(&s, &run, 1, "notice_fact", two()).await;
        assert!(is_error && text.contains("already proposed"), "{text}");
        let mo = s.token("mo").await;
        let id = s.k.read(|st| st.onboarding.noticed_of("mo").next().unwrap().id.clone());
        let (status, body) = s.post(&mo, &format!("/v1/memory/noticed/{id}/wrong"), json!({})).await;
        assert_eq!((status, body), (200, json!({})));
        let (_, list) = s.get(&mo, "/v1/memory/noticed").await;
        assert_eq!(list, json!({ "noticed": [] }));
        let (text, is_error) = act(
            &s,
            &run,
            2,
            "notice_fact",
            noticing("mo reviews supplier quotes on monday mornings", &[("m2", "supplier quotes on Monday morning"), ("m1", "every Monday morning before 9")]),
        )
        .await;
        assert!(is_error && text.contains("said this was wrong"), "{text}");
        let (status, _) = s.post(&mo, &format!("/v1/memory/noticed/{id}/keep"), json!({})).await;
        assert_eq!(status, 409, "a wrong fact was kept after");
        let (text, is_error) = act(&s, &run, 3, "notice_fact", noticing(MONDAYS, &[("m1", "supplier quotes every Monday morning"), ("e1", "Weekly: Monday 8:00")])).await;
        assert!(!is_error, "a new source may show it again: {text}");
        let (_, list) = s.get(&mo, "/v1/memory").await;
        assert_eq!(list["memory"], json!([]), "Wrong wrote memory");
        s.done().await;
    });
}
