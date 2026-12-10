//! A store's privacy webhooks, as Shopify sends them: refused unless
//! signed with the app's secret, recorded with nothing of the customer, and
//! a store's redaction ending every sign-in to that store alone.

use super::*;
use crate::admin_app::tests::Server;
use crate::connectors::store::tests::{connected, server, store, SECRET};
use crate::connectors::Standing;

/// The body signed as Shopify signs it.
fn signature(body: &str, secret: &str) -> String {
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes())
}

/// Post `body` for `topic`, signed with `secret` (or not at all): the status.
async fn webhook(s: &Server, topic: &str, body: &Value, secret: Option<&str>) -> u16 {
    let body = body.to_string();
    let mut r = reqwest::Client::new().post(format!("{}{PRIVACY_PATH}", s.base)).header("x-shopify-topic", topic).header("content-type", "application/json");
    if let Some(secret) = secret {
        r = r.header("x-shopify-hmac-sha256", signature(&body, secret));
    }
    r.body(body).send().await.unwrap().status().as_u16()
}

fn redact(shop: &str) -> Value {
    json!({ "shop_id": 954889, "shop_domain": shop })
}

fn customer(shop: &str) -> Value {
    json!({ "shop_id": 954889, "shop_domain": shop, "customer": { "id": 191167, "email": "john@example.com", "phone": "555-625-1199" }, "orders_requested": [299938], "data_request": { "id": 9999 } })
}

async fn standing(s: &Server, person: &str) -> Standing {
    let c = s.k.connector("shopify").unwrap();
    s.k.standing(&c, person).await.0
}

#[test]
fn a_signature_is_the_bodys_with_the_apps_secret() {
    let body = br#"{"shop_domain":"gone.myshopify.com"}"#;
    let given = signature(std::str::from_utf8(body).unwrap(), SECRET);
    assert!(signed(body, &given, SECRET));
    assert!(!signed(body, &given, "another-secret"));
    assert!(!signed(br#"{"shop_domain":"stays.myshopify.com"}"#, &given, SECRET), "another body");
    assert!(!signed(body, "", SECRET) && !signed(body, "not base64!", SECRET));
}

/// Unsigned or forged, a webhook is refused and changes nothing. Signed, a
/// customer's request is answered and recorded without the customer, and a
/// store's redaction ends the sign-ins to that store and no other.
#[tokio::test(flavor = "multi_thread")]
async fn a_stores_privacy_requests_are_answered_and_its_redaction_ends_its_sign_ins() {
    store("gone.myshopify.com").await;
    store("stays.myshopify.com").await;
    let s = server().await;
    connected(&s, "mo", "gone.myshopify.com").await;
    connected(&s, "sam", "gone.myshopify.com").await;
    connected(&s, "ana", "stays.myshopify.com").await;

    assert_eq!(webhook(&s, "shop/redact", &redact("gone.myshopify.com"), None).await, 401, "unsigned");
    assert_eq!(webhook(&s, "shop/redact", &redact("gone.myshopify.com"), Some("not-the-secret")).await, 401, "forged");
    assert_eq!(standing(&s, "mo").await, Standing::Connected);
    assert!(s.audited(ACTION).is_empty());

    for topic in ["customers/data_request", "customers/redact"] {
        assert_eq!(webhook(&s, topic, &customer("gone.myshopify.com"), Some(SECRET)).await, 200, "{topic}");
    }
    assert_eq!((standing(&s, "mo").await, standing(&s, "sam").await), (Standing::Connected, Standing::Connected), "a customer's request ends no sign-in");
    let recorded = s.audited(ACTION);
    assert_eq!(recorded.len(), 2);
    assert_eq!(
        (recorded[0]["target"].as_str(), recorded[0]["after"]["topic"].as_str(), recorded[0]["after"]["request"].as_u64()),
        (Some("gone.myshopify.com"), Some("customers/data_request"), Some(9999))
    );
    let all = Value::Array(recorded).to_string();
    assert!(!all.contains("john@example.com") && !all.contains("555-625-1199") && !all.contains("191167"), "the customer is not recorded: {all}");

    assert_eq!(webhook(&s, "shop/redact", &json!({ "shop_domain": "evil.com" }), Some(SECRET)).await, 400, "not a store");
    let before_redact = Some(chrono::Utc::now() - chrono::Duration::seconds(1));
    assert_eq!(webhook(&s, "shop/redact", &redact("gone.myshopify.com"), Some(SECRET)).await, 200);
    assert_ne!(standing(&s, "mo").await, Standing::Connected);
    assert_ne!(standing(&s, "sam").await, Standing::Connected);
    assert_eq!(s.k.connection_store("shopify", &crate::connectors::AccountRef::primary("mo")), None);
    assert_eq!(standing(&s, "ana").await, Standing::Connected, "another store's sign-in stands");
    assert_eq!(s.audited(ACTION).last().unwrap()["after"]["sign_ins_ended"], 2);
    let erased = crate::person_stores::note(&s.k.cfg, crate::person_stores::Erased::default());
    assert!(erased.holds_secret("connector_shopify__mo", before_redact));
    assert!(erased.holds_secret("connector_shopify__sam", before_redact));
    assert!(!erased.holds_secret("connector_shopify__ana", before_redact));
    // Shopify may send it again: nothing is left to end.
    assert_eq!(webhook(&s, "shop/redact", &redact("gone.myshopify.com"), Some(SECRET)).await, 200);
    assert_eq!(s.audited(ACTION).last().unwrap()["after"]["sign_ins_ended"], 0);
    // Another topic is acknowledged and nothing is done.
    assert_eq!(webhook(&s, "products/update", &redact("stays.myshopify.com"), Some(SECRET)).await, 200);
    assert_eq!(standing(&s, "ana").await, Standing::Connected);
    s.done().await;
}

/// Shopify has no paired device: the webhook gets through the tunnel
/// without one, to be checked by its signature.
#[test]
fn the_webhook_is_reached_without_a_device() {
    let peer: std::net::SocketAddr = "127.0.0.1:9".parse().unwrap();
    let mut tunnel = HeaderMap::new();
    tunnel.insert("cf-connecting-ip", "203.0.113.7".parse().unwrap());
    for (m, p) in PUBLIC_PATHS {
        let method: axum::http::Method = m.parse().unwrap();
        assert!(crate::devices::admit(true, peer, &tunnel, &method, p, false).is_ok(), "{m} {p}");
    }
    assert!(crate::devices::admit(true, peer, &tunnel, &axum::http::Method::GET, PRIVACY_PATH, false).is_err(), "only its post");
}
