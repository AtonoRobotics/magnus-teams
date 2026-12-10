//! Pinned HTTP execution for declarative generated connectors (`egress_client`).

use super::schema::{AuthKind, DefinedTool, Definition};
use crate::apps::CallError;
use serde_json::{json, Value};
use std::time::Duration;

const MAX_ANSWER_BYTES: usize = 1 << 20;
const CONNECT_TIMEOUT_SECS: Duration = Duration::from_secs(10);
const CALL_TIMEOUT_SECS: Duration = Duration::from_secs(60);

fn encoded_arg(v: &Value) -> Option<String> {
    let text = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    Some(url::form_urlencoded::byte_serialize(text.as_bytes()).collect())
}

/// The address a call goes to, and the arguments its path did not take.
pub(super) fn address(d: &Definition, t: &DefinedTool, args: &Value) -> Result<(url::Url, serde_json::Map<String, Value>), String> {
    let mut rest = args.as_object().cloned().unwrap_or_default();
    let mut path = t.path.clone();
    while let Some(open) = path.find('{') {
        let close = path[open..].find('}').map(|n| n + open).ok_or("an unclosed placeholder")?;
        let name = path[open + 1..close].to_string();
        let value = rest.remove(&name).as_ref().and_then(encoded_arg).ok_or(format!("{name} is needed, as text or a number"))?;
        if value == "." || value == ".." {
            return Err("path argument cannot be a dot segment".into());
        }
        path.replace_range(open..=close, &value);
    }
    let url = url::Url::parse(&format!("{}{path}", d.base_url.trim_end_matches('/'))).map_err(|_| "not a usable address".to_string())?;
    let base = url::Url::parse(&d.base_url).map_err(|_| "not a usable address".to_string())?;
    let base_path = base.path().trim_end_matches('/');
    let under_base = base_path.is_empty() || url.path() == base_path || url.path().strip_prefix(base_path).is_some_and(|r| r.starts_with('/'));
    if url.origin() != base.origin() || !under_base {
        return Err("that leaves the connector's address".into());
    }
    Ok((url, rest))
}

/// A client for the connector's address alone, checked and pinned, with
/// no redirect followed (`egress_client`).
pub(super) async fn pinned_client(url: &url::Url, allow_private: bool) -> Result<reqwest::Client, CallError> {
    crate::egress_client::Egress::new(allow_private, CONNECT_TIMEOUT_SECS, CALL_TIMEOUT_SECS)
        .client_for(url)
        .await
        .map_err(|e| CallError::NotSent(format!("{} is not an address a connector may reach: {e:#}", url.host_str().unwrap_or_default())))
}

fn failure(text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": true })
}

async fn limited_text(mut resp: reqwest::Response) -> Result<String, CallError> {
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| CallError::Unknown(format!("response lost: {e}")))? {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_ANSWER_BYTES {
            body.truncate(MAX_ANSWER_BYTES);
            break;
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn apply_auth(req: reqwest::RequestBuilder, auth: &AuthKind, secret: Option<&str>) -> Result<reqwest::RequestBuilder, CallError> {
    let Some(secret) = secret.filter(|s| !s.is_empty()) else {
        return Ok(req);
    };
    if secret.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(CallError::NotSent("credential contains invalid control characters".into()));
    }
    match auth {
        AuthKind::None => Ok(req),
        AuthKind::Bearer => {
            reqwest::header::HeaderValue::from_str(&format!("Bearer {secret}")).map_err(|e| CallError::NotSent(format!("invalid bearer token: {e}")))?;
            Ok(req.bearer_auth(secret))
        }
        AuthKind::Header { header } => {
            let name = reqwest::header::HeaderName::from_bytes(header.trim().as_bytes()).map_err(|e| CallError::NotSent(format!("invalid auth header: {e}")))?;
            reqwest::header::HeaderValue::from_str(secret).map_err(|e| CallError::NotSent(format!("invalid auth credential: {e}")))?;
            Ok(req.header(name, secret))
        }
        AuthKind::Basic => {
            let (user, pass) = secret.split_once(':').unwrap_or((secret, ""));
            Ok(req.basic_auth(user, Some(pass)))
        }
    }
}

pub(super) async fn call(d: &Definition, credential: Option<&str>, params: &Value, allow_private: bool) -> Result<Value, CallError> {
    let Some(t) = d.tools.iter().find(|t| Some(t.name.as_str()) == params["name"].as_str()) else {
        return Err(CallError::NotSent("no such tool".into()));
    };
    let (mut url, rest) = match address(d, t, &params["arguments"]) {
        Ok(a) => a,
        Err(why) => return Ok(failure(why)),
    };
    let reads = matches!(t.method.as_str(), "GET" | "DELETE");
    if reads {
        for (k, v) in &rest {
            if let Some(value) = encoded_arg(v) {
                url.query_pairs_mut().append_key_only(k).finish();
                let full = url.query().unwrap_or_default().to_string();
                url.set_query(Some(&format!("{full}={value}")));
            }
        }
    }
    let client = pinned_client(&url, allow_private).await?;
    let method = reqwest::Method::from_bytes(t.method.as_bytes()).map_err(|e| CallError::NotSent(e.to_string()))?;
    let mut req = client.request(method, url);
    req = apply_auth(req, &d.effective_auth(), credential)?;
    if let Some(k) = params["_meta"]["io.magnus/idempotency-key"].as_str() {
        req = req.header("idempotency-key", k);
    }
    if !reads {
        req = req.json(&Value::Object(rest));
    }
    let resp = req.send().await.map_err(|e| {
        if e.is_connect() || e.is_builder() {
            CallError::NotSent(format!("could not connect: {e}"))
        } else {
            CallError::Unknown(format!("request failed after sending: {e}"))
        }
    })?;
    let status = resp.status();
    let text = limited_text(resp).await?;
    if !status.is_success() {
        return Ok(failure(format!("HTTP {}: {text}", status.as_u16())));
    }
    let mut out = json!({ "content": [{ "type": "text", "text": text }] });
    if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
        if parsed.is_object() || parsed.is_array() {
            out["structuredContent"] = parsed;
        }
    }
    Ok(out)
}

/// A generated connector, answering as an app would.
pub(crate) async fn answer(url: &str, bearer: Option<&str>, method: &str, params: Value, allow_private: bool) -> Result<Option<Value>, CallError> {
    let d = Definition::decoded(url).ok_or_else(|| CallError::NotSent("this connector's definition cannot be read".into()))?;
    match method {
        "tools/list" => {
            let tools: Vec<Value> = d
                .tools
                .iter()
                .map(|t| json!({ "name": t.name, "description": t.description, "inputSchema": t.input_schema, "annotations": { "readOnlyHint": t.method == "GET" } }))
                .collect();
            Ok(Some(json!({ "tools": tools })))
        }
        "tools/call" => call(&d, bearer, &params, allow_private).await.map(Some),
        _ => Ok(None),
    }
}
