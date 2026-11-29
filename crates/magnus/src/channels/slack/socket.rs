//! Socket Mode: what Slack sends, over a WebSocket Magnus opens itself, for
//! a server Slack cannot post to (`[slack_bot] socket_mode`).
//!
//! The app-level token (`APP_TOKEN`, scope `connections:write`) asks Slack
//! for an address (`apps.connections.open`). Each envelope is acknowledged
//! by its id at once and handled after, as the Events API's posts are
//! (`inbound`); an event Slack sends again runs once. Slack ends a
//! connection now and then with `disconnect`, and Magnus opens another. A
//! connection that fails, or says nothing for `QUIET_MAX_SECS`, is opened
//! again after a wait that doubles up to `RECONNECT_MAX_SECS`. The token
//! is what makes the connection Slack's, so nothing here is signed.

use super::api::Web;
use super::{app_token, inbound, settings, APP_TOKEN};
use crate::kernel::Kernel;
use anyhow::{anyhow, Result};
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::Connector;

/// The first wait before opening a connection again, and the longest.
pub const RECONNECT_FIRST_SECS: Duration = Duration::from_secs(1);
pub const RECONNECT_MAX_SECS: Duration = Duration::from_secs(60);
/// How often Magnus pings Slack on a connection.
const PING_EVERY_SECS: Duration = Duration::from_secs(30);
/// How long a connection may say nothing, not even a pong, before Magnus
/// takes it as gone.
const QUIET_MAX_SECS: Duration = Duration::from_secs(90);
/// How long opening a connection may take.
const CONNECT_TIMEOUT_SECS: Duration = Duration::from_secs(20);
/// While the vault has no app-level token, how often to look again.
const NO_TOKEN_RECHECK_SECS: Duration = Duration::from_secs(60);

/// What one message from Slack asks of the connection.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Acknowledge the envelope with this id.
    Ack(String),
    /// Slack is ending this connection: open another.
    Reconnect,
    /// Nothing to answer (Slack's hello, or something unknown).
    Nothing,
}

/// Take one message from Slack: an event or a press is handed to `inbound`
/// to handle after, and every envelope is acknowledged.
pub fn take(k: &Arc<Kernel>, text: &str) -> Step {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Step::Nothing };
    match v["type"].as_str() {
        Some("disconnect") => return Step::Reconnect,
        Some("events_api") => {
            let p = &v["payload"];
            // Slack sends an event again when it was not acknowledged: it runs once.
            if p["type"] == "event_callback" && p["event_id"].as_str().is_some_and(|id| k.slack.taken.first(id)) {
                tokio::spawn(inbound::event(k.clone(), p.clone()));
            }
        }
        Some("interactive") => {
            tokio::spawn(inbound::interaction(k.clone(), v["payload"].clone()));
        }
        // Magnus has no slash commands: acknowledged, nothing else.
        _ => {}
    }
    v["envelope_id"].as_str().map_or(Step::Nothing, |id| Step::Ack(id.to_string()))
}

/// Slack's address for a connection: wss, or ws on this machine for a test.
pub fn checked(address: &str) -> Result<url::Url> {
    let u = url::Url::parse(address).map_err(|e| anyhow!("Slack gave a Socket Mode address that is not one: {e}"))?;
    let local = u.scheme() == "ws" && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    anyhow::ensure!(u.scheme() == "wss" || local, "Slack gave a Socket Mode address that is not wss://");
    Ok(u)
}

/// TLS for the connection, trusting the public roots.
fn tls() -> Result<Connector> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let c = rustls::ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(c)))
}

/// One connection, until Slack ends it (Ok) or it fails or goes quiet.
async fn session(k: &Arc<Kernel>, web: &Web, token: &str) -> Result<()> {
    let address = checked(&web.open_socket(token).await?)?;
    let opening = tokio_tungstenite::connect_async_tls_with_config(address.as_str(), None, false, Some(tls()?));
    // The address carries a ticket: no error says it.
    let (mut ws, _) = tokio::time::timeout(CONNECT_TIMEOUT_SECS, opening)
        .await
        .map_err(|_| anyhow!("Slack's Socket Mode did not answer"))?
        .map_err(|e| anyhow!("Slack's Socket Mode refused the connection: {}", without_address(&e)))?;
    tracing::info!("slack: connected over Socket Mode");
    let mut ping = tokio::time::interval(PING_EVERY_SECS);
    ping.tick().await;
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            m = ws.next() => {
                let Some(m) = m else { return Ok(()) };
                heard = Instant::now();
                match m.map_err(|e| anyhow!("Slack's Socket Mode connection failed: {}", without_address(&e)))? {
                    Message::Text(t) => match take(k, t.as_str()) {
                        Step::Ack(id) => ws.send(Message::text(json!({ "envelope_id": id }).to_string())).await?,
                        Step::Reconnect => {
                            let _ = ws.close(None).await;
                            return Ok(());
                        }
                        Step::Nothing => {}
                    },
                    Message::Close(_) => return Ok(()),
                    // A ping is answered as it is read.
                    _ => {}
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > QUIET_MAX_SECS {
                    return Err(anyhow!("Slack's Socket Mode connection went quiet"));
                }
                ws.send(Message::Ping(Default::default())).await?;
            }
        }
    }
}

/// A connection error said without the address it was for.
fn without_address(e: &tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(r) => format!("HTTP {}", r.status()),
        Error::Url(_) => "a bad address".into(),
        other => other.to_string(),
    }
}

/// The wait before the next connection: back to the first after one Slack
/// ended itself, doubled after a failure.
pub fn next_wait(wait: Duration, ended_well: bool) -> Duration {
    if ended_well {
        RECONNECT_FIRST_SECS
    } else {
        (wait * 2).min(RECONNECT_MAX_SECS)
    }
}

/// Keep a Socket Mode connection open while `[slack_bot]` is on.
pub async fn run(k: Arc<Kernel>) {
    let mut wait = RECONNECT_FIRST_SECS;
    let mut told = false;
    loop {
        let Some(s) = settings(&k) else { return };
        let Some(token) = app_token(&k) else {
            if !told {
                tracing::warn!("slack: Socket Mode is on, but the vault has no {APP_TOKEN}");
                told = true;
            }
            tokio::time::sleep(NO_TOKEN_RECHECK_SECS).await;
            continue;
        };
        told = false;
        let ended = match Web::new(&s.api_url) {
            Ok(web) => session(&k, &web, &token).await,
            Err(e) => Err(e),
        };
        if let Err(e) = &ended {
            tracing::warn!("slack: {e:#}; connecting again in {}s", wait.as_secs());
        }
        tokio::time::sleep(if ended.is_ok() { RECONNECT_FIRST_SECS } else { wait }).await;
        wait = next_wait(wait, ended.is_ok());
    }
}
