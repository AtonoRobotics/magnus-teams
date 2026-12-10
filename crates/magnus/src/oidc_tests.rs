use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::test]
async fn egress_blocks_private_and_insecure_idp_urls() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    tokio::spawn(async move {
        while let Ok((_sock, _)) = listener.accept().await {
            seen.fetch_add(1, Ordering::SeqCst);
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(crate::vault::Vault::open(dir.path()).unwrap());

    let http_cfg: Cfg = toml::from_str(&format!("issuer = \"http://127.0.0.1:{port}/realms/m\"\nclient_id = \"magnus\"")).unwrap();
    assert!(Provider::new(http_cfg, vault.clone(), false).is_err(), "plain http loopback accepted when private networks disabled");

    let https_cfg: Cfg = toml::from_str(&format!("issuer = \"https://127.0.0.1:{port}/realms/m\"\nclient_id = \"magnus\"")).unwrap();
    let provider = Provider::new(https_cfg, vault, false).unwrap();
    assert!(provider.start(false).await.is_err(), "egress allowed loopback discovery request");
    assert!(provider.password("alice", "pw", None, false).await.is_err(), "egress allowed loopback password grant");
    assert_eq!(hits.load(Ordering::SeqCst), 0, "loopback socket was connected despite allow_private = false");
}

#[test]
fn rejects_userinfo_and_personal_status_credential() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(crate::vault::Vault::open(dir.path()).unwrap());

    let userinfo_iss: Cfg = toml::from_str("issuer = \"https://user:pass@id.example/realms/m\"\nclient_id = \"magnus\"").unwrap();
    assert!(Provider::new(userinfo_iss, vault.clone(), true).is_err());

    let userinfo_admin: Cfg = toml::from_str("issuer = \"https://id.example/realms/m\"\nclient_id = \"magnus\"\nstatus_admin_url = \"https://u:p@admin.example\"").unwrap();
    assert!(Provider::new(userinfo_admin, vault.clone(), true).is_err());

    for cred in ["connector_gmail__mo", "computer-ca-mo", "payments/card/mo"] {
        let cfg: Cfg =
            toml::from_str(&format!("issuer = \"https://id.example/realms/m\"\nclient_id = \"magnus\"\nstatus_client = \"status\"\nstatus_credential = \"{cred}\"")).unwrap();
        assert!(Provider::new(cfg, vault.clone(), true).is_err(), "{cred} was accepted as status_credential");
    }
}
