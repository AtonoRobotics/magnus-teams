//! A session works only from its own device (2026-11-23): through the
//! tunnel, the paired computer a request presents must be the session
//! person's, and the session's own when it was bound to one. Against a
//! kernel booted on a fresh database (`admin_app::tests`), with device
//! certificates configured.

use super::CERT_HEADER;
use crate::admin_app::tests::{server_with, Server};
use axum::Router;

const CERTS: &str = "[client_certs]\nhostname = \"magnus.example\"\nzone_id = \"zone\"\n";

/// A request for `/v1/me` as cloudflared forwards it, with `fp` as the
/// certificate the edge saw; its status.
async fn me_through_the_tunnel(s: &Server, token: &str, fp: &str) -> u16 {
    let r = reqwest::Client::new().get(format!("{}/v1/me", s.base)).bearer_auth(token).header("cf-connecting-ip", "203.0.113.9").header(CERT_HEADER, fp);
    r.send().await.unwrap().status().as_u16()
}

/// The same request from the LAN, where no certificate is asked for.
async fn me_on_the_lan(s: &Server, token: &str, fp: &str) -> u16 {
    let r = reqwest::Client::new().get(format!("{}/v1/me", s.base)).bearer_auth(token).header(CERT_HEADER, fp);
    r.send().await.unwrap().status().as_u16()
}

/// A session token copied off Mo's computer used to work from any paired
/// computer, Sam's included, and from Mo's other one after it was bound.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_works_through_the_tunnel_only_from_its_own_device() {
    let s = server_with(CERTS, |_| Router::new()).await;
    let (mo_a, mo_b, sams) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    let device_a = s.k.devices.paired_for_test("mo", &mo_a);
    s.k.devices.paired_for_test("mo", &mo_b);
    s.k.devices.paired_for_test("sam", &sams);
    let token = s.token("mo").await;

    assert_eq!(me_through_the_tunnel(&s, &token, &sams).await, 401, "Mo's session passed with Sam's computer");
    assert_eq!(me_through_the_tunnel(&s, &token, &mo_a).await, 200, "Mo's session was refused on Mo's computer");
    assert_eq!(me_through_the_tunnel(&s, &token, &"d".repeat(64)).await, 401, "an unpaired certificate passed");

    // Bound to computer A, the session works from A alone.
    s.k.accounts.bind_session_device(&token, &device_a).await.unwrap();
    assert_eq!(me_through_the_tunnel(&s, &token, &mo_b).await, 401, "a session bound to A passed with Mo's other computer");
    assert_eq!(me_through_the_tunnel(&s, &token, &mo_a).await, 200, "a session bound to A was refused on A");

    // The LAN keeps what `admit` says: no certificate is asked for there.
    assert_eq!(me_on_the_lan(&s, &token, &sams).await, 200, "the LAN was held to the tunnel's device rule");
    s.done().await;
}

#[test]
fn a_device_holds_for_its_own_persons_session_and_its_own_bound_one() {
    let d = super::Device {
        id: "dev_a".into(),
        person: "Mo".into(),
        name: "laptop".into(),
        cloudflare_id: String::new(),
        fingerprint: "aa".into(),
        cloudflare_fingerprint: String::new(),
        serial: String::new(),
        created: chrono::Utc::now(),
        revoked: None,
    };
    assert!(super::session_holds(&d, "mo", None).is_ok());
    assert!(super::session_holds(&d, "mo", Some("dev_a")).is_ok());
    assert!(super::session_holds(&d, "sam", None).is_err());
    assert!(super::session_holds(&d, "sam", Some("dev_a")).is_err(), "someone else's session bound to this computer");
    assert!(super::session_holds(&d, "mo", Some("dev_b")).is_err());
}

#[test]
fn forget_person_removes_only_that_persons_devices() {
    let dir = tempfile::tempdir().unwrap();
    let path = super::file(dir.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut all = std::collections::BTreeMap::new();
    for (id, person) in [("dev_mo", "mo"), ("dev_sam", "sam")] {
        all.insert(
            id.to_string(),
            super::Device {
                id: id.into(),
                person: person.into(),
                name: format!("{person}'s Mac"),
                cloudflare_id: format!("cf-{person}"),
                fingerprint: "b".repeat(64),
                cloudflare_fingerprint: String::new(),
                serial: String::new(),
                created: chrono::Utc::now(),
                revoked: None,
            },
        );
    }
    std::fs::write(&path, serde_json::to_vec(&all).unwrap()).unwrap();
    let devs = super::Devices::open(dir.path()).unwrap();
    assert_eq!(devs.forget_person("mo"), 1);
    assert_eq!(devs.forget_person("mo"), 0);
    let left: Vec<_> = devs.list(None).into_iter().map(|d| d.person).collect();
    assert_eq!(left, vec!["sam".to_string()]);
}

fn dummy_csr() -> String {
    format!("-----BEGIN CERTIFICATE REQUEST-----\n{}\n-----END CERTIFICATE REQUEST-----", "A".repeat(80))
}

async fn delayed_cloudflare(delay_ms: u64) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = calls.clone();
    let app = Router::new().route(
        "/zones/{zone}/client_certificates",
        axum::routing::post(move || {
            let count = count.clone();
            async move {
                let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                axum::Json(serde_json::json!({
                    "success": true,
                    "result": {
                        "id": format!("cf-cert-{n}"),
                        "certificate": "-----BEGIN CERTIFICATE-----\nYQ==\n-----END CERTIFICATE-----\n",
                        "fingerprint_sha256": "61:61",
                        "serial_number": format!("{n}")
                    }
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), calls)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_issues_respect_hourly_limit_via_in_flight_slots() {
    let dir = tempfile::tempdir().unwrap();
    let devices = std::sync::Arc::new(super::Devices::open(dir.path()).unwrap());
    let (api, calls) = delayed_cloudflare(40).await;
    let total = super::MAX_PER_HOUR + 4;
    let mut set = tokio::task::JoinSet::new();
    for i in 0..total {
        let d = devices.clone();
        let api = api.clone();
        set.spawn(async move {
            let cf = super::Cloudflare { api, zone: "zone1".into(), token: "tok".into(), days: 365 };
            d.issue(&cf, "ada", &format!("box {i}"), &dummy_csr()).await
        });
    }
    let mut ok = 0;
    let mut limited = 0;
    while let Some(res) = set.join_next().await {
        match res.unwrap() {
            Ok(_) => ok += 1,
            Err(super::IssueError::Limited(_)) => limited += 1,
            Err(other) => panic!("unexpected issue error: {other}"),
        }
    }
    assert_eq!(ok, super::MAX_PER_HOUR);
    assert_eq!(limited, 4);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), super::MAX_PER_HOUR);
    assert!(devices.inner.lock().unwrap().in_flight.is_empty());
}

#[tokio::test]
async fn expired_issued_history_timestamps_are_pruned_before_check() {
    let dir = tempfile::tempdir().unwrap();
    let devices = super::Devices::open(dir.path()).unwrap();
    let (api, _calls) = delayed_cloudflare(0).await;
    let old = chrono::Utc::now() - chrono::Duration::hours(2);
    {
        let mut g = devices.inner.lock().unwrap();
        g.issued.insert("ada".into(), vec![old; super::MAX_PER_HOUR]);
        for i in 0..=super::MAX_ISSUED_HISTORY_PEOPLE {
            g.issued.insert(format!("stale-{i}"), vec![old]);
        }
    }
    let cf = super::Cloudflare { api, zone: "zone1".into(), token: "tok".into(), days: 365 };
    devices.issue(&cf, "ada", "fresh-box", &dummy_csr()).await.unwrap();
    let g = devices.inner.lock().unwrap();
    assert_eq!(g.issued.len(), 1);
    assert_eq!(g.issued["ada"].len(), 1);
}
