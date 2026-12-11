//! End-to-end integration and security tests for Stage 7 channels:
//! Unified ChannelDriver registry, Email-CC (SPF/DKIM/DMARC & CC scoping),
//! Microsoft Teams (JWKS/ES256 JWT, SSRF serviceUrl, Adaptive Cards, @mention),
//! and WhatsApp Cloud API (verify token, X-Hub-Signature-256, LINK, buttons).

use super::deliver::{self, Seen};
use super::email_cc::auth::sign_gateway;
use super::telegram::tests::{approval, midday, ANSWER, WAIT_TICK, WAIT_TICKS};
use super::*;
use crate::admin_app::tests::{server_with, Server};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chrono::Utc;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..WAIT_TICKS {
        if f() {
            return;
        }
        tokio::time::sleep(WAIT_TICK).await;
    }
    panic!("timed out waiting for: {what}");
}

#[derive(Clone, Default)]
struct RelayCapture {
    sent: Arc<Mutex<Vec<Value>>>,
}

async fn relay_post(State(cap): State<RelayCapture>, Json(body): Json<Value>) -> Json<Value> {
    cap.sent.lock().unwrap().push(body);
    Json(json!({ "ok": true }))
}

#[derive(Clone)]
struct MockMsteams {
    jwks: Value,
    activities: Arc<Mutex<Vec<(String, String, Value)>>>,
}

async fn ms_jwks(State(ms): State<MockMsteams>) -> Json<Value> {
    Json(ms.jwks.clone())
}

async fn ms_token() -> Json<Value> {
    Json(json!({ "access_token": "ms-bot-bearer", "expires_in": 3600 }))
}

async fn ms_post_activity(State(ms): State<MockMsteams>, Path(conv): Path<String>, Json(body): Json<Value>) -> Json<Value> {
    let mut g = ms.activities.lock().unwrap();
    let id = format!("ms-act-{}", g.len() + 1);
    g.push(("POST".into(), conv, body));
    Json(json!({ "id": id }))
}

async fn ms_put_activity(State(ms): State<MockMsteams>, Path((conv, act)): Path<(String, String)>, Json(body): Json<Value>) -> Json<Value> {
    ms.activities.lock().unwrap().push((format!("PUT:{act}"), conv, body));
    Json(json!({ "id": act }))
}

#[derive(Clone, Default)]
struct MockWhatsapp {
    sent: Arc<Mutex<Vec<Value>>>,
}

async fn wa_send(State(wa): State<MockWhatsapp>, Path(_pid): Path<String>, Json(body): Json<Value>) -> Json<Value> {
    let mut g = wa.sent.lock().unwrap();
    let id = format!("wamid.out.{}", g.len() + 1);
    g.push(body);
    Json(json!({ "messaging_product": "whatsapp", "messages": [{ "id": id }] }))
}

fn build_es256_jwt(pair: &EcdsaKeyPair, kid: &str, claims: &Value) -> String {
    let h = B64.encode(json!({ "typ": "JWT", "alg": "ES256", "kid": kid }).to_string().as_bytes());
    let p = B64.encode(claims.to_string().as_bytes());
    let input = format!("{h}.{p}");
    let sig = pair.sign(&SystemRandom::new(), input.as_bytes()).unwrap();
    format!("{input}.{}", B64.encode(sig.as_ref()))
}

async fn serve_channel_model(s: &Server) {
    use magnus_adapter_proto::{self as proto, ErrorClass, Event, Request, Usage};
    async fn answer(req: Request, mut sink: proto::Sink) -> anyhow::Result<()> {
        let Request::Complete(p) = req else {
            return match req {
                Request::Quote { .. } => sink.send(&Event::Quote { input_usd: 0.0, output_usd: 0.0 }).await,
                Request::EstimatePrompt(_) => sink.send(&Event::PromptSize { input_tokens: 10 }).await,
                _ => sink.error(ErrorClass::InvalidRequest, "not served here").await,
            };
        };
        sink.send(&Event::Usage(Usage { input_tokens: 10, output_tokens: 10, cache_read_tokens: 0, cache_write_tokens: 0, cost_usd: 0.0 })).await?;
        let first = p.tools.first().map(|t| t.name.clone()).unwrap_or_default();
        match first.as_str() {
            "classify" => sink.send(&Event::ToolCall { id: "c1".into(), name: first, input: json!({ "sensitive": false, "finding": "" }) }).await?,
            "review" | "monitor" => sink.send(&Event::ToolCall { id: "c1".into(), name: first, input: json!({ "decision": "allow", "reason": "fine" }) }).await?,
            "screen" => sink.send(&Event::ToolCall { id: "c1".into(), name: first, input: json!({ "injection": false, "finding": "" }) }).await?,
            _ if p.tools.iter().any(|t| t.name == "task_complete") => {
                sink.send(&Event::ToolCall {
                    id: "c1".into(),
                    name: "task_complete".into(),
                    input: json!({ "summary": ANSWER, "deliverable": [{ "type": "text", "text": ANSWER }] }),
                })
                .await?;
            }
            _ => sink.send(&Event::Text { text: ANSWER.into() }).await?,
        }
        sink.send(&Event::ServedModel { id: p.model }).await?;
        sink.send(&Event::Done { stop: "end".into() }).await
    }
    let socket = std::env::temp_dir().join(format!("s7-{}.sock", crate::kernel::new_id("a")));
    let path = socket.clone();
    tokio::spawn(async move { proto::serve(&path, answer).await });
    while !socket.exists() {
        tokio::time::sleep(WAIT_TICK).await;
    }
    s.k.adapters.install_served("a", socket).await;
}

#[test]
fn channel_driver_registry_and_backwards_compat() {
    on_big_stacks(async {
        let s = server_with("", |_| Router::new()).await;
        let mo = s.token("mo").await;
        let (st, v) = s.get(&mo, "/v1/channels").await;
        assert_eq!(st, 200);
        let arr = v["channels"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["id"], "telegram");
        assert_eq!(arr[1]["id"], "slack");
        s.done().await;

        assert_eq!(driver::title("email_cc"), "Email");
        assert_eq!(driver::title("msteams"), "Microsoft Teams");
        assert_eq!(driver::title("whatsapp"), "WhatsApp");
        for ch in ["email_cc", "msteams", "whatsapp"] {
            assert!(crate::morning_brief::CHOICES.contains(&ch));
        }

        // Verify all Stage 7 webhooks bypass tunnel device pairing (they self-authenticate).
        let peer: std::net::SocketAddr = "127.0.0.1:9".parse().unwrap();
        let mut tunnel = HeaderMap::new();
        tunnel.insert("cf-connecting-ip", "203.0.113.10".parse().unwrap());
        for (m, p) in email_cc::PUBLIC_PATHS.iter().chain(msteams::PUBLIC_PATHS.iter()).chain(whatsapp::PUBLIC_PATHS.iter()) {
            let method: axum::http::Method = m.parse().unwrap();
            assert!(crate::devices::admit(true, peer, &tunnel, &method, p, false).is_ok(), "{m} {p} should be admitted");
        }
    });
}

#[test]
fn email_cc_auth_rejection_direct_and_cc_scoping() {
    on_big_stacks(async {
        let cap = RelayCapture::default();
        let relay_app = Router::new().route("/relay", post(relay_post)).with_state(cap.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay_base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, relay_app).await });

        let cfg =
            format!("[email_cc]\nenabled = true\naddress = \"magnus@acme.test\"\nallowed_domains = [\"acme.test\"]\nrequire_dmarc = true\nrelay_url = \"{relay_base}/relay\"\n");
        let s = server_with(&cfg, |_| Router::new()).await;
        serve_channel_model(&s).await;
        s.k.vault.put(email_cc::WEBHOOK_SECRET, "mail-hook-secret").unwrap();
        s.k.accounts.set_email("mo", "Mo", Some("mo@acme.test")).await.unwrap();

        let post_signed = |payload: Value, sec: &str, ts: i64| {
            let base = s.base.clone();
            let raw = payload.to_string();
            let sig = sign_gateway(sec, ts, raw.as_bytes());
            async move {
                reqwest::Client::new()
                    .post(format!("{base}{}", email_cc::INBOUND_PATH))
                    .header("content-type", "application/json")
                    .header("x-magnus-timestamp", ts.to_string())
                    .header("x-magnus-signature", sig)
                    .body(raw)
                    .send()
                    .await
                    .unwrap()
                    .status()
                    .as_u16()
            }
        };

        let now = Utc::now().timestamp();
        let good = || {
            json!({
                "from": "Mo <mo@acme.test>",
                "to": ["magnus@acme.test"],
                "cc": [],
                "subject": "Direct request",
                "message_id": "<m1@acme.test>",
                "text": "Plan my Lisbon trip",
                "authentication_results": "mx.acme.test; spf=pass; dkim=pass header.d=acme.test; dmarc=pass"
            })
        };

        // 1. Bad/stale gateway signature fails closed.
        assert_eq!(post_signed(good(), "wrong-secret", now).await, 401);
        assert_eq!(post_signed(good(), "mail-hook-secret", now - 900).await, 401);

        // 2. Bad SPF / DKIM / DMARC / aligned domain / unknown sender fails closed.
        let mut bad_spf = good();
        bad_spf["authentication_results"] = json!("mx.acme.test; spf=fail; dkim=pass header.d=acme.test; dmarc=pass");
        assert_eq!(post_signed(bad_spf, "mail-hook-secret", now).await, 403);

        let mut no_dkim = good();
        no_dkim["authentication_results"] = json!("mx.acme.test; spf=pass; dkim=none; dmarc=pass");
        assert_eq!(post_signed(no_dkim, "mail-hook-secret", now).await, 403);

        let mut bad_dmarc = good();
        bad_dmarc["authentication_results"] = json!("mx.acme.test; spf=pass; dkim=pass header.d=acme.test; dmarc=fail");
        assert_eq!(post_signed(bad_dmarc, "mail-hook-secret", now).await, 403);

        let mut spoofed_dom = good();
        spoofed_dom["authentication_results"] = json!("mx.acme.test; spf=pass; dkim=pass header.d=evil.example; dmarc=pass");
        assert_eq!(post_signed(spoofed_dom, "mail-hook-secret", now).await, 403);

        let mut unknown = good();
        unknown["from"] = json!("stranger@acme.test");
        assert_eq!(post_signed(unknown, "mail-hook-secret", now).await, 403);

        // 3. Auto-responder loop ignored safely.
        let mut loop_mail = good();
        loop_mail["headers"] = json!({ "Auto-Submitted": "auto-replied" });
        assert_eq!(post_signed(loop_mail, "mail-hook-secret", now).await, 200);
        assert_eq!(s.k.read(|st| st.tasks.len()), 0);

        // 4. Verified direct email runs turn and replies via relay, deduped on Message-ID.
        assert_eq!(post_signed(good(), "mail-hook-secret", now).await, 200);
        until("email direct thread", || s.k.read(|st| st.channels.thread_of("mo", email_cc::CHANNEL).is_some())).await;
        assert_eq!(post_signed(good(), "mail-hook-secret", now).await, 200);
        assert_eq!(s.k.read(|st| st.tasks.values().filter(|t| t.person == "mo").count()), 1);

        let ec = email_cc::EmailCc::now(&s.k).unwrap().unwrap();
        let run1 = s.k.read(|st| st.tasks.values().next().unwrap().run_id.clone());
        until("email turn done", || s.k.read(|st| st.runs.get(&run1).is_some_and(|r| r.status.terminal()))).await;
        deliver::sweep(&s.k, &ec, &mut Seen::default(), Utc::now()).await;
        until("direct email reply sent", || cap.sent.lock().unwrap().iter().any(|m| m["to"] == "mo@acme.test" && m["text"].as_str().unwrap_or_default().contains(ANSWER))).await;

        // 5. Verified CC email runs untrusted and replies ONLY to mo@acme.test, never external CC.
        cap.sent.lock().unwrap().clear();
        let cc_mail = json!({
            "from": "mo@acme.test",
            "to": ["partner@external.example"],
            "cc": ["magnus@acme.test"],
            "subject": "Vendor update",
            "message_id": "<cc-1@acme.test>",
            "text": "Summarize this thread for me",
            "auth": { "spf": "pass", "dkim": "pass", "dmarc": "pass", "dkim_domain": "acme.test" }
        });
        assert_eq!(post_signed(cc_mail, "mail-hook-secret", now).await, 200);
        until("cc task asked recorded", || !s.k.read(|st| st.channels.waiting(email_cc::CHANNEL)).is_empty()).await;
        let cc_task = s.k.read(|st| st.channels.waiting(email_cc::CHANNEL)[0].0.clone());
        let cc_run = s.k.read(|st| st.tasks.get(&cc_task).unwrap().run_id.clone());
        until("cc run done", || s.k.read(|st| st.runs.get(&cc_run).is_some_and(|r| r.status.terminal()))).await;
        email_cc::inbound::sweep_asked(&s.k, &ec, Utc::now()).await;
        let sent_msgs = cap.sent.lock().unwrap().clone();
        assert_eq!(sent_msgs.len(), 1);
        assert_eq!(sent_msgs[0]["to"], "mo@acme.test");
        assert_eq!(sent_msgs[0]["in_reply_to"], "<cc-1@acme.test>");
        assert!(!sent_msgs.iter().any(|m| m["to"] == "partner@external.example"), "must never reply-all to external CC recipients");

        s.done().await;
    });
}

#[test]
fn msteams_jwt_ssrf_dm_mention_and_adaptive_card_approval() {
    on_big_stacks(async {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let keypair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let pub_pt = keypair.public_key().as_ref();
        let jwk = json!({
            "kty": "EC",
            "crv": "P-256",
            "kid": "ms-key-1",
            "alg": "ES256",
            "use": "sig",
            "x": B64.encode(&pub_pt[1..33]),
            "y": B64.encode(&pub_pt[33..65]),
        });
        let ms_mock = MockMsteams { jwks: json!({ "keys": [jwk] }), activities: Arc::new(Mutex::new(Vec::new())) };
        let ms_app = Router::new()
            .route("/jwks", get(ms_jwks))
            .route("/token", post(ms_token))
            .route("/v3/conversations/{conv}/activities", post(ms_post_activity))
            .route("/v3/conversations/{conv}/activities/{act}", put(ms_put_activity))
            .with_state(ms_mock.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ms_base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, ms_app).await });

        let cfg = format!(
            "[msteams]\nenabled = true\napp_id = \"bot-app-1\"\ntenant_id = \"tenant-1\"\ntoken_url = \"{ms_base}/token\"\njwks_url = \"{ms_base}/jwks\"\nallowed_service_urls = [\"{ms_base}\"]\n"
        );
        let s = server_with(&cfg, |_| Router::new()).await;
        serve_channel_model(&s).await;
        s.k.vault.put(msteams::APP_SECRET, "ms-secret").unwrap();
        s.k.accounts.set_email("mo", "Mo", Some("mo@acme.test")).await.unwrap();

        let now = Utc::now().timestamp();
        let claims = json!({
            "iss": "https://api.botframework.com",
            "aud": "bot-app-1",
            "tid": "tenant-1",
            "exp": now + 300,
            "nbf": now - 60,
        });
        let valid_jwt = build_es256_jwt(&keypair, "ms-key-1", &claims);

        let post_act = |jwt: Option<&str>, act: Value| {
            let base = s.base.clone();
            let jwt_owned = jwt.map(String::from);
            async move {
                let mut req = reqwest::Client::new().post(format!("{base}{}", msteams::MESSAGES_PATH)).json(&act);
                if let Some(t) = jwt_owned {
                    req = req.bearer_auth(t);
                }
                req.send().await.unwrap().status().as_u16()
            }
        };

        let dm_act = json!({
            "id": "act-dm-1",
            "type": "message",
            "serviceUrl": ms_base,
            "text": "Plan Lisbon itinerary",
            "from": { "id": "u-ms-1", "aadObjectId": "aad-mo", "name": "Mo", "email": "mo@acme.test" },
            "conversation": { "id": "conv-dm-mo", "conversationType": "personal", "tenantId": "tenant-1" }
        });

        // Missing/forged/alg=none/wrong-tid/SSRF rejected.
        assert_eq!(post_act(None, dm_act.clone()).await, 401);
        let alg_none = format!("{}.{}.", B64.encode(b"{\"alg\":\"none\"}"), B64.encode(claims.to_string().as_bytes()));
        assert_eq!(post_act(Some(&alg_none), dm_act.clone()).await, 401);
        let wrong_tid = build_es256_jwt(&keypair, "ms-key-1", &json!({ "iss": "https://api.botframework.com", "aud": "bot-app-1", "tid": "evil-tenant", "exp": now + 300 }));
        assert_eq!(post_act(Some(&wrong_tid), dm_act.clone()).await, 401);

        let mut ssrf_act = dm_act.clone();
        ssrf_act["serviceUrl"] = json!("https://169.254.169.254/latest");
        assert_eq!(post_act(Some(&valid_jwt), ssrf_act).await, 400);

        // Valid JWT personal DM auto-links verified email and runs turn.
        assert_eq!(post_act(Some(&valid_jwt), dm_act).await, 200);
        until("msteams linked", || s.k.read(|st| st.channels.binding_of("mo", msteams::CHANNEL).is_some())).await;
        let run_id = s.k.read(|st| st.tasks.values().next().unwrap().run_id.clone());
        until("msteams DM run done", || s.k.read(|st| st.runs.get(&run_id).is_some_and(|r| r.status.terminal()))).await;

        let ms = msteams::Msteams::now(&s.k).unwrap().unwrap();
        deliver::sweep(&s.k, &ms, &mut Seen::default(), midday()).await;
        assert!(ms_mock.activities.lock().unwrap().iter().any(|(_, c, b)| c == "conv-dm-mo" && b["text"].as_str().unwrap_or_default().contains(ANSWER)));

        // Interactive Adaptive Card approval & callback resolution + PUT settle.
        approval(&s, "item_ms_1").await;
        deliver::sweep(&s.k, &ms, &mut Seen::default(), midday()).await;
        assert!(ms_mock.activities.lock().unwrap().iter().any(|(_, _, b)| b["attachments"][0]["content"]["actions"][0]["data"]["magnus_action"] == "approve"));

        let card_press = json!({
            "id": "act-card-1",
            "type": "message",
            "serviceUrl": ms_base,
            "value": { "magnus_action": "approve", "item": "item_ms_1" },
            "from": { "id": "u-ms-1", "aadObjectId": "aad-mo" },
            "conversation": { "id": "conv-dm-mo", "conversationType": "personal", "tenantId": "tenant-1" }
        });
        assert_eq!(post_act(Some(&valid_jwt), card_press).await, 200);
        assert_eq!(s.k.read(|st| st.inbox.items().get("item_ms_1").and_then(|i| i.resolution.as_ref().map(|r| r.0.clone()))), Some("approve".into()));
        assert!(ms_mock.activities.lock().unwrap().iter().any(|(op, c, _)| op.starts_with("PUT:") && c == "conv-dm-mo"));

        // Channel mention runs untrusted and triggers sweep_asked cleanly.
        let mention_act = json!({
            "id": "act-ch-1",
            "type": "message",
            "serviceUrl": ms_base,
            "text": "<at>Magnus</at> status check",
            "from": { "id": "u-ms-1", "aadObjectId": "aad-mo", "email": "mo@acme.test" },
            "conversation": { "id": "conv-chan-1", "conversationType": "channel", "tenantId": "tenant-1" }
        });
        assert_eq!(post_act(Some(&valid_jwt), mention_act).await, 200);
        until("msteams mention asked", || !s.k.read(|st| st.channels.waiting(msteams::CHANNEL)).is_empty()).await;
        let ch_task = s.k.read(|st| st.channels.waiting(msteams::CHANNEL)[0].0.clone());
        let ch_run = s.k.read(|st| st.tasks.get(&ch_task).unwrap().run_id.clone());
        until("msteams mention done", || s.k.read(|st| st.runs.get(&ch_run).is_some_and(|r| r.status.terminal()))).await;
        msteams::inbound::sweep_asked(&s.k, &ms, midday()).await;
        assert!(ms_mock.activities.lock().unwrap().iter().any(|(_, c, b)| c == "conv-chan-1" && b["text"].as_str().unwrap_or_default().contains(ANSWER)));

        s.done().await;
    });
}

#[test]
fn whatsapp_webhook_hmac_link_dm_and_interactive_approval() {
    on_big_stacks(async {
        let wa_mock = MockWhatsapp::default();
        let wa_app = Router::new().route("/{pid}/messages", post(wa_send)).with_state(wa_mock.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let wa_base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, wa_app).await });

        let cfg = format!("[whatsapp]\nenabled = true\nphone_number_id = \"9990001\"\napi_url = \"{wa_base}\"\n");
        let s = server_with(&cfg, |_| Router::new()).await;
        serve_channel_model(&s).await;
        s.k.vault.put(whatsapp::ACCESS_TOKEN_SECRET, "wa-tok").unwrap();
        s.k.vault.put(whatsapp::APP_SECRET, "wa-app-sec").unwrap();
        s.k.vault.put(whatsapp::VERIFY_TOKEN_SECRET, "wa-verify-42").unwrap();

        // GET challenge verification.
        let client = reqwest::Client::new();
        let bad_get = client.get(format!("{}{}?hub.mode=subscribe&hub.verify_token=wrong&hub.challenge=ch1", s.base, whatsapp::WEBHOOK_PATH)).send().await.unwrap();
        assert_eq!(bad_get.status().as_u16(), 403);
        let ok_get = client.get(format!("{}{}?hub.mode=subscribe&hub.verify_token=wa-verify-42&hub.challenge=ch_ok_9", s.base, whatsapp::WEBHOOK_PATH)).send().await.unwrap();
        assert_eq!(ok_get.status().as_u16(), 200);
        assert_eq!(ok_get.text().await.unwrap(), "ch_ok_9");

        let post_wa = |payload: Value, sig: Option<&str>| {
            let base = s.base.clone();
            let body = payload.to_string();
            let sig_hdr = sig.map(String::from).unwrap_or_else(|| whatsapp::inbound::sign_payload("wa-app-sec", body.as_bytes()));
            async move {
                reqwest::Client::new()
                    .post(format!("{base}{}", whatsapp::WEBHOOK_PATH))
                    .header("x-hub-signature-256", sig_hdr)
                    .header("content-type", "application/json")
                    .body(body)
                    .send()
                    .await
                    .unwrap()
                    .status()
                    .as_u16()
            }
        };

        // Invalid HMAC signature rejected.
        let unlinked_msg = json!({
            "entry": [{ "changes": [{ "value": {
                "metadata": { "phone_number_id": "9990001" },
                "contacts": [{ "wa_id": "15550199", "profile": { "name": "Mo" } }],
                "messages": [{ "id": "wamid.1", "from": "15550199", "type": "text", "text": { "body": "hi" } }]
            } }] }]
        });
        assert_eq!(post_wa(unlinked_msg.clone(), Some("sha256=deadbeef")).await, 401);

        // Unlinked sender is NOT auto-bound by profile name "Mo".
        assert_eq!(post_wa(unlinked_msg, None).await, 200);
        assert!(s.k.read(|st| st.channels.bound(whatsapp::CHANNEL, "15550199").is_none()));

        // Mo creates one-time code in app and sends `LINK <code>` in WhatsApp.
        let mo = s.token("mo").await;
        let (st, link_res) = s.post(&mo, "/v1/channels/whatsapp/link", json!({})).await;
        assert_eq!(st, 200, "{link_res}");
        let code = link_res["code"].as_str().unwrap().to_string();

        let link_hook = json!({
            "entry": [{ "changes": [{ "value": {
                "metadata": { "phone_number_id": "9990001" },
                "contacts": [{ "wa_id": "15550199", "profile": { "name": "Mo" } }],
                "messages": [{ "id": "wamid.link", "from": "15550199", "type": "text", "text": { "body": format!("LINK {code}") } }]
            } }] }]
        });
        assert_eq!(post_wa(link_hook, None).await, 200);
        assert_eq!(s.k.read(|st| st.channels.bound(whatsapp::CHANNEL, "15550199").map(|b| b.person.clone())), Some("mo".into()));

        // Direct text turn + dedup replay.
        let dm = json!({
            "entry": [{ "changes": [{ "value": {
                "metadata": { "phone_number_id": "9990001" },
                "messages": [{ "id": "wamid.dm1", "from": "15550199", "type": "text", "text": { "body": "Plan Lisbon trip" } }]
            } }] }]
        });
        assert_eq!(post_wa(dm.clone(), None).await, 200);
        assert_eq!(post_wa(dm, None).await, 200);
        assert_eq!(s.k.read(|st| st.tasks.values().filter(|t| t.person == "mo").count()), 1);

        let wa = whatsapp::Whatsapp::now(&s.k).unwrap().unwrap();
        let run_id = s.k.read(|st| st.tasks.values().next().unwrap().run_id.clone());
        until("whatsapp dm done", || s.k.read(|st| st.runs.get(&run_id).is_some_and(|r| r.status.terminal()))).await;
        deliver::sweep(&s.k, &wa, &mut Seen::default(), midday()).await;
        assert!(wa_mock.sent.lock().unwrap().iter().any(|b| b["to"] == "15550199" && b.pointer("/text/body").and_then(Value::as_str).unwrap_or_default().contains(ANSWER)));

        // Approval ask & interactive button reply.
        approval(&s, "item_wa_1").await;
        deliver::sweep(&s.k, &wa, &mut Seen::default(), midday()).await;
        assert!(wa_mock
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|b| b["type"] == "interactive" && b.pointer("/interactive/action/buttons/0/reply/id") == Some(&json!("approve:item_wa_1"))));

        let btn_reply = json!({
            "entry": [{ "changes": [{ "value": {
                "metadata": { "phone_number_id": "9990001" },
                "messages": [{ "id": "wamid.btn1", "from": "15550199", "type": "interactive", "interactive": { "type": "button_reply", "button_reply": { "id": "approve:item_wa_1", "title": "Approve" } } }]
            } }] }]
        });
        assert_eq!(post_wa(btn_reply, None).await, 200);
        assert_eq!(s.k.read(|st| st.inbox.items().get("item_wa_1").and_then(|i| i.resolution.as_ref().map(|r| r.0.clone()))), Some("approve".into()));

        s.done().await;
    });
}
