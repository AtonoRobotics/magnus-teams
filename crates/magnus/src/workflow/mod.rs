//! Compiled hybrid workflow engine: deterministic DAG execution for tool and
//! transform steps combined with bounded, tier-routed `Llm` steps and opt-in
//! takeover UI recording.

pub mod expr;
pub mod ir;
pub mod ledger;
pub mod recorder;
pub mod routes;
pub mod runtime;

#[cfg(test)]
mod stage6_tests;

pub use ir::{
    bind_inputs, is_valid_slug, known_tools_for, validate_spec, CompareOp, CompiledPlan, Condition, InputKind, LoopAction, OnError, RetryPolicy, StepKind, ToolAlternative,
    TransformOp, WorkflowInput, WorkflowSpec, WorkflowStep, WorkflowSummary, DEFAULT_RETRY_BACKOFF_MS, MAX_EXPRESSION_BYTES, MAX_LLM_PROMPT_BYTES, MAX_LOOP_ITEMS,
    MAX_RECORDED_ACTIONS, MAX_RETRY_BACKOFF_MS, MAX_STEP_OUTPUT_BYTES, MAX_STEP_RETRIES, MAX_TEMPLATE_DEPTH, MAX_WORKFLOW_INPUTS, MAX_WORKFLOW_STEPS, RECORDING_IDLE_TIMEOUT_SECS,
    WORKFLOW_SCHEMA_VERSION,
};
pub use ledger::{Change, Ledger, SavedWorkflow, ScheduleBinding, StepCheckpoint, WorkflowRunState};
pub use recorder::{CompiledRecording, RecordedInputStep, Recorder};
pub use routes::router;
