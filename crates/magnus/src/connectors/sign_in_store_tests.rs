//! The store's own rules: a refresh writes back only onto the sign-in it
//! read, an ending sign-in is given to no one, and each sign-in refreshes
//! on its own turn.

use super::{AccountRef, SignInOwner, SignInStore, Superseded};
use crate::vault::Vault;

fn vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::open(dir.path()).unwrap();
    (dir, v)
}

#[test]
fn an_ended_sign_in_is_not_written_back_by_an_earlier_refresh() {
    let (_d, v) = vault();
    let s = SignInStore::default();
    s.replace(&v, "n", "old").unwrap();
    let (at, _) = s.read(&v, "n").unwrap();
    assert_eq!(s.end(&v, "n").unwrap().map(|x| x.expose().to_string()), Some("old".into()));
    assert_eq!(s.write_back(&v, "n", at, |_| Ok("refreshed".into())).unwrap(), Err(Superseded::Ended));
    assert!(v.get("n").unwrap().is_none(), "a refresh wrote an ended sign-in back");
}

#[test]
fn a_new_sign_in_is_not_overwritten_by_an_earlier_refresh() {
    let (_d, v) = vault();
    let s = SignInStore::default();
    s.replace(&v, "n", "old").unwrap();
    let (at, _) = s.read(&v, "n").unwrap();
    s.replace(&v, "n", "new, with more access").unwrap();
    assert_eq!(s.write_back(&v, "n", at, |_| Ok("refreshed".into())).unwrap(), Err(Superseded::Replaced));
    assert_eq!(v.get("n").unwrap().unwrap().expose(), "new, with more access");
    let (now, _) = s.read(&v, "n").unwrap();
    assert_eq!(s.write_back(&v, "n", now, |was| Ok(format!("{was}, refreshed"))).unwrap(), Ok(()));
    assert_eq!(v.get("n").unwrap().unwrap().expose(), "new, with more access, refreshed");
}

#[test]
fn an_ending_sign_in_is_given_to_no_one_and_kept_when_the_app_refuses() {
    let (_d, v) = vault();
    let s = SignInStore::default();
    s.replace(&v, "n", "t").unwrap();
    let (at, _) = s.ending(&v, "n").unwrap().unwrap();
    assert!(s.get(&v, "n").unwrap().is_none(), "an ending sign-in was given out");
    s.kept("n", at);
    assert_eq!(s.get(&v, "n").unwrap().unwrap().expose(), "t");
    let (at, _) = s.ending(&v, "n").unwrap().unwrap();
    // A new sign-in made while the old one was being revoked stays.
    s.replace(&v, "n", "fresh").unwrap();
    s.ended(&v, "n", at).unwrap();
    assert_eq!(s.get(&v, "n").unwrap().unwrap().expose(), "fresh");
}

#[tokio::test]
async fn one_sign_ins_refresh_does_not_hold_up_another() {
    let s = SignInStore::default();
    let held = s.refreshing("a").await;
    let other = tokio::time::timeout(std::time::Duration::from_secs(1), s.refreshing("b")).await;
    assert!(other.is_ok(), "one sign-in's refresh held up another's");
    let same = tokio::time::timeout(std::time::Duration::from_millis(50), s.refreshing("a")).await;
    assert!(same.is_err(), "two refreshes of one sign-in ran at once");
    drop(held);
}

#[test]
fn the_account_of_a_sign_in_is_read_from_its_name() {
    let person = crate::connectors::connection_name("crm", "mo");
    let project = crate::connectors::connection_name("crm", &crate::shared::sign_in::owner_key("w1"));
    assert_eq!(AccountRef::of_name(&person), Some(("crm".into(), AccountRef::primary("mo"))));
    assert_eq!(AccountRef::of_name(&project), Some(("crm".into(), AccountRef::new(SignInOwner::Project("w1".into()), None))));
    assert_eq!(AccountRef::of_name(&crate::connectors::credential_name("crm")), None);
    assert_eq!(AccountRef::of_name("payments/card/mo"), None);
    assert_eq!(SignInOwner::Project("w1".into()).key(), crate::shared::sign_in::owner_key("w1"));
}

/// An app's name may end in `_`: Bob's sign-in to `notes_` is Bob's, so
/// erasing him revokes it (it was read as `_bob`'s, and left behind).
#[test]
fn a_sign_in_to_an_app_ending_in_an_underscore_is_its_owners() {
    let name = crate::connectors::connection_name("notes_", "bob");
    assert_eq!(name, "connector_notes___bob");
    assert_eq!(AccountRef::of_name(&name), Some(("notes_".into(), AccountRef::primary("bob"))));
    assert!(crate::forget::their_sign_in(&name, "bob"));
    let slotted = AccountRef::new(SignInOwner::Person("bob".into()), Some(crate::connectors::AccountSlot::parse("work").unwrap()));
    assert_eq!(AccountRef::of_name(&slotted.name("notes__")), None, "an app's name holds no `__`");
    assert_eq!(AccountRef::of_name(&slotted.name("notes_")), Some(("notes_".into(), slotted)));
    assert!(!crate::accounts::valid_person_id("_bob"), "a person id starting with `_` could not be told from Bob");
}

#[test]
fn account_slots_parse_cleanly_and_forget_covers_all_slots_of_a_person() {
    use super::AccountSlot;
    let work = AccountSlot::parse("Work").unwrap();
    assert_eq!(work.as_str(), "work");
    assert_eq!(AccountSlot::parse_opt(Some("primary")).unwrap(), None);
    assert!(AccountSlot::parse("bad__slot").is_none());
    assert!(AccountSlot::parse("bad:slot").is_none());

    let account = AccountRef::new(SignInOwner::Person("mo".into()), Some(work.clone()));
    let slotted = account.name("google");
    assert_eq!(slotted, "connector_google__mo__work");
    assert_eq!(AccountRef::of_name(&slotted), Some(("google".into(), account.clone())));
    assert_eq!(AccountRef::of_key("mo__work"), Some(account));
    // Only a name exactly as one is written is read as a sign-in.
    assert_eq!(AccountRef::of_name("connector_google__mo__Work"), None);
    assert!(crate::forget::their_sign_in(&slotted, "mo"));
    assert!(!crate::forget::their_sign_in(&slotted, "sam"));
}

/// A second store's slot is named from its host's label, which may be as
/// long as a label may be: the slot takes it whole.
#[test]
fn a_store_label_of_any_length_names_a_slot() {
    let label = "a".repeat(crate::brokered::STORE_LABEL_MAX);
    assert!(crate::brokered::store_domain_ok(&format!("{label}.myshopify.com")));
    assert_eq!(super::AccountSlot::parse(&label).map(|s| s.as_str().len()), Some(label.len()));
}

/// The one listing: every account's sign-in, the named slots with them,
/// by app and owner, the primary first; one ending is not listed.
#[test]
fn the_store_lists_every_sign_in_with_its_whole_account() {
    let (_d, vault) = vault();
    let store = SignInStore::default();
    let work = AccountRef::new(SignInOwner::Person("mo".into()), super::AccountSlot::parse("work"));
    for name in ["connector_google__mo__work", "connector_google__mo", "connector_google__sam", "connector_crm__mo", "connector_google", "payments/card/mo"] {
        vault.put(name, "{}").unwrap();
    }
    let mo = SignInOwner::Person("mo".into());
    let google_of_mo: Vec<AccountRef> = store.sign_ins(&vault, Some("google"), Some(&mo)).unwrap().into_iter().map(|(_, a)| a).collect();
    assert_eq!(google_of_mo, vec![AccountRef::primary("mo"), work.clone()]);
    assert_eq!(store.sign_ins(&vault, None, Some(&mo)).unwrap().len(), 3);
    assert_eq!(store.sign_ins(&vault, Some("google"), None).unwrap().len(), 3);
    store.ending(&vault, "connector_google__mo__work").unwrap();
    assert_eq!(store.sign_ins(&vault, Some("google"), Some(&mo)).unwrap(), vec![("google".to_string(), AccountRef::primary("mo"))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn multi_account_slots_isolate_calls_enforce_routine_allowed_accounts_and_disconnect_per_slot() {
    use crate::apps::{AppTool, CallOutput};
    use crate::boundary::{Action, Issuer, Verdict};
    use crate::transport::fake::Fake;
    use crate::transport::Kind;
    use serde_json::json;

    let fake = Fake {
        tools: vec![
            AppTool { name: "list_inbox".into(), description: "Read inbox.".into(), input_schema: json!({ "type": "object" }), annotations: json!({}) },
            AppTool { name: "send_mail".into(), description: "Send mail.".into(), input_schema: json!({ "type": "object" }), annotations: json!({}) },
        ],
        ..Fake::new(Kind::McpHttp)
    };
    let (url, fake) = fake.install();
    let cfg = format!(
        "[[connectors]]\nname = \"mail\"\nurl = \"{url}\"\naudience = \"public\"\nlabel = \"untrusted+private\"\ncredential = \"connector_mail\"\nauth = \"oauth\"\n\
         [connectors.tools.list_inbox]\nrisk = \"read\"\n[connectors.tools.send_mail]\nrisk = \"irreversible\"\n"
    );
    let s = crate::admin_app::tests::server_with(&cfg, |_| axum::Router::new()).await;

    let token_json = |access: &str, email: &str| {
        json!({
            "access_token": access,
            "refresh_token": format!("ref-{access}"),
            "client": { "token_endpoint": "https://auth.example/token", "client_id": "cid", "resource": "" },
            "connected_at": 1_764_400_000_i64,
            "account": email,
            "lapsed": false,
            "wants": []
        })
        .to_string()
    };
    s.k.connecting.store.replace(&s.k.vault, "connector_mail__mo", &token_json("tok-personal", "mo@personal.example")).unwrap();
    s.k.connecting.store.replace(&s.k.vault, "connector_mail__mo__work", &token_json("tok-work", "mo@work.example")).unwrap();

    let mo = s.token("mo").await;
    let (st, detail) = s.get(&mo, "/v1/connectors/mail").await;
    assert_eq!(st, 200, "{detail}");
    let accounts = detail["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 2, "{accounts:?}");
    assert_eq!(accounts[0]["slot"], serde_json::Value::Null);
    assert_eq!(accounts[0]["account"], "mo@personal.example");
    assert_eq!(accounts[1]["slot"], "work");
    assert_eq!(accounts[1]["account"], "mo@work.example");

    // Create a routine restricted to `["mail:work"]` via POST /v1/schedules.
    let (cst, created) = s.post(&mo, "/v1/schedules", json!({ "text": "Summarize work inbox", "daily_at": "08:30", "allowed_accounts": ["mail:work"] })).await;
    assert_eq!(cst, 201, "{created}");
    let sched_id = created["id"].as_str().unwrap().to_string();

    let run_cfg = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" });
    s.k.emit(
        &format!("schedule:{sched_id}"),
        serde_json::from_value(json!({ "kind": "task_created", "task": "t_sched", "run": "r_sched", "person": "mo", "config": run_cfg })).unwrap(),
    )
    .await
    .unwrap();
    s.k.emit("kernel", crate::events::Ev::ScheduleFired { id: sched_id.clone(), task: "t_sched".into() }).await.unwrap();

    // Unspecified slot on a routine restricted to `["mail:work"]` automatically routes to `mo__work` (and strips `account_slot` from MCP args).
    fake.answers.lock().unwrap().push_back(Ok(CallOutput { text: "ok".into(), structured: None, is_error: false }));
    let v_ok = s
        .k
        .execute(Action { run: "r_sched".into(), call_id: "c1".into(), step_id: "s1".into(), tool: "mail__list_inbox".into(), input: json!({ "limit": 5 }), issuer: Issuer::Model })
        .await
        .unwrap();
    assert!(matches!(v_ok, Verdict::Done { is_error: false, .. }), "{v_ok:?}");
    let sent = fake.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].person, "mo__work");
    assert!(sent[0].args.get("account_slot").is_none(), "account_slot must be stripped from outbound MCP args");

    // Attempting to access `primary` from the `work`-restricted routine is denied at the boundary!
    let v_denied =
        s.k.execute(Action {
            run: "r_sched".into(),
            call_id: "c2".into(),
            step_id: "s2".into(),
            tool: "mail__list_inbox".into(),
            input: json!({ "account_slot": "primary" }),
            issuer: Issuer::Model,
        })
        .await
        .unwrap();
    let Verdict::Done { text: deny_text, is_error: true, .. } = v_denied else { panic!("expected policy denial: {v_denied:?}") };
    assert!(deny_text.contains("restricted to accounts [mail:work]"), "{deny_text}");
    assert_eq!(fake.sent().len(), 1, "denied cross-account call must never reach the connector");

    // Staged write stamps originating connected account (`mo@work.example (work)`) onto StagedItem!
    let v_staged =
        s.k.execute(Action {
            run: "r_sched".into(),
            call_id: "c3".into(),
            step_id: "s3".into(),
            tool: "mail__send_mail".into(),
            input: json!({ "to": "vendor@external.example", "body": "Hello" }),
            issuer: Issuer::Model,
        })
        .await
        .unwrap();
    assert!(matches!(v_staged, Verdict::Done { .. }), "{v_staged:?}");
    let (_, staged_res) = s.get(&mo, "/v1/staged").await;
    assert_eq!(staged_res["items"][0]["account"], "mo@work.example (work)");

    // Disconnecting `?slot=work` removes only `mo__work` while leaving primary `mo@personal.example` connected!
    let (dst, _) = s.call(&mo, reqwest::Method::DELETE, "/v1/connectors/mail/connection?slot=work", None).await;
    assert_eq!(dst, 200);
    let (_, after_disc) = s.get(&mo, "/v1/connectors/mail").await;
    let rem = after_disc["accounts"].as_array().unwrap();
    assert_eq!(rem.len(), 1);
    assert_eq!(rem[0]["account"], "mo@personal.example");

    s.done().await;
}

#[test]
fn account_slot_rejects_reserved_primary_names() {
    assert!(super::AccountSlot::parse("primary").is_none());
    assert!(super::AccountSlot::parse("default").is_none());
    assert!(super::AccountSlot::parse("PRIMARY").is_none());
    assert!(super::AccountSlot::parse("Default").is_none());
    assert!(super::AccountSlot::parse("work").is_some());
}
