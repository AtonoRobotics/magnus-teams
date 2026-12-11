//! HTTP routes for per-person hybrid memory search and personal entity graph.

use crate::api::internal;
use crate::api_error::ApiResult;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}

async fn search_memory(State(k): State<Arc<Kernel>>, Caller(p): Caller, Query(params): Query<SearchQuery>) -> ApiResult {
    match k.hybrid_memory_hits(&p.id, &params.q).await {
        Ok(hits) => {
            let facts: Vec<_> = hits.into_iter().map(|m| m.wire()).collect();
            Ok(Json(json!({ "memory": facts })).into_response())
        }
        Err(e) => Ok(internal(e)),
    }
}

async fn memory_graph(State(k): State<Arc<Kernel>>, Caller(p): Caller) -> ApiResult {
    let live_seqs: Vec<i64> = k.read(|s| s.current_memory(&p.id).into_iter().map(|m| m.seq).collect());
    match k.recall.person_graph(&p.id, &live_seqs).await {
        Ok(graph) => Ok(Json(graph).into_response()),
        Err(e) => Ok(internal(e)),
    }
}

/// Router exposing `/v1/memory/search` and `/v1/memory/graph` for the signed-in caller.
pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/memory/search", get(search_memory)).route("/v1/memory/graph", get(memory_graph))
}
