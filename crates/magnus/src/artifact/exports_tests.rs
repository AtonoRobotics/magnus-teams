//! Exports through the app's routes: a table as Excel, a block as Word, an
//! answer as Word, each made on the server and downloaded by its maker alone.
use crate::admin_app::tests::{server_with, Server};
use crate::artifact::ooxml::tests::unzip;
use axum::Router;
use serde_json::{json, Value};

async fn bytes(s: &Server, token: &str, path: &str) -> (u16, Vec<u8>) {
    let r = reqwest::Client::new().get(format!("{}{path}", s.base)).bearer_auth(token).send().await.unwrap();
    (r.status().as_u16(), r.bytes().await.unwrap().to_vec())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_table_and_a_block_export_as_office_files_for_their_maker() {
    let s = server_with("", |_| Router::new()).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);

    let rows = json!([["Week", "Loads"], ["1", "12"]]);
    let (st, v) = s.post(&sam, "/v1/exports", json!({ "format": "xlsx", "title": "Loads", "rows": rows })).await;
    assert_eq!((st, v["name"].clone()), (200, json!("loads.xlsx")), "{v}");
    let path = format!("/v1/exports/{}", v["id"].as_str().unwrap());
    assert_eq!(bytes(&s, &mo, &path).await.0, 404, "mo downloaded sam's file");
    let (st, file) = bytes(&s, &sam, &path).await;
    assert_eq!(st, 200);
    let book = crate::artifact::ooxml::xlsx::read(&file).expect("a spreadsheet");
    assert_eq!(book.sheets[0].rows[1][1].v, "12");

    let block = "```magnus-ui\ntable columns=Name,Score\n  row Ada,3\n```\n";
    let (st, v) = s.post(&sam, "/v1/exports", json!({ "format": "docx", "title": "Scores", "text": block })).await;
    assert_eq!(st, 200, "{v}");
    let (_, file) = bytes(&s, &sam, &format!("/v1/exports/{}", v["id"].as_str().unwrap())).await;
    assert!(unzip(&file)["word/document.xml"].contains("Ada"));

    assert_eq!(s.post(&sam, "/v1/exports", json!({ "format": "xlsx", "text": "hi" })).await.0, 400, "text is not a table");
    assert_eq!(s.post(&sam, "/v1/exports", json!({ "format": "docx" })).await.0, 400, "nothing to export");
    s.done().await;
}

/// An answer exports as Word and as Markdown from the same route, which
/// was Markdown alone.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_exports_as_word() {
    let s = server_with("", |_| Router::new()).await;
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 1, "max_actions": 1, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
    let ev = |v: Value| serde_json::from_value::<crate::events::Ev>(v).unwrap();
    s.k.emit(
        "person:sam",
        ev(json!({ "kind": "task_created", "task": "t1", "run": "r1", "person": "sam", "text": "Plan the pilot", "config": config, "chat": { "thread": "th1", "turn": true } })),
    )
    .await
    .unwrap();
    s.k.emit("person:sam", ev(json!({ "kind": "completed", "run": "r1", "summary": "## Pilot\n\n- Book **trucks**" }))).await.unwrap();
    let sam = s.token("sam").await;

    let (st, file) = bytes(&s, &sam, "/v1/chat/th1/entries/a:t1/export?format=docx").await;
    assert_eq!(st, 200, "{}", String::from_utf8_lossy(&file));
    let doc = &unzip(&file)["word/document.xml"];
    assert!(doc.contains(r#"<w:pStyle w:val="Heading2"/>"#) && doc.contains("trucks"), "{doc}");
    let (st, md) = bytes(&s, &sam, "/v1/chat/th1/entries/a:t1/export").await;
    assert_eq!(st, 200);
    assert!(String::from_utf8_lossy(&md).contains("Book **trucks**"));
    assert_eq!(bytes(&s, &sam, "/v1/chat/th1/entries/a:t1/export?format=xlsx").await.0, 400);
    s.done().await;
}
