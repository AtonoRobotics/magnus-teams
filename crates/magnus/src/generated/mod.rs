//! Connectors Magnus builds for a person: a declared set of HTTP calls to one
//! address, run here and never as code, so nothing the agent wrote comes near
//! a token. Each is one person's, listed with their other connectors, and
//! goes through the same checks. A copy is kept as a file on their volume;
//! the agent can edit that copy, so what runs is the one approved in the log.

mod exec;
#[cfg(test)]
mod generated_tests;
mod oauth;
mod openapi;
mod publish;
mod schema;
#[cfg(test)]
mod stage3_tests;

pub(crate) use exec::answer;
pub use schema::{is_generated, AuthKind, DefinedTool, Definition, Pagination};

use crate::api::err;
use crate::boundary::Action;
use crate::computer::{Owner, Role};
use crate::config::Connector;
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::Kernel;
use crate::tools::{obj, Audience, Builtin, Label, Risk};
use anyhow::{Context, Result};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine;
use magnus_adapter_proto::ToolSpec;
use magnus_computerd_proto::guest::GuestRequest;
use serde_json::{json, Value};
use std::sync::Arc;

const FOLDER: &str = "/workspace/connectors";
const MAX_TOKEN_BYTES: usize = 8 * 1024;

pub const BUILTINS: &[Builtin] = &[Builtin { name: "connector_build", app: "connector", risk: Risk::Irreversible, label: Label::PRINCIPAL, audience: Audience::Private }];

pub fn specs() -> Vec<ToolSpec> {
    let definition = json!({
        "type": "object",
        "description": "title, description, base_url (https), token (true for Bearer) or auth ({kind: 'none'|'bearer'|'header'|'basic'|'oauth2_pkce', header?: string, authorize_url?: string, token_url?: string, scopes?: string[], client_id?: string}; never put a secret here), tools (each with name, description, method, path with {argument} placeholders, input_schema, optional risk: 'read'|'reversible_write'|'irreversible', optional pagination: {kind:'cursor'|'page'|'link_header', ...}), and optional read_back map"
    });
    vec![ToolSpec {
        name: "connector_build".into(),
        description:
            "Build a connector for this person from HTTP calls to one address. They approve it, it is listed with their connectors, and each call goes through the usual checks."
                .into(),
        input_schema: obj(json!({ "definition": definition }), &["definition"]),
    }]
}

impl Kernel {
    pub(crate) async fn connector_tool(self: &Arc<Self>, a: &Action) -> Result<(String, bool, Option<Value>)> {
        let person = self.read(|s| s.runs.get(&a.run).map(|r| r.person.clone())).context("no such run")?;
        let d: Definition = match serde_json::from_value(a.input["definition"].clone()) {
            Ok(d) => d,
            Err(e) => return Ok((format!("That is not a connector definition: {e}"), true, None)),
        };
        if let Err(why) = d.check(self.cfg.web.allow_private_networks) {
            return Ok((format!("That connector cannot be built: {why}."), true, None));
        }
        let c = schema::connector_of(&person, &d)?;
        if self.all_connectors().iter().any(|(known, _)| known.name == c.name) {
            return Ok(("This person already has a connector with that title. They can delete it first.".into(), true, None));
        }
        let (name, needs_cred) = (c.name.clone(), d.needs_credential());
        self.emit(&format!("kernel:connector:{person}"), Ev::ConnectorAdded { connector: c }).await?;
        self.sync_definitions(&person).await;
        let next = if needs_cred { "It needs a credential, which only the person can add, under Connectors." } else { "It is ready." };
        Ok((format!("Built the connector {name}. {next}"), false, Some(json!({ "connector": name }))))
    }

    /// Their volume holds exactly their connectors' definitions, as approved.
    pub(crate) async fn sync_definitions(&self, person: &str) {
        let computer = self.read(|s| s.computers.all().find(|c| c.role == Role::Computer && matches!(&c.owner, Owner::Person(p) if p == person)).cloned());
        let Some(computer) = computer else { return };
        let mine: Vec<(String, String)> = self
            .all_connectors()
            .into_iter()
            .filter(|(c, _)| c.owner.as_deref() == Some(person))
            .filter_map(|(c, _)| Some((format!("{}.json", c.name), serde_json::to_string_pretty(&Definition::decoded(&c.url)?).ok()?)))
            .collect();
        if let Ok(listed) = self.computer_file_for(&computer, GuestRequest::List { path: FOLDER.to_string() }).await {
            for e in listed["entries"].as_array().into_iter().flatten() {
                let name = e["name"].as_str().unwrap_or_default();
                if !mine.iter().any(|(file, _)| file == name) {
                    let _ = self.computer_file_for(&computer, GuestRequest::Erase { path: format!("{FOLDER}/{name}") }).await;
                }
            }
        }
        for (file, body) in mine {
            let data_b64 = base64::engine::general_purpose::STANDARD.encode(body);
            if let Err(e) = self.computer_file_for(&computer, GuestRequest::write(format!("{FOLDER}/{file}"), data_b64)).await {
                tracing::warn!("keeping {file} on the volume: {e:?}");
            }
        }
    }

    pub(crate) fn generated_of(&self, person: &str, name: &str) -> Option<Connector> {
        self.read(|s| s.apps.connectors().get(name).filter(|c| c.owner.as_deref() == Some(person)).cloned())
    }

    /// Its token and grants revoked, its rules removed, its file gone, by
    /// the one path any app goes by (`connectors::gone`).
    async fn delete_generated(&self, person: &str, c: &Connector) -> Result<usize> {
        let revoked = token_revoked(self.app_gone(&format!("person:{person}"), c).await)?;
        self.sync_definitions(person).await;
        Ok(revoked)
    }
}

/// The tokens revoked, or why they could not be, with the vault's cause.
fn token_revoked(r: Result<usize, crate::connectors::Refusal>) -> Result<usize> {
    r.map_err(|(_, why)| anyhow::anyhow!("its token could not be revoked: {why}"))
}

type K = State<Arc<Kernel>>;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/connectors/import-openapi", post(openapi::import_openapi))
        .route("/v1/connectors/{name}/definition", get(definition))
        .route("/v1/connectors/{name}/generated", delete(remove))
        .route("/v1/connectors/{name}/token", put(set_token))
        .route("/v1/connectors/{name}/oauth/begin", post(oauth::begin))
        .route("/v1/connectors/{name}/oauth/complete", post(oauth::complete))
        .route("/v1/connectors/{name}/share", post(publish::share_to_project))
}

async fn definition(State(k): K, Caller(p): Caller, Path(name): Path<String>) -> Response {
    match k.generated_of(&p.id, &name).and_then(|c| Definition::decoded(&c.url)) {
        Some(d) => Json(d).into_response(),
        None => err(StatusCode::NOT_FOUND, "no such connector of yours"),
    }
}

async fn remove(State(k): K, Caller(p): Caller, Path(name): Path<String>) -> Response {
    let Some(c) = k.generated_of(&p.id, &name) else { return err(StatusCode::NOT_FOUND, "no such connector of yours") };
    match k.delete_generated(&p.id, &c).await {
        Ok(n) => Json(json!({ "tokens_revoked": n })).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

async fn set_token(State(k): K, Caller(p): Caller, Path(name): Path<String>, Json(b): Json<Value>) -> Response {
    let Some(c) = k.generated_of(&p.id, &name) else { return err(StatusCode::NOT_FOUND, "no such connector of yours") };
    let Some(credential) = &c.credential else { return err(StatusCode::CONFLICT, "this connector takes no token") };
    let token = b["token"].as_str().map(str::trim).unwrap_or_default();
    if token.is_empty() || token.len() > MAX_TOKEN_BYTES || token.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return err(StatusCode::BAD_REQUEST, "give a valid token without control characters");
    }
    match k.vault.put(credential, token) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}
