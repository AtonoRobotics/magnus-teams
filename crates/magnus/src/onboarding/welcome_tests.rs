//! The welcome and discovery, against a kernel booted on a fresh database:
//! one welcome conversation at the cold start and none after, none for an
//! app's first connection, its cards one state with For you, and one notice
//! when discovery has something to show.

use super::noticed_tests::{boot, discovery, idle, read_mail};
use super::{discovery_ids, DISCOVERY, DISCOVERY_NOTICE, STILL_READING, YOU_PAGE};
use crate::admin_app::tests::Server;
use crate::chat::derived;
use crate::events::Ev;
use crate::kernel::NewRun;
use crate::state::State;
use crate::tools_core::tests::{act, POLLS, POLL_EVERY};
use serde_json::{json, Value};

/// Wait until `f` holds of the state; fail when it never does.
async fn until(s: &Server, what: &str, f: impl Fn(&State) -> bool) {
    for _ in 0..POLLS {
        if s.k.read(&f) {
            return;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    panic!("never: {what}");
}

fn ended(st: &State, task: &str) -> bool {
    st.tasks.get(task).and_then(|t| st.runs.get(&t.run_id)).is_some_and(|r| r.status.terminal())
}

/// The welcome's thread as the person sees it.
async fn thread(s: &Server, person: &str) -> Vec<Value> {
    let thread = derived("thread", &format!("opener:{person}"));
    let entries = s.k.thread_entries(person, &thread).await.unwrap().expect("no welcome thread");
    entries.iter().map(crate::chat_thread::Entry::value).collect()
}

/// mo's welcome turn, opened at the cold start, idle.
async fn welcome(s: &Server) -> String {
    s.k.open_after_sign_in("mo");
    until(s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
    let run = s.k.read(|st| st.tasks[&st.onboarding.welcome("mo").unwrap().task].run_id.clone());
    idle(s, &run).await;
    run
}

/// The first sign-in opens the welcome, once; a later sign-in opens none,
/// and someone who already has work here gets none.
#[tokio::test(flavor = "multi_thread")]
async fn the_welcome_is_opened_once_and_only_at_the_cold_start() {
    let s = boot().await;
    s.k.create_run("person:ana", "ana", "take notes".into(), vec![], NewRun::default()).await.unwrap();
    s.k.open_after_sign_in("ana");
    s.k.open_after_sign_in("mo");
    until(&s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
    let w = s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap());
    assert_eq!(w.thread, derived("thread", "opener:mo"));
    let mo = s.token("mo").await;
    let (status, got) = s.get(&mo, "/v1/onboarding").await;
    assert_eq!(status, 200);
    assert_eq!(got["welcome_thread"], json!(w.thread));
    assert!(got["discovery"] == "running" || got["discovery"] == "done", "{got}");
    // The welcome turn ends (this server has no model, so the test ends it):
    // discovery starts, and ends.
    let run = s.k.read(|st| st.tasks[&w.task].run_id.clone());
    until(&s, "mo's welcome turn stopped", |st| st.runs[&run].status != crate::state::Status::Running).await;
    s.k.emit("kernel", Ev::Completed { run: run.clone(), summary: "Here is what I could take over.".into(), view: None, spoken: None }).await.unwrap();
    s.k.after_end(&run);
    until(&s, "mo's discovery ended", |st| ended(st, &discovery_ids("mo").0)).await;
    let (_, got) = s.get(&mo, "/v1/onboarding").await;
    assert_eq!(got, json!({ "welcome_thread": w.thread, "discovery": "done" }));
    s.k.open_after_sign_in("mo");
    s.k.open_after_sign_in("mo");
    tokio::time::sleep(POLL_EVERY * 10).await;
    let tasks: Vec<String> = s.k.read(|st| st.tasks.values().filter(|t| t.person == "mo").map(|t| t.task_id.clone()).collect());
    assert_eq!(tasks.len(), 2, "a later sign-in opened more: {tasks:?}");
    assert_eq!(s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap().task), w.task);
    let (_, got) = s.get(&s.token("ana").await, "/v1/onboarding").await;
    assert_eq!(got, json!({ "welcome_thread": null, "discovery": "none" }), "someone with work here was welcomed");
    assert!(s.k.read(|st| st.onboarding.welcome("ana").is_none()));
    s.done().await;
}

/// An app's first connection still leaves its ideas in Explore alone: no
/// conversation, no welcome.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_connect_opener_opens_no_conversation() {
    let s = boot().await;
    s.k.create_run("person:mo", "mo", "take notes".into(), vec![], NewRun::default()).await.unwrap();
    s.k.emit("person:mo", Ev::AppConnected { app: "mail".into(), person: "mo".into(), account: None }).await.unwrap();
    s.k.open_after_connect("mo", "mail");
    let task = derived("task", "opener:mo:app:mail");
    until(&s, "the app's opener started", |st| st.tasks.contains_key(&task)).await;
    let run = s.k.read(|st| st.tasks[&task].run_id.clone());
    assert_eq!(s.k.read(|st| crate::run::kind::RunKind::of(st, &run)), crate::run::kind::RunKind::Review, "the app's opener is in a conversation");
    assert!(s.k.thread_entries("mo", &derived("thread", "opener:mo:app:mail")).await.unwrap().is_none_or(|e| e.is_empty()));
    assert!(s.k.read(|st| st.onboarding.welcome("mo").is_none()));
    let (_, got) = s.get(&s.token("mo").await, "/v1/onboarding").await;
    assert_eq!(got, json!({ "welcome_thread": null, "discovery": "none" }));
    s.done().await;
}

/// When discovery ends having noticed something: one notice leading to the
/// You page, however often it is told; none for a discovery that noticed
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_discovery_notice_is_sent_once() {
    let s = boot().await;
    let notices = |s: &Server, person: &str| -> Vec<crate::state::Item> {
        s.k.read(|st| st.inbox.items().values().filter(|i| i.person == person && i.kind == "notice" && i.details["reason"] == DISCOVERY).cloned().collect())
    };
    let run = discovery(&s).await;
    read_mail(&s, &run).await;
    let input = json!({ "kind": "working_pattern", "statement": "Mo reviews supplier quotes on Monday mornings.", "sources": [
        { "handle": "m1", "quote": "supplier quotes every Monday morning" }, { "handle": "m2", "quote": "supplier quotes on Monday morning" } ] });
    // Ended (this server has no model), it has noticed nothing yet.
    until(&s, "mo's discovery stopped", |st| st.runs[&run].status != crate::state::Status::Running).await;
    if !s.k.read(|st| st.runs[&run].status.terminal()) {
        s.k.emit("kernel", Ev::Completed { run: run.clone(), summary: "Read the mail.".into(), view: None, spoken: None }).await.unwrap();
    }
    s.k.tell_discovery(&run).await.unwrap();
    assert!(notices(&s, "mo").is_empty(), "told when nothing was noticed");
    let (text, is_error) = act(&s, &run, 0, "notice_fact", input).await;
    assert!(!is_error, "{text}");
    s.k.tell_discovery(&run).await.unwrap();
    s.k.tell_discovery(&run).await.unwrap();
    let told = notices(&s, "mo");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].summary, DISCOVERY_NOTICE);
    assert_eq!(told[0].details["link"], YOU_PAGE);
    assert_eq!(told[0].details["noticed"], 1);
    assert!(told[0].details["notify_at"].is_string(), "no quiet hours on the notice");
    // ana's discovery noticed nothing.
    let o = NewRun { ids: Some(discovery_ids("ana")), ..Default::default() };
    let (_, ana) = s.k.create_run("review", "ana", crate::run::DISCOVERY_INSTRUCTION.into(), vec![], o).await.unwrap();
    until(&s, "ana's discovery ended", |st| st.runs[&ana].status.terminal()).await;
    s.k.tell_discovery(&ana).await.unwrap();
    assert!(notices(&s, "ana").is_empty(), "a discovery that noticed nothing was told");
    s.done().await;
}

/// The welcome's suggestions show as cards after its message, grouped,
/// and Not now and Decline on a card answer the one item For you lists.
/// The message ends saying Magnus reads on.
#[tokio::test(flavor = "multi_thread")]
async fn the_welcomes_cards_are_the_items_for_you_lists() {
    let s = boot().await;
    let run = welcome(&s).await;
    read_mail(&s, &run).await;
    let suggestion = |title: &str, timed: bool| {
        let mut v = json!({ "title": title, "goal": format!("{title} for Mo"), "permissions": ["Reads your mail"], "evidence": [{ "call": "read1", "shows": "supplier quotes every Monday" }] });
        if timed {
            v["daily_at"] = json!("08:00");
        }
        v
    };
    let (text, is_error) = act(&s, &run, 0, "suggest", suggestion("Sort the supplier quotes", true)).await;
    assert!(!is_error, "{text}");
    let (text, is_error) = act(&s, &run, 1, "suggest", suggestion("Answer the Q1 forwarder", false)).await;
    assert!(!is_error, "{text}");
    let items: Vec<crate::state::Item> = s.k.read(|st| {
        let mut v: Vec<_> = st.inbox.items().values().filter(|i| i.kind == "suggestion" && i.run.as_deref() == Some(run.as_str())).cloned().collect();
        v.sort_by_key(|i| i.created_at);
        v
    });
    assert_eq!(items.len(), 2, "the welcome's suggestions are not in For you");
    s.k.emit("kernel", Ev::Completed { run: run.clone(), summary: "Here is what I could take over.".into(), view: None, spoken: None }).await.unwrap();
    let entries = thread(&s, "mo").await;
    let answer = entries.iter().position(|e| e["kind"] == "answer").expect("no answer");
    assert!(entries[answer]["text"].as_str().unwrap().ends_with(STILL_READING), "{}", entries[answer]);
    let cards: Vec<&Value> = entries[answer..].iter().filter(|e| e["kind"] == "suggestion_card").collect();
    assert_eq!(cards.len(), 2, "{entries:?}");
    assert_eq!((cards[0]["item"].clone(), cards[0]["group"].clone(), cards[0]["state"].clone()), (json!(items[0].id), json!("keep_running"), json!("open")));
    assert_eq!((cards[1]["group"].clone(), cards[1]["state"].clone()), (json!("hand_off"), json!("open")));
    // Not now: it stays in For you, unanswered.
    let got = s.k.decide_card("mo", &items[0].id, "later", None, &json!({})).await.unwrap();
    assert!(got.is_ok(), "the card was not answered");
    assert!(s.k.read(|st| st.inbox.items()[&items[0].id].resolution.is_none()), "Not now answered the item");
    assert_eq!(thread(&s, "mo").await.iter().find(|e| e["item"] == json!(items[0].id)).unwrap()["state"], "later");
    // Decline: the item is answered, and the card says so.
    let got = s.k.decide_card("mo", &items[1].id, "decline", Some("not now"), &json!({})).await.unwrap();
    assert!(got.is_ok(), "the card was not answered");
    assert!(s.k.read(|st| st.inbox.items()[&items[1].id].resolution.is_some()), "Decline left the item open");
    assert_eq!(thread(&s, "mo").await.iter().find(|e| e["item"] == json!(items[1].id)).unwrap()["state"], "declined");
    // Someone else's card is not theirs to answer.
    let got = s.k.decide_card("ana", &items[0].id, "later", None, &json!({})).await.unwrap();
    assert!(got.is_err(), "ana answered mo's card");
    s.done().await;
}
