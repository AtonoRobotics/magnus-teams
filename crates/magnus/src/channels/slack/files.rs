//! Files sent to Magnus in a DM: each is fetched from Slack with the bot
//! token (`files:read`), only from Slack's own address, and handed to the
//! intake with the message, which keeps them all or none. A voice clip Slack
//! recorded is heard as text when this server has speech to text, as on
//! Telegram. A file over `FILE_MAX_BYTES`, or one Slack will not give, stops
//! the message and the person is told why: Magnus never works from half of
//! what was sent.

use super::api::{Install, Web};
use crate::channels::intake;
use crate::library::Upload;
use crate::voice::HearError;
use anyhow::Result;
use serde_json::Value;

/// The largest file taken: the most the app takes in one upload.
pub const FILE_MAX_BYTES: u64 = crate::library::MAX_FILE as u64;
/// The most files taken from one message: as many as Slack lets one carry.
pub const FILES_MAX: usize = 10;

pub const TOO_BIG: &str = "That file is too large to take here: the most is 25 MB. Send it through the Magnus app.";
pub const NOT_FETCHED: &str = "Magnus couldn't fetch that file from Slack. Try again, or send it through the Magnus app.";
pub const TOO_MANY: &str = "That's more files than Magnus takes from one message: send up to 10 at a time.";

/// What a DM's files gave: the files to keep and the words heard.
#[derive(Default)]
pub struct Fetched {
    pub uploads: Vec<Upload>,
    pub heard: Vec<String>,
}

fn s<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or_default()
}

/// A voice clip recorded in Slack, as opposed to an audio file sent.
fn is_clip(f: &Value) -> bool {
    s(f, "/subtype") == "slack_audio"
}

/// Fetch the files of DM `e`, or what to tell the person instead.
pub async fn fetch(k: &crate::kernel::Kernel, web: &Web, install: &Install, e: &Value) -> Result<std::result::Result<Fetched, &'static str>> {
    let mut got = Fetched::default();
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
        let clip = is_clip(&f);
        let limit = if clip { crate::voice::AUDIO_MAX_BYTES as u64 } else { FILE_MAX_BYTES };
        if clip && k.cfg.voice.is_none() {
            return Ok(Err(intake::unheard(&HearError::Off)));
        }
        if f["size"].as_u64().is_some_and(|n| n > limit) {
            return Ok(Err(if clip { intake::unheard(&HearError::TooLong) } else { TOO_BIG }));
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
        if clip {
            match intake::hear(k, bytes).await {
                Ok(t) => got.heard.push(t),
                Err(e) => {
                    tracing::info!("slack: a voice clip was not heard: {e}");
                    return Ok(Err(intake::unheard(&e)));
                }
            }
            continue;
        }
        let name = [s(&f, "/name"), s(&f, "/title")].into_iter().map(str::trim).find(|n| !n.is_empty()).unwrap_or("file").to_string();
        let media_type = Some(s(&f, "/mimetype")).filter(|m| !m.is_empty()).unwrap_or("application/octet-stream").to_string();
        got.uploads.push(Upload { name, media_type, bytes });
    }
    Ok(Ok(got))
}

/// The turn's words: what the person typed, then what was heard.
pub fn words(typed: &str, got: &Fetched) -> String {
    [typed.trim().to_string()].into_iter().chain(got.heard.iter().cloned()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}
