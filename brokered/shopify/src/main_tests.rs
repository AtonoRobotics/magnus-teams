//! Each tool against a fake store: what it asks Shopify's GraphQL, what it
//! answers, and that the answer matches the tool's own schema.

use super::*;
use magnus_brokered_kit::{exchange_as_over, schema, Response};
use std::cell::RefCell;
use std::io::{Cursor, Read, Write};

/// A fake store: answers each GraphQL request with `data`, and keeps what was asked.
struct Fake {
    asked: RefCell<Vec<(String, Value)>>,
    answers: RefCell<Vec<Value>>,
}

impl Fake {
    fn new(answers: Vec<Value>) -> Fake {
        Fake { asked: RefCell::new(vec![]), answers: RefCell::new(answers) }
    }

    fn gql(&self) -> impl Fn(&str, Value) -> Result<Value, Failure> + '_ {
        move |q, v| {
            self.asked.borrow_mut().push((q.to_string(), v));
            let mut a = self.answers.borrow_mut();
            Ok(if a.len() > 1 { a.remove(0) } else { a[0].clone() })
        }
    }
}

/// The tool's output schema, by name.
fn output_of(name: &str) -> Value {
    tools().into_iter().find(|t| t.name == name).unwrap().output
}

fn fits(name: &str, v: &Value) {
    schema::check(&output_of(name), v).unwrap_or_else(|e| panic!("{name}: {e}: {v}"));
}

#[test]
fn the_shop_is_its_name_domain_currency_country_and_plan() {
    let f = Fake::new(vec![json!({ "shop": {
        "name": "Acme Coffee", "myshopifyDomain": "acme.myshopify.com", "url": "https://acme.myshopify.com",
        "primaryDomain": { "host": "acmecoffee.com", "url": "https://acmecoffee.com" }, "currencyCode": "EUR",
        "billingAddress": { "country": "Portugal", "countryCodeV2": "PT" }, "plan": { "publicDisplayName": "Basic" } } })]);
    let v = catalogue::shop_info(&f.gql()).unwrap();
    assert_eq!(
        (v["name"].as_str(), v["domain"].as_str(), v["currency"].as_str(), v["country"].as_str(), v["plan"].as_str()),
        (Some("Acme Coffee"), Some("acmecoffee.com"), Some("EUR"), Some("Portugal"), Some("Basic"))
    );
    let q = &f.asked.borrow()[0].0;
    assert!(q.contains("shop {") && q.contains("publicDisplayName") && !q.contains("email") && !q.contains("staff"), "{q}");
    fits("get-shop-info", &v);
}

#[test]
fn products_are_found_with_their_type_vendor_price_range_and_status() {
    let f = Fake::new(vec![json!({ "products": { "nodes": [{
        "id": "gid://shopify/Product/1", "title": "Ethiopia single origin", "handle": "ethiopia", "productType": "Coffee", "vendor": "Acme", "status": "ACTIVE", "totalInventory": 40,
        "priceRangeV2": { "minVariantPrice": { "amount": "12.0", "currencyCode": "EUR" }, "maxVariantPrice": { "amount": "30.0", "currencyCode": "EUR" } } }],
        "pageInfo": { "hasNextPage": true, "endCursor": "c1" } } })]);
    let v = catalogue::search_products(&json!({ "query": "vendor:Acme", "max_results": 500 }), &f.gql()).unwrap();
    let p = &v["products"][0];
    assert_eq!(
        (p["title"].as_str(), p["type"].as_str(), p["vendor"].as_str(), p["status"].as_str()),
        (Some("Ethiopia single origin"), Some("Coffee"), Some("Acme"), Some("ACTIVE"))
    );
    assert_eq!((p["price_min"].as_str(), p["price_max"].as_str(), v["next_cursor"].as_str()), (Some("12.0 EUR"), Some("30.0 EUR"), Some("c1")));
    let (_, vars) = &f.asked.borrow()[0];
    assert_eq!((vars["first"].as_u64(), vars["query"].as_str()), (Some(catalogue::PAGE_MOST), Some("vendor:Acme")), "a page is 50 at most");
    fits("search_products", &v);
}

#[test]
fn a_product_is_read_with_its_variants_and_an_id_that_is_not_one_is_refused() {
    let f = Fake::new(vec![json!({ "product": {
        "id": "gid://shopify/Product/7", "title": "Mug", "tags": ["gift"], "description": "A mug.", "priceRangeV2": {},
        "variants": { "nodes": [{ "id": "gid://shopify/ProductVariant/9", "title": "Blue", "sku": "MUG-B", "price": "8.00", "inventoryQuantity": 3 }] },
        "collections": { "nodes": [{ "id": "gid://shopify/Collection/2", "title": "Gifts" }] } } })]);
    let v = catalogue::get_product(&json!({ "id": "7" }), &f.gql()).unwrap();
    assert_eq!((v["variants"][0]["sku"].as_str(), v["variants"][0]["available"].as_i64(), v["collections"][0]["title"].as_str()), (Some("MUG-B"), Some(3), Some("Gifts")));
    assert_eq!(f.asked.borrow()[0].1["id"], "gid://shopify/Product/7");
    fits("get-product", &v);
    for bad in ["", "gid://shopify/Order/7", "7; drop", "../7"] {
        assert!(catalogue::get_product(&json!({ "id": bad }), &f.gql()).is_err(), "{bad}");
    }
    let none = Fake::new(vec![json!({ "product": null })]);
    assert!(matches!(catalogue::get_product(&json!({ "id": "8" }), &none.gql()), Err(Failure::NotDone(t)) if t.contains("no product")));
}

#[test]
fn collections_are_listed_with_how_many_products_each_has() {
    let f = Fake::new(vec![
        json!({ "collections": { "nodes": [{ "id": "gid://shopify/Collection/2", "title": "Gifts", "handle": "gifts", "updatedAt": "2026-11-01T00:00:00Z", "productsCount": { "count": 12 } }], "pageInfo": { "hasNextPage": false } } }),
    ]);
    let v = catalogue::search_collections(&json!({}), &f.gql()).unwrap();
    assert_eq!((v["collections"][0]["title"].as_str(), v["collections"][0]["products"].as_i64(), v["next_cursor"].is_null()), (Some("Gifts"), Some(12), true));
    assert!(f.asked.borrow()[0].1["query"].is_null(), "no search is all of them");
    fits("search_collections", &v);
}

#[test]
fn stock_below_a_level_is_asked_for_and_checked() {
    let f = Fake::new(vec![json!({ "productVariants": { "nodes": [
        { "id": "v1", "title": "Blue", "sku": "MUG-B", "inventoryQuantity": 2, "product": { "id": "p1", "title": "Mug" } },
        { "id": "v2", "title": "Red", "sku": "MUG-R", "inventoryQuantity": 20, "product": { "id": "p1", "title": "Mug" } }], "pageInfo": {} } })]);
    let v = catalogue::inventory(&json!({ "below": 5, "query": "sku:MUG*" }), &f.gql()).unwrap();
    assert_eq!(v["variants"].as_array().unwrap().len(), 1, "only what is below the level: {v}");
    assert_eq!((v["variants"][0]["product"].as_str(), v["variants"][0]["available"].as_i64()), (Some("Mug"), Some(2)));
    assert_eq!(f.asked.borrow()[0].1["query"], "(sku:MUG*) AND inventory_quantity:<5");
    fits("get-inventory-levels", &v);
}

fn order(id: u32, created: &str, amount: &str, cancelled: bool, paid: &str) -> Value {
    json!({ "id": format!("gid://shopify/Order/{id}"), "name": format!("#{id}"), "createdAt": created, "cancelledAt": if cancelled { json!("2026-11-02T00:00:00Z") } else { Value::Null },
        "displayFinancialStatus": paid, "displayFulfillmentStatus": "FULFILLED", "subtotalLineItemsQuantity": 2,
        "totalPriceSet": { "shopMoney": { "amount": amount, "currencyCode": "EUR" } } })
}

#[test]
fn orders_are_listed_and_read_without_who_placed_them() {
    let f = Fake::new(vec![json!({ "orders": { "nodes": [order(1001, "2026-11-20T10:00:00Z", "24.00", false, "PAID")], "pageInfo": { "hasNextPage": false } } })]);
    let v = orders::list_orders(&json!({ "query": "financial_status:paid" }), &f.gql()).unwrap();
    assert_eq!((v["orders"][0]["name"].as_str(), v["orders"][0]["total"].as_str()), (Some("#1001"), Some("24.00 EUR")));
    fits("list-orders", &v);
    let one = Fake::new(vec![
        json!({ "order": { "id": "gid://shopify/Order/1001", "name": "#1001", "totalPriceSet": { "shopMoney": { "amount": "24.00", "currencyCode": "EUR" } },
        "lineItems": { "nodes": [{ "title": "Mug", "variantTitle": "Blue", "sku": "MUG-B", "quantity": 2, "originalUnitPriceSet": { "shopMoney": { "amount": "12.00", "currencyCode": "EUR" } } }] } } }),
    ]);
    let o = orders::get_order(&json!({ "id": "gid://shopify/Order/1001" }), &one.gql()).unwrap();
    assert_eq!((o["lines"][0]["title"].as_str(), o["lines"][0]["unit_price"].as_str()), (Some("Mug"), Some("12.00 EUR")));
    fits("get-order", &o);
    for (q, _) in f.asked.borrow().iter().chain(one.asked.borrow().iter()) {
        for person in ["customer", "email", "phone", "Address", "billing", "shipping"] {
            assert!(!q.contains(person), "an order is asked for with {person}: {q}");
        }
    }
}

#[test]
fn a_summary_totals_the_days_orders_page_by_page_leaving_cancelled_ones_out() {
    let page1 = json!({ "orders": { "nodes": [order(1, "2026-11-28T09:00:00Z", "10.00", false, "PAID"), order(2, "2026-11-28T10:00:00Z", "5.50", false, "PENDING")], "pageInfo": { "hasNextPage": true, "endCursor": "p2" } } });
    let page2 = json!({ "orders": { "nodes": [order(3, "2026-11-29T09:00:00Z", "4.50", false, "PAID"), order(4, "2026-11-29T09:30:00Z", "99.00", true, "REFUNDED")], "pageInfo": { "hasNextPage": false } } });
    let f = Fake::new(vec![page1, page2]);
    // 2026-11-29 is day 20_786 after 1970-01-01.
    let v = orders::summary_since(&json!({ "days": 7 }), &f.gql(), 20_786).unwrap();
    assert_eq!(
        (v["since"].as_str(), v["orders"].as_u64(), v["cancelled"].as_u64(), v["total"].as_str(), v["average"].as_str()),
        (Some("2026-11-23"), Some(3), Some(1), Some("20.00"), Some("6.67"))
    );
    assert_eq!(
        (v["by_financial_status"]["PAID"].as_u64(), v["by_day"][0]["date"].as_str(), v["by_day"][1]["total"].as_str(), v["complete"].as_bool()),
        (Some(2), Some("2026-11-28"), Some("4.50"), Some(true))
    );
    let asked = f.asked.borrow();
    assert_eq!((asked.len(), asked[0].1["query"].as_str(), asked[1].1["after"].as_str()), (2, Some("created_at:>=2026-11-23"), Some("p2")));
    fits("orders-summary", &v);
    assert_eq!((orders::date(0), orders::date(20_786), orders::date(19_782)), ("1970-01-01".to_string(), "2026-11-29".to_string(), "2024-02-29".to_string()));
}

#[test]
fn sales_are_read_in_totals_and_never_by_who_bought() {
    let f = Fake::new(vec![json!({ "shopifyqlQuery": { "parseErrors": [], "tableData": {
        "columns": [{ "name": "month", "dataType": "MONTH_TIMESTAMP", "displayName": "Month" }, { "name": "total_sales", "dataType": "MONEY", "displayName": "Total sales" }, { "name": "customer_email", "dataType": "STRING", "displayName": "Email" }],
        "rows": [{ "month": "2026-10-01", "total_sales": "1200.50", "customer_email": "ana@example.com" }] } } })]);
    let v = analytics::run(&json!({ "query": "FROM sales SHOW total_sales GROUP BY month SINCE -12m ORDER BY month" }), &f.gql()).unwrap();
    assert_eq!((v["rows"][0]["total_sales"].as_str(), v["columns"].as_array().unwrap().len()), (Some("1200.50"), 2));
    assert!(v["rows"][0].get("customer_email").is_none() && v["left_out"] == json!(["customer_email"]), "{v}");
    fits("run-analytics-query", &v);
    for q in ["FROM sales SHOW total_sales GROUP BY customer_name", "FROM sales SHOW total_sales BY customer_email", "FROM sales SHOW billing_name, total_sales", ""] {
        let none = Fake::new(vec![json!({})]);
        assert!(matches!(analytics::run(&json!({ "query": q }), &none.gql()), Err(Failure::NotDone(_))), "{q}");
        assert!(none.asked.borrow().is_empty(), "{q} reached the store");
    }
    for fine in ["total_sales", "customers", "returning_customers", "billing_country", "shipping_country", "product_title"] {
        assert!(!analytics::about_a_person(fine), "{fine}");
    }
    let bad = Fake::new(vec![json!({ "shopifyqlQuery": { "parseErrors": ["Column Not Found: Column 'total_sale' not found"], "tableData": null } })]);
    assert!(matches!(analytics::run(&json!({ "query": "FROM sales SHOW total_sale" }), &bad.gql()), Err(Failure::NotDone(t)) if t.contains("total_sale")));
}

fn answer(status: u16, body: Value) -> Response {
    Response { status, head: format!("HTTP/1.1 {status} X\r\n"), body: body.to_string().into_bytes() }
}

#[test]
fn shopifys_refusals_are_said_as_what_to_do() {
    assert!(
        matches!(store::interpret(&answer(401, json!({ "errors": "[API] Invalid API key or access token" }))), Err(Failure::NotDone(t)) if t.contains("Connect Shopify again"))
    );
    let denied = json!({ "data": null, "errors": [{ "message": "Access denied for shopifyqlQuery field. Required access: `read_reports` access scope.", "extensions": { "code": "ACCESS_DENIED" } }] });
    assert!(matches!(store::interpret(&answer(200, denied)), Err(Failure::NeedsScope(_, s)) if s == ["read_reports"]));
    let throttled = json!({ "errors": [{ "message": "Throttled", "extensions": { "code": "THROTTLED" } }] });
    assert!(matches!(store::interpret(&answer(200, throttled)), Err(Failure::NotDone(t)) if t.contains("limiting")));
    assert!(matches!(store::interpret(&answer(429, json!({}))), Err(Failure::NotDone(t)) if t.contains("limiting")));
    let junk = Response { status: 502, head: "HTTP/1.1 502 X\r\n".into(), body: b"<html>bad gateway</html>".to_vec() };
    assert!(matches!(store::interpret(&junk), Err(Failure::NotDone(_))));
    assert_eq!(store::interpret(&answer(200, json!({ "data": { "shop": { "name": "A" } } }))).unwrap()["shop"]["name"], "A");
}

/// A call goes to the one store its sign-in is for, and only a store's
/// host is one; a call with none, or another host, reaches nothing.
#[test]
fn a_call_reaches_only_a_store_and_says_so_otherwise() {
    assert_eq!(store::store(Some("acme.myshopify.com".into())).unwrap(), "acme.myshopify.com");
    for h in ["evil.com", "acme.myshopify.com.evil.com", "a.b.myshopify.com", "ACME.myshopify.com", "myshopify.com", "acme.myshopify.com:443", ""] {
        assert!(store::store(Some(h.into())).is_err(), "{h}");
    }
    assert!(matches!(store::store(None), Err(Failure::NotDone(t)) if t.contains("No store")));
    assert!(matches!(shop_info(&json!({}), "tok"), Err(Failure::NotDone(t)) if t.contains("No store")), "a call with no store tries nothing");
}

/// What goes on the wire: a POST to the store's Admin API at its version,
/// the token in Shopify's own header, and the query as JSON.
#[test]
fn a_request_is_one_post_to_the_stores_admin_api_with_its_token_header() {
    struct Peer(Vec<u8>, Cursor<Vec<u8>>);
    impl Read for Peer {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.1.read(b)
        }
    }
    impl Write for Peer {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let body = r#"{"data":{"shop":{"name":"A"}}}"#;
    let mut p = Peer(vec![], Cursor::new(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()));
    let r = exchange_as_over(&mut p, "POST", "acme.myshopify.com", &store::path(), ("X-Shopify-Access-Token", "shpat_x"), Some(&json!({ "query": "{ shop { name } }" }))).unwrap();
    let sent = String::from_utf8(p.0).unwrap();
    assert!(sent.starts_with("POST /admin/api/2026-10/graphql.json HTTP/1.1\r\nHost: acme.myshopify.com\r\nX-Shopify-Access-Token: shpat_x\r\n"), "{sent}");
    assert!(!sent.contains("Authorization"), "{sent}");
    assert!(sent.ends_with(r#"{"query":"{ shop { name } }"}"#), "{sent}");
    assert_eq!(store::interpret(&r).unwrap()["shop"]["name"], "A");
}

#[test]
fn draft_orders_notes_and_tags_stay_inside_the_store_without_customer_pii() {
    let f = Fake::new(vec![json!({
        "draftOrderCreate": {
            "draftOrder": {
                "id": "gid://shopify/DraftOrder/55",
                "name": "#D55",
                "status": "OPEN",
                "createdAt": "2026-11-30T08:00:00Z",
                "updatedAt": "2026-11-30T08:00:00Z",
                "note2": "Wholesale restock",
                "tags": ["b2b"],
                "totalPriceSet": { "shopMoney": { "amount": "96.00", "currencyCode": "EUR" } }
            },
            "userErrors": []
        }
    })]);
    let created = drafts::create_draft_order(&json!({ "lines": [{ "variant_id": "9", "quantity": 4 }], "note": "Wholesale restock", "tags": ["b2b"] }), &f.gql()).unwrap();
    assert_eq!((created["id"].as_str(), created["status"].as_str(), created["total"].as_str()), (Some("gid://shopify/DraftOrder/55"), Some("OPEN"), Some("96.00 EUR")));
    fits("create-draft-order", &created);

    let note_fake = Fake::new(vec![json!({ "orderUpdate": { "order": { "id": "gid://shopify/Order/1001", "name": "#1001", "note": "Pack fragile" }, "userErrors": [] } })]);
    let updated = drafts::update_order_note(&json!({ "id": "1001", "note": "Pack fragile" }), &note_fake.gql()).unwrap();
    assert_eq!(updated["note"].as_str(), Some("Pack fragile"));
    fits("update-order-note", &updated);

    let tag_fake = Fake::new(vec![json!({ "tagsAdd": { "node": { "id": "gid://shopify/Order/1001" }, "userErrors": [] } })]);
    let tagged = drafts::add_order_tags(&json!({ "id": "1001", "tags": ["priority"] }), &tag_fake.gql()).unwrap();
    assert_eq!(tagged["added_tags"], json!(["priority"]));
    fits("add-order-tags", &tagged);
}

#[test]
fn every_tool_is_classed_in_the_manifest_with_self_scoped_writes() {
    let m: toml::Table = include_str!("../../../catalog/shopify.toml").parse().unwrap();
    let classed = m["tools"].as_table().unwrap();
    let reach = m["reach"].as_table().unwrap();
    let mut names: Vec<&str> = classed.keys().map(String::as_str).collect();
    let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
    names.sort();
    listed.sort();
    assert_eq!(names, listed);
    for (name, c) in classed {
        let risk = c.as_str().unwrap();
        assert!(["read", "reversible_write"].contains(&risk), "{name}: {risk}");
        if risk == "reversible_write" {
            assert_eq!(reach.get(name).and_then(|v| v.as_str()), Some("self"), "{name}");
        }
    }
    for t in tools() {
        assert_eq!((t.input["type"].as_str(), t.output["type"].as_str()), (Some("object"), Some("object")), "{}", t.name);
    }
}
