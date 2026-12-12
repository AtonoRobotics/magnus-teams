//! Redoing one element: the model gets the element, the file's other words
//! and the ask, and its answer comes back as the element in the file's own
//! structure, checked, and not saved.
use super::super::tool::written;
use super::super::Format;
use crate::admin_app::tests::{server_with, Server};
use axum::Router;
use magnus_adapter_proto::{self as proto, Block, Event, Request, Usage};
use reqwest::Method;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The model: answers every call with `reply` and keeps what it was asked.
#[derive(Clone, Default)]
struct Fake {
    reply: Arc<Mutex<String>>,
    asked: Arc<Mutex<String>>,
}

impl Fake {
    fn says(&self, text: &str) {
        *self.reply.lock().unwrap() = text.to_string();
    }
    fn asked(&self) -> String {
        self.asked.lock().unwrap().clone()
    }
}

async fn answer(f: Fake, req: Request, mut sink: proto::Sink) -> anyhow::Result<()> {
    match req {
        Request::Quote { .. } => sink.send(&Event::Quote { input_usd: 0.0, output_usd: 0.01 }).await,
        Request::EstimatePrompt(_) => sink.send(&Event::PromptSize { input_tokens: 10 }).await,
        Request::Complete(p) => {
            let said: String = p.messages.iter().flat_map(|m| m.content.iter()).filter_map(|b| if let Block::Text { text } = b { Some(text.clone()) } else { None }).collect();
            *f.asked.lock().unwrap() = format!("{}\n{said}", p.system);
            sink.send(&Event::Usage(Usage { input_tokens: 10, output_tokens: 10, cache_read_tokens: 0, cache_write_tokens: 0, cost_usd: 0.001 })).await?;
            let text = f.reply.lock().unwrap().clone();
            sink.send(&Event::Text { text }).await?;
            sink.send(&Event::ServedModel { id: p.model }).await?;
            sink.send(&Event::Done { stop: "end".into() }).await
        }
        _ => sink.error(proto::ErrorClass::InvalidRequest, "not served here").await,
    }
}

/// The server, with the fake as its default model's adapter ("a").
async fn server() -> (Server, Fake) {
    let s = server_with("", |_| Router::new()).await;
    let f = Fake::default();
    let socket = std::env::temp_dir().join(format!("redo-{}.sock", crate::kernel::new_id("a")));
    let (g, path) = (f.clone(), socket.clone());
    tokio::spawn(async move { proto::serve(&path, move |req, sink| answer(g.clone(), req, sink)).await });
    while !socket.exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    s.k.adapters.install_served("a", socket).await;
    (s, f)
}

async fn call(s: &Server, who: &str, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    let t = s.token(who).await;
    s.call(&t, method, path, body).await
}

/// A file Magnus wrote from `content`, added as `name`.
async fn made(s: &Server, name: &str, format: Format, content: Value) -> String {
    use base64::Engine;
    let bytes = written(format, "Plan", &content).unwrap().bytes().to_vec();
    let file = base64::engine::general_purpose::STANDARD.encode(bytes);
    let (st, v) = call(s, "sam", Method::POST, "/v1/artifacts", Some(json!({ "name": name, "file": file }))).await;
    assert_eq!(st, 200, "{v}");
    v["id"].as_str().unwrap().to_string()
}

fn para(text: &str) -> Value {
    json!({ "blocks": [{ "type": "para", "runs": [{ "text": text }] }] })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_documents_block_comes_back_redone_and_unsaved() {
    let (s, f) = server().await;
    let id = made(&s, "Plan.docx", Format::Docx, json!({ "blocks": [{ "type": "heading", "level": 1, "runs": [{ "text": "Plan" }] }, { "type": "para", "runs": [{ "text": "We will build the east wing over a long period of time." }] }] })).await;
    f.says("Here it is:\n```json\n{\"blocks\": [{\"type\": \"para\", \"runs\": [{\"text\": \"We build the east wing \"}, {\"text\": \"by March.\", \"bold\": true}]}]}\n```");
    let body = json!({ "element": para("We will build the east wing over a long period of time."), "around": "Plan", "ask": "shorter, with the date" });
    let (st, v) = call(&s, "sam", Method::POST, &format!("/v1/artifacts/{id}/redo"), Some(body)).await;
    assert_eq!(st, 200, "{v}");
    let runs = &v["element"]["blocks"][0]["runs"];
    assert_eq!((runs[0]["text"].as_str(), runs[1]["bold"].as_bool()), (Some("We build the east wing "), Some(true)), "{v}");
    let asked = f.asked();
    assert!(
        asked.contains("shorter, with the date") && asked.contains("over a long period") && asked.contains("\"Plan\""),
        "the model was not given the element, the file and the ask: {asked}"
    );
    let (_, a) = call(&s, "sam", Method::GET, &format!("/v1/artifacts/{id}"), None).await;
    assert_eq!(a["artifact"]["version"].as_u64(), Some(1), "a redo is not saved until the person saves: {a}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slide_and_a_cell_come_back_in_their_own_structure() {
    let (s, f) = server().await;
    let deck = made(
        &s,
        "Talk.pptx",
        Format::Pptx,
        json!({ "slides": [{ "title": "Why", "body": [{ "runs": [{ "text": "Cost" }], "bullet": true }, { "runs": [{ "text": "Time" }], "bullet": true }] }] }),
    )
    .await;
    f.says(r#"{"title": "Why now", "body": [{"runs": [{"text": "Cost falls"}], "bullet": true}, {"runs": [{"text": "Time saved"}], "bullet": true}, {"runs": [{"text": "Fewer errors"}], "bullet": true}]}"#);
    let (st, v) = call(
        &s,
        "sam",
        Method::POST,
        &format!("/v1/artifacts/{deck}/redo"),
        Some(json!({ "element": { "slides": [{ "layout": "bullets", "title": "Why", "body": [{ "runs": [{ "text": "Cost" }], "bullet": true }, { "runs": [{ "text": "Time" }], "bullet": true }] }] } })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let slide = &v["element"]["slides"][0];
    assert_eq!((slide["layout"].as_str(), slide["body"].as_array().map(Vec::len)), (Some("bullets"), Some(3)), "a slide on its own is the one slide, laid out: {v}");
    let book = made(&s, "Budget.xlsx", Format::Xlsx, json!({ "sheets": [{ "name": "Budget", "rows": [["Item", "Cost"], ["Rent", "100"], ["Total", ""]] }] })).await;
    f.says("=SUM(B2:B2)");
    let (st, v) =
        call(&s, "sam", Method::POST, &format!("/v1/artifacts/{book}/redo"), Some(json!({ "element": { "cell": "" }, "around": "column Cost, row Total", "ask": "the total" })))
            .await;
    assert_eq!((st, v["element"]["cell"].as_str()), (200, Some("=SUM(B2:B2)")), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_an_element_or_not_theirs_is_refused() {
    let (s, f) = server().await;
    let id = made(&s, "Plan.docx", Format::Docx, para("Scope.")).await;
    let path = format!("/v1/artifacts/{id}/redo");
    let (st, _) = call(&s, "sam", Method::POST, &path, Some(json!({ "element": { "blocks": [] } }))).await;
    assert_eq!(st, 400, "an element with no blocks");
    let (st, _) = call(&s, "mo", Method::POST, &path, Some(json!({ "element": para("Scope.") }))).await;
    assert_eq!(st, 404, "another person's artifact");
    f.says("I would rather not.");
    let (st, v) = call(&s, "sam", Method::POST, &path, Some(json!({ "element": para("Scope.") }))).await;
    assert_eq!(st, 502, "an answer that is not the element: {v}");
    let page = made(&s, "Page.html", Format::Html, json!("<p>Hi</p>")).await;
    let (st, _) = call(&s, "sam", Method::POST, &format!("/v1/artifacts/{page}/redo"), Some(json!({ "element": para("Hi") }))).await;
    assert_eq!(st, 400, "a page is changed whole");
}
