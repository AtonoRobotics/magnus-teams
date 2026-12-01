//! Xero, brokered (connectors spec, Brokered API connectors). An MCP server
//! over `https://api.xero.com` (`/connections` + `/api.xro/2.0`), run as `/init`
//! in its own microVM for each person. Reads organisations, invoices, contacts
//! and Profit & Loss reports, and creates draft invoices (`Status: "DRAFT"`,
//! `reach = "self"`). Every tool is classified in `catalog/xero.toml`.

use magnus_brokered_kit::{exchange, https, serve, Failure, Response, Tool};
use serde_json::{json, Value};
use std::io::{Read, Write};

const HOST: &str = "api.xero.com";
const CLIP_CHARS: usize = 180;

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

fn has(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn enc(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn checked_uuid(v: &str, label: &str) -> Result<String, Failure> {
    let trimmed = v.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err(Failure::NotDone(format!("{label} must be a valid Xero UUID. Nothing was changed.")));
    }
    Ok(trimmed.to_string())
}

fn interpret(r: &Response, wrote: bool) -> Result<Value, Failure> {
    let text = String::from_utf8_lossy(&r.body).to_string();
    if r.status == 401 {
        return Err(Failure::NotDone("Xero rejected the sign-in: reconnect Xero and try again. Nothing was changed.".into()));
    }
    if r.status == 429 {
        return Err(Failure::NotDone("Xero is rate-limiting requests. Try again shortly. Nothing was changed.".into()));
    }
    if r.status >= 500 && wrote {
        return Err(Failure::Unknown(format!("Xero returned HTTP {} and whether the draft invoice was created is unknown.", r.status)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| {
        let clipped: String = text.chars().take(CLIP_CHARS).collect();
        if wrote {
            Failure::Unknown(format!("Xero returned non-JSON ({clipped}); whether it succeeded is unknown."))
        } else {
            Failure::NotDone(format!("Xero returned non-JSON ({clipped})."))
        }
    })?;
    if r.status >= 400 {
        let msg: String = v["Detail"].as_str().or_else(|| v["Message"].as_str()).unwrap_or(&text).chars().take(CLIP_CHARS).collect();
        return Err(Failure::NotDone(format!("Xero refused this (HTTP {}): {msg}. Nothing was changed.", r.status)));
    }
    Ok(v)
}

fn fetch_connections(token: &str) -> Result<Vec<Value>, Failure> {
    let s = https(&format!("{HOST}:443")).map_err(Failure::NotDone)?;
    let r = exchange(s, "GET", HOST, "/connections", token, None).map_err(Failure::NotDone)?;
    let v = interpret(&r, false)?;
    Ok(v.as_array().cloned().unwrap_or_default())
}

fn resolve_tenant(a: &Value, token: &str) -> Result<String, Failure> {
    if let Some(tid) = a["tenant_id"].as_str().filter(|s| !s.trim().is_empty()) {
        return checked_uuid(tid, "tenant_id");
    }
    let conns = fetch_connections(token)?;
    conns
        .first()
        .and_then(|c| c["tenantId"].as_str())
        .ok_or_else(|| Failure::NotDone("No Xero organisation is connected to this sign-in.".into()))
        .and_then(|tid| checked_uuid(tid, "tenantId"))
}

fn xero_call(method: &str, path: &str, tenant_id: &str, token: &str, body: Option<&Value>) -> Result<Value, Failure> {
    let wrote = method != "GET";
    let mut s = https(&format!("{HOST}:443")).map_err(|e| Failure::NotDone(format!("{e}. Nothing was changed.")))?;
    let payload = body.map(Value::to_string);
    let len = payload.as_ref().map_or(0, String::len);
    let mut req = format!(
        "{method} /api.xro/2.0{path} HTTP/1.1\r\nHost: {HOST}\r\nAuthorization: Bearer {token}\r\nxero-tenant-id: {tenant_id}\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {len}\r\n"
    );
    if payload.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    if let Some(p) = &payload {
        bytes.extend_from_slice(p.as_bytes());
    }
    s.write_all(&bytes).and_then(|_| s.flush()).map_err(|e| if wrote { Failure::Unknown(e.to_string()) } else { Failure::NotDone(e.to_string()) })?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| Failure::NotDone("Xero returned an empty response.".into()))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u16 = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(502);
    interpret(&Response { status, head, body: raw[split + 4..].to_vec() }, wrote)
}

fn list_organisations(_: &Value, t: &str) -> Result<Value, Failure> {
    let conns = fetch_connections(t)?;
    let orgs: Vec<Value> = conns.iter().map(|c| json!({ "tenant_id": c["tenantId"], "tenant_name": c["tenantName"], "tenant_type": c["tenantType"] })).collect();
    Ok(json!({ "organisations": orgs }))
}

fn invoice_row(i: &Value) -> Value {
    json!({
        "invoice_id": i["InvoiceID"],
        "invoice_number": i["InvoiceNumber"],
        "type": i["Type"],
        "status": i["Status"],
        "contact_name": i["Contact"]["Name"],
        "total": i["Total"],
        "amount_due": i["AmountDue"],
        "currency_code": i["CurrencyCode"],
        "date": i["DateString"],
        "due_date": i["DueDateString"],
    })
}

fn list_invoices(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let page = a["page"].as_u64().unwrap_or(1).max(1);
    let mut qs = format!("?page={page}");
    if let Some(st) = a["status"].as_str().filter(|s| !s.is_empty()) {
        qs.push_str(&format!("&Statuses={}", enc(st)));
    }
    let v = xero_call("GET", &format!("/Invoices{qs}"), &tid, t, None)?;
    let list: Vec<Value> = v["Invoices"].as_array().into_iter().flatten().map(invoice_row).collect();
    Ok(json!({ "invoices": list }))
}

fn get_invoice(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let id = checked_uuid(a["invoice_id"].as_str().unwrap_or_default(), "invoice_id")?;
    let v = xero_call("GET", &format!("/Invoices/{}", enc(&id)), &tid, t, None)?;
    let inv = v["Invoices"].as_array().and_then(|arr| arr.first()).ok_or_else(|| Failure::NotDone("Invoice not found in Xero.".into()))?;
    Ok(invoice_row(inv))
}

fn list_contacts(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let page = a["page"].as_u64().unwrap_or(1).max(1);
    let mut qs = format!("?page={page}");
    if let Some(search) = a["search"].as_str().filter(|s| !s.trim().is_empty()) {
        qs.push_str(&format!("&searchTerm={}", enc(search.trim())));
    }
    let v = xero_call("GET", &format!("/Contacts{qs}"), &tid, t, None)?;
    let list: Vec<Value> = v["Contacts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!({ "contact_id": c["ContactID"], "name": c["Name"], "email": c["EmailAddress"], "is_customer": c["IsCustomer"], "is_supplier": c["IsSupplier"] }))
        .collect();
    Ok(json!({ "contacts": list }))
}

fn get_profit_and_loss(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let mut qs = Vec::new();
    if let Some(from) = a["from_date"].as_str().filter(|s| !s.is_empty()) {
        qs.push(format!("fromDate={}", enc(from)));
    }
    if let Some(to) = a["to_date"].as_str().filter(|s| !s.is_empty()) {
        qs.push(format!("toDate={}", enc(to)));
    }
    let suffix = if qs.is_empty() { String::new() } else { format!("?{}", qs.join("&")) };
    let v = xero_call("GET", &format!("/Reports/ProfitAndLoss{suffix}"), &tid, t, None)?;
    Ok(json!({ "reports": v["Reports"].as_array().cloned().unwrap_or_default() }))
}

fn create_draft_invoice(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let contact_id = checked_uuid(a["contact_id"].as_str().unwrap_or_default(), "contact_id")?;
    let lines = a["line_items"].as_array().ok_or_else(|| Failure::NotDone("line_items must be a non-empty array.".into()))?;
    if lines.is_empty() {
        return Err(Failure::NotDone("line_items must contain at least one item.".into()));
    }
    let formatted_lines: Vec<Value> = lines
        .iter()
        .map(|l| {
            json!({
                "Description": l["description"].as_str().unwrap_or("Item"),
                "Quantity": l["quantity"].as_f64().unwrap_or(1.0),
                "UnitAmount": l["unit_amount"].as_f64().unwrap_or(0.0),
                "AccountCode": l["account_code"].as_str().unwrap_or("200"),
            })
        })
        .collect();
    let payload = json!({
        "Invoices": [{
            "Type": "ACCREC",
            "Status": "DRAFT",
            "Contact": { "ContactID": contact_id },
            "LineItems": formatted_lines,
        }]
    });
    let v = xero_call("POST", "/Invoices", &tid, t, Some(&payload))?;
    let inv = v["Invoices"].as_array().and_then(|arr| arr.first()).ok_or_else(|| Failure::Unknown("Xero returned no created draft invoice.".into()))?;
    Ok(invoice_row(inv))
}

fn list_accounts(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let v = xero_call("GET", "/Accounts", &tid, t, None)?;
    let accounts: Vec<Value> = v["Accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|ac| json!({ "account_id": ac["AccountID"], "code": ac["Code"], "name": ac["Name"], "type": ac["Type"], "status": ac["Status"] }))
        .collect();
    Ok(json!({ "accounts": accounts }))
}

fn list_bills(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let page = a["page"].as_u64().unwrap_or(1).clamp(1, 100);
    let mut path = format!("/Invoices?where=Type%3D%3D%22ACCPAY%22&page={page}");
    if let Some(status) = a["status"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        if !status.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            return Err(Failure::NotDone("status must be an uppercase Xero status (DRAFT, SUBMITTED, AUTHORISED, PAID).".into()));
        }
        path.push_str(&format!("&Statuses={status}"));
    }
    let v = xero_call("GET", &path, &tid, t, None)?;
    let bills: Vec<Value> = v["Invoices"].as_array().into_iter().flatten().map(invoice_row).collect();
    Ok(json!({ "bills": bills }))
}

fn list_payments(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let page = a["page"].as_u64().unwrap_or(1).clamp(1, 100);
    let v = xero_call("GET", &format!("/Payments?page={page}"), &tid, t, None)?;
    let payments: Vec<Value> = v["Payments"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            json!({
                "payment_id": p["PaymentID"],
                "date": p["DateString"].as_str().or_else(|| p["Date"].as_str()),
                "amount": p["Amount"],
                "status": p["Status"],
                "reference": p["Reference"],
                "invoice_id": p["Invoice"]["InvoiceID"],
                "invoice_number": p["Invoice"]["InvoiceNumber"],
            })
        })
        .collect();
    Ok(json!({ "payments": payments }))
}

fn get_balance_sheet(a: &Value, t: &str) -> Result<Value, Failure> {
    let tid = resolve_tenant(a, t)?;
    let suffix = a["date"].as_str().map(str::trim).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '-')).map(|d| format!("?date={d}")).unwrap_or_default();
    let v = xero_call("GET", &format!("/Reports/BalanceSheet{suffix}"), &tid, t, None)?;
    Ok(json!({ "reports": v["Reports"].as_array().cloned().unwrap_or_default() }))
}

fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let num = json!({ "type": "number" });
    let list = json!({ "type": "array", "items": { "type": "object" } });
    let line_item = obj(json!({ "description": st, "quantity": num, "unit_amount": num, "account_code": st }), &["description", "unit_amount"]);
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "list_organisations",
            "List Xero organisations connected to this sign-in (`tenant_id`, `tenant_name`).",
            obj(json!({}), &[]),
            has(json!({ "organisations": list }), &["organisations"]),
            list_organisations,
        ),
        tool(
            "list_accounts",
            "List Xero chart of accounts (`account_id`, `code`, `name`, `type`).",
            obj(json!({ "tenant_id": st }), &[]),
            has(json!({ "accounts": list }), &["accounts"]),
            list_accounts,
        ),
        tool(
            "list_invoices",
            "List Xero invoices, optionally filtered by `status` (DRAFT, SUBMITTED, AUTHORISED, PAID).",
            obj(json!({ "tenant_id": st, "status": st, "page": n }), &[]),
            has(json!({ "invoices": list }), &["invoices"]),
            list_invoices,
        ),
        tool(
            "list_bills",
            "List Xero supplier bills (accounts payable), optionally filtered by `status`.",
            obj(json!({ "tenant_id": st, "status": st, "page": n }), &[]),
            has(json!({ "bills": list }), &["bills"]),
            list_bills,
        ),
        tool("list_payments", "List recorded Xero payments.", obj(json!({ "tenant_id": st, "page": n }), &[]), has(json!({ "payments": list }), &["payments"]), list_payments),
        tool(
            "get_invoice",
            "Read one Xero invoice by `invoice_id`.",
            obj(json!({ "tenant_id": st, "invoice_id": st }), &["invoice_id"]),
            has(json!({ "invoice_id": st, "status": st }), &["invoice_id", "status"]),
            get_invoice,
        ),
        tool(
            "list_contacts",
            "List or search Xero customer and supplier contacts.",
            obj(json!({ "tenant_id": st, "search": st, "page": n }), &[]),
            has(json!({ "contacts": list }), &["contacts"]),
            list_contacts,
        ),
        tool(
            "get_profit_and_loss",
            "Read Xero's Profit and Loss report for an optional `from_date` / `to_date` (`YYYY-MM-DD`).",
            obj(json!({ "tenant_id": st, "from_date": st, "to_date": st }), &[]),
            has(json!({ "reports": list }), &["reports"]),
            get_profit_and_loss,
        ),
        tool(
            "get_balance_sheet",
            "Read Xero's Balance Sheet report as of an optional `date` (`YYYY-MM-DD`).",
            obj(json!({ "tenant_id": st, "date": st }), &[]),
            has(json!({ "reports": list }), &["reports"]),
            get_balance_sheet,
        ),
        tool(
            "create_draft_invoice",
            "Create an unsent DRAFT accounts-receivable invoice in Xero (`Status: DRAFT`). Never emails the customer.",
            obj(json!({ "tenant_id": st, "contact_id": st, "line_items": { "type": "array", "items": line_item } }), &["contact_id", "line_items"]),
            has(json!({ "invoice_id": st, "status": st }), &["invoice_id", "status"]),
            create_draft_invoice,
        ),
    ]
}

fn main() {
    serve("magnus-xero", tools())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnus_brokered_kit::schema;

    #[test]
    fn every_tool_is_classed_in_the_manifest_and_validates_uuids() {
        let m: toml::Table = include_str!("../../../catalog/xero.toml").parse().unwrap();
        let classed = m["tools"].as_table().unwrap();
        let reach = m["reach"].as_table().unwrap();
        let mut names: Vec<&str> = classed.keys().map(String::as_str).collect();
        let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
        names.sort();
        listed.sort();
        assert_eq!(names, listed);
        assert_eq!(reach.get("create_draft_invoice").and_then(|v| v.as_str()), Some("self"));
        assert_eq!(checked_uuid("297c2dc5-cc47-4afd-8ec8-74990b8761e9", "id").unwrap(), "297c2dc5-cc47-4afd-8ec8-74990b8761e9");
        assert!(checked_uuid("../bad", "id").is_err());

        let inv = invoice_row(&json!({ "InvoiceID": "297c2dc5-cc47-4afd-8ec8-74990b8761e9", "Status": "DRAFT" }));
        let out_schema = tools().into_iter().find(|t| t.name == "create_draft_invoice").unwrap().output;
        schema::check(&out_schema, &inv).unwrap();
    }
}
