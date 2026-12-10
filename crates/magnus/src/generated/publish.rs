//! Sharing a personal generated connector to a shared project or publishing it
//! to the organisation without copying any personal vault credential.

use super::schema::{connector_of_scoped, org_connector_name, Definition};
use crate::api::err;
use crate::config::Connector;
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

impl Kernel {
    /// Summaries of the caller's own personal generated connectors (never
    /// another person's, preserving `secret_scope`).
    pub(crate) fn own_generated_summaries(&self, person: &str) -> Vec<Value> {
        self.all_connectors()
            .into_iter()
            .filter(|(c, _)| c.owner.as_deref() == Some(person))
            .filter_map(|(c, _)| {
                let d = Definition::decoded(&c.url)?;
                Some(json!({
                    "name": c.name,
                    "title": d.title,
                    "description": d.description,
                    "base_url": d.base_url,
                    "tools": d.tools.len(),
                    "needs_credential": d.needs_credential(),
                }))
            })
            .collect()
    }

    /// Promote `d` into an org-wide connector (`owner: None`, `custom-<slug>`).
    /// Never copies any personal token: the org sets its own credential or
    /// grants it to a shared project.
    pub(crate) async fn publish_generated_to_org(&self, actor: &str, d: &Definition, access_groups: Vec<String>) -> Result<Connector, (StatusCode, String)> {
        d.check(self.cfg.web.allow_private_networks).map_err(|why| (StatusCode::BAD_REQUEST, format!("That connector cannot be published: {why}.")))?;
        let taken = |n: &str| self.all_connectors().iter().any(|(c, _)| c.name == n) || crate::tools::builtin_apps().contains(&n) || n.starts_with(crate::desktop::APP_PREFIX);
        let name = org_connector_name(&d.title, taken);
        let c = connector_of_scoped(None, name, d, access_groups).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))?;
        self.emit(actor, Ev::ConnectorAdded { connector: c.clone() }).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))?;
        Ok(c)
    }
}

/// Share the caller's personal generated connector into a shared project they
/// own (`POST /v1/connectors/{name}/share` with `{ "workspace": "<id>" }`).
pub(super) async fn share_to_project(State(k): State<Arc<Kernel>>, Caller(p): Caller, Path(name): Path<String>, Json(b): Json<Value>) -> Response {
    if !k.authority(&p).await.administers() {
        return err(StatusCode::FORBIDDEN, "only a server admin can publish a custom connector to a shared project");
    }
    let Some(personal) = k.generated_of(&p.id, &name) else {
        return err(StatusCode::NOT_FOUND, "no such connector of yours");
    };
    let Some(d) = Definition::decoded(&personal.url) else {
        return err(StatusCode::BAD_REQUEST, "this connector's definition cannot be read");
    };
    let ws = b["workspace"].as_str().map(str::trim).unwrap_or_default().to_string();
    if ws.is_empty() {
        return err(StatusCode::BAD_REQUEST, "name the shared project");
    }
    let is_owner = k.read(|s| s.shared.role(&ws, &p.id) == Some(crate::shared::Role::Owner));
    if !is_owner {
        return err(StatusCode::FORBIDDEN, "only an owner of that shared project can add a connector to it");
    }
    let actor = format!("person:{}", p.id);
    // Reuse an already-published org connector with the identical encoded definition if accessible.
    let existing = k.all_connectors().into_iter().find(|(c, _)| c.owner.is_none() && c.url == personal.url && crate::policy::may_use_app(&p, c)).map(|(c, _)| c);
    let org = match existing {
        Some(c) => c,
        None => match k.publish_generated_to_org(&actor, &d, vec![]).await {
            Ok(c) => c,
            Err((st, msg)) => return err(st, msg),
        },
    };
    let roles = vec![crate::shared::Role::Owner, crate::shared::Role::Member];
    if let Err(e) = k.emit(&actor, Ev::Shared(crate::shared::Change::Connector { workspace: ws.clone(), app: org.name.clone(), roles })).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"));
    }
    Json(json!({
        "connector": org.name,
        "workspace": ws,
        "needs_credential": org.credential.is_some(),
    }))
    .into_response()
}
