//! QuickBooks Online, brokered (connectors spec, Brokered API connectors). An
//! MCP server over `https://quickbooks.api.intuit.com/v3/company`, run as
//! `/init` in its own microVM for each person. Reads company metadata,
//! invoices, customers and Profit & Loss reports, and saves un-emailed draft
//! invoices (`reach = "self"`). Every tool is classified in
//! `catalog/quickbooks.toml`.

use magnus_brokered_kit::{exchange, https, serve, Failure, Response, Tool};
use serde_json::{json, Value};

const HOST: &str = "quickbooks.api.intuit.com";
const MINOR_VERSION: &str = "73";
const CLIP_CHARS: usize = 180;
const PAGE_MAX: u64 = 50;

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

fn has(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn enc(v: &str) -> String {
    v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn checked_digits(a: &Value, key: &str) -> Result<String, Failure> {
    let raw = a[key].as_str().unwrap_or_default().trim();
    if raw.is_empty() || raw.len() > 32 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Failure::NotDone(format!("{key} must be a numeric QuickBooks ID. Nothing was changed.")));
    }
    Ok(raw.to_string())
}

fn interpret(r: &Response, wrote: bool) -> Result<Value, Failure> {
    let text = String::from_utf8_lossy(&r.body).to_string();
    if r.status == 401 {
        return Err(Failure::NotDone("QuickBooks rejected the sign-in: reconnect QuickBooks and try again. Nothing was changed.".into()));
    }
    if r.status == 429 {
        return Err(Failure::NotDone("QuickBooks is rate-limiting requests. Try again shortly. Nothing was changed.".into()));
    }
    if r.status >= 500 && wrote {
        return Err(Failure::Unknown(format!("QuickBooks returned HTTP {} and whether the invoice was saved is unknown.", r.status)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| {
        let clipped: String = text.chars().take(CLIP_CHARS).collect();
        if wrote {
            Failure::Unknown(format!("QuickBooks returned non-JSON ({clipped}); whether it succeeded is unknown."))
        } else {
            Failure::NotDone(format!("QuickBooks returned non-JSON ({clipped})."))
        }
    })?;
    if r.status >= 400 || v.get("Fault").is_some() {
        let msg: String = v["Fault"]["Error"][0]["Detail"].as_str().or_else(|| v["Fault"]["Error"][0]["Message"].as_str()).unwrap_or(&text).chars().take(CLIP_CHARS).collect();
        return Err(Failure::NotDone(format!("QuickBooks refused this (HTTP {}): {msg}. Nothing was changed.", r.status)));
    }
    Ok(v)
}

fn qbo_call(method: &str, realm_id: &str, tail: &str, token: &str, body: Option<&Value>) -> Result<Value, Failure> {
    let wrote = method != "GET";
    let sep = if tail.contains('?') { '&' } else { '?' };
    let path = format!("/v3/company/{realm_id}{tail}{sep}minorversion={MINOR_VERSION}");
    let s = https(&format!("{HOST}:443")).map_err(|e| Failure::NotDone(format!("{e}. Nothing was changed.")))?;
    let r = exchange(s, method, HOST, &path, token, body).map_err(|e| if wrote { Failure::Unknown(e) } else { Failure::NotDone(e) })?;
    interpret(&r, wrote)
}

fn get_company_info(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let v = qbo_call("GET", &realm, &format!("/companyinfo/{realm}"), t, None)?;
    let info = &v["CompanyInfo"];
    Ok(json!({
        "realm_id": realm,
        "company_name": info["CompanyName"].as_str().unwrap_or_default(),
        "country": info["Country"],
        "fiscal_year_start": info["FiscalYearStartMonth"],
    }))
}

fn invoice_row(inv: &Value) -> Value {
    json!({
        "id": inv["Id"],
        "doc_number": inv["DocNumber"],
        "customer_name": inv["CustomerRef"]["name"],
        "customer_id": inv["CustomerRef"]["value"],
        "total_amt": inv["TotalAmt"],
        "balance": inv["Balance"],
        "txn_date": inv["TxnDate"],
        "due_date": inv["DueDate"],
        "email_status": inv["EmailStatus"],
    })
}

fn list_invoices(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let max = a["max_results"].as_u64().unwrap_or(20).clamp(1, PAGE_MAX);
    let q = format!("SELECT * FROM Invoice ORDERBY MetaData.LastUpdatedTime DESC MAXRESULTS {max}");
    let v = qbo_call("GET", &realm, &format!("/query?query={}", enc(&q)), t, None)?;
    let list: Vec<Value> = v["QueryResponse"]["Invoice"].as_array().into_iter().flatten().map(invoice_row).collect();
    Ok(json!({ "invoices": list }))
}

fn get_invoice(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let id = checked_digits(a, "invoice_id")?;
    let v = qbo_call("GET", &realm, &format!("/invoice/{id}"), t, None)?;
    Ok(invoice_row(&v["Invoice"]))
}

fn list_customers(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let max = a["max_results"].as_u64().unwrap_or(20).clamp(1, PAGE_MAX);
    let clause = match a["search"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(term) => format!(" WHERE DisplayName LIKE '%{}%'", term.replace('\\', "\\\\").replace('\'', "\\'")),
        None => String::new(),
    };
    let q = format!("SELECT * FROM Customer{clause} MAXRESULTS {max}");
    let v = qbo_call("GET", &realm, &format!("/query?query={}", enc(&q)), t, None)?;
    let list: Vec<Value> = v["QueryResponse"]["Customer"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!({ "id": c["Id"], "display_name": c["DisplayName"], "company_name": c["CompanyName"], "balance": c["Balance"] }))
        .collect();
    Ok(json!({ "customers": list }))
}

fn get_profit_and_loss(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let mut qs = Vec::new();
    if let Some(sd) = a["start_date"].as_str().filter(|s| !s.is_empty()) {
        qs.push(format!("start_date={}", enc(sd)));
    }
    if let Some(ed) = a["end_date"].as_str().filter(|s| !s.is_empty()) {
        qs.push(format!("end_date={}", enc(ed)));
    }
    let suffix = if qs.is_empty() { String::new() } else { format!("?{}", qs.join("&")) };
    let v = qbo_call("GET", &realm, &format!("/reports/ProfitAndLoss{suffix}"), t, None)?;
    Ok(json!({ "header": v["Header"], "rows": v["Rows"] }))
}

fn create_draft_invoice(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let customer_id = checked_digits(a, "customer_id")?;
    let lines = a["lines"].as_array().ok_or_else(|| Failure::NotDone("lines must be a non-empty array.".into()))?;
    if lines.is_empty() {
        return Err(Failure::NotDone("lines must include at least one item.".into()));
    }
    let qbo_lines: Vec<Value> = lines
        .iter()
        .map(|l| {
            let amount = l["amount"].as_f64().unwrap_or(0.0);
            json!({
                "Amount": amount,
                "Description": l["description"].as_str().unwrap_or("Service"),
                "DetailType": "SalesItemLineDetail",
                "SalesItemLineDetail": {
                    "Qty": l["quantity"].as_f64().unwrap_or(1.0),
                    "UnitPrice": l["unit_price"].as_f64().unwrap_or(amount),
                }
            })
        })
        .collect();
    let body = json!({
        "CustomerRef": { "value": customer_id },
        "EmailStatus": "NotSet",
        "Line": qbo_lines,
    });
    let v = qbo_call("POST", &realm, "/invoice", t, Some(&body))?;
    Ok(invoice_row(&v["Invoice"]))
}

fn list_accounts(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let max = a["max_results"].as_u64().unwrap_or(50).clamp(1, 200);
    let q = enc(&format!("SELECT * FROM Account MAXRESULTS {max}"));
    let v = qbo_call("GET", &realm, &format!("/query?query={q}"), t, None)?;
    let accounts: Vec<Value> = v["QueryResponse"]["Account"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|ac| json!({ "id": ac["Id"], "name": ac["Name"], "account_type": ac["AccountType"], "current_balance": ac["CurrentBalance"], "active": ac["Active"] }))
        .collect();
    Ok(json!({ "accounts": accounts }))
}

fn list_bills(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let max = a["max_results"].as_u64().unwrap_or(25).clamp(1, 100);
    let q = enc(&format!("SELECT * FROM Bill ORDERBY TxnDate DESC MAXRESULTS {max}"));
    let v = qbo_call("GET", &realm, &format!("/query?query={q}"), t, None)?;
    let bills: Vec<Value> = v["QueryResponse"]["Bill"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| json!({ "id": b["Id"], "vendor": b["VendorRef"]["name"], "txn_date": b["TxnDate"], "due_date": b["DueDate"], "total": b["TotalAmt"], "balance": b["Balance"] }))
        .collect();
    Ok(json!({ "bills": bills }))
}

fn list_payments(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let max = a["max_results"].as_u64().unwrap_or(25).clamp(1, 100);
    let q = enc(&format!("SELECT * FROM Payment ORDERBY TxnDate DESC MAXRESULTS {max}"));
    let v = qbo_call("GET", &realm, &format!("/query?query={q}"), t, None)?;
    let payments: Vec<Value> = v["QueryResponse"]["Payment"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| json!({ "id": p["Id"], "customer": p["CustomerRef"]["name"], "txn_date": p["TxnDate"], "total": p["TotalAmt"], "unapplied": p["UnappliedAmt"] }))
        .collect();
    Ok(json!({ "payments": payments }))
}

fn get_balance_sheet(a: &Value, t: &str) -> Result<Value, Failure> {
    let realm = checked_digits(a, "realm_id")?;
    let mut qs = Vec::new();
    for k in ["start_date", "end_date"] {
        if let Some(d) = a[k].as_str().map(str::trim).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '-')) {
            qs.push(format!("{k}={d}"));
        }
    }
    let suffix = if qs.is_empty() { String::new() } else { format!("?{}", qs.join("&")) };
    let v = qbo_call("GET", &realm, &format!("/reports/BalanceSheet{suffix}"), t, None)?;
    Ok(json!({ "header": v["Header"], "columns": v["Columns"], "rows": v["Rows"] }))
}

fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let num = json!({ "type": "number" });
    let list = json!({ "type": "array", "items": { "type": "object" } });
    let line = obj(json!({ "description": st, "amount": num, "quantity": num, "unit_price": num }), &["description", "amount"]);
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "get_company_info",
            "Read QuickBooks Online company details for `realm_id`.",
            obj(json!({ "realm_id": st }), &["realm_id"]),
            has(json!({ "realm_id": st, "company_name": st }), &["realm_id", "company_name"]),
            get_company_info,
        ),
        tool(
            "list_accounts",
            "List QuickBooks Online chart of accounts for `realm_id`.",
            obj(json!({ "realm_id": st, "max_results": n }), &["realm_id"]),
            has(json!({ "accounts": list }), &["accounts"]),
            list_accounts,
        ),
        tool(
            "list_invoices",
            "List recent QuickBooks Online invoices for `realm_id`.",
            obj(json!({ "realm_id": st, "max_results": n }), &["realm_id"]),
            has(json!({ "invoices": list }), &["invoices"]),
            list_invoices,
        ),
        tool(
            "list_bills",
            "List recent QuickBooks Online vendor bills (accounts payable) for `realm_id`.",
            obj(json!({ "realm_id": st, "max_results": n }), &["realm_id"]),
            has(json!({ "bills": list }), &["bills"]),
            list_bills,
        ),
        tool(
            "list_payments",
            "List recent QuickBooks Online customer payments for `realm_id`.",
            obj(json!({ "realm_id": st, "max_results": n }), &["realm_id"]),
            has(json!({ "payments": list }), &["payments"]),
            list_payments,
        ),
        tool(
            "get_invoice",
            "Read a single QuickBooks Online invoice by `realm_id` and `invoice_id`.",
            obj(json!({ "realm_id": st, "invoice_id": st }), &["realm_id", "invoice_id"]),
            has(json!({ "id": st }), &["id"]),
            get_invoice,
        ),
        tool(
            "list_customers",
            "List or search QuickBooks Online customers for `realm_id`.",
            obj(json!({ "realm_id": st, "search": st, "max_results": n }), &["realm_id"]),
            has(json!({ "customers": list }), &["customers"]),
            list_customers,
        ),
        tool(
            "get_profit_and_loss",
            "Read QuickBooks Online Profit and Loss report for `realm_id` (`start_date`, `end_date` as `YYYY-MM-DD`).",
            obj(json!({ "realm_id": st, "start_date": st, "end_date": st }), &["realm_id"]),
            has(json!({ "header": { "type": "object" } }), &["header"]),
            get_profit_and_loss,
        ),
        tool(
            "get_balance_sheet",
            "Read QuickBooks Online Balance Sheet report for `realm_id` (`start_date`, `end_date` as `YYYY-MM-DD`).",
            obj(json!({ "realm_id": st, "start_date": st, "end_date": st }), &["realm_id"]),
            has(json!({ "header": { "type": "object" } }), &["header"]),
            get_balance_sheet,
        ),
        tool(
            "create_draft_invoice",
            "Save an un-emailed invoice record (`EmailStatus: NotSet`) in QuickBooks Online for `customer_id`. Never emails the customer.",
            obj(json!({ "realm_id": st, "customer_id": st, "lines": { "type": "array", "items": line } }), &["realm_id", "customer_id", "lines"]),
            has(json!({ "id": st }), &["id"]),
            create_draft_invoice,
        ),
    ]
}

fn main() {
    serve("magnus-quickbooks", tools())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnus_brokered_kit::schema;

    #[test]
    fn every_tool_is_classed_in_the_manifest_and_validates_realm_ids() {
        let m: toml::Table = include_str!("../../../catalog/quickbooks.toml").parse().unwrap();
        let classed = m["tools"].as_table().unwrap();
        let reach = m["reach"].as_table().unwrap();
        let mut names: Vec<&str> = classed.keys().map(String::as_str).collect();
        let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
        names.sort();
        listed.sort();
        assert_eq!(names, listed);
        assert_eq!(reach.get("create_draft_invoice").and_then(|v| v.as_str()), Some("self"));
        assert_eq!(checked_digits(&json!({ "realm_id": "91303579922" }), "realm_id").unwrap(), "91303579922");
        assert!(checked_digits(&json!({ "realm_id": "../bad" }), "realm_id").is_err());

        let inv = invoice_row(&json!({ "Id": "145", "TotalAmt": 450.0, "EmailStatus": "NotSet" }));
        let out_schema = tools().into_iter().find(|t| t.name == "create_draft_invoice").unwrap().output;
        schema::check(&out_schema, &inv).unwrap();
    }
}
