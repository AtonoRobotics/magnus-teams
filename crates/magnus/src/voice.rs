//! The voice service (`voice/` in this repository): speech to text and
//! Magnus's answers spoken, on this server or a GPU machine beside it
//! (`[voice] url`). Audio and text go only to that service, which is the
//! server owner's own machine, never to an outside provider.

use crate::config::Voice;
use anyhow::{anyhow, Context, Result};
use std::sync::OnceLock;
use std::time::Duration;

/// The most text one request speaks: the app asks a sentence at a time.
pub const MAX_SPEAK: usize = 2000;
/// Pieces of speech asked of the service at once, from everyone: a voice
/// conversation asks for the next sentence while the last one plays.
const SPEAKING: usize = 4;

/// A voice a person may choose in Settings: the service's name for it, and
/// how it is shown.
#[derive(serde::Serialize)]
pub struct Choice {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
}

/// The voice service's English voices: Ming-3.0-tts's own, and the ones
/// made for Magnus with its voice design (Daniel and Olivia).
pub const VOICES: [Choice; 5] = [
    Choice { id: "US_Emma", name: "Emma", about: "American English, a woman's voice" },
    Choice { id: "US_Daniel", name: "Daniel", about: "American English, a man's voice" },
    Choice { id: "UK_Charlotte", name: "Charlotte", about: "British English, a woman's voice" },
    Choice { id: "UK_George", name: "George", about: "British English, a man's voice" },
    Choice { id: "AU_Olivia", name: "Olivia", about: "Australian English, a woman's voice" },
];

/// The voice of anyone who has not chosen one.
pub const DEFAULT_VOICE: &str = "US_Emma";

/// How much slower or faster than its own pace a person may hear the
/// voice. The service makes speech in 0.7 of its playing time, so faster
/// than this it would leave gaps between sentences (`voice/pace.py`).
pub const SLOWEST_SPEED: f64 = 0.75;
pub const FASTEST_SPEED: f64 = 1.3;
/// The pace of anyone who has not chosen one: the voice's own.
pub const NORMAL_SPEED: f64 = 1.0;

/// Whether `speed` is a pace a person may choose.
pub fn speed_ok(speed: f64) -> bool {
    (SLOWEST_SPEED..=FASTEST_SPEED).contains(&speed)
}

/// Whether `id` names one of `VOICES`.
pub fn known(id: &str) -> bool {
    VOICES.iter().any(|v| v.id == id)
}

/// How long opening a connection to the voice service may take.
const VOICE_CONNECT_WAIT_SECS: Duration = Duration::from_secs(10);

fn client() -> Result<&'static reqwest::Client> {
    static C: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    match C.get_or_init(|| crate::egress_client::configured_connect(VOICE_CONNECT_WAIT_SECS).map_err(|e| format!("{e:#}"))) {
        Ok(c) => Ok(c),
        Err(e) => Err(anyhow!("{e}")),
    }
}

fn at(cfg: &Voice, path: &str) -> Result<url::Url> {
    cfg.url.join(path).with_context(|| format!("the voice service's {path} address"))
}

/// Concurrent transcriptions allowed at once, matching `SPEAKING`.
const TRANSCRIBING: usize = 4;
/// The most audio one transcription takes, from the app or a channel.
pub const AUDIO_MAX_BYTES: usize = 10 * 1024 * 1024;

/// Why audio was not written down. Every place that hears audio (the app's
/// dictation and voice conversations, a Telegram voice note, a Slack clip)
/// tells the person the same thing for each.
#[derive(Debug)]
pub enum HearError {
    /// This server has no voice service.
    Off,
    /// Every transcription slot is taken: try again in a moment.
    Busy,
    /// More than `AUDIO_MAX_BYTES`.
    TooLong,
    /// The service could not be reached or failed.
    Failed(anyhow::Error),
}

impl std::fmt::Display for HearError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HearError::Off => write!(f, "voice is not installed on this server"),
            HearError::Busy => write!(f, "speech to text is busy; try again in a moment"),
            HearError::TooLong => write!(f, "the audio is over {} MB", AUDIO_MAX_BYTES / 1024 / 1024),
            HearError::Failed(e) => write!(f, "speech to text failed: {e:#}"),
        }
    }
}

/// The largest `/v1/transcribe` body: `AUDIO_MAX_BYTES` as base64, and its JSON.
pub const TRANSCRIBE_BODY_MAX_BYTES: usize = AUDIO_MAX_BYTES / 3 * 4 + 64 * 1024;
// The route takes all the audio the service does (axum's own limit was 2 MB).
const _: () = assert!(TRANSCRIBE_BODY_MAX_BYTES > AUDIO_MAX_BYTES);

/// A language the speech is in, as Whisper names it (`en`, `de`, `yue`):
/// two or three lowercase letters. Anything else is no hint.
pub fn language_hint(asked: Option<&str>) -> Option<&str> {
    asked.map(str::trim).filter(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()))
}

/// The words in `audio` (any format ffmpeg reads), written down by the
/// voice service; in `language` when one is known, so a short turn is not
/// taken for another language.
pub async fn transcribe(voice: Option<&Voice>, audio: Vec<u8>, language: Option<&str>) -> std::result::Result<String, HearError> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(TRANSCRIBING);
    let cfg = voice.ok_or(HearError::Off)?;
    if audio.len() > AUDIO_MAX_BYTES {
        return Err(HearError::TooLong);
    }
    let _slot = SLOTS.try_acquire().map_err(|_| HearError::Busy)?;
    written(cfg, audio, language_hint(language)).await
}

/// The service's words for `audio`. A service that says it is busy (429),
/// or does not answer within `[voice] timeout_s` because its queue is long,
/// is busy, as for `speak`; anything else that goes wrong failed.
async fn written(cfg: &Voice, audio: Vec<u8>, language: Option<&str>) -> std::result::Result<String, HearError> {
    let busy_or_failed = |e: reqwest::Error, what: &'static str| if e.is_timeout() { HearError::Busy } else { HearError::Failed(anyhow::Error::new(e).context(what)) };
    let url = at(cfg, "transcribe").map_err(HearError::Failed)?;
    // The language as `Content-Language`: a service from before it was told
    // one ignores the header and still writes the audio down.
    let mut asked = client().map_err(HearError::Failed)?.post(url).header(reqwest::header::CONTENT_TYPE, "application/octet-stream");
    if let Some(language) = language {
        asked = asked.header(reqwest::header::CONTENT_LANGUAGE, language);
    }
    let sent = asked.timeout(Duration::from_secs(cfg.timeout_s)).body(audio).send().await;
    let r = sent.map_err(|e| busy_or_failed(e, "reach the voice service"))?;
    let status = r.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(HearError::Busy);
    }
    if !status.is_success() {
        return Err(HearError::Failed(anyhow!("speech to text failed: {status} {}", r.text().await.unwrap_or_default())));
    }
    let v: serde_json::Value = r.json().await.map_err(|e| busy_or_failed(e, "the voice service's answer"))?;
    Ok(v["text"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Why a piece was not spoken.
#[derive(Debug)]
pub enum SpeakError {
    TooLong,
    Busy,
    TimedOut,
    Failed(anyhow::Error),
}

/// Speech on its way: 16-bit mono samples as the voice makes them, at the
/// rate its media type names (`audio/L16; rate=...`).
pub struct Speech {
    pub media_type: String,
    pub body: axum::body::Body,
}

/// `text` spoken in `voice` (one of `VOICES`) at `speed` times its pace,
/// streamed as it is made, at most `SPEAKING` pieces at a time and each
/// within `[voice] timeout_s`. A listener who stops listening drops the
/// stream, and the voice stops.
pub async fn speak(cfg: &Voice, text: &str, voice: &str, speed: f64) -> std::result::Result<Speech, SpeakError> {
    use futures::StreamExt;
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(SPEAKING);
    if text.chars().count() > MAX_SPEAK {
        return Err(SpeakError::TooLong);
    }
    let Ok(slot) = SLOTS.try_acquire() else { return Err(SpeakError::Busy) };
    let url = at(cfg, "speak").map_err(SpeakError::Failed)?;
    let http = client().map_err(SpeakError::Failed)?;
    let sent = http.post(url).timeout(Duration::from_secs(cfg.timeout_s)).json(&serde_json::json!({ "text": text, "voice": voice, "speed": speed })).send().await;
    let r = match sent {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return Err(SpeakError::TimedOut),
        Err(e) => return Err(SpeakError::Failed(anyhow::Error::new(e).context("reach the voice service"))),
    };
    let status = r.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(SpeakError::Busy);
    }
    if !status.is_success() {
        return Err(SpeakError::Failed(anyhow!("the voice service answered {status}: {}", r.text().await.unwrap_or_default())));
    }
    let media_type = r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    if !media_type.starts_with("audio/L16") {
        return Err(SpeakError::Failed(anyhow!("the voice service gave {media_type:?}, not audio/L16")));
    }
    // The slot is held until the last of the sound has gone.
    let body = axum::body::Body::from_stream(r.bytes_stream().map(move |chunk| {
        let _held = &slot;
        chunk
    }));
    Ok(Speech { media_type, body })
}

#[cfg(test)]
mod tests {
    use super::{written, HearError, Voice};
    use axum::http::StatusCode;
    use std::time::Duration;

    /// Longer than the service may take here.
    const HANGS: Duration = Duration::from_secs(30);

    /// A stand-in voice service whose `/transcribe` answers `status`, after
    /// `HANGS` when `hang`.
    /// It answers the language it was told, if any, after the words.
    async fn service(status: StatusCode, hang: bool) -> Voice {
        let app = axum::Router::new().route(
            "/transcribe",
            axum::routing::post(move |h: axum::http::HeaderMap| async move {
                if hang {
                    tokio::time::sleep(HANGS).await;
                }
                let told = h.get(axum::http::header::CONTENT_LANGUAGE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                (status, axum::Json(serde_json::json!({ "text": format!(" the  words {told}") })))
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = url::Url::parse(&format!("http://{}/", l.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(l, app).await });
        Voice { url, timeout_s: 1 }
    }

    /// The bug: a busy service (429, or a request that waited past its time
    /// in the queue) was told as audio that could not be made out.
    #[tokio::test]
    async fn a_busy_voice_service_is_busy_and_only_a_failure_failed() {
        let heard = written(&service(StatusCode::OK, false).await, vec![1], None).await;
        assert_eq!(heard.ok().as_deref(), Some("the words"));
        assert!(matches!(written(&service(StatusCode::TOO_MANY_REQUESTS, false).await, vec![1], None).await, Err(HearError::Busy)));
        assert!(matches!(written(&service(StatusCode::OK, true).await, vec![1], None).await, Err(HearError::Busy)));
        assert!(matches!(written(&service(StatusCode::INTERNAL_SERVER_ERROR, false).await, vec![1], None).await, Err(HearError::Failed(_))));
    }

    /// The bug: a short turn with no language was taken for another
    /// language and written down as other words. The app's language goes
    /// to the service; anything that is not a language name does not.
    #[tokio::test]
    async fn the_language_said_in_is_told_to_the_service() {
        let svc = service(StatusCode::OK, false).await;
        assert_eq!(written(&svc, vec![1], super::language_hint(Some("en"))).await.ok().as_deref(), Some("the words en"));
        assert_eq!(super::language_hint(Some("yue")), Some("yue"));
        for not in ["", "e", "en-US", "EN", "engl", "e&x"] {
            assert_eq!(super::language_hint(Some(not)), None, "{not:?} was taken for a language");
        }
    }

    /// The voice service (`voice/speak.py`) offers exactly the voices
    /// Settings lists, and each voice made for Magnus has its recording.
    #[test]
    fn the_service_speaks_every_voice_settings_offers() {
        let speak = include_str!("../../../voice/speak.py");
        let listed = |name: &str| -> Vec<String> {
            let line = speak.lines().find(|l| l.starts_with(&format!("{name} = ("))).unwrap_or_default();
            line.split('"').skip(1).step_by(2).map(str::to_string).collect()
        };
        let (named, made) = (listed("NAMED"), listed("MADE"));
        let mut service: Vec<String> = named.iter().chain(&made).cloned().collect();
        let mut offered: Vec<String> = super::VOICES.iter().map(|v| v.id.to_string()).collect();
        service.sort();
        offered.sort();
        assert_eq!(service, offered, "Settings offers a voice the service does not speak, or the other way round");
        assert!(super::known(super::DEFAULT_VOICE));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../voice/voices");
        for voice in &made {
            assert!(dir.join(format!("{voice}.wav")).is_file(), "{voice} has no recording in voice/voices");
        }
    }

    #[tokio::test]
    async fn voice_does_not_follow_redirects() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let target_hits = std::sync::Arc::new(AtomicUsize::new(0));
        let hits = target_hits.clone();
        let target = axum::Router::new().fallback(move || {
            let hits = hits.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (StatusCode::OK, axum::Json(serde_json::json!({ "text": "hijacked" })))
            }
        });
        let tl = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let turl = format!("http://{}/sink", tl.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(tl, target).await });

        let redir = axum::Router::new().route(
            "/transcribe",
            axum::routing::post(move || {
                let to = turl.clone();
                async move { (StatusCode::TEMPORARY_REDIRECT, [(axum::http::header::LOCATION, to)]) }
            }),
        );
        let rl = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = url::Url::parse(&format!("http://{}/", rl.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(rl, redir).await });

        let res = written(&Voice { url, timeout_s: 5 }, vec![1, 2, 3], None).await;
        assert!(matches!(res, Err(HearError::Failed(_))), "redirect was accepted: {res:?}");
        assert_eq!(target_hits.load(Ordering::SeqCst), 0, "voice followed a 307 redirect");
    }
}
