use super::*;
use serde_json::json;

fn full() -> Value {
    json!({
        "meetings": "consolidate",
        "lunch": { "rule": "never", "start": "12:00", "end": "13:00" },
        "focus": { "rule": "avoid", "start": "09:00", "end": "11:00" },
        "no_meeting_day": { "rule": "prefer", "day": "friday" },
        "buffer_minutes": 10,
        "max_meetings_per_day": 5,
        "video": "microsoft_teams"
    })
}

#[test]
fn a_whole_preference_is_taken_and_reads_in_a_fixed_order() {
    let s = Scheduling::parse(&full()).unwrap();
    assert_eq!(s.video, Some(Video::Microsoft));
    assert_eq!(
        s.clauses().join("; "),
        "meetings consolidated onto busier days; lunch 12:00–13:00 (never book); focus time 09:00–11:00 (book only if nothing else works); no meetings on Friday (keep free when possible); 10 minutes between meetings; at most 5 meetings a day; video calls on Microsoft Teams"
    );
    assert_eq!(Scheduling::parse(&json!({})).unwrap(), Scheduling::default(), "every part is optional");
    // It reads back as it was written.
    assert_eq!(serde_json::to_value(&s).unwrap(), full());
}

#[test]
fn a_wrong_shape_is_refused_with_its_reason() {
    let bad = |patch: Value| {
        let mut v = full();
        for (k, x) in patch.as_object().unwrap() {
            v[k] = x.clone();
        }
        Scheduling::parse(&v).unwrap_err()
    };
    assert!(bad(json!({ "meetings": "sometimes" })).contains("wrong shape"));
    assert!(bad(json!({ "lunch": { "rule": "never", "start": "13:00", "end": "12:00" } })).contains("ends before it starts"));
    assert!(bad(json!({ "focus": { "rule": "never", "start": "9am", "end": "11:00" } })).contains("HH:MM"));
    assert!(bad(json!({ "no_meeting_day": { "rule": "never", "day": "funday" } })).contains("wrong shape"));
    assert!(bad(json!({ "lunch": { "rule": "maybe", "start": "12:00", "end": "13:00" } })).contains("wrong shape"));
    assert!(bad(json!({ "buffer_minutes": MAX_MEETING_BUFFER_MINUTES + 1 })).contains("at most"));
    assert!(bad(json!({ "max_meetings_per_day": 0 })).contains("1 to"));
    assert!(bad(json!({ "max_meetings_per_day": MAX_MEETINGS_PER_DAY + 1 })).contains("1 to"));
    assert!(bad(json!({ "video": "skype" })).contains("wrong shape"));
    assert!(bad(json!({ "colour": "blue" })).contains("wrong shape"), "an unknown part");
}

#[test]
fn the_run_line_says_hours_and_scheduling_and_nothing_when_neither_is_set() {
    let prefs = json!({ "working_hours": { "start": "08:30", "end": "16:30" }, "scheduling": { "lunch": { "rule": "never", "start": "12:00", "end": "13:00" }, "video": "zoom" } });
    assert_eq!(
        run_line("Mo", Some(&prefs)),
        "How Mo works: working hours 08:30–16:30; lunch 12:00–13:00 (never book); video calls on Zoom. Honour this whenever you book, accept, move or propose a meeting.\n"
    );
    assert_eq!(run_line("Mo", None), "");
    assert_eq!(run_line("Mo", Some(&json!({ "notify_blocking": true }))), "");
}

#[test]
fn a_proposal_is_checked_and_said_in_words() {
    let p = Proposed::parse(&json!({ "timezone": "Europe/Berlin", "working_hours": { "start": "08:30", "end": "16:30" }, "scheduling": { "video": "google_meet" } })).unwrap();
    assert_eq!(p.statement(), "Works 08:30–16:30, Europe/Berlin; video calls on Google Meet");
    assert!(Proposed::parse(&json!({ "timezone": "Mars/Olympus" })).unwrap_err().contains("IANA"));
    assert!(Proposed::parse(&json!({ "working_hours": { "start": "8", "end": "16:30" } })).unwrap_err().contains("HH:MM"));
    assert!(Proposed::parse(&json!({})).unwrap_err().contains("at least one"));
    assert!(Proposed::parse(&json!({ "scheduling": { "buffer_minutes": 999 } })).unwrap_err().contains("at most"));
}
