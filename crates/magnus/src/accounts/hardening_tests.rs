use super::tests::{cfg, db};
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn email_uniqueness_credentials_sessions_and_resets() {
    let (_db, url) = db().await;
    let accounts = Accounts::open(&url, cfg()).await.unwrap();
    let (client, conn) = tokio_postgres::connect(&url, tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    // 1. Duplicate email rejection (case-insensitive) in add_person, set_email, invite_person.
    accounts.add_person("ada", "Ada", Some("Shared@Example.com")).await.unwrap();
    assert!(accounts.is_local_fresh("Ada").await, "is_local_fresh should normalize mixed-case id");
    assert!(accounts.add_person("bea", "Bea", Some(" shared@example.com ")).await.is_err());
    accounts.add_person("bea", "Bea", Some("bea@example.com")).await.unwrap();
    assert!(accounts.set_email("bea", "Bea", Some("SHARED@EXAMPLE.COM")).await.is_err());
    assert!(accounts.invite_person("cam", "Cam", Some("Shared@Example.com"), Role::Member).await.is_err());
    // Same account updating its own email case succeeds.
    accounts.set_email("ada", "Ada", Some("shared@example.com")).await.unwrap();

    // 2. invite_again rejects Active and Disabled accounts.
    accounts.set_status("bea", Status::Active).await.unwrap();
    assert_eq!(accounts.invite_again("bea", "bea@example.com").await.unwrap(), None);
    accounts.set_status("bea", Status::Disabled).await.unwrap();
    assert_eq!(accounts.invite_again("bea", "bea@example.com").await.unwrap(), None);

    // 3. enroll_totp clears account_totp_steps.
    accounts.set_status("ada", Status::Active).await.unwrap();
    accounts.set_password("ada", "ada-long-password").await.unwrap();
    let uri = accounts.enroll_totp("ada").await.unwrap();
    let secret = uri.split("secret=").nth(1).and_then(|s| s.split('&').next()).unwrap();
    let secret = crate::totp::base32_decode(secret).unwrap();
    let at = chrono::Utc::now();
    let code = crate::totp::generate(&secret, (at.timestamp().div_euclid(30)) as u64, 6);
    let counter = Accounts::network_counter("ada");
    assert!(matches!(accounts.sign_in_counted_with_code_at("ada", "ada-long-password", Some(&code), &counter, at).await.unwrap(), Ok(())));
    let steps_before: i64 = client.query_one("SELECT count(*) FROM public.account_totp_steps WHERE person = 'ada'", &[]).await.unwrap().get(0);
    assert_eq!(steps_before, 1);
    accounts.enroll_totp("ada").await.unwrap();
    let steps_after: i64 = client.query_one("SELECT count(*) FROM public.account_totp_steps WHERE person = 'ada'", &[]).await.unwrap().get(0);
    assert_eq!(steps_after, 0, "re-enrolling TOTP must clear old replay steps");

    // 4. clear_credentials_for_disabled drops person/password/totp/invites/reset_tokens, preserves status/role.
    accounts.add_person("adm2", "Admin Two", None).await.unwrap();
    accounts.set_status("adm2", Status::Active).await.unwrap();
    accounts.set_role("adm2", Role::Admin).await.unwrap();
    accounts.set_role("ada", Role::Admin).await.unwrap();
    accounts.request_reset("shared@example.com").await.unwrap().expect("reset request");
    accounts.set_status("ada", Status::Disabled).await.unwrap();
    accounts.clear_credentials_for_disabled("ada").await.unwrap();
    assert_eq!(accounts.status("ada").await, Status::Disabled);
    assert_eq!(accounts.role("ada").await, Role::Admin);
    assert!(!accounts.has_password("ada").await);
    assert!(!accounts.has_totp("ada").await);
    assert!(!accounts.is_local_fresh("ada").await);
    let inv_left: i64 = client.query_one("SELECT count(*) FROM public.account_invites WHERE person = 'ada'", &[]).await.unwrap().get(0);
    let rst_left: i64 = client.query_one("SELECT count(*) FROM public.account_reset_tokens WHERE person = 'ada'", &[]).await.unwrap().get(0);
    assert_eq!((inv_left, rst_left), (0, 0));
    // Email is now reusable after disabled account's credentials were cleared.
    accounts.add_person("ada2", "Ada Two", Some("shared@example.com")).await.unwrap();

    // 5. set_temporary_password and choose_password clear account_reset_tokens, and choose_password refuses Disabled.
    accounts.set_status("ada2", Status::Active).await.unwrap();
    accounts.set_password("ada2", "ada2-long-password").await.unwrap();
    accounts.request_reset("shared@example.com").await.unwrap().expect("reset token");
    accounts.set_temporary_password("ada2", "temp-pass-one").await.unwrap();
    let rst_after_temp: i64 = client.query_one("SELECT count(*) FROM public.account_reset_tokens WHERE person = 'ada2'", &[]).await.unwrap().get(0);
    assert_eq!(rst_after_temp, 0, "set_temporary_password must clear reset tokens");
    client.execute("INSERT INTO public.account_reset_tokens (hash, person, requested, expires) VALUES ('h1', 'ada2', now(), now() + '1 hour'::interval)", &[]).await.unwrap();
    assert!(matches!(accounts.choose_password("ada2", "temp-pass-one", "ada2-chosen-pw", Via::Network).await.unwrap(), Ok(())));
    let rst_after_choose: i64 = client.query_one("SELECT count(*) FROM public.account_reset_tokens WHERE person = 'ada2'", &[]).await.unwrap().get(0);
    assert_eq!(rst_after_choose, 0, "choose_password must clear reset tokens");
    accounts.set_temporary_password("ada2", "temp-pass-two").await.unwrap();
    accounts.set_status("ada2", Status::Disabled).await.unwrap();
    assert!(matches!(accounts.choose_password("ada2", "temp-pass-two", "ada2-new-pw", Via::Network).await.unwrap(), Err(SignInError::Rejected)));
    assert_eq!(accounts.status("ada2").await, Status::Disabled);

    // 6. bind_session_device binds once and does not overwrite existing binding.
    accounts.add_person("devu", "DevU", None).await.unwrap();
    accounts.set_status("devu", Status::Active).await.unwrap();
    let (_, tok_bound) = accounts.open_session("devu", "app", Some("dev-first")).await.unwrap();
    accounts.bind_session_device(&tok_bound, "dev-second").await.unwrap();
    assert_eq!(accounts.session(&tok_bound).await.unwrap().unwrap().device.as_deref(), Some("dev-first"));
    let (_, tok_free) = accounts.open_session("devu", "app", None).await.unwrap();
    accounts.bind_session_device(&tok_free, "dev-a").await.unwrap();
    accounts.bind_session_device(&tok_free, "dev-b").await.unwrap();
    assert_eq!(accounts.session(&tok_free).await.unwrap().unwrap().device.as_deref(), Some("dev-a"));

    // 7. sessions_of and signed_in exclude idle-expired and disabled sessions.
    accounts.add_person("idleu", "IdleU", None).await.unwrap();
    accounts.set_status("idleu", Status::Active).await.unwrap();
    let (_, tok_idle) = accounts.open_session("idleu", "app", None).await.unwrap();
    client.execute("UPDATE public.account_sessions SET seen = now() - '31 minutes'::interval WHERE person = 'idleu'", &[]).await.unwrap();
    assert!(accounts.sessions_of("idleu", &tok_idle).await.is_empty(), "idle session must not list");
    accounts.add_person("offu", "OffU", None).await.unwrap();
    accounts.set_status("offu", Status::Active).await.unwrap();
    let (_, tok_off) = accounts.open_session("offu", "app", None).await.unwrap();
    accounts.set_status("offu", Status::Disabled).await.unwrap();
    assert!(accounts.sessions_of("offu", &tok_off).await.is_empty(), "disabled account sessions must not list");
    let live_people = accounts.signed_in().await;
    assert!(live_people.contains("devu"));
    assert!(!live_people.contains("idleu"));
    assert!(!live_people.contains("offu"));

    // 8. request_reset_at refuses when multiple rows share an email.
    client
        .batch_execute(
            "INSERT INTO public.account_people (person, name, email) VALUES ('dup1', 'Dup One', 'dup@example.com'), ('dup2', 'Dup Two', 'DUP@example.com');
             INSERT INTO public.account_statuses (person, status) VALUES ('dup1', 'active'), ('dup2', 'active');",
        )
        .await
        .unwrap();
    assert!(accounts.request_reset_at("dup@example.com", chrono::Utc::now()).await.unwrap().is_none());
}
