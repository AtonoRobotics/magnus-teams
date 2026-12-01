use crate::docs_sheets::{checked_rows, extract_doc_text};
use crate::drive::{build_multipart, checked_id, format_search_query};
use crate::tools;
use serde_json::json;
use std::collections::BTreeSet;

#[test]
fn every_tool_is_classed_in_the_manifest() {
    let m: toml::Table = include_str!("../../../catalog/google.toml").parse().unwrap();
    let mut classed: Vec<&str> = m["tools"].as_table().unwrap().keys().map(String::as_str).collect();
    let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
    let unique: BTreeSet<&str> = listed.iter().copied().collect();
    assert_eq!(unique.len(), listed.len(), "duplicate tool name in magnus-google-workspace");
    classed.sort();
    listed.sort();
    assert_eq!(classed, listed);
}

#[test]
fn every_tool_has_object_schemas() {
    let ts = tools();
    assert_eq!(ts.len(), 73);
    for t in &ts {
        assert_eq!(t.input["type"], "object", "{}", t.name);
        assert_eq!(t.output["type"], "object", "{}", t.name);
    }
}

#[test]
fn drive_docs_sheets_helpers_validate_and_parse() {
    assert_eq!(
        format_search_query("Q3 'sales'", Some("folder123")),
        "trashed = false and (name contains 'Q3 \\'sales\\'' or fullText contains 'Q3 \\'sales\\'') and 'folder123' in parents"
    );
    assert!(checked_id(&json!({ "file_id": "../bad" }), "file_id").is_err());
    assert_eq!(checked_id(&json!({ "file_id": "abc_123-XYZ" }), "file_id").unwrap(), "abc_123-XYZ");
    let (ctype, raw) = build_multipart(&json!({ "name": "a.txt" }), "text/plain", b"hello");
    assert!(ctype.contains("multipart/related"));
    assert!(String::from_utf8_lossy(&raw).contains("hello"));
    let doc = json!({ "body": { "content": [{ "paragraph": { "elements": [{ "textRun": { "content": "Hello\n" } }] } }] } });
    assert_eq!(extract_doc_text(&doc), "Hello\n");
    assert!(checked_rows(&json!({ "values": [] })).is_err());
    assert_eq!(checked_rows(&json!({ "values": [["A", 1]] })).unwrap().len(), 1);
}
