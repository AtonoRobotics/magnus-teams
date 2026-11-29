//! The welcome conversation and the discovery after it.
//!
//! At the person's cold start Magnus opens one conversation, marked as the
//! welcome, with a chat turn of its own (`instructions/welcome.md`). Its
//! suggestions are `suggestion` items: Explore's For you lists them, and
//! the welcome shows each as a card after its message, grouped "Keep
//! running" (a schedule) or "Hand off now" (one task). Start and Not now on
//! a card answer the item itself, so the two places show one state.
//!
//! When the welcome turn ends, discovery starts: Magnus's own background
//! run (`instructions/discovery.md`), once ever. When it ends having
//! proposed what it noticed, the person gets one notice.

use super::{cold_start_key, discovery_ids, is_discovery, is_welcome_turn, DISCOVERY, DISCOVERY_NOTICE, STILL_READING, YOU_PAGE};
use crate::chat::CardRefusal;
use crate::chat_thread::{Body, Entry, Kind};
use crate::events::{ChatOrigin, Ev, Opener, WelcomeOpenedPayload};
use crate::inbox::Answer;
use crate::kernel::{Admitted, Kernel, NewRun};
use crate::state::{Item, Run, State, Task};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// One discovery starts at a time, and one notice is told at a time.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static TELLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What the discovery run is named in the run inspector.
const DISCOVERY_TITLE: &str = "Getting to know you";

/// How a welcome card groups: "Keep running" a schedule, "Hand off now" one task.
pub const KEEP_RUNNING: &str = "keep_running";
pub const HAND_OFF: &str = "hand_off";

impl Kernel {
    /// The cold start's opener (`openers::start_opener`, under its lock):
    /// the welcome turn and its mark, in one write.
    pub(crate) async fn open_welcome(self: &Arc<Self>, person: &str, task: String, run: String) -> anyhow::Result<()> {
        let thread = crate::chat::derived("thread", &cold_start_key(person));
        let chat = ChatOrigin { thread: thread.clone(), turn: true, from_run: None, conversation: vec![], opener: Some(Box::new(Opener::default())) };
        let o = NewRun { chat: Some(chat), ids: Some((task, run)), ..Default::default() };
        let Admitted { task, run, actor, mut evs } = self.admit_new("kernel", person, crate::run::WELCOME_INSTRUCTION.to_string(), vec![], o).await?;
        evs.push(Ev::WelcomeOpened(WelcomeOpenedPayload { person: person.into(), thread, task }));
        self.emit_all(evs.into_iter().map(|e| (actor.as_str(), e)).collect()).await?;
        self.wake(&run);
        Ok(())
    }

    /// A later sign-in: a discovery a welcome was left without (a restart
    /// between the two) starts now.
    pub(crate) fn discover_if_due(self: &Arc<Self>, person: &str) {
        let due = self.read(|s| {
            let ended = s.onboarding.welcome(person).and_then(|w| s.tasks.get(&w.task)).and_then(|t| s.runs.get(&t.run_id)).is_some_and(|r| r.status.terminal());
            ended && !s.tasks.contains_key(&discovery_ids(person).0)
        });
        if due {
            let (k, person) = (self.clone(), person.to_string());
            tokio::spawn(async move {
                if let Err(e) = k.start_discovery(&person).await {
                    tracing::warn!("could not start discovery for {person}: {e:#}");
                }
            });
        }
    }

    /// After a run ends: the welcome's end starts discovery, and
    /// discovery's end tells the person what it noticed.
    pub(crate) async fn onboarding_after_end(self: &Arc<Self>, run: &str) -> anyhow::Result<()> {
        let Some((person, welcome, discovery)) = self.read(|s| {
            let r = s.runs.get(run).filter(|r| r.status.terminal())?;
            Some((r.person.clone(), is_welcome_turn(s, run), is_discovery(r)))
        }) else {
            return Ok(());
        };
        if welcome {
            self.start_discovery(&person).await?;
        }
        if discovery {
            self.tell_discovery(run).await?;
        }
        Ok(())
    }

    /// The person's discovery, once ever, and only after a welcome.
    pub(crate) async fn start_discovery(self: &Arc<Self>, person: &str) -> anyhow::Result<()> {
        if !self.cfg.proposals.openers || self.read(|s| s.vault.kill_switch()) {
            return Ok(());
        }
        let (task, run) = discovery_ids(person);
        let _one = STARTING.lock().await;
        if self.read(|s| s.tasks.contains_key(&task) || s.onboarding.welcome(person).is_none()) {
            return Ok(());
        }
        let o = NewRun { ids: Some((task, run)), title: Some(DISCOVERY_TITLE.into()), ..Default::default() };
        // Magnus's own background work, as a review is: no conversation.
        match self.create_run("review", person, crate::run::DISCOVERY_INSTRUCTION.to_string(), vec![], o).await {
            Err(e) if !crate::halts::is_refusal(&e) => Err(e),
            _ => Ok(()),
        }
    }

    /// Once discovery ended having noticed something: one notice, "Here's
    /// what I know about you", leading to the You page. In quiet hours it
    /// waits to ping until they end, as an interruption does. Sent once
    /// ever, whichever end calls it; none when nothing was noticed.
    pub(crate) async fn tell_discovery(&self, run: &str) -> anyhow::Result<()> {
        let _one = TELLING.lock().await;
        let Some((person, n)) = self.read(|s| {
            let r = s.runs.get(run).filter(|r| is_discovery(r) && r.status.terminal())?;
            let told = s.inbox.items().values().any(|i| i.person == r.person && i.kind == "notice" && i.details["reason"] == DISCOVERY);
            let n = s.onboarding.noticed_of(&r.person).filter(|x| x.run == run).count();
            (!told && n > 0).then(|| (r.person.clone(), n))
        }) else {
            return Ok(());
        };
        let at = self.notify_due(&person);
        let details = json!({ "reason": DISCOVERY, "run": run, "noticed": n, "link": YOU_PAGE, "notify_at": at.to_rfc3339() });
        // The kernel's own notice, of no task, as the ideas notice is.
        let notice = self.notice_to(None, None, person, DISCOVERY_NOTICE.to_string(), details);
        self.emit("kernel", notice).await?;
        Ok(())
    }

    /// The welcome's cards, after its message: its suggestion items, in the
    /// order it made them, each in its group. None for any other turn.
    pub(crate) fn welcome_cards(&self, person: &str, t: &Task, r: &Run) -> Vec<Entry> {
        self.read(|s| {
            if !s.onboarding.welcome(person).is_some_and(|w| w.task == t.task_id) {
                return vec![];
            }
            let mut items: Vec<&Item> = s.inbox.items().values().filter(|i| i.person == person && i.kind == "suggestion" && i.run.as_deref() == Some(r.id.as_str())).collect();
            items.sort_by_key(|i| i.created_at);
            items.into_iter().map(|i| card(s, t, r, i)).collect()
        })
    }

    /// The welcome's message ends saying Magnus reads on, whatever the
    /// model wrote.
    pub(crate) fn end_welcome(&self, t: &Task, e: &mut Entry) {
        if e.kind != Kind::Answer || !self.read(|s| s.onboarding.welcome(&t.person).is_some_and(|w| w.task == t.task_id)) {
            return;
        }
        if let Body::Said(c) = &mut e.body {
            if !c.text.trim_end().ends_with(STILL_READING) {
                c.text = format!("{}\n\n{STILL_READING}", c.text.trim_end()).trim_start().to_string();
            }
        }
    }

    /// A welcome card answered: Start accepts its item, Not now puts it off
    /// (it stays in For you), and Decline dismisses it. None when `card`
    /// is no welcome card of the person's. Called before `decide_card`
    /// takes the decision lock, which `respond` takes itself.
    pub(crate) async fn decide_welcome_card(
        self: &Arc<Self>,
        person: &str,
        card: &str,
        decision: &str,
        reason: Option<&str>,
    ) -> anyhow::Result<Option<Result<Value, CardRefusal>>> {
        let Some(item) = self.read(|s| welcome_item(s, person, card)) else { return Ok(None) };
        let Some(p) = self.person(person) else { return Ok(Some(Err(CardRefusal::NotFound))) };
        let body = match decision {
            "accept" | "confirm" | "approve" => json!({ "decision": "accept" }),
            "later" => {
                if item.resolution.is_some() {
                    return Ok(Some(Err(CardRefusal::Decided)));
                }
                self.emit(&format!("person:{person}"), Ev::CardDeferred { card: item.id.clone(), person: Some(person.into()) }).await?;
                return Ok(Some(Ok(json!({ "item": item.id }))));
            }
            "decline" | "dismiss" => json!({ "decision": "dismiss", "text": reason }),
            other => return Ok(Some(Err(CardRefusal::Invalid(format!("decision is accept, later or decline, not {other}"))))),
        };
        Ok(Some(match self.respond(&p, &item.id, &body).await? {
            Answer::Ok => Ok(json!({ "item": item.id })),
            Answer::NotFound => Err(CardRefusal::NotFound),
            Answer::Conflict(_) => Err(CardRefusal::Decided),
            Answer::Forbidden(m) => Err(CardRefusal::Invalid(m.into())),
            Answer::Invalid(m) => Err(CardRefusal::Invalid(m)),
        }))
    }
}

/// The person's suggestion item `id`, when their welcome made it.
fn welcome_item(s: &State, person: &str, id: &str) -> Option<Item> {
    let i = s.inbox.items().get(id).filter(|i| i.person == person && i.kind == "suggestion")?;
    is_welcome_turn(s, i.run.as_deref()?).then(|| i.clone())
}

/// One item as a card of the welcome: the suggestion's fields, its answer,
/// and its group.
fn card(s: &State, t: &Task, r: &Run, i: &Item) -> Entry {
    let mut e = i.details.clone();
    let (state, reason) = match i.resolution.as_ref() {
        Some((decision, _, _, _)) if decision == "accept" => ("confirmed", Value::Null),
        Some((_, _, text, _)) => ("declined", json!(text)),
        None if s.arrangements.cards().get(&i.id).is_some_and(|c| matches!(c.answer, crate::state::Answer::Later)) => ("later", Value::Null),
        None => ("open", Value::Null),
    };
    e["card"] = json!(i.id);
    e["item"] = json!(i.id);
    e["state"] = json!(state);
    e["reason"] = reason;
    e["group"] = json!(if crate::suggestions::timed(&i.details) { KEEP_RUNNING } else { HAND_OFF });
    e["acts_for"] = json!(t.person);
    e["taint"] = json!({ "untrusted": r.untrusted, "private": r.private });
    let fields = match e {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    Entry::card(format!("c:{}", i.id), Kind::SuggestionCard, t.task_id.clone(), fields)
}
