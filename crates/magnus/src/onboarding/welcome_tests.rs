//! The welcome and discovery, against a kernel booted on a fresh database:
//! one welcome conversation at the cold start and none after, none for an
//! app's first connection, its cards one state with For you, and one notice
//! when discovery has something to show.

use super::noticed_tests::{boot, discovery, idle, read_mail};
use super::{discovery_ids, DISCOVERY, DISCOVERY_NOTICE, STILL_READING, YOU_PAGE};
use crate::admin_app::tests::Server;
use crate::chat::derived;
use crate::events::Ev;
use crate::state::State;
use crate::tools_core::tests::{act, POLLS, POLL_EVERY};
use serde_json::{json, Value};

/// The kernel's futures are deep: the server runs them on worker threads
/// of this size (`cli.rs`), and so do these tests.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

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

/// An app of `name` the person may use: one with no sign-in, as a test
/// server's apps are, so connected for everyone on it.
async fn app(s: &Server, name: &str) {
    let c = json!({ "name": name, "url": format!("https://{name}.example/mcp"), "audience": "internal", "label": "private", "tools": { "search": { "risk": "read" } } });
    s.k.emit("admin:root", serde_json::from_value(json!({ "kind": "connector_added", "connector": c })).unwrap()).await.unwrap();
}

/// mo connects `name` (an app of the server's) for the first time, or again.
async fn connect(s: &Server, name: &str) {
    s.k.emit("person:mo", Ev::AppConnected { app: name.into(), person: "mo".into(), account: None }).await.unwrap();
    s.k.open_after_connect("mo", name);
}

/// mo's welcome turn ends (this server has no model, so the test ends it).
async fn end_welcome_turn(s: &Server) {
    let run = s.k.read(|st| st.tasks[&st.onboarding.welcome("mo").unwrap().task].run_id.clone());
    until(s, "mo's welcome turn stopped", |st| st.runs[&run].status != crate::state::Status::Running).await;
    s.k.emit("kernel", Ev::Completed { run: run.clone(), summary: "Here is what I could take over.".into(), view: None, spoken: None }).await.unwrap();
    s.k.after_end(&run);
}

/// mo's discovery ends (this server has no model: it stops, and the test
/// ends it when it has not), and what follows its end runs.
async fn end_discovery(s: &Server) {
    let run = s.k.read(|st| st.tasks[&discovery_ids("mo").0].run_id.clone());
    until(s, "mo's discovery stopped", |st| st.runs[&run].status != crate::state::Status::Running).await;
    if !s.k.read(|st| st.runs[&run].status.terminal()) {
        s.k.emit("kernel", Ev::Completed { run: run.clone(), summary: "Read the apps.".into(), view: None, spoken: None }).await.unwrap();
    }
    s.k.onboarding_after_end(&run).await.unwrap();
}

/// Long enough for what a trigger spawned to have started, if it was going to.
async fn a_moment() {
    tokio::time::sleep(POLL_EVERY * 10).await;
}

/// mo's tasks.
fn tasks(s: &Server) -> Vec<String> {
    s.k.read(|st| st.tasks.values().filter(|t| t.person == "mo").map(|t| t.task_id.clone()).collect())
}

/// mo's welcome turn, opened by a sign-in with Gmail connected, idle.
async fn welcome(s: &Server) -> String {
    app(s, "google").await;
    s.k.open_after_sign_in("mo");
    until(s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
    let run = s.k.read(|st| st.tasks[&st.onboarding.welcome("mo").unwrap().task].run_id.clone());
    idle(s, &run).await;
    run
}

/// A cold start with nothing to read opens no welcome by itself, and an
/// app that is no mail or calendar leaves its ideas in Explore: no
/// conversation. Discovery reads it all the same.
#[test]
fn a_cold_start_with_nothing_connected_opens_no_welcome() {
    on_big_stacks(async {
        let s = boot().await;
        s.k.open_after_sign_in("mo");
        a_moment().await;
        assert!(s.k.read(|st| st.onboarding.welcome("mo").is_none()), "a sign-in with nothing connected opened the welcome");
        assert!(tasks(&s).is_empty());
        connect(&s, "mail").await;
        let task = derived("task", "opener:mo:app:mail");
        until(&s, "the app's opener started", |st| st.tasks.contains_key(&task)).await;
        let run = s.k.read(|st| st.tasks[&task].run_id.clone());
        assert!(s.k.read(|st| crate::run::kind::RunKind::of(st, &run)) == crate::run::kind::RunKind::Review, "the app's opener is in a conversation");
        assert!(s.k.thread_entries("mo", &derived("thread", "opener:mo:app:mail")).await.unwrap().is_none_or(|e| e.is_empty()));
        // Its background run is no work of hers: she is still at her cold start.
        assert!(s.k.read(|st| super::is_cold(st, "mo")));
        s.k.open_after_sign_in("mo");
        a_moment().await;
        assert!(s.k.read(|st| st.onboarding.welcome("mo").is_none()));
        until(&s, "mo's discovery started at the app's connection", |st| st.tasks.contains_key(&discovery_ids("mo").0)).await;
        let (_, got) = s.get(&s.token("mo").await, "/v1/onboarding").await;
        assert_eq!(got["welcome_thread"], json!(null));
        assert_ne!(got["discovery"], "none", "{got}");
        s.done().await;
    });
}

/// (a) A sign-in at the cold start with a mail app connected opens the
/// welcome, the "Main thread", once; a later sign-in opens none, and
/// someone who already has work here gets none.
#[test]
fn a_sign_in_with_mail_connected_opens_the_welcome_once() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "google").await;
        s.k.start(crate::start::Start::new("ana", "take notes", crate::start::Origin::Request { by: "ana".into() })).await.unwrap();
        s.k.open_after_sign_in("ana");
        s.k.open_after_sign_in("mo");
        until(&s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
        let w = s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap());
        assert_eq!(w.thread, derived("thread", "opener:mo"));
        assert!(w.reads, "the welcome did not know it had mail to read");
        let listed = s.k.threads("mo").await.unwrap();
        assert_eq!(listed.iter().map(|t| (t["thread"].clone(), t["title"].clone())).collect::<Vec<_>>(), vec![(json!(w.thread), json!(super::MAIN_THREAD))]);
        let mo = s.token("mo").await;
        let (status, got) = s.get(&mo, "/v1/onboarding").await;
        assert_eq!(status, 200);
        assert_eq!(got["welcome_thread"], json!(w.thread));
        assert_eq!(got["company_due"], json!(false));
        assert!(matches!(got["discovery"].as_str(), Some("running" | "done")), "{got}");
        // Discovery started with the sign-in, beside the welcome, and ends.
        until(&s, "mo's discovery started", |st| st.tasks.contains_key(&discovery_ids("mo").0)).await;
        end_welcome_turn(&s).await;
        until(&s, "mo's discovery ended", |st| ended(st, &discovery_ids("mo").0)).await;
        let (_, got) = s.get(&mo, "/v1/onboarding").await;
        assert_eq!(got, json!({ "welcome_thread": w.thread, "discovery": "done", "company_due": false }));
        s.k.open_after_sign_in("mo");
        s.k.open_after_sign_in("mo");
        a_moment().await;
        assert_eq!(tasks(&s).len(), 2, "a later sign-in opened more: {:?}", tasks(&s));
        assert_eq!(s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap().task), w.task);
        let (_, got) = s.get(&s.token("ana").await, "/v1/onboarding").await;
        // An admin, asked for the company's context while it is empty.
        assert_eq!(got, json!({ "welcome_thread": null, "discovery": "none", "company_due": true }), "someone with work here was welcomed");
        assert!(!s.k.read(|st| st.tasks.contains_key(&discovery_ids("ana").0)), "someone already at work here was read through at a sign-in");
        s.done().await;
    });
}

/// (b) The first connection of a mail app at the cold start opens the
/// welcome in place of its ideas in Explore, and starts discovery at once,
/// while the welcome turn still runs. A second mail app's first connection
/// opens no second welcome: its ideas go to Explore, and it gets a reading
/// of its own, discovery having read nothing of it. A reconnection starts
/// nothing.
#[test]
fn the_first_mail_connection_opens_the_welcome_and_a_second_does_not() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "google").await;
        app(&s, "microsoft").await;
        connect(&s, "google").await;
        until(&s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
        until(&s, "mo's discovery started at the connection", |st| st.tasks.contains_key(&discovery_ids("mo").0)).await;
        let welcome_ended = s.k.read(|st| ended(st, &st.onboarding.welcome("mo").unwrap().task));
        assert!(!welcome_ended, "discovery waited for the welcome turn to end");
        a_moment().await;
        assert!(!s.k.read(|st| st.tasks.contains_key(&derived("task", "opener:mo:app:google"))), "Gmail's ideas went to Explore too");
        let w = s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap());
        connect(&s, "microsoft").await;
        let outlook = derived("task", "opener:mo:app:microsoft");
        until(&s, "Outlook's opener started", |st| st.tasks.contains_key(&outlook)).await;
        // Outlook is read on its own once discovery, which may still run, ends.
        end_discovery(&s).await;
        let reading = super::readings::follow_up_ids("mo", "microsoft").0;
        until(&s, "Outlook's own reading started", |st| st.tasks.contains_key(&reading)).await;
        // Gmail connected again is no first connection.
        connect(&s, "google").await;
        a_moment().await;
        assert_eq!(s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap().task), w.task);
        assert_eq!(tasks(&s).len(), 4, "the welcome, discovery, Outlook's opener and its reading: {:?}", tasks(&s));
        assert_eq!(s.k.threads("mo").await.unwrap().len(), 1, "a second welcome was opened");
        s.done().await;
    });
}

/// (c) Finish setup opens the welcome with nothing connected, answering at
/// once; again, it opens no other.
#[test]
fn finish_setup_opens_the_welcome_with_nothing_connected() {
    on_big_stacks(async {
        let s = boot().await;
        let mo = s.token("mo").await;
        let (status, got) = s.post(&mo, "/v1/onboarding/start", json!({})).await;
        assert_eq!(status, 200, "{got}");
        assert!(got["welcome_thread"].is_null() || got["welcome_thread"] == json!(derived("thread", "opener:mo")), "{got}");
        assert_eq!(got["discovery"], "none", "{got}");
        until(&s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
        let w = s.k.read(|st| st.onboarding.welcome("mo").cloned().unwrap());
        assert!(!w.reads);
        let (_, got) = s.post(&mo, "/v1/onboarding/start", json!({})).await;
        assert_eq!(got, json!({ "welcome_thread": w.thread, "discovery": "none", "company_due": false }), "nothing to read, so no discovery is under way");
        a_moment().await;
        assert_eq!(tasks(&s), vec![w.task.clone()], "Finish setup again opened more");
        s.done().await;
    });
}

/// Discovery waits for an app it can read: a welcome opened with none
/// says nothing of reading on, and its end starts nothing; an app with no
/// tool that reads starts nothing either. The first calendar connection
/// starts discovery, and leaves its own ideas in Explore, the welcome
/// being open.
#[test]
fn discovery_waits_for_an_app_it_can_read() {
    on_big_stacks(async {
        let s = boot().await;
        s.post(&s.token("mo").await, "/v1/onboarding/start", json!({})).await;
        until(&s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
        end_welcome_turn(&s).await;
        a_moment().await;
        assert!(!s.k.read(|st| st.tasks.contains_key(&discovery_ids("mo").0)), "discovery started with nothing to read");
        let entries = thread(&s, "mo").await;
        let answer = entries.iter().find(|e| e["kind"] == "answer").expect("no answer");
        assert!(!answer["text"].as_str().unwrap().contains(STILL_READING), "it says it reads mail it has not got: {answer}");
        // An app that only writes is nothing for discovery to read.
        let c = json!({ "name": "poster", "url": "https://poster.example/mcp", "audience": "internal", "label": "private", "tools": { "post": { "risk": "reversible_write" } } });
        s.k.emit("admin:root", serde_json::from_value(json!({ "kind": "connector_added", "connector": c })).unwrap()).await.unwrap();
        connect(&s, "poster").await;
        a_moment().await;
        assert!(!s.k.read(|st| st.tasks.contains_key(&discovery_ids("mo").0)));
        app(&s, "google").await;
        connect(&s, "google").await;
        until(&s, "mo's discovery ended", |st| ended(st, &discovery_ids("mo").0)).await;
        until(&s, "the calendar's opener started", |st| st.tasks.contains_key(&derived("task", "opener:mo:app:google"))).await;
        assert_eq!(s.k.threads("mo").await.unwrap().len(), 1);
        s.done().await;
    });
}
/// The same with Microsoft: Outlook Calendar's first connection at the
/// cold start opens the welcome and starts discovery at once; a sign-in
/// after starts no second one.
#[test]
fn the_first_outlook_calendar_connection_starts_discovery_at_once() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "microsoft").await;
        connect(&s, "microsoft").await;
        until(&s, "mo's discovery started at the connection", |st| st.tasks.contains_key(&discovery_ids("mo").0)).await;
        until(&s, "mo's welcome opened", |st| st.onboarding.welcome("mo").is_some()).await;
        s.k.open_after_sign_in("mo");
        a_moment().await;
        assert_eq!(tasks(&s).len(), 2, "the welcome and one discovery: {:?}", tasks(&s));
        s.done().await;
    });
}

/// When discovery ends having noticed something: one notice leading to the
/// You page, however often it is told; none for a discovery that noticed
/// nothing.
#[test]
fn the_discovery_notice_is_sent_once() {
    on_big_stacks(async {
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
        let o = crate::start::Given { ids: Some(discovery_ids("ana")), ..Default::default() };
        let (_, ana) = s.k.start(crate::start::Start::new("ana", crate::run::DISCOVERY_INSTRUCTION, crate::start::Origin::Background).given(o)).await.unwrap();
        until(&s, "ana's discovery ended", |st| st.runs[&ana].status.terminal()).await;
        s.k.tell_discovery(&ana).await.unwrap();
        assert!(notices(&s, "ana").is_empty(), "a discovery that noticed nothing was told");
        s.done().await;
    });
}

/// The welcome's suggestions show as cards after its message, grouped,
/// and Not now and Decline on a card answer the one item For you lists.
/// The message ends saying Magnus reads on.
#[test]
fn the_welcomes_cards_are_the_items_for_you_lists() {
    on_big_stacks(async {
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
    });
}
