//! The person's own computer, judged by the server: its paths by its own
//! system's rules, its one gate, and what its answers carry.
use super::*;
use crate::admin_app::tests::{server_with, Server};
use crate::boundary::Issuer;
use crate::policy::ToolFacts;
use axum::Router;
use base64::Engine;
use magnus_local_proto::{IMAGE, MAX_IMAGE_BYTES, MAX_TEXT_BYTES};
use std::time::Duration;

/// Longer than a poll takes to start counting.
const ONLINE_WAIT: Duration = Duration::from_secs(10);

#[test]
fn a_plain_unix_path_outside_is_caught_here() {
    let f = vec!["/home/a/work".to_string()];
    assert!(Os::Unix.within(&f, "/home/a/work/notes.txt"));
    assert!(Os::Unix.within(&f, "/home/a/work/./deep//notes.txt"));
    for p in ["/home/a/workshop/x", "/home/a/work/../other", "/etc/passwd", "relative", r"C:\home\a\work\x"] {
        assert!(!Os::Unix.within(&f, p), "{p}");
    }
}

/// Windows' agent grants folders as `canonicalize` gives them (`\\?\C:\…`);
/// the model may write them plainly, with either slash and in any case.
#[test]
fn windows_paths_are_judged_by_windows_rules_on_a_linux_server() {
    for granted in [r"\\?\C:\Users\mo\Documents", r"C:\Users\mo\Documents", r"\\?\UNC\nas\office\plans", r"\\nas\office\plans"] {
        assert!(Os::Windows.plain_absolute(granted), "{granted}");
        assert!(!Os::Unix.plain_absolute(granted), "a Unix server rule took {granted} as absolute");
    }
    for not in ["Documents", r"C:Documents", r"C:\Users\..\Admin", "/home/mo", r"\\nas"] {
        assert!(!Os::Windows.plain_absolute(not), "{not}");
    }
    let f = vec![r"\\?\C:\Users\mo\Documents".to_string(), r"\\?\UNC\nas\office\plans".to_string()];
    for inside in [r"C:\Users\mo\Documents\a.txt", r"c:\users\MO\documents\b", "C:/Users/mo/Documents/x/y.txt", r"\\?\C:\Users\mo\Documents\z", r"\\nas\office\plans\q1.xlsx"] {
        assert!(Os::Windows.within(&f, inside), "{inside} was refused");
    }
    for outside in [r"C:\Users\mo\DocumentsOld\x", r"C:\Users\mo\Documents\..\secret", r"D:\Users\mo\Documents\x", r"C:\Users\mo", "relative", r"\\nas\other\x"] {
        assert!(!Os::Windows.within(&f, outside), "{outside} was allowed");
    }
    assert_eq!(Os::Windows.shown(r"\\?\C:\Users\mo\Documents"), r"C:\Users\mo\Documents");
    assert_eq!(Os::named(Some("windows")), Os::Windows);
    assert_eq!(Os::named(Some("linux")), Os::Unix);
    assert_eq!(Os::named(None), Os::Unix, "an agent from before Windows was not a Unix");
}

/// An answer with a picture at the cap, and one with words past it.
fn picture_at_the_cap() -> (String, String) {
    let b64 = base64::engine::general_purpose::STANDARD.encode(vec![7u8; MAX_IMAGE_BYTES]);
    let text = format!("The main screen as a 1280x800 picture of its 2560x1600 pixels. A click or a scroll names a point in this picture.\n{IMAGE}{b64}");
    (b64, text)
}

#[test]
fn a_picture_comes_whole_or_not_at_all() {
    let (b64, text) = picture_at_the_cap();
    let (words, failed, data) = answer("local_capture", true, &text);
    assert!(!failed && words.starts_with("The main screen") && !words.contains(IMAGE), "{words}");
    assert_eq!(data.unwrap()["image_b64"].as_str().unwrap(), b64, "the picture at the cap did not arrive whole");

    let over = format!("{IMAGE}{b64}AAAA");
    let (words, failed, data) = answer("local_click", true, &over);
    assert!(!failed && data.is_none() && words.contains("left out"), "{words}");

    // A file that says IMAGE: is words, whatever it says.
    let (words, _, data) = answer("local_read_file", true, "notes\nIMAGE:AAAA");
    assert!(data.is_none() && words == "notes\nIMAGE:AAAA");
}

#[test]
fn long_words_are_cut_and_say_so() {
    let long = "x".repeat(MAX_TEXT_BYTES * 3);
    let (words, failed, _) = answer("local_read_file", true, &long);
    assert!(!failed && words.len() < MAX_TEXT_BYTES + 200);
    assert!(words.ends_with(&format!("the whole was {} bytes, and only the first {MAX_TEXT_BYTES} are shown]", long.len())), "the cut was not marked");
    let (words, failed, _) = answer("local_exec", false, "exit 1: no");
    assert!(failed && words == "exit 1: no");
}

/// Every irreversible tool of the computer says that the person is asked, and none other does.
#[test]
fn the_descriptions_say_who_is_asked() {
    for s in specs(&[]) {
        let b = BUILTINS.iter().find(|b| b.name == s.name).unwrap();
        assert_eq!(s.description.ends_with(ASKED), b.risk == Risk::Irreversible, "{}", s.name);
        assert_ne!(doing(&s.name), "acting", "{} has no words for its ask", s.name);
    }
    assert_eq!(specs(&[]).len(), BUILTINS.len());
}

async fn connect(s: &Server, token: &str, body: Value) -> (u16, Value) {
    s.post(token, "/v1/local/computers", body).await
}

/// A poll from the machine, held open, so the computer is online.
async fn online_now(s: &Server, token: &str, id: &str) {
    let (base, token, path) = (s.base.clone(), token.to_string(), format!("/v1/local/computers/{id}/next"));
    tokio::spawn(async move { reqwest::Client::new().get(format!("{base}{path}")).bearer_auth(token).send().await });
    let until = tokio::time::Instant::now() + ONLINE_WAIT;
    while !online(id) {
        assert!(tokio::time::Instant::now() < until, "the computer never came online");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The gate's answer for mo's `tool`, as the boundary asks it, under the
/// policy in force.
fn gate(k: &Kernel, tool: &str, input: Value) -> Gate {
    let person = k.person("mo").unwrap();
    let f = crate::boundary::facts(k, tool).unwrap();
    let policies = k.read(|s| s.org.policies().clone());
    let outcome = crate::policy::decide(&policies, &person, None, &ToolFacts::from(&f), false, false).unwrap();
    let a = Action { run: "r1".into(), call_id: "c1".into(), step_id: "s1".into(), tool: tool.into(), input, issuer: Issuer::Model };
    k.their_computer_gate(&a, &f, &person, &outcome)
}

/// A Windows computer connects to a Linux server, and the gate judges its
/// paths by Windows' rules. Set to allow, the default policy still asks the
/// person before a command runs or a file is deleted there, as it does
/// before code runs in a program on it.
#[tokio::test]
async fn a_windows_computer_connects_and_the_policy_asks_before_it_runs_code() {
    let s = server_with("", |_| Router::new()).await;
    let mo = s.token("mo").await;
    let documents = r"\\?\C:\Users\mo\Documents";
    let (code, v) = connect(&s, &mo, json!({ "name": "desk", "folders": [documents], "mode": "allow", "os": "windows" })).await;
    assert_eq!(code, 200, "a Windows computer could not connect: {v}");
    let id = v["id"].as_str().unwrap().to_string();
    let (code, v) = connect(&s, &mo, json!({ "name": "laptop", "folders": [r"C:\Users\mo\Documents"], "mode": "allow", "os": "windows" })).await;
    assert_eq!(code, 200, "{v}");
    let (code, _) = connect(&s, &mo, json!({ "name": "old", "folders": [documents], "mode": "allow" })).await;
    assert_eq!(code, 400, "an agent that names no system was not judged as a Unix");
    let (code, v) = connect(&s, &mo, json!({ "name": "linux", "folders": ["/home/mo/work"], "mode": "allow", "os": "linux" })).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(s.k.read(|st| st.local.of("mo")).into_iter().find(|c| c.id == id).unwrap().os, Os::Windows);
    online_now(&s, &mo, &id).await;

    let on = |input: Value| {
        let mut i = input;
        i["computer"] = json!("desk");
        i
    };
    assert!(gate(&s.k, "local_read_file", on(json!({ "path": r"C:\Users\mo\Documents\notes.txt" }))).is_none(), "a read inside was not let through");
    let refused = gate(&s.k, "local_read_file", on(json!({ "path": r"C:\Users\mo\Secrets\keys.txt" })));
    let Some(Err(why)) = refused else { panic!("a path outside was not refused: {refused:?}") };
    assert!(why.contains(r"C:\Users\mo\Documents"), "the refusal does not name the granted folder: {why}");
    for (tool, input) in
        [("local_exec", json!({ "command": "del notes.txt", "cwd": r"C:\Users\mo\Documents" })), ("local_delete", json!({ "path": r"C:\Users\mo\Documents\notes.txt" }))]
    {
        let asked = gate(&s.k, tool, on(input));
        let Some(Ok((why, rule))) = asked else { panic!("{tool} on a computer set to allow ran without the person: {asked:?}") };
        assert_eq!(rule.as_deref(), Some(POLICY_ASK), "{tool}");
        assert!(why.contains("on desk"), "{why}");
        assert!(crate::asks::always_offered(rule.as_deref()), "the policy's ask did not offer Allow always");
    }
    s.done().await;
}

/// What the machine sends back crosses the wire whole: a picture at the
/// cap, and words past the limit (an agent from before cut nothing), which
/// arrive cut and say so.
#[tokio::test]
async fn an_answer_crosses_the_wire_whole_and_is_judged_after() {
    let s = server_with("", |_| Router::new()).await;
    let mo = s.token("mo").await;
    let (_, v) = connect(&s, &mo, json!({ "name": "desk", "folders": ["/home/mo"], "mode": "allow", "os": "linux" })).await;
    let id = v["id"].as_str().unwrap().to_string();
    let (b64, picture) = picture_at_the_cap();
    let long = "y".repeat(MAX_TEXT_BYTES * 4);
    for (tool, op, text) in [("local_capture", "capture", picture), ("local_read_file", "read", long.clone())] {
        let on = id.clone();
        let waiting = tokio::spawn(async move { crate::local::run_on(&on, json!({ "op": op, "by_person": false })).await });
        let (code, job) = s.get(&mo, &format!("/v1/local/computers/{id}/next")).await;
        assert_eq!(code, 200, "{job}");
        let (code, v) = s.post(&mo, &format!("/v1/local/computers/{id}/result"), json!({ "job": job["id"], "ok": true, "text": text })).await;
        assert_eq!(code, 200, "the server refused the answer to {op}: {v}");
        let (Some((ok, got)), _) = waiting.await.unwrap() else { panic!("no answer to {op}") };
        let (words, _, data) = answer(tool, ok, &got);
        if op == "capture" {
            assert_eq!(data.unwrap()["image_b64"].as_str().unwrap(), b64, "the picture was cut on the way");
        } else {
            assert!(words.ends_with(&format!("the whole was {} bytes, and only the first {MAX_TEXT_BYTES} are shown]", long.len())), "the cut was not marked");
        }
    }
    s.done().await;
}

/// The model is told the folders each computer granted before its first
/// call: in the path field of the computer's tools, and so of
/// `their_computer`, written as the person would write them.
#[test]
fn the_tools_name_the_granted_folders() {
    let computer = |name: &str, folders: &[&str], os, removed| crate::local::Computer {
        id: name.into(),
        person: "mo".into(),
        name: name.into(),
        folders: folders.iter().map(|f| f.to_string()).collect(),
        mode: crate::local::Mode::Allow,
        removed,
        os,
    };
    let computers = [
        computer("desk", &[r"\\?\C:\Users\mo\Documents", r"\\?\D:\Work"], Os::Windows, false),
        computer("laptop", &["/home/mo/work"], Os::Unix, false),
        computer("old", &["/home/mo/gone"], Os::Unix, true),
    ];
    let offered = specs(&computers);
    let path = |t: &ToolSpec| t.input_schema["properties"]["path"]["description"].as_str().unwrap_or_default().to_string();
    let read = offered.iter().find(|t| t.name == "local_read_file").unwrap();
    assert!(path(read).contains(r"desk: C:\Users\mo\Documents, D:\Work; laptop: /home/mo/work"), "{}", path(read));
    assert!(!path(read).contains("gone"), "a removed computer's folders were named: {}", path(read));
    let merged = crate::tool_registry::actions::merge(offered.clone());
    let their = merged.iter().find(|t| t.name == "their_computer").unwrap();
    assert!(path(their).contains("laptop: /home/mo/work"), "{}", path(their));
    assert_eq!(path(specs(&[]).iter().find(|t| t.name == "local_read_file").unwrap()), "an absolute path inside a granted folder");
}
