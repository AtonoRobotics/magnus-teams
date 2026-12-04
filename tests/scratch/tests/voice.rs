//! Voice through the HTTP API, against a stand-in voice service (`[voice]`):
//! read-aloud and speech to text go to it and come back to anyone signed in;
//! with no voice service, 503, so the app uses its system's own. Speech is
//! passed on as it is made, so the first words play before the last are
//! ready. Each person hears the voice and pace they chose in Settings. A piece has a
//! length, a number at once and a time. A message said aloud in a voice
//! conversation tells its turn that the answer is heard.

use base64::Engine;
use magnus_invariants::*;
use magnus_scratch::FakeVoice;
use serde_json::{json, Value};
use std::time::Duration;

const TEXT: &str = "Revenue went up every quarter; nothing needs you today.";
const SOUND: &[u8] = b"first half of the voice, then the second half";

/// `/v1/speak` as the app asks it, for its raw response.
async fn speak(api: &Api, text: &str) -> reqwest::Response {
    reqwest::Client::new().post(format!("{}/v1/speak", api.base)).bearer_auth(&api.token).json(&json!({ "text": text })).send().await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_speaks_and_writes_down_through_its_voice_service() {
    let m = FakeModel::start(steps(vec![])).await;
    let mut app = TestServer::start(Spec::default(), &m).await;
    let alice = app.api("alice");
    let (st, v) = alice.post("/v1/speak", json!({ "text": TEXT })).await;
    assert_eq!(st, 503, "no voice is installed, yet: {v}");
    assert_eq!(alice.get("/v1/me").await.1["voice"], false);

    let voice = FakeVoice::held(SOUND).await;
    magnus_scratch::reconfigure(&mut app, |c| voice.config(c, None)).await;
    assert_eq!(alice.get("/v1/me").await.1["voice"], true);

    let mut nobody = app.api("alice");
    nobody.token = String::new();
    assert_eq!(nobody.post("/v1/speak", json!({ "text": TEXT })).await.0, 401);
    assert_eq!(alice.post("/v1/speak", json!({ "text": "  " })).await.0, 400);

    // The first half arrives while the voice is still making the second.
    let mut r = speak(&alice, TEXT).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], format!("audio/L16; rate={}; channels=1", FakeVoice::RATE));
    let first = tokio::time::timeout(Duration::from_secs(5), r.chunk()).await.expect("nothing was passed on until the voice finished");
    let mut got = first.unwrap().unwrap().to_vec();
    assert!(got.len() < SOUND.len(), "the whole sound came at once");
    voice.finish();
    while let Some(more) = r.chunk().await.unwrap() {
        got.extend_from_slice(&more);
    }
    assert_eq!(got, SOUND);
    assert_eq!(voice.spoken(), [json!({ "text": TEXT, "voice": "US_Emma", "speed": 1.0 })], "someone who chose no voice is not heard in the default one");

    let voice = FakeVoice::start(SOUND, "book the hotel", Duration::ZERO).await;
    magnus_scratch::reconfigure(&mut app, |c| voice.config(c, None)).await;

    let clip = b"OggS a voice clip";
    let (st, v) = alice.post("/v1/transcribe", json!({ "data_b64": base64::engine::general_purpose::STANDARD.encode(clip) })).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["text"], "book the hotel");
    assert_eq!(voice.heard(), [clip.to_vec()], "the audio did not reach the voice service as it was");
    assert_eq!(alice.post("/v1/transcribe", json!({ "data_b64": "not base64!" })).await.0, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_person_hears_the_voice_they_chose() {
    let m = FakeModel::start(steps(vec![])).await;
    let mut app = TestServer::start(Spec::default(), &m).await;
    let voice = FakeVoice::start(SOUND, "", Duration::ZERO).await;
    magnus_scratch::reconfigure(&mut app, |c| voice.config(c, None)).await;
    let (alice, bob) = (app.api("alice"), app.api("bob"));

    let (st, v) = alice.get("/v1/voices").await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["installed"], true);
    let ids: Vec<&str> = v["voices"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["US_Emma", "US_Daniel", "UK_Charlotte", "UK_George", "AU_Olivia"]);
    assert!(v["voices"].as_array().unwrap().iter().all(|c| c["name"].is_string() && c["about"].is_string()), "{v}");
    assert_eq!(v["speeds"], json!({ "slowest": 0.75, "fastest": 1.3, "normal": 1.0 }));
    assert_eq!(alice.get("/v1/preferences").await.1["voice"], "US_Emma");
    assert_eq!(alice.get("/v1/preferences").await.1["voice_speed"], 1.0);

    let (st, v) = alice.put("/v1/preferences", json!({ "voice": "AU_Olivia" })).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["voice"], "AU_Olivia");
    for wrong in [json!("Darth"), json!(""), json!(3)] {
        assert_eq!(alice.put("/v1/preferences", json!({ "voice": wrong })).await.0, 400, "{wrong} became a voice");
    }
    assert_eq!(alice.put("/v1/preferences", json!({ "voice_speed": 1.2 })).await.0, 200);
    for wrong in [json!(2.0), json!(0.5), json!("fast"), json!(true)] {
        assert_eq!(alice.put("/v1/preferences", json!({ "voice_speed": wrong })).await.0, 400, "{wrong} became a pace");
    }

    assert_eq!(speak(&alice, TEXT).await.status(), 200);
    assert_eq!(speak(&bob, TEXT).await.status(), 200);
    let heard: Vec<Value> = voice.spoken().into_iter().map(|b| json!([b["voice"], b["speed"]])).collect();
    assert_eq!(heard, [json!(["AU_Olivia", 1.2]), json!(["US_Emma", 1.0])], "one person's choice changed another's voice, or was not sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn speech_has_a_length_a_number_at_once_and_a_time() {
    let m = FakeModel::start(steps(vec![])).await;
    let mut app = TestServer::start(Spec::default(), &m).await;
    let slow = FakeVoice::start(SOUND, "", Duration::from_secs(2)).await;
    magnus_scratch::reconfigure(&mut app, |c| slow.config(c, Some(1))).await;
    let alice = app.api("alice");
    assert_eq!(alice.post("/v1/speak", json!({ "text": "word ".repeat(1000) })).await.0, 413, "a whole book was read aloud at once");
    let start = std::time::Instant::now();
    let (st, _) = alice.post("/v1/speak", json!({ "text": "Hello." })).await;
    assert_eq!(st, 504, "a piece that takes too long was not stopped");
    assert!(start.elapsed() < Duration::from_millis(1900), "it was not stopped in time");
    // Six at once: the server asks for four, and the rest are told to wait.
    let codes: Vec<u16> = futures::future::join_all((0..6).map(|_| {
        let a = app.api("alice");
        async move { a.post("/v1/speak", json!({ "text": "Hello." })).await.0.as_u16() }
    }))
    .await;
    assert!(codes.contains(&429), "every piece was asked at once: {codes:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_said_aloud_tells_its_turn_the_answer_is_heard() {
    let m = FakeModel::start(script(|_| async { Reply::Text("Thursday at two works.".into()) })).await;
    let app = TestServer::start(Spec::default(), &m).await;
    let alice = app.api("alice");
    const HEARD: &str = "they hear it rather than read it";

    let (st, v) = alice.post("/v1/chat", json!({ "text": "When am I free this week?", "voice": true })).await;
    assert_eq!(st.as_u16(), 201, "{v}");
    alice.wait_settled(v["task_id"].as_str().unwrap()).await;
    assert!(m.requests().iter().any(|r| r.text().contains(HEARD)), "the spoken turn was not told its answer is heard");

    let typed = m.requests().len();
    let (st, v) = alice.post("/v1/chat", json!({ "text": "And next week?", "thread": v["thread"] })).await;
    assert_eq!(st.as_u16(), 201, "{v}");
    alice.wait_settled(v["task_id"].as_str().unwrap()).await;
    assert!(!m.requests()[typed..].iter().any(|r| r.text().contains(HEARD)), "a typed turn was told it is heard");
}
