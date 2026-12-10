//! Magnus's voice, passed to the page as the server makes it, so the first
//! words play while the rest are still being made. A command's answer
//! cannot stream, so the sound goes over a channel the page hands in: raw
//! 16-bit mono samples, then `{"end": true}` (with `error` when it broke).

use crate::{body_of, App, Res};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;

/// The streams playing, by the page's id for each, so it can stop one.
static PLAYING: Mutex<Option<HashMap<String, tokio::task::AbortHandle>>> = Mutex::new(None);

fn playing() -> std::sync::MutexGuard<'static, Option<HashMap<String, tokio::task::AbortHandle>>> {
    PLAYING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The server's answer before its sound: a status other than 200 carries
/// the server's error, and 200 the rate the samples are at.
#[derive(serde::Serialize)]
pub(crate) struct Started {
    status: u16,
    rate: Option<u32>,
    error: Option<Value>,
}

/// The sample rate in `audio/L16; rate=44100; channels=1`.
fn rate_of(media_type: &str) -> Option<u32> {
    media_type.split(';').filter_map(|p| p.trim().strip_prefix("rate=")).find_map(|r| r.trim().parse().ok())
}

/// `text` spoken in the server's voice, its sound sent to `sound` as it comes.
#[tauri::command]
pub(crate) async fn voice_start(app: State<'_, App>, id: String, text: String, sound: Channel<InvokeResponseBody>) -> Res<Started> {
    let (url, c, token) = app.session()?;
    let r = c.post(format!("{url}/v1/speak")).bearer_auth(&token).json(&json!({ "text": text })).send().await.map_err(|e| e.to_string())?;
    if r.status() != reqwest::StatusCode::OK {
        let (status, body) = body_of(r).await;
        return Ok(Started { status, rate: None, error: Some(body) });
    }
    let media_type = r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let rate = rate_of(media_type).ok_or_else(|| format!("the server's voice came as {media_type:?}, with no rate"))?;
    let mut list = playing();
    let key = id.clone();
    let job = tokio::spawn(async move {
        let mut stream = r.bytes_stream();
        let mut broke = None;
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    if sound.send(InvokeResponseBody::Raw(bytes.to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    broke = Some(e.to_string());
                    break;
                }
            }
        }
        let _ = sound.send(InvokeResponseBody::Json(json!({ "end": true, "error": broke }).to_string()));
        if let Some(list) = playing().as_mut() {
            list.remove(&key);
        }
    });
    // Held across the spawn, so a stream that ends at once is still removed.
    if let Some(prev) = list.get_or_insert_with(HashMap::new).insert(id, job.abort_handle()) {
        prev.abort();
    }
    Ok(Started { status: 200, rate: Some(rate), error: None })
}

/// Stops a stream the page no longer wants: the server stops making it.
#[tauri::command]
pub(crate) fn voice_stop(id: String) {
    if let Some(job) = playing().as_mut().and_then(|list| list.remove(&id)) {
        job.abort();
    }
}

/// Stops all playing streams (e.g. when the session ends).
pub(crate) fn stop_all() {
    if let Some(mut map) = playing().take() {
        for (_, job) in map.drain() {
            job.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::rate_of;

    #[test]
    fn the_rate_is_read_from_the_media_type() {
        assert_eq!(rate_of("audio/L16; rate=44100; channels=1"), Some(44100));
        assert_eq!(rate_of("audio/L16;rate=24000"), Some(24000));
        assert_eq!(rate_of("audio/L16"), None);
        assert_eq!(rate_of("audio/L16; rate=fast"), None);
    }
}
