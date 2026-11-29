//! How a person wants meetings booked (decisions/2026-11-29-onboarding-gathers-context.md):
//! the `scheduling` preference, set on the onboarding's "How you work" or
//! proposed by discovery from their calendar (`notice_schedule`), and the
//! short line every personal run carries so a calendar or scheduling action
//! honours it, with their working hours.
//!
//! One typed value, defined here once: whether meetings are consolidated
//! onto busier days or spread out; lunch, focus time and a no-meeting day,
//! each kept free as the person says (prefer, avoid, never); a buffer
//! between meetings; a daily cap; and the video tool they use.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest buffer between meetings a person may ask for.
pub const MAX_MEETING_BUFFER_MINUTES: u32 = 120;
/// The highest daily meeting cap: more is no cap.
pub const MAX_MEETINGS_PER_DAY: u32 = 20;

/// Whether meetings go onto fewer, busier days or are spread out.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    Consolidate,
    Spread,
}

/// How strictly Magnus keeps a protected time free of meetings.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// Keep it free when it can.
    Prefer,
    /// Book it only when nothing else works.
    Avoid,
    /// Never book over it.
    Never,
}

/// A time of day kept free, such as lunch or focus time.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub rule: Rule,
    /// "HH:MM", in the person's time zone.
    pub start: String,
    pub end: String,
}

/// A day of the week kept free of meetings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Day {
    pub rule: Rule,
    pub day: Weekday,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// The video tool new meetings get.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Video {
    GoogleMeet,
    Zoom,
    /// Microsoft's meetings app.
    #[serde(rename = "microsoft_teams")]
    Microsoft,
    None,
}

/// The `scheduling` preference. Every part is optional: what is not set,
/// Magnus decides as it would without it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Scheduling {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meetings: Option<Spread>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lunch: Option<Window>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Window>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_meeting_day: Option<Day>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_meetings_per_day: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<Video>,
}

/// Minutes since midnight of "HH:MM".
pub fn minutes(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60 && s.len() <= 5).then_some(h * 60 + m)
}

impl Window {
    fn check(&self, name: &str) -> Result<(), String> {
        match (minutes(&self.start), minutes(&self.end)) {
            (Some(a), Some(b)) if a < b => Ok(()),
            (Some(_), Some(_)) => Err(format!("scheduling.{name} ends before it starts")),
            _ => Err(format!("scheduling.{name} has start and end as HH:MM")),
        }
    }
}

impl Scheduling {
    /// The preference from its JSON, or why it is the wrong shape.
    pub fn parse(v: &Value) -> Result<Scheduling, String> {
        let s: Scheduling = serde_json::from_value(v.clone()).map_err(|e| format!("scheduling holds the wrong shape: {e}"))?;
        for (name, w) in [("lunch", &s.lunch), ("focus", &s.focus)] {
            if let Some(w) = w {
                w.check(name)?;
            }
        }
        if s.buffer_minutes.is_some_and(|b| b > MAX_MEETING_BUFFER_MINUTES) {
            return Err(format!("scheduling.buffer_minutes is at most {MAX_MEETING_BUFFER_MINUTES}"));
        }
        if s.max_meetings_per_day.is_some_and(|n| n == 0 || n > MAX_MEETINGS_PER_DAY) {
            return Err(format!("scheduling.max_meetings_per_day is 1 to {MAX_MEETINGS_PER_DAY}"));
        }
        Ok(s)
    }

    /// What it says, in a few short clauses, always in the same order.
    pub fn clauses(&self) -> Vec<String> {
        let mut out = vec![];
        match self.meetings {
            Some(Spread::Consolidate) => out.push("meetings consolidated onto busier days".to_string()),
            Some(Spread::Spread) => out.push("meetings spread across the week".to_string()),
            None => {}
        }
        for (name, w) in [("lunch", &self.lunch), ("focus time", &self.focus)] {
            if let Some(w) = w {
                out.push(format!("{name} {}–{} ({})", w.start, w.end, rule(w.rule)));
            }
        }
        if let Some(d) = &self.no_meeting_day {
            out.push(format!("no meetings on {} ({})", day(d.day), rule(d.rule)));
        }
        if let Some(b) = self.buffer_minutes.filter(|b| *b > 0) {
            out.push(format!("{b} minutes between meetings"));
        }
        if let Some(n) = self.max_meetings_per_day {
            out.push(format!("at most {n} meetings a day"));
        }
        match self.video {
            Some(Video::None) => out.push("no video link by default".into()),
            Some(v) => out.push(format!("video calls on {}", video(v))),
            None => {}
        }
        out
    }
}

fn rule(r: Rule) -> &'static str {
    match r {
        Rule::Prefer => "keep free when possible",
        Rule::Avoid => "book only if nothing else works",
        Rule::Never => "never book",
    }
}

fn day(d: Weekday) -> &'static str {
    match d {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

fn video(v: Video) -> &'static str {
    match v {
        Video::GoogleMeet => "Google Meet",
        Video::Zoom => "Zoom",
        Video::Microsoft => "Microsoft Teams",
        Video::None => "none",
    }
}

/// Working hours as preferences hold them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Hours {
    pub start: String,
    pub end: String,
}

/// What discovery proposes from the calendar for "How you work": typed
/// preference values, each optional, that Keep writes as they are.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Proposed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_hours: Option<Hours>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduling: Option<Scheduling>,
}

impl Proposed {
    /// From its JSON, checked as `PUT /v1/preferences` checks each value.
    pub fn parse(v: &Value) -> Result<Proposed, String> {
        let p: Proposed = serde_json::from_value(v.clone()).map_err(|e| format!("the proposal holds the wrong shape: {e}"))?;
        if p.timezone.as_deref().is_some_and(|z| z.parse::<chrono_tz::Tz>().is_err()) {
            return Err("timezone is an IANA zone, such as Europe/Berlin".into());
        }
        if let Some(h) = &p.working_hours {
            if !matches!((minutes(&h.start), minutes(&h.end)), (Some(_), Some(_))) {
                return Err("working_hours has start and end as HH:MM".into());
            }
        }
        if let Some(s) = &p.scheduling {
            Scheduling::parse(&serde_json::to_value(s).map_err(|e| e.to_string())?)?;
        }
        if p.timezone.is_none() && p.working_hours.is_none() && p.scheduling.as_ref().is_none_or(|s| s.clauses().is_empty()) {
            return Err("propose at least one of timezone, working_hours and scheduling".into());
        }
        Ok(p)
    }

    /// How the person reads it: "Works 08:30–16:30, Europe/Berlin; lunch …".
    pub fn statement(&self) -> String {
        let mut parts = vec![];
        match (&self.working_hours, &self.timezone) {
            (Some(h), Some(z)) => parts.push(format!("works {}–{}, {z}", h.start, h.end)),
            (Some(h), None) => parts.push(format!("works {}–{}", h.start, h.end)),
            (None, Some(z)) => parts.push(format!("time zone {z}")),
            (None, None) => {}
        }
        parts.extend(self.scheduling.iter().flat_map(Scheduling::clauses));
        let s = parts.join("; ");
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    }
}

/// The line a personal run carries about how its person works: their
/// working hours, once they set them, and their scheduling preference.
/// Empty when they set neither. Short and in a fixed order, so it changes
/// only when they change it.
pub fn run_line(who: &str, prefs: Option<&Value>) -> String {
    let Some(prefs) = prefs else { return String::new() };
    let mut parts = vec![];
    if let Some(h) = prefs.get("working_hours").and_then(|v| serde_json::from_value::<Hours>(v.clone()).ok()) {
        parts.push(format!("working hours {}–{}", h.start, h.end));
    }
    if let Some(s) = prefs.get("scheduling").filter(|v| !v.is_null()).and_then(|v| Scheduling::parse(v).ok()) {
        parts.extend(s.clauses());
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("How {who} works: {}. Honour this whenever you book, accept, move or propose a meeting.\n", parts.join("; "))
}

#[cfg(test)]
#[path = "scheduling_tests.rs"]
mod tests;
