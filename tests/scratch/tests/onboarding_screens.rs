//! The onboarding flow and the You page in the real app
//! (`desktop/tests/onboarding-screens.mjs`), for a newcomer.
use magnus_invariants::*;
use magnus_scratch::*;
use serde_json::json;
fn workspace_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newcomer_is_onboarded_and_has_a_page() {
    let model = FakeModel::start(script(|_| async move { Reply::Text("Recorded.".into()) })).await;
    let app = TestServer::start(Spec::default(), &model).await;
    let carol = app.api("carol");
    let (status, fact) = carol.post("/v1/memory", json!({ "fact": "Prefers short updates, three bullets at most" })).await;
    assert!(status.is_success(), "{fact}");
    let (status, routine) = carol.post("/v1/schedules", json!({ "text": "Summarise urgent mail every weekday morning", "daily_at": "08:30" })).await;
    assert!(status.is_success(), "{routine}");
    assert!(set_password(&app, "carol", PASSWORD));
    let out = tokio::process::Command::new("node")
        .arg(workspace_root().join("desktop/tests/onboarding-screens.mjs"))
        .env("MAGNUS_URL", &app.base)
        .env("MAGNUS_PASSWORD", PASSWORD)
        .env("MAGNUS_CHROMIUM", chromium())
        .envs(shots())
        .output()
        .await
        .unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    println!("{}", String::from_utf8_lossy(&out.stdout));
}
