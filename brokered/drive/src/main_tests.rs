//! Unit tests for `magnus-drive`: manifest parity, query escaping, multipart
//! framing, Google Docs structured text extraction, and Sheets row validation.

use super::*;
use magnus_brokered_kit::schema;

#[test]
fn every_tool_is_classed_in_the_manifest_and_self_writes_declare_reach() {
    let m: toml::Table = include_str!("../../../catalog/google-drive.toml").parse().unwrap();
    let classed = m["tools"].as_table().unwrap();
    let reach = m["reach"].as_table().unwrap();
    let mut names: Vec<&str> = classed.keys().map(String::as_str).collect();
    let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
    names.sort();
    listed.sort();
    assert_eq!(names, listed, "brokered/drive tools and catalog/google-drive.toml [tools] must match 1:1");
    for (name, risk) in classed {
        if risk.as_str() == Some("reversible_write") {
            assert_eq!(reach.get(name).and_then(|v| v.as_str()), Some("self"), "{name} stays in the person's own Drive");
        }
    }
    for t in tools() {
        assert_eq!((t.input["type"].as_str(), t.output["type"].as_str()), (Some("object"), Some("object")), "{}", t.name);
    }
}

#[test]
fn drive_queries_escape_quotes_and_reject_path_traversal_ids() {
    let q = format_search_query("Q4 'Board' Deck", Some("folder_123"));
    assert_eq!(q, "trashed = false and (name contains 'Q4 \\'Board\\' Deck' or fullText contains 'Q4 \\'Board\\' Deck') and 'folder_123' in parents");
    assert_eq!(checked_id(&json!({ "file_id": "1AbC_-9xYz" }), "file_id").unwrap(), "1AbC_-9xYz");
    for bad in ["", "../etc/passwd", "abc/def", "abc?alt=media", "id with spaces"] {
        assert!(checked_id(&json!({ "file_id": bad }), "file_id").is_err(), "{bad}");
    }
}

#[test]
fn docs_extraction_and_multipart_upload_match_tool_schemas() {
    let doc = json!({
        "documentId": "doc1",
        "title": "Board Memo",
        "body": {
            "content": [
                { "paragraph": { "elements": [{ "textRun": { "content": "Summary line.\n" } }] } },
                { "table": { "tableRows": [{ "tableCells": [
                    { "content": [{ "paragraph": { "elements": [{ "textRun": { "content": "Metric\n" } }] } }] },
                    { "content": [{ "paragraph": { "elements": [{ "textRun": { "content": "120k\n" } }] } }] }
                ] }] } }
            ]
        }
    });
    let txt = docs_sheets::extract_doc_text(&doc);
    assert_eq!(txt, "Summary line.\nMetric\t120k\n");

    let row = file_row(&json!({ "id": "f1", "name": "Notes.md", "mimeType": "text/markdown", "size": "42" }));
    let item_schema = tools().into_iter().find(|t| t.name == "get_file_metadata").unwrap().output;
    schema::check(&item_schema, &row).unwrap();

    let (ctype, raw) = build_multipart(&json!({ "name": "Notes.md" }), "text/markdown", b"# Hello");
    assert!(ctype.starts_with("multipart/related; boundary="));
    assert!(String::from_utf8(raw).unwrap().contains("# Hello"));

    assert_eq!(docs_sheets::checked_rows(&json!({ "values": [["A", 1], ["B", 2]] })).unwrap().len(), 2);
    assert!(docs_sheets::checked_rows(&json!({ "values": [] })).is_err());
}
