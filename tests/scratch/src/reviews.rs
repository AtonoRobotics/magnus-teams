//! A person's proactive reviews, as the tests wait on them. The task list
//! leaves reviews out (decisions/2026-11-28-lists-carry-what-the-app-shows.md):
//! the log keeps each one's `review_woken`, and `/v1/tasks/{id}` still shows
//! one by its id.

use magnus_invariants::server::TestServer;
use serde_json::Value;

/// The person's reviews, oldest first, each as `/v1/tasks/{id}` shows it.
pub async fn reviews(app: &TestServer, person: &str) -> Vec<Value> {
    let rows = app
        .db
        .admin()
        .await
        .query("SELECT body->>'task' FROM public.events WHERE kind = 'review_woken' AND body->>'person' = $1 ORDER BY seq", &[&person])
        .await
        .unwrap_or_else(|e| panic!("reading the log for {person}'s reviews: {e}"));
    let api = app.api(person);
    let mut out = vec![];
    for r in rows {
        let id: String = r.get(0);
        out.push(api.task(&id).await);
    }
    out
}

/// Whether the person has had a review and every one has ended.
pub async fn reviews_ended(app: &TestServer, person: &str) -> bool {
    let all = reviews(app, person).await;
    !all.is_empty() && all.iter().all(|t| t["status"] == "completed" || t["status"] == "failed")
}
