use super::*;

#[test]
fn validates_node_refs_and_keys_strictly() {
    assert!(validate_node_ref("atspi:1.2:0").is_ok());
    assert!(validate_node_ref("cdp:42").is_ok());
    assert!(validate_node_ref("").is_err());
    assert!(validate_node_ref("bad:1").is_err());
    assert!(validate_node_ref("atspi:../etc").is_err());
    assert!(validate_node_ref("cdp:1;rm").is_err());

    assert!(validate_keys("Return").is_ok());
    assert!(validate_keys("ctrl+c").is_ok());
    assert!(validate_keys("ctrl+shift+Tab").is_ok());
    assert!(validate_keys("").is_err());
    assert!(validate_keys("a;b").is_err());
    assert!(validate_keys("ctrl+").is_err());
    assert!(validate_keys("ctrl c").is_err());
    assert!(validate_keys("a+b+c+d+e+f+g").is_err());
}

#[test]
fn redacts_password_fields_otp_and_api_tokens() {
    let tree = json!({
        "ok": true,
        "title": "Sign in bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTYifQ.signature12345",
        "nodes": [
            {
                "ref": "atspi:1:0",
                "role": "password-text",
                "name": "hunter2-secret",
                "label": "Password",
                "value": "hunter2-secret"
            },
            {
                "ref": "cdp:2",
                "role": "textbox",
                "label": "Verification Code (2FA)",
                "value": "482913"
            },
            {
                "ref": "cdp:3",
                "role": "paragraph",
                "text": "API key: sk-proj-abcdef1234567890ghp and AIzaSyD1234567890abcd and ghp_1234567890abcdef"
            },
            {
                "ref": "atspi:1:1",
                "role": "spinbutton",
                "label": "Spinner count",
                "value": "42"
            },
            {
                "ref": "cdp:4",
                "role": "button",
                "label": "Pin tab",
                "text": "Pin tab"
            }
        ]
    });

    let clean = redact_and_cap_tree(tree, 50);
    let serialized = serde_json::to_string(&clean).unwrap();
    assert!(!serialized.contains("hunter2-secret"));
    assert!(!serialized.contains("482913"));
    assert!(!serialized.contains("sk-proj-abcdef1234567890ghp"));
    assert!(!serialized.contains("AIzaSyD1234567890abcd"));
    assert!(!serialized.contains("ghp_1234567890abcdef"));
    assert!(!serialized.contains("signature12345"));
    assert_eq!(clean["nodes"][3]["value"], "42");
    assert_eq!(clean["nodes"][4]["text"], "Pin tab");
    assert_eq!(clean["nodes"][0]["value"], REDACTED_PLACEHOLDER);
    assert_eq!(clean["nodes"][0]["redacted"], true);
    assert_eq!(clean["nodes"][1]["value"], REDACTED_PLACEHOLDER);
}

#[test]
fn caps_nodes_and_long_text() {
    let nodes: Vec<Value> = (0..10)
        .map(|i| {
            json!({
                "ref": format!("cdp:{i}"),
                "role": "button",
                "text": "x".repeat(400),
            })
        })
        .collect();
    let out = redact_and_cap_tree(json!({ "ok": true, "nodes": nodes }), 3);
    let arr = out["nodes"].as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert_eq!(out["truncated"], true);
    assert_eq!(out["total_nodes"], 10);
    assert!(arr[0]["text"].as_str().unwrap().len() <= MAX_TEXT_BYTES);
}
