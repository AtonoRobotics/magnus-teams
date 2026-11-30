//! The onboarding's API, each answer the signed-in person's own:
//!
//! - `GET /v1/onboarding`: their welcome conversation and where discovery stands;
//! - `POST /v1/onboarding/start`: Finish setup, which opens the welcome if it
//!   is not open yet, and answers as `GET` does at once;
//! - `GET /v1/memory/noticed`: what Magnus noticed, still open, newest first;
//! - `POST /v1/memory/noticed/{id}/keep`: a fact becomes a memory fact of
//!   theirs (`{text}`: in the words they edited it to), a schedule their
//!   preferences (`{prefs}`: as they edited it);
//! - `POST /v1/memory/noticed/{id}/wrong`: it is not proposed again from the same sources;
//! - `GET`, `PUT /v1/onboarding/about`: their About you answers (`about.rs`);
//! - `GET`, `PUT /v1/onboarding/company`: the company's context, which only
//!   an owner or admin changes, as an admin change (`company.rs`).

use super::about::{AboutChange, AboutYou};
use super::company::{Company, CompanyChange};
use super::noticed::Refused;
use super::{discovery, welcome_thread, NoticedFact, NoticedList, OnboardingState};
use crate::api::{err, internal};
use crate::extract::Caller;
use crate::kernel::Kernel;
use crate::recall::MemoryFact;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

type K = State<Arc<Kernel>>;

/// `POST /v1/memory/noticed/{id}/keep`: the fact it became, or the
/// preferences a kept schedule wrote.
#[derive(Serialize)]
pub struct Kept {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fact: Option<MemoryFact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefs: Option<Value>,
}

/// `POST /v1/memory/noticed/{id}/wrong`: nothing more to say.
#[derive(Serialize)]
pub struct Wrong {}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/onboarding", get(onboarding))
        .route("/v1/onboarding/start", post(start))
        .route("/v1/memory/noticed", get(noticed))
        .route("/v1/memory/noticed/{id}/keep", post(keep))
        .route("/v1/memory/noticed/{id}/wrong", post(wrong))
        .route("/v1/onboarding/about", get(about).put(set_about))
        .route("/v1/onboarding/company", get(company).put(set_company))
}

async fn onboarding(State(k): K, Caller(p): Caller) -> Json<OnboardingState> {
    Json(state(&k, &p.id).await)
}

/// Opened in the background: the thread comes through the `onboarding`
/// domain of the event stream when it is there.
async fn start(State(k): K, Caller(p): Caller) -> Json<OnboardingState> {
    k.open_welcome_on_request(&p.id);
    Json(state(&k, &p.id).await)
}

async fn state(k: &Kernel, person: &str) -> OnboardingState {
    let reads = k.reads_work(person);
    let company_due = k.company_due(person).await;
    k.read(|s| OnboardingState { welcome_thread: welcome_thread(s, person), discovery: discovery(s, person, reads), company_due })
}

async fn noticed(State(k): K, Caller(p): Caller) -> Json<NoticedList> {
    let mut open: Vec<NoticedFact> = k.read(|s| s.onboarding.noticed_of(&p.id).filter(|n| n.answer.is_none()).map(NoticedFact::from).collect());
    open.reverse();
    Json(NoticedList { noticed: open })
}

fn refused(r: Refused) -> Response {
    match r {
        Refused::NotFound => err(StatusCode::NOT_FOUND, "no such noticed fact"),
        Refused::Answered => err(StatusCode::CONFLICT, "this was already kept or said to be wrong"),
        Refused::Invalid(why) => err(StatusCode::BAD_REQUEST, why),
    }
}

/// Keep, with `{}`, `{text}` or `{prefs}`: a schedule is kept by its kind,
/// whatever was sent.
async fn keep(State(k): K, Caller(p): Caller, Path(id): Path<String>, body: Bytes) -> Response {
    let b: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap_or(Value::Null) };
    let schedule = k.read(|s| s.onboarding.noticed(&id).is_some_and(|n| n.prefs.is_some()));
    if schedule {
        return match k.keep_schedule(&p.id, &id, b.get("prefs").filter(|v| !v.is_null())).await {
            Ok(Ok(prefs)) => Json(Kept { fact: None, prefs: Some(prefs) }).into_response(),
            Ok(Err(r)) => refused(r),
            Err(e) => internal(e),
        };
    }
    match k.keep_noticed(&p.id, &id, b["text"].as_str()).await {
        Ok(Ok(fact)) => Json(Kept { fact: Some(fact), prefs: None }).into_response(),
        Ok(Err(r)) => refused(r),
        Err(e) => internal(e),
    }
}

async fn wrong(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    match k.wrong_noticed(&p.id, &id).await {
        Ok(Ok(())) => Json(Wrong {}).into_response(),
        Ok(Err(r)) => refused(r),
        Err(e) => internal(e),
    }
}

async fn about(State(k): K, Caller(p): Caller) -> Response {
    match k.about_you(&p.id).await {
        Ok(a) => Json::<AboutYou>(a).into_response(),
        Err(e) => internal(e),
    }
}

async fn set_about(State(k): K, Caller(p): Caller, Json(b): Json<Value>) -> Response {
    let change: AboutChange = match serde_json::from_value(b) {
        Ok(c) => c,
        Err(e) => return err(StatusCode::BAD_REQUEST, format!("About you holds the wrong shape: {e}")),
    };
    match k.set_about_you(&p.id, change).await {
        Ok(Ok(a)) => Json(a).into_response(),
        Ok(Err(why)) => err(StatusCode::BAD_REQUEST, why),
        Err(e) => internal(e),
    }
}

/// Everyone may read what enters their runs; `sales` follows `sales_visibility`.
async fn company(State(k): K, Caller(p): Caller) -> Response {
    match k.company_for(&p.id).await {
        Ok(c) => Json::<Company>(c).into_response(),
        Err(e) => internal(e),
    }
}

async fn set_company(State(k): K, Caller(p): Caller, Json(b): Json<Value>) -> Response {
    if !k.administers(&p.id).await {
        return err(StatusCode::FORBIDDEN, "only an owner or admin changes the company's context");
    }
    let change: CompanyChange = match serde_json::from_value(b) {
        Ok(c) => c,
        Err(e) => return err(StatusCode::BAD_REQUEST, format!("the company's context holds the wrong shape: {e}")),
    };
    match k.set_company(&p.id, change).await {
        Ok(Ok(c)) => Json(c).into_response(),
        Ok(Err(why)) => err(StatusCode::BAD_REQUEST, why),
        Err(e) => internal(e),
    }
}
