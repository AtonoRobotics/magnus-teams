//! One rule for what a run is offered and what its call may do
//! (2026-11-14-one-admission): for every kind of run, a tool is offered
//! exactly when the boundary would let its call through; and the places
//! the two had drifted apart, each read the safer way.

use super::{Admission, Refusal};
use crate::log::Event;
use crate::state::State;
use serde_json::{json, Value};

fn ev(s: &mut State, actor: &str, e: Value) {
    let seq = s.last_seq + 1;
    s.apply(&Event { seq, at: chrono::Utc::now(), actor: actor.into(), ev: serde_json::from_value(e).unwrap() });
}

fn config() -> Value {
    json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 7, "max_actions": 9, "max_usd": 3.0 }, "verifier": false, "instructions": "", "harness": "" })
}

/// A task of carol's and its run `r_{task}`.
fn task(s: &mut State, actor: &str, task: &str, chat: Value) {
    ev(s, actor, json!({ "kind": "task_created", "task": task, "run": format!("r_{task}"), "person": "carol", "text": "x", "config": config(), "chat": chat }));
}

fn admits(s: &State, run: &str, tool: &str) -> Result<(), Refusal> {
    Admission::new(s, &s.runs[run]).admits(tool)
}

fn denied(r: Result<(), Refusal>) -> String {
    match r {
        Err(Refusal::Denied { why, .. }) => why,
        other => panic!("not denied: {other:?}"),
    }
}

/// A person's own app named `team_<something>` is theirs anywhere: it was
/// refused nothing at the boundary, but was not offered (offering cut every
/// `team_` name).
#[test]
fn a_persons_app_named_team_something_is_offered_as_it_is_admitted() {
    let mut s = State::default();
    task(&mut s, "person:carol", "plain", Value::Null);
    assert_eq!(admits(&s, "r_plain", "team_drive__list"), Ok(()));
}

/// The one shared tool a person's own agent has reads a base its owner may:
/// it was offered only to someone in a workspace, but let through for
/// anyone. Now it is refused to someone in none.
#[test]
fn reading_shared_knowledge_needs_a_workspace() {
    let mut s = State::default();
    task(&mut s, "person:carol", "plain", Value::Null);
    assert!(denied(admits(&s, "r_plain", "team_read_knowledge")).contains("in no workspace"));
}

/// A run the server's switch holds is offered nothing, and any call of it
/// suspends; a connector's switch takes that connector's tools alone.
#[test]
fn a_switch_takes_the_tools_it_holds() {
    let mut s = State::default();
    task(&mut s, "person:carol", "plain", Value::Null);
    ev(&mut s, "admin:root", json!({ "kind": "halt", "change": "engaged", "scope": { "level": "connector", "id": "mail" }, "name": "Root" }));
    assert!(matches!(admits(&s, "r_plain", "mail__send"), Err(Refusal::Halted { .. })));
    assert_eq!(admits(&s, "r_plain", "web_fetch"), Ok(()));
    ev(&mut s, "admin:root", json!({ "kind": "kill_switch", "engaged": true }));
    assert!(matches!(admits(&s, "r_plain", "web_fetch"), Err(Refusal::Halted { .. })));
}

/// Every name the built-ins offer is a built-in action or a run record:
/// so a chat turn, which may use any tool but a task's records, is offered
/// exactly the built-in actions, as before.
#[test]
fn every_offered_builtin_is_an_action_or_a_record() {
    for t in crate::tools::builtin_specs(true, true, true, true).into_iter().chain(crate::tools::chat_specs()) {
        assert!(crate::tools::builtin(&t.name).is_some() || crate::tools::RECORDS.contains(&t.name.as_str()), "{}", t.name);
    }
}
