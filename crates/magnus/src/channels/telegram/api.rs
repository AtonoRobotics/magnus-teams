//! The Telegram Bot API, over HTTPS at the address the config names
//! (`[telegram] api_url`, Telegram's own by default). Only the calls the
//! channel makes: long polling (`getUpdates`), sending, editing and
//! answering a button, and fetching a file. The bot token is part of every
//! address, so no error from here carries one: each is said without its URL.

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

/// How long one `getUpdates` waits at Telegram for something to arrive.
pub const POLL_WAIT_SECS: Duration = Duration::from_secs(50);
/// How much longer than that the request itself may take.
const POLL_MARGIN_SECS: Duration = Duration::from_secs(10);
/// How long any other call may take.
const CALL_TIMEOUT_SECS: Duration = Duration::from_secs(20);
/// How long a file's download may take.
const DOWNLOAD_TIMEOUT_SECS: Duration = Duration::from_secs(60);
/// The longest message text Telegram takes, in UTF-16 code units.
pub const MESSAGE_MAX_UTF16: usize = 4096;

/// A Telegram account, as an update names it.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct User {
    pub id: i64,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub username: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Chat {
    pub id: i64,
    /// "private", "group", "supergroup" or "channel".
    #[serde(rename = "type", default)]
    pub kind: String,
}

/// A file Telegram holds: a voice note, a photo size, a document.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct FileRef {
    pub file_id: String,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Message {
    pub message_id: i64,
    #[serde(default)]
    pub from: Option<User>,
    pub chat: Chat,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub voice: Option<FileRef>,
    #[serde(default)]
    pub audio: Option<FileRef>,
    /// Each size of a photo, smallest first.
    #[serde(default)]
    pub photo: Option<Vec<FileRef>>,
    #[serde(default)]
    pub document: Option<FileRef>,
    /// Where a forwarded message came from: someone else's words.
    #[serde(default)]
    pub forward_origin: Option<Value>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct CallbackQuery {
    pub id: String,
    pub from: User,
    #[serde(default)]
    pub message: Option<Message>,
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Update {
    pub update_id: i64,
    #[serde(default)]
    pub message: Option<Message>,
    #[serde(default)]
    pub callback_query: Option<CallbackQuery>,
}

/// A button under a message: a choice sent back to the bot, or a link.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Button {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Deserialize)]
struct Reply<T> {
    ok: bool,
    // Missing reads as None, with no bound on T.
    result: Option<T>,
    #[serde(default)]
    description: Option<String>,
}

/// The Bot API for one bot.
#[derive(Clone)]
pub struct Bot {
    base: String,
    token: String,
    http: reqwest::Client,
}

/// An error said without the address it was for, which holds the token.
fn plain(e: reqwest::Error) -> anyhow::Error {
    anyhow!("{}", e.without_url())
}

/// How long opening a connection to Telegram may take.
const CONNECT_WAIT_SECS: Duration = Duration::from_secs(10);

impl Bot {
    /// The bot at `api_url` (no trailing slash needed) with `token`.
    pub fn new(api_url: &str, token: &str) -> Result<Bot> {
        // The address the config names: Telegram's, or a test's (ci/egress-check.sh).
        let http = crate::egress_client::configured_connect(CONNECT_WAIT_SECS)?;
        Ok(Bot { base: api_url.trim_end_matches('/').to_string(), token: token.to_string(), http })
    }

    async fn call<T: serde::de::DeserializeOwned>(&self, method: &str, body: Value, timeout: Duration) -> Result<T> {
        let url = format!("{}/bot{}/{method}", self.base, self.token);
        let r = self.http.post(url).timeout(timeout).json(&body).send().await.map_err(plain)?;
        let status = r.status();
        let reply: Reply<T> = r.json().await.map_err(plain).with_context(|| format!("Telegram's answer to {method} ({status})"))?;
        if !reply.ok {
            return Err(anyhow!("Telegram refused {method}: {}", reply.description.unwrap_or_else(|| status.to_string())));
        }
        reply.result.ok_or_else(|| anyhow!("Telegram's answer to {method} had no result"))
    }

    /// The updates from `offset` on, waiting up to `wait` for one.
    pub async fn updates(&self, offset: i64, wait: Duration) -> Result<Vec<Update>> {
        let body = json!({ "offset": offset, "timeout": wait.as_secs(), "allowed_updates": ["message", "callback_query"] });
        self.call("getUpdates", body, wait + POLL_MARGIN_SECS).await
    }

    /// Send `text` to `chat`, with buttons in one row; the message's id.
    pub async fn send(&self, chat: &str, text: &str, buttons: &[Button]) -> Result<i64> {
        let mut body = json!({ "chat_id": chat, "text": text, "link_preview_options": { "is_disabled": true } });
        if !buttons.is_empty() {
            body["reply_markup"] = json!({ "inline_keyboard": [buttons] });
        }
        let m: Message = self.call("sendMessage", body, CALL_TIMEOUT_SECS).await?;
        Ok(m.message_id)
    }

    /// Put `text` in place of message `message`'s, without its buttons.
    pub async fn edit(&self, chat: &str, message: &str, text: &str) -> Result<()> {
        let body = json!({ "chat_id": chat, "message_id": message.parse::<i64>().unwrap_or_default(), "text": text, "reply_markup": { "inline_keyboard": [] } });
        let _: Value = self.call("editMessageText", body, CALL_TIMEOUT_SECS).await?;
        Ok(())
    }

    /// Answer a button press, with a short note the person sees.
    pub async fn answer(&self, query: &str, note: &str) -> Result<()> {
        let _: Value = self.call("answerCallbackQuery", json!({ "callback_query_id": query, "text": note }), CALL_TIMEOUT_SECS).await?;
        Ok(())
    }

    /// A file's bytes, refused over `max_bytes` before and after it is fetched.
    pub async fn download(&self, file: &FileRef, max_bytes: u64) -> Result<Vec<u8>> {
        anyhow::ensure!(file.file_size.unwrap_or(0) <= max_bytes, "the file is over {} MB", max_bytes / 1024 / 1024);
        #[derive(Deserialize)]
        struct Held {
            #[serde(default)]
            file_path: Option<String>,
            #[serde(default)]
            file_size: Option<u64>,
        }
        let held: Held = self.call("getFile", json!({ "file_id": file.file_id }), CALL_TIMEOUT_SECS).await?;
        anyhow::ensure!(held.file_size.unwrap_or(0) <= max_bytes, "the file is over {} MB", max_bytes / 1024 / 1024);
        let path = held.file_path.ok_or_else(|| anyhow!("Telegram gave no path for the file"))?;
        anyhow::ensure!(!path.contains("..") && !path.starts_with('/'), "Telegram gave an odd path for the file");
        let url = format!("{}/file/bot{}/{path}", self.base, self.token);
        let mut r = self.http.get(url).timeout(DOWNLOAD_TIMEOUT_SECS).send().await.map_err(plain)?;
        anyhow::ensure!(r.status().is_success(), "Telegram answered {} for the file", r.status());
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(plain)? {
            bytes.extend_from_slice(&chunk);
            anyhow::ensure!(bytes.len() as u64 <= max_bytes, "the file is over {} MB", max_bytes / 1024 / 1024);
        }
        Ok(bytes)
    }
}

/// `text` in pieces Telegram takes, each at most `max` UTF-16 code units,
/// broken at a line or a space where one is near the end.
pub fn pieces(text: &str, max: usize) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text.trim();
    while !rest.is_empty() {
        let mut units = 0;
        let mut cut = rest.len();
        for (i, c) in rest.char_indices() {
            units += c.len_utf16();
            if units > max {
                cut = i;
                break;
            }
        }
        if cut < rest.len() {
            // Back to the last line break, else space, in the second half.
            let head = &rest[..cut];
            let at = head.rfind('\n').or_else(|| head.rfind(' ')).filter(|&i| i > cut / 2);
            if let Some(i) = at {
                cut = i;
            }
        }
        let (piece, tail) = rest.split_at(cut.max(rest.chars().next().map_or(1, char::len_utf8)));
        out.push(piece.trim_end().to_string());
        rest = tail.trim_start();
    }
    out
}
