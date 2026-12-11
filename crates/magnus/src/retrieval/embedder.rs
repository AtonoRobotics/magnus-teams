//! Unified provider-agnostic embedding client routed through `spend::paid::Kernel::pay`.

use super::{EMBED_CONNECT_WAIT_SECS, MAX_EMBED_BATCH_ITEMS, MAX_EMBED_INPUT_CHARS, MAX_EMBED_RESPONSE_BYTES};
use crate::egress_client::{configured, read_bounded_json};
use crate::kernel::Kernel;
use crate::spend::allowance::Owner;
use crate::spend::paid::{no_usage, Bill, Failure, Payer, Quote, Refused};
use anyhow::Result;
use magnus_adapter_proto::{chars_to_tokens, Usage};
use serde_json::{json, Value};
use std::time::Duration;

const EMBEDDING_PURPOSE: &str = "embedding";
const EMBEDDINGS_ADAPTER: &str = "embeddings";

/// Dense embedding vector paired with its producing model name.
#[derive(Clone, Debug, PartialEq)]
pub struct Embedding {
    pub model: String,
    pub values: Vec<f32>,
}

impl Embedding {
    pub fn dim(&self) -> usize {
        self.values.len()
    }

    /// Format as a pgvector literal (`[v1,v2,...]`).
    pub fn pg_literal(&self) -> String {
        let mut s = String::with_capacity(self.values.len() * 8 + 2);
        s.push('[');
        for (i, v) in self.values.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&v.to_string());
        }
        s.push(']');
        s
    }
}

/// Cosine similarity in `[-1.0, 1.0]` for two equal-length finite non-zero vectors.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (xf, yf) = (f64::from(*x), f64::from(*y));
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    let denom = na.sqrt() * nb.sqrt();
    (denom > 0.0).then_some((dot / denom).clamp(-1.0, 1.0) as f32)
}

fn truncate_embed_input(text: &str) -> &str {
    match text.char_indices().nth(MAX_EMBED_INPUT_CHARS) {
        Some((idx, _)) => &text[..idx],
        None => text,
    }
}

fn parse_float_vec(raw: &Value) -> Result<Vec<f32>, String> {
    let arr = raw.as_array().ok_or_else(|| "the embedding server returned no vector array".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let f = item.as_f64().filter(|x| x.is_finite()).ok_or_else(|| "embedding vector contains non-finite value".to_string())?;
        out.push(f as f32);
    }
    if out.is_empty() {
        return Err("the embedding server returned an empty embedding".into());
    }
    Ok(out)
}

fn parse_openai_batch(v: &Value, expected: usize) -> Result<Vec<Vec<f32>>, String> {
    let items = v["data"].as_array().ok_or_else(|| "the embedding server returned no embedding data".to_string())?;
    let mut indexed: Vec<(usize, Vec<f32>)> = Vec::with_capacity(items.len());
    for (pos, item) in items.iter().enumerate() {
        let idx = item["index"].as_u64().map(|n| n as usize).unwrap_or(pos);
        let vec = parse_float_vec(&item["embedding"])?;
        indexed.push((idx, vec));
    }
    indexed.sort_by_key(|(idx, _)| *idx);
    if indexed.len() != expected {
        return Err(format!("expected {expected} embeddings, got {}", indexed.len()));
    }
    Ok(indexed.into_iter().map(|(_, vec)| vec).collect())
}

fn parse_gemini_batch(v: &Value, expected: usize) -> Result<Vec<Vec<f32>>, String> {
    if expected == 1 {
        if let Some(arr) = v["embeddings"].as_array().and_then(|a| a.first()) {
            return Ok(vec![parse_float_vec(&arr["values"])?]);
        }
        return Ok(vec![parse_float_vec(&v["embedding"]["values"])?]);
    }
    let items = v["embeddings"].as_array().ok_or_else(|| "Gemini embedding response missing embeddings array".to_string())?;
    if items.len() != expected {
        return Err(format!("expected {expected} Gemini embeddings, got {}", items.len()));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(parse_float_vec(&item["values"])?);
    }
    Ok(out)
}

impl Kernel {
    /// Embed a single text via the configured provider, billed cleanly through `Kernel::pay`.
    pub(crate) async fn embed_vec(&self, owner: Owner, text: &str) -> Result<Option<Embedding>> {
        let mut batch = self.embed_batch(owner, &[text]).await?;
        Ok(batch.pop().flatten())
    }

    /// Embed a batch of texts, chunking into `MAX_EMBED_BATCH_ITEMS` requests.
    pub(crate) async fn embed_batch(&self, owner: Owner, texts: &[&str]) -> Result<Vec<Option<Embedding>>> {
        let Some(e) = &self.cfg.knowledge.embeddings else {
            return Ok(vec![None; texts.len()]);
        };
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let key = match &e.credential {
            Some(name) => self.vault.get(name)?.map(|k| k.expose().to_string()),
            None => None,
        };
        let provider = e.provider.as_deref().unwrap_or("openai").trim().to_ascii_lowercase();
        let base_url = e.url.trim_end_matches('/');
        let price = |tokens: u64| e.usd_per_mtok.map(|p| tokens as f64 * p / 1_000_000.0);

        let mut all_out: Vec<Option<Embedding>> = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(MAX_EMBED_BATCH_ITEMS) {
            let trimmed: Vec<&str> = chunk.iter().map(|t| truncate_embed_input(t)).collect();
            let total_bytes: usize = trimmed.iter().map(|t| t.len()).sum();
            let estimate = chars_to_tokens(total_bytes);
            let quote = price(estimate).map(|input_usd| Quote { input_tokens: estimate, input_usd, output_usd: 0.0 });
            let call_owner = owner.clone();
            let timeout = Duration::from_secs(e.timeout_s);
            let call = async {
                let fail = |message: String| Failure { message, usage: None };
                let client = configured(EMBED_CONNECT_WAIT_SECS, timeout).map_err(|err| fail(format!("{err:#}")))?;
                let req = match provider.as_str() {
                    "gemini" if trimmed.len() == 1 => {
                        let mut body = json!({ "content": { "parts": [{ "text": trimmed[0] }] } });
                        if let Some(dim) = e.dimensions {
                            body["outputDimensionality"] = json!(dim);
                        }
                        let mut r = client.post(format!("{base_url}/models/{}:embedContent", e.model)).json(&body);
                        if let Some(k) = &key {
                            r = r.header("x-goog-api-key", k);
                        }
                        r
                    }
                    "gemini" => {
                        let reqs: Vec<Value> = trimmed
                            .iter()
                            .map(|t| {
                                let mut item = json!({
                                    "model": format!("models/{}", e.model),
                                    "content": { "parts": [{ "text": *t }] }
                                });
                                if let Some(dim) = e.dimensions {
                                    item["outputDimensionality"] = json!(dim);
                                }
                                item
                            })
                            .collect();
                        let mut r = client.post(format!("{base_url}/models/{}:batchEmbedContents", e.model)).json(&json!({ "requests": reqs }));
                        if let Some(k) = &key {
                            r = r.header("x-goog-api-key", k);
                        }
                        r
                    }
                    _ => {
                        let mut body = json!({ "model": e.model, "input": trimmed });
                        if let Some(dim) = e.dimensions {
                            body["dimensions"] = json!(dim);
                        }
                        let mut r = client.post(format!("{base_url}/embeddings")).json(&body);
                        if let Some(k) = &key {
                            r = r.bearer_auth(k);
                        }
                        r
                    }
                };
                let resp = req.send().await.and_then(|r| r.error_for_status()).map_err(|err| fail(err.to_string()))?;
                let v: Value = read_bounded_json(resp, MAX_EMBED_RESPONSE_BYTES).await.map_err(|err| fail(format!("{err:#}")))?;
                let vecs = match provider.as_str() {
                    "gemini" => parse_gemini_batch(&v, chunk.len()),
                    _ => parse_openai_batch(&v, chunk.len()),
                }
                .map_err(fail)?;
                let tokens = v["usage"]["prompt_tokens"].as_u64().or_else(|| v["usage"]["total_tokens"].as_u64()).unwrap_or(estimate);
                let usage = Usage { input_tokens: tokens, cost_usd: price(tokens).unwrap_or_default(), ..no_usage() };
                Ok((vecs, usage))
            };
            let bill =
                Bill { payer: Payer::Owner(call_owner), purpose: EMBEDDING_PURPOSE, adapter: EMBEDDINGS_ADAPTER, model: &e.model, servers_model: true, timeout: Some(timeout) };
            // Boxed: indexing embeds while following a write event; billing emits a Charge event.
            match Box::pin(self.pay(bill, quote, call, |_, _| None)).await {
                Ok((vecs, _)) => {
                    for values in vecs {
                        all_out.push(Some(Embedding { model: e.model.clone(), values }));
                    }
                }
                Err(Refused::Record(err)) => return Err(err),
                Err(why) => return Err(anyhow::anyhow!("{why}")),
            }
        }
        Ok(all_out)
    }
}
