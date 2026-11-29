//! The way to the store: one GraphQL request to its Admin API, as the
//! person's sign-in, at the one store their sign-in is for.

use magnus_brokered_kit::{call_host, exchange_as, https, Failure, Response};
use serde_json::{json, Value};

/// The Admin API version every request names (Shopify's newest stable one
/// on 2026-11-29, supported until 2027-10).
pub const API_VERSION: &str = "2026-10";
/// The domain every store is under.
pub const DOMAIN: &str = "myshopify.com";
/// The most of a store's own words an error says.
const CLIP_CHARS: usize = 180;

/// A GraphQL request to the store: its query and variables, and its `data`.
pub type Gql<'a> = &'a dyn Fn(&str, Value) -> Result<Value, Failure>;

/// Whether `h` is a store's host: one name directly under `DOMAIN`
/// (`^[a-z0-9-]+\.myshopify\.com$`).
pub fn is_store(h: &str) -> bool {
    h.strip_suffix(&format!(".{DOMAIN}"))
        .is_some_and(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

/// The store this call is for, as the server sent it. A call without one,
/// or with a host that is not a store's, reaches nothing.
pub fn store(host: Option<String>) -> Result<String, Failure> {
    match host {
        Some(h) if is_store(&h) => Ok(h),
        Some(h) => Err(Failure::NotDone(format!("{h} is not a Shopify store's address. Nothing was read."))),
        None => Err(Failure::NotDone("No store came with this call: connect Shopify again, naming the store. Nothing was read.".into())),
    }
}

/// The Admin API's address on a store.
pub fn path() -> String {
    format!("/admin/api/{API_VERSION}/graphql.json")
}

/// The store's GraphQL, as the person whose token this is.
pub fn live(token: &str) -> impl Fn(&str, Value) -> Result<Value, Failure> + '_ {
    move |query, variables| {
        let host = store(call_host())?;
        let s = https(&format!("{host}:443")).map_err(|e| format!("{e}. Nothing was read."))?;
        let body = json!({ "query": query, "variables": variables });
        let r = exchange_as(s, "POST", &host, &path(), ("X-Shopify-Access-Token", token), Some(&body)).map_err(Failure::NotDone)?;
        interpret(&r)
    }
}

/// The store's answer: its `data`, or what a refusal means. Everything
/// here reads, so nothing is ever changed by a failure.
pub fn interpret(r: &Response) -> Result<Value, Failure> {
    let text = String::from_utf8_lossy(&r.body).to_string();
    if r.status == 401 {
        return Err(Failure::NotDone("Shopify rejected the sign-in: it has expired or the app was removed from the store. Connect Shopify again. Nothing was read.".into()));
    }
    if r.status == 429 {
        return Err(Failure::NotDone("Shopify is limiting requests. Try again shortly. Nothing was read.".into()));
    }
    if r.status == 402 || r.status == 423 {
        return Err(Failure::NotDone(format!("The store is not available (HTTP {}): it may be paused or locked. Nothing was read.", r.status)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| Failure::NotDone(format!("Shopify's answer was not JSON (HTTP {}): {}", r.status, clip(&text))))?;
    let errors = v["errors"].as_array().cloned().unwrap_or_default();
    let said = |e: &Value| e["message"].as_str().unwrap_or("").to_string();
    if let Some(denied) = errors.iter().find(|e| e["extensions"]["code"] == "ACCESS_DENIED") {
        let msg = said(denied);
        let wanted = scopes_in(&msg);
        let why = "This sign-in does not include the access Shopify needs for this. Connect Shopify again and allow it. Nothing was read.".to_string();
        return Err(if wanted.is_empty() { Failure::NotDone(format!("{why} ({})", clip(&msg))) } else { Failure::NeedsScope(why, wanted) });
    }
    if errors.iter().any(|e| e["extensions"]["code"] == "THROTTLED") {
        return Err(Failure::NotDone("Shopify is limiting requests. Try again shortly. Nothing was read.".into()));
    }
    if r.status == 403 {
        let wanted = scopes_in(&text);
        let why = "Shopify refused this for want of access. Connect Shopify again and allow it. Nothing was read.".to_string();
        return Err(if wanted.is_empty() { Failure::NotDone(format!("{why} ({})", clip(&text))) } else { Failure::NeedsScope(why, wanted) });
    }
    if r.status >= 400 {
        return Err(Failure::NotDone(format!("Shopify refused this (HTTP {}): {}. Nothing was read.", r.status, clip(&text))));
    }
    match v.get("data").filter(|d| !d.is_null()) {
        Some(d) => Ok(d.clone()),
        None => {
            let all: Vec<String> = errors.iter().map(said).collect();
            Err(Failure::NotDone(format!("Shopify could not answer this: {}. Nothing was read.", clip(&all.join("; ")))))
        }
    }
}

/// The access scopes a refusal names (`read_orders`).
fn scopes_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> =
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| (w.starts_with("read_") || w.starts_with("write_")) && w.len() > 5).map(String::from).collect();
    out.dedup();
    out
}

pub fn clip(s: &str) -> String {
    s.chars().take(CLIP_CHARS).collect()
}

/// Money as Shopify gives it (`{ amount, currencyCode }`), as one string.
pub fn money(m: &Value) -> Value {
    match (m["amount"].as_str(), m["currencyCode"].as_str()) {
        (Some(a), Some(c)) => json!(format!("{a} {c}")),
        _ => Value::Null,
    }
}

/// A Shopify object's ID: its `gid://shopify/<kind>/<n>`, or `<n>` alone.
pub fn gid(a: &Value, kind: &str) -> Result<String, Failure> {
    let v = a["id"].as_str().unwrap_or_default().trim();
    let n = v.strip_prefix(&format!("gid://shopify/{kind}/")).unwrap_or(v);
    if n.is_empty() || n.len() > 20 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Failure::NotDone(format!("{v:?} is not a Shopify {kind} ID. Nothing was read.")));
    }
    Ok(format!("gid://shopify/{kind}/{n}"))
}

/// How many to ask for: `max_results`, within 1 and `most`.
pub fn first(a: &Value, default: u64, most: u64) -> u64 {
    a["max_results"].as_u64().unwrap_or(default).clamp(1, most)
}

/// A search filter as the person or agent gave it, or none.
pub fn filter(a: &Value) -> Value {
    a["query"].as_str().map(str::trim).filter(|q| !q.is_empty()).map_or(Value::Null, |q| json!(q))
}

/// Where the next page starts, when there is one.
pub fn next(page: &Value) -> Value {
    if page["hasNextPage"] == true {
        page["endCursor"].clone()
    } else {
        Value::Null
    }
}
