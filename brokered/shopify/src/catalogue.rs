//! The store and what it sells: the shop itself, its products and
//! collections, and its stock.

use crate::store::{filter, first, gid, money, next, Gql};
use magnus_brokered_kit::Failure;
use serde_json::{json, Value};

/// The most products, collections or variants one page holds.
pub const PAGE_MOST: u64 = 50;
/// The most variants of one product read with it.
const VARIANTS_MOST: u64 = 100;
/// The most of a product's description read with it.
const DESCRIPTION_CHARS: u64 = 1000;

const SHOP: &str = "{ shop { name myshopifyDomain url primaryDomain { host url } currencyCode billingAddress { country countryCodeV2 } plan { publicDisplayName } } }";

/// The shop: its name, domains, currency, country and plan. No owner,
/// staff or contact details.
pub fn shop_info(gql: Gql) -> Result<Value, Failure> {
    let d = gql(SHOP, json!({}))?;
    let s = &d["shop"];
    Ok(json!({
        "name": s["name"].as_str().unwrap_or_default(),
        "domain": s["primaryDomain"]["host"].as_str().or(s["myshopifyDomain"].as_str()).unwrap_or_default(),
        "myshopify_domain": s["myshopifyDomain"].as_str().unwrap_or_default(),
        "url": s["primaryDomain"]["url"].as_str().or(s["url"].as_str()).unwrap_or_default(),
        "currency": s["currencyCode"].as_str().unwrap_or_default(),
        "country": s["billingAddress"]["country"],
        "country_code": s["billingAddress"]["countryCodeV2"],
        "plan": s["plan"]["publicDisplayName"],
    }))
}

const PRODUCTS: &str = "query($first: Int!, $query: String, $after: String) { products(first: $first, query: $query, after: $after) { nodes { id title handle productType vendor status totalInventory priceRangeV2 { minVariantPrice { amount currencyCode } maxVariantPrice { amount currencyCode } } } pageInfo { hasNextPage endCursor } } }";

/// Products matching a search (Shopify's product search syntax), or all.
pub fn search_products(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let d = gql(PRODUCTS, json!({ "first": first(a, 20, PAGE_MOST), "query": filter(a), "after": a["cursor"] }))?;
    let rows: Vec<Value> = d["products"]["nodes"].as_array().into_iter().flatten().map(product_row).collect();
    Ok(json!({ "products": rows, "next_cursor": next(&d["products"]["pageInfo"]) }))
}

fn product_row(p: &Value) -> Value {
    let range = &p["priceRangeV2"];
    json!({
        "id": p["id"].as_str().unwrap_or_default(),
        "title": p["title"].as_str().unwrap_or_default(),
        "handle": p["handle"],
        "type": p["productType"],
        "vendor": p["vendor"],
        "status": p["status"],
        "total_inventory": p["totalInventory"],
        "price_min": money(&range["minVariantPrice"]),
        "price_max": money(&range["maxVariantPrice"]),
    })
}

const PRODUCT: &str = "query($id: ID!, $variants: Int!, $chars: Int!) { product(id: $id) { id title handle productType vendor status tags totalInventory createdAt updatedAt onlineStoreUrl description(truncateAt: $chars) priceRangeV2 { minVariantPrice { amount currencyCode } maxVariantPrice { amount currencyCode } } variants(first: $variants) { nodes { id title sku price inventoryQuantity } } collections(first: 20) { nodes { id title } } } }";

/// One product, with its variants (price, SKU, stock) and collections.
pub fn get_product(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let id = gid(a, "Product")?;
    let d = gql(PRODUCT, json!({ "id": id, "variants": VARIANTS_MOST, "chars": DESCRIPTION_CHARS }))?;
    let p = &d["product"];
    if p.is_null() {
        return Err(Failure::NotDone(format!("The store has no product {id}. Nothing was read.")));
    }
    let mut row = product_row(p);
    row["tags"] = p["tags"].clone();
    row["description"] = p["description"].clone();
    row["created_at"] = p["createdAt"].clone();
    row["updated_at"] = p["updatedAt"].clone();
    row["online_store_url"] = p["onlineStoreUrl"].clone();
    row["variants"] = json!(p["variants"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| json!({ "id": v["id"], "title": v["title"], "sku": v["sku"], "price": v["price"], "available": v["inventoryQuantity"] }))
        .collect::<Vec<_>>());
    row["collections"] = json!(p["collections"]["nodes"].as_array().into_iter().flatten().map(|c| json!({ "id": c["id"], "title": c["title"] })).collect::<Vec<_>>());
    Ok(row)
}

const COLLECTIONS: &str =
    "query($first: Int!, $query: String, $after: String) { collections(first: $first, query: $query, after: $after) { nodes { id title handle updatedAt productsCount { count } } pageInfo { hasNextPage endCursor } } }";

/// Collections matching a search, or all.
pub fn search_collections(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let d = gql(COLLECTIONS, json!({ "first": first(a, 20, PAGE_MOST), "query": filter(a), "after": a["cursor"] }))?;
    let rows: Vec<Value> = d["collections"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            json!({ "id": c["id"].as_str().unwrap_or_default(), "title": c["title"].as_str().unwrap_or_default(), "handle": c["handle"], "products": c["productsCount"]["count"], "updated_at": c["updatedAt"] })
        })
        .collect();
    Ok(json!({ "collections": rows, "next_cursor": next(&d["collections"]["pageInfo"]) }))
}

const VARIANTS: &str = "query($first: Int!, $query: String, $after: String) { productVariants(first: $first, query: $query, after: $after) { nodes { id title sku inventoryQuantity product { id title } } pageInfo { hasNextPage endCursor } } }";

/// Stock by variant: what is available to sell, for the variants matching
/// a search, or those below a level (`below`).
pub fn inventory(a: &Value, gql: Gql) -> Result<Value, Failure> {
    let below = a["below"].as_i64();
    let query = match (filter(a).as_str(), below) {
        (Some(q), Some(n)) => json!(format!("({q}) AND inventory_quantity:<{n}")),
        (None, Some(n)) => json!(format!("inventory_quantity:<{n}")),
        (Some(q), None) => json!(q),
        (None, None) => Value::Null,
    };
    let d = gql(VARIANTS, json!({ "first": first(a, 50, PAGE_MOST), "query": query, "after": a["cursor"] }))?;
    let rows: Vec<Value> = d["productVariants"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| below.is_none_or(|n| v["inventoryQuantity"].as_i64().is_none_or(|q| q < n)))
        .map(|v| json!({ "id": v["id"], "product": v["product"]["title"], "product_id": v["product"]["id"], "title": v["title"], "sku": v["sku"], "available": v["inventoryQuantity"] }))
        .collect();
    Ok(json!({ "variants": rows, "next_cursor": next(&d["productVariants"]["pageInfo"]) }))
}
