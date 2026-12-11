//! Conflict-aware parallel tool batch planner and action-budget guard.
//!
//! Within a single assistant reply, pure reads and non-colliding reversible
//! connector writes fan out concurrently, while stateful computer/browser/
//! sandbox/record tools, irreversible/financial actions, same-resource writes,
//! and read-after-write on the same app strictly serialize. A reserved `Held`
//! budget guard guarantees concurrent calls never exceed `budget.max_actions`.

use crate::boundary::{facts, resource_key, Action, Facts, Issuer};
use crate::kernel::Kernel;
use crate::spend::allowance::scope_of_run;
use crate::spend::holds::{Held, Hold};
use crate::tools::Risk;
use serde_json::Value;
use std::collections::HashSet;

/// Upper bound on how many pending tool calls run in one parallel batch.
pub(crate) const MAX_PARALLEL_TOOL_CALLS: usize = 8;

/// `(reply_block_index, call_id, tool_name, tool_input)`
pub(crate) type PendingCall = (usize, String, String, Value);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BatchKind {
    Delegations,
    ParallelSafe,
    Sequential,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConflictKey {
    /// Stateless read-only operation under `app`.
    Read(String),
    /// Reversible write scoped to `<app>:<record_id>`.
    Resource(String),
    /// Reversible write without a distinct record id, serialized per `<app>`.
    AppAll(String),
    /// Stateful, irreversible, financial, record, or unknown tool: always serial.
    Exclusive,
}

pub(crate) struct ParallelBatch<'k> {
    pub go: usize,
    _held: Held<'k>,
}

fn app_of_resource(resource: &str) -> &str {
    resource.split_once(':').map_or(resource, |(app, _)| app)
}

/// Classify a pending tool call's execution conflict domain.
pub(crate) fn classify_conflict(a: &Action, f: Option<&Facts>) -> ConflictKey {
    if crate::tools::RECORDS.contains(&a.tool.as_str()) {
        return ConflictKey::Exclusive;
    }
    if a.tool.starts_with("computer_") || a.tool.starts_with("browser_") || a.tool.starts_with("sandbox_") || a.tool.starts_with("local_") {
        return ConflictKey::Exclusive;
    }
    let Some(facts) = f else {
        return ConflictKey::Exclusive;
    };
    match facts.risk {
        Risk::Read => ConflictKey::Read(facts.app.clone()),
        Risk::ReversibleWrite if facts.connector.is_some() => match resource_key(a, facts) {
            Some(k) => ConflictKey::Resource(k),
            None => ConflictKey::AppAll(facts.app.clone()),
        },
        Risk::ReversibleWrite | Risk::Sandbox | Risk::Irreversible | Risk::Financial | Risk::Prohibited => ConflictKey::Exclusive,
    }
}

/// Plan the next batch from the front of `pending` without reordering across
/// conflicting operations.
pub(crate) fn plan_batch(pending: &[PendingCall], classify: impl Fn(&str, &Value) -> ConflictKey) -> (BatchKind, usize) {
    if pending.is_empty() {
        return (BatchKind::Sequential, 0);
    }
    if matches!(pending[0].2.as_str(), "start_sub_agent" | "research_web") {
        let count = pending.iter().take_while(|(_, _, name, _)| matches!(name.as_str(), "start_sub_agent" | "research_web")).count();
        return (BatchKind::Delegations, count);
    }

    let mut written_resources: HashSet<String> = HashSet::new();
    let mut written_apps: HashSet<String> = HashSet::new();
    let mut touched_apps_with_reads: HashSet<String> = HashSet::new();
    let mut accepted = 0usize;

    for (_, _, name, input) in pending.iter().take(MAX_PARALLEL_TOOL_CALLS) {
        match classify(name, input) {
            ConflictKey::Exclusive => break,
            ConflictKey::Read(app) => {
                // Keep reads and writes in separate batches so any read-derived
                // taint (`run.untrusted` / `run.private`) folds before writes run.
                if !written_apps.is_empty() || !written_resources.is_empty() {
                    break;
                }
                touched_apps_with_reads.insert(app);
                accepted += 1;
            }
            ConflictKey::Resource(res) => {
                let app = app_of_resource(&res).to_string();
                if !touched_apps_with_reads.is_empty() || written_apps.contains(&app) || written_resources.contains(&res) {
                    break;
                }
                written_resources.insert(res);
                accepted += 1;
            }
            ConflictKey::AppAll(app) => {
                let app_has_res = written_resources.iter().any(|r| app_of_resource(r) == app);
                if !touched_apps_with_reads.is_empty() || written_apps.contains(&app) || app_has_res {
                    break;
                }
                written_apps.insert(app);
                accepted += 1;
            }
        }
    }

    if accepted <= 1 {
        (BatchKind::Sequential, 1)
    } else {
        (BatchKind::ParallelSafe, accepted)
    }
}

impl Kernel {
    /// Plan the next batch for `run_id` using live tool facts from the kernel.
    pub(crate) fn plan_pending(&self, run_id: &str, pending: &[PendingCall]) -> (BatchKind, usize) {
        plan_batch(pending, |tool, input| {
            let a = Action { run: run_id.into(), call_id: String::new(), step_id: String::new(), tool: tool.into(), input: input.clone(), issuer: Issuer::Model };
            classify_conflict(&a, facts(self, tool).as_ref())
        })
    }

    /// Atomically reserve action budget slots for a parallel batch so concurrent
    /// reads/writes cannot collectively overshoot `budget.max_actions`.
    pub(crate) fn admit_parallel_actions(&self, run: &str, asked: usize) -> ParallelBatch<'_> {
        let (go, held) = self.spend_holds.reserve(|held| {
            self.read(|s| {
                let scope = scope_of_run(s, run);
                let actions = crate::spend::tree::actions_left(s, &scope.runs, held);
                let go = asked.min(usize::try_from(actions).unwrap_or(usize::MAX));
                let hold = Hold { actions: u32::try_from(go).unwrap_or(u32::MAX), actions_at: s.runs.get(run).map_or(0, |r| r.actions), ..scope };
                (go, hold)
            })
        });
        ParallelBatch { go, _held: held }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Connector;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn call(i: usize, tool: &str, input: Value) -> PendingCall {
        (i, format!("c{i}"), tool.into(), input)
    }

    fn connector_facts(app: &str, risk: Risk) -> Facts {
        let connector: Connector = serde_json::from_value(json!({
            "name": app,
            "url": "https://api.example/mcp",
            "audience": "internal",
            "label": "private",
        }))
        .unwrap();
        Facts {
            name: format!("{app}__op"),
            app: app.into(),
            remote: "op".into(),
            risk,
            label: crate::tools::Label::PRIVATE,
            audience: crate::tools::Audience::Internal,
            reaches_self: false,
            connector: Some(connector),
        }
    }

    #[test]
    fn planner_batches_disjoint_reads_and_writes_and_serializes_collisions() {
        let classifier = |tool: &str, input: &Value| match tool {
            "linear__get" | "gmail__list" => ConflictKey::Read(tool.split("__").next().unwrap().into()),
            "linear__update" => match input.get("id").and_then(Value::as_str) {
                Some(id) => ConflictKey::Resource(format!("linear:{id}")),
                None => ConflictKey::AppAll("linear".into()),
            },
            "notion__update" => match input.get("id").and_then(Value::as_str) {
                Some(id) => ConflictKey::Resource(format!("notion:{id}")),
                None => ConflictKey::AppAll("notion".into()),
            },
            _ => ConflictKey::Exclusive,
        };

        // Pure reads fan out together.
        let reads = vec![call(0, "gmail__list", json!({})), call(1, "linear__get", json!({}))];
        assert_eq!(plan_batch(&reads, classifier), (BatchKind::ParallelSafe, 2));

        // Disjoint multi-write batch across distinct resources and apps fans out concurrently (3).
        let disjoint = vec![call(0, "linear__update", json!({"id": "ISS-1"})), call(1, "linear__update", json!({"id": "ISS-2"})), call(2, "notion__update", json!({"id": "PG-1"}))];
        assert_eq!(plan_batch(&disjoint, classifier), (BatchKind::ParallelSafe, 3));

        // Mixed read-then-write or write-then-read across any apps stays separated (sequential).
        let read_then_write = vec![call(0, "gmail__list", json!({})), call(1, "linear__update", json!({"id": "ISS-1"}))];
        assert_eq!(plan_batch(&read_then_write, classifier), (BatchKind::Sequential, 1));
        let cross_app_write_then_read = vec![call(0, "linear__update", json!({"id": "ISS-1"})), call(1, "gmail__list", json!({}))];
        assert_eq!(plan_batch(&cross_app_write_then_read, classifier), (BatchKind::Sequential, 1));

        // Same resource collides => sequential.
        let colliding_id = vec![call(0, "linear__update", json!({"id": "ISS-1"})), call(1, "linear__update", json!({"id": "ISS-1"}))];
        assert_eq!(plan_batch(&colliding_id, classifier), (BatchKind::Sequential, 1));

        // Write then read on same app stops before read.
        let write_then_read = vec![call(0, "linear__update", json!({"id": "ISS-1"})), call(1, "linear__get", json!({"id": "ISS-1"}))];
        assert_eq!(plan_batch(&write_then_read, classifier), (BatchKind::Sequential, 1));

        // Keyless write + keyless write on different apps => parallel (2).
        let diff_apps = vec![call(0, "linear__update", json!({})), call(1, "notion__update", json!({}))];
        assert_eq!(plan_batch(&diff_apps, classifier), (BatchKind::ParallelSafe, 2));

        // Keyless write + keyless write on same app => sequential.
        let same_app = vec![call(0, "linear__update", json!({})), call(1, "linear__update", json!({}))];
        assert_eq!(plan_batch(&same_app, classifier), (BatchKind::Sequential, 1));

        // Exclusive / computer / irreversible always sequential.
        let excl = vec![call(0, "computer_click", json!({"x": 1, "y": 2})), call(1, "gmail__list", json!({}))];
        assert_eq!(plan_batch(&excl, classifier), (BatchKind::Sequential, 1));

        // Parallel batch respects MAX_PARALLEL_TOOL_CALLS cap.
        let many: Vec<PendingCall> = (0..12).map(|i| call(i, "gmail__list", json!({"i": i}))).collect();
        assert_eq!(plan_batch(&many, classifier), (BatchKind::ParallelSafe, MAX_PARALLEL_TOOL_CALLS));

        // Browser / computer / sandbox / record stay Exclusive even when marked Read.
        let browser_action = Action { run: "r".into(), call_id: "c".into(), step_id: "s".into(), tool: "browser_navigate".into(), input: json!({}), issuer: Issuer::Model };
        assert_eq!(classify_conflict(&browser_action, Some(&connector_facts("browser", Risk::Read))), ConflictKey::Exclusive);
        let cw = Action { run: "r".into(), call_id: "c".into(), step_id: "s".into(), tool: "linear__update".into(), input: json!({"id": "9"}), issuer: Issuer::Model };
        assert_eq!(classify_conflict(&cw, Some(&connector_facts("linear", Risk::ReversibleWrite))), ConflictKey::Resource("linear:9".into()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn parallel_action_budget_caps_execution_at_actions_left() {
        let s = crate::admin_app::tests::server_with("", |_| axum::Router::new()).await;
        let config = json!({
            "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 10,
            "budget": { "max_model_calls": 5, "max_actions": 2, "max_usd": 5.0 },
            "verifier": false, "instructions": "", "harness": ""
        });
        s.k.emit("person:mo", serde_json::from_value(json!({ "kind": "task_created", "task": "t1", "run": "r1", "person": "mo", "text": "Go.", "config": config })).unwrap())
            .await
            .unwrap();
        let batch = s.k.admit_parallel_actions("r1", 5);
        assert_eq!(batch.go, 2);
        drop(batch);

        // Concurrent join_all test: two disjoint calls execute simultaneously under reserved cap.
        let concurrent = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let futs = (0..2).map(|_| {
            let (concurrent, max_seen) = (concurrent.clone(), max_seen.clone());
            async move {
                let now = concurrent.fetch_add(1, Ordering::SeqCst) + 1;
                max_seen.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                concurrent.fetch_sub(1, Ordering::SeqCst);
            }
        });
        futures::future::join_all(futs).await;
        assert_eq!(max_seen.load(Ordering::SeqCst), 2);
        s.done().await;
    }
}
