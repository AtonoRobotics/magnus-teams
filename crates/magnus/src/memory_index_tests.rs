//! Filing a fact (`Kernel::file_fact`), the one write every writer of a
//! fact goes through (decisions/2026-12-04-file-a-fact.md).

use super::{Filed, Filing, Teller, MAX_MEMORY_FACT_CHARS};
use crate::admin_app::tests::{server_with, Server};
use crate::audience::tests::on_big_stacks;
use crate::events::{Ev, MemoryPayload};
use crate::tools::Label;
use crate::tools_core::tests::{act, idle_run};
use axum::Router;
use serde_json::json;

const PEANUTS: &str = "The person is allergic to peanuts.";

/// `fact` of mo's, filed by a run that had read `label` content.
async fn filed_by_a_run(s: &Server, id: &str, fact: &str, label: Label) {
    let m = MemoryPayload { id: id.into(), person: "mo".into(), run: "r-earlier".into(), fact: fact.into(), topic: None, label, sources: vec![], by: None };
    s.k.emit("kernel", Ev::Memory(m)).await.unwrap();
}

fn person(fact: &str) -> Filing<'_> {
    Filing { person: "mo", fact, topic: None, teller: Teller::Person, answers_topic: false }
}

/// A fact first filed by a run that read a web page made the person's own
/// later copy "already remembered": only clean facts are loaded, so it was
/// never loaded, and memory_search kept marking it untrusted. Now the
/// person's own words are filed clean and the tainted copy goes to the trash.
#[tokio::test(flavor = "multi_thread")]
async fn the_persons_copy_of_a_tainted_fact_is_filed_clean_and_loaded() {
    let s = server_with("", |_| Router::new()).await;
    filed_by_a_run(&s, "m_page", PEANUTS, Label::UNTRUSTED).await;
    let run = idle_run(&s).await;
    let section = s.k.memory_section(&s.k.read(|st| st.runs[&run].clone())).await.unwrap();
    assert!(!section.contains("peanuts"), "a tainted fact was loaded: {section}");

    let mo = s.token("mo").await;
    let (st, v) = s.post(&mo, "/v1/memory", json!({ "fact": "the person is allergic to peanuts" })).await;
    assert_eq!(st, 201, "the person's own copy was taken for the tainted one: {v}");
    let id = v["id"].as_str().unwrap().to_string();
    let kept = s.k.read(|st| st.current_memory("mo"));
    assert_eq!(kept.iter().map(|m| (m.id.as_str(), m.label)).collect::<Vec<_>>(), vec![(id.as_str(), Label::PRINCIPAL)], "the tainted copy stayed beside it");
    assert!(s.k.read(|st| st.trash.contains("m_page")), "the tainted copy is not in the trash");
    let run = idle_run(&s).await;
    let section = s.k.memory_section(&s.k.read(|st| st.runs[&run].clone())).await.unwrap();
    assert!(section.contains(&format!("[{id}]")), "the person's clean fact was not loaded: {section}");

    // Once clean, the same fact again is the one kept, from the person or a
    // run that read a page.
    assert_eq!(s.k.file_fact(person(PEANUTS)).await.unwrap(), Filed::Known(id.clone()));
    let tainted = s.k.read(|st| {
        let mut r = st.runs[&run].clone();
        r.untrusted = true;
        r
    });
    let from_page = Filing { teller: Teller::Run { run: &tainted, pass: false }, ..person(PEANUTS) };
    assert_eq!(s.k.file_fact(from_page).await.unwrap(), Filed::Known(id));
    s.done().await;
}

/// A fact the model files from a run that read a page does not stand in
/// for one filed clean, and is not filed again beside an untrusted copy.
#[tokio::test(flavor = "multi_thread")]
async fn a_fact_is_the_same_only_as_one_at_least_as_clean() {
    let s = server_with("", |_| Router::new()).await;
    filed_by_a_run(&s, "m_both", PEANUTS, Label { untrusted: true, private: true }).await;
    let run = idle_run(&s).await;
    let mut r = s.k.read(|st| st.runs[&run].clone());
    r.untrusted = true;
    let filed = s.k.file_fact(Filing { teller: Teller::Run { run: &r, pass: false }, ..person(PEANUTS) }).await.unwrap();
    let Filed::New(id) = filed else { panic!("a cleaner copy was taken for the private one: {filed:?}") };
    assert_eq!(s.k.read(|st| st.current_memory("mo").into_iter().map(|m| m.id).collect::<Vec<_>>()), vec![id.clone()]);
    let again = s.k.file_fact(Filing { teller: Teller::Run { run: &r, pass: true }, ..person(PEANUTS) }).await.unwrap();
    assert_eq!(again, Filed::Known(id), "the same untrusted fact was filed twice");
    s.done().await;
}

/// A run that read a page filed the same fact as a copy from the person's
/// private mail: neither is cleaner, yet the private copy went to the trash
/// and the fact lived on labelled not private. A copy tainted in another way
/// now stands in, and keeps its label.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_tainted_another_way_keeps_its_label() {
    let s = server_with("", |_| Router::new()).await;
    filed_by_a_run(&s, "m_mail", PEANUTS, Label { untrusted: false, private: true }).await;
    let run = idle_run(&s).await;
    let mut r = s.k.read(|st| st.runs[&run].clone());
    (r.untrusted, r.private) = (true, false);
    let filed = s.k.file_fact(Filing { teller: Teller::Run { run: &r, pass: false }, ..person(PEANUTS) }).await.unwrap();
    assert_eq!(filed, Filed::Known("m_mail".into()));
    let kept = s.k.read(|st| st.current_memory("mo").into_iter().map(|m| (m.id, m.label)).collect::<Vec<_>>());
    assert_eq!(kept, vec![("m_mail".to_string(), Label { untrusted: false, private: true })]);
    assert!(!s.k.read(|st| st.trash.contains("m_mail")), "the private copy went to the trash");
    s.done().await;
}

/// The model's memory_write took 300 characters, the API 4,000 and About
/// you had no rule of its own: a fact too long to load was remembered and
/// never shown. One rule now, for every writer.
#[test]
fn one_length_rule_for_every_writer() {
    on_big_stacks(one_length_rule_for_every_writer_at());
}

async fn one_length_rule_for_every_writer_at() {
    let s = server_with("", |_| Router::new()).await;
    let longest = "x".repeat(MAX_MEMORY_FACT_CHARS);
    let over = "y".repeat(MAX_MEMORY_FACT_CHARS + 1);
    let mo = s.token("mo").await;

    let (st, v) = s.post(&mo, "/v1/memory", json!({ "fact": over })).await;
    assert!(st == 400 && v["error"].as_str().unwrap_or_default().contains("short sentence"), "the API kept a fact too long to load: {st} {v}");
    assert_eq!(s.post(&mo, "/v1/memory", json!({ "fact": longest })).await.0, 201);

    let run = idle_run(&s).await;
    let (text, is_error) = act(&s, &run, 1, "memory_write", json!({ "fact": over })).await;
    assert!(is_error && text.contains("short sentence"), "{text}");
    let (text, is_error) = act(&s, &run, 2, "memory_write", json!({ "fact": "z".repeat(MAX_MEMORY_FACT_CHARS) })).await;
    assert!(!is_error, "{text}");

    let topic = Filing { topic: Some("role"), answers_topic: true, ..person(&over) };
    assert!(matches!(s.k.file_fact(topic).await.unwrap(), Filed::Refused(why) if why.contains("short sentence")), "an About you answer is held to the same rule");
    s.done().await;
}
