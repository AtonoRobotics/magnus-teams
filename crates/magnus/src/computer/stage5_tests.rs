use super::testing::{person, server};
use super::virtual_display::{sanitize_host_semantic_tree, validate_semantic_act_input, REDACTED_PLACEHOLDER};
use super::{wake, Change};
use crate::events::Ev;
use crate::start::{Origin, Start};
use serde_json::json;

#[test]
fn host_redaction_scrubs_passwords_otp_tokens_and_preserves_safe_buttons() {
    let raw = json!({
        "ok": true,
        "title": "Admin sk-proj-1234567890abcdef and Bearer token_secret_987654321",
        "nodes": [
            {
                "ref": "atspi:0.1",
                "role": "password-text",
                "name": "my-secret-pw",
                "label": "Password",
                "value": "my-secret-pw"
            },
            {
                "ref": "cdp:0:2",
                "role": "textbox",
                "input_type": "password",
                "label": "Confirm Password",
                "value": "hunter2"
            },
            {
                "ref": "cdp:0:3",
                "role": "textbox",
                "label": "Two-factor Verification Code",
                "value": "741852"
            },
            {
                "ref": "cdp:0:4",
                "role": "paragraph",
                "text": "Keys AIzaSyD1234567890abcd ghp_1234567890abcdef password=inlinepass eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTYifQ.signature12345"
            },
            {
                "ref": "cdp:0:5",
                "role": "textbox",
                "text": "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA..."
            },
            {
                "ref": "atspi:0.6",
                "role": "spinbutton",
                "label": "Spinner count",
                "value": "42"
            },
            {
                "ref": "cdp:0:7",
                "role": "button",
                "label": "Pin tab",
                "text": "Pin tab"
            },
            {
                "ref": "cdp:0:8",
                "role": "paragraph",
                "text": "y".repeat(400)
            }
        ]
    });

    let sanitized = sanitize_host_semantic_tree(raw, 8);
    assert_eq!(sanitized["host_sanitized"], true);
    assert_eq!(sanitized["redacted_fields_present"], true);
    let dumped = serde_json::to_string(&sanitized).unwrap();
    for secret in [
        "sk-proj-1234567890abcdef",
        "token_secret_987654321",
        "my-secret-pw",
        "hunter2",
        "741852",
        "AIzaSyD1234567890abcd",
        "ghp_1234567890abcdef",
        "inlinepass",
        "signature12345",
        "MIIEowIBAAKCAQEA",
    ] {
        assert!(!dumped.contains(secret), "leaked secret {secret}");
    }
    assert_eq!(sanitized["nodes"][0]["value"], REDACTED_PLACEHOLDER);
    assert_eq!(sanitized["nodes"][0]["redacted"], true);
    assert_eq!(sanitized["nodes"][1]["value"], REDACTED_PLACEHOLDER);
    assert_eq!(sanitized["nodes"][2]["value"], REDACTED_PLACEHOLDER);
    assert_eq!(sanitized["nodes"][5]["value"], "42");
    assert_eq!(sanitized["nodes"][6]["text"], "Pin tab");
    assert!(sanitized["nodes"][7]["text"].as_str().unwrap().len() <= 256);

    let truncated = sanitize_host_semantic_tree(
        json!({
            "ok": true,
            "nodes": [
                { "ref": "cdp:0:1", "role": "button", "text": "One" },
                { "ref": "cdp:0:2", "role": "button", "text": "Two" },
                { "ref": "cdp:0:3", "role": "button", "text": "Three" }
            ]
        }),
        2,
    );
    assert_eq!(truncated["truncated"], true);
    assert_eq!(truncated["total_nodes"], 3);
    assert_eq!(truncated["nodes"].as_array().unwrap().len(), 2);
}

#[test]
fn validate_semantic_act_input_enforces_strict_bounds() {
    assert!(validate_semantic_act_input(&json!({
        "action": "click",
        "node_ref": "atspi:0.1.2"
    }))
    .is_ok());
    assert!(validate_semantic_act_input(&json!({
        "action": "set_value",
        "node_ref": "cdp:0:14",
        "text": "hello world"
    }))
    .is_ok());
    assert!(validate_semantic_act_input(&json!({
        "action": "press_key",
        "keys": "ctrl+shift+Tab"
    }))
    .is_ok());

    for bad in [
        json!({ "action": "exec", "node_ref": "cdp:0:1" }),
        json!({ "action": "click" }),
        json!({ "action": "click", "node_ref": "cdp:../bad" }),
        json!({ "action": "click", "node_ref": "atspi:1;rm" }),
        json!({ "action": "set_value", "node_ref": "cdp:0:1" }),
        json!({ "action": "set_value", "node_ref": "cdp:0:1", "text": "bad\0nul" }),
        json!({ "action": "set_value", "node_ref": "cdp:0:1", "text": "x".repeat(4097) }),
        json!({ "action": "press_key" }),
        json!({ "action": "press_key", "keys": "ctrl+c;id" }),
        json!({ "action": "press_key", "keys": "a+b+c+d+e+f+g" }),
    ] {
        assert!(validate_semantic_act_input(&bad).is_err(), "should reject {bad}");
    }
}

#[test]
fn computer_command_on_validates_displays_and_isolates_virtual_shots() {
    let fg = crate::boundary::computer_command_on(":0", "computer_screenshot", &json!({})).unwrap();
    assert!(fg.contains("export DISPLAY=:0;"));
    assert!(fg.contains("magnus-desktop start"));
    assert!(fg.contains("/tmp/magnus-shot.png"));

    let bg = crate::boundary::computer_command_on(":10", "computer_screenshot", &json!({})).unwrap();
    assert!(bg.contains("export DISPLAY=:10;"));
    assert!(bg.contains("magnus-desktop virtual-start :10"));
    assert!(bg.contains("/tmp/magnus-shot-10.png"));

    let bg_max = crate::boundary::computer_command_on(":25", "computer_key", &json!({ "keys": "Return" })).unwrap();
    assert!(bg_max.contains("magnus-desktop virtual-start :25"));
    assert!(bg_max.contains("/tmp/magnus-shot-25.png"));

    for bad in [":1", ":9", ":26", "0", ":10;id"] {
        assert!(crate::boundary::computer_command_on(bad, "computer_screenshot", &json!({})).is_err(), "should reject bad display {bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn background_runs_use_virtual_displays_during_foreground_takeover() {
    let s = server().await;
    s.k.reconcile_computers().await;
    let id = s.computers_of(&person("mo"))[0].id.clone();
    let mo = s.k.person("mo").unwrap();

    // Seed an active foreground Task run and an active unattended Background run.
    let ready_fg = s.k.admit(Start::new("mo", "interactive task", Origin::Request { by: "mo".into() })).await.unwrap();
    let fg_run = ready_fg.run.clone();
    let (fg_actors, fg_evs): (Vec<String>, Vec<Ev>) = ready_fg.events().into_iter().unzip();
    s.k.emit_all(fg_actors.iter().map(String::as_str).zip(fg_evs).collect()).await.unwrap();

    let mut ready_bg = s.k.admit(Start::new("mo", "nightly review", Origin::Background)).await.unwrap();
    let (bg_task, bg_run) = (ready_bg.task.clone(), ready_bg.run.clone());
    ready_bg.after("kernel", Ev::ReviewWoken { run: bg_run.clone(), task: bg_task, person: "mo".into(), reason: "stage5".into() });
    let (bg_actors, bg_evs): (Vec<String>, Vec<Ev>) = ready_bg.events().into_iter().unzip();
    s.k.emit_all(bg_actors.iter().map(String::as_str).zip(bg_evs).collect()).await.unwrap();

    // User takes control of foreground desktop :0.
    s.k.start_takeover(&mo, &id).await.unwrap();
    let events = s.k.log.load().await.unwrap();
    let takeover_runs = events
        .iter()
        .find_map(|e| match &e.ev {
            Ev::Computer(Change::TakeoverStarted { runs, .. }) => Some(runs.clone()),
            _ => None,
        })
        .unwrap();
    assert!(takeover_runs.contains(&fg_run), "foreground run missing from takeover: {takeover_runs:?}");
    assert!(!takeover_runs.contains(&bg_run), "background run must not be swept into :0 takeover");

    // Foreground calls must be refused during takeover.
    let fg_shot = s.k.computer_tool(&fg_run, "computer_screenshot", &json!({})).await.unwrap().unwrap();
    assert!(fg_shot.1 && fg_shot.0.contains("A person has control"));
    let fg_tree = s.k.computer_tool(&fg_run, "computer_ui_tree", &json!({})).await.unwrap().unwrap();
    assert!(fg_tree.1 && fg_tree.0.contains("A person has control"));

    // Background run executes semantic UI tree, semantic UI act, and pixel screenshot on :10 without blocking.
    let bg_tree = s.k.computer_tool(&bg_run, "computer_ui_tree", &json!({ "max_nodes": 50 })).await.unwrap().unwrap();
    assert!(!bg_tree.1, "background semantic tree failed: {}", bg_tree.0);
    assert!(!bg_tree.0.contains("raw-guest-leak"), "host redaction missed secret");
    assert!(bg_tree.0.contains("\"host_sanitized\":true"));
    assert_eq!(s.asked("display_alloc").len(), 1);

    let bg_act = s.k.computer_tool(&bg_run, "computer_ui_act", &json!({ "action": "click", "node_ref": "atspi:0.1" })).await.unwrap().unwrap();
    assert!(!bg_act.1, "background ui_act failed: {}", bg_act.0);
    assert_eq!(s.asked("display_alloc").len(), 1, "display :10 should be reused");

    let bg_shot = s.k.computer_tool(&bg_run, "computer_screenshot", &json!({})).await.unwrap().unwrap();
    assert!(!bg_shot.1, "background screenshot failed: {}", bg_shot.0);
    assert_eq!(s.asked("display_alloc").len(), 1);
    assert!(s.asked("read").iter().any(|r| r["path"] == "/tmp/magnus-shot-10.png"), "expected :10 screenshot path, got {:?}", s.asked("read"));
    assert!(wake::last_screen(&id).is_none(), "background :10 capture must not overwrite :0 keep_screen preview");

    let bg_state = s.k.read(|st| st.runs.get(&bg_run).unwrap().clone());
    assert!(!s.k.computer_held(&bg_state));

    // Releasing the lease sends display_release and frees :10 for the next background run.
    s.k.release_virtual_display(&bg_run).await;
    assert_eq!(s.asked("display_release").len(), 1);
    assert_eq!(s.asked("display_release")[0]["display"], ":10");

    let ready_bg2 = s.k.admit(Start::new("mo", "second review", Origin::Background)).await.unwrap();
    let bg_run2 = ready_bg2.run.clone();
    let (bg2_actors, bg2_evs): (Vec<String>, Vec<Ev>) = ready_bg2.events().into_iter().unzip();
    s.k.emit_all(bg2_actors.iter().map(String::as_str).zip(bg2_evs).collect()).await.unwrap();
    let bg2_tree = s.k.computer_tool(&bg_run2, "computer_ui_tree", &json!({})).await.unwrap().unwrap();
    assert!(!bg2_tree.1);
    assert_eq!(s.asked("display_alloc").len(), 2);
    assert!(bg2_tree.0.contains("\":10\""));

    s.done().await;
}

#[test]
fn semantic_tools_are_merged_and_marked_untrusted_private() {
    for name in ["computer_ui_tree", "computer_ui_act"] {
        let d = crate::tool_registry::decl(name).unwrap();
        let class = d.class.as_ref().unwrap();
        assert!(class.label.untrusted, "{name} must be untrusted");
        assert!(class.label.private, "{name} must be private");
    }
    let computer = crate::tool_registry::actions::merged("computer").unwrap();
    let actions: Vec<&str> = computer.all_actions().collect();
    assert!(actions.contains(&"computer_ui_tree"));
    assert!(actions.contains(&"computer_ui_act"));
}
