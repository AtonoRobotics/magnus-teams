//! Pinned HTTP execution for declarative generated connectors (`egress_client`).

use super::schema::{AuthKind, DefinedTool, Definition, Pagination};
use crate::apps::CallError;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;

const MAX_ANSWER_BYTES: usize = 1 << 20;
const MAX_PAGINATION_PAGES: usize = 5;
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

fn scalar_arg(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn under_base(url: &url::Url, base: &url::Url) -> bool {
    let base_path = base.path().trim_end_matches('/');
    let same_path = base_path.is_empty() || url.path() == base_path || url.path().strip_prefix(base_path).is_some_and(|r| r.starts_with('/'));
    url.origin() == base.origin() && same_path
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
    if !under_base(&url, &base) {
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
        AuthKind::Bearer | AuthKind::OAuth2Pkce { .. } => {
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

fn dot_value<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for seg in path.split('.') {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

fn next_link_from_headers(headers: &reqwest::header::HeaderMap, current: &url::Url) -> Option<url::Url> {
    for raw in headers.get_all(reqwest::header::LINK) {
        let Ok(s) = raw.to_str() else { continue };
        for part in s.split(',') {
            let trimmed = part.trim();
            let Some(lt) = trimmed.find('<') else { continue };
            let Some(gt) = trimmed[lt + 1..].find('>') else { continue };
            let href = trimmed[lt + 1..lt + 1 + gt].trim();
            let meta = trimmed[lt + 1 + gt + 1..].to_ascii_lowercase();
            let is_next = meta.split(';').any(|p| {
                let p = p.trim();
                p.strip_prefix("rel=").map(|val| val.trim_matches(|c| c == '"' || c == '\'').split_whitespace().any(|tok| tok == "next")).unwrap_or(false)
            });
            if is_next {
                if let Ok(resolved) = current.join(href) {
                    return Some(resolved);
                }
            }
        }
    }
    None
}

async fn send_once(
    d: &Definition,
    t: &DefinedTool,
    url: url::Url,
    credential: Option<&str>,
    idem_key: Option<&str>,
    body: Option<Value>,
    allow_private: bool,
) -> Result<(reqwest::StatusCode, reqwest::header::HeaderMap, String), CallError> {
    let client = pinned_client(&url, allow_private).await?;
    let method = reqwest::Method::from_bytes(t.method.as_bytes()).map_err(|e| CallError::NotSent(e.to_string()))?;
    let mut req = client.request(method, url);
    req = apply_auth(req, &d.effective_auth(), credential)?;
    if let Some(k) = idem_key {
        req = req.header("idempotency-key", k);
    }
    if let Some(payload) = body {
        req = req.json(&payload);
    }
    let resp = req.send().await.map_err(|e| {
        if e.is_connect() || e.is_builder() {
            CallError::NotSent(format!("could not connect: {e}"))
        } else {
            CallError::Unknown(format!("request failed after sending: {e}"))
        }
    })?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let text = limited_text(resp).await?;
    Ok((status, headers, text))
}

struct PaginatedCall<'a> {
    d: &'a Definition,
    t: &'a DefinedTool,
    pag: &'a Pagination,
    base: &'a url::Url,
    credential: Option<&'a str>,
    idem_key: Option<&'a str>,
    allow_private: bool,
}

async fn call_paginated(ctx: PaginatedCall<'_>, base_url_with_path: url::Url, mut rest: serde_json::Map<String, Value>) -> Result<Value, CallError> {
    let PaginatedCall { d, t, pag, base, credential, idem_key, allow_private } = ctx;
    let max_pages = rest.remove("_max_pages").and_then(|v| v.as_u64()).map(|n| (n as usize).clamp(1, MAX_PAGINATION_PAGES)).unwrap_or(MAX_PAGINATION_PAGES);
    let mut page_url_base = base_url_with_path;
    let mut next_cursor: Option<String> = None;
    let mut page_num: u32 = 1;
    match pag {
        Pagination::Cursor { param, .. } => {
            next_cursor = rest.remove(param).and_then(|v| scalar_arg(&v));
        }
        Pagination::Page { param, start, .. } => {
            page_num = rest.remove(param).and_then(|v| scalar_arg(&v)).and_then(|s| s.parse::<u32>().ok()).unwrap_or(*start);
        }
        Pagination::LinkHeader { .. } => {}
    }
    for (k, v) in &rest {
        if let Some(s) = scalar_arg(v) {
            page_url_base.query_pairs_mut().append_pair(k, &s);
        }
    }

    let mut pages_fetched = 0usize;
    let mut collected_items: Vec<Value> = Vec::new();
    let mut all_pages: Vec<Value> = Vec::new();
    let mut use_items = match pag {
        Pagination::Cursor { items_path, .. } | Pagination::Page { items_path, .. } | Pagination::LinkHeader { items_path } => items_path.is_some(),
    };
    let mut total_bytes = 0usize;
    let mut truncated = false;
    let mut stop_reason: Option<String> = None;

    let mut seen_cursors: BTreeSet<String> = BTreeSet::new();
    let mut seen_links: BTreeSet<String> = BTreeSet::new();
    let mut next_link: Option<url::Url> = None;

    for _ in 0..max_pages {
        let req_url = match pag {
            Pagination::Cursor { param, .. } => {
                let mut u = page_url_base.clone();
                if let Some(c) = &next_cursor {
                    u.query_pairs_mut().append_pair(param, c);
                }
                u
            }
            Pagination::Page { param, .. } => {
                let mut u = page_url_base.clone();
                u.query_pairs_mut().append_pair(param, &page_num.to_string());
                u
            }
            Pagination::LinkHeader { .. } => match &next_link {
                Some(u) => u.clone(),
                None => page_url_base.clone(),
            },
        };
        if !seen_links.insert(req_url.as_str().to_string()) {
            break;
        }
        let (status, headers, text) = send_once(d, t, req_url.clone(), credential, idem_key, None, allow_private).await?;
        if !status.is_success() {
            return Ok(failure(format!("HTTP {}: {text}", status.as_u16())));
        }
        total_bytes = total_bytes.saturating_add(text.len());
        let parsed: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                return Ok(failure("paginated endpoint returned non-JSON response".into()));
            }
        };
        pages_fetched += 1;
        let items_path = match pag {
            Pagination::Cursor { items_path, .. } | Pagination::Page { items_path, .. } | Pagination::LinkHeader { items_path } => items_path.as_deref(),
        };
        let extracted = match items_path {
            Some(p) => dot_value(&parsed, p).and_then(Value::as_array).cloned(),
            None => parsed.as_array().cloned(),
        };
        let extracted_empty = extracted.as_ref().is_some_and(Vec::is_empty);
        if let Some(arr) = extracted {
            use_items = true;
            collected_items.extend(arr);
        } else {
            all_pages.push(parsed.clone());
        }

        if total_bytes >= MAX_ANSWER_BYTES {
            truncated = true;
            stop_reason = Some("response exceeded size cap".into());
            break;
        }

        match pag {
            Pagination::Cursor { cursor_path, .. } => {
                let nc = dot_value(&parsed, cursor_path).and_then(scalar_arg).filter(|s| !s.is_empty());
                match nc {
                    Some(c) if seen_cursors.insert(c.clone()) => next_cursor = Some(c),
                    _ => break,
                }
            }
            Pagination::Page { .. } => {
                if extracted_empty || parsed.as_array().is_some_and(Vec::is_empty) {
                    break;
                }
                page_num = page_num.saturating_add(1);
            }
            Pagination::LinkHeader { .. } => match next_link_from_headers(&headers, &req_url) {
                Some(nl) => {
                    if !under_base(&nl, base) {
                        truncated = true;
                        stop_reason = Some("next link left connector base URL".into());
                        break;
                    }
                    next_link = Some(nl);
                }
                None => break,
            },
        }
        if pages_fetched >= max_pages {
            truncated = true;
        }
    }

    let mut summary = if use_items {
        json!({ "items": collected_items, "pages_fetched": pages_fetched, "truncated": truncated })
    } else {
        json!({ "pages": all_pages, "pages_fetched": pages_fetched, "truncated": truncated })
    };
    if let Some(reason) = stop_reason {
        summary["stop_reason"] = Value::String(reason);
    }
    let text = serde_json::to_string(&summary).unwrap_or_else(|_| "{}".into());
    Ok(json!({ "content": [{ "type": "text", "text": text }], "structuredContent": summary }))
}

pub(super) async fn call(d: &Definition, credential: Option<&str>, params: &Value, allow_private: bool) -> Result<Value, CallError> {
    let Some(t) = d.tools.iter().find(|t| Some(t.name.as_str()) == params["name"].as_str()) else {
        return Err(CallError::NotSent("no such tool".into()));
    };
    let (mut url, rest) = match address(d, t, &params["arguments"]) {
        Ok(a) => a,
        Err(why) => return Ok(failure(why)),
    };
    let idem_key = params["_meta"]["io.magnus/idempotency-key"].as_str();
    if let Some(pag) = t.pagination.as_ref().filter(|_| t.method == "GET") {
        let base = url::Url::parse(&d.base_url).map_err(|_| CallError::NotSent("invalid base_url".into()))?;
        return call_paginated(PaginatedCall { d, t, pag, base: &base, credential, idem_key, allow_private }, url, rest).await;
    }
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
    let body = (!reads).then(|| Value::Object(rest));
    let (status, _, text) = send_once(d, t, url, credential, idem_key, body, allow_private).await?;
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
