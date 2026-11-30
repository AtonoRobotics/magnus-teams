//! Daily Morning Brief delivery to a person's chosen linked channel
//! (`"morning_brief_channel": "none" | "slack" | "telegram"`).
//!
//! Runs inside `channels::deliver::sweep` at `working_hours.start` in the
//! person's timezone, outside quiet hours, at most once per local calendar day
//! (persisted via `channels::Change::Delivered` with `"morning_brief:{date}"`).

use crate::cadence::Zone;
use crate::channels::{Binding, Change, Outbound};
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use std::sync::Arc;

/// Window after `working_hours.start` during which today's brief may be sent.
pub const MORNING_BRIEF_WINDOW_MINUTES: u32 = 60;
/// Lookback window for recently completed tasks included in the brief.
const RECENT_COMPLETED_HOURS: i64 = 24;
/// Allowed values for `preferences.morning_brief_channel`.
pub const CHOICES: [&str; 3] = ["none", "slack", "telegram"];

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Server-synthesized text of the person's morning brief, or `None` when all quiet.
pub fn compose(k: &Kernel, person_id: &str, zone: Zone, now: DateTime<Utc>) -> Option<String> {
    let person = k.person(person_id)?;
    let cutoff = now - Duration::hours(RECENT_COMPLETED_HOURS);
    let (needs, staged, overdue, on_it, done_24h) = k.read(|s| {
        if crate::halts::may_proceed(s, &crate::halts::Subject::new_work(person_id), crate::halts::Phase::Start).is_some() {
            return (0, 0, 0, 0, 0);
        }
        let needs = s
            .inbox
            .items()
            .values()
            .filter(|i| i.resolution.is_none() && crate::inbox::may_respond(s, &person, i))
            .filter(|i| i.kind == "approval" || i.kind == "interrupt" || crate::inbox::blocking(s, i))
            .count();
        let staged = s.staged.open_for(person_id).len();
        let overdue = s
            .arrangements
            .commitments()
            .values()
            .filter(|c| c.person == person_id && c.status == "open")
            .filter(|c| c.by.as_deref().and_then(|b| crate::commitments::due(b, zone)).is_some_and(|d| d < now))
            .count();
        let on_it = s.open_work.open_of(person_id).count();
        let done_24h = s
            .tasks
            .values()
            .filter(|t| t.person == person_id && !t.review && !t.poll)
            .filter(|t| s.runs.get(&t.run_id).is_some_and(|r| r.status == crate::state::Status::Completed && r.ended_at.unwrap_or(t.created_at) >= cutoff))
            .count();
        (needs, staged, overdue, on_it, done_24h)
    });
    if needs + staged + overdue + on_it + done_24h == 0 {
        return None;
    }
    let mut lines = Vec::new();
    if needs > 0 {
        lines.push(format!("• {} waiting on your decision", plural(needs, "item", "items")));
    }
    if staged > 0 {
        lines.push(format!("• {} ready to review and send", plural(staged, "staged draft", "staged drafts")));
    }
    if overdue > 0 {
        lines.push(format!("• {} overdue", plural(overdue, "commitment", "commitments")));
    }
    if on_it > 0 {
        lines.push(format!("• {} Magnus is tracking (On it)", plural(on_it, "follow-up", "follow-ups")));
    }
    if done_24h > 0 {
        lines.push(format!("• {} completed in the last 24h", plural(done_24h, "task", "tasks")));
    }
    Some(format!("Good morning — here is your Magnus Today brief:\n{}", lines.join("\n")))
}

/// Deliver today's Morning Brief on `out` when `b.person` opted into this
/// channel and local time is within `MORNING_BRIEF_WINDOW_MINUTES` of `working_hours.start`.
pub async fn maybe_deliver(k: &Arc<Kernel>, out: &dyn Outbound, b: &Binding, now: DateTime<Utc>) -> Result<()> {
    let prefs = k.read(|s| s.identity.preferences_of(&b.person).cloned().unwrap_or(serde_json::Value::Null));
    if prefs["morning_brief_channel"].as_str() != Some(out.id()) {
        return Ok(());
    }
    let st = crate::proactive::settings(&k.cfg.proactive, &prefs);
    if crate::proactive::quiet_ends_at(now, st.tz, st.quiet).is_some() {
        return Ok(());
    }
    let start = st.working.0;
    let end = (start + MORNING_BRIEF_WINDOW_MINUTES) % 1440;
    if !crate::proactive::in_window(crate::proactive::minutes_at(now, st.tz), (start, end)) {
        return Ok(());
    }
    let entry = format!("morning_brief:{}", crate::proactive::day_key(now, st.tz));
    if k.read(|s| s.channels.was_delivered(&b.person, out.id(), &entry)) {
        return Ok(());
    }
    if let Some(text) = compose(k, &b.person, st.tz, now) {
        out.say(b, &text).await?;
    }
    let c = Change::Delivered { person: b.person.clone(), channel: out.id().into(), entry };
    k.emit(&format!("channel:{}", out.id()), Ev::Channel(c)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::Ask;
    use serde_json::json;
    use std::sync::Mutex;

    struct FakeOut {
        said: Mutex<Vec<String>>,
    }

    #[async_trait::async_trait]
    impl Outbound for FakeOut {
        fn id(&self) -> &'static str {
            "telegram"
        }
        async fn say(&self, _: &Binding, text: &str) -> Result<()> {
            self.said.lock().unwrap().push(text.to_string());
            Ok(())
        }
        async fn ask(&self, _: &Binding, _: &Ask) -> Result<String> {
            Ok("m1".into())
        }
        async fn settle(&self, _: &Binding, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn delivers_morning_brief_once_at_working_start_when_opted_in() {
        let s = crate::admin_app::tests::server_with("", |_| axum::Router::new()).await;
        let linked_at = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z").unwrap().to_utc();
        let binding = Binding { person: "mo".into(), channel: "telegram".into(), account: "tg-mo".into(), chat: "chat-mo".into(), name: Some("Mo".into()), at: linked_at };
        s.k.emit(
            "person:mo",
            Ev::PreferencesSet {
                person: "mo".into(),
                prefs: json!({ "timezone": "UTC", "working_hours": { "start": "09:00", "end": "17:00" }, "quiet_hours": { "start": "22:00", "end": "07:00" }, "morning_brief_channel": "telegram" }),
            },
        )
        .await
        .unwrap();
        s.k.emit(
            "kernel",
            Ev::Item { id: "item_mb1".into(), item_kind: "approval".into(), task: None, run: None, person: "mo".into(), summary: "Send Q4 summary".into(), details: json!({}) },
        )
        .await
        .unwrap();

        let out = FakeOut { said: Mutex::new(Vec::new()) };

        // Outside the 09:00-10:00 window -> nothing sent.
        let afternoon = DateTime::parse_from_rfc3339("2026-12-01T14:15:00Z").unwrap().to_utc();
        maybe_deliver(&s.k, &out, &binding, afternoon).await.unwrap();
        assert!(out.said.lock().unwrap().is_empty());

        // Inside the morning window -> delivered once.
        let morning = DateTime::parse_from_rfc3339("2026-12-01T09:05:00Z").unwrap().to_utc();
        maybe_deliver(&s.k, &out, &binding, morning).await.unwrap();
        assert_eq!(out.said.lock().unwrap().len(), 1);
        assert!(out.said.lock().unwrap()[0].contains("1 item waiting on your decision"));

        // Second sweep same morning -> already delivered, not repeated.
        maybe_deliver(&s.k, &out, &binding, morning + Duration::minutes(3)).await.unwrap();
        assert_eq!(out.said.lock().unwrap().len(), 1);

        s.done().await;
    }
}
