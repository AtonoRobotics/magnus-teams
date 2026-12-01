//! Reversible store-internal draft order and order-note/tag operations for
//! `magnus-shopify`.
//!
//! Every write here stays inside the merchant's own store admin (`reach = "self"`):
//! - `create-draft-order` creates an unsent draft order (`draftOrderCreate`)
//!   without emailing an invoice or charging any payment method;
//! - `update-order-note` sets an internal merchant note on an existing order;
//! - `add-order-tags` attaches merchant tags to an order.
//!
//! No customer name, email, phone or address is queried or written.

use crate::store::{first, gid, money, next, Gql};
use magnus_brokered_kit::Failure;
use serde_json::{json, Value};

const DRAFT_LIST_MOST: u64 = 50;
const DRAFT_LINES_MAX: usize = 50;
const DRAFT_FIELDS: &str = "id name status createdAt updatedAt note2 tags totalPriceSet { shopMoney { amount currencyCode } }";

fn user_errors(node: &Value, action: &str) -> Result<(), Failure> {
    let errs: Vec<String> = node["userErrors"].as_array().into_iter().flatten().filter_map(|e| e["message"].as_str().map(String::from)).collect();
    if errs.is_empty() {
        Ok(())
    } else {
        Err(Failure::NotDone(format!("Shopify refused to {action}: {}. Nothing was changed.", crate::store::clip(&errs.join("; ")))))
    }
}

fn draft_row(d: &Value) -> Value {
    json!({
        "id": d["id"],
        "name": d["name"],
        "status": d["status"],
        "created_at": d["createdAt"],
        "updated_at": d["updatedAt"],
        "note": d["note2"],
        "tags": d["tags"],
        "total": money(&d["totalPriceSet"]["shopMoney"]),
    })
}

pub fn list_draft_orders(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let q = format!(
        "query($first: Int!, $query: String, $after: String) {{ draftOrders(first: $first, query: $query, after: $after, sortKey: UPDATED_AT, reverse: true) {{ nodes {{ {DRAFT_FIELDS} }} pageInfo {{ hasNextPage endCursor }} }} }}"
    );
    let d = gql(&q, json!({ "first": first(a, 20, DRAFT_LIST_MOST), "query": crate::store::filter(a), "after": a["cursor"] }))?;
    let rows: Vec<Value> = d["draftOrders"]["nodes"].as_array().into_iter().flatten().map(draft_row).collect();
    Ok(json!({ "draft_orders": rows, "next_cursor": next(&d["draftOrders"]["pageInfo"]) }))
}

pub fn get_draft_order(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let id = gid(a, "DraftOrder")?;
    let q = format!("query($id: ID!) {{ draftOrder(id: $id) {{ {DRAFT_FIELDS} }} }}");
    let d = gql(&q, json!({ "id": id }))?;
    let draft = &d["draftOrder"];
    if draft.is_null() {
        return Err(Failure::NotDone(format!("No draft order found with id {id}.")));
    }
    Ok(draft_row(draft))
}

pub fn create_draft_order(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let raw_lines = a["lines"].as_array().ok_or_else(|| Failure::NotDone("lines must be a non-empty array of { variant_id, quantity }.".into()))?;
    if raw_lines.is_empty() || raw_lines.len() > DRAFT_LINES_MAX {
        return Err(Failure::NotDone(format!("lines must contain between 1 and {DRAFT_LINES_MAX} items.")));
    }
    let mut line_items = Vec::with_capacity(raw_lines.len());
    for item in raw_lines {
        let vid = gid(&json!({ "id": item["variant_id"] }), "ProductVariant")?;
        let qty = item["quantity"].as_u64().filter(|q| *q >= 1 && *q <= 10_000).ok_or_else(|| Failure::NotDone("each line item needs quantity >= 1.".into()))?;
        line_items.push(json!({ "variantId": vid, "quantity": qty }));
    }
    let mut input = json!({ "lineItems": line_items });
    if let Some(note) = a["note"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        input["note"] = json!(note);
    }
    if let Some(tags) = a["tags"].as_array() {
        let clean: Vec<&str> = tags.iter().filter_map(|t| t.as_str().map(str::trim)).filter(|s| !s.is_empty()).collect();
        if !clean.is_empty() {
            input["tags"] = json!(clean);
        }
    }
    let q = format!("mutation($input: DraftOrderInput!) {{ draftOrderCreate(input: $input) {{ draftOrder {{ {DRAFT_FIELDS} }} userErrors {{ field message }} }} }}");
    let d = gql(&q, json!({ "input": input }))?;
    let node = &d["draftOrderCreate"];
    user_errors(node, "create draft order")?;
    let draft = &node["draftOrder"];
    if draft.is_null() {
        return Err(Failure::Unknown("Shopify returned no draftOrder and no userErrors.".into()));
    }
    Ok(draft_row(draft))
}

pub fn update_order_note(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let id = gid(a, "Order")?;
    let note = a["note"].as_str().ok_or_else(|| Failure::NotDone("note is required.".into()))?;
    let q = "mutation($input: OrderInput!) { orderUpdate(input: $input) { order { id name note } userErrors { field message } } }";
    let d = gql(q, json!({ "input": { "id": id, "note": note } }))?;
    let node = &d["orderUpdate"];
    user_errors(node, "update order note")?;
    let o = &node["order"];
    Ok(json!({ "id": o["id"].as_str().unwrap_or(&id), "name": o["name"], "note": o["note"] }))
}

pub fn add_order_tags(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let id = gid(a, "Order")?;
    let tags: Vec<String> = a["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::trim)).filter(|s| !s.is_empty()).map(String::from).collect();
    if tags.is_empty() {
        return Err(Failure::NotDone("tags must contain at least one non-empty tag.".into()));
    }
    let q = "mutation($id: ID!, $tags: [String!]!) { tagsAdd(id: $id, tags: $tags) { node { id } userErrors { field message } } }";
    let d = gql(q, json!({ "id": id, "tags": tags }))?;
    user_errors(&d["tagsAdd"], "add order tags")?;
    Ok(json!({ "id": id, "added_tags": tags }))
}
