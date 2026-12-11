//! Non-Turing-complete workflow template interpolation, condition evaluator,
//! and deterministic data transforms (aging buckets, filter, sort, limit, pick,
//! count, flatten, merge).

use super::ir::{CompareOp, Condition, TransformOp, MAX_EXPRESSION_BYTES, MAX_TEMPLATE_DEPTH};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

pub struct EvalContext<'a> {
    pub inputs: &'a Map<String, Value>,
    pub steps: &'a BTreeMap<String, Value>,
    pub item: Option<(&'a str, &'a Value, usize)>,
    pub person_id: &'a str,
    pub person_name: &'a str,
    pub connected_connectors: &'a BTreeSet<String>,
    pub now: DateTime<Utc>,
}

pub fn extract_value_references(val: &Value) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    collect_refs(val, 0, &mut out)?;
    Ok(out)
}

fn collect_refs(val: &Value, depth: usize, out: &mut Vec<String>) -> Result<(), String> {
    if depth > MAX_TEMPLATE_DEPTH {
        return Err(format!("template nesting depth exceeds {MAX_TEMPLATE_DEPTH}"));
    }
    match val {
        Value::String(s) => {
            let mut rest = s.as_str();
            while let Some(open) = rest.find("{{") {
                let after = &rest[open + 2..];
                let Some(close) = after.find("}}") else {
                    return Err(format!("unclosed template placeholder in {s:?}"));
                };
                let expr = after[..close].trim();
                if expr.is_empty() || expr.len() > MAX_EXPRESSION_BYTES {
                    return Err(format!("invalid placeholder length in {s:?}"));
                }
                out.push(expr.to_string());
                rest = &after[close + 2..];
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_refs(item, depth + 1, out)?;
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_refs(v, depth + 1, out)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn resolve_value(val: &Value, ctx: &EvalContext<'_>) -> Result<Value, String> {
    resolve_value_depth(val, ctx, 0)
}

fn resolve_value_depth(val: &Value, ctx: &EvalContext<'_>, depth: usize) -> Result<Value, String> {
    if depth > MAX_TEMPLATE_DEPTH {
        return Err(format!("template evaluation depth exceeds {MAX_TEMPLATE_DEPTH}"));
    }
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with("{{") && trimmed.ends_with("}}") && trimmed.matches("{{").count() == 1 && trimmed.matches("}}").count() == 1 {
                let inner = trimmed[2..trimmed.len() - 2].trim();
                return Ok(resolve_path(inner, ctx));
            }
            Ok(Value::String(resolve_string(s, ctx)?))
        }
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(resolve_value_depth(item, ctx, depth + 1)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), resolve_value_depth(v, ctx, depth + 1)?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(val.clone()),
    }
}

pub fn resolve_string(template: &str, ctx: &EvalContext<'_>) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            return Err(format!("unclosed template placeholder in {template:?}"));
        };
        let path = after[..close].trim();
        let val = resolve_path(path, ctx);
        out.push_str(&value_to_string(&val));
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn resolve_path(path: &str, ctx: &EvalContext<'_>) -> Value {
    let cleaned = path.trim().strip_prefix("{{").and_then(|s| s.strip_suffix("}}")).map(str::trim).unwrap_or_else(|| path.trim());
    let mut parts = cleaned.split('.');
    let Some(root) = parts.next() else { return Value::Null };
    let tail: Vec<&str> = parts.collect();
    match root {
        "inputs" => {
            let Some(key) = tail.first() else { return Value::Null };
            let Some(base) = ctx.inputs.get(*key) else { return Value::Null };
            walk_json(base, &tail[1..])
        }
        "steps" => {
            let Some(sid) = tail.first() else { return Value::Null };
            let Some(base) = ctx.steps.get(*sid) else { return Value::Null };
            walk_json(base, &tail[1..])
        }
        "item_index" => Value::Number((ctx.item.map(|(_, _, idx)| idx).unwrap_or(0) as u64).into()),
        "today_iso" => Value::String(ctx.now.date_naive().format("%Y-%m-%d").to_string()),
        "now_rfc3339" => Value::String(ctx.now.to_rfc3339()),
        "person" => match tail.first().copied() {
            Some("id") => Value::String(ctx.person_id.to_string()),
            Some("name") => Value::String(ctx.person_name.to_string()),
            _ => Value::Null,
        },
        other => match ctx.item {
            Some((var, val, _)) if var == other => walk_json(val, &tail),
            _ => Value::Null,
        },
    }
}

pub fn walk_json(mut cur: &Value, path: &[&str]) -> Value {
    for &seg in path {
        match cur {
            Value::Object(map) => {
                let Some(next) = map.get(seg) else { return Value::Null };
                cur = next;
            }
            Value::Array(arr) => {
                let Ok(idx) = seg.parse::<usize>() else { return Value::Null };
                let Some(next) = arr.get(idx) else { return Value::Null };
                cur = next;
            }
            _ => return Value::Null,
        }
    }
    cur.clone()
}

fn walk_dot(cur: &Value, dot_path: &str) -> Value {
    if dot_path.is_empty() {
        return cur.clone();
    }
    let segs: Vec<&str> = dot_path.split('.').collect();
    walk_json(cur, &segs)
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => serde_json::to_string(v).unwrap_or_default(),
    }
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let trimmed = s.trim().trim_start_matches(['$', '€', '£']).replace(',', "");
            trimmed.parse::<f64>().ok()
        }
        _ => None,
    }
}

fn is_non_empty(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(_) => true,
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

pub fn eval_condition(cond: &Condition, ctx: &EvalContext<'_>) -> Result<bool, String> {
    match cond {
        Condition::Equals { left, right } => Ok(compare_json_eq(&resolve_value(left, ctx)?, &resolve_value(right, ctx)?)),
        Condition::NotEquals { left, right } => Ok(!compare_json_eq(&resolve_value(left, ctx)?, &resolve_value(right, ctx)?)),
        Condition::Exists { value } => Ok(!resolve_value(value, ctx)?.is_null()),
        Condition::NotEmpty { value } => Ok(is_non_empty(&resolve_value(value, ctx)?)),
        Condition::GreaterThan { left, right } => {
            let (l, r) = (resolve_value(left, ctx)?, resolve_value(right, ctx)?);
            Ok(compare_values(&l, &r) == Some(Ordering::Greater))
        }
        Condition::LessThan { left, right } => {
            let (l, r) = (resolve_value(left, ctx)?, resolve_value(right, ctx)?);
            Ok(compare_values(&l, &r) == Some(Ordering::Less))
        }
        Condition::Contains { haystack, needle } => {
            let (h, n) = (resolve_value(haystack, ctx)?, resolve_value(needle, ctx)?);
            Ok(contains_value(&h, &n))
        }
        Condition::ConnectorConnected { connector } => Ok(ctx.connected_connectors.contains(connector)),
        Condition::And { conditions } => {
            for c in conditions {
                if !eval_condition(c, ctx)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Condition::Or { conditions } => {
            for c in conditions {
                if eval_condition(c, ctx)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Condition::Not { condition } => Ok(!eval_condition(condition, ctx)?),
    }
}

fn compare_json_eq(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    if let (Some(fa), Some(fb)) = (value_as_f64(a), value_as_f64(b)) {
        return (fa - fb).abs() < 1e-9;
    }
    false
}

fn compare_values(a: &Value, b: &Value) -> Option<Ordering> {
    if let (Some(fa), Some(fb)) = (value_as_f64(a), value_as_f64(b)) {
        return fa.partial_cmp(&fb);
    }
    match (a, b) {
        (Value::String(sa), Value::String(sb)) => Some(sa.cmp(sb)),
        (Value::Bool(ba), Value::Bool(bb)) => Some(ba.cmp(bb)),
        _ => None,
    }
}

fn contains_value(haystack: &Value, needle: &Value) -> bool {
    match haystack {
        Value::String(s) => s.to_ascii_lowercase().contains(&value_to_string(needle).to_ascii_lowercase()),
        Value::Array(arr) => arr.iter().any(|x| compare_json_eq(x, needle)),
        Value::Object(map) => map.contains_key(&value_to_string(needle)),
        _ => false,
    }
}

fn matches_cmp(val: &Value, cmp: CompareOp, target: &Value) -> bool {
    match cmp {
        CompareOp::Eq => compare_json_eq(val, target),
        CompareOp::Ne => !compare_json_eq(val, target),
        CompareOp::Gt => compare_values(val, target) == Some(Ordering::Greater),
        CompareOp::Gte => matches!(compare_values(val, target), Some(Ordering::Greater | Ordering::Equal)),
        CompareOp::Lt => compare_values(val, target) == Some(Ordering::Less),
        CompareOp::Lte => matches!(compare_values(val, target), Some(Ordering::Less | Ordering::Equal)),
        CompareOp::Contains => contains_value(val, target),
        CompareOp::Exists => !val.is_null(),
        CompareOp::NonEmpty => is_non_empty(val),
    }
}

pub fn eval_transform(op: &TransformOp, raw_source: Value, ctx: &EvalContext<'_>) -> Result<Value, String> {
    let source = resolve_value(&raw_source, ctx)?;
    match op {
        TransformOp::Template => Ok(source),
        TransformOp::Pick { fields } => match source {
            Value::Array(arr) => Ok(Value::Array(arr.into_iter().map(|item| pick_fields(&item, fields)).collect())),
            other => Ok(pick_fields(&other, fields)),
        },
        TransformOp::Filter { field, cmp, value } => {
            let resolved_target = resolve_value(value, ctx)?;
            let arr = as_array_or_empty(source);
            let out: Vec<Value> = arr
                .into_iter()
                .filter(|item| {
                    let field_val = walk_dot(item, field);
                    matches_cmp(&field_val, *cmp, &resolved_target)
                })
                .collect();
            Ok(Value::Array(out))
        }
        TransformOp::Sort { field, descending } => {
            let mut arr = as_array_or_empty(source);
            arr.sort_by(|a, b| {
                let (va, vb) = (walk_dot(a, field), walk_dot(b, field));
                let ord = compare_values(&va, &vb).unwrap_or_else(|| value_to_string(&va).cmp(&value_to_string(&vb)));
                if *descending {
                    ord.reverse()
                } else {
                    ord
                }
            });
            Ok(Value::Array(arr))
        }
        TransformOp::Limit { count } => {
            let mut arr = as_array_or_empty(source);
            arr.truncate(*count);
            Ok(Value::Array(arr))
        }
        TransformOp::Count => match source {
            Value::Array(arr) => Ok(json!(arr.len())),
            Value::Object(map) => Ok(json!(map.len())),
            Value::Null => Ok(json!(0)),
            _ => Ok(json!(1)),
        },
        TransformOp::Flatten => {
            let arr = as_array_or_empty(source);
            let mut out = Vec::new();
            for elem in arr {
                match elem {
                    Value::Null => {}
                    Value::Array(inner) => out.extend(inner),
                    other => out.push(other),
                }
            }
            Ok(Value::Array(out))
        }
        TransformOp::Merge => {
            let arr = as_array_or_empty(source);
            let mut merged = Map::new();
            for item in arr {
                if let Value::Object(map) = item {
                    for (k, v) in map {
                        merged.insert(k, v);
                    }
                }
            }
            Ok(Value::Object(merged))
        }
        TransformOp::AgingBuckets { due_date_field, amount_field, overdue_days_min } => {
            let min_days = match overdue_days_min {
                Some(raw) => value_as_f64(&resolve_value(raw, ctx)?).map(|f| f.round() as i64).unwrap_or(1),
                None => 1,
            };
            Ok(compute_aging_buckets(as_array_or_empty(source), due_date_field, amount_field, min_days, ctx.now.date_naive()))
        }
    }
}

fn as_array_or_empty(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

fn pick_fields(item: &Value, fields: &[String]) -> Value {
    let mut out = Map::new();
    for f in fields {
        let key = f.rsplit('.').next().unwrap_or(f);
        out.insert(key.to_string(), walk_dot(item, f));
    }
    Value::Object(out)
}

fn parse_naive_date(v: &Value) -> Option<NaiveDate> {
    let s = v.as_str()?.trim();
    if s.len() >= 10 {
        if let Ok(d) = NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d") {
            return Some(d);
        }
    }
    DateTime::parse_from_rfc3339(s).ok().map(|dt| dt.date_naive())
}

fn compute_aging_buckets(items: Vec<Value>, due_date_field: &str, amount_field: &str, overdue_days_min: i64, today: NaiveDate) -> Value {
    let mut not_due = Vec::new();
    let mut days_1_30 = Vec::new();
    let mut days_over_30 = Vec::new();
    let mut unknown_due = Vec::new();
    let mut overdue = Vec::new();
    let mut total_amount = 0.0_f64;
    let mut overdue_amount = 0.0_f64;

    for mut item in items {
        let amt = value_as_f64(&walk_dot(&item, amount_field)).unwrap_or(0.0);
        total_amount += amt;
        let due = parse_naive_date(&walk_dot(&item, due_date_field));
        let days_late = due.map(|d| (today - d).num_days());
        if let Some(late) = days_late {
            if let Some(obj) = item.as_object_mut() {
                obj.insert("days_late".into(), json!(late));
            }
            if late >= overdue_days_min {
                overdue_amount += amt;
                overdue.push(item.clone());
            }
            if late <= 0 {
                not_due.push(item);
            } else if late <= 30 {
                days_1_30.push(item);
            } else {
                days_over_30.push(item);
            }
        } else {
            unknown_due.push(item);
        }
    }

    let round2 = |v: f64| (v * 100.0).round() / 100.0;
    json!({
        "as_of": today.format("%Y-%m-%d").to_string(),
        "total_count": not_due.len() + days_1_30.len() + days_over_30.len() + unknown_due.len(),
        "total_amount": round2(total_amount),
        "overdue_count": overdue.len(),
        "overdue_amount": round2(overdue_amount),
        "overdue_days_min": overdue_days_min,
        "overdue": overdue,
        "buckets": {
            "not_due": not_due,
            "days_1_30": days_1_30,
            "days_over_30": days_over_30,
            "unknown_due": unknown_due,
        }
    })
}
