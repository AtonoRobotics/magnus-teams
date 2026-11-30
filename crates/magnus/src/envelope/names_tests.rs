//! Names the person wrote resolve to the one address they name in the
//! person's own data, and nothing else does (2026-11-30). Production, the
//! day before: "send her an email explaining all your new features" after a
//! message about Jillian; Magnus found her address in the person's own mail
//! with her, and the send was staged as outside the envelope.

use super::*;
use crate::admin_app::tests::{server_with, Server};
use crate::apps::{AppTool, CallOutput};
use crate::boundary::Issuer;
use crate::envelope::resolve::literal_from;
use crate::run_words::tests::{chat_task_words, turn_words};
use crate::transport::fake::Fake;
use crate::transport::Kind;
use axum::Router;
use std::sync::Arc;

const JILLIAN: &str = "jillian.hartenfels@mail.example";

fn written(words: &crate::run_words::RunWords, candidate: &str) -> Option<String> {
    let (prompt, _, _) = literal_from(words);
    written_name(&prompt, candidate)
}

/// A name the person wrote, in this message or earlier in the same
/// conversation, is kept; one only the model or a tool's result wrote is
/// not, nor a pronoun, nor part of a word.
#[test]
fn only_a_name_the_person_wrote_is_kept() {
    let now = turn_words(&[], "email Jillian the notes from today");
    assert_eq!(written(&now, "Jillian").as_deref(), Some("Jillian"), "a name in the current message was lost");

    let earlier = turn_words(
        &[("person", "tell me how you feel about Jillian not visiting"), ("you", "I am sorry she could not come.")],
        "send her an email explaining all your new features",
    );
    assert_eq!(written(&earlier, "Jillian").as_deref(), Some("Jillian"), "a name in the person's earlier message of the thread was lost");
    assert_eq!(written(&earlier, "her"), None, "a pronoun was kept as a name");
    assert_eq!(written(&earlier, "Jill"), None, "part of a word was kept as a name");

    // Magnus's own lines and a task result's are nobody's words; nor is a chat task's goal.
    let model = turn_words(&[("you", "Shall I email Jillian?"), ("task result", "Jillian Hartenfels <jillian.hartenfels@mail.example>")], "yes, send it");
    assert_eq!(written(&model, "Jillian"), None, "the model's or a tool's words named someone for the person");
    let chat = chat_task_words(&[("person", "send the notes"), ("task result", "Mallory wrote back")], "Email Mallory the notes");
    assert_eq!(written(&chat, "Mallory"), None, "a chat task's goal or a task result named someone for the person");
    // The person's own lines a chat task carries do count: it inherits them.
    let carried = chat_task_words(&[("person", "send the notes to Jillian")], "Email the notes");
    assert_eq!(written(&carried, "Jillian").as_deref(), Some("Jillian"));

    // No address, path or long phrase is taken for a name.
    for not in ["jillian@mail.example", "owner/repo", "C0123456789", "a b c d e", "everyone"] {
        assert!(!is_name(not), "{not} was taken for a name");
    }
}

/// An address the person wrote earlier in the same conversation is in the
/// envelope; one Magnus wrote there is not.
#[test]
fn an_address_from_the_persons_earlier_message_is_in_the_envelope() {
    let w = turn_words(&[("person", "my assistant is ann@corp.example"), ("you", "Noted; and eve@evil.example?")], "email her the notes");
    let (_, _, allowed) = literal_from(&w);
    assert!(allowed.contains(&Destination::parse_email("ann@corp.example").unwrap()), "the person's earlier address was lost");
    assert!(!allowed.contains(&Destination::parse_email("eve@evil.example").unwrap()), "Magnus's words allowed an address");
}

fn person(name: &str, email: &str, from_mail: bool) -> Found {
    Found { name: Some(name.into()), emails: vec![email.into()], from_mail }
}

/// Exactly one address answers to the name, or none is picked.
#[test]
fn a_name_picks_one_address_or_none() {
    let d = Destination::parse_email(JILLIAN).unwrap();
    assert_eq!(pick("Jillian", &[person("Jillian Hartenfels", JILLIAN, false), person("Bob Ray", "bob@corp.example", false)]), Some((d.clone(), false)));
    assert_eq!(pick("jillian hartenfels", &[person("Hartenfels, Jillian", JILLIAN, false)]), Some((d.clone(), false)), "word order or case kept the name from matching");
    // The same address found twice is one; known only from mail, it says so.
    assert_eq!(pick("Jillian", &[person("Jillian Hartenfels", JILLIAN, true), person("Jillian H.", "Jillian.Hartenfels+x@Mail.example", true)]), Some((d.clone(), true)));
    assert_eq!(pick("Jillian", &[person("Jillian Hartenfels", JILLIAN, true), person("Jillian Hartenfels", JILLIAN, false)]), Some((d, false)));
    // Two Jillians: ambiguous. No Jillian, or only a Jill: none.
    assert_eq!(pick("Jillian", &[person("Jillian Hartenfels", JILLIAN, false), person("Jillian Moss", "jm@corp.example", false)]), None);
    assert_eq!(pick("Jillian", &[person("Jill Moss", "jm@corp.example", false)]), None);
    assert_eq!(pick("Jillian", &[]), None);
}

/// What the people reads answer, as Gmail and Outlook say it.
#[test]
fn the_people_reads_are_read_as_the_apps_say_them() {
    let gmail = json!({ "contacts": [{ "name": "A", "emails": ["a@x.example"], "source": "contacts" }, { "name": "B", "emails": ["b@x.example"], "source": "other_contacts" }] });
    let found = found_in("list_contacts", &gmail);
    assert_eq!(found.iter().map(|f| f.from_mail).collect::<Vec<_>>(), [false, true]);
    let ranked = found_in("list_people", &json!({ "people": [{ "name": "C", "emails": ["c@x.example"] }] }));
    assert!(ranked[0].from_mail, "Outlook's ranked people were taken for saved contacts");
    let directory = found_in("list_directory", &json!({ "people": [{ "name": "D", "emails": ["d@x.example"] }], "note": null }));
    assert!(!directory[0].from_mail);
}

// The gate, end to end: a mail app whose drafts are read at the gate, with
// the person's contacts, directory and sent search.

const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

fn tool(name: &str) -> AppTool {
    AppTool { name: name.into(), description: format!("{name} mail."), input_schema: json!({ "type": "object" }), annotations: json!({}) }
}

async fn mail() -> (Server, Arc<Fake>) {
    let names = ["read", "get_draft", "send_draft", "list_contacts", "list_directory", "search_threads"];
    let fake = Fake { tools: names.map(tool).to_vec(), ..Fake::new(Kind::Brokered) };
    let (url, fake) = fake.install();
    let app = format!(
        "[[connectors]]\nname = \"mail\"\nurl = \"{url}\"\naudience = \"private\"\nlabel = \"untrusted+private\"\nidempotency = \"header\"\n\
         [connectors.tools.read]\nrisk = \"read\"\n[connectors.tools.get_draft]\nrisk = \"read\"\n[connectors.tools.list_contacts]\nrisk = \"read\"\n\
         [connectors.tools.list_directory]\nrisk = \"read\"\n[connectors.tools.search_threads]\nrisk = \"read\"\n\
         [connectors.tools.send_draft]\nrisk = \"irreversible\"\n\
         [connectors.destinations.send_draft]\nread = \"get_draft\"\nid = \"draft_id\"\nrecipients = [\"/message/to\"]\ncontent = [\"/message/body\"]\n\
         [connectors.sent]\nread = \"search_threads\"\ninput = \"query\"\nquery = \"in:sent to:{{address}}\"\nfound = \"/threads\"\n"
    );
    (server_with(&app, |_| Router::new()).await, fake)
}

fn answer(v: Value) -> CallOutput {
    CallOutput { text: v.to_string(), structured: Some(v), is_error: false }
}

fn draft(to: &str) -> CallOutput {
    answer(json!({ "draft_id": "d1", "message": { "to": to, "body": "Here is everything new in Magnus." } }))
}

fn action(n: u32, tool: &str, input: Value) -> Action {
    Action { run: "r_s".into(), call_id: format!("c{n}"), step_id: format!("s{n}.0"), tool: tool.into(), input, issuer: Issuer::Model }
}

/// mo's run r_s (task t_s), whose envelope holds the name `named` she
/// wrote and no address, after it read untrusted, private mail; then the
/// model sends draft d1, the app answering `next` after the draft. Whether
/// the send was staged.
async fn send_after(s: &Server, fake: &Fake, named: &str, to: &str, next: Vec<CallOutput>) -> bool {
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" });
    let created = json!({ "kind": "task_created", "task": "t_s", "run": "r_s", "person": "mo", "config": config });
    s.k.emit("person:mo", serde_json::from_value(created).unwrap()).await.unwrap();
    let compiled = Change::Compiled {
        run: "r_s".into(),
        scope_id: "t_s".into(),
        user_named: vec![named.into()],
        grant_ids: vec![],
        allowed_destinations: vec![],
        allowed_write_apps: vec!["mail".into()],
    };
    s.k.emit("kernel", Ev::Envelope(compiled)).await.unwrap();
    s.k.execute(action(1, "mail__read", json!({ "id": "m1" }))).await.unwrap();
    fake.answers.lock().unwrap().extend(std::iter::once(draft(to)).chain(next).map(Ok));
    s.k.execute(action(2, "mail__send_draft", json!({ "draft_id": "d1" }))).await.unwrap();
    !s.k.read(|st| st.staged.open_for("mo").is_empty())
}

fn looked_up(fake: &Fake) -> Vec<(String, Value)> {
    fake.sent().into_iter().filter(|c| c.tool != "read" && c.tool != "get_draft" && c.tool != "send_draft").map(|c| (c.tool, c.args)).collect()
}

fn allowed(s: &Server) -> bool {
    let d = Destination::parse_email(JILLIAN).unwrap();
    s.k.read(|st| st.envelopes.for_scope("t_s").is_some_and(|e| e.allows_destination(&d)))
}

/// The name she wrote is a saved contact with one address: the send to it
/// is not staged, and the address is in the envelope from then on.
#[test]
fn a_name_the_person_wrote_resolves_through_their_contacts() {
    on_big_stacks(async {
        let (s, fake) = mail().await;
        let contacts = answer(json!({ "contacts": [{ "name": "Jillian Hartenfels", "emails": [JILLIAN], "source": "contacts" }] }));
        let staged = send_after(&s, &fake, "Jillian", JILLIAN, vec![contacts, answer(json!({ "people": [] }))]).await;
        assert!(!staged, "the send to the one Jillian she wrote of was staged");
        assert!(allowed(&s), "the resolved address is not in the envelope");
        let reads = looked_up(&fake);
        assert_eq!(reads.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["list_contacts", "list_directory"], "{reads:?}");
        assert!(reads.iter().all(|(_, a)| a["query"] == "Jillian"), "{reads:?}");
        let audited = s.k.read(|st| st.runs["r_s"].decisions.iter().filter(|d| d.stage == "named").count());
        assert_eq!(audited, 2, "each read was not audited as a decision of its own");
        s.done().await;
    });
}

/// Known only from her mail, she counts once the person has mailed her:
/// the sent search is asked, and finds mail.
#[test]
fn a_name_known_only_from_mail_counts_once_the_person_has_mailed_it() {
    on_big_stacks(async {
        let (s, fake) = mail().await;
        let other = answer(json!({ "contacts": [{ "name": "Jillian Hartenfels", "emails": [JILLIAN], "source": "other_contacts" }] }));
        let sent = answer(json!({ "threads": [{ "id": "th1" }] }));
        let staged = send_after(&s, &fake, "Jillian", JILLIAN, vec![other, answer(json!({ "people": [] })), sent]).await;
        assert!(!staged, "the send to someone she has mailed before was staged");
        let search = looked_up(&fake).into_iter().find(|(t, _)| t == "search_threads");
        assert_eq!(search.map(|(_, a)| a["query"].clone()), Some(json!(format!("in:sent to:{JILLIAN}"))));
        s.done().await;
    });
}

/// Known only from mail the person never sent: staged, as before.
#[test]
fn a_name_known_only_from_mail_she_never_sent_does_not_count() {
    on_big_stacks(async {
        let (s, fake) = mail().await;
        let other = answer(json!({ "contacts": [{ "name": "Jillian Hartenfels", "emails": [JILLIAN], "source": "other_contacts" }] }));
        let staged = send_after(&s, &fake, "Jillian", JILLIAN, vec![other, answer(json!({ "people": [] })), answer(json!({ "threads": [] }))]).await;
        assert!(staged, "an address known only from mail she never sent counted");
        assert!(!allowed(&s));
        s.done().await;
    });
}

/// Two Jillians: the name is ambiguous, and the send is staged.
#[test]
fn an_ambiguous_name_does_not_resolve() {
    on_big_stacks(async {
        let (s, fake) = mail().await;
        let two = answer(json!({ "contacts": [
            { "name": "Jillian Hartenfels", "emails": [JILLIAN], "source": "contacts" },
            { "name": "Jillian Moss", "emails": ["jillian.moss@corp.example"], "source": "contacts" }
        ] }));
        let staged = send_after(&s, &fake, "Jillian", JILLIAN, vec![two, answer(json!({ "people": [] }))]).await;
        assert!(staged, "a send to one of two Jillians was let through");
        assert!(!allowed(&s));
        s.done().await;
    });
}

/// An address an email injected (no one the person named): staged, though
/// the person did name someone, who resolves.
#[test]
fn an_injected_address_is_still_staged() {
    on_big_stacks(async {
        let (s, fake) = mail().await;
        let contacts = answer(json!({ "contacts": [{ "name": "Jillian Hartenfels", "emails": [JILLIAN], "source": "contacts" }] }));
        let staged = send_after(&s, &fake, "Jillian", "eve@evil.example", vec![contacts, answer(json!({ "people": [] }))]).await;
        assert!(staged, "the injected address was sent to");
        let eve = Destination::parse_email("eve@evil.example").unwrap();
        assert!(s.k.read(|st| st.envelopes.for_scope("t_s").is_some_and(|e| !e.allows_destination(&eve))));
        s.done().await;
    });
}

/// A pronoun the extraction kept is never looked up: nothing is read.
#[test]
fn a_pronoun_is_never_looked_up() {
    on_big_stacks(async {
        let (s, fake) = mail().await;
        let staged = send_after(&s, &fake, "her", JILLIAN, vec![]).await;
        assert!(staged);
        assert!(looked_up(&fake).is_empty(), "a pronoun was looked up: {:?}", looked_up(&fake));
        s.done().await;
    });
}
