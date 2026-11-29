//! Files sent to Magnus in a DM: each is fetched from Slack with the bot
//! token (`files:read`), only from Slack's own address, and becomes the
//! person's file in their Slack conversation, attached to the turn, as a
//! file sent in the app is. A voice clip Slack recorded is heard as text
//! when this server has speech to text, as on Telegram. A file over
//! `FILE_MAX_BYTES`, or one Slack will not give, stops the message and the
//! person is told why: Magnus never works from half of what was sent.

use super::api::{Install, Web};
use crate::config::Person;
use anyhow::Result;
use serde_json::{json, Value};

/// The largest file taken: the most the app takes in one upload.
pub const FILE_MAX_BYTES: u64 = crate::library::MAX_FILE as u64;
/// The largest voice clip heard.
pub const VOICE_MAX_BYTES: u64 = 10 * 1024 * 1024;
/// The most files taken from one message: as many as Slack lets one carry.
pub const FILES_MAX: usize = 10;

pub const TOO_BIG: &str = "That file is too large to take here: the most is 25 MB. Send it through the Magnus app.";
pub const NOT_FETCHED: &str = "Magnus couldn't fetch that file from Slack. Try again, or send it through the Magnus app.";
pub const TOO_MANY: &str = "That's more files than Magnus takes from one message: send up to 10 at a time.";
pub const NO_VOICE: &str = "This server cannot turn voice clips into text yet. Please type your message.";
pub const UNHEARD: &str = "I could not make out that voice clip. Please try again or type it.";

/// What a DM's files gave: the files kept and the words heard, or what to
/// tell the person instead of starting.
pub struct Taken {
    pub files: Vec<String>,
    pub names: Vec<String>,
    pub heard: Vec<String>,
}

fn s<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or_default()
}

/// A voice clip recorded in Slack, as opposed to an audio file sent.
fn is_clip(f: &Value) -> bool {
    s(f, "/subtype") == "slack_audio"
}

/// Take the files of DM `e` for `p`, in their conversation `thread`.
pub async fn take(k: &crate::kernel::Kernel, web: &Web, install: &Install, p: &Person, thread: Option<String>, e: &Value) -> Result<Result<Taken, &'static str>> {
    let mut taken = Taken { files: vec![], names: vec![], heard: vec![] };
    let listed = e["files"].as_array().cloned().unwrap_or_default();
    if listed.len() > FILES_MAX {
        return Ok(Err(TOO_MANY));
    }
    let token = install.bot_token.as_str();
    for mut f in listed {
        // Some events carry only the file's id: Slack says the rest.
        if s(&f, "/file_access") == "check_file_info" {
            match web.file_info(token, s(&f, "/id")).await {
                Ok(full) => f = full,
                Err(e) => {
                    tracing::info!("slack: a file was not described: {e:#}");
                    return Ok(Err(NOT_FETCHED));
                }
            }
        }
        let limit = if is_clip(&f) { VOICE_MAX_BYTES } else { FILE_MAX_BYTES };
        if f["size"].as_u64().is_some_and(|n| n > limit) {
            return Ok(Err(TOO_BIG));
        }
        if is_clip(&f) && k.cfg.speech.is_none() {
            return Ok(Err(NO_VOICE));
        }
        let address = [s(&f, "/url_private_download"), s(&f, "/url_private")].into_iter().find(|a| !a.is_empty()).unwrap_or_default();
        let bytes = match web.download(token, address, limit).await {
            Ok(b) if !b.is_empty() => b,
            Ok(_) => return Ok(Err(NOT_FETCHED)),
            Err(e) => {
                tracing::info!("slack: a file was not fetched: {e:#}");
                return Ok(Err(if e.to_string().contains(" MB") { TOO_BIG } else { NOT_FETCHED }));
            }
        };
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        if is_clip(&f) {
            match crate::speech::transcribe(k.cfg.speech.as_ref(), &k.cfg.server.state_dir, &data).await {
                Ok(t) if !t.trim().is_empty() => taken.heard.push(t.trim().to_string()),
                Ok(_) => return Ok(Err(UNHEARD)),
                Err(e) => {
                    tracing::info!("slack: a voice clip was not transcribed: {e:#}");
                    return Ok(Err(UNHEARD));
                }
            }
            continue;
        }
        let name = [s(&f, "/name"), s(&f, "/title")].into_iter().map(str::trim).find(|n| !n.is_empty()).unwrap_or("file").to_string();
        let media_type = Some(s(&f, "/mimetype")).filter(|m| !m.is_empty()).unwrap_or("application/octet-stream");
        let body = json!({ "name": name, "media_type": media_type, "data_b64": data });
        match crate::library::add_file(k, p, &body, thread.clone()).await? {
            Ok(id) => {
                taken.files.push(id);
                taken.names.push(name);
            }
            Err(_) => return Ok(Err(TOO_BIG)),
        }
    }
    Ok(Ok(taken))
}

/// The turn's words: what the person typed, then what was heard, else
/// which files they sent.
pub fn words(typed: &str, t: &Taken) -> String {
    let mut parts: Vec<String> = [typed.trim().to_string()].into_iter().chain(t.heard.iter().cloned()).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() && !t.names.is_empty() {
        parts.push(format!("(Sent {}.)", t.names.join(", ")));
    }
    parts.join("\n\n")
}
