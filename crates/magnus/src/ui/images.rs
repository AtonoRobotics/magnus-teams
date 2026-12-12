//! Images made by a provider. The agent gets a placeholder at once and goes
//! on; the client draws the picture when it is ready. Each image is kept
//! under its run, so it goes when the run's content goes.
use crate::api::err;
use crate::boundary::Action;
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use crate::spend::allowance::Spender;
use crate::spend::paid::{no_usage, Bill, Failure, Payer, Quote};
use anyhow::{anyhow, Context, Result};
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use base64::Engine;
use magnus_adapter_proto::{Picture, Usage};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const DIRECTORY: &str = "ui-images";
/// What a picture's charge is for, as its record names it.
const PURPOSE: &str = "image";
/// What a picture's record names an images endpoint, which is no adapter.
const ENDPOINT: &str = "images";
const IMAGE_CONNECT_WAIT_SECS: Duration = Duration::from_secs(10);
const IMAGE_TIMEOUT_SECS: Duration = Duration::from_secs(180);
const MAX_PROMPT_CHARS: usize = 4_000;
/// Between a run's id and the image's, in a placeholder.
const JOIN: char = '.';
pub const GENERATE_TOOL: &str = "image_generate";
pub const EDIT_TOOL: &str = "image_edit";

/// `[images]`: where pictures are made. One provider: an images endpoint
/// with its key, or a model adapter with its own sign-in.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// An OpenAI-compatible images endpoint, ending in `/images`.
    #[serde(default)]
    pub url: Option<String>,
    /// The endpoint's key: a vault entry's name.
    #[serde(default)]
    pub key: Option<String>,
    /// Or a model adapter's id: it makes the picture and its credential
    /// never leaves it and the vault.
    #[serde(default)]
    pub adapter: Option<String>,
    pub fast_model: String,
    pub premium_model: String,
    /// What one fast picture costs, in US dollars. With no price, a picture
    /// a model adapter makes is $0, as its sign-in bills no picture (the
    /// ChatGPT sign-in, 2026-11-11), and is still recorded; one from an
    /// images endpoint is made only where no spend limit applies
    /// (`spend::paid`).
    #[serde(default)]
    pub fast_usd: Option<f64>,
    /// What one premium picture costs, in US dollars.
    #[serde(default)]
    pub premium_usd: Option<f64>,
}

/// Where one picture is made.
enum Maker {
    Endpoint { url: String, key: String },
    Adapter(Arc<Kernel>, String),
}

impl Settings {
    /// Checked at startup: exactly one provider, named in full, and an
    /// adapter that is configured.
    pub fn check(&self, adapters: &[crate::config::Adapter]) -> Result<()> {
        if let Some(usd) = [self.fast_usd, self.premium_usd].into_iter().flatten().find(|u| !u.is_finite() || *u < 0.0) {
            return Err(anyhow!("[images] a picture's price is a number of US dollars, zero or more, not {usd}"));
        }
        match (&self.url, &self.key, &self.adapter) {
            (Some(_), Some(_), None) => Ok(()),
            (None, None, Some(id)) if adapters.iter().any(|a| &a.id == id) => Ok(()),
            (None, None, Some(id)) => Err(anyhow!("[images] adapter {id:?} is not one of the [[adapters]]")),
            _ => Err(anyhow!("[images] names one provider: url and key (an images endpoint and its vault key), or adapter (a model adapter's id)")),
        }
    }
}

fn safe(part: &str) -> bool {
    !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub(super) fn split_id(id: &str) -> Option<(&str, &str)> {
    id.split_once(JOIN).filter(|(run, image)| safe(run) && safe(image))
}

pub(super) fn image_dir(state: &Path, run: &str) -> PathBuf {
    state.join(DIRECTORY).join(run)
}

fn png(state: &Path, id: &str) -> Option<PathBuf> {
    let (run, image) = split_id(id)?;
    Some(image_dir(state, run).join(format!("{image}.png")))
}

fn failed_marker(state: &Path, id: &str) -> Option<PathBuf> {
    png(state, id).map(|p| p.with_extension("failed"))
}

/// Images go with the runs they were made for.
pub fn forget_runs<'a>(state: &Path, runs: impl IntoIterator<Item = &'a String>) {
    for run in runs.into_iter().filter(|r| safe(r)) {
        if let Err(e) = std::fs::remove_dir_all(image_dir(state, run)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("the images of {run} were not removed: {e}");
            }
        }
    }
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/ui/images/{id}", get(picture))
}

/// 202 while it is being made; only the person whose run made it may fetch it.
async fn picture(State(k): State<Arc<Kernel>>, Caller(p): Caller, UrlPath(id): UrlPath<String>) -> Response {
    let Some((run, _)) = split_id(&id) else { return err(StatusCode::NOT_FOUND, "no such image") };
    if !k.read(|s| s.runs.get(run).is_some_and(|r| r.person == p.id)) {
        return err(StatusCode::NOT_FOUND, "no such image");
    }
    let state = &k.cfg.server.state_dir;
    if failed_marker(state, &id).is_some_and(|m| m.exists()) {
        return err(StatusCode::BAD_GATEWAY, "this image could not be made");
    }
    match png(state, &id).map(std::fs::read) {
        Some(Ok(bytes)) => ([(header::CONTENT_TYPE, "image/png")], bytes).into_response(),
        _ => StatusCode::ACCEPTED.into_response(),
    }
}

/// What became of a picture `person` had made, by its id: its PNG once it
/// is made, None while it is being made, Err if it is not theirs or failed.
pub(crate) fn made_for(k: &Kernel, person: &str, id: &str) -> Result<Option<Vec<u8>>, String> {
    let theirs = split_id(id).is_some_and(|(run, _)| k.read(|s| s.runs.get(run).is_some_and(|r| r.person == person)));
    let state = &k.cfg.server.state_dir;
    match (theirs, png(state, id), failed_marker(state, id)) {
        (true, Some(_), Some(failed)) if failed.exists() => Err(format!("the image {id} could not be made")),
        (true, Some(path), _) => match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("the image {id} cannot be read: {e}")),
        },
        _ => Err(format!("there is no image {id} made for this person")),
    }
}

/// One picture's PNG bytes, from whichever provider `[images]` names.
async fn make(maker: Maker, model: String, prompt: String, source: Option<String>, premium: bool) -> Result<Vec<u8>> {
    let b64 = match maker {
        Maker::Endpoint { url, key } => {
            let (url, body) = match source {
                Some(b64) => (format!("{url}/edits"), json!({ "model": model, "prompt": prompt, "images": [{ "image_url": format!("data:image/png;base64,{b64}") }] })),
                None => (format!("{url}/generations"), json!({ "model": model, "prompt": prompt })),
            };
            let client = crate::egress_client::configured(IMAGE_CONNECT_WAIT_SECS, IMAGE_TIMEOUT_SECS)?;
            let reply: Value = client.post(url).bearer_auth(key).json(&body).send().await?.error_for_status()?.json().await?;
            reply["data"][0]["b64_json"].as_str().ok_or_else(|| anyhow!("the provider returned no image"))?.to_string()
        }
        Maker::Adapter(k, id) => {
            let source = source.map(|data_b64| Picture { media_type: "image/png".into(), data_b64 });
            k.adapters.image(&id, &model, prompt, source, premium).await?.data_b64
        }
    };
    base64::engine::general_purpose::STANDARD.decode(b64).context("the provider's image is not base64")
}

/// A picture's paid call: charged to the run that asked for it, by dollars
/// alone, cut off after [`IMAGE_TIMEOUT_SECS`]. Its model is the server's.
fn bill<'a>(run: &'a crate::state::Run, provider: &'a str, model: &'a str) -> Bill<'a> {
    Bill { payer: Payer::Run(run, Spender::Made), purpose: PURPOSE, adapter: provider, model, servers_model: true, timeout: Some(IMAGE_TIMEOUT_SECS) }
}

/// Whether `tool` is one of the picture tools.
pub(crate) fn is_picture_tool(tool: &str) -> bool {
    tool == GENERATE_TOOL || tool == EDIT_TOOL
}

impl Kernel {
    /// Whether a picture for this run is made by the adapter the run's own
    /// model calls go to: its prompt and picture reach the provider that
    /// already has the whole conversation, and no one else
    /// (decisions/2026-12-10-asked-in-chat-is-done.md).
    pub(crate) fn pictures_stay_with_the_model(&self, run: &crate::state::Run) -> bool {
        self.cfg.images.as_ref().and_then(|i| i.adapter.as_deref()).is_some_and(|id| id == run.model().0)
    }

    /// Starts one image and answers with its placeholder.
    pub(crate) async fn image_tool(self: &Arc<Self>, a: &Action) -> Result<(String, bool, Option<Value>)> {
        let Some(cfg) = self.cfg.images.clone() else { return Ok(("This server has no image provider set up.".to_string(), true, None)) };
        let prompt: String = a.input["prompt"].as_str().unwrap_or_default().chars().take(MAX_PROMPT_CHARS).collect();
        if prompt.trim().is_empty() {
            return Ok(("A prompt is required.".to_string(), true, None));
        }
        let state = self.cfg.server.state_dir.clone();
        // An image to edit is one this run's person may read.
        let source = match a.input["image"].as_str() {
            _ if a.tool != EDIT_TOOL => None,
            Some(id) => {
                let owner = self.read(|s| s.runs.get(&a.run).map(|r| r.person.clone()));
                let theirs = split_id(id).is_some_and(|(run, _)| self.read(|s| s.runs.get(run).map(|r| r.person.clone())) == owner);
                match png(&state, id).filter(|_| theirs).map(std::fs::read) {
                    Some(Ok(bytes)) => Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
                    _ => return Ok((format!("There is no finished image {id:?}."), true, None)),
                }
            }
            None => return Ok(("Name the image to edit.".to_string(), true, None)),
        };
        // Which provider makes it: an adapter or the server's own images
        // endpoint. Either way `[images]` names the model, so it is the
        // server's choice, not one of the person's chat models.
        let (maker, provider) = match (cfg.url, cfg.key, cfg.adapter) {
            (_, _, Some(id)) => (Maker::Adapter(self.clone(), id.clone()), id),
            (Some(url), Some(key), None) => {
                (Maker::Endpoint { url, key: self.vault.get(&key)?.context("the image provider's key is not in the vault")?.expose().to_string() }, ENDPOINT.to_string())
            }
            _ => return Ok(("This server has no image provider set up.".to_string(), true, None)),
        };
        let premium = a.input["quality"] == "premium";
        let (model, usd) = if premium { (cfg.premium_model, cfg.premium_usd) } else { (cfg.fast_model, cfg.fast_usd) };
        let usd = usd.or(matches!(maker, Maker::Adapter(..)).then_some(0.0));
        // A picture is priced whole: what it costs is its "input".
        let quote = usd.map(|input_usd| Quote { input_tokens: 0, input_usd, output_usd: 0.0 });
        let Some(run) = self.read(|s| s.runs.get(&a.run).cloned()) else { return Ok(("The run is gone.".to_string(), true, None)) };
        // Refused at once, when it could not be made with nothing else in flight.
        if let Err(why) = self.may_pay(&bill(&run, &provider, &model), quote).await {
            return Ok((format!("The image was not made: {why}."), true, None));
        }
        let id = format!("{}{JOIN}{}", a.run, new_id("img"));
        let task_id = id.clone();
        let k = self.clone();
        tokio::spawn(async move {
            // Through the one paid call: allowed, fitted, made and recorded.
            let asked = model.clone();
            let made = async move {
                match make(maker, asked, prompt, source, premium).await {
                    Ok(png) => Ok((png, Usage { cost_usd: usd.unwrap_or_default(), ..no_usage() })),
                    Err(e) => Err(Failure { message: format!("{e:#}"), usage: None }),
                }
            };
            let paid = k.pay(bill(&run, &provider, &model), quote, made, |_, _| None).await;
            if let Err(e) = finish(state, &task_id, paid.map(|(png, _)| png).map_err(|e| anyhow!("{e}"))).await {
                tracing::warn!("image for {}: {e:#}", run.id);
            }
        });
        Ok((
            format!("The image is being made. Write it into a spec as: image placeholder={id}. It appears when ready; you need not wait."),
            false,
            Some(json!({ "placeholder": id })),
        ))
    }
}

async fn finish(state: PathBuf, id: &str, made: Result<Vec<u8>>) -> Result<()> {
    let (Some(target), Some(failed)) = (png(&state, id), failed_marker(&state, id)) else { return Err(anyhow!("a bad image id")) };
    let dir = target.parent().context("an image has a directory")?;
    tokio::fs::create_dir_all(dir).await?;
    match made {
        Ok(bytes) => {
            let part = target.with_extension("part");
            tokio::fs::write(&part, bytes).await?;
            tokio::fs::rename(&part, &target).await?;
            Ok(())
        }
        Err(e) => {
            tokio::fs::write(&failed, b"").await?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placeholder_cannot_name_a_path_outside_its_directory() {
        for bad in ["../x.y", "a/b.c", "a.b/c", "a.", ".b", "a.b.c", "a"] {
            assert!(split_id(bad).is_none(), "{bad}");
        }
        assert_eq!(split_id("run_1.img_2"), Some(("run_1", "img_2")));
    }

    /// `[images]` names one provider in full: an endpoint and its key, or
    /// an adapter that is configured. Anything else stops the start.
    #[test]
    fn images_name_one_provider_in_full() {
        let adapters = [crate::config::Adapter { id: "codex".into(), command: vec!["adapter".into()], settings: Default::default() }];
        let parse = |t: &str| toml::from_str::<Settings>(&format!("fast_model = \"f\"\npremium_model = \"p\"\n{t}")).unwrap();
        assert!(parse("url = \"https://x/images\"\nkey = \"k\"").check(&adapters).is_ok());
        assert!(parse("adapter = \"codex\"").check(&adapters).is_ok());
        for bad in ["", "url = \"https://x/images\"", "key = \"k\"", "url = \"u\"\nkey = \"k\"\nadapter = \"codex\"", "adapter = \"codex\"\nkey = \"k\""] {
            assert!(parse(bad).check(&adapters).is_err(), "{bad:?} was taken");
        }
        let unknown = parse("adapter = \"nope\"").check(&adapters).unwrap_err().to_string();
        assert!(unknown.contains("nope"), "{unknown}");
    }

    #[test]
    fn forgetting_a_run_removes_its_images_only() {
        let state = tempfile::tempdir().unwrap();
        let (a, b) = (image_dir(state.path(), "a"), image_dir(state.path(), "b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        forget_runs(state.path(), [&"a".to_string(), &"../b".to_string()]);
        assert!(!a.exists() && b.exists());
    }
}
