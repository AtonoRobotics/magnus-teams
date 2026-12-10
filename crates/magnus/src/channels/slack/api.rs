//! Slack's Web API, at the address the config names (`[slack_bot]
//! api_url`, Slack's own by default): installing (`oauth.v2.access`), what
//! a pasted bot token is for (`auth.test`), a Socket Mode address
//! (`apps.connections.open`), who a user is (`users.info`), reading the
//! thread Magnus was mentioned in (`conversations.replies`), the person's
//! direct messages (`conversations.open`), a file sent to Magnus
//! (`files.info`, then its private address), the channels the bot is in
//! (`users.conversations`), and posting, posting to one person, and
//! updating a message. A token is never in an error from here.

use anyhow::{anyhow, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// How long opening a connection to Slack may take.
const CONNECT_WAIT_SECS: Duration = Duration::from_secs(10);
/// How long any call to Slack may take.
const CALL_TIMEOUT_SECS: Duration = Duration::from_secs(20);
/// How long fetching one file may take.
const DOWNLOAD_TIMEOUT_SECS: Duration = Duration::from_secs(120);
/// The longest text one Slack message section takes, in characters.
pub const SECTION_MAX_CHARS: usize = 3000;
/// The most messages of a thread read for a mention.
pub const THREAD_MAX_MESSAGES: usize = 50;
/// The most channels one page of `users.conversations` gives.
pub const CHANNELS_PAGE_MAX: usize = 200;
/// The most pages of channels read, so at most 1,000 channels are offered.
pub const CHANNELS_MAX_PAGES: usize = 5;

/// A channel the bot is in: its id and its name (without the `#`).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Room {
    pub id: String,
    pub name: String,
}

/// An error said without the address it was for.
fn plain(e: reqwest::Error) -> anyhow::Error {
    anyhow!("{}", e.without_url())
}

/// Slack's Web API at one address.
#[derive(Clone)]
pub struct Web {
    base: String,
    http: reqwest::Client,
}

/// A workspace's install: the bot's token, its user and the app.
#[derive(Deserialize, Clone, Debug, PartialEq, serde::Serialize)]
pub struct Install {
    pub workspace: String,
    pub name: String,
    pub bot_token: String,
    pub bot_user: String,
    #[serde(default)]
    pub app: String,
}

/// A Slack user as `users.info` gives them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub name: String,
    /// Their email, only when Slack has confirmed it.
    pub email: Option<String>,
    pub is_bot: bool,
}

/// One message of a thread: who wrote it and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub user: String,
    pub text: String,
}

impl Web {
    /// The Web API at `api_url`.
    pub fn new(api_url: &str) -> Result<Web> {
        // The address the config names: Slack's, or a test's (`egress_client`).
        let http = crate::egress_client::configured(CONNECT_WAIT_SECS, CALL_TIMEOUT_SECS)?;
        Ok(Web { base: api_url.trim_end_matches('/').to_string(), http })
    }

    async fn answer(r: reqwest::Response, method: &str) -> Result<Value> {
        let v: Value = r.json().await.map_err(plain)?;
        if v["ok"] != true {
            return Err(anyhow!("Slack refused {method}: {}", v["error"].as_str().unwrap_or("no reason given")));
        }
        Ok(v)
    }

    /// A call with a form body, as Slack's read methods take it.
    async fn form(&self, token: Option<&str>, method: &str, form: &[(&str, &str)]) -> Result<Value> {
        let mut r = self.http.post(format!("{}/{method}", self.base)).form(form);
        if let Some(t) = token {
            r = r.bearer_auth(t);
        }
        Self::answer(r.send().await.map_err(plain)?, method).await
    }

    /// A call with a JSON body, as Slack's write methods take it.
    async fn post(&self, token: &str, method: &str, body: Value) -> Result<Value> {
        let r = self.http.post(format!("{}/{method}", self.base)).bearer_auth(token).json(&body).send().await.map_err(plain)?;
        Self::answer(r, method).await
    }

    /// Trade an install's code for its bot token (OAuth v2).
    pub async fn install(&self, client_id: &str, secret: &str, code: &str, redirect: &str) -> Result<Install> {
        let v = self.form(None, "oauth.v2.access", &[("client_id", client_id), ("client_secret", secret), ("code", code), ("redirect_uri", redirect)]).await?;
        let s = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default().to_string();
        let i = Install { workspace: s("/team/id"), name: s("/team/name"), bot_token: s("/access_token"), bot_user: s("/bot_user_id"), app: s("/app_id") };
        if i.workspace.is_empty() || i.bot_token.is_empty() {
            return Err(anyhow!("Slack's install gave no workspace or bot token"));
        }
        Ok(i)
    }

    /// The workspace, bot user and app a bot token is for, as an install
    /// (`auth.test`, then `bots.info` for the app): an admin pastes the
    /// token when the server has no public address for Slack's OAuth.
    pub async fn installed_as(&self, bot_token: &str) -> Result<Install> {
        let v = self.form(Some(bot_token), "auth.test", &[]).await?;
        let s = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default().to_string();
        let (bot_id, bot_user) = (s(&v, "/bot_id"), s(&v, "/user_id"));
        if bot_id.is_empty() || bot_user.is_empty() {
            return Err(anyhow!("that is not a bot token: it starts with xoxb-"));
        }
        let app = self.form(Some(bot_token), "bots.info", &[("bot", &bot_id)]).await.map(|b| s(&b, "/bot/app_id")).unwrap_or_default();
        Ok(Install { workspace: s(&v, "/team_id"), name: s(&v, "/team"), bot_token: bot_token.to_string(), bot_user, app })
    }

    /// The address of a new Socket Mode connection (`apps.connections.open`,
    /// with the app-level token).
    pub async fn open_socket(&self, app_token: &str) -> Result<String> {
        let v = self.form(Some(app_token), "apps.connections.open", &[]).await?;
        v["url"].as_str().map(String::from).ok_or_else(|| anyhow!("Slack gave no Socket Mode address"))
    }

    /// A file as `files.info` gives it, for an event that sent only its id.
    pub async fn file_info(&self, token: &str, file: &str) -> Result<Value> {
        Ok(self.form(Some(token), "files.info", &[("file", file)]).await?["file"].take())
    }

    /// Whether the bot token may be sent to `address`: Slack's own host, or
    /// one under it (files.slack.com for slack.com), over https or on this
    /// machine as `api_url` is for a test, without userinfo or another port.
    pub fn is_slacks(&self, address: &str) -> bool {
        let (Ok(api), Ok(u)) = (url::Url::parse(&self.base), url::Url::parse(address)) else { return false };
        if !u.username().is_empty() || u.password().is_some() {
            return false;
        }
        let (Some(home), Some(host)) = (api.host_str(), u.host_str()) else { return false };
        let home_lower = home.to_ascii_lowercase();
        let host_lower = host.to_ascii_lowercase();
        let ours = host_lower == home_lower || host_lower.ends_with(&format!(".{home_lower}"));
        ours && u.scheme() == api.scheme() && u.port_or_known_default() == api.port_or_known_default()
    }

    /// A file's bytes from its private address, at most `max_bytes`. Slack
    /// answers a token without `files:read` with its sign-in page, which is
    /// refused rather than kept as the file.
    pub async fn download(&self, token: &str, address: &str, max_bytes: u64) -> Result<Vec<u8>> {
        anyhow::ensure!(self.is_slacks(address), "the file is not on Slack's own address");
        let mut r = self.http.get(address).bearer_auth(token).timeout(DOWNLOAD_TIMEOUT_SECS).send().await.map_err(plain)?;
        anyhow::ensure!(r.status().is_success(), "Slack answered {} for the file", r.status());
        let page = r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("text/html"));
        anyhow::ensure!(!page, "Slack gave its sign-in page for the file: the app needs the files:read scope");
        let over = || anyhow!("the file is over {} MB", max_bytes / 1024 / 1024);
        if r.content_length().is_some_and(|n| n > max_bytes) {
            return Err(over());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(plain)? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() as u64 > max_bytes {
                return Err(over());
            }
        }
        Ok(bytes)
    }

    /// Who `user` is.
    pub async fn person(&self, token: &str, user: &str) -> Result<Person> {
        let v = self.form(Some(token), "users.info", &[("user", user)]).await?;
        let u = &v["user"];
        let email = u.pointer("/profile/email").and_then(Value::as_str).filter(|_| u["is_email_confirmed"] == true).map(str::to_lowercase);
        let name = [u.pointer("/profile/display_name"), u.pointer("/profile/real_name"), u.get("name")]
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|n| !n.trim().is_empty())
            .unwrap_or_default()
            .to_string();
        Ok(Person { name, email, is_bot: u["is_bot"] == true })
    }

    /// The user whose email Slack has confirmed is `email`, if there is one.
    pub async fn lookup(&self, token: &str, email: &str) -> Result<Option<String>> {
        match self.form(Some(token), "users.lookupByEmail", &[("email", email)]).await {
            Ok(v) => Ok(v["user"]["id"].as_str().filter(|_| v["user"]["is_email_confirmed"] == true && v["user"]["is_bot"] != true).map(String::from)),
            Err(e) if e.to_string().contains("users_not_found") => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The thread whose first message is `ts` in `channel`, oldest first.
    pub async fn thread(&self, token: &str, channel: &str, ts: &str) -> Result<Vec<Said>> {
        let limit = THREAD_MAX_MESSAGES.to_string();
        let v = self.form(Some(token), "conversations.replies", &[("channel", channel), ("ts", ts), ("limit", &limit)]).await?;
        Ok(v["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| Said { user: m["user"].as_str().or(m["bot_id"].as_str()).unwrap_or_default().to_string(), text: m["text"].as_str().unwrap_or_default().to_string() })
            .collect())
    }

    /// The public and private channels the bot is in, not archived
    /// (`users.conversations`, with `channels:read` and `groups:read`), by
    /// name.
    pub async fn member_channels(&self, token: &str) -> Result<Vec<Room>> {
        let limit = CHANNELS_PAGE_MAX.to_string();
        let mut rooms = Vec::new();
        let mut cursor = String::new();
        for _ in 0..CHANNELS_MAX_PAGES {
            let mut form = vec![("types", "public_channel,private_channel"), ("exclude_archived", "true"), ("limit", limit.as_str())];
            if !cursor.is_empty() {
                form.push(("cursor", cursor.as_str()));
            }
            let v = self.form(Some(token), "users.conversations", &form).await?;
            let page = v["channels"].as_array().into_iter().flatten();
            rooms.extend(page.filter_map(|c| Some(Room { id: c["id"].as_str()?.to_string(), name: c["name"].as_str().unwrap_or_default().to_string() })));
            cursor = v.pointer("/response_metadata/next_cursor").and_then(Value::as_str).unwrap_or_default().to_string();
            if cursor.is_empty() {
                break;
            }
        }
        rooms.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rooms)
    }

    /// The direct-message conversation with `user`.
    pub async fn direct(&self, token: &str, user: &str) -> Result<String> {
        let v = self.form(Some(token), "conversations.open", &[("users", user)]).await?;
        v.pointer("/channel/id").and_then(Value::as_str).map(String::from).ok_or_else(|| anyhow!("Slack opened no conversation"))
    }

    /// Post `text` (with `blocks`, if any) in `channel`, in a thread when
    /// `thread` names one; the message's `ts`.
    pub async fn say(&self, token: &str, channel: &str, thread: Option<&str>, text: &str, blocks: Option<Value>) -> Result<String> {
        let mut body = json!({ "channel": channel, "text": text, "unfurl_links": false });
        if let Some(t) = thread {
            body["thread_ts"] = json!(t);
        }
        if let Some(b) = blocks {
            body["blocks"] = b;
        }
        let v = self.post(token, "chat.postMessage", body).await?;
        Ok(v["ts"].as_str().unwrap_or_default().to_string())
    }

    /// Show `text` (and `blocks`) to `user` alone in `channel`.
    pub async fn whisper(&self, token: &str, channel: &str, user: &str, text: &str, blocks: Option<Value>) -> Result<()> {
        let mut body = json!({ "channel": channel, "user": user, "text": text });
        if let Some(b) = blocks {
            body["blocks"] = b;
        }
        self.post(token, "chat.postEphemeral", body).await.map(|_| ())
    }

    /// Put `text` in place of the message at `ts`, without its buttons.
    pub async fn update(&self, token: &str, channel: &str, ts: &str, text: &str) -> Result<()> {
        let body = json!({ "channel": channel, "ts": ts, "text": text, "blocks": [section(text)] });
        self.post(token, "chat.update", body).await.map(|_| ())
    }
}

/// A Block Kit section of plain text, cut to what a section takes.
pub fn section(text: &str) -> Value {
    json!({ "type": "section", "text": { "type": "plain_text", "text": text.chars().take(SECTION_MAX_CHARS).collect::<String>() } })
}

/// A Block Kit button: sent back to the bot with `action` and `value`, or a link.
pub fn button(text: &str, action: &str, value: Option<&str>, url: Option<&str>, style: Option<&str>) -> Value {
    let mut b = json!({ "type": "button", "text": { "type": "plain_text", "text": text }, "action_id": action });
    if let Some(v) = value {
        b["value"] = json!(v);
    }
    if let Some(u) = url {
        b["url"] = json!(u);
    }
    if let Some(s) = style {
        b["style"] = json!(s);
    }
    b
}
