//! What the server finishes after an app's action
//! (`decisions/2026-12-02-what-an-app-makes-shows-in-chat.md`).
//!
//! An app may answer an action with a job still running: Canva's
//! `create-design` returns a job id, and the design comes later from
//! `get-create-design-async-job`. The server waits the job out with that
//! read, so the action's answer is the finished one (`follow`).
//!
//! When an answer names something the app made, the server reads its
//! pictures with another read tool of the app and puts them in the
//! person's chat (`show`): the person sees what was made where they asked
//! for it. The answer says, as a fact, what was shown.
//!
//! A connector says how, per tool, in `[after.<tool>]`. Both reads go
//! through the boundary as the server's own (`Issuer::ReadBack`), which may
//! only read and never waits for approval.
use crate::boundary::{Action, Facts, Issuer, Verdict};
use crate::events::{Ev, OutputPayload};
use crate::kernel::{new_id, Kernel};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The longest the server waits out an app's job before answering with it still running.
pub const FOLLOW_MAX_SECS: u64 = 180;
/// The wait between two asks when the app names none, and the bounds on one it names.
pub const FOLLOW_WAIT_DEFAULT_SECS: u64 = 5;
pub const FOLLOW_WAIT_MIN_SECS: u64 = 2;
pub const FOLLOW_WAIT_MAX_SECS: u64 = 30;
/// The most pictures of one made thing put in the chat.
pub const MAX_SHOWN_PICTURES: usize = 10;
/// The largest picture put in the chat.
pub const MAX_SHOWN_PICTURE_BYTES: usize = 10 * 1024 * 1024;

/// What the server finishes after one tool's action.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct After {
    #[serde(default)]
    pub follow: Option<Follow>,
    #[serde(default)]
    pub show: Option<Show>,
}

/// How a job the action started is waited out.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    /// A read tool of the same app that answers how the job is going.
    pub read: String,
    /// Its input: each field a pointer into the latest answer, or a literal.
    pub input: BTreeMap<String, String>,
    /// Where an answer says how the job is going, and the values that mean it still runs.
    pub status: String,
    pub running: Vec<String>,
    /// Where an answer says how many seconds to wait before asking again.
    #[serde(default)]
    pub wait: Option<String>,
}

/// How what an answer names as made is shown in the chat.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Show {
    /// A read tool of the same app that lists the made thing's pictures.
    pub read: String,
    /// Its input: each field a pointer into the answer, or a literal. A
    /// pointer the answer lacks means nothing was made, and nothing is read.
    pub input: BTreeMap<String, String>,
    /// Where the read lists the pictures, and each one's address in its entry.
    pub items: String,
    pub image: String,
    /// What the pictures are called in the chat.
    pub name: String,
}

impl After {
    /// What is wrong with this declaration for `tool`, given each tool's
    /// risk class: each read is a read tool of the same app, and each
    /// pointer is one.
    pub fn fault(&self, tool: &str, risk: impl Fn(&str) -> Option<String>) -> Option<String> {
        risk(tool)?;
        let reads = self.follow.iter().map(|f| f.read.as_str()).chain(self.show.iter().map(|s| s.read.as_str()));
        if let Some(r) = reads.into_iter().find(|r| risk(r).as_deref() != Some("read")) {
            return Some(format!("{tool}: after it, {r} is not a read tool of the same app"));
        }
        let pointers = self.follow.iter().flat_map(|f| [Some(&f.status), f.wait.as_ref()].into_iter().flatten()).chain(self.show.iter().flat_map(|s| [&s.items, &s.image]));
        pointers.into_iter().find(|p| !p.starts_with('/')).map(|p| format!("{tool}: {p:?} is not a JSON pointer"))
    }
}

/// An answer as JSON: what the call returned as data, or its text.
fn as_json(text: &str, data: Option<&Value>) -> Value {
    data.cloned().unwrap_or_else(|| serde_json::from_str(text).unwrap_or(Value::Null))
}

/// A read's input from an answer; None when a pointer finds nothing.
fn input_from(fields: &BTreeMap<String, String>, answer: &Value) -> Option<Value> {
    let mut m = serde_json::Map::new();
    for (k, v) in fields {
        let value = match v.starts_with('/') {
            true => answer.pointer(v).filter(|x| !x.is_null())?.clone(),
            false => Value::String(v.clone()),
        };
        m.insert(k.clone(), value);
    }
    Some(Value::Object(m))
}

/// Whether the answer says the job still runs.
fn still_running(f: &Follow, answer: &Value) -> bool {
    answer.pointer(&f.status).and_then(Value::as_str).is_some_and(|s| f.running.iter().any(|r| r == s))
}

/// How long to wait before asking again, as the answer says, within bounds.
fn wait_secs(f: &Follow, answer: &Value) -> u64 {
    let named = f.wait.as_deref().and_then(|p| answer.pointer(p)).and_then(Value::as_u64);
    named.unwrap_or(FOLLOW_WAIT_DEFAULT_SECS).clamp(FOLLOW_WAIT_MIN_SECS, FOLLOW_WAIT_MAX_SECS)
}

/// The picture addresses a read lists, at most `MAX_SHOWN_PICTURES`.
fn pictures(s: &Show, found: &Value) -> Vec<String> {
    let items = found.pointer(&s.items).and_then(Value::as_array).cloned().unwrap_or_default();
    items
        .iter()
        .filter_map(|i| i.pointer(&s.image).and_then(Value::as_str))
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .take(MAX_SHOWN_PICTURES)
        .map(String::from)
        .collect()
}

/// A picture's file extension by its media type, if it is one the chat draws.
fn picture_ext(media_type: &str) -> Option<&'static str> {
    match media_type.split(';').next().unwrap_or_default().trim() {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

/// The `[after.<tool>]` of an app's tool, if it has one.
pub(crate) fn after_of(f: &Facts) -> Option<&After> {
    f.connector.as_ref()?.after.get(&f.remote)
}

impl Kernel {
    /// One read the server makes after the action, as its own.
    async fn read_after(self: &Arc<Self>, a: &Action, f: &Facts, read: &str, n: &str, input: Value) -> Option<(String, Option<Value>)> {
        let check = Action {
            run: a.run.clone(),
            call_id: format!("{}{}.{n}", crate::read_back::CALL_PREFIX, a.call_id),
            step_id: format!("{}.{n}", a.step_id),
            tool: format!("{}__{read}", f.app),
            input,
            issuer: Issuer::ReadBack,
        };
        match Box::pin(self.execute(check)).await {
            Ok(Verdict::Done { is_error: false, text, data }) => Some((text, data)),
            Ok(v) => {
                tracing::warn!("after {}, {read} did not answer: {v:?}", a.tool);
                None
            }
            Err(e) => {
                tracing::warn!("after {}, {read} failed: {e:#}", a.tool);
                None
            }
        }
    }

    /// The action's answer once its job is done, or the latest answer when
    /// the job still runs after `FOLLOW_MAX_SECS` or cannot be asked after.
    pub(crate) async fn follow_job(self: &Arc<Self>, a: &Action, f: &Facts, follow: &Follow, text: String, data: Option<Value>) -> (String, Option<Value>) {
        let (mut text, mut data) = (text, data);
        let started = Instant::now();
        for n in 1.. {
            let answer = as_json(&text, data.as_ref());
            if !still_running(follow, &answer) {
                break;
            }
            let wait = wait_secs(follow, &answer);
            if started.elapsed().as_secs() + wait > FOLLOW_MAX_SECS {
                break;
            }
            let Some(input) = input_from(&follow.input, &answer) else { break };
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let Some((t, d)) = self.read_after(a, f, &follow.read, &format!("follow{n}"), input).await else { break };
            (text, data) = (t, d);
        }
        (text, data)
    }

    /// Put the pictures of what the answer names as made in the person's
    /// chat, and say what was shown; None when the answer names nothing made.
    pub(crate) async fn show_made(self: &Arc<Self>, a: &Action, f: &Facts, show: &Show, text: &str, data: Option<&Value>) -> Option<String> {
        let input = input_from(&show.input, &as_json(text, data))?;
        if self.read(|s| s.in_project_channel(&a.run)) {
            return Some(format!("Not shown in this chat: it is a project's channel, and what {} made is the person's own.", f.app));
        }
        let Some((found_text, found)) = self.read_after(a, f, &show.read, "show", input).await else {
            return Some(format!("Not shown in this chat: {} could not be read.", show.read));
        };
        let urls = pictures(show, &as_json(&found_text, found.as_ref()));
        let mut shown = 0;
        for (i, url) in urls.iter().enumerate() {
            match self.fetch_picture(url).await {
                Ok((bytes, media_type, ext)) => {
                    let name = match urls.len() {
                        1 => format!("{}.{ext}", show.name),
                        _ => format!("{} {}.{ext}", show.name, i + 1),
                    };
                    let out = OutputPayload {
                        id: new_id("out"),
                        run: a.run.clone(),
                        name,
                        media_type,
                        data_b64: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes),
                    };
                    match self.emit("kernel", Ev::Output(out)).await {
                        Ok(_) => shown += 1,
                        Err(e) => tracing::warn!("a picture after {} was not delivered: {e:#}", a.tool),
                    }
                }
                Err(e) => tracing::warn!("a picture after {} could not be fetched: {e:#}", a.tool),
            }
        }
        Some(match shown {
            0 => format!("Not shown in this chat: {} listed no picture that could be fetched.", show.read),
            1 => format!("Shown to the person in this chat: a picture of what {} made ({}).", f.app, show.name),
            n => format!("Shown to the person in this chat: {n} pictures of what {} made ({}).", f.app, show.name),
        })
    }

    /// A picture the app named, through the checked egress: an image the chat draws, within size.
    async fn fetch_picture(&self, url: &str) -> anyhow::Result<(Vec<u8>, String, &'static str)> {
        let r = self.app_egress().get(url, |b| b).await?;
        anyhow::ensure!(r.status().is_success(), "HTTP {}", r.status());
        let media_type = r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        let ext = picture_ext(&media_type).ok_or_else(|| anyhow::anyhow!("{media_type:?} is not a picture the chat draws"))?;
        anyhow::ensure!(r.content_length().is_none_or(|n| n as usize <= MAX_SHOWN_PICTURE_BYTES), "the picture is over {MAX_SHOWN_PICTURE_BYTES} bytes");
        let bytes = r.bytes().await?;
        anyhow::ensure!(bytes.len() <= MAX_SHOWN_PICTURE_BYTES, "the picture is over {MAX_SHOWN_PICTURE_BYTES} bytes");
        Ok((bytes.to_vec(), media_type.split(';').next().unwrap_or_default().trim().to_string(), ext))
    }
}

#[cfg(test)]
#[path = "app_jobs_tests.rs"]
mod tests;
