//! Orders, without the people who placed them: no customer, address,
//! email or phone is asked for or answered.

use crate::store::{first, gid, money, next, Gql};
use magnus_brokered_kit::Failure;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The most orders one page holds (Shopify's limit).
const ORDERS_PAGE: u64 = 250;
/// The most orders one summary reads: four pages.
const SUMMARY_MOST: usize = 1000;
/// The most orders one list page holds.
const LIST_MOST: u64 = 50;
/// The days a summary covers unless asked otherwise, and the most it can:
/// a sign-in without `read_all_orders` sees the last 60 days.
const SUMMARY_DAYS: u64 = 30;
const SUMMARY_DAYS_MOST: u64 = 60;
/// The most line items one order is read with.
const LINES_MOST: u64 = 100;
const SECONDS_PER_DAY: u64 = 86_400;

const ORDER_FIELDS: &str =
    "id name createdAt cancelledAt displayFinancialStatus displayFulfillmentStatus subtotalLineItemsQuantity totalPriceSet { shopMoney { amount currencyCode } }";

fn row(o: &Value) -> Value {
    json!({
        "id": o["id"], "name": o["name"], "created_at": o["createdAt"], "cancelled_at": o["cancelledAt"],
        "financial_status": o["displayFinancialStatus"], "fulfillment_status": o["displayFulfillmentStatus"],
        "items": o["subtotalLineItemsQuantity"], "total": money(&o["totalPriceSet"]["shopMoney"]),
    })
}

/// The newest orders, or those matching a search (Shopify's order search
/// syntax: `financial_status:paid`, `created_at:>2026-11-01`).
pub fn list_orders(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let q = format!("query($first: Int!, $query: String, $after: String) {{ orders(first: $first, query: $query, after: $after, sortKey: CREATED_AT, reverse: true) {{ nodes {{ {ORDER_FIELDS} }} pageInfo {{ hasNextPage endCursor }} }} }}");
    let d = gql(&q, json!({ "first": first(a, 20, LIST_MOST), "query": crate::store::filter(a), "after": a["cursor"] }))?;
    let rows: Vec<Value> = d["orders"]["nodes"].as_array().into_iter().flatten().map(row).collect();
    Ok(json!({ "orders": rows, "next_cursor": next(&d["orders"]["pageInfo"]) }))
}

/// One order: its totals, statuses and what was bought.
pub fn get_order(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let id = gid(a, "Order")?;
    let q = format!("query($id: ID!, $lines: Int!) {{ order(id: $id) {{ {ORDER_FIELDS} subtotalPriceSet {{ shopMoney {{ amount currencyCode }} }} lineItems(first: $lines) {{ nodes {{ title variantTitle sku quantity originalUnitPriceSet {{ shopMoney {{ amount currencyCode }} }} }} }} }} }}");
    let d = gql(&q, json!({ "id": id, "lines": LINES_MOST }))?;
    let o = &d["order"];
    if o.is_null() {
        return Err(Failure::NotDone(format!("The store has no order {id} it lets this sign-in see (orders older than 60 days need more access). Nothing was read.")));
    }
    let mut r = row(o);
    r["subtotal"] = money(&o["subtotalPriceSet"]["shopMoney"]);
    r["lines"] = json!(o["lineItems"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| json!({ "title": l["title"], "variant": l["variantTitle"], "sku": l["sku"], "quantity": l["quantity"], "unit_price": money(&l["originalUnitPriceSet"]["shopMoney"]) }))
        .collect::<Vec<_>>());
    Ok(r)
}

/// The civil date (`YYYY-MM-DD`) `days` after 1970-01-01 (Howard
/// Hinnant's algorithm).
pub fn date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn today() -> i64 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (secs / SECONDS_PER_DAY) as i64
}

/// The orders of the last `days` days in totals: how many, what they came
/// to, items sold, by payment and fulfilment status and by day. Cancelled
/// orders are counted apart and left out of the totals.
pub fn summary(a: &Value, gql: Gql) -> Result<Value, Failure> {
    summary_since(a, gql, today())
}

pub fn summary_since(a: &Value, gql: Gql, today: i64) -> Result<Value, Failure> {
    let days = a["days"].as_u64().unwrap_or(SUMMARY_DAYS).clamp(1, SUMMARY_DAYS_MOST);
    let since = date(today - days as i64 + 1);
    let q = format!("query($first: Int!, $query: String, $after: String) {{ orders(first: $first, query: $query, after: $after, sortKey: CREATED_AT) {{ nodes {{ {ORDER_FIELDS} }} pageInfo {{ hasNextPage endCursor }} }} }}");
    let mut after = Value::Null;
    let mut orders: Vec<Value> = vec![];
    let mut complete = true;
    loop {
        let d = gql(&q, json!({ "first": ORDERS_PAGE, "query": format!("created_at:>={since}"), "after": after }))?;
        orders.extend(d["orders"]["nodes"].as_array().cloned().unwrap_or_default());
        after = next(&d["orders"]["pageInfo"]);
        if after.is_null() {
            break;
        }
        if orders.len() >= SUMMARY_MOST {
            complete = false;
            break;
        }
    }
    let mut total = 0f64;
    let (mut counted, mut cancelled, mut items) = (0u64, 0u64, 0i64);
    let mut currency: Option<String> = None;
    let mut by_financial: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_fulfilment: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_day: BTreeMap<String, (u64, f64)> = BTreeMap::new();
    for o in &orders {
        if !o["cancelledAt"].is_null() {
            cancelled += 1;
            continue;
        }
        counted += 1;
        let m = &o["totalPriceSet"]["shopMoney"];
        let amount: f64 = m["amount"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        total += amount;
        currency = currency.or_else(|| m["currencyCode"].as_str().map(String::from));
        items += o["subtotalLineItemsQuantity"].as_i64().unwrap_or(0);
        *by_financial.entry(o["displayFinancialStatus"].as_str().unwrap_or("UNKNOWN").to_string()).or_default() += 1;
        *by_fulfilment.entry(o["displayFulfillmentStatus"].as_str().unwrap_or("UNKNOWN").to_string()).or_default() += 1;
        let day = o["createdAt"].as_str().and_then(|t| t.get(..10)).unwrap_or("unknown").to_string();
        let e = by_day.entry(day).or_default();
        e.0 += 1;
        e.1 += amount;
    }
    let cents = |x: f64| format!("{:.2}", x);
    let counts = |m: BTreeMap<String, u64>| Value::Object(m.into_iter().map(|(k, v)| (k, json!(v))).collect::<Map<_, _>>());
    Ok(json!({
        "since": since, "days": days, "orders": counted, "cancelled": cancelled, "items": items,
        "total": cents(total), "average": if counted > 0 { json!(cents(total / counted as f64)) } else { Value::Null },
        "currency": currency, "by_financial_status": counts(by_financial), "by_fulfillment_status": counts(by_fulfilment),
        "by_day": by_day.into_iter().map(|(d, (n, t))| json!({ "date": d, "orders": n, "total": cents(t) })).collect::<Vec<_>>(),
        "complete": complete,
    }))
}
