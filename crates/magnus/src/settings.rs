//! What a person sets about themselves in Settings, and what the owner sets
//! about people: signed-in devices, roles, notifications and privacy
//! choices, and requests to delete their data.

use crate::api::{credential, err, internal, who};
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::extract::{Caller, Owner};
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

type K = State<Arc<Kernel>>;

/// A person's own choices and the defaults they start from: notified when
/// something needs them now and when the agent changes, not for what can
/// wait; problem reports leave the server only with consent.
/// Without a zone of their own, theirs is the server's (`cadence::zone_of`).
pub fn preferences(k: &Kernel, person: &str) -> Value {
    let mut p = json!({ "notify_blocking": true, "notify_batched": false, "notify_agent_changes": true, "feedback_consent": false, "timezone": k.cfg.server_zone, "working_hours": { "start": "09:00", "end": "17:00" }, "quiet_hours": { "start": "22:00", "end": "07:00" }, "review_every_minutes": k.cfg.proactive.review_every_minutes, "interruptions_per_day": k.cfg.proactive.interruptions_per_day, "morning_brief_channel": "none", "scheduling": null, "voice": crate::voice::DEFAULT_VOICE, "voice_speed": crate::voice::NORMAL_SPEED });
    if let Some(set) = k.read(|s| s.identity.preferences_of(person).cloned()) {
        for (key, v) in set.as_object().into_iter().flatten() {
            p[key] = v.clone();
        }
    }
    p
}

/// Whether a setting that is not a yes or no holds what its user can use:
/// the proactive loop's (#237), and the voice Magnus speaks in and its pace.
fn shape_ok(key: &str, v: &Value) -> bool {
    let hhmm = |s: &str| s.split_once(':').is_some_and(|(h, m)| h.parse::<u32>().is_ok_and(|h| h < 24) && m.parse::<u32>().is_ok_and(|m| m < 60));
    match key {
        "timezone" => v.as_str().is_some_and(|z| z.parse::<chrono_tz::Tz>().is_ok()),
        "working_hours" | "quiet_hours" => ["start", "end"].iter().all(|k| v.get(k).and_then(Value::as_str).is_some_and(hhmm)),
        "review_every_minutes" | "interruptions_per_day" => v.as_u64().is_some_and(|n| n > 0),
        "morning_brief_channel" => v.as_str().is_some_and(|c| crate::morning_brief::CHOICES.contains(&c)),
        "voice" => v.as_str().is_some_and(crate::voice::known),
        "voice_speed" => v.as_f64().is_some_and(crate::voice::speed_ok),
        _ => false,
    }
}

/// The days the owner has to act on a request to delete a person's data
/// (GDPR Art. 12(3): one month).
pub const DELETION_DAYS: i64 = 30;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/sessions", get(sessions))
        .route("/v1/sessions/{id}", delete(end_session))
        .route("/v1/people", get(people))
        .route("/v1/people/{id}/roles", put(set_roles))
        .route("/v1/people/{id}/data/{what}", get(person_data))
        .route("/v1/data-access", get(get_data_access).put(put_data_access))
        .route("/v1/people/{id}/account", delete(clear_account))
        .route("/v1/preferences", get(get_preferences).put(put_preferences))
        .route("/v1/voices", get(voices))
        .route("/v1/deletion-requests", get(deletion_requests).post(request_deletion))
        .route("/v1/account/export", get(export_own_data))
        .route("/v1/account", delete(delete_own_account))
}

/// The devices signed in as the person, newest first.
async fn sessions(State(k): K, Caller(p): Caller, h: HeaderMap) -> ApiResult {
    let token = credential(&h).unwrap_or_default();
    let list: Vec<Value> = k
        .accounts
        .sessions_of(&p.id, token)
        .await
        .into_iter()
        .map(|(s, current)| json!({ "id": s.id, "client": s.client, "created": s.created, "expires": s.expires, "current": current }))
        .collect();
    Ok(Json(json!({ "sessions": list })).into_response())
}

/// Sign one of the person's devices out.
async fn end_session(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    Ok(match k.accounts.end(&p.id, &id).await {
        Ok(Some(s)) => match k.emit(&format!("person:{}", p.id), Ev::SignedOut { person: p.id.clone(), session: s.id }).await {
            Ok(_) => StatusCode::NO_CONTENT.into_response(),
            Err(e) => internal(e),
        },
        Ok(None) => err(StatusCode::NOT_FOUND, "no such session"),
        Err(e) => internal(e),
    })
}

/// Everyone on the server with their rights and where the rights come from.
async fn people(State(k): K, _: Owner) -> ApiResult {
    let list: Vec<Value> = k
        .cfg
        .people
        .iter()
        .filter_map(|c| {
            let p = k.person(&c.id)?;
            let from = k.read(|s| {
                if s.identity.provider_set_roles(&c.id) {
                    "provider"
                } else if s.identity.roles_set(&c.id).is_some() {
                    "settings"
                } else {
                    "config"
                }
            });
            let bound = k.read(|s| s.identity.subject(&c.id).is_some());
            Some(json!({ "id": p.id, "name": p.name, "groups": p.groups, "roles": p.roles, "roles_from": from, "account_bound": bound }))
        })
        .collect();
    Ok(Json(json!({ "people": list })).into_response())
}

/// The owner sets a person's roles. Roles the identity provider names win,
/// so those cannot be set here; and someone must stay owner.
async fn set_roles(State(k): K, Owner(me): Owner, Path(id): Path<String>, Json(b): Json<Value>) -> ApiResult {
    let Some(roles) = b["roles"].as_array().map(|a| a.iter().filter_map(|r| r.as_str()).map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect::<Vec<_>>()) else {
        return refuse(StatusCode::BAD_REQUEST, "roles must be a list of role names");
    };
    if k.cfg.person(&id).is_none() {
        return refuse(StatusCode::NOT_FOUND, "no such person");
    }
    // Checked and recorded under the account lock: two owners taking the
    // role from each other at once must leave one enabled.
    Ok(match k.set_roles_of(&format!("person:{}", me.id), &id, roles).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err((code, "provider", _)) => err(code, "the identity provider names this person's roles; change them there"),
        Err((code, "last_owner", _)) => err(code, "someone must keep the owner role"),
        Err((code, _, m)) => err(code, m),
    })
}

/// Whether people's data is private from the admin: always, now (the
/// owner, 2026-11-11, replacing ruling 14, which let the owner choose). The
/// switch's past events still replay (`Ev::DataAccessSet`), and nothing
/// reads them.
async fn get_data_access(_: Caller) -> ApiResult {
    Ok(Json(json!({ "private": true, "fixed": true })).into_response())
}

async fn put_data_access(_: Owner, Json(b): Json<Value>) -> ApiResult {
    Ok(match b["private"].as_bool() {
        Some(true) => StatusCode::NO_CONTENT.into_response(),
        Some(false) => err(StatusCode::CONFLICT, crate::person_admin::NOT_THE_ADMINS),
        None => err(StatusCode::BAD_REQUEST, "private is true or false"),
    })
}

/// The owner lets a person's account at the identity provider change: the
/// person is no longer bound to the account that first signed in as them,
/// and the next account to sign in as them becomes theirs (for an account
/// made again, or a person moved to a new one).
async fn clear_account(State(k): K, Owner(me): Owner, Path(id): Path<String>) -> ApiResult {
    if k.cfg.person(&id).is_none() {
        return refuse(StatusCode::NOT_FOUND, "no such person");
    }
    let _decide = k.decide.lock(&format!("subject:{id}")).await;
    if !k.read(|s| s.identity.subject(&id).is_some()) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    // Whoever signs in as them next gets everything of theirs: they are told.
    let said = format!("{} let a new sign-in become your account", me.name);
    let told = k.notice_to(None, None, id.clone(), said, json!({ "reason": "account_unbound", "by": me.id }));
    let actor = format!("person:{}", me.id);
    Ok(match k.emit_all(vec![(actor.as_str(), Ev::SubjectBound { person: id, subject: None }), ("kernel", told)]).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => internal(e),
    })
}

/// A person's own tasks, conversations, files or memory. Anyone else's is
/// refused, the owner's read included (`read_person_data`).
async fn person_data(State(k): K, Owner(me): Owner, Path((id, what)): Path<(String, String)>) -> ApiResult {
    let Some(target) = k.person(&id) else { return refuse(StatusCode::NOT_FOUND, "no such person") };
    Ok(match k.read_person_data(&format!("person:{}", me.id), &me.name, &target, &what, None).await {
        Ok(v) => Json(v).into_response(),
        Err((st, m)) => err(st, m),
    })
}

async fn get_preferences(State(k): K, h: HeaderMap) -> ApiResult {
    Ok(match who(&k, &h).await {
        Ok(p) => Json(preferences(&k, &p.id)).into_response(),
        Err(r) => *r,
    })
}

/// The voices and paces a person may choose for Magnus, and whether this server has
/// a voice at all (without one, the app speaks in its system's own).
async fn voices(State(k): K, _: Caller) -> ApiResult {
    use crate::voice::{DEFAULT_VOICE, FASTEST_SPEED, NORMAL_SPEED, SLOWEST_SPEED, VOICES};
    Ok(Json(json!({ "installed": k.cfg.voice.is_some(), "voices": VOICES, "default": DEFAULT_VOICE, "speeds": { "slowest": SLOWEST_SPEED, "fastest": FASTEST_SPEED, "normal": NORMAL_SPEED } }))
        .into_response())
}

/// Why `b` may not change the person's settings, if it may not: each must
/// be a known one, a yes or no where it is one or, for the others, what
/// uses it can use (`shape_ok`), and `scheduling` its typed value or null
/// (`scheduling.rs`).
pub(crate) fn check(k: &Kernel, person: &str, b: &Value) -> Result<(), String> {
    let known = preferences(k, person);
    let Some(set) = b.as_object().filter(|o| !o.is_empty()) else { return Err("give the settings to change".into()) };
    for (key, v) in set {
        if known.get(key).is_none() {
            return Err(format!("no setting {key}"));
        }
        if key == "scheduling" {
            if !v.is_null() {
                crate::scheduling::Scheduling::parse(v)?;
            }
            continue;
        }
        let fits = if known[key].is_boolean() { v.is_boolean() } else { shape_ok(key, v) };
        if !fits {
            return Err(format!("{key} holds the wrong shape"));
        }
    }
    Ok(())
}

/// Change some of the person's own settings (`check`).
async fn put_preferences(State(k): K, Caller(p): Caller, Json(b): Json<Value>) -> ApiResult {
    if let Err(why) = check(&k, &p.id, &b) {
        return refuse(StatusCode::BAD_REQUEST, why);
    }
    Ok(match k.emit(&format!("person:{}", p.id), Ev::PreferencesSet { person: p.id.clone(), prefs: b }).await {
        Ok(_) => Json(preferences(&k, &p.id)).into_response(),
        Err(e) => internal(e),
    })
}

/// A person asks the owner to delete their data. The request is an inbox
/// item for the owner, with the date it must be acted on by.
async fn request_deletion(State(k): K, Caller(p): Caller, Json(b): Json<Value>) -> ApiResult {
    let what = b["what"].as_str().map(str::trim).filter(|w| !w.is_empty()).unwrap_or("all of my data");
    let due = chrono::Utc::now() + chrono::Duration::days(DELETION_DAYS);
    let id = crate::kernel::new_id("item");
    let ev = Ev::Item {
        id: id.clone(),
        item_kind: "deletion_request".into(),
        task: None,
        run: None,
        person: p.id.clone(),
        summary: format!("{} asks for their data to be deleted: {what}", p.name),
        details: json!({ "requested_by": p.id, "what": what, "due": due }),
    };
    Ok(match k.emit(&format!("person:{}", p.id), ev).await {
        Ok(_) => (StatusCode::CREATED, Json(json!({ "id": id, "due": due }))).into_response(),
        Err(e) => internal(e),
    })
}

/// The person's own deletion requests and what became of them; the owner
/// sees everyone's.
async fn deletion_requests(State(k): K, Caller(p): Caller) -> ApiResult {
    let list: Vec<Value> = k.read(|s| {
        let mut v: Vec<&crate::state::Item> =
            s.inbox.items().values().filter(|i| i.kind == "deletion_request" && (i.person == p.id || crate::people::rights(&p).decides_deletion_requests())).collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        v.into_iter()
            .map(|i| {
                json!({ "id": i.id, "person": i.person, "what": i.details["what"], "due": i.details["due"], "created_at": i.created_at,
                    "decision": i.resolution.as_ref().map(|r| r.0.clone()), "note": i.resolution.as_ref().and_then(|r| r.2.clone()) })
            })
            .collect()
    });
    Ok(Json(json!({ "requests": list })).into_response())
}

/// Self-service data export: all of the signed-in person's own preferences,
/// tasks, conversations, files metadata and memory entries in one JSON bundle.
async fn export_own_data(State(k): K, Caller(p): Caller) -> ApiResult {
    let actor = format!("person:{}", p.id);
    let mut bundle = json!({
        "person": p.id,
        "name": p.name,
        "exported_at": chrono::Utc::now(),
        "preferences": preferences(&k, &p.id),
    });
    for what in crate::person_admin::KINDS {
        match k.read_person_data(&actor, &p.name, &p, what, None).await {
            Ok(v) => bundle[what] = v[what].clone(),
            Err((st, m)) => return Ok(err(st, m)),
        }
    }
    Ok(Json(bundle).into_response())
}

/// Self-service immediate account and data erasure (`DELETE /v1/account` with
/// `{"confirm": "DELETE"}`). Refuses the last owner of the server so the
/// server is never left ownerless.
async fn delete_own_account(State(k): K, Caller(p): Caller, Json(b): Json<Value>) -> ApiResult {
    if b["confirm"].as_str().map(str::trim) != Some("DELETE") {
        return refuse(StatusCode::BAD_REQUEST, "Type DELETE to confirm erasing your account and data.");
    }
    // One removal: refused with nothing erased when it would leave the
    // server without an enabled owner or admin, else everything goes,
    // their account with it (decision `2026-11-23-one-reader-for-server-roles.md`).
    let actor = format!("person:{}", p.id);
    match k.remove_account(&actor, &p.id, crate::account_removal::SharedWork::Delete).await {
        Ok(v) => {
            let mut summary = v["erased"].clone();
            summary["deleted"] = json!(true);
            Ok(Json(summary).into_response())
        }
        Err((code, "last_owner", _)) => refuse(code, "You are the last owner of this server: make someone else an owner first."),
        Err((code, "last_admin", _)) => refuse(code, "You are the last admin of this server: make someone else an admin first."),
        Err((code, _, m)) => Ok(err(code, m)),
    }
}

#[cfg(test)]
mod tests {
    use crate::events::Ev;
    use serde_json::json;

    /// The next sign-in as mo becomes mo, everything of theirs with it: mo
    /// is told the owner opened that door.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_person_is_told_when_their_account_is_unbound() {
        let s = crate::admin_app::tests::server_with("", |_| axum::Router::new()).await;
        s.k.emit("person:mo", Ev::SubjectBound { person: "mo".into(), subject: Some("idp-mo".into()) }).await.unwrap();
        let sam = s.token("sam").await;
        assert_eq!(s.post(&sam, "/v1/admin/step-up", json!({ "password": "a-long-admin-password" })).await.0, 200);
        let (st, v) = s.call(&sam, reqwest::Method::DELETE, "/v1/people/mo/account", None).await;
        assert_eq!(st, 204, "{v}");
        let told = s.k.read(|st| st.inbox.items().values().any(|i| i.person == "mo" && i.kind == "notice" && i.details["reason"] == "account_unbound"));
        assert!(told, "mo was not told their account was unbound");
        s.done().await;
    }

    /// Settings shows a person who named no zone the one their schedules
    /// and quiet hours follow: the server's, by name, not UTC.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_person_without_a_zone_is_shown_the_servers() {
        let s = crate::admin_app::tests::server_with("", |_| axum::Router::new()).await;
        assert!(s.k.cfg.server_zone.parse::<chrono_tz::Tz>().is_ok(), "{} is not a zone", s.k.cfg.server_zone);
        assert_eq!(super::preferences(&s.k, "mo")["timezone"], s.k.cfg.server_zone.as_str());
        assert_eq!(s.k.read(|st| st.identity.zone("mo")).name(&s.k.cfg.server_zone), s.k.cfg.server_zone);
        s.k.emit("person:mo", Ev::PreferencesSet { person: "mo".into(), prefs: json!({ "timezone": "Asia/Tokyo" }) }).await.unwrap();
        assert_eq!(super::preferences(&s.k, "mo")["timezone"], "Asia/Tokyo");
        assert_eq!(s.k.read(|st| st.identity.zone("mo")).name(&s.k.cfg.server_zone), "Asia/Tokyo");
        s.done().await;
    }
}
