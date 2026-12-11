use super::*;
use crate::admin_app::tests::server_with;
use crate::events::Ev;
use crate::state::Status;
use axum::Router;
use chrono::Utc;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

fn minimal_step(id: &str, depends_on: Vec<&str>, kind: StepKind) -> WorkflowStep {
    WorkflowStep { id: id.to_string(), depends_on: depends_on.into_iter().map(String::from).collect(), when: None, retry: RetryPolicy::default(), on_error: OnError::Fail, kind }
}

async fn wait_until<F>(mut cond: F) -> bool
where
    F: FnMut() -> bool,
{
    for _ in 0..150 {
        if cond() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cond()
}

#[test]
fn dag_compiler_validates_bounds_cycles_refs_and_topological_order() {
    let known = known_tools_for(None);
    let valid = WorkflowSpec {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        name: "Order test".into(),
        description: "Topological order and bounds".into(),
        inputs: vec![WorkflowInput { key: "limit".into(), label: "Max".into(), required: false, default: Some(json!(5)), kind: InputKind::Integer }],
        steps: vec![
            minimal_step("second", vec![], StepKind::Transform { transform: TransformOp::Limit { count: 5 }, source: json!("{{steps.first}}") }),
            minimal_step("first", vec![], StepKind::Transform { transform: TransformOp::Template, source: json!([1, 2, 3]) }),
        ],
        output: Some(json!("{{steps.second}}")),
    };
    let compiled = validate_spec(&valid, Some(&known)).unwrap();
    assert_eq!(compiled.execution_order, vec!["first", "second"]);

    // Cycle rejection.
    let mut cycle = valid.clone();
    cycle.steps[1].depends_on = vec!["second".into()];
    assert!(validate_spec(&cycle, Some(&known)).unwrap_err().contains("cycle"));

    // Unknown step reference rejection.
    let mut bad_ref = valid.clone();
    bad_ref.steps[0].kind = StepKind::Transform { transform: TransformOp::Template, source: json!("{{steps.ghost}}") };
    assert!(validate_spec(&bad_ref, Some(&known)).unwrap_err().contains("unknown step"));

    // Unknown tool rejection.
    let mut bad_tool = valid.clone();
    bad_tool.steps[1].kind = StepKind::Tool { tool: "evil__drop_prod".into(), input: json!({}), alternatives: vec![] };
    assert!(validate_spec(&bad_tool, Some(&known)).unwrap_err().contains("unknown workflow tool"));

    // Unknown tier rejection.
    let mut bad_tier = valid.clone();
    bad_tier.steps[1].kind = StepKind::Llm { prompt: "hi".into(), system: None, tier: Some("ultra_expensive".into()), output_schema: None, max_tokens: None };
    assert!(validate_spec(&bad_tier, Some(&known)).unwrap_err().contains("unknown model tier"));

    // MAX_WORKFLOW_STEPS & MAX_LOOP_ITEMS bounds.
    let mut too_many = valid.clone();
    too_many.steps = (0..=MAX_WORKFLOW_STEPS).map(|i| minimal_step(&format!("s_{i}"), vec![], StepKind::Transform { transform: TransformOp::Count, source: json!([]) })).collect();
    assert!(validate_spec(&too_many, Some(&known)).unwrap_err().contains("step count"));

    let mut bad_loop = valid;
    bad_loop.steps[0].kind = StepKind::ForEach {
        items: "steps.first".into(),
        item_var: "row".into(),
        max_items: Some(MAX_LOOP_ITEMS + 1),
        body: Box::new(LoopAction::Transform { transform: TransformOp::Count, source: json!("{{row}}") }),
    };
    assert!(validate_spec(&bad_loop, Some(&known)).unwrap_err().contains("max_items"));
}

#[test]
fn transforms_and_conditions_aging_buckets_filter_sort_limit_pick_merge() {
    let inputs = json!({ "days": 7 }).as_object().unwrap().clone();
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-11T12:00:00Z").unwrap().with_timezone(&Utc);
    let invoices = json!([
        { "id": "INV-1", "due_date": "2026-11-01", "amount_due": 500.0, "customer": { "name": "Acme" } },
        { "id": "INV-2", "due_date": "2026-12-01", "amount_due": 120.0, "customer": { "name": "Beta" } },
        { "id": "INV-3", "due_date": "2026-12-20", "amount_due": 90.0, "customer": { "name": "Gamma" } },
    ]);
    let mut steps = BTreeMap::new();
    steps.insert("invoices".into(), invoices);
    let connected: BTreeSet<String> = ["google".to_string()].into_iter().collect();
    let ctx = super::expr::EvalContext { inputs: &inputs, steps: &steps, item: None, person_id: "mo", person_name: "Mo", connected_connectors: &connected, now };

    let aged = super::expr::eval_transform(
        &TransformOp::AgingBuckets { due_date_field: "due_date".into(), amount_field: "amount_due".into(), overdue_days_min: Some(json!("{{inputs.days}}")) },
        json!("{{steps.invoices}}"),
        &ctx,
    )
    .unwrap();
    assert_eq!(aged["overdue_count"], 2);
    assert_eq!(aged["overdue_amount"], 620.0);
    assert_eq!(aged["buckets"]["days_over_30"].as_array().unwrap().len(), 1);
    assert_eq!(aged["buckets"]["days_1_30"].as_array().unwrap().len(), 1);
    assert_eq!(aged["buckets"]["not_due"].as_array().unwrap().len(), 1);

    let filtered =
        super::expr::eval_transform(&TransformOp::Filter { field: "amount_due".into(), cmp: CompareOp::Gt, value: json!(100) }, json!("{{steps.invoices}}"), &ctx).unwrap();
    assert_eq!(filtered.as_array().unwrap().len(), 2);

    let sorted = super::expr::eval_transform(&TransformOp::Sort { field: "amount_due".into(), descending: false }, filtered, &ctx).unwrap();
    let picked = super::expr::eval_transform(&TransformOp::Pick { fields: vec!["id".into(), "customer.name".into()] }, sorted, &ctx).unwrap();
    let limited = super::expr::eval_transform(&TransformOp::Limit { count: 1 }, picked, &ctx).unwrap();
    assert_eq!(limited, json!([{ "id": "INV-2", "name": "Beta" }]));

    let merged = super::expr::eval_transform(&TransformOp::Merge, json!([{ "a": 1 }, { "b": 2 }]), &ctx).unwrap();
    assert_eq!(merged, json!({ "a": 1, "b": 2 }));

    assert!(super::expr::eval_condition(&Condition::ConnectorConnected { connector: "google".into() }, &ctx).unwrap());
    assert!(!super::expr::eval_condition(&Condition::ConnectorConnected { connector: "xero".into() }, &ctx).unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn zero_llm_workflow_executes_real_boundary_tool_and_completes() {
    let s = server_with("", |_| Router::new()).await;
    let tok = s.token("mo").await;
    let spec = WorkflowSpec {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        name: "Zero LLM memory flow".into(),
        description: "Writes a memory via Kernel::execute and counts".into(),
        inputs: vec![WorkflowInput { key: "fact".into(), label: "Fact".into(), required: true, default: None, kind: InputKind::String }],
        steps: vec![
            minimal_step("remember", vec![], StepKind::Tool { tool: "memory_write".into(), input: json!({ "fact": "{{inputs.fact}}", "topic": "finance" }), alternatives: vec![] }),
            minimal_step("done", vec!["remember"], StepKind::Complete { summary: "Saved memory for {{person.name}}".into(), deliverable: Some(json!("{{steps.remember}}")) }),
        ],
        output: Some(json!({ "remember": "{{steps.remember}}" })),
    };

    let (st, created) = s.post(&tok, "/v1/workflows", json!({ "spec": spec })).await;
    assert_eq!(st, 201, "save workflow: {created}");
    let wf_id = created["id"].as_str().unwrap().to_string();

    let (st, started) = s.post(&tok, &format!("/v1/workflows/{wf_id}/run"), json!({ "inputs": { "fact": "Invoices go to AP monthly" } })).await;
    assert_eq!(st, 201, "start workflow: {started}");
    let run_id = started["run_id"].as_str().unwrap().to_string();

    let finished = wait_until(|| s.k.read(|st| st.runs.get(&run_id).is_some_and(|r| r.status == Status::Completed))).await;
    assert!(finished, "workflow did not reach Completed: {:?}", s.k.read(|st| st.workflows.runs.get(&run_id).cloned()));

    let (status, run_view) = s.get(&tok, &format!("/v1/workflows/runs/{run_id}")).await;
    assert_eq!(status, 200);
    assert_eq!(run_view["completed"], true);
    assert_eq!(s.k.read(|st| st.runs[&run_id].model_calls), 0, "zero-LLM workflow must make zero model calls");
    assert!(s.k.read(|st| st.library.memory().iter().any(|m| m.person == "mo" && m.run == run_id)), "memory_write persisted entry");
    let (mem_st, mem_body) = s.get(&tok, "/v1/memory").await;
    assert_eq!(mem_st, 200);
    assert!(mem_body.to_string().contains("Invoices go to AP monthly"), "memory text recalled: {mem_body}");

    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_resume_skips_completed_steps_without_reexecuting() {
    let s = server_with("", |_| Router::new()).await;
    let spec = WorkflowSpec {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        name: "Crash resume workflow".into(),
        description: "Checks checkpoint skip after restart".into(),
        inputs: vec![],
        steps: vec![
            minimal_step("step_one", vec![], StepKind::Tool { tool: "memory_write".into(), input: json!({ "fact": "Step one fact", "topic": "ops" }), alternatives: vec![] }),
            minimal_step(
                "step_two",
                vec!["step_one"],
                StepKind::Tool { tool: "memory_write".into(), input: json!({ "fact": "Step two fact", "topic": "ops" }), alternatives: vec![] },
            ),
            minimal_step("done", vec!["step_two"], StepKind::Complete { summary: "Resumed cleanly".into(), deliverable: None }),
        ],
        output: None,
    };

    // Admit run and persist RunBound + StepCompleted for step_one before driving (simulating crash after step_one).
    let run_id = "run_crash_resume_test";
    let task_id = "task_crash_resume_test";
    let cfg_json = json!({
        "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1,
        "budget": { "max_model_calls": 10, "max_actions": 10, "max_usd": 5.0 },
        "verifier": false, "instructions": "i", "harness": "h"
    });
    s.k.emit_all(vec![
        (
            "person:mo",
            serde_json::from_value(json!({ "kind": "task_created", "task": task_id, "run": run_id, "person": "mo", "text": "Crash resume", "config": cfg_json })).unwrap(),
        ),
        ("person:mo", Ev::Workflow(Change::RunBound { run: run_id.into(), person: "mo".into(), workflow_id: "wf_resume".into(), version: 1, spec: Some(spec), inputs: json!({}) })),
        (
            "kernel",
            Ev::Workflow(Change::StepCompleted {
                run: run_id.into(),
                step_id: "step_one".into(),
                output: json!({ "preseeded": true }),
                skipped: false,
                duration_ms: 5,
                llm_used: false,
            }),
        ),
    ])
    .await
    .unwrap();

    // Restart server from Postgres log and resume driving the run via Kernel::wake.
    let s2 = s.restarted("").await;
    s2.k.wake(run_id);
    assert!(wait_until(|| s2.k.read(|st| st.runs.get(run_id).is_some_and(|r| r.status == Status::Completed))).await);

    let (wf_state, mem_count, intents_for_one) = s2.k.read(|st| {
        let wf = st.workflows.runs[run_id].clone();
        let m = st.library.memory().iter().filter(|m| m.person == "mo").count();
        let i1 = st.runs[run_id].intents.values().filter(|i| i.call_id == "wfcall:wf:step_one").count();
        (wf, m, i1)
    });
    assert!(wf_state.completed);
    assert_eq!(wf_state.steps["step_one"].attempts, 1, "completed step_one must be skipped on resume without incrementing attempts");
    assert_eq!(wf_state.steps["step_one"].output, json!({ "preseeded": true }), "step_one output must not be overwritten");
    assert_eq!(intents_for_one, 0, "step_one must never re-execute via boundary after crash");
    assert_eq!(mem_count, 1, "only step_two executed memory_write");
    assert!(wf_state.steps["step_two"].completed);

    s2.done().await;
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn workflow_gate_suspends_resumes_on_allow_and_fails_on_reject() {
    let s = server_with("", |_| Router::new()).await;
    let tok = s.token("mo").await;
    let gate_spec = WorkflowSpec {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        name: "Gated memory workflow".into(),
        description: "Pauses at Gate for human approval".into(),
        inputs: vec![],
        steps: vec![
            minimal_step("ask_gate", vec![], StepKind::Gate { message: "Approve recording policy update".into(), require_approval: true, condition: None }),
            minimal_step(
                "after_gate",
                vec!["ask_gate"],
                StepKind::Tool { tool: "memory_write".into(), input: json!({ "fact": "Approved fact", "topic": "policy" }), alternatives: vec![] },
            ),
        ],
        output: None,
    };
    let (_, saved) = s.post(&tok, "/v1/workflows", json!({ "spec": gate_spec })).await;
    let wf_id = saved["id"].as_str().unwrap().to_string();

    // Allow path: suspend at gate -> inbox allow -> complete.
    let (_, started_allow) = s.post(&tok, &format!("/v1/workflows/{wf_id}/run"), json!({})).await;
    let run_allow = started_allow["run_id"].as_str().unwrap().to_string();
    assert!(wait_until(|| s.k.read(|st| st.runs.get(&run_allow).is_some_and(|r| r.status == Status::Suspended && r.reason.as_deref() == Some("workflow_gate")))).await);
    let item_allow = s.k.read(|st| st.inbox.items().values().find(|i| i.run.as_deref() == Some(&run_allow) && i.kind == "workflow_gate").unwrap().id.clone());

    let (st, _) = s.post(&tok, &format!("/v1/inbox/{item_allow}"), json!({ "decision": "allow", "text": "go ahead" })).await;
    assert_eq!(st, 200);
    assert!(wait_until(|| s.k.read(|st| st.runs.get(&run_allow).is_some_and(|r| r.status == Status::Completed))).await);
    assert!(s.k.read(|st| st.library.memory().iter().any(|m| m.person == "mo" && m.run == run_allow)));

    // Reject path: suspend at gate -> inbox reject -> fail cleanly.
    let (_, started_rej) = s.post(&tok, &format!("/v1/workflows/{wf_id}/run"), json!({})).await;
    let run_rej = started_rej["run_id"].as_str().unwrap().to_string();
    assert!(wait_until(|| s.k.read(|st| st.runs.get(&run_rej).is_some_and(|r| r.status == Status::Suspended && r.reason.as_deref() == Some("workflow_gate")))).await);
    let item_rej = s.k.read(|st| st.inbox.items().values().find(|i| i.run.as_deref() == Some(&run_rej) && i.kind == "workflow_gate").unwrap().id.clone());

    let (st, _) = s.post(&tok, &format!("/v1/inbox/{item_rej}"), json!({ "decision": "reject", "text": "not needed" })).await;
    assert_eq!(st, 200);
    assert_eq!(s.k.read(|st| st.runs[&run_rej].status), Status::Failed);
    assert!(s.k.read(|st| st.workflows.runs[&run_rej].failed.is_some()));

    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn kill_switch_stops_workflow_fail_closed() {
    let s = server_with("", |_| Router::new()).await;
    let spec = WorkflowSpec {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        name: "Halted workflow".into(),
        description: "Must fail closed under kill switch".into(),
        inputs: vec![],
        steps: vec![minimal_step(
            "write_mem",
            vec![],
            StepKind::Tool { tool: "memory_write".into(), input: json!({ "fact": "Must not run", "topic": "halt" }), alternatives: vec![] },
        )],
        output: None,
    };
    let run_id = "run_kill_switch_wf";
    let cfg_json = json!({
        "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1,
        "budget": { "max_model_calls": 5, "max_actions": 5, "max_usd": 5.0 },
        "verifier": false, "instructions": "i", "harness": "h"
    });
    s.k.emit_all(vec![
        ("person:mo", serde_json::from_value(json!({ "kind": "task_created", "task": "task_ks", "run": run_id, "person": "mo", "text": "Halted", "config": cfg_json })).unwrap()),
        ("person:mo", Ev::Workflow(Change::RunBound { run: run_id.into(), person: "mo".into(), workflow_id: "wf_ks".into(), version: 1, spec: Some(spec), inputs: json!({}) })),
        ("person:sam", Ev::KillSwitch { engaged: true }),
    ])
    .await
    .unwrap();

    Box::pin(s.k.clone().drive(run_id)).await.unwrap();
    assert_eq!(s.k.read(|st| st.runs[run_id].status), Status::Suspended);
    assert!(s.k.read(|st| st.library.memory().is_empty()));

    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn takeover_recorder_is_opt_in_owner_isolated_redacts_secrets_and_aborts_on_handback() {
    let s = server_with("", |_| Router::new()).await;
    let mo_tok = s.token("mo").await;
    let sam_tok = s.token("sam").await;
    let comp_id = "comp_rec_1";

    s.k.emit("kernel", Ev::Computer(crate::computer::Change::Created { id: comp_id.into(), owner: crate::computer::Owner::Person("mo".into()) })).await.unwrap();

    // Off by default and refused before takeover.
    assert!(!s.k.workflow_recorder.is_active(comp_id));
    let (st, _) = s.post(&mo_tok, &format!("/v1/computers/{comp_id}/takeover/recording/start"), json!({ "title": "ERP login" })).await;
    assert_eq!(st, 409, "recording must be refused without active takeover");

    // Start takeover for mo.
    s.k.emit(
        "person:mo",
        Ev::Computer(crate::computer::Change::TakeoverStarted { id: comp_id.into(), by: "mo".into(), at: Utc::now(), cause: Some("manual".into()), runs: vec![] }),
    )
    .await
    .unwrap();

    // Cross-user recording attempt by sam on mo's computer must be denied (403/404).
    let (st, _) = s.post(&sam_tok, &format!("/v1/computers/{comp_id}/takeover/recording/start"), json!({ "title": "Steal" })).await;
    assert!(matches!(st, 403 | 404), "other user start returned {st}");

    // Start recording for mo.
    let (st, _) = s.post(&mo_tok, &format!("/v1/computers/{comp_id}/takeover/recording/start"), json!({ "title": "ERP invoice" })).await;
    assert_eq!(st, 201);
    assert!(s.k.workflow_recorder.is_active(comp_id));

    // Noisy focus dropped; consecutive typing coalesced; sensitive password & API key redacted -> Gate step.
    let (st, _) = s.post(&mo_tok, &format!("/v1/computers/{comp_id}/takeover/recording/step"), json!({ "action": "focus", "target_id": "btn_1" })).await;
    assert_eq!(st, 200);
    let (st, _) = s
        .post(&mo_tok, &format!("/v1/computers/{comp_id}/takeover/recording/step"), json!({ "action": "set_value", "target_id": "search_box", "label": "Vendor", "value": "Ac" }))
        .await;
    assert_eq!(st, 200);
    let (st, r2) = s
        .post(
            &mo_tok,
            &format!("/v1/computers/{comp_id}/takeover/recording/step"),
            json!({ "action": "set_value", "target_id": "search_box", "label": "Vendor", "value": "Acme Corp" }),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(r2["recorded_steps"], 1, "consecutive set_value coalesced");

    let (st, r_pwd) = s
        .post(
            &mo_tok,
            &format!("/v1/computers/{comp_id}/takeover/recording/step"),
            json!({ "action": "set_value", "target_id": "pwd_box", "role": "password text", "label": "Password", "value": "SuperSecretPass!99", "is_password": true }),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(r_pwd["redacted"], true);

    let (st, r_tok) = s
        .post(
            &mo_tok,
            &format!("/v1/computers/{comp_id}/takeover/recording/step"),
            json!({ "action": "set_value", "target_id": "token_box", "label": "Notes", "value": "sk-ant-api03-verysecretvalue12345" }),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(r_tok["redacted"], true);

    let (st, stopped) = s.post(&mo_tok, &format!("/v1/computers/{comp_id}/takeover/recording/stop"), json!({ "save": true })).await;
    assert_eq!(st, 200, "stop recording: {stopped}");
    assert_eq!(stopped["redacted_fields"], 2);
    assert!(stopped["workflow_id"].as_str().is_some());
    let serialized = stopped["spec"].to_string();
    assert!(!serialized.contains("SuperSecretPass!99") && !serialized.contains("sk-ant-api03"), "raw secret leaked in compiled workflow");
    assert!(serialized.contains("\"kind\":\"gate\""), "redacted fields must compile into Gate steps: {serialized}");
    assert!(serialized.contains("Acme Corp"), "coalesced value kept: {serialized}");
    assert!(!s.k.workflow_recorder.is_active(comp_id));

    // Abort on handback check via recorder API.
    s.k.workflow_recorder.start(comp_id, "mo", "Session".into()).unwrap();
    assert!(s.k.workflow_recorder.is_active(comp_id));
    s.k.workflow_recorder.abort_computer(comp_id);
    assert!(!s.k.workflow_recorder.is_active(comp_id));

    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn flagship_routines_load_compile_and_start_via_api() {
    let all = crate::routines::load().unwrap();
    let known = known_tools_for(None);
    for id in ["morning-brief", "pr-review-queue", "overdue-invoices", "monday-ar-summary", "payment-matching", "invoice-po-match"] {
        let r = all.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("missing flagship routine {id}"));
        let wf = r.workflow.as_ref().unwrap_or_else(|| panic!("routine {id} missing [workflow]"));
        validate_spec(wf, Some(&known)).unwrap_or_else(|e| panic!("routine {id} invalid workflow: {e}"));
    }

    let s = server_with("", |_| Router::new()).await;
    let tok = s.token("mo").await;
    let (st, catalog) = s.get(&tok, "/v1/routines/catalog").await;
    assert_eq!(st, 200);
    let entries = catalog["routines"].as_array().unwrap();
    let overdue = entries.iter().find(|e| e["id"] == "overdue-invoices").unwrap();
    assert!(overdue["workflow"]["step_count"].as_u64().unwrap() >= 3);
    assert_eq!(overdue["workflow"]["llm_steps"], 0);

    // Non-migrated routines omit the `workflow` field cleanly.
    let unmigrated = entries.iter().find(|e| e.get("workflow").is_none()).unwrap();
    assert!(unmigrated.get("workflow").is_none());

    // Starting a migrated routine creates a bound workflow run.
    let (st, started) = s.post(&tok, "/v1/routines/overdue-invoices/run", json!({ "inputs": { "days": 14 } })).await;
    assert_eq!(st, 201, "start routine workflow: {started}");
    let run_id = started["run_id"].as_str().unwrap();
    let wf_inputs = s.k.read(|st| st.workflows.run_of("mo", run_id).map(|w| w.inputs.clone()));
    assert_eq!(wf_inputs, Some(json!({ "days": 14 })));

    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cross_user_workflow_and_run_api_isolation() {
    let s = server_with("", |_| Router::new()).await;
    let mo_tok = s.token("mo").await;
    let sam_tok = s.token("sam").await;
    let spec = WorkflowSpec {
        schema_version: WORKFLOW_SCHEMA_VERSION,
        name: "Mo private workflow".into(),
        description: "Owned strictly by mo".into(),
        inputs: vec![],
        steps: vec![minimal_step("done", vec![], StepKind::Complete { summary: "ok".into(), deliverable: None })],
        output: None,
    };

    let (st, saved) = s.post(&mo_tok, "/v1/workflows", json!({ "spec": spec })).await;
    assert_eq!(st, 201);
    let wf_id = saved["id"].as_str().unwrap().to_string();

    let (_, started) = s.post(&mo_tok, &format!("/v1/workflows/{wf_id}/run"), json!({})).await;
    let run_id = started["run_id"].as_str().unwrap().to_string();

    // Another user (even owner sam) sees 404 on mo's private workflows & runs and cannot delete/run them.
    assert_eq!(s.get(&sam_tok, &format!("/v1/workflows/{wf_id}")).await.0, 404);
    assert_eq!(s.call(&sam_tok, reqwest::Method::DELETE, &format!("/v1/workflows/{wf_id}"), None).await.0, 404);
    assert_eq!(s.post(&sam_tok, &format!("/v1/workflows/{wf_id}/run"), json!({})).await.0, 404);
    assert_eq!(s.get(&sam_tok, &format!("/v1/workflows/runs/{run_id}")).await.0, 404);

    // Schedule binding preserves ownership and visibility.
    let (st, sched) = s.post(&mo_tok, "/v1/schedules", json!({ "text": "Run private workflow", "every_minutes": 60, "workflow_id": wf_id })).await;
    assert_eq!(st, 201, "create bound schedule: {sched}");
    assert_eq!(sched["workflow_id"], json!(wf_id));
    let sched_id = sched["id"].as_str().unwrap().to_string();

    let (st, listed_scheds) = s.get(&mo_tok, "/v1/schedules").await;
    assert_eq!(st, 200);
    assert!(listed_scheds["schedules"].as_array().unwrap().iter().any(|row| row["id"] == sched_id && row["workflow_id"] == wf_id));

    s.done().await;
}
