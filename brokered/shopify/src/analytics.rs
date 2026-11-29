//! The store's sales in totals and trends, by ShopifyQL (`shopifyqlQuery`,
//! which needs `read_reports`). Never a customer: a query that names who
//! bought is refused, and any column about a person is left out.

use crate::store::{clip, Gql};
use magnus_brokered_kit::Failure;
use serde_json::{json, Value};

/// The most rows one answer holds.
const ROWS_MOST: usize = 1000;
/// The most a query may be.
const QUERY_CHARS_MOST: usize = 2000;

/// Words that name a person, or where they are, in a query or a column.
const ABOUT_A_PERSON: [&str; 14] = [
    "customer_name",
    "customer_email",
    "customer_phone",
    "customer_id",
    "email",
    "phone",
    "first_name",
    "last_name",
    "address",
    "street",
    "zip",
    "postal",
    "shipping_name",
    "billing_name",
];

/// Whether a ShopifyQL word or column names a person or where they are.
pub fn about_a_person(word: &str) -> bool {
    let w = word.to_ascii_lowercase();
    ABOUT_A_PERSON.iter().any(|p| w.contains(p)) || w == "customer"
}

const QUERY: &str = "query($q: String!) { shopifyqlQuery(query: $q) { tableData { columns { name dataType displayName } rows } parseErrors } }";

/// Run a ShopifyQL query, as `FROM sales SHOW total_sales GROUP BY month
/// SINCE -12m ORDER BY month`: its columns and rows.
pub fn run(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let q = a["query"].as_str().unwrap_or_default().trim();
    if q.is_empty() || q.chars().count() > QUERY_CHARS_MOST {
        return Err(Failure::NotDone(format!(
            "A ShopifyQL query is up to {QUERY_CHARS_MOST} characters, as FROM sales SHOW total_sales GROUP BY month SINCE -12m. Nothing was read."
        )));
    }
    if let Some(w) = q.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).find(|w| about_a_person(w)) {
        return Err(Failure::NotDone(format!(
            "This reads the store's totals and trends, never who bought: {w} names a person. Ask for totals, by day, product or channel. Nothing was read."
        )));
    }
    let d = gql(QUERY, json!({ "q": q }))?;
    let r = &d["shopifyqlQuery"];
    let errors: Vec<&str> = r["parseErrors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !errors.is_empty() || r["tableData"].is_null() {
        let why = if errors.is_empty() { "it gave no table".to_string() } else { clip(&errors.join("; ")) };
        return Err(Failure::NotDone(format!("ShopifyQL could not run the query: {why}. Nothing was read.")));
    }
    let t = &r["tableData"];
    let mut left_out = vec![];
    let columns: Vec<Value> = t["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| {
            let name = c["name"].as_str().unwrap_or_default();
            let keep = !about_a_person(name);
            if !keep {
                left_out.push(name.to_string());
            }
            keep
        })
        .map(|c| json!({ "name": c["name"], "type": c["dataType"], "display_name": c["displayName"] }))
        .collect();
    let all = t["rows"].as_array().cloned().unwrap_or_default();
    let rows: Vec<Value> = all
        .iter()
        .take(ROWS_MOST)
        .map(|row| match row {
            Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| !about_a_person(k)).map(|(k, v)| (k.clone(), v.clone())).collect()),
            // Rows as arrays, in the columns' order: the ones kept.
            Value::Array(cells) => {
                let names: Vec<&str> = t["columns"].as_array().into_iter().flatten().map(|c| c["name"].as_str().unwrap_or_default()).collect();
                json!(cells.iter().zip(names.iter().chain(std::iter::repeat(&""))).filter(|(_, n)| !about_a_person(n)).map(|(v, _)| v.clone()).collect::<Vec<_>>())
            }
            other => other.clone(),
        })
        .collect();
    Ok(json!({ "columns": columns, "rows": rows, "complete": all.len() <= ROWS_MOST, "left_out": left_out }))
}
