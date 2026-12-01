//! Stripe, brokered (connectors spec, Brokered API connectors). An MCP server
//! over `https://api.stripe.com/v1`, run as `/init` in its own microVM for
//! each person. Reads balances, customers, invoices, charges and subscriptions,
//! and creates unsent draft invoices (`auto_advance=false`, `reach = "self"`)
//! without charging cards or emailing customers. Every tool is classified in
//! `catalog/stripe.toml`.

use magnus_brokered_kit::{exchange, https, send, serve, Body, Failure, Response, Tool};
use serde_json::{json, Value};

const HOST: &str = "api.stripe.com";
const CLIP_CHARS: usize = 180;
const PAGE_LIMIT_DEFAULT: u64 = 20;
const PAGE_LIMIT_MAX: u64 = 100;

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

fn has(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn enc(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn checked_id(a: &Value, key: &str, prefix: &str) -> Result<String, Failure> {
    let v = a[key].as_str().unwrap_or_default().trim();
    if v.is_empty() || v.len() > 128 || !v.starts_with(prefix) || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(Failure::NotDone(format!("{key} must be a Stripe ID starting with {prefix} (for example {prefix}123). Nothing was changed.")));
    }
    Ok(v.to_string())
}

fn interpret(r: &Response, wrote: bool) -> Result<Value, Failure> {
    let text = String::from_utf8_lossy(&r.body).to_string();
    if r.status == 401 {
        return Err(Failure::NotDone("Stripe rejected the sign-in: reconnect Stripe and try again. Nothing was changed.".into()));
    }
    if r.status == 429 {
        return Err(Failure::NotDone("Stripe is rate-limiting requests. Try again shortly. Nothing was changed.".into()));
    }
    if r.status >= 500 && wrote {
        return Err(Failure::Unknown(format!("Stripe returned HTTP {} and whether the draft invoice was created is unknown.", r.status)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| {
        let clipped: String = text.chars().take(CLIP_CHARS).collect();
        if wrote {
            Failure::Unknown(format!("Stripe returned non-JSON ({clipped}); whether it succeeded is unknown."))
        } else {
            Failure::NotDone(format!("Stripe returned non-JSON ({clipped})."))
        }
    })?;
    if r.status >= 400 {
        let msg: String = v["error"]["message"].as_str().unwrap_or(&text).chars().take(CLIP_CHARS).collect();
        return Err(Failure::NotDone(format!("Stripe refused this (HTTP {}): {msg}. Nothing was changed.", r.status)));
    }
    Ok(v)
}

fn stripe_get(path: &str, token: &str) -> Result<Value, Failure> {
    let s = https(&format!("{HOST}:443")).map_err(Failure::NotDone)?;
    let r = exchange(s, "GET", HOST, path, token, None).map_err(Failure::NotDone)?;
    interpret(&r, false)
}

fn stripe_post_form(path: &str, pairs: &[(&str, String)], token: &str) -> Result<Value, Failure> {
    let encoded: String = pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
    let s = https(&format!("{HOST}:443")).map_err(|e| Failure::NotDone(format!("{e}. Nothing was changed.")))?;
    let r = send(s, "POST", HOST, path, token, "application/json", Some(Body { kind: "application/x-www-form-urlencoded", bytes: encoded.as_bytes() }))
        .map_err(|e| Failure::Unknown(format!("{e}: whether Stripe created the draft is unknown")))?;
    interpret(&r, true)
}

fn list_query(a: &Value, extra: &[(&str, Option<String>)]) -> String {
    let limit = a["limit"].as_u64().unwrap_or(PAGE_LIMIT_DEFAULT).clamp(1, PAGE_LIMIT_MAX).to_string();
    let mut parts = vec![format!("limit={limit}")];
    if let Some(after) = a["starting_after"].as_str().filter(|s| !s.is_empty()) {
        parts.push(format!("starting_after={}", enc(after)));
    }
    for (k, v) in extra {
        if let Some(val) = v.as_deref().filter(|s| !s.is_empty()) {
            parts.push(format!("{}={}", enc(k), enc(val)));
        }
    }
    format!("?{}", parts.join("&"))
}

fn get_balance(_: &Value, t: &str) -> Result<Value, Failure> {
    let v = stripe_get("/v1/balance", t)?;
    Ok(json!({ "available": v["available"], "pending": v["pending"], "livemode": v["livemode"] }))
}

fn list_customers(a: &Value, t: &str) -> Result<Value, Failure> {
    let email = a["email"].as_str().map(String::from);
    let v = stripe_get(&format!("/v1/customers{}", list_query(a, &[("email", email)])), t)?;
    let items: Vec<Value> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!({ "id": c["id"], "name": c["name"], "email": c["email"], "currency": c["currency"], "created": c["created"] }))
        .collect();
    Ok(json!({ "customers": items, "has_more": v["has_more"] == true }))
}

fn invoice_row(inv: &Value) -> Value {
    json!({
        "id": inv["id"],
        "number": inv["number"],
        "status": inv["status"],
        "customer": inv["customer"],
        "customer_email": inv["customer_email"],
        "amount_due": inv["amount_due"],
        "amount_paid": inv["amount_paid"],
        "currency": inv["currency"],
        "due_date": inv["due_date"],
        "hosted_invoice_url": inv["hosted_invoice_url"],
    })
}

fn list_invoices(a: &Value, t: &str) -> Result<Value, Failure> {
    let status = a["status"].as_str().map(String::from);
    let customer = a["customer"].as_str().map(String::from);
    let v = stripe_get(&format!("/v1/invoices{}", list_query(a, &[("status", status), ("customer", customer)])), t)?;
    let items: Vec<Value> = v["data"].as_array().into_iter().flatten().map(invoice_row).collect();
    Ok(json!({ "invoices": items, "has_more": v["has_more"] == true }))
}

fn get_invoice(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "invoice_id", "in_")?;
    let v = stripe_get(&format!("/v1/invoices/{}", enc(&id)), t)?;
    Ok(invoice_row(&v))
}

fn list_charges(a: &Value, t: &str) -> Result<Value, Failure> {
    let customer = a["customer"].as_str().map(String::from);
    let v = stripe_get(&format!("/v1/charges{}", list_query(a, &[("customer", customer)])), t)?;
    let items: Vec<Value> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!({ "id": c["id"], "amount": c["amount"], "currency": c["currency"], "status": c["status"], "paid": c["paid"], "refunded": c["refunded"], "created": c["created"] }))
        .collect();
    Ok(json!({ "charges": items, "has_more": v["has_more"] == true }))
}

fn list_subscriptions(a: &Value, t: &str) -> Result<Value, Failure> {
    let status = a["status"].as_str().map(String::from);
    let customer = a["customer"].as_str().map(String::from);
    let v = stripe_get(&format!("/v1/subscriptions{}", list_query(a, &[("status", status), ("customer", customer)])), t)?;
    let items: Vec<Value> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| json!({ "id": s["id"], "customer": s["customer"], "status": s["status"], "current_period_end": s["current_period_end"], "cancel_at_period_end": s["cancel_at_period_end"] }))
        .collect();
    Ok(json!({ "subscriptions": items, "has_more": v["has_more"] == true }))
}

fn create_draft_invoice(a: &Value, t: &str) -> Result<Value, Failure> {
    let customer = checked_id(a, "customer", "cus_")?;
    let mut pairs = vec![("customer", customer), ("auto_advance", "false".to_string())];
    if let Some(desc) = a["description"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        pairs.push(("description", desc.to_string()));
    }
    if let Some(currency) = a["currency"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        pairs.push(("currency", currency.to_lowercase()));
    }
    let v = stripe_post_form("/v1/invoices", &pairs, t)?;
    Ok(invoice_row(&v))
}

fn get_customer(a: &Value, t: &str) -> Result<Value, Failure> {
    let id = checked_id(a, "customer_id", "cus_")?;
    let c = stripe_get(&format!("/v1/customers/{id}"), t)?;
    Ok(json!({ "id": c["id"], "name": c["name"], "email": c["email"], "balance": c["balance"], "currency": c["currency"], "created": c["created"] }))
}

fn list_disputes(a: &Value, t: &str) -> Result<Value, Failure> {
    let qs = list_query(a, &[]);
    let v = stripe_get(&format!("/v1/disputes{qs}"), t)?;
    let disputes: Vec<Value> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| json!({ "id": d["id"], "charge": d["charge"], "amount": d["amount"], "currency": d["currency"], "reason": d["reason"], "status": d["status"], "created": d["created"] }))
        .collect();
    Ok(json!({ "disputes": disputes, "has_more": v["has_more"] == true }))
}

fn list_refunds(a: &Value, t: &str) -> Result<Value, Failure> {
    let qs = list_query(a, &[]);
    let v = stripe_get(&format!("/v1/refunds{qs}"), t)?;
    let refunds: Vec<Value> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!({ "id": r["id"], "charge": r["charge"], "amount": r["amount"], "currency": r["currency"], "reason": r["reason"], "status": r["status"], "created": r["created"] }))
        .collect();
    Ok(json!({ "refunds": refunds, "has_more": v["has_more"] == true }))
}

fn list_payouts(a: &Value, t: &str) -> Result<Value, Failure> {
    let status = a["status"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let qs = list_query(a, &[("status", status)]);
    let v = stripe_get(&format!("/v1/payouts{qs}"), t)?;
    let payouts: Vec<Value> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| json!({ "id": p["id"], "amount": p["amount"], "currency": p["currency"], "status": p["status"], "arrival_date": p["arrival_date"], "created": p["created"] }))
        .collect();
    Ok(json!({ "payouts": payouts, "has_more": v["has_more"] == true }))
}

fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let b = json!({ "type": "boolean" });
    let list = json!({ "type": "array", "items": { "type": "object" } });
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "get_balance",
            "Read the Stripe account's available and pending balances by currency.",
            obj(json!({}), &[]),
            has(json!({ "available": list, "pending": list }), &["available", "pending"]),
            get_balance,
        ),
        tool(
            "list_customers",
            "List Stripe customers, optionally filtered by `email`.",
            obj(json!({ "email": st, "limit": n, "starting_after": st }), &[]),
            has(json!({ "customers": list, "has_more": b }), &["customers", "has_more"]),
            list_customers,
        ),
        tool(
            "get_customer",
            "Read one Stripe customer by `customer_id` (`cus_...`).",
            obj(json!({ "customer_id": st }), &["customer_id"]),
            has(json!({ "id": st }), &["id"]),
            get_customer,
        ),
        tool(
            "list_invoices",
            "List Stripe invoices, optionally filtered by `status` (draft, open, paid, uncollectible, void) or `customer`.",
            obj(json!({ "status": st, "customer": st, "limit": n, "starting_after": st }), &[]),
            has(json!({ "invoices": list, "has_more": b }), &["invoices", "has_more"]),
            list_invoices,
        ),
        tool(
            "get_invoice",
            "Read a single Stripe invoice by `invoice_id` (`in_...`).",
            obj(json!({ "invoice_id": st }), &["invoice_id"]),
            has(json!({ "id": st, "status": st }), &["id", "status"]),
            get_invoice,
        ),
        tool(
            "list_charges",
            "List recent Stripe charges, optionally filtered by `customer`.",
            obj(json!({ "customer": st, "limit": n, "starting_after": st }), &[]),
            has(json!({ "charges": list, "has_more": b }), &["charges", "has_more"]),
            list_charges,
        ),
        tool(
            "list_subscriptions",
            "List Stripe subscriptions, optionally filtered by `status` or `customer`.",
            obj(json!({ "status": st, "customer": st, "limit": n, "starting_after": st }), &[]),
            has(json!({ "subscriptions": list, "has_more": b }), &["subscriptions", "has_more"]),
            list_subscriptions,
        ),
        tool(
            "list_disputes",
            "List Stripe charge disputes.",
            obj(json!({ "limit": n, "starting_after": st }), &[]),
            has(json!({ "disputes": list, "has_more": b }), &["disputes", "has_more"]),
            list_disputes,
        ),
        tool(
            "list_refunds",
            "List Stripe refunds.",
            obj(json!({ "limit": n, "starting_after": st }), &[]),
            has(json!({ "refunds": list, "has_more": b }), &["refunds", "has_more"]),
            list_refunds,
        ),
        tool(
            "list_payouts",
            "List Stripe bank payouts, optionally filtered by `status`.",
            obj(json!({ "status": st, "limit": n, "starting_after": st }), &[]),
            has(json!({ "payouts": list, "has_more": b }), &["payouts", "has_more"]),
            list_payouts,
        ),
        tool(
            "create_draft_invoice",
            "Create an unfinalized draft invoice (`auto_advance=false`) for `customer` (`cus_...`). Never charges a payment method or emails the customer.",
            obj(json!({ "customer": st, "description": st, "currency": st }), &["customer"]),
            has(json!({ "id": st, "status": st }), &["id", "status"]),
            create_draft_invoice,
        ),
    ]
}

fn main() {
    serve("magnus-stripe", tools())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnus_brokered_kit::schema;

    #[test]
    fn every_tool_is_classed_in_the_manifest_and_validates_ids() {
        let m: toml::Table = include_str!("../../../catalog/stripe.toml").parse().unwrap();
        let classed = m["tools"].as_table().unwrap();
        let reach = m["reach"].as_table().unwrap();
        let mut names: Vec<&str> = classed.keys().map(String::as_str).collect();
        let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
        names.sort();
        listed.sort();
        assert_eq!(names, listed);
        assert_eq!(reach.get("create_draft_invoice").and_then(|v| v.as_str()), Some("self"));
        assert_eq!(checked_id(&json!({ "invoice_id": "in_1AbCdEf" }), "invoice_id", "in_").unwrap(), "in_1AbCdEf");
        assert!(checked_id(&json!({ "invoice_id": "cus_wrong" }), "invoice_id", "in_").is_err());

        let inv = invoice_row(&json!({ "id": "in_1", "status": "draft", "amount_due": 2500, "currency": "usd" }));
        let out_schema = tools().into_iter().find(|t| t.name == "create_draft_invoice").unwrap().output;
        schema::check(&out_schema, &inv).unwrap();
    }
}
