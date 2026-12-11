//! OpenAPI 3.0 / 3.1 importer into validated declarative `Definition` connectors.

use super::schema::{any_object, checked_name, connector_of, title_slug, AuthKind, DefinedTool, Definition, Pagination, MAX_TITLE_CHARS, MAX_TOOLS};
use crate::api::err;
use crate::egress_client::read_bounded_bytes;
use crate::events::Ev;
use crate::extract::{Body, Caller};
use crate::kernel::Kernel;
use crate::people::rights;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

const MAX_OPENAPI_BYTES: usize = 2 * 1024 * 1024;
const MAX_REF_DEPTH: usize = 16;
const OPENAPI_FETCH_TIMEOUT_SECS: Duration = Duration::from_secs(20);
const MAX_SUMMARY_CHARS: usize = 400;
const SUPPORTED_OPENAPI_METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportOpenApi {
    #[serde(default)]
    spec: Option<Value>,
    #[serde(default)]
    spec_text: Option<String>,
    #[serde(default)]
    spec_url: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    include_operations: Option<Vec<String>>,
    #[serde(default)]
    dry_run: bool,
}

fn clamp_chars(s: &str, max_chars: usize) -> String {
    s.trim().chars().take(max_chars).collect()
}

fn unescape_json_pointer(seg: &str) -> String {
    seg.replace("~1", "/").replace("~0", "~")
}

fn resolve_pointer<'a>(root: &'a Value, ptr: &str) -> Option<&'a Value> {
    let tail = ptr.strip_prefix("#/")?;
    let mut cur = root;
    for raw in tail.split('/') {
        let key = unescape_json_pointer(raw);
        cur = match cur {
            Value::Object(m) => m.get(&key)?,
            Value::Array(a) => a.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn resolve_refs(root: &Value, v: &Value, depth: usize, stack: &mut Vec<String>) -> Value {
    if depth >= MAX_REF_DEPTH {
        return json!({});
    }
    match v {
        Value::Object(m) => {
            if let Some(ref_str) = m.get("$ref").and_then(Value::as_str) {
                if !ref_str.starts_with("#/") || stack.iter().any(|s| s == ref_str) {
                    return json!({});
                }
                let Some(target) = resolve_pointer(root, ref_str) else {
                    return json!({});
                };
                stack.push(ref_str.to_string());
                let resolved = resolve_refs(root, target, depth + 1, stack);
                stack.pop();
                return resolved;
            }
            let mut out = serde_json::Map::new();
            for (k, val) in m {
                out.insert(k.clone(), resolve_refs(root, val, depth + 1, stack));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(|item| resolve_refs(root, item, depth + 1, stack)).collect()),
        other => other.clone(),
    }
}

fn expand_server(server: &Value) -> Option<String> {
    let mut raw = server["url"].as_str()?.trim().to_string();
    if let Some(vars) = server["variables"].as_object() {
        for (name, var) in vars {
            if let Some(def) = var["default"].as_str() {
                raw = raw.replace(&format!("{{{name}}}"), def);
            }
        }
    }
    Some(raw)
}

fn map_security_scheme(spec: &Value) -> Result<AuthKind, String> {
    let Some(schemes) = spec["components"]["securitySchemes"].as_object() else {
        return Ok(AuthKind::None);
    };
    let mut ordered: Vec<&Value> = Vec::new();
    if let Some(sec_arr) = spec["security"].as_array() {
        for item in sec_arr {
            if let Some(obj) = item.as_object() {
                for key in obj.keys() {
                    if let Some(s) = schemes.get(key) {
                        ordered.push(s);
                    }
                }
            }
        }
    }
    for s in schemes.values() {
        ordered.push(s);
    }

    for raw_scheme in ordered {
        let mut stack = Vec::new();
        let scheme = resolve_refs(spec, raw_scheme, 0, &mut stack);
        match scheme["type"].as_str().unwrap_or_default() {
            "http" => match scheme["scheme"].as_str().unwrap_or_default().to_ascii_lowercase().as_str() {
                "bearer" => return Ok(AuthKind::Bearer),
                "basic" => return Ok(AuthKind::Basic),
                _ => {}
            },
            "apiKey" if scheme["in"].as_str() == Some("header") => {
                if let Some(header) = scheme["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    return Ok(AuthKind::Header { header: header.to_string() });
                }
            }
            "oauth2" => {
                if let Some(flow) = scheme["flows"]["authorizationCode"].as_object() {
                    let auth_url = flow.get("authorizationUrl").and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string();
                    let token_url = flow.get("tokenUrl").and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string();
                    if auth_url.is_empty() || token_url.is_empty() {
                        return Err("oauth2 authorizationCode scheme is missing authorizationUrl or tokenUrl".into());
                    }
                    let scopes: Vec<String> = flow.get("scopes").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
                    return Ok(AuthKind::OAuth2Pkce { authorize_url: auth_url, token_url, scopes, client_id: None });
                }
            }
            _ => {}
        }
    }
    Ok(AuthKind::None)
}

fn sanitize_op_name(raw: &str, taken: &BTreeSet<String>) -> String {
    let mut slug: String = raw.trim().to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    while slug.contains("__") {
        slug = slug.replace("__", "_");
    }
    slug = slug.trim_matches('_').to_string();
    if slug.is_empty() || !slug.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_') {
        slug = if slug.is_empty() { "op".into() } else { format!("op_{slug}") };
    }
    if !checked_name(&slug) {
        slug = "op".into();
    }
    let mut candidate = slug.clone();
    let mut idx = 2usize;
    while taken.contains(&candidate) {
        candidate = format!("{slug}_{idx}");
        idx += 1;
    }
    candidate
}

fn collect_parameters(spec: &Value, path_item: &Value, op: &Value) -> Vec<Value> {
    let mut merged: BTreeMap<(String, String), Value> = BTreeMap::new();
    for arr in [path_item["parameters"].as_array(), op["parameters"].as_array()] {
        for raw_param in arr.into_iter().flatten() {
            let mut stack = Vec::new();
            let p = resolve_refs(spec, raw_param, 0, &mut stack);
            let loc = p["in"].as_str().unwrap_or_default().to_string();
            let name = p["name"].as_str().unwrap_or_default().to_string();
            if !loc.is_empty() && !name.is_empty() {
                merged.insert((loc, name), p);
            }
        }
    }
    merged.into_values().collect()
}

fn build_tool_schema(spec: &Value, params: &[Value], op: &Value) -> (Value, Option<Pagination>) {
    let mut props = serde_json::Map::new();
    let mut req: Vec<String> = Vec::new();
    let mut query_names: Vec<String> = Vec::new();

    for p in params {
        let loc = p["in"].as_str().unwrap_or_default();
        let name = p["name"].as_str().unwrap_or_default();
        if !matches!(loc, "path" | "query") || name.is_empty() {
            continue;
        }
        if loc == "query" {
            query_names.push(name.to_string());
        }
        let mut stack = Vec::new();
        let mut schema = resolve_refs(spec, &p["schema"], 0, &mut stack);
        if !schema.is_object() || schema.as_object().is_some_and(|o| o.is_empty()) {
            schema = json!({ "type": "string" });
        }
        if let Some(desc) = p["description"].as_str().filter(|s| !s.is_empty()) {
            if let Some(obj) = schema.as_object_mut() {
                obj.entry("description").or_insert_with(|| json!(desc));
            }
        }
        props.insert(name.to_string(), schema);
        if (p["required"].as_bool() == Some(true) || loc == "path") && !req.contains(&name.to_string()) {
            req.push(name.to_string());
        }
    }

    if !op["requestBody"].is_null() {
        let mut stack = Vec::new();
        let rb = resolve_refs(spec, &op["requestBody"], 0, &mut stack);
        let body_schema = resolve_refs(spec, &rb["content"]["application/json"]["schema"], 0, &mut stack);
        if let Some(b_props) = body_schema["properties"].as_object() {
            for (k, v) in b_props {
                props.entry(k.clone()).or_insert_with(|| v.clone());
            }
            for r in body_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if !req.contains(&r.to_string()) {
                    req.push(r.to_string());
                }
            }
        }
    }

    let pagination = if let Some(cursor_param) = query_names.iter().find(|q| matches!(q.as_str(), "cursor" | "next_cursor" | "after" | "page_token")) {
        Some(Pagination::Cursor { param: cursor_param.clone(), cursor_path: "next_cursor".into(), items_path: None })
    } else if query_names.iter().any(|q| q == "page") {
        Some(Pagination::Page { param: "page".into(), start: 1, items_path: None })
    } else {
        None
    };

    let mut out = any_object();
    if !props.is_empty() {
        out["properties"] = Value::Object(props);
    }
    if !req.is_empty() {
        out["required"] = Value::Array(req.into_iter().map(Value::String).collect());
    }
    (out, pagination)
}

/// Parse an OpenAPI 3.0 / 3.1 document into a validated `Definition`.
pub fn parse_openapi(spec: &Value, base_url_override: Option<&str>, include_ops: Option<&[String]>, allow_private: bool) -> Result<Definition, String> {
    let ver = spec["openapi"].as_str().unwrap_or_default();
    if !(ver.starts_with("3.0") || ver.starts_with("3.1")) {
        return Err(format!("unsupported OpenAPI version {ver:?}; expected 3.0 or 3.1"));
    }
    let title = {
        let t = clamp_chars(spec["info"]["title"].as_str().unwrap_or("API Connector"), MAX_TITLE_CHARS);
        if t.is_empty() {
            "API Connector".to_string()
        } else {
            t
        }
    };
    let description = {
        let d = clamp_chars(spec["info"]["description"].as_str().unwrap_or("Imported from OpenAPI specification"), MAX_SUMMARY_CHARS);
        if d.is_empty() {
            "Imported from OpenAPI specification".to_string()
        } else {
            d
        }
    };
    let base_url = base_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| spec["servers"].as_array().and_then(|arr| arr.first()).and_then(expand_server))
        .ok_or_else(|| "OpenAPI specification is missing servers[0].url and no base_url override was provided".to_string())?;

    let auth = map_security_scheme(spec)?;
    let token = matches!(auth, AuthKind::Bearer);
    let paths = spec["paths"].as_object().ok_or_else(|| "OpenAPI specification has no paths object".to_string())?;

    let mut tools = Vec::new();
    let mut taken_names = BTreeSet::new();
    for (path, path_item) in paths {
        if !path.starts_with('/') || path.contains("..") || path.contains(['?', '#', '\\']) {
            continue;
        }
        for method in SUPPORTED_OPENAPI_METHODS {
            let Some(op) = path_item.get(method).filter(|v| v.is_object()) else {
                continue;
            };
            let raw_op_id = op["operationId"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let fallback_id = format!("{method}_{path}");
            let tool_name = sanitize_op_name(raw_op_id.unwrap_or(&fallback_id), &taken_names);

            if let Some(filter) = include_ops {
                let wanted = filter.iter().any(|f| f == &tool_name || raw_op_id.is_some_and(|oid| f == oid));
                if !wanted {
                    continue;
                }
            }
            if tools.len() >= MAX_TOOLS {
                break;
            }
            taken_names.insert(tool_name.clone());

            let params = collect_parameters(spec, path_item, op);
            let (input_schema, detected_pag) = build_tool_schema(spec, &params, op);
            let upper_method = method.to_ascii_uppercase();
            let desc = clamp_chars(op["summary"].as_str().or_else(|| op["description"].as_str()).unwrap_or(&format!("{upper_method} {path}")), MAX_SUMMARY_CHARS);
            let risk = match upper_method.as_str() {
                "GET" => None,
                "PUT" | "PATCH" => Some("reversible_write".to_string()),
                _ => None, // POST/DELETE fail closed to "irreversible"
            };
            let pagination = if upper_method == "GET" { detected_pag } else { None };
            tools.push(DefinedTool { name: tool_name, description: desc, method: upper_method, path: path.clone(), input_schema, risk, pagination });
        }
    }
    if tools.is_empty() {
        return Err("no supported OpenAPI operations matched".into());
    }

    let def = Definition { title, description, base_url, token, auth: Some(auth), tools, read_back: BTreeMap::new() };
    def.check(allow_private)?;
    Ok(def)
}

fn parse_spec_bytes(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > MAX_OPENAPI_BYTES {
        return Err(format!("OpenAPI document exceeds {MAX_OPENAPI_BYTES} bytes"));
    }
    if let Ok(v) = serde_json::from_slice::<Value>(bytes) {
        return Ok(v);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "OpenAPI document is not valid UTF-8".to_string())?;
    serde_yaml_ng::from_str::<Value>(text).map_err(|e| format!("OpenAPI document must be valid JSON or YAML: {e}"))
}

pub(super) async fn import_openapi(State(k): State<Arc<Kernel>>, Caller(p): Caller, Body(b): Body<ImportOpenApi>) -> Response {
    if rights(&p).held_to_guest_limits() {
        return err(StatusCode::FORBIDDEN, "guests may only read and chat, not import OpenAPI connectors");
    }
    let sources = usize::from(b.spec.is_some())
        + usize::from(b.spec_text.as_deref().is_some_and(|s| !s.trim().is_empty()))
        + usize::from(b.spec_url.as_deref().is_some_and(|s| !s.trim().is_empty()));
    if sources != 1 {
        return err(StatusCode::BAD_REQUEST, "give exactly one of spec, spec_text, or spec_url");
    }

    let allow_private = k.cfg.web.allow_private_networks;
    let spec: Value = if let Some(s) = b.spec {
        match serde_json::to_vec(&s) {
            Ok(bytes) if bytes.len() <= MAX_OPENAPI_BYTES => s,
            _ => return err(StatusCode::BAD_REQUEST, format!("OpenAPI spec exceeds {MAX_OPENAPI_BYTES} bytes")),
        }
    } else if let Some(text) = b.spec_text {
        match parse_spec_bytes(text.as_bytes()) {
            Ok(v) => v,
            Err(why) => return err(StatusCode::BAD_REQUEST, why),
        }
    } else if let Some(raw_url) = b.spec_url {
        let url = raw_url.trim();
        if let Err(why) = magnus_adapter_proto::url_guard::validate_provider_url(url, allow_private, allow_private) {
            return err(StatusCode::BAD_REQUEST, why);
        }
        let resp = match k.app_egress().waiting(OPENAPI_FETCH_TIMEOUT_SECS).get(url, |r| r.header("accept", "application/json, application/yaml, text/yaml")).await {
            Ok(r) => r,
            Err(e) => return err(StatusCode::BAD_GATEWAY, format!("could not fetch OpenAPI specification: {e:#}")),
        };
        if !resp.status().is_success() {
            return err(StatusCode::BAD_GATEWAY, format!("OpenAPI URL returned HTTP {}", resp.status()));
        }
        let bytes = match read_bounded_bytes(resp, MAX_OPENAPI_BYTES).await {
            Ok(bytes) => bytes,
            Err(e) => return err(StatusCode::BAD_REQUEST, format!("OpenAPI download error: {e:#}")),
        };
        match parse_spec_bytes(&bytes) {
            Ok(v) => v,
            Err(why) => return err(StatusCode::BAD_REQUEST, why),
        }
    } else {
        return err(StatusCode::BAD_REQUEST, "no OpenAPI specification given");
    };

    let def = match parse_openapi(&spec, b.base_url.as_deref(), b.include_operations.as_deref(), allow_private) {
        Ok(d) => d,
        Err(why) => return err(StatusCode::BAD_REQUEST, why),
    };
    if b.dry_run {
        return Json(json!({ "definition": def })).into_response();
    }

    let c = match connector_of(&p.id, &def) {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    };
    let taken_title = title_slug(&def.title);
    if k.all_connectors().iter().any(|(known, _)| known.name == c.name) || taken_title.is_empty() {
        return err(StatusCode::CONFLICT, "you already have a connector with that title");
    }
    let name = c.name.clone();
    if let Err(e) = k.emit(&format!("kernel:connector:{}", p.id), Ev::ConnectorAdded { connector: c }).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"));
    }
    k.sync_definitions(&p.id).await;
    (StatusCode::CREATED, Json(json!({ "connector": name, "title": def.title, "tools": def.tools.len(), "auth": def.effective_auth() }))).into_response()
}
