//! "Magnus noticed from your calendar": how the person works, proposed by
//! discovery as typed preference values (`notice_schedule`), so "How you
//! work" arrives filled in. Its time zone, working hours and scheduling
//! (`scheduling::Proposed`) rest on sources as a noticed fact's do
//! (`sources.rs`): two events or mails it read, or one settings field that
//! states them, such as Outlook's `working_hours`. Keep writes them as the
//! person's preferences, as they would set them on the screen, or the
//! values they edited first.

use super::noticed::{Refused, ANSWERING};
use super::SCHEDULE_TOOL;
use crate::boundary::Action;
use crate::events::{Ev, NoticedKeptPayload, ScheduleNoticedPayload};
use crate::kernel::Kernel;
use crate::scheduling::Proposed;
use serde_json::{json, Value};

/// What a kept schedule was kept into.
pub const KEPT_INTO: &str = "preferences";

impl Kernel {
    /// `notice_schedule`: how the person works, proposed for them to keep.
    pub(crate) async fn notice_schedule(&self, a: &Action) -> anyhow::Result<(String, bool, Option<Value>)> {
        let no = |why: String| Ok((format!("Not proposed: {why}"), true, None));
        let Some(run) = self.read(|s| s.runs.get(&a.run).cloned()) else { return no("no such run.".into()) };
        if let Some(why) = super::placement(&run, SCHEDULE_TOOL) {
            return no(why);
        }
        let mut values = a.input.clone();
        if let Some(o) = values.as_object_mut() {
            o.remove("sources");
        }
        let proposed = match Proposed::parse(&values) {
            Ok(p) => p,
            Err(why) => return no(format!("{why}.")),
        };
        let given = a.input["sources"].as_array().cloned().unwrap_or_default();
        let sources = match self.checked_sources(&run.id, &given) {
            Ok(s) => s,
            Err(why) => return no(why),
        };
        let statement = proposed.statement();
        if let Err(why) = self.fresh_proposal(&run, &statement, &sources) {
            return no(why);
        }
        let id = crate::chat::derived("noticed", &format!("{}\n{}", run.id, a.call_id));
        if self.read(|s| s.onboarding.noticed(&id).is_none()) {
            let prefs = serde_json::to_value(&proposed)?;
            let p = ScheduleNoticedPayload { id: id.clone(), person: run.person.clone(), run: run.id.clone(), statement, prefs, sources };
            self.emit("kernel", Ev::ScheduleNoticed(p)).await?;
        }
        Ok((format!("Proposed ({id}). The person sees it on How you work, with Keep, Edit and Wrong; nothing changes until they keep it."), false, Some(json!({ "noticed": id }))))
    }

    /// The person keeps a schedule Magnus noticed: its values (`edited`,
    /// when they changed them first) become their preferences, checked as
    /// `PUT /v1/preferences` checks them. Their preferences after it.
    pub(crate) async fn keep_schedule(&self, person: &str, id: &str, edited: Option<&Value>) -> anyhow::Result<Result<Value, Refused>> {
        let _one = ANSWERING.lock().await;
        let n = match self.open_noticed(person, id) {
            Ok(n) => n,
            Err(r) => return Ok(Err(r)),
        };
        let Some(proposed) = n.prefs.as_ref() else { return Ok(Err(Refused::Invalid("this is a fact, not a schedule: keep it without prefs".into()))) };
        let chosen = edited.unwrap_or(proposed);
        let p = match Proposed::parse(chosen) {
            Ok(p) => p,
            Err(why) => return Ok(Err(Refused::Invalid(why))),
        };
        let mut prefs = serde_json::to_value(&p)?;
        // Scheduling cleared on the screen is cleared, not left as it was.
        if chosen.get("scheduling").is_some_and(Value::is_null) {
            prefs["scheduling"] = Value::Null;
        }
        if let Err(why) = crate::settings::check(self, person, &prefs) {
            return Ok(Err(Refused::Invalid(why)));
        }
        let actor = format!("person:{person}");
        let kept = Ev::NoticedKept(NoticedKeptPayload { id: id.into(), person: person.into(), memory: KEPT_INTO.into() });
        self.emit_all(vec![(actor.as_str(), Ev::PreferencesSet { person: person.into(), prefs }), (actor.as_str(), kept)]).await?;
        Ok(Ok(crate::settings::preferences(self, person)))
    }
}
