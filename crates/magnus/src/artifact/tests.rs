//! Artifacts through the app's routes and the store: versions, merges on a
//! stale base, conflicts, privacy, and what a restart reads back.
use super::{Change, Kind, Ledger, Write, Wrote};
use crate::admin_app::tests::{server_with, Server};
use axum::Router;
use chrono::Utc;
use reqwest::Method;
use serde_json::{json, Value};

const DOC: &str = "# Plan\n\nScope: the east wing.\n\nPrice: 40,000.\n\nStart: March.\n";

async fn server() -> Server {
    server_with("", |_| Router::new()).await
}

async fn call(s: &Server, who: &str, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    let t = s.token(who).await;
    s.call(&t, method, path, body).await
}

async fn made(s: &Server, who: &str, text: &str) -> String {
    let (st, v) = call(s, who, Method::POST, "/v1/artifacts", Some(json!({ "text": text }))).await;
    assert_eq!(st, 200, "{v}");
    v["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn two_changes_on_the_same_version_merge_by_paragraph() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    let mine = DOC.replace("40,000", "42,000");
    let theirs = DOC.replace("March", "April");
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "text": mine }))).await;
    assert_eq!((st, v["version"].as_u64(), v["merged"].as_bool()), (200, Some(2), Some(false)), "{v}");
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "text": theirs }))).await;
    assert_eq!((st, v["version"].as_u64(), v["merged"].as_bool()), (200, Some(3), Some(true)), "made on version 1, it merges: {v}");
    let (_, v) = call(&s, "sam", Method::GET, &path, None).await;
    let text = v["text"].as_str().unwrap();
    assert!(text.contains("42,000") && text.contains("April"), "both changes are in it: {text}");
    let (_, v) = call(&s, "sam", Method::GET, &format!("{path}/versions/1"), None).await;
    assert_eq!(v["text"], DOC, "the first version is still read back whole");
    s.done().await;
}

#[tokio::test]
async fn a_change_to_a_part_changed_since_conflicts_and_lands_nowhere() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    assert_eq!(call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "text": DOC.replace("40,000", "42,000") }))).await.0, 200);
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "text": DOC.replace("40,000", "39,000") }))).await;
    assert_eq!((st, v["head"].as_u64()), (409, Some(2)), "{v}");
    assert_eq!(v["conflicts"].as_array().map(Vec::len), Some(1), "{v}");
    let (_, v) = call(&s, "sam", Method::GET, &path, None).await;
    assert!(v["text"].as_str().unwrap().contains("42,000"), "the conflicting change did not land");
    assert_eq!(v["artifact"]["version"], 2);
    s.done().await;
}

#[tokio::test]
async fn nobody_reaches_anyone_elses_artifact() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    assert_eq!(call(&s, "mo", Method::GET, &path, None).await.0, 404);
    assert_eq!(call(&s, "mo", Method::PUT, &path, Some(json!({ "base": 1, "text": "# Mine" }))).await.0, 404);
    assert_eq!(call(&s, "mo", Method::DELETE, &path, None).await.0, 404);
    assert_eq!(call(&s, "mo", Method::GET, "/v1/artifacts", None).await.1["artifacts"], json!([]));
    assert_eq!(call(&s, "sam", Method::GET, "/v1/artifacts", None).await.1["artifacts"][0]["title"], "Plan", "titled by its first heading");
    s.done().await;
}

#[tokio::test]
async fn what_cannot_be_drawn_or_kept_is_refused() {
    let s = server().await;
    let (st, v) = call(&s, "sam", Method::POST, "/v1/artifacts", Some(json!({ "text": "```magnus-ui\nmarquee hi\n```\n" }))).await;
    assert_eq!(st, 400, "an unknown element does not draw: {v}");
    let (st, _) = call(&s, "sam", Method::POST, "/v1/artifacts", Some(json!({ "text": "```magnus-html\n<p>x</p>\n```\n" }))).await;
    assert_eq!(st, 400, "HTML stays in answers");
    let big = "a".repeat(super::MAX_ARTIFACT_BYTES + 1);
    assert_eq!(call(&s, "sam", Method::POST, "/v1/artifacts", Some(json!({ "text": big }))).await.0, 400);
    s.done().await;
}

#[tokio::test]
async fn a_restart_reads_every_version_back_from_the_log() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let w = Write { person: "sam", run: None, title: Some("Fit-out plan"), text: &DOC.replace("March", "May") };
    assert_eq!(s.k.artifact_edit(&id, 1, w).await.unwrap(), Wrote::Version { id: id.clone(), version: 2, merged: false });
    let again = s.restarted("").await;
    let a = again.k.read(|st| st.artifacts.of("sam", &id).cloned()).expect("kept");
    assert_eq!((a.version, a.title.as_str(), a.text.contains("May")), (2, "Fit-out plan", true));
    again.done().await;
    s.done().await;
}

/// An artifact's own fields never take the log's: its event stays an artifact's.
#[test]
fn an_artifact_event_is_read_back_as_one() {
    let made = crate::events::Ev::Artifact(Change::Made { id: "a".into(), person: "p".into(), kind: Kind::Doc, title: "T".into(), text: "x".into(), run: None, at: Utc::now() });
    let body = serde_json::to_value(&made).unwrap();
    assert_eq!(body["kind"], "artifact", "{body}");
    assert!(matches!(crate::log::parse_event(&body), Ok(Some(crate::events::Ev::Artifact(Change::Made { .. })))));
    let mut erased = body;
    for f in ["title", "text"] {
        erased.as_object_mut().unwrap().remove(f);
    }
    assert!(matches!(crate::log::parse_event(&erased), Ok(Some(crate::events::Ev::Artifact(Change::Made { .. })))), "its content erased, it still reads");
}

#[test]
fn a_run_s_cards_show_the_version_it_left_each_artifact_at() {
    let mut l = Ledger::default();
    let at = Utc::now();
    let text = String::new();
    l.apply(&Change::Made { id: "a".into(), person: "p".into(), kind: Kind::Doc, title: "A".into(), text: text.clone(), run: Some("r1".into()), at }, 1);
    l.apply(&Change::Edited { id: "a".into(), person: "p".into(), version: 2, base: 1, title: None, text: text.clone(), run: Some("r1".into()), at }, 2);
    l.apply(&Change::Edited { id: "a".into(), person: "p".into(), version: 3, base: 2, title: None, text, run: None, at }, 3);
    assert_eq!(l.cards("r1"), vec![json!({ "id": "a", "title": "A", "version": 2 })]);
    assert!(l.cards("r2").is_empty());
    assert!(l.of("q", "a").is_none(), "only its person finds it");
}

/// Production, test.560: the browser made no PDF, and the export's error
/// stopped the whole run. A failed export is the call's error, and the run
/// goes on; Markdown is exported with no browser at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_export_is_the_call_s_error_and_the_run_goes_on() {
    let s = server().await;
    let run = crate::tools_core::tests::idle_run(&s).await;
    let r = s.k.read(|st| st.runs[&run].clone());
    let w = Write { person: "mo", run: Some(&run), title: None, text: DOC };
    let Wrote::Version { id, .. } = s.k.artifact_make(w, Kind::Doc).await.unwrap() else { panic!("not made") };
    let said = |call: &str| s.k.read(|st| st.runs[&run].results.get(call).map(|r| (r.text.clone(), r.is_error)));
    s.k.record_call(&r, "c1", "s1", super::EXPORT, &json!({ "id": id, "format": "pdf" })).await.expect("the run goes on");
    let (text, is_error) = said("c1").expect("the call has a result");
    assert!(is_error && text.contains("PDF"), "{text}");
    s.k.record_call(&r, "c2", "s1", super::EXPORT, &json!({ "id": id, "format": "md" })).await.unwrap();
    assert_eq!(said("c2").map(|(t, e)| (t.starts_with("Delivered plan.md"), e)), Some((true, false)));
    s.done().await;
}
