//! End-to-end tests for self-shrinking approval proposals and verified pattern rules.

use crate::events::Ev;
use crate::inbox::Answer;
use crate::rule_effects::PERSON_RULE;
use axum::Router;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn inbox_card_and_resolve_synthesize_verified_pattern_rules_and_reject_forged_ones() {
    let s = crate::admin_app::tests::server_with("", |_| Router::new()).await;
    let alice = s.k.person("mo").unwrap();
    let cfg = json!({
        "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 10,
        "budget": { "max_model_calls": 5, "max_actions": 5, "max_usd": 5.0 },
        "verifier": false, "instructions": "", "harness": ""
    });
    s.k.emit("person:mo", serde_json::from_value(json!({ "kind": "task_created", "task": "t_pat", "run": "r_pat", "person": "mo", "text": "Go.", "config": cfg })).unwrap())
        .await
        .unwrap();

    // 1. Corporate email ask offers exact + domain:@acme.example.
    let details_corp = json!({
        "call_id": "c1",
        "tool": "gmail__send",
        "app": "gmail",
        "app_title": "Gmail",
        "risk": "irreversible",
        "audience": "public",
        "ask_destinations": ["alice@acme.example"],
        "input": { "to": "alice@acme.example", "subject": "Update", "body": "Hi" },
        "input_hash": "h1",
        "reason": "outside_request",
        "rule": crate::asks::OUTSIDE_REQUEST,
        "why": "new sender",
        "taint": { "untrusted": false, "private": false },
    });
    s.k.emit(
        "kernel",
        Ev::Item {
            id: "i_corp".into(),
            item_kind: "approval".into(),
            task: Some("t_pat".into()),
            run: Some("r_pat".into()),
            person: "mo".into(),
            summary: "Send email to alice@acme.example".into(),
            details: details_corp,
        },
    )
    .await
    .unwrap();

    let corp_card = s.k.read(|st| crate::asks::card(st, &alice, &st.inbox.items()["i_corp"]));
    let corp_ids: Vec<&str> = corp_card["always_patterns"].as_array().unwrap().iter().filter_map(|p| p["id"].as_str()).collect();
    assert_eq!(corp_ids, vec!["exact", "domain:@acme.example"]);

    // Forged public pattern_id or unknown pattern_id is refused.
    assert!(matches!(s.k.respond(&alice, "i_corp", &json!({ "decision": "approve", "scope": "always", "pattern_id": "domain:@gmail.com" })).await.unwrap(), Answer::Invalid(_)));
    assert!(matches!(s.k.respond(&alice, "i_corp", &json!({ "decision": "approve", "scope": "always", "pattern_id": "bogus:*" })).await.unwrap(), Answer::Invalid(_)));
    // Edited input is never promoted to scope=always.
    assert!(matches!(
        s.k.respond(&alice, "i_corp", &json!({ "decision": "approve", "scope": "always", "edited_input": { "subject": "Edited" } })).await.unwrap(),
        Answer::Invalid(_)
    ));

    // Approving with pattern_id="domain:@acme.example" commits an accepted verified rule.
    assert!(matches!(s.k.respond(&alice, "i_corp", &json!({ "decision": "approve", "scope": "always", "pattern_id": "domain:@acme.example" })).await.unwrap(), Answer::Ok));

    let facts = crate::policy::ToolFacts { name: "gmail__send", app: "gmail", risk: crate::tools::Risk::Irreversible, audience: crate::tools::Audience::Public };
    let rules = s.k.rules_for("mo");
    let saved = rules.iter().find(|r| r.live() && r.compiled.as_ref().is_some_and(|c| c.destinations == vec!["@acme.example"])).expect("expected accepted @acme.example rule");
    let compiled = saved.compiled.as_ref().unwrap();
    assert!(crate::rules::allow_covers(compiled, &alice, &facts, &["carol@acme.example".into()]));
    assert!(!crate::rules::allow_covers(compiled, &alice, &facts, &["eve@evil.example".into()]));
    assert!(!crate::rules::allow_covers(compiled, &alice, &facts, &["a@evil.com@acme.example".into()]));

    // 2. Public Gmail ask emits ONLY "exact" (no @gmail.com pattern).
    let details_pub = json!({
        "call_id": "c2",
        "tool": "gmail__send",
        "app": "gmail",
        "risk": "irreversible",
        "ask_destinations": ["bob@gmail.com"],
        "input": { "to": "bob@gmail.com" },
        "input_hash": "h2",
        "reason": "outside_request",
        "rule": crate::asks::OUTSIDE_REQUEST,
        "why": "new sender",
        "taint": { "untrusted": false, "private": false },
    });
    s.k.emit(
        "kernel",
        Ev::Item {
            id: "i_pub".into(),
            item_kind: "approval".into(),
            task: Some("t_pat".into()),
            run: Some("r_pat".into()),
            person: "mo".into(),
            summary: "Send email to bob@gmail.com".into(),
            details: details_pub,
        },
    )
    .await
    .unwrap();
    let pub_card = s.k.read(|st| crate::asks::card(st, &alice, &st.inbox.items()["i_pub"]));
    let pub_ids: Vec<&str> = pub_card["always_patterns"].as_array().unwrap().iter().filter_map(|p| p["id"].as_str()).collect();
    assert_eq!(pub_ids, vec!["exact"]);

    // 3. Payments & untrusted-computer asks emit empty always_patterns and refuse scope=always.
    let details_pay = json!({
        "call_id": "c3", "tool": "stripe__charge", "app": "payments", "risk": "financial",
        "ask_destinations": ["vendor@acme.example"], "rule": crate::payments::MONEY_RULE,
        "taint": { "untrusted": false, "private": false },
    });
    let details_comp = json!({
        "call_id": "c4", "tool": "computer_click", "app": "computer", "risk": "irreversible",
        "ask_destinations": ["acme.example"], "rule": format!("{PERSON_RULE}r1"),
        "taint": { "untrusted": true, "private": false },
    });
    for (id, det) in [("i_pay", details_pay), ("i_comp", details_comp)] {
        s.k.emit(
            "kernel",
            Ev::Item {
                id: id.into(),
                item_kind: "approval".into(),
                task: Some("t_pat".into()),
                run: Some("r_pat".into()),
                person: "mo".into(),
                summary: "Blocked always".into(),
                details: det,
            },
        )
        .await
        .unwrap();
        let card = s.k.read(|st| crate::asks::card(st, &alice, &st.inbox.items()[id]));
        assert_eq!(card["always_patterns"].as_array().unwrap().len(), 0, "{id} should offer no always_patterns");
    }

    s.done().await;
}
