//! Sharing one chat (decisions/2026-11-28-share-a-chat.md). sam owns the
//! server; ana is an admin, lee an admin, mo a member.

use crate::admin_app::tests::{server_with, Server};
use crate::events::Ev;
use axum::Router;
use serde_json::{json, Value};

fn ev(v: Value) -> Ev {
    serde_json::from_value(v).unwrap()
}

fn turn(task: &str, run: &str, text: &str) -> Ev {
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 1, "max_actions": 1, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
    ev(json!({ "kind": "task_created", "task": task, "run": run, "person": "sam", "text": text, "config": config, "chat": { "thread": "th1", "turn": true } }))
}

/// sam's chat `th1`: one answer from nothing private, one from sam's mail.
async fn chat(s: &Server) {
    let db = crate::log::connect(&s.k.cfg.database.url).await.unwrap();
    db.batch_execute(&crate::log::content_walls_sql("postgres")).await.unwrap();
    s.k.emit("person:sam", turn("t1", "r1", "Plan the launch")).await.unwrap();
    s.k.emit("person:sam", ev(json!({ "kind": "completed", "run": "r1", "summary": "Here is the launch plan." }))).await.unwrap();
    s.k.emit("person:sam", turn("t2", "r2", "What did the supplier say?")).await.unwrap();
    let read = json!({ "kind": "tool_result", "run": "r2", "call_id": "c1", "status": "ok", "text": "yes", "is_error": false, "label": { "untrusted": false, "private": true }, "sources": ["mail"] });
    s.k.emit("person:sam", ev(read)).await.unwrap();
    s.k.emit("person:sam", ev(json!({ "kind": "completed", "run": "r2", "summary": "The supplier wrote that they can deliver." }))).await.unwrap();
}

async fn said(s: &Server, token: &str, ws: &str, channel: &str) -> String {
    let (st, v) = s.get(token, &format!("/v1/workspaces/{ws}/channels/{channel}/messages")).await;
    assert_eq!(st, 200, "{v}");
    v.to_string()
}

/// Shared on its own, a chat lists its private answers first, goes with
/// them left out when asked, is posted with sam's words as sam's and the
/// answers as sam's Magnus, and leaves sam's own list; it is not shared
/// twice, and no more is said in the personal one.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_shared_on_its_own_moves_with_its_private_answers_left_out() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);

    let (st, preview) = s.get(&sam, "/v1/chat/th1/share").await;
    assert_eq!(st, 200, "{preview}");
    let private = preview["private_answers"].as_array().unwrap();
    assert_eq!(private.len(), 1, "{preview}");
    assert!(private[0]["excerpt"].as_str().unwrap().contains("supplier"), "{preview}");
    assert_eq!(private[0]["apps"], json!(["mail"]));
    assert_eq!(s.post(&mo, "/v1/chat/th1/share", json!({ "people": ["sam"] })).await.0, 404, "mo shared sam's chat");
    assert_eq!(s.post(&sam, "/v1/chat/th1/share", json!({ "people": [] })).await.0, 400, "shared with no one");

    let (st, v) = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"], "leave_out": true })).await;
    assert_eq!(st, 200, "{v}");
    let (ws, channel) = (v["workspace"].as_str().unwrap().to_string(), v["channel"].as_str().unwrap().to_string());
    let words = said(&s, &mo, &ws, &channel).await;
    for text in ["Plan the launch", "Here is the launch plan.", "What did the supplier say?", "was left out"] {
        assert!(words.contains(text), "{text} is not in the shared chat: {words}");
    }
    assert!(!words.contains("can deliver"), "a private answer went: {words}");
    assert!(words.contains("agent:sam"), "the answers are not sam's Magnus's: {words}");
    let (_, home) = s.get(&mo, &format!("/v1/workspaces/{ws}")).await;
    assert_eq!((home["members"]["mo"].as_str(), home["members"]["sam"].as_str()), (Some("member"), Some("owner")), "{home}");
    assert_eq!(home["channels"].as_array().map(Vec::len), Some(1), "a shared chat is one conversation: {home}");
    let listed = s.get(&mo, "/v1/workspaces").await.1;
    assert!(listed.as_array().unwrap().iter().any(|w| w["id"] == ws.as_str() && w["chat"] == channel.as_str()), "{listed}");

    let threads = s.get(&sam, "/v1/chat").await.1;
    assert!(threads["threads"].as_array().unwrap().iter().all(|t| t["thread"] != "th1"), "the chat is still in sam's own list: {threads}");
    assert_eq!(s.get(&sam, "/v1/chat/th1").await.1["shared_to"]["channel"], channel.as_str());
    assert_eq!(s.post(&sam, "/v1/chat", json!({ "text": "and then?", "thread": "th1" })).await.0, 409, "more was said in a shared chat's old place");
    assert_eq!(s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["lee"] })).await.0, 409, "a chat was shared twice");
    s.done().await;
}

/// Shared with all its answers, the private one goes too.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_shared_with_its_private_answers_carries_them() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let v = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"] })).await.1;
    let words = said(&s, &mo, v["workspace"].as_str().unwrap(), v["channel"].as_str().unwrap()).await;
    assert!(words.contains("can deliver") && !words.contains("left out"), "{words}");
    s.done().await;
}

/// Someone a chat was shared with does not open it to more people: adding
/// someone asks its owner, who lets them in from Approvals; an invitation
/// is its owner's alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_chat_goes_further_only_with_its_owners_yes() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo, lee) = (s.token("sam").await, s.token("mo").await, s.token("lee").await);
    let ws = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"] })).await.1["workspace"].as_str().unwrap().to_string();

    let (st, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "lee" })).await;
    assert_eq!((st, v["asked"].as_str()), (202, Some("Sam")), "{v}");
    assert_eq!(s.get(&lee, &format!("/v1/workspaces/{ws}")).await.0, 404, "lee was let in without sam");
    assert_eq!(s.post(&mo, &format!("/v1/workspaces/{ws}/invites"), json!({})).await.0, 403, "mo made an invitation to sam's chat");
    let item = s.k.read(|st| st.inbox.items().values().find(|i| i.kind == "reshare_request").map(|i| (i.id.clone(), i.person.clone())));
    let (item, to) = item.expect("sam was not asked");
    assert_eq!(to, "sam");
    assert_eq!(s.post(&mo, &format!("/v1/inbox/{item}"), json!({ "decision": "approve" })).await.0, 404, "mo answered sam's request");
    let (st, v) = s.post(&sam, &format!("/v1/inbox/{item}"), json!({ "decision": "approve" })).await;
    assert!(st < 300, "{st} {v}");
    assert_eq!(s.get(&lee, &format!("/v1/workspaces/{ws}")).await.1["members"]["lee"], "member");

    // Its owner adds people as anyone would.
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "ana" })).await.0, 200);
    s.done().await;
}

/// A chat in a project that was shared goes into that shared project, as one
/// more conversation there for its members.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_in_a_shared_project_goes_into_it() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);
    let project = s.post(&sam, "/v1/projects", json!({ "name": "Launch" })).await.1["id"].as_str().unwrap().to_string();
    let (st, v) = s.post(&sam, "/v1/moves", json!({ "item": "th1", "project": project })).await;
    assert!(st < 300, "{st} {v}");
    let ws = s.post(&sam, &format!("/v1/projects/{project}/share"), json!({ "people": ["mo"] })).await.1["workspace"].as_str().unwrap().to_string();
    assert_eq!(s.get(&sam, "/v1/chat/th1/share").await.1["project"]["id"], ws.as_str());
    let before = s.get(&mo, &format!("/v1/workspaces/{ws}")).await.1["channels"].as_array().map(Vec::len);

    let (st, v) = s.post(&sam, "/v1/chat/th1/share", json!({ "into_project": true, "leave_out": true })).await;
    assert_eq!((st, v["workspace"].as_str()), (200, Some(ws.as_str())), "{v}");
    let words = said(&s, &mo, &ws, v["channel"].as_str().unwrap()).await;
    assert!(words.contains("Here is the launch plan.") && words.contains("was left out"), "{words}");
    assert_eq!(s.get(&mo, &format!("/v1/workspaces/{ws}")).await.1["channels"].as_array().map(Vec::len), before.map(|n| n + 1));
    assert_eq!(s.k.read(|st| st.shared.workspace(&ws).and_then(|w| w.chat_of.clone())), None, "a shared project became one chat's");
    s.done().await;
}

/// sam's documents in `th1`: a plan the first turn wrote, and notes the
/// second wrote, which read sam's mail.
async fn documents(s: &Server) -> (String, String) {
    let made = |run: &str, text: &'static str| {
        let k = s.k.clone();
        let run = k.read(|st| st.runs[run].clone());
        async move {
            match k
                .artifact_make(
                    crate::artifact::Write { person: "sam", run: Some(&run), title: None, body: crate::artifact::Body::word_from_markup("Plan", text) },
                    crate::artifact::Kind::Doc,
                )
                .await
                .unwrap()
            {
                crate::artifact::Wrote::Version { id, .. } => id,
                other => panic!("{other:?}"),
            }
        }
    };
    (made("r1", "# Launch plan\n\nStep one.\n").await, made("r2", "# Supplier notes\n\nThey can deliver.\n").await)
}

/// A chat's documents go with it (2026-12-06): the review lists them, one
/// that used sam's private data stays out with the private answers, and
/// the people it went to open the rest and edit them as co-editors. Only
/// sam deletes one.
#[tokio::test(flavor = "multi_thread")]
async fn a_chats_documents_go_with_it_and_its_people_co_edit_them() {
    use reqwest::Method;
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (plan, notes) = documents(&s).await;
    let (sam, mo) = (s.token("sam").await, s.token("mo").await);

    let (_, preview) = s.get(&sam, "/v1/chat/th1/share").await;
    let docs = preview["documents"].as_array().unwrap();
    assert_eq!(docs.len(), 2, "{preview}");
    assert!(docs.iter().any(|d| d["id"] == json!(notes) && d["apps"] == json!(["mail"])), "{preview}");
    assert!(docs.iter().any(|d| d["id"] == json!(plan) && d["apps"] == json!([])), "{preview}");
    assert_eq!(s.get(&mo, &format!("/v1/artifacts/{plan}")).await.0, 404, "mo opened sam's plan before it was shared");

    let (st, v) = s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"], "leave_out": true })).await;
    assert_eq!(st, 200, "{v}");
    let (ws, channel) = (v["workspace"].as_str().unwrap().to_string(), v["channel"].as_str().unwrap().to_string());
    let words = said(&s, &mo, &ws, &channel).await;
    assert!(words.contains("Launch plan") && words.contains(&format!("#/artifact/{plan}")), "{words}");
    assert!(words.contains("Supplier notes (left out"), "{words}");

    let (st, got) = s.get(&mo, &format!("/v1/artifacts/{plan}")).await;
    assert_eq!(st, 200, "{got}");
    assert_eq!(got["artifact"]["owner"], "Sam");
    assert_eq!(s.get(&mo, &format!("/v1/artifacts/{notes}")).await.0, 404, "the private notes went with it");
    let (_, listed) = s.get(&mo, "/v1/artifacts").await;
    assert_eq!(listed["artifacts"].as_array().map(|a| a.iter().map(|x| x["id"].clone()).collect::<Vec<_>>()), Some(vec![json!(plan)]));

    let (st, v) = s
        .call(
            &mo,
            Method::PUT,
            &format!("/v1/artifacts/{plan}"),
            Some(json!({ "base": 1, "word": crate::artifact::ooxml::markup::word_of("# Launch plan\n\nStep one.\n\nStep two, from Mo.\n") })),
        )
        .await;
    assert_eq!((st, v["version"].clone()), (200, json!(2)), "{v}");
    assert!(s.get(&sam, &format!("/v1/artifacts/{plan}")).await.1["word"].to_string().contains("from Mo"), "sam does not see mo's edit");
    assert_eq!(s.call(&mo, Method::GET, &format!("/v1/artifacts/{plan}/file"), None).await.0, 200, "mo downloads its Word file");
    assert_eq!(s.call(&mo, Method::DELETE, &format!("/v1/artifacts/{plan}"), None).await.0, 404, "mo deleted sam's document");
    assert!(s.k.read(|st| st.artifact("sam", &plan).is_some()));
    s.done().await;
}

/// A run that read the person's private data does not write it into a
/// shared document, where it would reach everyone it is shared with; a run
/// that read none edits it as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_with_private_data_does_not_write_into_a_shared_document() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    let (plan, _) = documents(&s).await;
    let sam = s.token("sam").await;
    assert_eq!(s.post(&sam, "/v1/chat/th1/share", json!({ "people": ["mo"], "leave_out": true })).await.0, 200);
    let edit = |run: &str| {
        let (k, plan, run) = (s.k.clone(), plan.clone(), s.k.read(|st| st.runs[run].clone()));
        async move {
            k.artifact_edit(
                &plan,
                1,
                crate::artifact::Write {
                    person: "sam",
                    run: Some(&run),
                    title: None,
                    body: crate::artifact::Body::word_from_markup("Launch plan", "# Launch plan\n\nStep one, edited.\n"),
                },
            )
            .await
            .unwrap()
        }
    };
    match edit("r2").await {
        crate::artifact::Wrote::Refused(why) => assert!(why.contains("shared") && why.contains("mail"), "{why}"),
        other => panic!("a run that read sam's mail wrote into the shared plan: {other:?}"),
    }
    assert!(matches!(edit("r1").await, crate::artifact::Wrote::Version { version: 2, .. }));
    s.done().await;
}

/// Magnus finds people on the server by name. `share_chat` shares the chat
/// with the people the person named in their own words when the turn ends,
/// as the review's Share does, with nothing more to confirm; someone they
/// did not name gets a card that opens the review, and nothing is shared
/// until they confirm it. Production answered "Create a shared word document
/// with Jillian" with "Confirm the share card to share this conversation
/// with her".
#[test]
fn share_chat_shares_with_whom_the_person_named() {
    crate::audience::tests::on_big_stacks(shares_with_whom_the_person_named());
}

async fn shares_with_whom_the_person_named() {
    let s = server_with("", |_| Router::new()).await;
    chat(&s).await;
    // Each turn here is allowed one action. The first names no one.
    s.k.emit("person:sam", turn("t3.1", "r3.1", "Make this a shared document")).await.unwrap();
    for n in 2..=4 {
        s.k.emit("person:sam", turn(&format!("t3.{n}"), &format!("r3.{n}"), "Create a shared document with mo")).await.unwrap();
    }
    let act = |n: usize, tool: &'static str, input: Value| {
        let s = &s;
        async move { crate::tools_core::tests::act(s, &format!("r3.{n}"), n, tool, input).await }
    };

    let (put, failed) = act(1, "share_chat", json!({ "people": ["Mo"] })).await;
    assert!(!failed && put.contains("card to share this conversation with Mo"), "{put}");
    let (found, failed) = act(2, "find_people", json!({ "name": "mo" })).await;
    assert!(!failed && found.contains("Mo (id mo)") && !found.contains("Sam"), "{found}");
    let (none, _) = act(3, "share_chat", json!({ "people": ["Jillian"] })).await;
    assert!(none.contains("no one else on this server is named \"Jillian\""), "{none}");
    let (later, failed) = act(4, "share_chat", json!({ "people": ["mo"] })).await;
    assert!(!failed && later.contains("shared with Mo when this turn ends"), "{later}");
    assert_eq!(s.k.read(|st| st.shared.shared_chat("sam", "th1")), None, "shared before the turn ended");

    for run in ["r3.1", "r3.2", "r3.3"] {
        s.k.emit("person:sam", ev(json!({ "kind": "completed", "run": run, "summary": "ok" }))).await.unwrap();
    }
    let run = s.k.read(|st| st.runs["r3.4"].clone());
    Box::pin(s.k.end_chat_turn(&run, "Shared it with Mo.".into())).await.unwrap();
    let (ws, channel) = s.k.read(|st| st.shared.shared_chat("sam", "th1")).expect("the chat was not shared when the turn ended");
    let mo = s.token("mo").await;
    let words = said(&s, &mo, &ws, &channel).await;
    assert!(words.contains("Plan the launch") && words.contains("The supplier wrote"), "{words}");
    let entries = serde_json::to_string(&s.k.thread_entries("sam", "th1").await.unwrap().unwrap()).unwrap();
    assert!(entries.contains(r#""state":"shared""#), "{entries}");
    s.done().await;
}

#[test]
fn a_name_counts_only_as_a_whole_word_the_person_wrote() {
    use super::chat_share_card::named_in;
    assert!(named_in("Create a shared word document with Jillian.", "jillian"));
    assert!(named_in("share it with Jillian Hartenfels", "Jillian Hartenfels"));
    assert!(!named_in("Make this a shared document", "Mo"));
    assert!(!named_in("Jillianne's notes", "Jillian"));
    assert!(!named_in("anything", " "));
}

#[test]
fn a_private_answer_shows_as_plain_words_in_the_review() {
    let text = "## Done\nI found Jillian, created **Shared Document**, and exported a Word copy (`shared-document.docx`).\n- See [the plan](https://x.test/p) for **more**.";
    assert_eq!(super::chat_share::excerpt(text), "Done I found Jillian, created Shared Document, and exported a Word copy (shared-document.docx). See the plan for more.");
}
