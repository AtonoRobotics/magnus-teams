//! Who reads what a run says, and every reader of it: loading the person's
//! memory, the memory pass, memory_write, memory_forget, memory_search, the
//! pictures an app made, the release gates and Auto Review's readers
//! (decisions/2026-12-04-one-audience-for-a-run.md).

use super::{Audience, MEMORY_NOT_HERE};
use crate::admin_app::tests::{server_with, Server};
use crate::app_jobs::Show;
use crate::boundary::{Action, Facts, Issuer};
use crate::events::Ev;
use crate::memory_index::{Filed, Filing, Teller};
use crate::shared::post_check::private_hold;
use crate::state::Status;
use crate::tools::{Label, Risk};
use crate::tools_core::tests::{act, idle_run};
use axum::Router;
use serde_json::json;

const PEANUTS: &str = "The person is allergic to peanuts.";
const POLLS: usize = 200;
const POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(50);
/// The pipeline's futures are deep: the server runs them on worker stacks
/// of this size (`cli.rs`), and so do the tests that call several tools.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

/// sam's workspace, with mo in it, and its first conversation.
async fn workspace(s: &Server) -> (String, String, String) {
    let sam = s.token("sam").await;
    let ws = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    let general = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    (ws, general, sam)
}

/// A clean fact mo told Magnus.
async fn peanuts(s: &Server) -> String {
    match s.k.file_fact(Filing { person: "mo", fact: PEANUTS, topic: None, teller: Teller::Person, answers_topic: false }).await.unwrap() {
        Filed::New(id) => id,
        other => panic!("{other:?}"),
    }
}

/// An idle run of mo's asked where `asked` records it was.
async fn asked_in(s: &Server, asked: Option<Ev>) -> String {
    let run = idle_run(s).await;
    let task = s.k.read(|st| st.runs[&run].task.clone());
    if let Some(ev) = asked {
        let ev = match ev {
            Ev::Shared(crate::shared::Change::Whisper { workspace, channel, thread, owner, history, .. }) => {
                Ev::Shared(crate::shared::Change::Whisper { workspace, channel, thread, task, owner, history })
            }
            Ev::Channel(crate::channels::Change::Asked { person, channel, workspace, chat, thread, .. }) => {
                Ev::Channel(crate::channels::Change::Asked { person, channel, task, workspace, chat, thread })
            }
            other => other,
        };
        s.k.emit("person:mo", ev).await.unwrap();
    }
    run
}

fn in_room(ws: &str, channel: &str) -> Option<Ev> {
    let w = crate::shared::Change::Whisper { workspace: ws.into(), channel: channel.into(), thread: None, task: String::new(), owner: "mo".into(), history: String::new() };
    Some(Ev::Shared(w))
}

fn in_thread() -> Option<Ev> {
    let c = crate::channels::Change::Asked {
        person: "mo".into(),
        channel: crate::channels::slack::CHANNEL.into(),
        task: String::new(),
        workspace: "T1".into(),
        chat: "C1".into(),
        thread: "100.1".into(),
    };
    Some(Ev::Channel(c))
}

fn run_of(s: &Server, run: &str) -> crate::state::Run {
    s.k.read(|st| st.runs[run].clone())
}

/// What `run` reads of mo's memory and may change of it, as each reader
/// says: loaded, given to the pass, searched, written, forgotten.
async fn memory_seen(s: &Server, run: &str, fact: &str) -> [bool; 5] {
    let r = run_of(s, run);
    let loaded = s.k.memory_section(&r).await.unwrap().contains("peanuts");
    let pass = s.k.exchange(&r).await.unwrap().is_some();
    let (found, _) = act(s, run, 1, "memory_search", json!({ "query": "peanuts" })).await;
    let searched = found.contains("peanuts");
    assert!(searched || found == MEMORY_NOT_HERE, "{found}");
    let (wrote, _) = act(s, run, 2, "memory_write", json!({ "fact": "The person likes tea." })).await;
    let (forgot, _) = act(s, run, 3, "memory_forget", json!({ "id": fact })).await;
    let closed = |t: &str| t == MEMORY_NOT_HERE;
    assert!(closed(&wrote) || wrote.starts_with("remembered"), "{wrote}");
    assert!(closed(&forgot) || forgot.starts_with("forgotten"), "{forgot}");
    [loaded, pass, searched, !closed(&wrote), !closed(&forgot)]
}

/// Each shape of audience, as each reader sees it: only a run that answers
/// its person alone reads or changes their memory or shows what an app
/// made; a room's readers are its members and a thread's everyone in the
/// channel.
#[test]
fn each_audience_as_each_reader_sees_it() {
    on_big_stacks(each_audience_as_each_reader_sees_it_at());
}

async fn each_audience_as_each_reader_sees_it_at() {
    let s = server_with("", |_| Router::new()).await;
    let (ws, general, _) = workspace(&s).await;
    peanuts(&s).await;

    let room = asked_in(&s, in_room(&ws, &general)).await;
    let thread = asked_in(&s, in_thread()).await;
    // A memory_forget leases its fact for its run, refused or not: each run
    // forgets a fact of its own.
    for (run, what) in [(&room, "a room"), (&thread, "a channel thread")] {
        let fact = s.k.file_fact(Filing { person: "mo", fact: &format!("The person once met {what}."), topic: None, teller: Teller::Person, answers_topic: false }).await.unwrap();
        let Filed::New(fact) = fact else { panic!("{fact:?}") };
        assert_eq!(memory_seen(&s, run, &fact).await, [false; 5], "{what} read or changed the person's memory");
        let a = Action { run: run.to_string(), call_id: "c9".into(), step_id: "s1.9".into(), tool: "make".into(), input: json!({}), issuer: Issuer::Model };
        let f = Facts {
            name: "make".into(),
            app: "Canva".into(),
            risk: Risk::ReversibleWrite,
            label: Label::PRINCIPAL,
            audience: crate::tools::Audience::Private,
            connector: None,
            remote: "make".into(),
            reaches_self: true,
        };
        let show = Show { read: "list".into(), input: Default::default(), items: "/items".into(), image: "/url".into(), name: "designs".into() };
        let shown = s.k.show_made(&a, &f, &show, "{}", None).await.unwrap_or_default();
        assert!(shown.contains("other people read it"), "{what} showed what the app made: {shown}");
    }
    assert_eq!(s.k.read(|st| st.audience(&room)), Audience::Room { workspace: ws.clone(), channel: general.clone() });
    assert_eq!(s.k.read(|st| st.audience(&room).readers(st, "mo")), ("room_members", vec!["sam".to_string()]));
    assert_eq!(s.k.read(|st| st.audience(&thread).readers(st, "mo")), ("channel_members", vec!["everyone in the Slack channel C1".to_string()]));

    let coffee = match s.k.file_fact(Filing { person: "mo", fact: "The person drinks coffee.", topic: None, teller: Teller::Person, answers_topic: false }).await.unwrap() {
        Filed::New(id) => id,
        other => panic!("{other:?}"),
    };
    let alone = asked_in(&s, None).await;
    assert!(s.k.read(|st| st.audience(&alone)).alone());
    assert_eq!(memory_seen(&s, &alone, &coffee).await, [true; 5], "the person's own run lost their memory");
    s.done().await;
}

/// @Magnus in a direct chat (a conversation with no project) loaded the
/// asker's facts and its memory pass filed the other person's words as
/// theirs: only a project's channel was checked.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_chat_ask_neither_loads_nor_files_memory() {
    let s = server_with("", |_| Router::new()).await;
    let (ws, _, _) = workspace(&s).await;
    peanuts(&s).await;
    let mo = s.token("mo").await;
    let dm = s.post(&mo, &format!("/v1/workspaces/{ws}/direct"), json!({ "people": ["sam"] })).await.1["id"].as_str().unwrap().to_string();
    let (st, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/channels/{dm}/messages"), json!({ "text": "I am off on Friday, what is left?", "agent": true })).await;
    assert_eq!(st, 200, "{v}");
    let task = v["task_id"].as_str().unwrap().to_string();
    let run = s.k.read(|st| st.tasks[&task].run_id.clone());
    for _ in 0..POLLS {
        if s.k.read(|st| st.runs[&run].status != Status::Running) {
            break;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    assert!(!s.k.read(|st| st.audience(&run)).alone(), "a direct chat is read by its other person");
    let r = run_of(&s, &run);
    assert_eq!(s.k.memory_section(&r).await.unwrap(), "", "the asker's facts were loaded where the other person reads");
    assert!(s.k.exchange(&r).await.unwrap().is_none(), "the memory pass would file the conversation into the asker's memory");
    s.done().await;
}

/// memory_search in a Slack mention returned a clean fact unmarked, so the
/// Slack gate, holding only private data, posted "allergic to peanuts" in a
/// lunch thread. It no longer reaches the person's memory there.
#[test]
fn memory_search_in_a_slack_mention_does_not_reach_the_thread() {
    on_big_stacks(memory_search_in_a_slack_mention_does_not_reach_the_thread_at());
}

async fn memory_search_in_a_slack_mention_does_not_reach_the_thread_at() {
    let s = server_with("", |_| Router::new()).await;
    peanuts(&s).await;
    let run = asked_in(&s, in_thread()).await;
    let (found, is_error) = act(&s, &run, 1, "memory_search", json!({ "query": "allergies" })).await;
    assert_eq!((found.as_str(), is_error), (MEMORY_NOT_HERE, true), "every memory tool refuses alike where others read");
    assert!(s.k.memory_hits(&run, "peanuts").await.unwrap().is_empty(), "the person's memory was searched in a Slack mention");
    let r = run_of(&s, &run);
    assert!(!r.private && !r.read_private, "{r:?}");
    s.done().await;
}

/// The private data a run holds, as each audience's gate weighs it: a
/// thread holds anything private, a room only after an outside read and not
/// for its own project's words, an outside agent after an outside read.
#[tokio::test(flavor = "multi_thread")]
async fn each_audience_weighs_private_data_by_its_own_rule() {
    let s = server_with("", |_| Router::new()).await;
    let run = run_of(&s, &idle_run(&s).await);
    let with = |outside: bool, read_private: bool| {
        let mut r = run.clone();
        (r.outside, r.read_private, r.private) = (outside, read_private, read_private);
        r
    };
    let room = Audience::Room { workspace: "w".into(), channel: "c".into() };
    let thread = Audience::Thread { app: "slack".into(), workspace: "T1".into(), chat: "C1".into(), thread: "1".into() };
    assert!(private_hold(&with(false, true), "x", Some(&thread)).is_some(), "a thread got the person's private data");
    assert!(private_hold(&with(false, false), "x", Some(&thread)).is_none());
    assert!(private_hold(&with(false, true), "x", Some(&room)).is_none(), "a room holds private data only after an outside read");
    assert!(private_hold(&with(true, true), "x", Some(&room)).is_some());
    assert!(private_hold(&with(true, true), "x", None).is_some(), "an outside agent got private data after an outside read");
    s.done().await;
}
