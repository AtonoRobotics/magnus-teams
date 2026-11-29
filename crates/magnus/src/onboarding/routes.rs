//! The onboarding's API, each answer the signed-in person's own:
//!
//! - `GET /v1/onboarding`: their welcome conversation and where discovery stands;
//! - `POST /v1/onboarding/start`: Finish setup, which opens the welcome if it
//!   is not open yet, and answers as `GET` does at once;
//! - `GET /v1/memory/noticed`: what Magnus noticed, still open, newest first;
//! - `POST /v1/memory/noticed/{id}/keep`: it becomes a memory fact of theirs;
//! - `POST /v1/memory/noticed/{id}/wrong`: it is not proposed again from the same sources.

use super::noticed::Refused;
use super::{discovery, welcome_thread, NoticedFact, NoticedList, OnboardingState};
use crate::api::{err, internal};
use crate::extract::Caller;
use crate::kernel::Kernel;
use crate::recall::MemoryFact;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;
use std::sync::Arc;

type K = State<Arc<Kernel>>;

/// `POST /v1/memory/noticed/{id}/keep`: the fact it became.
#[derive(Serialize)]
pub struct Kept {
    pub fact: MemoryFact,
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
}

async fn onboarding(State(k): K, Caller(p): Caller) -> Json<OnboardingState> {
    Json(state(&k, &p.id))
}

/// Opened in the background: the thread comes through the `onboarding`
/// domain of the event stream when it is there.
async fn start(State(k): K, Caller(p): Caller) -> Json<OnboardingState> {
    k.open_welcome_on_request(&p.id);
    Json(state(&k, &p.id))
}

fn state(k: &Kernel, person: &str) -> OnboardingState {
    let reads = k.reads_mail(person);
    k.read(|s| OnboardingState { welcome_thread: welcome_thread(s, person), discovery: discovery(s, person, reads) })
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
    }
}

async fn keep(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    match k.keep_noticed(&p.id, &id).await {
        Ok(Ok(fact)) => Json(Kept { fact }).into_response(),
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
