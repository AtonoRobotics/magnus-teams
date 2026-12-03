//! A stand-in for the voice service (`voice/`): it speaks by streaming the
//! sound it was set up with, as 16-bit mono at `RATE`, and writes down what
//! it was set up to hear, and keeps what it was asked, so a test sees
//! exactly what the server sent.

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::header::CONTENT_TYPE,
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Default)]
struct Kept {
    spoken: Vec<Value>,
    heard: Vec<Vec<u8>>,
}

struct Setup {
    /// One line per text spoken, for a check outside this process.
    log: Option<std::path::PathBuf>,
    sound: Vec<u8>,
    words: String,
    delay: Duration,
    /// The second half of each sound waits for `finish`, so a test sees
    /// the first half arrive while the rest is still being made.
    held: bool,
    finish: Notify,
    kept: Mutex<Kept>,
}

pub struct FakeVoice {
    pub url: String,
    setup: Arc<Setup>,
}

impl FakeVoice {
    /// The rate the stand-in says its sound is at.
    pub const RATE: usize = 24_000;

    /// It speaks `sound`, after `delay`, and hears `words`.
    pub async fn start(sound: &[u8], words: &str, delay: Duration) -> FakeVoice {
        Self::serve(Self::setup(sound, words, delay)).await
    }

    /// As `start`, holding the second half of each sound until `finish`.
    pub async fn held(sound: &[u8]) -> FakeVoice {
        Self::serve(Setup { held: true, ..Self::setup(sound, "", Duration::ZERO) }).await
    }

    /// As `start`, writing each text it speaks as a line of `log`.
    pub async fn logged(sound: &[u8], delay: Duration, log: &std::path::Path) -> FakeVoice {
        Self::serve(Setup { log: Some(log.into()), ..Self::setup(sound, "", delay) }).await
    }

    fn setup(sound: &[u8], words: &str, delay: Duration) -> Setup {
        Setup { log: None, sound: sound.to_vec(), words: words.into(), delay, held: false, finish: Notify::new(), kept: Mutex::default() }
    }

    async fn serve(setup: Setup) -> FakeVoice {
        let setup = Arc::new(setup);
        let app = Router::new().route("/speak", post(speak)).route("/transcribe", post(transcribe)).with_state(setup.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        FakeVoice { url, setup }
    }

    /// The server's `[voice]`, pointed here, with `timeout_s`.
    pub fn config(&self, c: &mut toml::Table, timeout_s: Option<i64>) {
        let mut v = toml::Table::new();
        v.insert("url".into(), self.url.clone().into());
        if let Some(t) = timeout_s {
            v.insert("timeout_s".into(), t.into());
        }
        c.insert("voice".into(), v.into());
    }

    /// Lets a held sound's second half go.
    pub fn finish(&self) {
        self.setup.finish.notify_one();
    }

    /// Each `/speak` body, in order.
    pub fn spoken(&self) -> Vec<Value> {
        self.setup.kept.lock().unwrap().spoken.clone()
    }

    /// Each `/transcribe` body, in order.
    pub fn heard(&self) -> Vec<Vec<u8>> {
        self.setup.kept.lock().unwrap().heard.clone()
    }
}

async fn speak(State(s): State<Arc<Setup>>, Json(b): Json<Value>) -> Response {
    if let Some(log) = &s.log {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
        writeln!(f, "{}", b["text"].as_str().unwrap_or_default()).unwrap();
    }
    s.kept.lock().unwrap().spoken.push(b);
    tokio::time::sleep(s.delay).await;
    let half = s.sound.len() / 2;
    let (first, rest) = (Bytes::copy_from_slice(&s.sound[..half]), Bytes::copy_from_slice(&s.sound[half..]));
    let held = s.clone();
    let parts = futures::stream::iter([Some(first), None]).then(move |part| {
        let (held, rest) = (held.clone(), rest.clone());
        async move {
            match part {
                Some(first) => Ok::<_, std::io::Error>(first),
                None => {
                    if held.held {
                        held.finish.notified().await;
                    }
                    Ok(rest)
                }
            }
        }
    });
    ([(CONTENT_TYPE, format!("audio/L16; rate={}; channels=1", FakeVoice::RATE))], Body::from_stream(parts)).into_response()
}

async fn transcribe(State(s): State<Arc<Setup>>, body: Bytes) -> Json<Value> {
    s.kept.lock().unwrap().heard.push(body.to_vec());
    Json(json!({ "text": s.words }))
}
