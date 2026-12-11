//! Typed workflow intermediate representation (IR), static DAG compiler, and
//! input binder. Every workflow is compiled and validated before execution or
//! persistence: bounded steps/inputs/retries/loops, closed-world placeholder
//! references, verified tool names, and deterministic Kahn topological order.

use super::expr::extract_value_references;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const WORKFLOW_SCHEMA_VERSION: u32 = 1;
pub const MAX_WORKFLOW_STEPS: usize = 64;
pub const MAX_WORKFLOW_INPUTS: usize = 32;
pub const MAX_LOOP_ITEMS: usize = 100;
pub const MAX_STEP_RETRIES: u32 = 5;
pub const MAX_TEMPLATE_DEPTH: usize = 16;
pub const MAX_EXPRESSION_BYTES: usize = 1024;
pub const MAX_STEP_OUTPUT_BYTES: usize = 256 * 1024;
pub const MAX_LLM_PROMPT_BYTES: usize = 32 * 1024;
pub const DEFAULT_RETRY_BACKOFF_MS: u64 = 250;
pub const MAX_RETRY_BACKOFF_MS: u64 = 10_000;
pub const MAX_RECORDED_ACTIONS: usize = 200;
pub const RECORDING_IDLE_TIMEOUT_SECS: u64 = 1800;

const VALID_TIERS: &[&str] = &["nano", "cheap", "fast", "standard", "primary", "reasoning"];

fn default_retry_backoff_ms() -> u64 {
    DEFAULT_RETRY_BACKOFF_MS
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSpec {
    pub schema_version: u32,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<WorkflowInput>,
    pub steps: Vec<WorkflowStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkflowSummary {
    pub schema_version: u32,
    pub step_count: usize,
    pub deterministic_steps: usize,
    pub llm_steps: usize,
    pub execution_order: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    #[default]
    String,
    Integer,
    Boolean,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorkflowInput {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default)]
    pub kind: InputKind,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RetryPolicy {
    #[serde(default)]
    pub max_retries: u32,
    #[serde(default = "default_retry_backoff_ms")]
    pub backoff_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self { max_retries: 0, backoff_ms: DEFAULT_RETRY_BACKOFF_MS }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OnError {
    #[default]
    Fail,
    Continue,
    FallbackToLlm {
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tier: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ToolAlternative {
    pub tool: String,
    #[serde(default)]
    pub input: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Condition {
    Equals { left: Value, right: Value },
    NotEquals { left: Value, right: Value },
    Exists { value: Value },
    NotEmpty { value: Value },
    GreaterThan { left: Value, right: Value },
    LessThan { left: Value, right: Value },
    Contains { haystack: Value, needle: Value },
    ConnectorConnected { connector: String },
    And { conditions: Vec<Condition> },
    Or { conditions: Vec<Condition> },
    Not { condition: Box<Condition> },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    Eq,
    Ne,
    Gt,
    Gte,
    Lt,
    Lte,
    Contains,
    Exists,
    NonEmpty,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TransformOp {
    Template,
    Pick {
        fields: Vec<String>,
    },
    Filter {
        field: String,
        cmp: CompareOp,
        #[serde(default)]
        value: Value,
    },
    Sort {
        field: String,
        #[serde(default)]
        descending: bool,
    },
    Limit {
        count: usize,
    },
    Count,
    Flatten,
    AgingBuckets {
        due_date_field: String,
        amount_field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        overdue_days_min: Option<Value>,
    },
    Merge,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LoopAction {
    Tool {
        tool: String,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        alternatives: Vec<ToolAlternative>,
    },
    Transform {
        transform: TransformOp,
        source: Value,
    },
    Llm {
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tier: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_schema: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_tokens: Option<u32>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepKind {
    Tool {
        tool: String,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        alternatives: Vec<ToolAlternative>,
    },
    Transform {
        transform: TransformOp,
        source: Value,
    },
    ForEach {
        items: String,
        item_var: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_items: Option<usize>,
        body: Box<LoopAction>,
    },
    Llm {
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tier: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_schema: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_tokens: Option<u32>,
    },
    Gate {
        message: String,
        #[serde(default)]
        require_approval: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<Condition>,
    },
    Complete {
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deliverable: Option<Value>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorkflowStep {
    pub id: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
    #[serde(default)]
    pub retry: RetryPolicy,
    #[serde(default)]
    pub on_error: OnError,
    #[serde(flatten)]
    pub kind: StepKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledPlan {
    pub execution_order: Vec<String>,
    pub deterministic_steps: usize,
    pub llm_steps: usize,
    pub referenced_connectors: BTreeSet<String>,
}

impl CompiledPlan {
    pub fn summary(&self) -> WorkflowSummary {
        WorkflowSummary {
            schema_version: WORKFLOW_SCHEMA_VERSION,
            step_count: self.execution_order.len(),
            deterministic_steps: self.deterministic_steps,
            llm_steps: self.llm_steps,
            execution_order: self.execution_order.clone(),
        }
    }
}

pub fn is_valid_slug(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') && !s.starts_with('_')
}

/// All built-in tools plus catalog connector tools (`<connector>__<tool>`).
pub fn known_tools_for(allowed_connectors: Option<&BTreeSet<String>>) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = crate::tool_registry::all().map(|d| d.name.to_string()).collect();
    for m in crate::catalog::manifests() {
        if allowed_connectors.is_some_and(|allowed| !allowed.contains(&m.id)) {
            continue;
        }
        for tool in m.tools.keys() {
            set.insert(format!("{}__{}", m.id, tool));
        }
    }
    set
}

fn validate_tier(tier: Option<&str>) -> Result<(), String> {
    if let Some(t) = tier {
        if !VALID_TIERS.contains(&t) {
            return Err(format!("unknown model tier {t:?}; expected one of {}", VALID_TIERS.join(", ")));
        }
    }
    Ok(())
}

fn validate_tool_name(tool: &str, known_tools: Option<&BTreeSet<String>>, connectors: &mut BTreeSet<String>) -> Result<(), String> {
    if tool.trim().is_empty() {
        return Err("tool name cannot be empty".into());
    }
    if let Some((app, name)) = tool.split_once("__") {
        if app.is_empty() || name.is_empty() {
            return Err(format!("invalid namespaced tool name {tool:?}"));
        }
        connectors.insert(app.to_string());
    }
    if let Some(known) = known_tools {
        if !known.contains(tool) {
            return Err(format!("unknown workflow tool {tool:?}"));
        }
    }
    Ok(())
}

fn check_condition_refs(cond: &Condition, refs: &mut Vec<String>, connectors: &mut BTreeSet<String>, depth: usize) -> Result<(), String> {
    if depth > MAX_TEMPLATE_DEPTH {
        return Err(format!("condition nesting exceeds {MAX_TEMPLATE_DEPTH}"));
    }
    match cond {
        Condition::Equals { left, right } | Condition::NotEquals { left, right } | Condition::GreaterThan { left, right } | Condition::LessThan { left, right } => {
            refs.extend(extract_value_references(left)?);
            refs.extend(extract_value_references(right)?);
        }
        Condition::Exists { value } | Condition::NotEmpty { value } => {
            refs.extend(extract_value_references(value)?);
        }
        Condition::Contains { haystack, needle } => {
            refs.extend(extract_value_references(haystack)?);
            refs.extend(extract_value_references(needle)?);
        }
        Condition::ConnectorConnected { connector } => {
            if connector.trim().is_empty() {
                return Err("connector_connected condition requires non-empty connector id".into());
            }
            connectors.insert(connector.clone());
        }
        Condition::And { conditions } | Condition::Or { conditions } => {
            for c in conditions {
                check_condition_refs(c, refs, connectors, depth + 1)?;
            }
        }
        Condition::Not { condition } => check_condition_refs(condition, refs, connectors, depth + 1)?,
    }
    Ok(())
}

fn check_transform_refs(op: &TransformOp, refs: &mut Vec<String>) -> Result<(), String> {
    if let TransformOp::AgingBuckets { overdue_days_min: Some(val), .. } = op {
        refs.extend(extract_value_references(val)?);
    } else if let TransformOp::Filter { value, .. } = op {
        refs.extend(extract_value_references(value)?);
    }
    Ok(())
}

fn validate_references(refs: &[String], input_keys: &BTreeSet<String>, step_ids: &BTreeSet<String>, item_var: Option<&str>, deps: &mut BTreeSet<String>) -> Result<(), String> {
    for r in refs {
        if r.len() > MAX_EXPRESSION_BYTES {
            return Err(format!("expression reference {r:?} exceeds {MAX_EXPRESSION_BYTES} bytes"));
        }
        let mut parts = r.split('.');
        let root = parts.next().unwrap_or_default();
        match root {
            "inputs" => {
                let key = parts.next().ok_or_else(|| format!("invalid input reference {r:?}"))?;
                if !input_keys.contains(key) {
                    return Err(format!("workflow reference {{{{{r}}}}} names undeclared input {key:?}"));
                }
            }
            "steps" => {
                let sid = parts.next().ok_or_else(|| format!("invalid step reference {r:?}"))?;
                if !step_ids.contains(sid) {
                    return Err(format!("workflow reference {{{{{r}}}}} names unknown step {sid:?}"));
                }
                deps.insert(sid.to_string());
            }
            "item_index" => {
                if item_var.is_none() || parts.next().is_some() {
                    return Err(format!("item_index reference {{{{{r}}}}} is only valid inside a for_each body"));
                }
            }
            "today_iso" | "now_rfc3339" if parts.next().is_none() => {}
            "person" => match parts.next() {
                Some("id" | "name") if parts.next().is_none() => {}
                _ => return Err(format!("unsupported person reference {{{{{r}}}}}")),
            },
            other if item_var == Some(other) => {}
            _ => {
                return Err(format!("workflow reference {{{{{r}}}}} uses unknown namespace"));
            }
        }
    }
    Ok(())
}

/// Validates schema, bounds, placeholder scopes, tool allowlists, and computes topological execution order.
pub fn validate_spec(spec: &WorkflowSpec, known_tools: Option<&BTreeSet<String>>) -> Result<CompiledPlan, String> {
    if spec.schema_version != WORKFLOW_SCHEMA_VERSION {
        return Err(format!("unsupported workflow schema_version {} (expected {WORKFLOW_SCHEMA_VERSION})", spec.schema_version));
    }
    if spec.name.trim().is_empty() {
        return Err("workflow name cannot be empty".into());
    }
    if spec.steps.is_empty() || spec.steps.len() > MAX_WORKFLOW_STEPS {
        return Err(format!("workflow step count {} must be 1..={MAX_WORKFLOW_STEPS}", spec.steps.len()));
    }
    if spec.inputs.len() > MAX_WORKFLOW_INPUTS {
        return Err(format!("workflow input count {} exceeds {MAX_WORKFLOW_INPUTS}", spec.inputs.len()));
    }

    let mut input_keys = BTreeSet::new();
    for inp in &spec.inputs {
        if !is_valid_slug(&inp.key) {
            return Err(format!("invalid workflow input key {:?}", inp.key));
        }
        if inp.label.trim().is_empty() {
            return Err(format!("workflow input {:?} requires a non-empty label", inp.key));
        }
        if !input_keys.insert(inp.key.clone()) {
            return Err(format!("duplicate workflow input key {:?}", inp.key));
        }
    }

    let mut step_ids = BTreeSet::new();
    for step in &spec.steps {
        if !is_valid_slug(&step.id) {
            return Err(format!("invalid workflow step id {:?}", step.id));
        }
        if !step_ids.insert(step.id.clone()) {
            return Err(format!("duplicate workflow step id {:?}", step.id));
        }
    }

    let mut deps_by_step: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut step_pos: HashMap<String, usize> = HashMap::new();
    let mut connectors = BTreeSet::new();
    let mut deterministic_steps = 0usize;
    let mut llm_steps = 0usize;

    for (idx, step) in spec.steps.iter().enumerate() {
        step_pos.insert(step.id.clone(), idx);
        if step.retry.max_retries > MAX_STEP_RETRIES {
            return Err(format!("step {:?} max_retries {} exceeds {MAX_STEP_RETRIES}", step.id, step.retry.max_retries));
        }
        if step.retry.backoff_ms > MAX_RETRY_BACKOFF_MS {
            return Err(format!("step {:?} backoff_ms {} exceeds {MAX_RETRY_BACKOFF_MS}", step.id, step.retry.backoff_ms));
        }

        let mut deps = BTreeSet::new();
        for d in &step.depends_on {
            if !step_ids.contains(d) {
                return Err(format!("step {:?} depends_on unknown step {:?}", step.id, d));
            }
            if d == &step.id {
                return Err(format!("step {:?} cannot depend on itself", step.id));
            }
            deps.insert(d.clone());
        }

        let mut step_refs = Vec::new();
        if let Some(cond) = &step.when {
            check_condition_refs(cond, &mut step_refs, &mut connectors, 0)?;
        }
        if let OnError::FallbackToLlm { prompt, tier } = &step.on_error {
            if prompt.len() > MAX_LLM_PROMPT_BYTES {
                return Err(format!("step {:?} fallback prompt exceeds {MAX_LLM_PROMPT_BYTES} bytes", step.id));
            }
            validate_tier(tier.as_deref())?;
            step_refs.extend(extract_value_references(&Value::String(prompt.clone()))?);
        }

        let mut body_refs = Vec::new();
        let mut loop_var: Option<&str> = None;
        match &step.kind {
            StepKind::Tool { tool, input, alternatives } => {
                deterministic_steps += 1;
                validate_tool_name(tool, known_tools, &mut connectors)?;
                step_refs.extend(extract_value_references(input)?);
                for alt in alternatives {
                    validate_tool_name(&alt.tool, known_tools, &mut connectors)?;
                    step_refs.extend(extract_value_references(&alt.input)?);
                }
            }
            StepKind::Transform { transform, source } => {
                deterministic_steps += 1;
                check_transform_refs(transform, &mut step_refs)?;
                step_refs.extend(extract_value_references(source)?);
            }
            StepKind::ForEach { items, item_var, max_items, body } => {
                if !is_valid_slug(item_var) || matches!(item_var.as_str(), "inputs" | "steps" | "item_index" | "today_iso" | "now_rfc3339" | "person") {
                    return Err(format!("step {:?} has reserved/invalid item_var {:?}", step.id, item_var));
                }
                if let Some(limit) = max_items {
                    if *limit == 0 || *limit > MAX_LOOP_ITEMS {
                        return Err(format!("step {:?} max_items {limit} must be 1..={MAX_LOOP_ITEMS}", step.id));
                    }
                }
                let raw_items = items.trim();
                let item_ref = raw_items.strip_prefix("{{").and_then(|s| s.strip_suffix("}}")).map(str::trim).unwrap_or(raw_items);
                step_refs.push(item_ref.to_string());
                loop_var = Some(item_var.as_str());
                match body.as_ref() {
                    LoopAction::Tool { tool, input, alternatives } => {
                        deterministic_steps += 1;
                        validate_tool_name(tool, known_tools, &mut connectors)?;
                        body_refs.extend(extract_value_references(input)?);
                        for alt in alternatives {
                            validate_tool_name(&alt.tool, known_tools, &mut connectors)?;
                            body_refs.extend(extract_value_references(&alt.input)?);
                        }
                    }
                    LoopAction::Transform { transform, source } => {
                        deterministic_steps += 1;
                        check_transform_refs(transform, &mut body_refs)?;
                        body_refs.extend(extract_value_references(source)?);
                    }
                    LoopAction::Llm { prompt, system, tier, .. } => {
                        llm_steps += 1;
                        if prompt.len() > MAX_LLM_PROMPT_BYTES {
                            return Err(format!("step {:?} loop llm prompt exceeds {MAX_LLM_PROMPT_BYTES} bytes", step.id));
                        }
                        validate_tier(tier.as_deref())?;
                        body_refs.extend(extract_value_references(&Value::String(prompt.clone()))?);
                        if let Some(sys) = system {
                            body_refs.extend(extract_value_references(&Value::String(sys.clone()))?);
                        }
                    }
                }
            }
            StepKind::Llm { prompt, system, tier, .. } => {
                llm_steps += 1;
                if prompt.len() > MAX_LLM_PROMPT_BYTES {
                    return Err(format!("step {:?} llm prompt exceeds {MAX_LLM_PROMPT_BYTES} bytes", step.id));
                }
                validate_tier(tier.as_deref())?;
                step_refs.extend(extract_value_references(&Value::String(prompt.clone()))?);
                if let Some(sys) = system {
                    step_refs.extend(extract_value_references(&Value::String(sys.clone()))?);
                }
            }
            StepKind::Gate { message, condition, .. } => {
                deterministic_steps += 1;
                step_refs.extend(extract_value_references(&Value::String(message.clone()))?);
                if let Some(cond) = condition {
                    check_condition_refs(cond, &mut step_refs, &mut connectors, 0)?;
                }
            }
            StepKind::Complete { summary, deliverable } => {
                deterministic_steps += 1;
                step_refs.extend(extract_value_references(&Value::String(summary.clone()))?);
                if let Some(deliv) = deliverable {
                    step_refs.extend(extract_value_references(deliv)?);
                }
            }
        }

        validate_references(&step_refs, &input_keys, &step_ids, None, &mut deps)?;
        if let Some(var) = loop_var {
            validate_references(&body_refs, &input_keys, &step_ids, Some(var), &mut deps)?;
        }
        if deps.contains(&step.id) {
            return Err(format!("step {:?} references itself", step.id));
        }
        deps_by_step.insert(step.id.clone(), deps);
    }

    if let Some(out) = &spec.output {
        let out_refs = extract_value_references(out)?;
        let mut ignored = BTreeSet::new();
        validate_references(&out_refs, &input_keys, &step_ids, None, &mut ignored)?;
    }

    // Kahn's topological sort breaking ties by declaration index.
    let mut in_degree: HashMap<String, usize> = HashMap::new();
    let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
    for (id, deps) in &deps_by_step {
        in_degree.insert(id.clone(), deps.len());
        for d in deps {
            dependents.entry(d.clone()).or_default().push(id.clone());
        }
    }
    let mut ready: BTreeSet<(usize, String)> = in_degree.iter().filter(|(_, deg)| **deg == 0).map(|(id, _)| (step_pos[id], id.clone())).collect();
    let mut execution_order = Vec::with_capacity(spec.steps.len());
    while let Some((_, id)) = ready.pop_first() {
        execution_order.push(id.clone());
        if let Some(children) = dependents.get(&id) {
            for child in children {
                if let Some(deg) = in_degree.get_mut(child) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.insert((step_pos[child], child.clone()));
                    }
                }
            }
        }
    }
    if execution_order.len() != spec.steps.len() {
        return Err("workflow DAG contains a cycle".into());
    }

    Ok(CompiledPlan { execution_order, deterministic_steps, llm_steps, referenced_connectors: connectors })
}

pub fn bind_inputs(spec: &WorkflowSpec, provided: &Value) -> Result<Map<String, Value>, String> {
    let empty_obj = Map::new();
    let map = match provided {
        Value::Object(m) => m,
        Value::Null => &empty_obj,
        _ => return Err("workflow inputs must be a JSON object".into()),
    };
    let mut bound = Map::new();
    for inp in &spec.inputs {
        let raw = map.get(&inp.key).filter(|v| !v.is_null()).cloned().or_else(|| inp.default.clone());
        let Some(val) = raw else {
            if inp.required {
                return Err(format!("missing required workflow input {:?}", inp.key));
            }
            continue;
        };
        let typed = coerce_input(&inp.key, inp.kind, val)?;
        bound.insert(inp.key.clone(), typed);
    }
    Ok(bound)
}

fn coerce_input(key: &str, kind: InputKind, val: Value) -> Result<Value, String> {
    match kind {
        InputKind::String => match val {
            Value::String(s) => Ok(Value::String(s)),
            Value::Number(n) => Ok(Value::String(n.to_string())),
            Value::Bool(b) => Ok(Value::String(b.to_string())),
            _ => Err(format!("workflow input {key:?} must be a scalar string")),
        },
        InputKind::Integer => match val {
            Value::Number(n) if n.as_i64().is_some() => Ok(Value::Number(n)),
            Value::String(s) => {
                let parsed: i64 = s.trim().parse().map_err(|_| format!("workflow input {key:?} must be an integer"))?;
                Ok(Value::Number(parsed.into()))
            }
            _ => Err(format!("workflow input {key:?} must be an integer")),
        },
        InputKind::Boolean => match val {
            Value::Bool(b) => Ok(Value::Bool(b)),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" | "1" => Ok(Value::Bool(true)),
                "false" | "no" | "0" => Ok(Value::Bool(false)),
                _ => Err(format!("workflow input {key:?} must be a boolean")),
            },
            _ => Err(format!("workflow input {key:?} must be a boolean")),
        },
    }
}
