//! Which of a person's accounts on an app a call acts through, and what
//! goes with that account and no other: its token, the access the app asks
//! of it, the tools listed through it, and its push subscriptions.

use super::{AccountRef, AccountSlot, SignInOwner};
use crate::admin_app::tests::{server_with, Server};
use crate::apps::{AppTool, CallError, CallOutput};
use crate::boundary::{Action, Issuer, Verdict};
use crate::transport::fake::Fake;
use crate::transport::Kind;
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;

fn token(access: &str, lapsed: bool) -> String {
    json!({
        "access_token": access,
        "refresh_token": format!("ref-{access}"),
        "client": { "token_endpoint": "https://auth.example/token", "client_id": "cid", "resource": "" },
        "connected_at": 1_764_400_000_i64,
        "account": format!("{access}@example.com"),
        "lapsed": lapsed,
        "wants": []
    })
    .to_string()
}

fn slot(owner: &str, name: &str) -> AccountRef {
    AccountRef::new(SignInOwner::Person(owner.into()), AccountSlot::parse(name))
}

/// A server with a `mail` app people sign in to, answered by a fake.
async fn mail() -> (Server, Arc<Fake>) {
    let fake = Fake {
        tools: vec![AppTool { name: "list_inbox".into(), description: "Read inbox.".into(), input_schema: json!({ "type": "object" }), annotations: json!({}) }],
        ..Fake::new(Kind::McpHttp)
    };
    let (url, fake) = fake.install();
    let cfg = format!(
        "[[connectors]]\nname = \"mail\"\nurl = \"{url}\"\naudience = \"public\"\nlabel = \"untrusted+private\"\ncredential = \"connector_mail\"\nauth = \"oauth\"\n\
         [connectors.tools.list_inbox]\nrisk = \"read\"\n"
    );
    (server_with(&cfg, |_| Router::new()).await, fake)
}

fn signed_in(s: &Server, account: &AccountRef, lapsed: bool) {
    let access = account.slot_name().to_string();
    s.k.connecting.store.replace(&s.k.vault, &account.name("mail"), &token(&access, lapsed)).unwrap();
}

const RUN_CONFIG: &str = r#"{ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" }"#;

/// A run of Mo's, started by `actor`.
async fn run(s: &Server, actor: &str, id: &str) {
    let config: Value = serde_json::from_str(RUN_CONFIG).unwrap();
    let ev = serde_json::from_value(json!({ "kind": "task_created", "task": format!("t_{id}"), "run": id, "person": "mo", "config": config })).unwrap();
    s.k.emit(actor, ev).await.unwrap();
}

/// A routine of Mo's kept to `allowed`, and its run `id`.
async fn routine(s: &Server, allowed: Value, id: &str) {
    let mo = s.token("mo").await;
    let (st, created) = s.post(&mo, "/v1/schedules", json!({ "text": "Read the inbox", "daily_at": "08:30", "allowed_accounts": allowed })).await;
    assert_eq!(st, 201, "{created}");
    let sched = created["id"].as_str().unwrap().to_string();
    run(s, &format!("schedule:{sched}"), id).await;
    s.k.emit("kernel", crate::events::Ev::ScheduleFired { id: sched, task: format!("t_{id}") }).await.unwrap();
}

async fn list_inbox(s: &Server, run: &str, call: &str, input: Value) -> Verdict {
    let a = Action { run: run.into(), call_id: call.into(), step_id: call.into(), tool: "mail__list_inbox".into(), input, issuer: Issuer::Model };
    s.k.execute(a).await.unwrap()
}

fn answers(fake: &Fake, n: usize) {
    for _ in 0..n {
        fake.answers.lock().unwrap().push_back(Ok(CallOutput { text: "ok".into(), structured: None, is_error: false }));
    }
}

/// A routine kept to Mo's primary account, with no primary signed in,
/// sends nothing: before, the call fell back to her `client` slot.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_kept_to_the_primary_never_acts_through_another_account() {
    let (s, fake) = mail().await;
    signed_in(&s, &slot("mo", "client"), false);
    routine(&s, json!(["mail:primary"]), "r_primary").await;
    answers(&fake, 1);
    let v = list_inbox(&s, "r_primary", "c1", json!({})).await;
    assert!(matches!(v, Verdict::Done { is_error: true, .. }), "{v:?}");
    assert!(fake.sent().is_empty(), "the call went out through another account: {:?}", fake.sent().iter().map(|x| x.person.clone()).collect::<Vec<_>>());
    s.done().await;
}

/// With no primary, a call that names no account acts through the only
/// one there is; with several, it acts through none until it names one.
#[tokio::test(flavor = "multi_thread")]
async fn with_no_primary_a_call_acts_only_through_an_account_it_can_tell() {
    let (s, fake) = mail().await;
    signed_in(&s, &slot("mo", "work"), false);
    run(&s, "person:mo", "r1").await;
    answers(&fake, 2);
    assert!(matches!(list_inbox(&s, "r1", "c1", json!({})).await, Verdict::Done { is_error: false, .. }));
    assert_eq!(fake.sent().last().map(|x| x.person.clone()).as_deref(), Some("mo__work"));

    signed_in(&s, &slot("mo", "client"), false);
    let Verdict::Done { text, is_error: true, .. } = list_inbox(&s, "r1", "c2", json!({})).await else { panic!("a call naming no account went out") };
    assert!(text.contains("client, work") && text.contains("account_slot"), "{text}");
    assert_eq!(fake.sent().len(), 1);

    assert!(matches!(list_inbox(&s, "r1", "c3", json!({ "account_slot": "client" })).await, Verdict::Done { is_error: false, .. }));
    assert_eq!(fake.sent().last().map(|x| x.person.clone()).as_deref(), Some("mo__client"));
    s.done().await;
}

/// More access an app asks for on a call through `work` is asked of
/// `work`'s sign-in, not of the primary's.
#[tokio::test(flavor = "multi_thread")]
async fn more_access_is_asked_of_the_account_the_call_went_through() {
    let (s, fake) = mail().await;
    let (primary, work) = (AccountRef::primary("mo"), slot("mo", "work"));
    signed_in(&s, &primary, false);
    signed_in(&s, &work, false);
    run(&s, "person:mo", "r1").await;
    fake.answers.lock().unwrap().push_back(Err(CallError::NeedsScope(vec!["mail.write".into()])));
    list_inbox(&s, "r1", "c1", json!({ "account_slot": "work" })).await;
    let c = s.k.connector("mail").unwrap();
    assert_eq!(s.k.wanted_scopes(&c, &work), vec!["mail.write".to_string()]);
    assert!(s.k.wanted_scopes(&c, &primary).is_empty(), "the primary was asked for access the work account needs");
    s.done().await;
}

/// A primary the app refused hides nothing: the app's tools are listed
/// through Mo's `work` account, which it still accepts.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_primary_does_not_hide_a_working_accounts_tools() {
    let (s, _fake) = mail().await;
    signed_in(&s, &AccountRef::primary("mo"), true);
    signed_in(&s, &slot("mo", "work"), false);
    run(&s, "person:mo", "r1").await;
    let r = s.k.read(|st| st.runs.get("r1").cloned()).unwrap();
    let tools = s.k.tool_catalog(&r, true).await;
    assert!(tools.iter().any(|t| t.name == "mail__list_inbox"), "{:?}", tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>());
    s.done().await;
}

/// Mo's push subscriptions are made through her primary account: ending
/// her `work` slot leaves them standing.
#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_a_slot_leaves_the_primarys_push_subscriptions() {
    let s = server_with("", |_| Router::new()).await;
    let (primary, work) = (AccountRef::primary("mo"), slot("mo", "work"));
    for a in [&primary, &work] {
        s.k.connecting.store.replace(&s.k.vault, &a.name("microsoft"), &token(a.slot_name(), false)).unwrap();
    }
    let sub = crate::push_subs::provider::Sub { id: "s1".into(), resource: None, expires: chrono::Utc::now() + chrono::Duration::days(2), base: "https://magnus.example".into() };
    let at = chrono::Utc::now();
    let made = crate::push::Change::Subscribed { person: "mo".into(), app: "microsoft".into(), channel: Some("mail".into()), sub, at };
    s.k.emit("kernel", crate::events::Ev::Push(made)).await.unwrap();
    assert!(s.k.disconnect("microsoft", &work, "person:mo").await.unwrap().is_some());
    assert!(s.k.read(|st| st.push.sub("mo", "microsoft", Some("mail"))).is_some(), "the primary's subscription was torn down");
    assert!(s.k.connecting.store.get(&s.k.vault, &primary.name("microsoft")).unwrap().is_some());
    s.done().await;
}
