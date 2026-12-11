use super::crypto::{decrypt_aes128gcm, encrypt_aes128gcm, VapidKeyPair, ZeroPiiPing};
use super::*;
use crate::admin_app::tests::server_with_lines;
use crate::events::Ev;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::Router;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chrono::Timelike;
use ring::agreement::{EphemeralPrivateKey, ECDH_P256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{self, UnparsedPublicKey};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

#[derive(Clone, Default)]
struct CapturedPush {
    auth: String,
    encoding: String,
    ttl: String,
    urgency: String,
    body: Vec<u8>,
}

#[derive(Clone, Default)]
struct MockPushService {
    received: Arc<Mutex<Vec<CapturedPush>>>,
}

async fn mock_push_ok(State(svc): State<MockPushService>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    svc.received.lock().unwrap().push(CapturedPush {
        auth: get("authorization"),
        encoding: get("content-encoding"),
        ttl: get("ttl"),
        urgency: get("urgency"),
        body: body.to_vec(),
    });
    StatusCode::CREATED
}

async fn mock_push_gone() -> StatusCode {
    StatusCode::GONE
}

#[test]
fn rfc8291_aes128gcm_roundtrip_and_vapid_jwt_verify() {
    let rng = SystemRandom::new();
    let ua_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
    let ua_pub = ua_priv.compute_public_key().unwrap();
    let mut ua_auth = [0u8; 16];
    rng.fill(&mut ua_auth).unwrap();

    let ping = ZeroPiiPing::approval("ask_77", 4);
    let plain = serde_json::to_vec(&ping).unwrap();
    let cipher = encrypt_aes128gcm(ua_pub.as_ref(), &ua_auth, &plain).unwrap();
    let decrypted = decrypt_aes128gcm(ua_priv, ua_pub.as_ref(), &ua_auth, &cipher).unwrap();
    assert_eq!(decrypted, plain);
    let decoded: ZeroPiiPing = serde_json::from_slice(&decrypted).unwrap();
    assert_eq!(decoded, ping);

    let pkcs8 = VapidKeyPair::generate_pkcs8().unwrap();
    let kp = VapidKeyPair::from_pkcs8(&pkcs8).unwrap();
    let now = Utc::now().timestamp();
    let header = kp.authorization_header("https://fcm.googleapis.com/fcm/send/token-123", "mailto:ops@acme.test", now).unwrap();
    let (jwt_part, key_part) = header.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
    assert_eq!(key_part, kp.public_key_b64url());

    let mut segs = jwt_part.split('.');
    let (h_b64, p_b64, s_b64) = (segs.next().unwrap(), segs.next().unwrap(), segs.next().unwrap());
    let signing_input = format!("{h_b64}.{p_b64}");
    let sig_bytes = B64.decode(s_b64).unwrap();
    UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, kp.public_key_bytes()).verify(signing_input.as_bytes(), &sig_bytes).unwrap();
    let claims: Value = serde_json::from_slice(&B64.decode(p_b64).unwrap()).unwrap();
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    assert_eq!(claims["sub"], "mailto:ops@acme.test");
}

#[test]
fn zero_pii_ping_excludes_sensitive_content() {
    let p = serde_json::to_value(ZeroPiiPing::approval("ask_9", 2)).unwrap();
    assert_eq!(p["kind"], "approval_pending");
    assert_eq!(p["ask_id"], "ask_9");
    assert_eq!(p["pending"], 2);
    assert_eq!(p["url"], "/#/approve?ask=ask_9");
    let obj = p.as_object().unwrap();
    for forbidden in ["summary", "text", "title", "body", "recipient", "amount", "person"] {
        assert!(!obj.contains_key(forbidden), "ZeroPiiPing must not include {forbidden}");
    }
}

#[test]
fn endpoint_validation_blocks_ssrf_and_invalid_keys() {
    assert!(routes::validate_endpoint(false, "http://127.0.0.1:8080/push").is_err());
    assert!(routes::validate_endpoint(false, "https://10.0.0.5/push").is_err());
    assert!(routes::validate_endpoint(false, "https://169.254.169.254/latest").is_err());
    assert!(routes::validate_endpoint(false, "https://user:pass@push.example/p").is_err());
    assert!(routes::validate_endpoint(false, "https://fcm.googleapis.com/fcm/send/abc").is_ok());
    assert!(routes::validate_endpoint(true, "http://127.0.0.1:9000/push").is_ok());
}

#[test]
fn web_push_end_to_end_sweep_isolation_410_and_erasure() {
    on_big_stacks(async {
        let svc = MockPushService::default();
        let mock_app = Router::new().route("/push/ok", post(mock_push_ok)).route("/push/gone", post(mock_push_gone)).with_state(svc.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, mock_app).await });

        let s = server_with_lines("", "[web]\nallow_private_networks = true\n", |_| Router::new()).await;
        let mo = s.token("mo").await;
        let ana = s.token("ana").await;

        let (st, v) = s.get(&mo, "/v1/push/vapid-key").await;
        assert_eq!(st, 200, "{v}");
        let pub_bytes = B64.decode(v["public_key"].as_str().unwrap()).unwrap();
        assert_eq!(pub_bytes.len(), 65);
        assert_eq!(pub_bytes[0], 0x04);

        let rng = SystemRandom::new();
        let ua_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let ua_pub = ua_priv.compute_public_key().unwrap();
        let mut ua_auth = [0u8; 16];
        rng.fill(&mut ua_auth).unwrap();

        let (st, sub_res) = s
            .post(
                &mo,
                "/v1/push/subscriptions",
                json!({
                    "endpoint": format!("{mock_base}/push/ok"),
                    "keys": { "p256dh": B64.encode(ua_pub.as_ref()), "auth": B64.encode(ua_auth) },
                    "label": "Test Phone"
                }),
            )
            .await;
        assert_eq!(st, 200, "{sub_res}");
        let sub_id = sub_res["id"].as_str().unwrap().to_string();

        // Subscriptions listing never leaks raw keys or full path.
        let (st, list_res) = s.get(&mo, "/v1/push/subscriptions").await;
        assert_eq!(st, 200);
        let row = &list_res["subscriptions"][0];
        assert_eq!(row["id"], sub_id);
        assert_eq!(row["endpoint_host"], "127.0.0.1");
        assert!(row.get("auth").is_none() && row.get("p256dh").is_none() && row.get("endpoint").is_none());

        // Cross-user isolation: ana cannot see or delete mo's subscription.
        let (_, ana_list) = s.get(&ana, "/v1/push/subscriptions").await;
        assert!(ana_list["subscriptions"].as_array().unwrap().is_empty());
        let (st, _) = s.call(&ana, reqwest::Method::DELETE, &format!("/v1/push/subscriptions/{sub_id}"), None).await;
        assert_eq!(st, 404);

        // Test push verifies VAPID JWT + encrypted aes128gcm Zero-PII payload.
        let (st, test_res) = s.post(&mo, "/v1/push/test", json!({})).await;
        assert_eq!(st, 200, "{test_res}");
        assert_eq!(test_res["sent"], 1);
        let captured = svc.received.lock().unwrap().pop().unwrap();
        assert_eq!(captured.encoding, "aes128gcm");
        assert_eq!(captured.ttl, "3600");
        assert_eq!(captured.urgency, "high");
        assert!(captured.auth.starts_with("vapid t="));

        // Keep mo outside quiet hours regardless of test clock.
        let now = Utc::now();
        let past_h = (now - chrono::Duration::hours(2)).hour();
        let past_end_h = (now - chrono::Duration::hours(1)).hour();
        s.call(
            &mo,
            reqwest::Method::PUT,
            "/v1/preferences",
            Some(json!({ "timezone": "UTC", "quiet_hours": { "start": format!("{past_h:02}:00"), "end": format!("{past_end_h:02}:00") } })),
        )
        .await;

        let ev = Ev::Item {
            id: "wp_item_1".into(),
            item_kind: "approval".into(),
            task: Some("t-wp1".into()),
            run: Some("r-wp1".into()),
            person: "mo".into(),
            summary: "SECRET WIRE $99,999 TO ACME CORP".into(),
            details: json!({ "call_id": "c1", "tool": "stripe__pay", "risk": "financial" }),
        };
        s.k.emit("kernel", ev).await.unwrap();

        sweep(&s.k, Utc::now()).await;
        let ping_cap = {
            let mut guard = svc.received.lock().unwrap();
            assert_eq!(guard.len(), 1);
            guard.pop().unwrap()
        };
        let plain = decrypt_aes128gcm(ua_priv, ua_pub.as_ref(), &ua_auth, &ping_cap.body).unwrap();
        let text = String::from_utf8(plain).unwrap();
        assert!(!text.contains("99,999") && !text.contains("ACME CORP") && !text.contains("stripe"), "PII leaked into push payload: {text}");
        let ping_json: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(ping_json["ask_id"], "wp_item_1");
        assert_eq!(ping_json["pending"], 1);
        assert_eq!(ping_json["url"], "/#/approve?ask=wp_item_1");

        // Second sweep does not duplicate ping.
        sweep(&s.k, Utc::now()).await;
        assert!(svc.received.lock().unwrap().is_empty());

        // 410 Gone auto-unsubscribes dead endpoint.
        let ua2 = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap().compute_public_key().unwrap();
        let (st, gone_sub) = s
            .post(
                &mo,
                "/v1/push/subscriptions",
                json!({ "endpoint": format!("{mock_base}/push/gone"), "keys": { "p256dh": B64.encode(ua2.as_ref()), "auth": B64.encode(ua_auth) } }),
            )
            .await;
        assert_eq!(st, 200);
        let gone_id = gone_sub["id"].as_str().unwrap().to_string();
        let (st, tr) = s.post(&mo, "/v1/push/test", json!({})).await;
        assert_eq!(st, 200);
        assert_eq!(tr["removed"], 1);
        assert!(s.k.read(|st| st.web_push.subscription("mo", &gone_id).is_none()));

        // Person erasure purges all remaining web_push state.
        s.k.emit("kernel", Ev::PersonErased { person: "mo".into() }).await.unwrap();
        assert!(s.k.read(|st| st.web_push.for_person("mo").is_empty()));
        s.done().await;
    });
}
