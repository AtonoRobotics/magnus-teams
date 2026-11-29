//! Telegram against a stand-in for the Bot API served here, and a kernel
//! booted on a fresh database: linking with a valid, expired or used link,
//! an unlinked sender refused, a message run as the person's own with the
//! answer sent back, a button press deciding an ask once, and quiet hours
//! holding an ask.

use super::inbound::{LINKED, LINK_USED, NOT_LINKED};
use super::{Telegram, CHANNEL, TOKEN_SECRET};
use crate::admin_app::tests::{server_with, Server};
use crate::channels::deliver::{self, Seen};
use crate::channels::Holder;
use crate::events::Ev;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use magnus_adapter_proto::{self as proto, ErrorClass, Event, Request, Usage};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The kernel's futures are deep: the server runs them on worker threads
/// of this size (`cli.rs`), and so do these tests.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

const TOKEN: &str = "123456:test-token";
const NO_WAIT: Duration = Duration::from_secs(0);
const EMPTY_POLL_MS: Duration = Duration::from_millis(20);
pub(crate) const WAIT_TICK: Duration = Duration::from_millis(50);
pub(crate) const WAIT_TICKS: u32 = 400;
const SOCKET_TICK: Duration = Duration::from_millis(10);
/// What the stand-in model answers a chat turn with.
pub(crate) const ANSWER: &str = "Here is your plan for Lisbon.";

/// The stand-in Bot API: updates queued for the bot, and every call it got.
#[derive(Clone, Default)]
struct Fake {
    updates: Arc<Mutex<VecDeque<Value>>>,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    next_message: Arc<Mutex<i64>>,
    next_update: Arc<Mutex<i64>>,
}

impl Fake {
    fn queue(&self, mut u: Value) {
        let mut n = self.next_update.lock().unwrap();
        *n += 1;
        u["update_id"] = json!(*n);
        self.updates.lock().unwrap().push_back(u);
    }

    fn calls(&self, method: &str) -> Vec<Value> {
        self.calls.lock().unwrap().iter().filter(|(m, _)| m == method).map(|(_, b)| b.clone()).collect()
    }

    fn texts_to(&self, chat: i64) -> Vec<String> {
        self.calls("sendMessage")
            .iter()
            .filter(|b| b["chat_id"].as_str().and_then(|c| c.parse::<i64>().ok()) == Some(chat))
            .map(|b| b["text"].as_str().unwrap_or_default().to_string())
            .collect()
    }
}

async fn bot_call(State(f): State<Fake>, Path((bot, method)): Path<(String, String)>, Json(body): Json<Value>) -> Json<Value> {
    if bot != format!("bot{TOKEN}") {
        return Json(json!({ "ok": false, "description": "Unauthorized" }));
    }
    f.calls.lock().unwrap().push((method.clone(), body.clone()));
    Json(match method.as_str() {
        "getUpdates" => {
            let from = body["offset"].as_i64().unwrap_or(0);
            let got: Vec<Value> = f.updates.lock().unwrap().drain(..).filter(|u| u["update_id"].as_i64().unwrap_or(0) >= from).collect();
            if got.is_empty() {
                tokio::time::sleep(EMPTY_POLL_MS).await;
            }
            json!({ "ok": true, "result": got })
        }
        "sendMessage" => {
            let mut n = f.next_message.lock().unwrap();
            *n += 1;
            json!({ "ok": true, "result": { "message_id": *n, "chat": { "id": 0, "type": "private" } } })
        }
        "getFile" => json!({ "ok": true, "result": { "file_id": body["file_id"], "file_path": "photos/p1.jpg", "file_size": 4 } }),
        _ => json!({ "ok": true, "result": true }),
    })
}

async fn file(Path((bot, _path)): Path<(String, String)>) -> Vec<u8> {
    if bot != format!("bot{TOKEN}") {
        return vec![];
    }
    b"\xff\xd8\xff\xd9".to_vec()
}

/// The stand-in Bot API on a loopback port, and its address.
async fn fake_telegram() -> (Fake, String) {
    let f = Fake::default();
    let app = Router::new().route("/{bot}/{method}", post(bot_call)).route("/file/{bot}/{*path}", get(file)).with_state(f.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    (f, base)
}

/// A server with Telegram on, pointed at the stand-in, its token in the vault.
async fn server() -> (Server, Fake, Telegram) {
    let (f, base) = fake_telegram().await;
    let s = server_with(&format!("[telegram]\nenabled = true\nbot_username = \"magnus_test_bot\"\napi_url = \"{base}\"\n"), |_| Router::new()).await;
    s.k.vault.put(TOKEN_SECRET, TOKEN).unwrap();
    let tg = Telegram::now(&s.k).unwrap().expect("telegram is on and has its token");
    (s, f, tg)
}

fn message(from: i64, text: &str) -> Value {
    json!({ "message": { "message_id": 1, "from": { "id": from, "is_bot": false, "first_name": "Mo", "username": "mo_tg" }, "chat": { "id": from, "type": "private" }, "text": text } })
}

/// Mo's link from the app, opened by Telegram account `from`.
async fn link(s: &Server, f: &Fake, tg: &Telegram, from: i64) {
    let mo = s.token("mo").await;
    let (st, v) = s.post(&mo, "/v1/channels/telegram/link", json!({})).await;
    assert_eq!(st, 200, "{v}");
    let url = v["url"].as_str().unwrap();
    let token = url.strip_prefix("https://t.me/magnus_test_bot?start=").expect("a t.me link to the bot");
    f.queue(message(from, &format!("/start {token}")));
    tg.poll_once(&s.k, NO_WAIT).await.unwrap();
}

#[test]
fn a_link_binds_once_and_an_expired_or_used_one_does_not() {
    on_big_stacks(async {
        let (s, f, tg) = server().await;
        let mo = s.token("mo").await;
        let (_, v) = s.get(&mo, "/v1/channels").await;
        let slack = json!({ "id": "slack", "configured": false, "available": false, "linked": false });
        assert_eq!(v, json!({ "channels": [{ "id": "telegram", "configured": true, "available": true, "linked": false }, slack] }));
        link(&s, &f, &tg, 42).await;
        assert_eq!(f.texts_to(42).last().map(String::as_str), Some(LINKED));
        assert_eq!(s.k.read(|st| st.channels.bound(CHANNEL, "42").map(|b| b.person.clone())), Some("mo".into()));
        let (_, v) = s.get(&mo, "/v1/channels").await;
        assert_eq!(v["channels"][0]["linked"], true);
        assert_eq!(v["channels"][0]["account"], "@mo_tg");

        // The same link again, from another account: used.
        let token = s.k.channel_links.make(Holder::Person("mo".into()), CHANNEL, Utc::now());
        f.queue(message(43, &format!("/start {token}")));
        f.queue(message(44, &format!("/start {token}")));
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        assert_eq!(f.texts_to(44).last().map(String::as_str), Some(LINK_USED));
        assert!(s.k.read(|st| st.channels.bound(CHANNEL, "44").is_none()));
        // 43 took it: mo's account is 43 now, and 42 is no one's.
        assert_eq!(s.k.read(|st| st.channels.binding_of("mo", CHANNEL).map(|b| b.account.clone())), Some("43".into()));
        assert!(s.k.read(|st| st.channels.bound(CHANNEL, "42").is_none()));

        // An expired link.
        let old = s.k.channel_links.make(Holder::Person("ana".into()), CHANNEL, Utc::now() - chrono::Duration::minutes(crate::channels::LINK_TOKEN_MINUTES + 1));
        f.queue(message(45, &format!("/start {old}")));
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        assert_eq!(f.texts_to(45).last().map(String::as_str), Some(LINK_USED));
        assert!(s.k.read(|st| st.channels.binding_of("ana", CHANNEL).is_none()));

        // Unlinked from the app; /stop from an unlinked account says so.
        let (st, _) = s.call(&mo, reqwest::Method::DELETE, "/v1/channels/telegram", None).await;
        assert_eq!(st, 200);
        assert!(s.k.read(|st| st.channels.binding_of("mo", CHANNEL).is_none()));
        f.queue(message(43, "/stop"));
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        assert_eq!(f.texts_to(43).last().map(String::as_str), Some(NOT_LINKED));
        s.done().await;
    });
}

#[test]
fn an_unlinked_sender_gets_one_reply_and_nothing_runs() {
    on_big_stacks(async {
        let (s, f, tg) = server().await;
        let tasks = s.k.read(|st| st.tasks.len());
        f.queue(message(99, "Send my invoices to everyone"));
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        assert_eq!(f.texts_to(99), vec![NOT_LINKED.to_string()]);
        assert_eq!(s.k.read(|st| st.tasks.len()), tasks, "an unlinked sender started work");
        // The update is taken: it is not handled again.
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        assert_eq!(f.texts_to(99).len(), 1);
        s.done().await;
    });
}

async fn answer(req: Request, mut sink: proto::Sink) -> anyhow::Result<()> {
    match req {
        Request::Quote { .. } => sink.send(&Event::Quote { input_usd: 0.0, output_usd: 0.0 }).await,
        Request::EstimatePrompt(_) => sink.send(&Event::PromptSize { input_tokens: 10 }).await,
        Request::Complete(p) => {
            sink.send(&Event::Usage(Usage { input_tokens: 10, output_tokens: 10, cache_read_tokens: 0, cache_write_tokens: 0, cost_usd: 0.0 })).await?;
            let tool = p.tools.first().map(|t| t.name.clone()).unwrap_or_default();
            match tool.as_str() {
                "classify" => sink.send(&Event::ToolCall { id: "c1".into(), name: tool, input: json!({ "sensitive": false, "finding": "" }) }).await?,
                "review" | "monitor" => sink.send(&Event::ToolCall { id: "c1".into(), name: tool, input: json!({ "decision": "allow", "reason": "fine" }) }).await?,
                "screen" => sink.send(&Event::ToolCall { id: "c1".into(), name: tool, input: json!({ "injection": false, "finding": "" }) }).await?,
                _ => sink.send(&Event::Text { text: ANSWER.into() }).await?,
            }
            sink.send(&Event::ServedModel { id: p.model }).await?;
            sink.send(&Event::Done { stop: "end".into() }).await
        }
        _ => sink.error(ErrorClass::InvalidRequest, "not served here").await,
    }
}

/// The server's model (`a`), served here.
pub(crate) async fn serve_model(s: &Server) {
    let socket = std::env::temp_dir().join(format!("tg-{}.sock", crate::kernel::new_id("a")));
    let path = socket.clone();
    tokio::spawn(async move { proto::serve(&path, answer).await });
    while !socket.exists() {
        tokio::time::sleep(SOCKET_TICK).await;
    }
    s.k.adapters.install_served("a", socket).await;
}

#[test]
fn a_message_runs_as_the_person_and_the_answer_goes_back() {
    on_big_stacks(async {
        let (s, f, tg) = server().await;
        serve_model(&s).await;
        link(&s, &f, &tg, 42).await;
        f.queue(message(42, "Plan my trip to Lisbon"));
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        let thread = s.k.read(|st| st.channels.thread_of("mo", CHANNEL).map(String::from)).expect("mo's Telegram conversation");
        let (task, run) = s.k.read(|st| {
            let t = st.tasks.values().find(|t| t.person == "mo" && t.chat.as_ref().is_some_and(|c| c.thread == thread && c.turn)).expect("a chat turn in it");
            (t.task_id.clone(), t.run_id.clone())
        });
        // The person's own words, written as them.
        let mo = s.token("mo").await;
        let (_, v) = s.get(&mo, &format!("/v1/chat/{thread}")).await;
        assert!(v.to_string().contains("Plan my trip to Lisbon"), "{v}");
        let (_, threads) = s.get(&mo, "/v1/chat").await;
        assert!(threads["threads"].as_array().unwrap().iter().any(|t| t["thread"] == thread && t["title"] == "Telegram"), "{threads}");
        let mut ended = false;
        for _ in 0..WAIT_TICKS {
            if s.k.read(|st| st.runs.get(&run).is_some_and(|r| r.status.terminal())) {
                ended = true;
                break;
            }
            tokio::time::sleep(WAIT_TICK).await;
        }
        let status = s.k.read(|st| st.runs.get(&run).map(|r| (r.status, r.summary.clone())));
        assert!(ended, "the turn {task} did not end: {status:?}");
        assert_eq!(status.as_ref().map(|s| s.0), Some(crate::state::Status::Completed), "{status:?}");
        let mut seen = Seen::default();
        deliver::sweep(&s.k, &tg, &mut seen, Utc::now()).await;
        assert!(f.texts_to(42).iter().any(|t| t.contains(ANSWER)), "{:?}", f.texts_to(42));
        // Sent once.
        let sent = f.texts_to(42).len();
        deliver::sweep(&s.k, &tg, &mut Seen::default(), Utc::now()).await;
        assert_eq!(f.texts_to(42).len(), sent, "the answer went out twice");

        // A photo becomes the person's file, attached to the next turn.
        let photo = json!({ "message": { "message_id": 2, "from": { "id": 42, "is_bot": false, "first_name": "Mo" }, "chat": { "id": 42, "type": "private" }, "caption": "The receipt", "photo": [{ "file_id": "p-small", "file_size": 2 }, { "file_id": "p-big", "file_size": 4 }] } });
        f.queue(photo);
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        assert!(f.calls("getFile").iter().any(|b| b["file_id"] == "p-big"), "the largest size is fetched");
        assert!(s.k.read(|st| st.library.files().values().any(|x| x.person == "mo" && x.name == "photo.jpg")), "the photo is mo's file");
        s.done().await;
    });
}

/// Noon today in UTC: outside the default quiet hours (22:00 to 07:00),
/// whenever the test runs.
pub(crate) fn midday() -> chrono::DateTime<Utc> {
    Utc::now().date_naive().and_hms_opt(12, 0, 0).unwrap().and_utc()
}

/// An approval waiting on mo, on a run of theirs; mo keeps UTC hours, so
/// it is due at `midday()`.
pub(crate) async fn approval(s: &Server, item: &str) {
    let mo = s.token("mo").await;
    let prefs = s.get(&mo, "/v1/preferences").await.1;
    if prefs["timezone"] != "UTC" {
        let (st, v) = s.call(&mo, reqwest::Method::PUT, "/v1/preferences", Some(json!({ "timezone": "UTC" }))).await;
        assert_eq!(st, 200, "{v}");
    }
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 1, "max_actions": 1, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
    let created = json!({ "kind": "task_created", "task": format!("t-{item}"), "run": format!("r-{item}"), "person": "mo", "text": "Send the invoice", "config": config });
    s.k.emit("person:mo", serde_json::from_value(created).unwrap()).await.unwrap();
    let ev = Ev::Item {
        id: item.into(),
        item_kind: "approval".into(),
        task: Some(format!("t-{item}")),
        run: Some(format!("r-{item}")),
        person: "mo".into(),
        summary: "Send the invoice to ana@example.com".into(),
        details: json!({ "call_id": "c1", "tool": "mail__send", "risk": "irreversible" }),
    };
    s.k.emit("kernel", ev).await.unwrap();
}

fn press(from: i64, data: &str, message: i64) -> Value {
    json!({ "callback_query": { "id": format!("q{message}{data}"), "from": { "id": from, "is_bot": false, "first_name": "Mo" }, "message": { "message_id": message, "chat": { "id": from, "type": "private" } }, "data": data } })
}

#[test]
fn a_button_press_decides_an_ask_once() {
    on_big_stacks(async {
        let (s, f, tg) = server().await;
        link(&s, &f, &tg, 42).await;
        approval(&s, "item_tg1").await;
        deliver::sweep(&s.k, &tg, &mut Seen::default(), midday()).await;
        let sent = f.calls("sendMessage").into_iter().find(|b| b["reply_markup"].is_object()).expect("the ask went out with buttons");
        assert!(sent["text"].as_str().unwrap().contains("Send the invoice to ana@example.com"), "{sent}");
        assert!(sent["text"].as_str().unwrap().contains("cannot be undone"), "{sent}");
        let buttons = &sent["reply_markup"]["inline_keyboard"][0];
        assert_eq!(buttons[0]["callback_data"], "ap:item_tg1");
        assert_eq!(buttons[1]["callback_data"], "rj:item_tg1");
        let message = s.k.read(|st| st.channels.ask(CHANNEL, "item_tg1").map(|a| a.message.clone())).unwrap().parse::<i64>().unwrap();
        // Sent once, however many sweeps.
        deliver::sweep(&s.k, &tg, &mut Seen::default(), midday()).await;
        assert_eq!(f.calls("sendMessage").iter().filter(|b| b["reply_markup"].is_object()).count(), 1);

        // A stranger's press does nothing.
        f.queue(press(77, "ap:item_tg1", message));
        // Mo presses Approve twice, then Reject.
        f.queue(press(42, "ap:item_tg1", message));
        f.queue(press(42, "ap:item_tg1", message));
        f.queue(press(42, "rj:item_tg1", message));
        tg.poll_once(&s.k, NO_WAIT).await.unwrap();
        let notes: Vec<String> = f.calls("answerCallbackQuery").iter().map(|b| b["text"].as_str().unwrap_or_default().to_string()).collect();
        assert_eq!(notes[0], "This Telegram account is not linked to Magnus.");
        assert_eq!(notes[1], "Approved.");
        assert_eq!(notes[2], "already decided");
        assert_eq!(notes[3], "already decided");
        let resolution = s.k.read(|st| st.inbox.items()["item_tg1"].resolution.clone()).expect("decided");
        assert_eq!(resolution.0, "approve");
        assert_eq!(resolution.3, "person:mo", "decided as the app decides it, by mo");
        let db = s.store().await;
        let n: i64 = db.query_one("SELECT count(*) FROM public.events WHERE kind = 'item_resolved' AND body->>'id' = 'item_tg1'", &[]).await.unwrap().get(0);
        assert_eq!(n, 1, "decided more than once");
        assert_eq!(s.k.read(|st| st.channels.answered_on(CHANNEL, "item_tg1").map(String::from)), Some("approve".into()));
        let edits = f.calls("editMessageText");
        assert!(edits.iter().any(|b| b["text"].as_str().unwrap_or_default().ends_with("Approved in Telegram.")), "{edits:?}");
        s.done().await;
    });
}

#[test]
fn an_ask_decided_in_the_app_shows_so_on_telegram() {
    on_big_stacks(async {
        let (s, f, tg) = server().await;
        link(&s, &f, &tg, 42).await;
        approval(&s, "item_tg2").await;
        deliver::sweep(&s.k, &tg, &mut Seen::default(), midday()).await;
        let mo = s.token("mo").await;
        let (st, v) = s.post(&mo, "/v1/inbox/item_tg2", json!({ "decision": "reject" })).await;
        assert_eq!(st, 200, "{v}");
        deliver::sweep(&s.k, &tg, &mut Seen::default(), midday()).await;
        assert!(f.calls("editMessageText").iter().any(|b| b["text"].as_str().unwrap_or_default().ends_with("Rejected in the app.")), "{:?}", f.calls("editMessageText"));
        s.done().await;
    });
}

#[test]
fn quiet_hours_hold_an_ask() {
    on_big_stacks(async {
        let (s, f, tg) = server().await;
        link(&s, &f, &tg, 42).await;
        let mo = s.token("mo").await;
        let (st, v) = s.call(&mo, reqwest::Method::PUT, "/v1/preferences", Some(json!({ "timezone": "UTC", "quiet_hours": { "start": "22:00", "end": "07:00" } }))).await;
        assert_eq!(st, 200, "{v}");
        approval(&s, "item_tg3").await;
        let b = s.k.read(|st| st.channels.binding_of("mo", CHANNEL).cloned()).unwrap();
        let at = |h: u32| Utc::now().date_naive().and_hms_opt(h, 0, 0).unwrap().and_utc();
        let night = at(23);
        let day = at(12);
        assert!(s.k.read(|st| deliver::due(st, &s.k.cfg.proactive, CHANNEL, &b, night)).is_empty(), "an ask went out in quiet hours");
        assert_eq!(s.k.read(|st| deliver::due(st, &s.k.cfg.proactive, CHANNEL, &b, day)).len(), 1, "the ask was not due after quiet hours");
        deliver::sweep(&s.k, &tg, &mut Seen::default(), night).await;
        assert!(f.calls("sendMessage").iter().all(|b| !b["reply_markup"].is_object()), "sent in quiet hours");
        deliver::sweep(&s.k, &tg, &mut Seen::default(), day).await;
        assert_eq!(f.calls("sendMessage").iter().filter(|b| b["reply_markup"].is_object()).count(), 1, "held past quiet hours");
        s.done().await;
    });
}
