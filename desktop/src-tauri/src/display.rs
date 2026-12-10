//! A takeover's screen. The webview cannot trust the server's pinned
//! certificate, so the app carries the display's bytes itself.
use crate::{App, Res};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::Connector;

const DISPLAY_PROTOCOL: &str = "magnus.display";
/// The screen sent through one deflate stream; the page inflates it.
const DEFLATE_PROTOCOL: &str = "magnus.display.deflate";
const MAX_DISPLAY_QUEUE: usize = 256;
const MAX_DISPLAYS: usize = 16;
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn valid_proto_token(s: &str) -> bool {
    !s.is_empty() && !s.bytes().any(|b| b <= 0x20 || b == 0x7f || b == b',')
}

/// What the app offers: the deflated screen first when the page can read it.
fn offered(prefix: &str, ticket: &str, deflate: bool) -> String {
    if deflate {
        format!("{prefix}{ticket}, {DEFLATE_PROTOCOL}, {DISPLAY_PROTOCOL}")
    } else {
        format!("{prefix}{ticket}, {DISPLAY_PROTOCOL}")
    }
}

#[derive(Default)]
pub struct Displays(Mutex<HashMap<String, mpsc::Sender<Vec<u8>>>>);

impl Displays {
    pub fn close_all(&self) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn display_open(
    events: AppHandle,
    app: State<'_, App>,
    displays: State<'_, Displays>,
    handle: String,
    computer: String,
    ticket: String,
    prefix: String,
    deflate: Option<bool>,
) -> Res<()> {
    if computer.is_empty() || !computer.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err("not a computer id".into());
    }
    if !valid_proto_token(&prefix) || !valid_proto_token(&ticket) {
        return Err("invalid display ticket".into());
    }
    {
        let map = displays.0.lock().map_err(|e| e.to_string())?;
        if !map.contains_key(&handle) && map.len() >= MAX_DISPLAYS {
            return Err("too many open displays".into());
        }
    }
    let (url, tls) = app.display_tls()?;
    let target = format!("{}/v1/computers/{computer}/display", url.replacen("http", "ws", 1));
    let mut request = target.into_client_request().map_err(|e| e.to_string())?;
    let offered = offered(&prefix, &ticket, deflate.unwrap_or(false));
    request.headers_mut().insert("sec-websocket-protocol", HeaderValue::from_str(&offered).map_err(|e| e.to_string())?);
    let connector = tls.map(|t| Connector::Rustls(Arc::new(t)));
    let (socket, response) = tokio_tungstenite::connect_async_tls_with_config(request, None, false, connector).await.map_err(|e| format!("The screen could not be opened: {e}"))?;
    // An older server chooses the raw screen whatever is offered.
    let z = response.headers().get("sec-websocket-protocol").and_then(|v| v.to_str().ok()) == Some(DEFLATE_PROTOCOL);
    let (to_screen, mut from_person) = mpsc::channel::<Vec<u8>>(MAX_DISPLAY_QUEUE);
    {
        let mut map = displays.0.lock().map_err(|e| e.to_string())?;
        if !map.contains_key(&handle) && map.len() >= MAX_DISPLAYS {
            return Err("too many open displays".into());
        }
        map.insert(handle.clone(), to_screen);
    }
    tokio::spawn(async move {
        let (mut sink, mut stream) = socket.split();
        let reason = loop {
            tokio::select! {
                from_screen = stream.next() => match from_screen {
                    Some(Ok(Message::Binary(b))) => { let _ = events.emit("display-bytes", json!({ "handle": handle, "b64": B64.encode(&b), "z": z })); }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => break Some(e.to_string()),
                    None => break None,
                },
                to_send = from_person.recv() => match to_send {
                    Some(bytes) => { if let Err(e) = sink.send(Message::Binary(bytes.into())).await { break Some(e.to_string()); } }
                    None => { let _ = sink.close().await; break None; }
                },
            }
        };
        if let Ok(mut d) = events.state::<Displays>().0.lock() {
            d.remove(&handle);
        }
        let _ = events.emit("display-end", json!({ "handle": handle, "reason": reason }));
    });
    Ok(())
}

#[tauri::command]
pub fn display_send(displays: State<'_, Displays>, handle: String, b64: String) -> Res<()> {
    let bytes = B64.decode(b64).map_err(|e| e.to_string())?;
    if let Some(d) = displays.0.lock().map_err(|e| e.to_string())?.get(&handle) {
        let _ = d.try_send(bytes);
    }
    Ok(())
}

#[tauri::command]
pub fn display_close(displays: State<'_, Displays>, handle: String) {
    if let Ok(mut d) = displays.0.lock() {
        d.remove(&handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deflated_screen_is_offered_first_and_only_when_the_page_reads_it() {
        assert_eq!(offered("magnus.ticket.", "t", true), "magnus.ticket.t, magnus.display.deflate, magnus.display");
        assert_eq!(offered("magnus.ticket.", "t", false), "magnus.ticket.t, magnus.display");
        assert!(valid_proto_token("magnus.ticket."));
        assert!(!valid_proto_token("bad,token"));
        assert!(!valid_proto_token("bad token"));
        assert!(!valid_proto_token("bad\rtoken"));
        assert!(!valid_proto_token(""));
    }

    #[test]
    fn close_all_drops_all_display_senders() {
        let d = Displays::default();
        let (tx, _rx) = mpsc::channel(1);
        d.0.lock().unwrap().insert("h1".into(), tx);
        d.close_all();
        assert!(d.0.lock().unwrap().is_empty());
    }
}
