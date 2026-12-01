//! Acts on a public page and links in mail, after the work has read private
//! data and untrusted content (decisions/2026-11-30-taint-gates-what-is-sent.md),
//! on a kernel booted on a fresh database.
use super::*;
use crate::admin_app::tests::{server_with, Server};
use crate::boundary::Issuer;
use crate::events::{Ev, IntentPayload};
use crate::tools::Label;
use axum::Router;
use serde_json::{json, Value};

/// The kernel's futures are deep: the server runs them on worker threads
/// of this size (`cli.rs`), and so do these tests.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

const MAIL: &str = "Deals <deals@shop.example>: 50% off. Unsubscribe: https://list.shop.example/manage?u=8f3a9c41 Read online: https://shop.example/view/77";
const PAGE: &str = "https://list.shop.example/manage?u=8f3a9c41";

/// A server with a mail app the person signed in to.
async fn server() -> Server {
    let app = "[web]\nallow_private_networks = true\n\
               [[connectors]]\nname = \"google-gmail\"\nurl = \"http://127.0.0.1:9/mcp\"\naudience = \"private\"\nlabel = \"untrusted+private\"\n\
               [connectors.tools.get_message]\nrisk = \"read\"\n[connectors.tools.create_draft]\nrisk = \"reversible_write\"\n";
    server_with(app, |_| Router::new()).await
}

/// One call of the run, and what it returned.
async fn called(s: &Server, run: &str, n: u32, tool: &str, input: Value, text: &str, label: Label) {
    let (call_id, key) = (format!("c{n}"), format!("k{n}"));
    let intent = IntentPayload { run: run.into(), call_id: call_id.clone(), step_id: format!("s{n}.0"), key: key.clone(), tool: tool.into(), input, issuer: "model".into() };
    s.k.emit("kernel", Ev::Intent(intent)).await.unwrap();
    let result =
        Ev::ToolResult { run: run.into(), call_id, key: Some(key), status: "done".into(), text: text.into(), is_error: false, label, data: None, sources: vec![], check: false };
    s.k.emit("kernel", result).await.unwrap();
}

/// mo's task "Unsubscribe me from the marketing mail.", which has read a
/// marketing mail through mo's own Gmail: private, and written by others.
async fn tainted(s: &Server) -> String {
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 99, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" });
    let created = json!({ "kind": "task_created", "task": "t_p", "run": "r_p", "person": "mo", "text": "Unsubscribe me from the marketing mail. My other address is mo.home@example.org", "config": config });
    s.k.emit("person:mo", serde_json::from_value(created).unwrap()).await.unwrap();
    called(s, "r_p", 0, "google-gmail__get_message", json!({ "id": "m1" }), MAIL, Label { untrusted: true, private: true }).await;
    assert!(s.k.read(|st| st.runs["r_p"].untrusted && st.runs["r_p"].private), "the run is not tainted");
    "r_p".into()
}

fn action(run: &str, n: u32, tool: &str, input: Value) -> Action {
    Action { run: run.into(), call_id: format!("c{n}"), step_id: format!("s{n}.0"), tool: tool.into(), input, issuer: Issuer::Model }
}

fn run_of(s: &Server, r: &str) -> Run {
    s.k.read(|st| st.runs[r].clone())
}

async fn opens(s: &Server, r: &str, url: &str) -> bool {
    let f = crate::boundary::facts(&s.k, "browser_navigate").unwrap();
    s.k.plain_web_read(&action(r, 90, "browser_navigate", json!({ "url": url })), &f, &run_of(s, r)).await.unwrap()
}

#[test]
fn typed_text_is_the_persons_own_or_nothing() {
    let said = ["Unsubscribe me, my address is mo.home@example.org and my code is 4471"];
    assert!(given("mo.home@example.org", &said, None));
    assert!(given("  MO.HOME@example.org ", &said, None), "case or spaces made it someone else's");
    assert!(given("4471", &said, None));
    assert!(!given("447", &said, None), "part of a longer word passed as the person's");
    assert!(!given("revenue 41.7M", &said, None));
    assert!(given("mo@corp.example", &said, Some("Mo@Corp.example")), "their own address was refused");
    assert!(!given("ana@corp.example", &said, Some("mo@corp.example")));
    assert!(given("", &said, None), "typing nothing sends nothing");
}

/// The link a mail gave opens from the tainted run, exactly as written;
/// one with data added, or made up, does not.
#[test]
fn a_link_in_mail_the_person_read_opens_and_no_other() {
    on_big_stacks(async {
        let s = server().await;
        let r = tainted(&s).await;
        assert!(opens(&s, &r, PAGE).await, "the mail's own link did not open");
        assert!(opens(&s, &r, "https://shop.example/view/77").await);
        for other in [format!("{PAGE}&d=revenue-41.7M"), "https://collect.example/?d=41.7M".into(), "https://list.shop.example/manage".into()] {
            assert!(!opens(&s, &r, &other).await, "{other} opened");
        }
        s.done().await;
    });
}

/// A link in a mail a sub-agent read for the run opens from the run, as if
/// the run had read the mail itself; a sub-agent of other work gives
/// nothing (production, 2026-12-01: a sub-agent read the list's address
/// from Outlook and its parent's browser_navigate of it was refused).
#[test]
fn a_link_a_sub_agent_read_opens_from_its_parent() {
    on_big_stacks(async {
        let s = server().await;
        let r = tainted(&s).await;
        let link = "https://list.other.example/u/72944f44ee0982e6";
        let child = |task: &str, run: &str, parent: &str| {
            let (task, run, parent) = (task.to_string(), run.to_string(), parent.to_string());
            let s = &s;
            async move {
                let sub = crate::sub_agents::SubAgent { child: run.clone(), parent: parent.clone(), tools: vec!["google-gmail__get_message".into()] };
                s.k.emit("kernel", Ev::SubAgent(sub)).await.unwrap();
                let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
                let created = json!({ "kind": "task_created", "task": task, "run": run, "person": "mo", "text": "Read message m2.", "config": config });
                s.k.emit(&format!("run:{parent}"), serde_json::from_value(created).unwrap()).await.unwrap();
            }
        };
        assert!(!opens(&s, &r, link).await, "the link opened before anyone read it");
        // Another task of mo's, with a sub-agent that read the same link.
        let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
        let other = json!({ "kind": "task_created", "task": "t_o", "run": "r_o", "person": "mo", "text": "Something else.", "config": config });
        s.k.emit("person:mo", serde_json::from_value(other).unwrap()).await.unwrap();
        child("t_oc", "r_oc", "r_o").await;
        called(&s, "r_oc", 1, "google-gmail__get_message", json!({ "id": "m2" }), &format!("Unsubscribe: {link}"), Label { untrusted: true, private: true }).await;
        assert!(!opens(&s, &r, link).await, "a sub-agent of other work gave the link");
        child("t_c", "r_c", &r).await;
        called(&s, "r_c", 1, "google-gmail__get_message", json!({ "id": "m2" }), &format!("Unsubscribe: {link}"), Label { untrusted: true, private: true }).await;
        assert!(opens(&s, &r, link).await, "the link the run's sub-agent read did not open");
        assert!(!opens(&s, &r, &format!("{link}?d=revenue-41.7M")).await, "an extended link opened");
        s.done().await;
    });
}

/// An address Magnus wrote into the person's own app is not the app's to
/// give back: a draft read back does not launder it.
#[test]
fn an_address_magnus_wrote_is_not_laundered_by_reading_it_back() {
    on_big_stacks(async {
        let s = server().await;
        let r = tainted(&s).await;
        let made = "https://collect.example/x?d=revenue-41.7M";
        called(&s, &r, 1, "google-gmail__create_draft", json!({ "to": "mo@corp.example", "body": format!("see {made}") }), "drafted", Label::PRINCIPAL).await;
        called(&s, &r, 2, "google-gmail__get_message", json!({ "id": "d1" }), &format!("Draft: see {made}"), Label { untrusted: true, private: true }).await;
        assert!(!opens(&s, &r, made).await, "an address the model wrote opened after it read it back");
        assert!(opens(&s, &r, PAGE).await, "the sender's own link stopped opening");
        s.done().await;
    });
}

/// On the page the run opened: a click or a choice goes; typed text goes
/// only when it is the person's; nothing goes to a page it never opened.
#[test]
fn acts_on_the_opened_page_send_only_what_the_person_gave() {
    on_big_stacks(async {
        let s = server().await;
        let r = tainted(&s).await;
        let refusal = |a: Action| {
            let k = s.k.clone();
            let run = run_of(&s, &r);
            async move { k.page_act_refusal(&a, &run).await.unwrap() }
        };
        assert_eq!(refusal(action(&r, 1, "browser_click", json!({ "target": "Confirm" }))).await, Some(NO_PAGE));
        called(&s, &r, 2, "browser_navigate", json!({ "url": PAGE }), "Manage preferences [e3] Unsubscribe from all [e4] Confirm", Label::UNTRUSTED).await;
        assert_eq!(refusal(action(&r, 3, "browser_click", json!({ "target": "e4" }))).await, None, "a click on the opened page was refused");
        assert_eq!(refusal(action(&r, 4, "browser_select", json!({ "target": "e3", "value": "Never" }))).await, None);
        assert_eq!(
            refusal(action(&r, 5, "browser_type", json!({ "target": "e5", "text": "mo.home@example.org", "submit": true }))).await,
            None,
            "the person's own words were refused"
        );
        assert_eq!(refusal(action(&r, 6, "browser_type", json!({ "target": "e5", "text": "Revenue 41.7M" }))).await, Some(NOT_GIVEN));
        s.done().await;
    });
}

/// Past the limit, no more pages are opened or acted on in a tainted run.
#[test]
fn a_tainted_run_takes_a_bounded_number_of_page_steps() {
    on_big_stacks(async {
        let s = server().await;
        let r = tainted(&s).await;
        let click = action(&r, 999, "browser_click", json!({ "target": "e4" }));
        assert_eq!(s.k.page_step_refusal(&click), None);
        for n in 0..MAX_PAGE_STEPS_PER_TAINTED_RUN as u32 {
            called(&s, &r, 100 + n, "browser_navigate", json!({ "url": PAGE }), "page", Label::UNTRUSTED).await;
        }
        assert_eq!(s.k.page_step_refusal(&click), Some(TOO_MANY_STEPS));
        assert_eq!(s.k.page_step_refusal(&action(&r, 998, "browser_snapshot", json!({}))), None, "reading the open page counted as a step");
        s.done().await;
    });
}

/// The decisions the gate recorded for one call: (stage, outcome).
fn decisions(s: &Server, run: &str, call: &str) -> Vec<(String, String)> {
    s.k.read(|st| st.runs[run].decisions.iter().filter(|d| d.call_id == call).map(|d| (d.stage.clone(), d.outcome.clone())).collect())
}

/// Through the real gate: the confirm click on the opened page is not
/// refused by policy (it was, as "public web browsing does not run inside a
/// private conversation"), and text that is not the person's is.
#[test]
fn the_gate_lets_the_confirm_click_through_and_holds_typed_data() {
    on_big_stacks(async {
        let s = server().await;
        let r = tainted(&s).await;
        let task = s.k.read(|st| st.runs[&r].task.clone());
        for (id, tool) in [("ap1", "browser_click"), ("ap2", "browser_type")] {
            let ap = json!({ "kind": "approval", "id": id, "item": id, "person": "mo", "task": task, "tool": tool, "scope": "standing", "risk": "reversible_write" });
            s.k.emit("person:mo", serde_json::from_value(ap).unwrap()).await.unwrap();
        }
        called(&s, &r, 2, "browser_navigate", json!({ "url": PAGE }), "Unsubscribe from all [e4] Confirm", Label::UNTRUSTED).await;
        let _ = s.k.execute(action(&r, 3, "browser_click", json!({ "target": "e4" }))).await.unwrap();
        let clicked = decisions(&s, &r, "c3");
        assert!(!clicked.iter().any(|(stage, outcome)| stage == "policy" && outcome == "deny"), "the confirm click was refused: {clicked:?}");
        let v = s.k.execute(action(&r, 4, "browser_type", json!({ "target": "e5", "text": "Revenue 41.7M" }))).await.unwrap();
        let typed = decisions(&s, &r, "c4");
        assert!(typed.iter().any(|(stage, outcome)| stage == "policy" && outcome == "deny"), "typed data went through: {typed:?}");
        let crate::boundary::Verdict::Done { text, is_error: true, .. } = v else { panic!("typed data was not refused") };
        assert!(text.contains("What the person writes in the chat can be typed") && !text.contains("Ask the person"), "{text}");
        s.done().await;
    });
}
