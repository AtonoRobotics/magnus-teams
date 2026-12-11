//! The channel table and one-time links, without a server.

use super::telegram::api::{pieces, MESSAGE_MAX_UTF16};
use super::*;
use chrono::Duration;

fn mo() -> Holder {
    Holder::Person("mo".into())
}

fn linked(person: &str, account: &str) -> Change {
    Change::Linked { person: person.into(), channel: "telegram".into(), account: account.into(), chat: account.into(), name: None, at: Utc::now() }
}

#[test]
fn an_account_maps_to_one_person_and_a_person_to_one_account() {
    let mut l = Ledger::default();
    l.apply(&linked("mo", "42"));
    assert_eq!(l.bound("telegram", "42").map(|b| b.person.as_str()), Some("mo"));
    assert_eq!(l.binding_of("mo", "telegram").map(|b| b.account.as_str()), Some("42"));
    // Mo links a new account: the old one goes with the replacement.
    l.apply(&Change::Unlinked { person: "mo".into(), channel: "telegram".into(), account: "42".into(), by: "replaced".into(), at: Utc::now() });
    l.apply(&linked("mo", "43"));
    assert!(l.bound("telegram", "42").is_none());
    assert_eq!(l.binding_of("mo", "telegram").map(|b| b.account.as_str()), Some("43"));
    assert_eq!(l.bindings("telegram").len(), 1);
    // An unlink naming someone else's account changes nothing of theirs.
    l.apply(&Change::Unlinked { person: "ana".into(), channel: "telegram".into(), account: "43".into(), by: "app".into(), at: Utc::now() });
    assert_eq!(l.bound("telegram", "43").map(|b| b.person.as_str()), Some("mo"));
}

#[test]
fn every_change_reads_back_as_itself() {
    let changes = vec![
        linked("mo", "42"),
        Change::ThreadStarted { person: "mo".into(), channel: "telegram".into(), thread: "thread_1".into() },
        Change::Polled { channel: "telegram".into(), next: 7 },
        Change::Delivered { person: "mo".into(), channel: "telegram".into(), entry: "a:t1".into() },
        Change::AskSent { person: "mo".into(), channel: "telegram".into(), item: "item_1".into(), chat: "42".into(), message: "5".into() },
        Change::Answered { person: "mo".into(), channel: "telegram".into(), item: "item_1".into(), decision: "approve".into() },
        Change::AskSettled { person: "mo".into(), channel: "telegram".into(), item: "item_1".into() },
    ];
    for c in changes {
        let v = serde_json::to_value(crate::events::Ev::Channel(c.clone())).unwrap();
        assert_eq!(v["kind"], "channel", "{v}");
        let crate::events::Ev::Channel(back) = serde_json::from_value(v).unwrap() else { panic!("read back as another kind") };
        assert_eq!(back, c);
    }
}

#[test]
fn polling_only_moves_forward() {
    let mut l = Ledger::default();
    l.apply(&Change::Polled { channel: "telegram".into(), next: 9 });
    l.apply(&Change::Polled { channel: "telegram".into(), next: 4 });
    assert_eq!(l.next_update("telegram"), 9);
    assert_eq!(l.next_update("slack"), 0);
}

#[test]
fn a_link_works_once_on_its_channel_before_it_expires() {
    let links = Links::default();
    let now = Utc::now();
    let t = links.make(mo(), "telegram", now);
    assert!(t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{t}");
    assert_eq!(links.take(&t, "telegram", now), Some(mo()));
    assert_eq!(links.take(&t, "telegram", now), None, "used twice");
    let t = links.make(mo(), "telegram", now);
    assert_eq!(links.take(&t, "telegram", now + Duration::minutes(LINK_TOKEN_MINUTES) + Duration::seconds(1)), None, "used after it expired");
    let t = links.make(mo(), "telegram", now);
    assert_eq!(links.take(&t, "slack", now), None, "used on another channel");
    // A new link replaces the person's earlier one.
    let first = links.make(mo(), "telegram", now);
    let second = links.make(mo(), "telegram", now);
    assert_eq!(links.take(&first, "telegram", now), None);
    assert_eq!(links.take(&second, "telegram", now), Some(mo()));
}

/// A link offered to an account on the channel is claimed in the app once.
#[test]
fn a_link_offered_to_an_account_is_taken_once() {
    let links = Links::default();
    let now = Utc::now();
    let a = Account { account: "T1:U1".into(), chat: "DU1".into(), name: None };
    let first = links.make(Holder::Account(a.clone()), "slack", now);
    let second = links.make(Holder::Account(a.clone()), "slack", now);
    assert_eq!(links.take(&first, "slack", now), None, "an earlier offer still worked");
    assert_eq!(links.take(&second, "slack", now), Some(Holder::Account(a)));
    assert_eq!(links.take(&second, "slack", now), None, "used twice");
}

#[test]
fn erasing_a_person_takes_their_accounts_and_sends() {
    let mut l = Ledger::default();
    l.apply(&linked("mo", "42"));
    l.apply(&Change::ThreadStarted { person: "mo".into(), channel: "telegram".into(), thread: "thread_1".into() });
    l.apply(&Change::AskSent { person: "mo".into(), channel: "telegram".into(), item: "item_1".into(), chat: "42".into(), message: "5".into() });
    let who = crate::forget::Erased { person: "mo".into(), ..Default::default() };
    crate::forget::Forget::forget(&mut l, &who);
    assert!(l.bound("telegram", "42").is_none() && l.thread_of("mo", "telegram").is_none() && l.ask("telegram", "item_1").is_none());
}

#[test]
fn long_text_is_split_where_telegram_takes_it() {
    let line = "word ".repeat(1000);
    let text = format!("{line}\n{line}");
    let p = pieces(&text, MESSAGE_MAX_UTF16);
    assert!(p.len() >= 2, "{}", p.len());
    assert!(p.iter().all(|x| x.encode_utf16().count() <= MESSAGE_MAX_UTF16));
    assert_eq!(p.join(" ").split_whitespace().count(), text.split_whitespace().count(), "no word lost");
    // Characters past the basic plane count twice, as Telegram counts them.
    let wide = "\u{1F600}".repeat(MESSAGE_MAX_UTF16);
    assert!(pieces(&wide, MESSAGE_MAX_UTF16).iter().all(|x| x.encode_utf16().count() <= MESSAGE_MAX_UTF16));
    assert!(pieces("  ", MESSAGE_MAX_UTF16).is_empty());
}

#[test]
fn the_settings_name_a_bot_and_a_safe_address() {
    let s = |name: &str, url: &str| telegram::Settings { enabled: true, bot_username: name.into(), api_url: url.into() };
    assert!(s("acme_magnus_bot", "https://api.telegram.org").check().is_ok());
    assert!(s("@AcmeBot", "http://127.0.0.1:9000").check().is_ok());
    assert!(s("acme_magnus", "https://api.telegram.org").check().is_err(), "not a bot's name");
    assert!(s("acme bot", "https://api.telegram.org").check().is_err());
    assert!(s("acme_bot", "http://example.com").check().is_err(), "plain http off this machine");
    assert_eq!(s("@acme_bot", "https://api.telegram.org").link_url("tok"), "https://t.me/acme_bot?start=tok");
}

#[test]
fn links_map_is_capped_at_max_open_links() {
    let links = Links::default();
    let now = Utc::now();
    let mut first = String::new();
    for i in 0..=MAX_OPEN_LINKS {
        let tok = links.make(Holder::Person(format!("u{i}")), "telegram", now + chrono::Duration::milliseconds(i as i64));
        if i == 0 {
            first = tok;
        }
    }
    assert_eq!(links.open.lock().unwrap().len(), MAX_OPEN_LINKS);
    assert!(links.take(&first, "telegram", now).is_none(), "oldest link should be evicted");
}
