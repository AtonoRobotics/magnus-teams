//! A job an app's action starts is waited out, and what it made is shown
//! in the chat (`app_jobs`).

use super::*;
use crate::admin_app::tests::server_with;
use crate::apps::{AppTool, CallOutput};
use crate::transport::fake::Fake;
use crate::transport::Kind;
use axum::routing::get;
use axum::Router;
use serde_json::json;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

fn tool(name: &str) -> AppTool {
    AppTool { name: name.into(), description: format!("{name}."), input_schema: json!({ "type": "object" }), annotations: json!({}) }
}

fn answer(v: Value) -> Result<CallOutput, crate::apps::CallError> {
    Ok(CallOutput { text: v.to_string(), structured: None, is_error: false })
}

/// The pipeline's futures are deep: the server runs them on big worker
/// stacks (`cli.rs`), and so does this test.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

/// Canva's catalog entry: `create-design` is followed through
/// `get-create-design-async-job` and shown through `get-design-pages`,
/// each a read of Canva's, by the fields Canva's answers carry.
#[test]
fn canva_follows_its_design_job_and_shows_the_design() {
    let m = crate::catalog::manifest("canva").unwrap();
    let risk = |t: &str| m.tools.get(t).cloned();
    for (t, after) in &m.after {
        assert_eq!(after.fault(t, risk), None, "{t}");
    }
    let follow = m.after["create-design"].follow.as_ref().unwrap();
    let pending = json!({ "job_id": "j1", "status": "pending", "continuation_token": "t1", "polling_policy": { "wait_seconds": 15 } });
    assert!(still_running(follow, &pending));
    assert_eq!(wait_secs(follow, &pending), 15);
    assert_eq!(input_from(&follow.input, &pending), Some(json!({ "job_id": "j1", "continuation_token": "t1" })));
    let done = json!({ "job_id": "j1", "status": "completed", "design": { "id": "D1", "url": "https://www.canva.com/d/x", "edit_url": "https://www.canva.com/d/x" } });
    assert!(!still_running(follow, &done));
    let show = m.after["create-design"].show.as_ref().unwrap();
    assert_eq!(input_from(&show.input, &pending), None, "a job still running was taken for a design made");
    assert_eq!(input_from(&show.input, &done).unwrap()["design_id"], "D1");
    let pages =
        json!({ "items": [{ "index": 1, "thumbnail": { "url": "https://media.canva.com/p1.png" } }, { "index": 2, "thumbnail": { "url": "https://media.canva.com/p2.png" } }] });
    assert_eq!(pictures(show, &pages), vec!["https://media.canva.com/p1.png", "https://media.canva.com/p2.png"]);
}

/// A wait the app names is kept within bounds, and one it does not name is the default.
#[test]
fn the_wait_between_asks_is_bounded() {
    let f = Follow { read: "r".into(), input: BTreeMap::new(), status: "/s".into(), running: vec!["pending".into()], wait: Some("/w".into()) };
    assert_eq!(wait_secs(&f, &json!({ "w": 0 })), FOLLOW_WAIT_MIN_SECS);
    assert_eq!(wait_secs(&f, &json!({ "w": 3600 })), FOLLOW_WAIT_MAX_SECS);
    assert_eq!(wait_secs(&f, &json!({})), FOLLOW_WAIT_DEFAULT_SECS);
}

/// What follows an action reads only with a read tool of the same app.
#[test]
fn what_follows_reads_only() {
    let show = Show { read: "update".into(), input: BTreeMap::new(), items: "/items".into(), image: "/url".into(), name: "x".into() };
    let after = After { follow: None, show: Some(show) };
    let risk = |t: &str| Some(if t == "update" || t == "make" { "reversible_write" } else { "read" }.to_string());
    assert!(after.fault("make", risk).is_some_and(|w| w.contains("not a read tool")));
}

/// A design made in a job reaches the person: the server waits the job
/// out, so the model's answer is the finished design, and the design's
/// page is put in the chat. Before, the answer was the job still pending,
/// and nothing reached the chat.
#[test]
fn a_design_made_in_a_job_is_finished_and_shown_in_the_chat() {
    on_big_stacks(async {
        let fake = Fake { tools: vec![tool("create-design"), tool("get-create-design-async-job"), tool("get-design-pages")], ..Fake::new(Kind::McpHttp) };
        let (url, fake) = fake.install();
        let app = format!(
            "[web]\nallow_private_networks = true\n\
             [[connectors]]\nname = \"canva\"\nurl = \"{url}\"\naudience = \"private\"\nlabel = \"private+untrusted\"\n\
             [connectors.tools.create-design]\nrisk = \"reversible_write\"\nreach = \"self\"\n\
             [connectors.tools.get-create-design-async-job]\nrisk = \"read\"\n[connectors.tools.get-design-pages]\nrisk = \"read\"\n\
             [connectors.after.create-design.follow]\nread = \"get-create-design-async-job\"\ninput = {{ job_id = \"/job_id\", continuation_token = \"/continuation_token\" }}\n\
             status = \"/status\"\nrunning = [\"pending\", \"in_progress\"]\nwait = \"/polling_policy/wait_seconds\"\n\
             [connectors.after.create-design.show]\nread = \"get-design-pages\"\ninput = {{ design_id = \"/design/id\" }}\nitems = \"/items\"\nimage = \"/thumbnail/url\"\nname = \"Canva design\"\n"
        );
        let s = server_with(&app, |_| Router::new().route("/page1.png", get(|| async { ([(reqwest::header::CONTENT_TYPE, "image/png")], PNG) }))).await;
        fake.answers.lock().unwrap().extend([
            answer(json!({ "job_id": "j1", "status": "pending", "continuation_token": "t1", "polling_policy": { "wait_seconds": 1 } })),
            answer(json!({ "job_id": "j1", "status": "completed", "design": { "id": "D1", "url": "https://www.canva.com/d/x", "edit_url": "https://www.canva.com/d/x" } })),
            answer(json!({ "items": [{ "index": 1, "thumbnail": { "url": format!("{}/page1.png", s.base) } }] })),
        ]);
        let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" });
        let created = json!({ "kind": "task_created", "task": "t_c", "run": "r_c", "person": "mo", "config": config });
        s.k.emit("person:mo", serde_json::from_value(created).unwrap()).await.unwrap();
        let a = Action {
            run: "r_c".into(),
            call_id: "c1".into(),
            step_id: "s1.0".into(),
            tool: "canva__create-design".into(),
            input: json!({ "brief": "a slide" }),
            issuer: Issuer::Model,
        };
        let v = s.k.execute(a).await.unwrap();
        let Verdict::Done { text, is_error: false, .. } = v else { panic!("create-design did not succeed: {v:?}") };
        assert!(text.contains("completed") && text.contains("D1"), "the answer was not the finished design: {text}");
        assert!(text.contains("Shown to the person in this chat"), "the answer does not say the design was shown: {text}");
        let sent: Vec<(String, Value)> = fake.sent().into_iter().map(|x| (x.tool, x.args)).collect();
        assert_eq!(sent[1], ("get-create-design-async-job".to_string(), json!({ "job_id": "j1", "continuation_token": "t1" })));
        assert_eq!(sent[2], ("get-design-pages".to_string(), json!({ "design_id": "D1" })));
        let outputs: Vec<OutputPayload> = s.k.log.load().await.unwrap().into_iter().filter_map(|e| if let Ev::Output(o) = e.ev { Some(o) } else { None }).collect();
        assert_eq!(outputs.len(), 1, "the design was not put in the chat");
        assert_eq!((outputs[0].run.as_str(), outputs[0].name.as_str(), outputs[0].media_type.as_str()), ("r_c", "Canva design.png", "image/png"));
        assert_eq!(base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &outputs[0].data_b64).unwrap(), PNG);
        s.done().await;
    });
}
