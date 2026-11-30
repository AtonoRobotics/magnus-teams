//! Connectors in the Admin section (spec rev 141, Connectors): "Which
//! connectors people may connect, which are connected for the whole
//! workspace, and who has connected what." Turning a connector off or
//! limiting it to groups is the console's control route; so are adding,
//! removing and the organisation's credential for one. Suspending one at
//! once is the kill switch's connector level, in the Admin top bar.

use super::mount::{audited, body_json, control, pass, seg, Audit};
use super::Admin;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Extension, Json, Router};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) fn routes() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/admin/connectors", get(list).post(pass(Some("connector_added"))))
        .route("/v1/admin/connectors/publish", post(publish_definition))
        .route("/v1/admin/connectors/{name}", patch(pass(Some("connector_updated"))).delete(pass(Some("connector_removed"))))
        .route("/v1/admin/connectors/{name}/publish", post(publish_named))
        .route("/v1/admin/connectors/{name}/credential", put(set_credential).delete(revoke_credential))
}

/// Each person who connected `app`, from their own sign-in in the vault
/// (`connector_<app>__<person>`) and from the connect screens they accepted.
pub fn connected(vault: &[String], consents: &BTreeMap<String, BTreeSet<String>>, app: &str) -> Vec<String> {
    use crate::connectors::SignInOwner;
    // A workspace's own sign-in is shown with its workspace, not as a person.
    let mut people: BTreeSet<String> = vault
        .iter()
        .filter_map(|n| match SignInOwner::of_name(n, app) {
            Some(SignInOwner::Person(p)) => Some(p),
            _ => None,
        })
        .collect();
    people.extend(consents.get(app).into_iter().flatten().cloned());
    people.into_iter().collect()
}

/// Every connector with who connected it and the workspaces it is granted
/// to, for the roles each grant names, plus the signed-in admin's own
/// personal custom connectors eligible for org publishing.
async fn list(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>) -> Response {
    let r = control(&k, &a, Method::GET, "/v1/admin/connectors", None).await;
    if !r.status().is_success() {
        return r;
    }
    let mut v = body_json(r).await;
    let vault = k.vault.names().unwrap_or_default();
    let (consents, grants) = k.read(|s| {
        let grants: Vec<(String, String, String, Vec<crate::shared::Role>)> = s
            .shared
            .all()
            .flat_map(|w| w.connectors.iter().filter(|(_, r)| !r.is_empty()).map(|(app, r)| (app.clone(), w.id.clone(), w.name.clone(), r.clone())).collect::<Vec<_>>())
            .collect();
        (s.tools.consents.clone(), grants)
    });
    if let Some(list) = v["connectors"].as_array_mut() {
        for c in list {
            let name = c["name"].as_str().unwrap_or_default().to_string();
            let people: Vec<Value> = connected(&vault, &consents, &name)
                .into_iter()
                .map(|p| json!({ "id": p.clone(), "name": k.person(&p).map(|x| x.name).filter(|n| !n.is_empty()).unwrap_or(p) }))
                .collect();
            c["connected_by"] = json!(people);
            let signed_in = |ws: &str| vault.contains(&crate::connectors::connection_name(&name, &crate::shared::sign_in::owner_key(ws)));
            c["workspaces"] =
                json!(grants.iter().filter(|g| g.0 == name).map(|g| json!({ "id": g.1, "name": g.2, "roles": g.3, "signed_in": signed_in(&g.1) })).collect::<Vec<_>>());
        }
    }
    v["own_generated"] = json!(k.own_generated_summaries(&a.person.id));
    Json(v).into_response()
}

fn groups_from(b: &Value) -> Vec<String> {
    b["access_groups"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(str::trim)).filter(|s| !s.is_empty()).map(String::from).collect()
}

async fn publish_named(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>, Path(name): Path<String>, Json(b): Json<Value>) -> Response {
    let Some(c) = k.generated_of(&a.person.id, &name) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "no such custom connector of yours" }))).into_response();
    };
    let Some(d) = crate::generated::Definition::decoded(&c.url) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "this connector's definition cannot be read" }))).into_response();
    };
    let groups = groups_from(&b);
    let audit = Audit {
        action: "connector_published".into(),
        target: Some(format!("connectors/{name}")),
        after: Some(json!({ "title": d.title, "access_groups": groups })),
        ..Default::default()
    };
    let k2 = k.clone();
    let actor = a.actor();
    audited(&k, &a, audit, async move {
        match k2.publish_generated_to_org(&actor, &d, groups).await {
            Ok(org) => (StatusCode::CREATED, Json(json!({ "name": org.name, "title": org.title, "needs_credential": org.credential.is_some() }))).into_response(),
            Err((st, msg)) => (st, Json(json!({ "error": msg }))).into_response(),
        }
    })
    .await
}

async fn publish_definition(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>, Json(b): Json<Value>) -> Response {
    let d: crate::generated::Definition = match serde_json::from_value(b["definition"].clone()) {
        Ok(d) => d,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("invalid connector definition: {e}") }))).into_response(),
    };
    let groups = groups_from(&b);
    let audit =
        Audit { action: "connector_published".into(), target: Some("connectors".into()), after: Some(json!({ "title": d.title, "access_groups": groups })), ..Default::default() };
    let k2 = k.clone();
    let actor = a.actor();
    audited(&k, &a, audit, async move {
        match k2.publish_generated_to_org(&actor, &d, groups).await {
            Ok(org) => (StatusCode::CREATED, Json(json!({ "name": org.name, "title": org.title, "needs_credential": org.credential.is_some() }))).into_response(),
            Err((st, msg)) => (st, Json(json!({ "error": msg }))).into_response(),
        }
    })
    .await
}

/// The organisation's credential for an app: in, never out, and never in
/// the audit.
async fn set_credential(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>, Path(name): Path<String>, Json(b): Json<Value>) -> Response {
    let audit = Audit { action: "connector_credential_set".into(), target: Some(format!("connectors/{name}")), ..Default::default() };
    audited(&k, &a, audit, control(&k, &a, Method::PUT, &format!("/v1/admin/connectors/{}/credential", seg(&name)), Some(json!({ "value": b["value"] })))).await
}

async fn revoke_credential(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>, Path(name): Path<String>) -> Response {
    let audit = Audit { action: "connector_credential_revoked".into(), target: Some(format!("connectors/{name}")), ..Default::default() };
    audited(&k, &a, audit, control(&k, &a, Method::DELETE, &format!("/v1/admin/connectors/{}/credential", seg(&name)), None)).await
}

#[cfg(test)]
mod tests {
    use crate::admin_app::guard::mark;
    use crate::admin_app::tests::server;
    use crate::events::Ev;
    use axum::Router;
    use chrono::Utc;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn who_connected_comes_from_their_sign_ins_and_connect_screens() {
        let vault = vec![format!("{}__ann", crate::connectors::credential_name("gmail")), format!("{}__bo", crate::connectors::credential_name("gmail_x")), "other".into()];
        let consents = [("gmail".to_string(), ["cy".to_string()].into_iter().collect())].into_iter().collect();
        assert_eq!(super::connected(&vault, &consents, "gmail"), vec!["ann".to_string(), "cy".to_string()]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn admin_publishes_own_custom_connector_without_copying_token_or_touching_others() {
        let s = server(|_| Router::new()).await;
        let def = crate::generated::Definition {
            title: "ERP Sync".into(),
            description: "Sync orders".into(),
            base_url: "https://erp.example.com/v1".into(),
            token: true,
            auth: None,
            tools: vec![crate::generated::DefinedTool {
                name: "list_orders".into(),
                description: "List orders".into(),
                method: "GET".into(),
                path: "/orders".into(),
                input_schema: json!({ "type": "object" }),
                risk: None,
            }],
            read_back: BTreeMap::new(),
        };
        let encoded = def.encoded().unwrap();
        let make_personal = |who: &str, name: &str| {
            let mut c = crate::catalog::connector(&crate::catalog::manifests()[0]);
            c.name = name.into();
            c.owner = Some(who.into());
            c.title = Some("ERP Sync".into());
            c.url = encoded.clone();
            c.auth = None;
            c.registration = None;
            c.credential = Some(crate::connectors::credential_name(name));
            c
        };
        let sam_own = make_personal("sam", "erp-sync-sam12345");
        let mo_own = make_personal("mo", "erp-sync-mo678901");
        s.k.emit("person:sam", Ev::ConnectorAdded { connector: sam_own.clone() }).await.unwrap();
        s.k.emit("person:mo", Ev::ConnectorAdded { connector: mo_own.clone() }).await.unwrap();
        s.k.vault.put("connector_erp-sync-sam12345", "sam-personal-secret").unwrap();
        s.k.vault.put("connector_erp-sync-mo678901", "mo-personal-secret").unwrap();

        let sam = s.token("sam").await;
        mark(&sam, Utc::now());

        let (st, listed) = s.get(&sam, "/v1/admin/connectors").await;
        assert_eq!(st, 200);
        let own = listed["own_generated"].as_array().unwrap();
        assert_eq!(own.len(), 1, "only sam's own generated connector should appear: {own:?}");
        assert_eq!(own[0]["name"], "erp-sync-sam12345");

        // Cannot publish mo's personal connector.
        let (st, _) = s.post(&sam, "/v1/admin/connectors/erp-sync-mo678901/publish", json!({})).await;
        assert_eq!(st, 404);

        // Publishing sam's own creates `custom-erp-sync` without copying sam's personal secret.
        let (st, pub_res) = s.post(&sam, "/v1/admin/connectors/erp-sync-sam12345/publish", json!({ "access_groups": ["finance"] })).await;
        assert_eq!(st, 201, "{pub_res}");
        assert_eq!(pub_res["name"], "custom-erp-sync");
        assert_eq!(pub_res["needs_credential"], true);
        assert!(s.k.vault.get("connector_custom-erp-sync").unwrap().is_none(), "personal token must never be copied to org vault slot");
        assert!(!s.audited("connector_published").is_empty(), "connector_published audit missing");
        s.done().await;
    }
}
