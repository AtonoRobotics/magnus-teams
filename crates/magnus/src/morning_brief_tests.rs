use super::*;
use crate::channels::Ask;
use serde_json::json;
use std::sync::Mutex;

struct FakeOut {
    said: Mutex<Vec<String>>,
    /// Who each piece went to.
    to: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl Outbound for FakeOut {
    fn id(&self) -> &'static str {
        "telegram"
    }
    fn pieces(&self, text: &str) -> Vec<String> {
        crate::channels::telegram::api::pieces(text, crate::channels::telegram::api::MESSAGE_MAX_UTF16)
    }
    async fn say(&self, b: &Binding, _: Option<&str>, text: &str) -> Result<()> {
        self.said.lock().unwrap().push(text.to_string());
        self.to.lock().unwrap().push(b.person.clone());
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

    let out = FakeOut { said: Mutex::new(Vec::new()), to: Mutex::new(Vec::new()) };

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

/// Opt `person` into a 09:00 UTC brief on Telegram, with one approval waiting.
async fn opted_in(k: &Arc<Kernel>, person: &str) -> Binding {
    let linked_at = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z").unwrap().to_utc();
    let prefs = json!({ "timezone": "UTC", "working_hours": { "start": "09:00", "end": "17:00" }, "morning_brief_channel": "telegram" });
    k.emit(&format!("person:{person}"), Ev::PreferencesSet { person: person.into(), prefs }).await.unwrap();
    let item = Ev::Item { id: format!("item_{person}"), item_kind: "approval".into(), task: None, run: None, person: person.into(), summary: "Send it".into(), details: json!({}) };
    k.emit("kernel", item).await.unwrap();
    Binding { person: person.into(), channel: "telegram".into(), account: format!("tg-{person}"), chat: format!("chat-{person}"), name: None, at: linked_at }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_briefed_the_same_morning_each_get_their_whole_brief() {
    let s = crate::admin_app::tests::server_with("", |_| axum::Router::new()).await;
    let mo = opted_in(&s.k, "mo").await;
    let lee = opted_in(&s.k, "lee").await;
    let out = FakeOut { said: Mutex::new(Vec::new()), to: Mutex::new(Vec::new()) };
    let morning = DateTime::parse_from_rfc3339("2026-12-01T09:05:00Z").unwrap().to_utc();

    maybe_deliver(&s.k, &out, &mo, morning).await.unwrap();
    maybe_deliver(&s.k, &out, &lee, morning).await.unwrap();

    // The same day's key is each person's own: lee's brief is not taken as sent.
    assert_eq!(*out.to.lock().unwrap(), vec!["mo".to_string(), "lee".to_string()]);
    assert!(out.said.lock().unwrap().iter().all(|t| t.contains("1 item waiting on your decision")));
    assert!(s.k.read(|st| st.channels.was_delivered("lee", "telegram", "morning_brief:2026-12-01")));

    s.done().await;
}
