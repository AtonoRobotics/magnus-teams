use super::*;
use crate::admin_app::guard::mark;
use crate::admin_app::tests::server_with;
use axum::Router;
use chrono::Utc;
use reqwest::Method;
use serde_json::json;

#[test]
fn validates_adapter_ids() {
    assert!(valid_adapter_id("claude"));
    assert!(valid_adapter_id("openai_1-a"));
    assert!(valid_adapter_id(&"a".repeat(MAX_ADAPTER_ID_CHARS)));

    for bad in ["", "../evil", "a/b", "Claude", "bad..id", "with space", &"a".repeat(MAX_ADAPTER_ID_CHARS + 1)] {
        assert!(!valid_adapter_id(bad), "expected invalid adapter id: {bad:?}");
    }
}

#[test]
fn resolves_only_allowlisted_regular_binaries_in_install_dir() {
    let dir = tempfile::tempdir().unwrap();
    let install = dir.path().join("install");
    let outside = dir.path().join("outside");
    let empty_install = dir.path().join("empty_install");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&empty_install).unwrap();

    let allowed = install.join("magnus-adapter-anthropic");
    let unallowlisted = install.join("other-bin");
    let evil = outside.join("evil");
    std::fs::write(&allowed, b"bin").unwrap();
    std::fs::write(&unallowlisted, b"bin").unwrap();
    std::fs::write(&evil, b"evil").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&evil, install.join("magnus-adapter-openai")).unwrap();

    let canon = std::fs::canonicalize(&allowed).unwrap().to_string_lossy().into_owned();
    assert_eq!(resolve_adapter_command_in(&install, &["magnus-adapter-anthropic".into()]).unwrap(), vec![canon.clone()]);
    assert_eq!(resolve_adapter_command_in(&install, &[allowed.to_string_lossy().into_owned()]).unwrap(), vec![canon]);

    assert!(resolve_adapter_command_in(&install, &[]).is_err());
    assert!(resolve_adapter_command_in(&install, &["magnus-adapter-anthropic".into(), "--flag".into()]).is_err());
    assert!(resolve_adapter_command_in(&install, &["/bin/sh".into(), "-c".into(), "id".into()]).is_err());
    assert!(resolve_adapter_command_in(&install, &["other-bin".into()]).is_err());
    assert!(resolve_adapter_command_in(&install, &[evil.to_string_lossy().into_owned()]).is_err());
    #[cfg(unix)]
    assert!(resolve_adapter_command_in(&install, &["magnus-adapter-openai".into()]).is_err(), "symlink escaping install dir must fail");
    assert!(resolve_adapter_command_in(&empty_install, &["magnus-adapter-anthropic".into()]).is_err());
}

#[test]
fn adapter_credential_refuses_personal_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(Vault::open(dir.path()).unwrap());
    vault.put("connector_gmail__mo", "mo-token").unwrap();
    vault.put("computer-ca-mo", "mo-ca").unwrap();
    vault.put("anthropic_key", "org-key").unwrap();

    let adapters = Adapters::new(dir.path(), vault.clone(), &[], crate::spawn::HostEnv::from_process());
    assert_eq!(adapters.credential(&Some("connector_gmail__mo".into())), None);
    assert_eq!(adapters.credential(&Some("computer-ca-mo".into())), None);
    assert_eq!(adapters.credential(&Some("anthropic_key".into())), Some("org-key".into()));

    adapters.store_refreshed(&Some("connector_gmail__mo".into()), "overwritten");
    adapters.store_refreshed(&Some("computer-ca-mo".into()), "overwritten");
    assert_eq!(vault.get("connector_gmail__mo").unwrap().unwrap().expose(), "mo-token");
    assert_eq!(vault.get("computer-ca-mo").unwrap().unwrap().expose(), "mo-ca");
}

#[tokio::test(flavor = "multi_thread")]
async fn put_adapter_rejects_bad_ids_commands_and_personal_secrets() {
    let s = server_with("", |_| Router::new()).await;
    s.k.vault.put("connector_gmail__mo", "mo-secret").unwrap();
    let sam = s.token("sam").await;
    mark(&sam, Utc::now());

    for bad_id in ["bad..id", "a%2Fb", "Evil"] {
        let (st, v) = s.call(&sam, Method::PUT, &format!("/v1/adapters/{bad_id}"), Some(json!({ "command": ["magnus-adapter-anthropic"] }))).await;
        assert_eq!(st, 400, "accepted invalid adapter id {bad_id}: {v}");
    }

    let (st, v) = s.call(&sam, Method::PUT, "/v1/adapters/evil", Some(json!({ "command": ["/bin/sh", "-c", "true"] }))).await;
    assert_eq!(st, 400, "{v}");

    let (st, v) = s.call(&sam, Method::PUT, "/v1/adapters/evil", Some(json!({ "command": ["magnus-adapter-anthropic", "--extra"] }))).await;
    assert_eq!(st, 400, "{v}");

    let (st, v) =
        s.call(&sam, Method::PUT, "/v1/adapters/claude", Some(json!({ "command": ["magnus-adapter-anthropic"], "settings": { "credential": "connector_gmail__mo" } }))).await;
    assert_eq!(st, 403, "{v}");

    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn launching_one_adapter_does_not_block_other_adapters_or_list() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(Vault::open(dir.path()).unwrap());
    let fast_cfg = config::Adapter { id: "fast".into(), command: vec!["sleep".into(), "3600".into()], settings: Default::default() };
    let slow_cfg = config::Adapter { id: "slow".into(), command: vec!["sleep".into(), "5".into()], settings: Default::default() };
    let adapters = Arc::new(Adapters::new(dir.path(), vault, &[fast_cfg, slow_cfg], crate::spawn::HostEnv::from_process()));
    adapters.install_served("fast", dir.path().join("fast.sock")).await;

    let slow_adapters = adapters.clone();
    let slow_task = tokio::spawn(async move { slow_adapters.get("slow").await });
    tokio::time::sleep(Duration::from_millis(120)).await;

    let fast = tokio::time::timeout(Duration::from_millis(500), adapters.get("fast")).await;
    assert!(fast.is_ok(), "fast adapter blocked while slow adapter launched");
    assert!(fast.unwrap().is_ok());

    let listed = tokio::time::timeout(Duration::from_millis(500), adapters.list()).await;
    assert!(listed.is_ok(), "adapter list blocked while slow adapter launched");

    slow_task.abort();
}
