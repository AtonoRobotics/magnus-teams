//! The outbox through its interface, with a channel held in memory that
//! fails when it is told to: pieces are recorded as they go, a retry goes
//! on from the first piece not sent, a failure waits, and a message that
//! never goes out is given up with the person told once.

use super::*;
use crate::admin_app::tests::{server_with, Server};
use crate::channels::Ask;
use std::sync::Mutex;

const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

/// A channel in memory: pieces are split at `|`, and a piece in `refused`
/// fails.
#[derive(Default)]
struct Memory {
    said: Mutex<Vec<String>>,
    refused: Mutex<Vec<String>>,
}

impl Memory {
    fn said(&self) -> Vec<String> {
        self.said.lock().unwrap().clone()
    }

    fn refuse(&self, pieces: &[&str]) {
        *self.refused.lock().unwrap() = pieces.iter().map(|p| p.to_string()).collect();
    }
}

#[async_trait::async_trait]
impl Outbound for Memory {
    fn id(&self) -> &'static str {
        "telegram"
    }
    fn pieces(&self, text: &str) -> Vec<String> {
        text.split('|').filter(|p| !p.is_empty()).map(String::from).collect()
    }
    async fn say(&self, _: &Binding, _: Option<&str>, piece: &str) -> Result<()> {
        if self.refused.lock().unwrap().iter().any(|p| p == piece) {
            anyhow::bail!("Forbidden: bot was blocked by the user");
        }
        self.said.lock().unwrap().push(piece.to_string());
        Ok(())
    }
    async fn ask(&self, _: &Binding, _: &Ask) -> Result<String> {
        Ok("m1".into())
    }
    async fn settle(&self, _: &Binding, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
}

fn mo() -> Binding {
    Binding { person: "mo".into(), channel: "telegram".into(), account: "42".into(), chat: "42".into(), name: None, at: Utc::now() }
}

fn later(now: DateTime<Utc>) -> DateTime<Utc> {
    now + chrono::Duration::seconds(SEND_RETRY_AFTER_SECS.as_secs() as i64 + 1)
}

fn notices(s: &Server) -> usize {
    s.k.read(|st| st.inbox.items().values().filter(|i| i.person == "mo" && i.kind == "notice" && i.details["reason"] == NOTICE_REASON).count())
}

#[test]
fn a_retry_goes_on_from_the_first_piece_not_sent() {
    on_big_stacks(async {
        let s = server_with("", |_| axum::Router::new()).await;
        let out = Memory::default();
        out.refuse(&["two"]);
        let now = Utc::now();
        assert_eq!(send(&s.k, &out, &mo(), None, "entry:e1", "one|two|three", now, None).await.unwrap(), Sent::Waiting);
        assert_eq!(out.said(), vec!["one"]);
        // Within its wait it is not tried.
        out.refuse(&[]);
        assert_eq!(send(&s.k, &out, &mo(), None, "entry:e1", "one|two|three", now, None).await.unwrap(), Sent::Waiting);
        assert_eq!(out.said(), vec!["one"]);
        assert_eq!(send(&s.k, &out, &mo(), None, "entry:e1", "one|two|three", later(now), None).await.unwrap(), Sent::Done);
        assert_eq!(out.said(), vec!["one", "two", "three"], "a piece went out twice, or one was skipped");
        let m = s.k.read(|st| st.channels.outbox.of("mo", "telegram", "entry:e1").cloned()).unwrap();
        assert_eq!((m.pieces, m.failures, m.gave_up), (3, 1, None));
        s.done().await;
    });
}

#[test]
fn a_message_that_never_goes_out_is_given_up_and_the_person_told_once() {
    on_big_stacks(async {
        let s = server_with("", |_| axum::Router::new()).await;
        let out = Memory::default();
        out.refuse(&["hello", "again"]);
        let tell = || Some(Tell { summary: "Magnus could not send you a message on Telegram.".into(), task: None });
        let mut now = Utc::now();
        let mut last = Sent::Waiting;
        for _ in 0..SEND_TRIES_MAX {
            last = send(&s.k, &out, &mo(), None, "entry:e1", "hello", now, tell()).await.unwrap();
            now = later(now);
        }
        assert!(matches!(&last, Sent::GaveUp(why) if why.contains("blocked")), "{last:?}");
        assert!(s.k.read(|st| st.channels.outbox.gave_up("mo", "telegram", "entry:e1")));
        assert_eq!(notices(&s), 1);
        // Never tried again.
        out.refuse(&[]);
        assert!(matches!(send(&s.k, &out, &mo(), None, "entry:e1", "hello", later(now), tell()).await.unwrap(), Sent::GaveUp(_)));
        assert!(out.said().is_empty());
        // A second message given up while nothing went out: not told again.
        out.refuse(&["again"]);
        for _ in 0..SEND_TRIES_MAX {
            send(&s.k, &out, &mo(), None, "entry:e2", "again", now, tell()).await.unwrap();
            now = later(now);
        }
        assert!(s.k.read(|st| st.channels.outbox.gave_up("mo", "telegram", "entry:e2")));
        assert_eq!(notices(&s), 1, "told once per message, not once in a while");
        s.done().await;
    });
}

#[test]
fn an_entry_given_up_lets_the_ones_after_it_go_out() {
    on_big_stacks(async {
        let s = server_with("", |_| axum::Router::new()).await;
        let out = Memory::default();
        out.refuse(&["first"]);
        let mut now = Utc::now();
        for _ in 0..SEND_TRIES_MAX {
            send(&s.k, &out, &mo(), None, &entry_key("e1"), "first", now, None).await.unwrap();
            now = later(now);
        }
        assert_eq!(send(&s.k, &out, &mo(), None, &entry_key("e2"), "second", now, None).await.unwrap(), Sent::Done);
        assert_eq!(out.said(), vec!["second"]);
        assert_eq!(notices(&s), 0, "no notice was asked for");
        s.done().await;
    });
}
