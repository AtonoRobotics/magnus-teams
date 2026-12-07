//! Artifacts through the app's routes and the store: versions, merges on a
//! stale base, conflicts, privacy, and what a restart reads back.
use super::{Change, Kind, Ledger, Write, Wrote};
use crate::admin_app::tests::{server_with, Server};
use crate::tools::Label;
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

/// A Word document's parts as the app sends them, from the markup Magnus writes.
fn word(markup: &str) -> Value {
    serde_json::to_value(super::ooxml::markup::word_of(markup)).unwrap()
}

/// The words of a version the routes gave, as markup.
fn words(v: &Value) -> String {
    super::ooxml::markup::markup_of(&serde_json::from_value(v["word"].clone()).unwrap())
}

/// A Word document made from markup, as the store keeps it.
fn docx(markup: &str) -> super::Body {
    super::Body::word_from_markup("Plan", markup)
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
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&mine) }))).await;
    assert_eq!((st, v["version"].as_u64(), v["merged"].as_bool()), (200, Some(2), Some(false)), "{v}");
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&theirs) }))).await;
    assert_eq!((st, v["version"].as_u64(), v["merged"].as_bool()), (200, Some(3), Some(true)), "made on version 1, it merges: {v}");
    let (_, v) = call(&s, "sam", Method::GET, &path, None).await;
    let text = words(&v);
    assert!(text.contains("42,000") && text.contains("April"), "both changes are in it: {text}");
    let (_, v) = call(&s, "sam", Method::GET, &format!("{path}/versions/1"), None).await;
    assert_eq!(words(&v), DOC.trim_end(), "the first version is still read back whole");
    s.done().await;
}

#[tokio::test]
async fn a_change_to_a_part_changed_since_conflicts_and_lands_nowhere() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    assert_eq!(call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&DOC.replace("40,000", "42,000")) }))).await.0, 200);
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&DOC.replace("40,000", "39,000")) }))).await;
    assert_eq!((st, v["head"].as_u64()), (409, Some(2)), "{v}");
    assert_eq!(v["conflicts"].as_array().map(Vec::len), Some(1), "{v}");
    let (_, v) = call(&s, "sam", Method::GET, &path, None).await;
    assert!(words(&v).contains("42,000"), "the conflicting change did not land");
    assert_eq!(v["artifact"]["version"], 2);
    s.done().await;
}

#[tokio::test]
async fn nobody_reaches_anyone_elses_artifact() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    assert_eq!(call(&s, "mo", Method::GET, &path, None).await.0, 404);
    assert_eq!(call(&s, "mo", Method::PUT, &path, Some(json!({ "base": 1, "word": word("# Mine") }))).await.0, 404);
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
    let w = Write { person: "sam", run: None, title: Some("Fit-out plan"), body: docx(&DOC.replace("March", "May")) };
    assert_eq!(s.k.artifact_edit(&id, 1, w).await.unwrap(), Wrote::Version { id: id.clone(), version: 2, merged: false });
    let again = s.restarted("").await;
    let a = again.k.read(|st| st.artifact("sam", &id).cloned()).expect("kept");
    assert_eq!((a.version, a.title.as_str(), a.body.markup().contains("May")), (2, "Fit-out plan", true));
    again.done().await;
    s.done().await;
}

/// An artifact's own fields never take the log's: its event stays an artifact's.
#[test]
fn an_artifact_event_is_read_back_as_one() {
    let made = crate::events::Ev::Artifact(Change::Made {
        id: "a".into(),
        person: "p".into(),
        kind: Kind::Doc,
        title: "T".into(),
        text: "x".into(),
        format: None,
        file: String::new(),
        run: None,
        label: Label::PRINCIPAL,
        sources: vec![],
        at: Utc::now(),
    });
    let body = serde_json::to_value(&made).unwrap();
    assert_eq!(body["kind"], "artifact", "{body}");
    assert!(matches!(crate::log::parse_event(&body), Ok(Some(crate::events::Ev::Artifact(Change::Made { .. })))));
    let mut erased = body;
    for f in ["title", "text", "file"] {
        erased.as_object_mut().unwrap().remove(f);
    }
    assert!(matches!(crate::log::parse_event(&erased), Ok(Some(crate::events::Ev::Artifact(Change::Made { .. })))), "its content erased, it still reads");
}

#[test]
fn a_run_s_cards_show_the_version_it_left_each_artifact_at() {
    let mut l = Ledger::default();
    let at = Utc::now();
    let text = String::new();
    l.apply(
        &Change::Made {
            id: "a".into(),
            person: "p".into(),
            kind: Kind::Doc,
            title: "A".into(),
            text: text.clone(),
            format: None,
            file: String::new(),
            run: Some("r1".into()),
            label: Label::PRINCIPAL,
            sources: vec![],
            at,
        },
        1,
    );
    l.apply(
        &Change::Edited {
            id: "a".into(),
            person: "p".into(),
            version: 2,
            base: 1,
            title: None,
            text: text.clone(),
            format: None,
            file: String::new(),
            run: Some("r1".into()),
            label: Label::PRINCIPAL,
            sources: vec![],
            at,
        },
        2,
    );
    l.apply(
        &Change::Edited {
            id: "a".into(),
            person: "p".into(),
            version: 3,
            base: 2,
            title: None,
            text,
            format: None,
            file: String::new(),
            run: None,
            label: Label::PRINCIPAL,
            sources: vec![],
            at,
        },
        3,
    );
    assert_eq!(l.cards("r1"), vec![json!({ "id": "a", "title": "A", "version": 2 })]);
    assert!(l.cards("r2").is_empty());
}

/// Production, test.560: the browser made no PDF, and the export's error
/// stopped the whole run. A failed export is the call's error, and the run
/// goes on; Markdown is exported with no browser at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_export_is_the_call_s_error_and_the_run_goes_on() {
    let s = server().await;
    let run = crate::tools_core::tests::idle_run(&s).await;
    let r = s.k.read(|st| st.runs[&run].clone());
    let w = Write { person: "mo", run: Some(&r), title: None, body: docx(DOC) };
    let Wrote::Version { id, .. } = s.k.artifact_make(w, Kind::Doc).await.unwrap() else { panic!("not made") };
    let said = |call: &str| s.k.read(|st| st.runs[&run].results.get(call).map(|r| (r.text.clone(), r.is_error)));
    s.k.record_call(&r, "c1", "s1", super::EXPORT, &json!({ "id": id, "format": "pdf" })).await.expect("the run goes on");
    let (text, is_error) = said("c1").expect("the call has a result");
    assert!(is_error && text.contains("PDF"), "{text}");
    s.k.record_call(&r, "c2", "s1", super::EXPORT, &json!({ "id": id, "format": "md" })).await.unwrap();
    assert_eq!(said("c2").map(|(t, e)| (t.starts_with("Delivered plan.md"), e)), Some((true, false)));
    s.done().await;
}

/// An artifact a run wrote after reading a page and the person's mail was
/// read back by a clean run as the person's own words: its taint was lost,
/// so the page's instructions had the person's authority and the mail could
/// be posted where others read. A read now carries what its writers read,
/// and an edit by the person does not clean it.
#[tokio::test(flavor = "multi_thread")]
async fn an_artifact_carries_what_its_writer_had_read() {
    let s = server().await;
    let writer = crate::tools_core::tests::idle_run(&s).await;
    let mut w = s.k.read(|st| st.runs[&writer].clone());
    (w.untrusted, w.private) = (true, true);
    w.private_from.insert("gmail".into());
    let Wrote::Version { id, .. } = s.k.artifact_make(Write { person: "mo", run: Some(&w), title: None, body: docx(DOC) }, Kind::Doc).await.unwrap() else { panic!("not made") };
    let by_person = Write { person: "mo", run: None, title: None, body: docx(&DOC.replace("March", "May")) };
    assert!(matches!(s.k.artifact_edit(&id, 1, by_person).await.unwrap(), Wrote::Version { version: 2, .. }));
    let reader = crate::tools_core::tests::idle_run(&s).await;
    let r = s.k.read(|st| st.runs[&reader].clone());
    assert!(!r.untrusted && !r.private, "the reader starts clean");
    s.k.record_call(&r, "c1", "s1", super::READ, &json!({ "id": id })).await.unwrap();
    let r = s.k.read(|st| st.runs[&reader].clone());
    assert!(r.untrusted && r.private && r.read_private && r.private_from.contains("gmail"), "the read did not carry the artifact's taint: {r:?}");
    let lister = crate::tools_core::tests::idle_run(&s).await;
    let l = s.k.read(|st| st.runs[&lister].clone());
    s.k.record_call(&l, "c1", "s1", super::LIST, &json!({})).await.unwrap();
    assert!(s.k.read(|st| st.runs[&lister].untrusted), "a title it lists carries its taint too");
    s.done().await;
}

/// Deleting an artifact kept every version's title and text in the content
/// store for good. They go with it now.
#[tokio::test]
async fn a_deleted_artifact_s_versions_are_gone() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    assert_eq!(call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&DOC.replace("March", "May")) }))).await.0, 200);
    let seqs: Vec<i64> = s.k.read(|st| st.artifact("sam", &id).map(|a| a.versions.iter().map(|m| m.seq).collect()).unwrap_or_default());
    assert_eq!(seqs.len(), 2);
    assert_eq!(s.k.log.contents(&seqs).await.unwrap().len(), 2, "kept until deleted");
    assert_eq!(call(&s, "sam", Method::DELETE, &path, None).await.0, 200);
    assert!(
        s.k.log.contents(&seqs).await.unwrap().values().all(|b| b.get("file").is_none() && b.get("text").is_none() && b.get("title").is_none()),
        "a version's words outlived its artifact"
    );
    s.done().await;
}

/// Two changes on an old version, each within the limit, merged into an
/// artifact past it: the merge was never checked.
#[tokio::test]
async fn what_a_merge_makes_is_checked_too() {
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    let half = "w ".repeat(super::MAX_ARTIFACT_BYTES / 4);
    let first = DOC.replace("Scope: the east wing.", &format!("Scope: {half}"));
    let second = DOC.replace("Start: March.", &format!("Start: {half}"));
    assert_eq!(call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&first) }))).await.0, 200);
    let (st, v) = call(&s, "sam", Method::PUT, &path, Some(json!({ "base": 1, "word": word(&second) }))).await;
    assert_eq!(st, 400, "a merge past the limit landed: {v}");
    assert_eq!(s.k.read(|st| st.artifact("sam", &id).map(|a| a.version)), Some(2));
    s.done().await;
}

/// A document holding `<!--<script` kept the page's own `</script>` from
/// ending the data script, and the PDF export failed.
#[test]
fn a_document_s_text_never_opens_markup_in_its_page() {
    let page = super::page::html("Note: <!--<script> and </script> stay text.");
    let data = page.rsplit("<script>const d = ").next().unwrap_or_default();
    let data = data.split("; UiSpec.setCatalog").next().unwrap_or_default();
    assert!(!data.contains('<'), "a `<` reached the page's script: {}", &data[..data.len().min(200)]);
    let v: Value = serde_json::from_str(data).unwrap();
    assert_eq!(v["source"], "Note: <!--<script> and </script> stay text.");
}

/// Deleting an artifact answered only once every backup was rewritten
/// without it: minutes on a server with weeks of backups, while the page
/// sat on the deleted artifact. It answers now, and the backups follow.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_answers_without_waiting_on_the_backups() {
    const WAIT_SECS: u64 = 10;
    let s = server().await;
    let id = made(&s, "sam", DOC).await;
    let path = format!("/v1/artifacts/{id}");
    // A backup or scrub under way holds the backups until it ends.
    let busy = crate::backup::backing_up().lock().await;
    let answered = tokio::time::timeout(std::time::Duration::from_secs(WAIT_SECS), call(&s, "sam", Method::DELETE, &path, None)).await;
    drop(busy);
    assert_eq!(answered.expect("the delete waited on the backups").0, 200);
    assert!(s.k.read(|st| st.artifact("sam", &id).is_none()), "the artifact was not deleted");
    s.done().await;
}

/// Spreadsheets and presentations are kept as their files too (owner,
/// 2026-12-06: "do spreadsheets, slides, and all artifacts the same way"):
/// made from markup, drawn as their parts, saved from edited parts, and
/// downloaded as the .xlsx or .pptx they are.
#[tokio::test]
async fn spreadsheets_and_presentations_are_their_files() {
    let s = server().await;
    let made = |format: &str, text: &str| json!({ "format": format, "text": text });
    let (st, v) = call(&s, "sam", Method::POST, "/v1/artifacts", Some(made("xlsx", "## Costs\n\n| Item | Cost |\n|---|---|\n| Trucks | 1200 |\n| Sum | =SUM(B2:B2) |\n"))).await;
    assert_eq!(st, 200, "{v}");
    let sheet = v["id"].as_str().unwrap().to_string();
    let (_, v) = call(&s, "sam", Method::GET, &format!("/v1/artifacts/{sheet}"), None).await;
    assert_eq!((v["artifact"]["format"].as_str(), v["sheet"]["sheets"][0]["rows"][2][1].as_str()), (Some("xlsx"), Some("=SUM(B2:B2)")), "{v}");
    let mut wb = v["sheet"].clone();
    wb["sheets"][0]["rows"][1][1] = json!("1300");
    let (st, v) = call(&s, "sam", Method::PUT, &format!("/v1/artifacts/{sheet}"), Some(json!({ "base": 1, "sheet": wb }))).await;
    assert_eq!(st, 200, "{v}");
    let file = s.k.read(|st| st.artifact("sam", &sheet).map(|a| a.body.clone())).unwrap();
    assert_eq!(file.format(), super::Format::Xlsx);
    assert!(file.bytes().starts_with(b"PK"), "kept as the .xlsx file");
    assert!(file.markup().contains("| Trucks | 1300 |"), "{}", file.markup());

    let (st, v) = call(&s, "sam", Method::POST, "/v1/artifacts", Some(made("pptx", "# Pilot\n## Two weeks\n\n---\n\n# Steps\n- Book trucks\n"))).await;
    assert_eq!(st, 200, "{v}");
    let deck = v["id"].as_str().unwrap().to_string();
    let (_, v) = call(&s, "sam", Method::GET, &format!("/v1/artifacts/{deck}"), None).await;
    assert_eq!(v["slides"]["slides"][1]["items"], json!(["Book trucks"]), "{v}");
    let mut d = v["slides"].clone();
    d["slides"][1]["items"] = json!(["Book trucks", "Call the depot"]);
    assert_eq!(call(&s, "sam", Method::PUT, &format!("/v1/artifacts/{deck}"), Some(json!({ "base": 1, "slides": d }))).await.0, 200);
    let file = s.k.read(|st| st.artifact("sam", &deck).map(|a| a.body.clone())).unwrap();
    assert_eq!(file.format(), super::Format::Pptx);
    assert!(file.markup().contains("- Call the depot"), "{}", file.markup());
    assert_eq!(call(&s, "sam", Method::POST, "/v1/artifacts", Some(made("xlsx", "No table here."))).await.0, 400, "an empty spreadsheet is refused");
    assert_eq!(
        call(&s, "sam", Method::PUT, &format!("/v1/artifacts/{deck}"), Some(json!({ "base": 2, "sheet": wb }))).await.0,
        400,
        "a presentation is not saved as a spreadsheet"
    );
    s.done().await;
}
