//! Shopify, brokered (connectors spec, Brokered API connectors;
//! decisions/2026-11-29-shopify-brokered.md). An MCP server over a store's
//! Admin GraphQL API (`https://<store>.myshopify.com/admin/api/<version>/graphql.json`),
//! the `/init` of its own microVM for each person. Each call comes with the
//! person's access token and the one store their sign-in is for; it goes
//! there alone, through the server's egress proxy (which admits that store
//! and nothing else) over TLS checked here, and leaves nothing behind.
//!
//! It only reads: the shop, its products, collections and stock, its
//! orders without the people who placed them, and its sales in totals by
//! ShopifyQL. Every tool is classed in `catalog/shopify.toml`.

mod analytics;
mod catalogue;
mod drafts;
mod orders;
mod store;

use magnus_brokered_kit::{serve, Failure, Tool};
use serde_json::{json, Value};

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

/// An answer's schema: an object with these fields, and maybe more.
fn has(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn shop_info(_: &Value, t: &str) -> Result<Value, Failure> {
    catalogue::shop_info(&store::live(t))
}
fn search_products(a: &Value, t: &str) -> Result<Value, Failure> {
    catalogue::search_products(a, &store::live(t))
}
fn get_product(a: &Value, t: &str) -> Result<Value, Failure> {
    catalogue::get_product(a, &store::live(t))
}
fn search_collections(a: &Value, t: &str) -> Result<Value, Failure> {
    catalogue::search_collections(a, &store::live(t))
}
fn inventory(a: &Value, t: &str) -> Result<Value, Failure> {
    catalogue::inventory(a, &store::live(t))
}
fn list_orders(a: &Value, t: &str) -> Result<Value, Failure> {
    orders::list_orders(a, &store::live(t))
}
fn get_order(a: &Value, t: &str) -> Result<Value, Failure> {
    orders::get_order(a, &store::live(t))
}
fn orders_summary(a: &Value, t: &str) -> Result<Value, Failure> {
    orders::summary(a, &store::live(t))
}
fn analytics(a: &Value, t: &str) -> Result<Value, Failure> {
    analytics::run(a, &store::live(t))
}
fn list_draft_orders(a: &Value, t: &str) -> Result<Value, Failure> {
    drafts::list_draft_orders(a, &store::live(t))
}
fn create_draft_order(a: &Value, t: &str) -> Result<Value, Failure> {
    drafts::create_draft_order(a, &store::live(t))
}
fn update_order_note(a: &Value, t: &str) -> Result<Value, Failure> {
    drafts::update_order_note(a, &store::live(t))
}
fn add_order_tags(a: &Value, t: &str) -> Result<Value, Failure> {
    drafts::add_order_tags(a, &store::live(t))
}

fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let n = json!({ "type": "integer" });
    let list = json!({ "type": "array", "items": { "type": "object" } });
    let str_list = json!({ "type": "array", "items": st });
    let maybe = json!({ "type": ["string", "null"] });
    let search = obj(json!({ "query": st, "max_results": n, "cursor": st }), &[]);
    let draft_line = obj(json!({ "variant_id": st, "quantity": n }), &["variant_id", "quantity"]);
    let tool = |name, description, input, output, run| Tool { name, description, input, output, run };
    vec![
        tool(
            "get-shop-info",
            "The store: its name, domain, address on the web, currency, country and Shopify plan.",
            obj(json!({}), &[]),
            has(json!({ "name": st, "domain": st, "myshopify_domain": st, "url": st, "currency": st }), &["name", "domain", "currency"]),
            shop_info,
        ),
        tool(
            "search_products",
            "Find the store's products (Shopify's product search: words, or title:, vendor:, product_type:, status:active), or list them all: title, type, vendor, status, stock and price range.",
            search.clone(),
            has(json!({ "products": list, "next_cursor": maybe }), &["products"]),
            search_products,
        ),
        tool(
            "get-product",
            "One product by its ID: its description, tags, collections and each variant's price, SKU and stock.",
            obj(json!({ "id": st }), &["id"]),
            has(json!({ "id": st, "title": st, "variants": list }), &["id", "title", "variants"]),
            get_product,
        ),
        tool(
            "search_collections",
            "Find the store's collections, or list them all, with how many products each has.",
            search.clone(),
            has(json!({ "collections": list, "next_cursor": maybe }), &["collections"]),
            search_collections,
        ),
        tool(
            "get-inventory-levels",
            "Stock available to sell, by variant: those matching a search (sku:, product title words), or below a level with `below`.",
            obj(json!({ "query": st, "below": n, "max_results": n, "cursor": st }), &[]),
            has(json!({ "variants": list, "next_cursor": maybe }), &["variants"]),
            inventory,
        ),
        tool(
            "list-orders",
            "The newest orders, or those matching Shopify's order search (financial_status:paid, fulfillment_status:unfulfilled, created_at:>2026-11-01): number, date, total, items and statuses. Never who placed them. The last 60 days.",
            search.clone(),
            has(json!({ "orders": list, "next_cursor": maybe }), &["orders"]),
            list_orders,
        ),
        tool(
            "get-order",
            "One order by its ID: its totals, statuses and what was bought. Never who placed it.",
            obj(json!({ "id": st }), &["id"]),
            has(json!({ "id": st, "lines": list }), &["id", "lines"]),
            get_order,
        ),
        tool(
            "orders-summary",
            "The orders of the last `days` days (30 unless asked, 60 at most) in totals: how many, what they came to, the average, items sold, by payment and fulfilment status and by day.",
            obj(json!({ "days": n }), &[]),
            has(json!({ "since": st, "orders": n, "total": st, "by_day": list, "complete": { "type": "boolean" } }), &["since", "orders", "total", "by_day", "complete"]),
            orders_summary,
        ),
        tool(
            "run-analytics-query",
            "Run a ShopifyQL query on the store's sales, for totals and trends: FROM sales SHOW total_sales GROUP BY month SINCE -12m ORDER BY month. Never who bought: a query naming a customer is refused.",
            obj(json!({ "query": st }), &["query"]),
            has(json!({ "columns": list, "rows": { "type": "array" }, "complete": { "type": "boolean" } }), &["columns", "rows", "complete"]),
            analytics,
        ),
        tool(
            "list-draft-orders",
            "List draft orders in the store admin (without customer details).",
            search,
            has(json!({ "draft_orders": list, "next_cursor": maybe }), &["draft_orders"]),
            list_draft_orders,
        ),
        tool(
            "get-draft-order",
            "Read one draft order in the store admin by its ID (without customer details).",
            obj(json!({ "id": st }), &["id"]),
            has(json!({ "id": st, "status": st }), &["id", "status"]),
            |a, t| drafts::get_draft_order(a, &store::live(t)),
        ),
        tool(
            "create-draft-order",
            "Create an unsent draft order in the store admin from product variant IDs and quantities, with an optional internal note or tags. Never emails an invoice or charges a card.",
            obj(json!({ "lines": { "type": "array", "items": draft_line }, "note": st, "tags": str_list }), &["lines"]),
            has(json!({ "id": st, "status": st }), &["id", "status"]),
            create_draft_order,
        ),
        tool(
            "update-order-note",
            "Set or update the internal merchant note on an order.",
            obj(json!({ "id": st, "note": st }), &["id", "note"]),
            has(json!({ "id": st, "note": maybe }), &["id"]),
            update_order_note,
        ),
        tool(
            "add-order-tags",
            "Add internal merchant tags to an order.",
            obj(json!({ "id": st, "tags": str_list }), &["id", "tags"]),
            has(json!({ "id": st, "added_tags": str_list }), &["id", "added_tags"]),
            add_order_tags,
        ),
    ]
}

fn main() {
    serve("magnus-shopify", tools())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
