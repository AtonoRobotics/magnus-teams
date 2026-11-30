use super::*;
use serde_json::json;

#[test]
fn detects_signoff_greeting_brevity_em_dash_bullets_and_cc() {
    let before = json!({
        "cc": [],
        "body": "Dear Bob,\n\nI wanted to share a few updates — here they are:\n- Revenue grew 18% this quarter across enterprise accounts\n- Customer churn dropped below 2% after the onboarding refresh\n- We are hiring two more support engineers next month\n\nKind regards,\nSam"
    });
    let after = json!({
        "cc": "finance@acme.com",
        "body": "Hey Bob,\n\nRevenue grew 18% and churn is under 2%.\n\nBest,\nSam"
    });
    let pats = detect_patterns(&before, &after);
    let keys: Vec<&str> = pats.iter().map(|p| p.key.as_str()).collect();
    assert!(keys.contains(&"greeting:hey,"), "{keys:?}");
    assert!(keys.contains(&"signoff:best, sam"), "{keys:?}");
    assert!(keys.contains(&"style:concise"), "{keys:?}");
    assert!(keys.contains(&"style:no_em_dash"), "{keys:?}");
    assert!(keys.contains(&"style:no_bullets"), "{keys:?}");
    assert!(keys.contains(&"cc:finance@acme.com"), "{keys:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_edit_stays_silent_two_independent_edits_propose_fact_and_wrong_suppresses_same_sources() {
    let s = crate::admin_app::tests::server_with("", |_| axum::Router::new()).await;

    let before_1 = json!({ "body": "Hello Alice,\n\nAttached is the Q4 summary.\n\nKind regards,\nMo" });
    let after_1 = json!({ "body": "Hey Alice,\n\nAttached is the Q4 summary.\n\nCheers,\nMo" });

    // First edit: recorded as a single observation, never proposed yet.
    s.k.observe_edit("mo", "r1", "staged_1", "Gmail draft to alice@acme.com", &before_1, &after_1).await;
    assert_eq!(s.k.read(|st| st.onboarding.noticed_of("mo").count()), 0, "one edit must not propose a fact");

    // Re-editing the exact same handle still counts as 1 source.
    s.k.observe_edit("mo", "r1", "staged_1", "Gmail draft to alice@acme.com", &before_1, &after_1).await;
    assert_eq!(s.k.read(|st| st.onboarding.noticed_of("mo").count()), 0);

    // Second independent edit with the same greeting + sign-off pattern proposes on #/you!
    let before_2 = json!({ "body": "Dear Bob,\n\nCan we move Tuesday's call to 3pm?\n\nSincerely,\nMo" });
    let after_2 = json!({ "body": "Hey Bob,\n\nCan we move Tuesday's call to 3pm?\n\nCheers,\nMo" });
    s.k.observe_edit("mo", "r2", "staged_2", "Gmail draft to bob@acme.com", &before_2, &after_2).await;

    let proposed: Vec<_> = s.k.read(|st| st.onboarding.noticed_of("mo").cloned().collect());
    assert_eq!(proposed.len(), 2, "expected greeting + sign-off proposals: {proposed:?}");
    let signoff = proposed.iter().find(|n| n.statement == "Signs messages off with \"Cheers, Mo\".").unwrap();
    assert_eq!(signoff.sources.len(), 2);

    // Keep promotes the greeting fact into memory.
    let greeting = proposed.iter().find(|n| n.statement == "Opens messages with \"Hey,\".").unwrap();
    let kept = s.k.keep_noticed("mo", &greeting.id, None).await.unwrap().unwrap();
    assert_eq!(kept.fact, "Opens messages with \"Hey,\".");

    // Marking the sign-off Wrong suppresses re-proposing from the same two sources,
    // while a third new source can surface it again.
    s.k.wrong_noticed("mo", &signoff.id).await.unwrap().unwrap();
    s.k.observe_edit("mo", "r2", "staged_2", "Gmail draft to bob@acme.com", &before_2, &after_2).await;
    let open_after_wrong: Vec<_> = s.k.read(|st| st.onboarding.noticed_of("mo").filter(|n| n.answer.is_none()).cloned().collect());
    assert!(open_after_wrong.is_empty(), "same sources must not re-propose after Wrong");

    let before_3 = json!({ "body": "Hello Carol,\n\nSending the revised contract.\n\nBest,\nMo" });
    let after_3 = json!({ "body": "Hello Carol,\n\nSending the revised contract.\n\nCheers,\nMo" });
    s.k.observe_edit("mo", "r3", "staged_3", "Gmail draft to carol@acme.com", &before_3, &after_3).await;
    let open_after_third: Vec<_> = s.k.read(|st| st.onboarding.noticed_of("mo").filter(|n| n.answer.is_none()).cloned().collect());
    assert_eq!(open_after_third.len(), 1);
    assert_eq!(open_after_third[0].sources.len(), 3);

    s.done().await;
}
