//! Schema, validation, and connector mapping for declarative HTTP connectors
//! built with `connector_build`.

use crate::config::{Connector, ToolClass};
use crate::read_back::ReadBack;
use anyhow::Result;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const SCHEME: &str = "generated:";
pub(super) const MAX_DEFINITION_BYTES: usize = 64 * 1024;
pub(super) const MAX_TOOLS: usize = 32;
pub(super) const MAX_TITLE_CHARS: usize = 60;
pub(super) const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
/// What it returns may be anything, and what it is sent can reach anyone.
const LABEL: &str = "private+untrusted";
const AUDIENCE: &str = "public";
const FORBIDDEN_AUTH_HEADERS: &[&str] = &["host", "content-length", "transfer-encoding", "connection", "upgrade", "cookie", "set-cookie"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthKind {
    None,
    Bearer,
    Header {
        header: String,
    },
    Basic,
    OAuth2Pkce {
        authorize_url: String,
        token_url: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        scopes: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
}

fn default_page_start() -> u32 {
    1
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Pagination {
    Cursor {
        param: String,
        cursor_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        items_path: Option<String>,
    },
    Page {
        param: String,
        #[serde(default = "default_page_start")]
        start: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        items_path: Option<String>,
    },
    LinkHeader {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        items_path: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub title: String,
    pub description: String,
    pub base_url: String,
    /// Whether calls carry a Bearer token the person supplies.
    #[serde(default)]
    pub token: bool,
    /// Optional explicit credential kind (`bearer`, `header`, `basic`, `oauth2_pkce`, `none`).
    /// Overrides `token` when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthKind>,
    pub tools: Vec<DefinedTool>,
    /// Optional declarative read-back checks for write tools.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub read_back: BTreeMap<String, ReadBack>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DefinedTool {
    pub name: String,
    pub description: String,
    pub method: String,
    /// Starts with `/`; `{name}` takes that argument.
    pub path: String,
    #[serde(default = "any_object")]
    pub input_schema: Value,
    /// Optional explicit risk class (`read` on GET, `reversible_write` or `irreversible` on writes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<String>,
    /// Optional declarative pagination strategy for GET endpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pagination: Option<Pagination>,
}

pub(super) fn any_object() -> Value {
    json!({ "type": "object" })
}

pub(super) fn checked_name(name: &str) -> bool {
    !name.is_empty() && !name.contains("__") && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn valid_param_ident(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn valid_dot_path(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(|seg| !seg.is_empty() && seg.len() <= 64 && seg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
}

impl DefinedTool {
    pub fn effective_risk(&self) -> &'static str {
        if self.method == "GET" {
            "read"
        } else {
            match self.risk.as_deref() {
                Some("reversible_write") => "reversible_write",
                _ => "irreversible",
            }
        }
    }
}

impl Definition {
    pub fn effective_auth(&self) -> AuthKind {
        self.auth.clone().unwrap_or(if self.token { AuthKind::Bearer } else { AuthKind::None })
    }

    pub fn needs_credential(&self) -> bool {
        !matches!(self.effective_auth(), AuthKind::None)
    }

    pub(crate) fn check(&self, allow_private: bool) -> Result<(), String> {
        let chars = self.title.trim().chars().count();
        if chars == 0 || chars > MAX_TITLE_CHARS {
            return Err(format!("the title must be 1 to {MAX_TITLE_CHARS} characters"));
        }
        let url = url::Url::parse(&self.base_url).map_err(|_| "base_url is not a URL".to_string())?;
        if url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
            return Err("base_url takes a host and path only: no user, password, query or fragment".into());
        }
        magnus_adapter_proto::url_guard::validate_provider_url(&self.base_url, allow_private, allow_private).map_err(|e| format!("base_url: {e}"))?;

        match self.effective_auth() {
            AuthKind::Header { header } => {
                let trimmed = header.trim();
                if trimmed.is_empty() || FORBIDDEN_AUTH_HEADERS.contains(&trimmed.to_ascii_lowercase().as_str()) {
                    return Err("auth header must name a valid credential header".into());
                }
                reqwest::header::HeaderName::from_bytes(trimmed.as_bytes()).map_err(|_| "auth header is not a valid HTTP header name".to_string())?;
            }
            AuthKind::OAuth2Pkce { authorize_url, token_url, .. } => {
                magnus_adapter_proto::url_guard::validate_provider_url(&authorize_url, allow_private, allow_private).map_err(|e| format!("auth authorize_url: {e}"))?;
                magnus_adapter_proto::url_guard::validate_provider_url(&token_url, allow_private, allow_private).map_err(|e| format!("auth token_url: {e}"))?;
            }
            AuthKind::None | AuthKind::Bearer | AuthKind::Basic => {}
        }
        if self.tools.is_empty() || self.tools.len() > MAX_TOOLS {
            return Err(format!("name between 1 and {MAX_TOOLS} tools"));
        }
        let mut seen = BTreeSet::new();
        for t in &self.tools {
            if !checked_name(&t.name) || !seen.insert(&t.name) {
                return Err(format!("{} is not a usable tool name: lower-case letters, digits and single underscores, each name once", t.name));
            }
            if !METHODS.contains(&t.method.as_str()) {
                return Err(format!("{}: method must be one of {}", t.name, METHODS.join(", ")));
            }
            if !t.path.starts_with('/') || t.path.contains("..") || t.path.contains(['?', '#', '\\']) {
                return Err(format!("{}: path starts with / and has no .., query or fragment", t.name));
            }
            if let Some(r) = &t.risk {
                if t.method == "GET" && r != "read" {
                    return Err(format!("{}: GET tools must use risk = \"read\"", t.name));
                }
                if t.method != "GET" && r != "reversible_write" && r != "irreversible" {
                    return Err(format!("{}: write tools must use risk = \"reversible_write\" or \"irreversible\"", t.name));
                }
            }
            if let Some(pag) = &t.pagination {
                if t.method != "GET" {
                    return Err(format!("{}: pagination is only allowed on GET tools", t.name));
                }
                match pag {
                    Pagination::Cursor { param, cursor_path, items_path } => {
                        if !valid_param_ident(param) || !valid_dot_path(cursor_path) || items_path.as_deref().is_some_and(|p| !valid_dot_path(p)) {
                            return Err(format!("{}: invalid cursor pagination fields", t.name));
                        }
                    }
                    Pagination::Page { param, items_path, .. } => {
                        if !valid_param_ident(param) || items_path.as_deref().is_some_and(|p| !valid_dot_path(p)) {
                            return Err(format!("{}: invalid page pagination fields", t.name));
                        }
                    }
                    Pagination::LinkHeader { items_path } => {
                        if items_path.as_deref().is_some_and(|p| !valid_dot_path(p)) {
                            return Err(format!("{}: invalid link_header items_path", t.name));
                        }
                    }
                }
            }
        }
        let risk_of = |name: &str| self.tools.iter().find(|t| t.name == name).map(|t| t.effective_risk().to_string());
        for (tool, rb) in &self.read_back {
            if risk_of(tool).is_none() {
                return Err(format!("read_back names unknown tool {tool}"));
            }
            if let Some(fault) = rb.fault(tool, risk_of) {
                return Err(fault);
            }
        }
        match serde_json::to_vec(self) {
            Ok(b) if b.len() <= MAX_DEFINITION_BYTES => Ok(()),
            _ => Err(format!("the definition is over {MAX_DEFINITION_BYTES} bytes")),
        }
    }

    pub(crate) fn encoded(&self) -> Result<String> {
        Ok(format!("{SCHEME}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::to_vec(self)?)))
    }

    pub(crate) fn decoded(url: &str) -> Option<Definition> {
        let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(url.strip_prefix(SCHEME)?).ok()?;
        serde_json::from_slice(&body).ok()
    }
}

pub fn is_generated(url: &str) -> bool {
    url.starts_with(SCHEME)
}

pub(super) fn title_slug(title: &str) -> String {
    let raw: String = title.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug = raw.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if slug.is_empty() {
        "connector".into()
    } else {
        slug
    }
}

/// Unique across people, since connector names are; readable for its person.
pub(super) fn connector_name(person: &str, title: &str) -> String {
    format!("{}-{}", title_slug(title), &hex::encode(Sha256::digest(person.as_bytes()))[..8])
}

/// Unique org-published connector name (`custom-<slug>`).
pub(super) fn org_connector_name(title: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = format!("custom-{}", title_slug(title));
    if !taken(&base) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}-{n}");
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

pub(super) fn connector_of_scoped(owner: Option<&str>, name: String, d: &Definition, access_groups: Vec<String>) -> Result<Connector> {
    let tools = d.tools.iter().map(|t| (t.name.clone(), ToolClass { risk: t.effective_risk().into(), label: None, reach: None }));
    let (auth, scopes, client_id) = match d.effective_auth() {
        AuthKind::OAuth2Pkce { scopes, client_id, .. } => (Some(crate::connectors::OAUTH.to_string()), scopes, client_id),
        _ => (None, vec![], None),
    };
    Ok(Connector {
        owner: owner.map(String::from),
        filter_login_codes: false,
        keep_login_codes: false,
        credential: d.needs_credential().then(|| crate::connectors::credential_name(&name)),
        name,
        transport: crate::transport::MCP_HTTP.into(),
        url: d.encoded()?,
        audience: AUDIENCE.into(),
        label: LABEL.into(),
        access_groups,
        blocked_groups: vec![],
        idempotency: "none".into(),
        tools: tools.collect(),
        auth,
        client_id,
        system_of_record: false,
        scopes,
        registration: None,
        cimd: false,
        title: Some(d.title.trim().to_string()),
        summary: Some(d.description.clone()),
        catalog: false,
        hosts: vec![],
        issuer: None,
        store_domain: None,
        pkce: true,
        redirect_uri: None,
        handoff: None,
        destinations: Default::default(),
        sent: Default::default(),
        read_back: d.read_back.clone(),
        after: Default::default(),
        watch: vec![],
    })
}

pub(super) fn connector_of(person: &str, d: &Definition) -> Result<Connector> {
    connector_of_scoped(Some(person), connector_name(person, &d.title), d, vec![])
}
