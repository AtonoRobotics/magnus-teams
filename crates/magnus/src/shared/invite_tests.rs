//! Inviting by email or link (spec rev 142, Team shared workspace and
//! Administration, People), against a kernel on a fresh database: a known
//! address joins at once; an unknown one gets an account invitation by
//! email and joins when they choose a password; a link makes an account
//! for someone new and joins them; ended links are refused; roles are capped.
//! sam owns the server and the workspace; mo is a server member and a
//! member of the workspace.

use crate::admin_app::tests::{server_with, Server};
use crate::shared::chat::{Chat, Invite};
use crate::shared::{Change, Role};
use axum::Router;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const BASE: &str = "https://magnus.example";

/// A mail server that takes every message and keeps what it was sent.
async fn smtp() -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let got = Arc::new(Mutex::new(vec![]));
    let keep = got.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = l.accept().await {
            let keep = keep.clone();
            tokio::spawn(async move {
                let (r, mut w) = sock.into_split();
                let mut lines = BufReader::new(r).lines();
                w.write_all(b"220 fake\r\n").await.unwrap();
                let (mut data, mut body) = (false, String::new());
                while let Ok(Some(line)) = lines.next_line().await {
                    if data {
                        if line == "." {
                            data = false;
                            keep.lock().unwrap().push(std::mem::take(&mut body));
                            w.write_all(b"250 kept\r\n").await.unwrap();
                        } else {
                            body.push_str(&line);
                            body.push('\n');
                        }
                        continue;
                    }
                    let verb = line.split_whitespace().next().unwrap_or_default().to_uppercase();
                    let answer: &[u8] = match verb.as_str() {
                        "EHLO" | "HELO" => b"250 fake\r\n",
                        "DATA" => {
                            data = true;
                            b"354 go\r\n"
                        }
                        "QUIT" => {
                            w.write_all(b"221 bye\r\n").await.unwrap();
                            return;
                        }
                        _ => b"250 ok\r\n",
                    };
                    w.write_all(answer).await.unwrap();
                }
            });
        }
    });
    (port, got)
}

fn mail(port: u16) -> String {
    format!("[mail]\nhost = \"127.0.0.1\"\nport = {port}\ntls = \"none\"\nfrom = \"magnus@example.com\"\nlink_base = \"{BASE}\"\n")
}

/// A workspace sam owns, with mo as a member, and mo's session.
async fn workspace(s: &Server) -> (String, String) {
    let sam = s.token("sam").await;
    let (st, v) = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await;
    assert_eq!(st, 200, "{v}");
    let ws = v["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    (ws, s.token("mo").await)
}

fn browser() -> reqwest::Client {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

/// Post a form; its status, where it sends the browser, whether it set a
/// session, and the page.
async fn form(s: &Server, path: &str, fields: &[(&str, &str)]) -> (u16, String, bool, String) {
    let r = browser().post(format!("{}{path}", s.base)).form(fields).send().await.unwrap();
    let to = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let session = r.headers().get("set-cookie").and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with(crate::api::SESSION_COOKIE));
    (r.status().as_u16(), to, session, r.text().await.unwrap_or_default())
}

async fn page(s: &Server, path: &str) -> (u16, String) {
    let r = browser().get(format!("{}{path}", s.base)).send().await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap_or_default())
}

fn ws_role(s: &Server, ws: &str, person: &str) -> Option<Role> {
    s.k.read(|st| st.shared.role(ws, person))
}

async fn server_role(s: &Server, id: &str) -> &'static str {
    s.k.authority(&s.k.person(id).unwrap()).await.as_str()
}

fn token_of(link: &Value) -> String {
    link.as_str().unwrap().split("token=").nth(1).unwrap().to_string()
}

const PW: &str = "a-long-new-password";

/// An unknown address: an account invitation, emailed, and the workspace
/// joined once they choose their password, signed in. A known address
/// joins at once. A guest's invitation makes a server guest.
#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_address_is_emailed_and_joins_on_choosing_a_password() {
    let (port, sent) = smtp().await;
    let s = server_with(&mail(port), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let invites = format!("/v1/workspaces/{ws}/invites");
    let (st, v) = s.post(&mo, &invites, json!({ "email": "Newt@Example.com" })).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!((v["invited"].as_str(), v["emailed"].as_bool()), (Some("newt"), Some(true)), "the invitation was not emailed: {v}");
    let link = v["link"].as_str().unwrap().to_string();
    assert!(link.starts_with(&format!("{BASE}/invite?token=")), "{link}");
    // The body is quoted-printable: its soft breaks and `=3D` undone.
    let mails: Vec<String> = sent.lock().unwrap().iter().map(|m| m.replace("=\n", "").replace("=3D", "=")).collect();
    assert_eq!(mails.len(), 1, "one email was not sent");
    assert!(mails[0].contains(&link) && mails[0].contains("Launch"), "the email lacks the link or the workspace: {}", mails[0]);
    assert_eq!(s.k.accounts.status("newt").await, crate::accounts::Status::Invited);
    assert_eq!(ws_role(&s, &ws, "newt"), None, "an invitee joined before choosing a password");
    let token = token_of(&v["link"]);
    let (st, to, session, _) = form(&s, "/invite", &[("token", &token), ("password", PW), ("confirm", PW)]).await;
    assert_eq!((st, to.as_str(), session), (303, format!("/#/shared/{ws}").as_str(), true), "choosing a password did not sign in to the workspace");
    assert_eq!(ws_role(&s, &ws, "newt"), Some(Role::Member));
    assert_eq!(server_role(&s, "newt").await, "member");
    let (st, _, _, _) = form(&s, "/invite", &[("token", &token), ("password", PW), ("confirm", PW)]).await;
    assert_eq!(st, 200, "a spent invitation took");
    assert!(!s.k.read(|st| st.shared.workspace(&ws).unwrap().chat.invites.values().any(|i| i.email.is_some())), "the bound invite did not end");

    // Known now: joins at once, nothing emailed.
    let other = s.post(&s.token("sam").await, "/v1/workspaces", json!({ "name": "Other" })).await.1["id"].as_str().unwrap().to_string();
    let sam = s.token("sam").await;
    let (_, v) = s.post(&sam, &format!("/v1/workspaces/{other}/invites"), json!({ "email": "newt@example.com" })).await;
    assert_eq!(v["added"], "newt", "{v}");
    assert_eq!(ws_role(&s, &other, "newt"), Some(Role::Member));
    assert_eq!(sent.lock().unwrap().len(), 1, "a known person was emailed an invitation");

    // A guest's invitation makes a guest of the server, never a member.
    let (_, v) = s.post(&mo, &invites, json!({ "email": "gil@example.com", "role": "guest" })).await;
    assert!(is_guest_now(&s.k.person("gil").unwrap()), "a workspace guest's account is not a guest: {v}");
    // A server guest who is a member here brings in only guests.
    s.k.set_server_role("person:sam", "newt", "guest").await.unwrap();
    let newt = s.token("newt").await;
    let (_, v) = s.post(&newt, &invites, json!({ "email": "zed@example.com" })).await;
    assert!(is_guest_now(&s.k.person("zed").unwrap()), "a server guest's invitation made a full account: {v}");
    s.done().await;
}

/// Mail that fails, or no mail at all: never claimed sent, the link to
/// copy given instead.
#[tokio::test(flavor = "multi_thread")]
async fn mail_that_fails_is_never_claimed_sent() {
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let s = server_with(&mail(closed), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let (_, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/invites"), json!({ "email": "ida@example.com" })).await;
    assert_eq!(v["emailed"], false, "{v}");
    assert!(v["email_error"].is_string() && v["link"].as_str().is_some_and(|l| l.starts_with(BASE)), "{v}");
    s.done().await;

    let s = server_with("", |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let (_, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/invites"), json!({ "email": "ida@example.com" })).await;
    assert_eq!((v["emailed"].as_bool(), v["mail"].as_bool()), (Some(false), Some(false)), "{v}");
    assert!(v["path"].as_str().is_some_and(|p| p.starts_with("/invite?token=")), "no link to copy: {v}");
    s.done().await;
}

/// A link: someone new makes their account and joins with its role, a
/// server member however high that role; an ended code is refused and
/// counted; a member cannot give a role above their own, and no link,
/// not even the owner's, makes someone the owner.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_makes_an_account_for_someone_new() {
    let s = server_with(&mail(1), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let invites = format!("/v1/workspaces/{ws}/invites");
    assert_eq!(s.post(&mo, &invites, json!({ "role": "owner" })).await.0, 403, "a member gave the owner role");
    let sam = s.token("sam").await;
    assert_eq!(s.post(&sam, &invites, json!({ "role": "owner" })).await.0, 400, "a link makes someone the owner");
    let (st, v) = s.post(&mo, &invites, json!({ "role": "member" })).await;
    assert_eq!(st, 200, "{v}");
    let code = v["code"].as_str().unwrap().to_string();
    assert_eq!(v["link"].as_str(), Some(format!("{BASE}/join?code={code}").as_str()));
    let (st, body) = page(&s, &format!("/join?code={code}")).await;
    assert!(st == 200 && body.contains("Join Launch"), "{body}");
    let fields = |email: &'static str| vec![("code", code.clone()), ("name", "Ada Marsh".into()), ("email", email.into()), ("password", PW.into()), ("confirm", PW.into())];
    let post = |f: Vec<(&'static str, String)>| {
        let s = &s;
        async move { form(s, "/join", &f.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>()).await }
    };
    let (st, to, session, _) = post(fields("ada@example.com")).await;
    assert_eq!((st, to, session), (303, format!("/#/shared/{ws}"), true), "the newcomer was not signed in to the workspace");
    assert_eq!(ws_role(&s, &ws, "ada"), Some(Role::Member), "the link's role was not given");
    assert_eq!(server_role(&s, "ada").await, "member", "a shared project's link made a server admin");
    assert_eq!(s.k.accounts.local_person("ada").unwrap().email.as_deref(), Some("ada@example.com"));
    // The link works for the next newcomer too, until it expires.
    assert_eq!(post(fields("bo@example.com")).await.0, 303);
    let (_, _, _, body) = post(fields("ada@example.com")).await;
    assert!(body.contains("already has an account"), "a held address made a second account: {body}");

    // Expired: refused, and counted until the address is held off.
    let past = chrono::Utc::now() - chrono::Duration::minutes(1);
    let old = Invite { code: "old".into(), role: Some(Role::Member), email: None, by: "mo".into(), expires: Some(past) };
    s.k.emit("person:mo", crate::events::Ev::Shared(Change::Chat { workspace: ws.clone(), chat: Chat::Invite { invite: old } })).await.unwrap();
    let mut old_fields = fields("cy@example.com");
    old_fields[0].1 = "old".into();
    let (st, _, _, body) = post(old_fields.clone()).await;
    assert!(st == 200 && body.contains("has ended"), "an expired link took: {body}");
    assert!(s.k.person("cy").is_none());
    let mut held = false;
    for _ in 0..30 {
        if post(old_fields.clone()).await.0 == 429 {
            held = true;
            break;
        }
    }
    assert!(held, "guessing codes was never held off");
    s.done().await;
}

/// Admin, People: invite by link with no email. Whoever opens it makes
/// their own account with the link's role, once. With no public address,
/// the answer says there is no link instead of giving a raw code.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_invites_by_link() {
    let s = server_with(&mail(1), |_| Router::new()).await;
    let ana = s.token("ana").await;
    crate::admin_app::guard::mark(&ana, chrono::Utc::now());
    let (st, v) = s.post(&ana, "/v1/admin/people", json!({ "role": "owner" })).await;
    assert_eq!((st, v["error"].as_str()), (403, Some("owner_only")), "an admin made an owner's link: {v}");
    let (st, v) = s.post(&ana, "/v1/admin/people", json!({ "role": "guest" })).await;
    assert_eq!(st, 201, "{v}");
    let link = v["link"].as_str().unwrap().to_string();
    assert!(link.starts_with(&format!("{BASE}/invite?link=")), "{v}");
    let code = link.split("link=").nth(1).unwrap().to_string();
    let (st, body) = page(&s, &format!("/invite?link={code}")).await;
    assert!(st == 200 && body.contains("name=email"), "the link's page does not ask for an address: {body}");
    let f = [("link", code.as_str()), ("name", "Gus"), ("email", "gus@example.com"), ("password", PW), ("confirm", PW)];
    let (st, to, session, _) = form(&s, "/invite", &f).await;
    assert_eq!((st, to.as_str(), session), (303, "/", true), "the newcomer was not signed in");
    assert!(is_guest_now(&s.k.person("gus").unwrap()), "the link's guest role was not given");
    let f = [("link", code.as_str()), ("name", "Hal"), ("email", "hal@example.com"), ("password", PW), ("confirm", PW)];
    let (_, _, _, body) = form(&s, "/invite", &f).await;
    assert!(body.contains("spent or expired") && s.k.person("hal").is_none(), "a link worked twice: {body}");
    assert_eq!(s.audited("user_invited").len(), 1, "the link is not in the admin audit");
    s.done().await;

    let s = server_with("", |_| Router::new()).await;
    let sam = s.token("sam").await;
    crate::admin_app::guard::mark(&sam, chrono::Utc::now());
    let (st, v) = s.post(&sam, "/v1/admin/people", json!({ "role": "member", "email": "" })).await;
    assert_eq!((st, v["link"].clone(), v["link_base"].as_bool()), (201, Value::Null, Some(false)), "{v}");
    s.done().await;
}

/// A link a server guest made admitted a full member and made a full
/// account on its page, whatever the guest's own limits. Every way in now
/// asks the one check, `admits`: a guest's link admits only guests, though
/// it was made before they were held to a guest's limits.
#[tokio::test(flavor = "multi_thread")]
async fn a_guests_link_admits_only_guests() {
    let s = server_with(&mail(1), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let invites = format!("/v1/workspaces/{ws}/invites");
    let (st, v) = s.post(&mo, &invites, json!({ "role": "member" })).await;
    assert_eq!(st, 200, "{v}");
    let code = v["code"].as_str().unwrap().to_string();
    s.k.set_server_role("person:sam", "mo", "guest").await.unwrap();
    let f = [("code", code.as_str()), ("name", "Ada Marsh"), ("email", "ada@example.com"), ("password", PW), ("confirm", PW)];
    let (st, _, _, body) = form(&s, "/join", &f).await;
    assert_eq!(st, 303, "{body}");
    assert_eq!(ws_role(&s, &ws, "ada"), Some(Role::Guest), "a guest's link admitted a member");
    assert!(is_guest_now(&s.k.person("ada").unwrap()), "a guest's link made a full account");
    let ana = s.token("ana").await;
    assert_eq!(s.post(&ana, &format!("/v1/invites/{code}/join"), json!({})).await.0, 200);
    assert_eq!(ws_role(&s, &ws, "ana"), Some(Role::Guest), "a guest's link admitted someone signed in as a member");
    let (_, v) = s.post(&mo, &invites, json!({})).await;
    let fresh = v["code"].as_str().unwrap().to_string();
    let role = s.k.read(|st| st.shared.workspace(&ws).unwrap().chat.invites[&fresh].role);
    assert_eq!(role, Some(Role::Guest), "a guest made a member's link");
    s.done().await;
}

/// A link outlived whoever made it: someone taken out of the workspace
/// still brought people in. Now it admits no one, by any way in.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_issuers_invites_admit_no_one() {
    let s = server_with(&mail(1), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let invites = format!("/v1/workspaces/{ws}/invites");
    let code = s.post(&mo, &invites, json!({})).await.1["code"].as_str().unwrap().to_string();
    let (st, v) = s.post(&mo, &invites, json!({ "email": "newt@example.com" })).await;
    assert_eq!(st, 200, "{v}");
    let token = token_of(&v["link"]);
    let sam = s.token("sam").await;
    assert_eq!(s.call(&sam, reqwest::Method::DELETE, &format!("/v1/workspaces/{ws}/members/mo"), None).await.0, 200);

    let (_, body) = page(&s, &format!("/join?code={code}")).await;
    assert!(body.contains("has ended"), "a removed member's link page still offers to join: {body}");
    let f = [("code", code.as_str()), ("name", "Ada Marsh"), ("email", "ada@example.com"), ("password", PW), ("confirm", PW)];
    let (_, _, _, body) = form(&s, "/join", &f).await;
    assert!(body.contains("has ended") && s.k.person("ada").is_none(), "a removed member's link made an account: {body}");
    let ana = s.token("ana").await;
    assert_eq!(s.post(&ana, &format!("/v1/invites/{code}/join"), json!({})).await.0, 404, "a removed member's link admitted someone signed in");
    assert_eq!(ws_role(&s, &ws, "ana"), None);
    let (st, _, _, _) = form(&s, "/invite", &[("token", &token), ("password", PW), ("confirm", PW)]).await;
    assert_eq!(st, 303, "the account invitation itself stopped working");
    assert_eq!(ws_role(&s, &ws, "newt"), None, "a removed member's email invite admitted its invitee");
    s.done().await;
}

fn is_guest_now(p: &crate::config::Person) -> bool {
    crate::people::rights(p).held_to_guest_limits()
}

/// The mails `sent` holds once there are `n`, quoted-printable undone.
async fn mails_once(sent: &Arc<Mutex<Vec<String>>>, n: usize) -> Vec<String> {
    for _ in 0..100 {
        if sent.lock().unwrap().len() >= n {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    sent.lock().unwrap().iter().map(|m| m.replace("=\n", "").replace("=3D", "=")).collect()
}

/// The invitation token a mail links to, if it links to one.
fn invite_token_in(mail: &str) -> Option<String> {
    let at = mail.find("/invite?token=")? + "/invite?token=".len();
    Some(mail[at..].chars().take_while(char::is_ascii_hexdigit).collect())
}

/// Someone an admin added has an account but no password. Every way they
/// reach for one ends at the page that only asks for their password, never
/// at a sign-up form that says their address is taken: the workspace link's
/// sign-up form emails them that page, so does "Forgot password?", and so
/// does a workspace invite by their address. The page then signs them in.
#[tokio::test(flavor = "multi_thread")]
async fn an_added_account_gets_a_password_link_not_a_sign_up() {
    let (port, sent) = smtp().await;
    let s = server_with(&mail(port), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    s.k.invite_account("dee", "Dee", "dee@example.com", crate::accounts::Role::Member).await.unwrap();
    assert_eq!(s.k.accounts.status("dee").await, crate::accounts::Status::Invited);
    // Added a while ago: the admin's own email is not the one being repeated.
    s.store().await.execute("UPDATE public.account_invites SET expires = expires - interval '2 minutes' WHERE person = 'dee'", &[]).await.unwrap();

    // The workspace's sign-up link, with their address.
    let code = s.post(&mo, &format!("/v1/workspaces/{ws}/invites"), json!({})).await.1["code"].as_str().unwrap().to_string();
    let (_, _, _, body) = form(&s, "/join", &[("code", &code), ("name", "Dee"), ("email", "Dee@Example.com"), ("password", PW), ("confirm", PW)]).await;
    assert!(body.contains("emailed it a link to choose your password"), "the sign-up form left an added account stuck: {body}");
    let got = mails_once(&sent, 1).await;
    assert_eq!(got.len(), 1, "no password link went to the added account");
    assert!(invite_token_in(&got[0]).is_some() && !got[0].contains("/join?"), "the mail is not the password page: {}", got[0]);
    assert!(s.k.person("dee-2").is_none(), "a second account was made for a held address");

    // "Forgot password?" a moment later sends nothing more: no flood, and the
    // link just sent stays good.
    let forgot = || async { browser().post(format!("{}/v1/password-reset/request", s.base)).json(&json!({ "email": "dee@example.com" })).send().await.unwrap().status().as_u16() };
    assert_eq!(forgot().await, 200);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(sent.lock().unwrap().len(), 1, "a repeat within the minute sent another link");

    // A workspace invite by their address adds them and emails the page too.
    let other = s.post(&s.token("sam").await, "/v1/workspaces", json!({ "name": "Other" })).await.1["id"].as_str().unwrap().to_string();
    let (st, v) = s.post(&s.token("sam").await, &format!("/v1/workspaces/{other}/invites"), json!({ "email": "dee@example.com" })).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!((v["added"].as_str(), v["no_password"].as_bool(), v["emailed"].as_bool()), (Some("dee"), Some(true), Some(true)), "{v}");
    let got = mails_once(&sent, 2).await;
    let token = invite_token_in(&got[1]).expect("the workspace invite mailed no password page");
    assert_eq!(v["link"].as_str(), Some(format!("{BASE}/invite?token={token}").as_str()));

    // The page asks only for a password, and signs them in.
    let (st, body) = page(&s, &format!("/invite?token={token}")).await;
    assert!(st == 200 && !body.contains("name=email"), "the password page asks to sign up: {body}");
    let (st, _, session, _) = form(&s, "/invite", &[("token", &token), ("password", PW), ("confirm", PW)]).await;
    assert_eq!((st, session), (303, true), "choosing a password did not sign them in");
    assert_eq!(s.k.accounts.status("dee").await, crate::accounts::Status::Active);
    assert_eq!(ws_role(&s, &other, "dee"), Some(Role::Member));
    s.done().await;
}

/// "Forgot password?" for an account an admin added, with no password yet:
/// their invitation's page, by email. Before, nothing was sent at all.
#[tokio::test(flavor = "multi_thread")]
async fn forgot_password_reaches_an_added_account() {
    let (port, sent) = smtp().await;
    let s = server_with(&mail(port), |_| Router::new()).await;
    s.k.invite_account("eve", "Eve", "eve@example.com", crate::accounts::Role::Member).await.unwrap();
    // An admin's invitation sent this very minute is not replaced.
    s.store().await.execute("UPDATE public.account_invites SET expires = expires - interval '2 minutes' WHERE person = 'eve'", &[]).await.unwrap();
    let r = browser().post(format!("{}/v1/password-reset/request", s.base)).json(&json!({ "email": "Eve@example.com" })).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let got = mails_once(&sent, 1).await;
    assert_eq!(got.len(), 1, "Forgot password sent an added account nothing");
    let token = invite_token_in(&got[0]).expect("not the invitation page");
    assert!(got[0].contains("your username, eve."), "{}", got[0]);
    let (st, _, session, _) = form(&s, "/invite", &[("token", &token), ("password", PW), ("confirm", PW)]).await;
    assert_eq!((st, session), (303, true));
    s.done().await;
}

/// Admin, People, Set password: an admin gives someone a one-time
/// password. Signing in with it asks them to choose their own; they choose
/// it with the one-time one, then sign in with theirs, and the one-time one
/// is gone. Someone invited gets in this way. Someone active loses their old
/// password and every session, and is emailed that it was reset. Someone
/// turned off is refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_sets_a_one_time_password_and_they_choose_their_own() {
    let (port, sent) = smtp().await;
    let s = server_with(&mail(port), |_| Router::new()).await;
    let ana = s.token("ana").await;
    crate::admin_app::guard::mark(&ana, chrono::Utc::now());
    const ONCE: &str = "a-one-time-password";
    const OLD: &str = "eli-own-old-password";
    let call = |path: &'static str, body: Value| {
        let base = s.base.clone();
        async move {
            let r = browser().post(format!("{base}{path}")).json(&body).send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
        }
    };
    let chooses = |who: &'static str| async move {
        let (st, v) = call("/v1/sign-in", json!({ "person": who, "password": ONCE })).await;
        assert_eq!((st, v["must_choose"].as_bool()), (401, Some(true)), "{who}: the one-time password did not ask them to choose: {v}");
        let (st, v) = call("/v1/password", json!({ "person": who, "password": ONCE, "new_password": PW })).await;
        assert_eq!(st, 200, "{who}: choosing with the one-time password failed: {v}");
        let (st, v) = call("/v1/sign-in", json!({ "person": who, "password": PW })).await;
        assert_eq!(st, 200, "{who}: their own password did not sign in: {v}");
        let (st, v) = call("/v1/sign-in", json!({ "person": who, "password": ONCE })).await;
        assert!(st == 401 && v["must_choose"].is_null(), "{who}: the one-time password still works: {v}");
    };

    // Someone invited.
    s.k.invite_account("dee", "Dee", "dee@example.com", crate::accounts::Role::Member).await.unwrap();
    let (st, v) = s.post(&ana, "/v1/admin/people/dee/password", json!({ "password": ONCE })).await;
    assert_eq!((st, v["ended"].as_u64()), (200, Some(0)), "{v}");
    chooses("dee@example.com").await;
    assert_eq!(s.k.accounts.status("dee").await, crate::accounts::Status::Active);
    assert!(sent.lock().unwrap().is_empty(), "someone invited was told of a reset");

    // Someone active: signed out, their old password gone, and told.
    s.k.invite_account("eli", "Eli", "eli@example.com", crate::accounts::Role::Member).await.unwrap();
    s.k.accounts.set_password("eli", OLD).await.unwrap();
    let eli = s.token("eli").await;
    assert_eq!(s.get(&eli, "/v1/me").await.0, 200);
    let (st, v) = s.post(&ana, "/v1/admin/people/eli/password", json!({ "password": ONCE })).await;
    assert_eq!((st, v["ended"].as_u64()), (200, Some(1)), "{v}");
    assert_eq!(s.get(&eli, "/v1/me").await.0, 401, "their session outlived the reset");
    let (st, _) = call("/v1/sign-in", json!({ "person": "eli", "password": OLD })).await;
    assert_eq!(st, 401, "their old password still signs in");
    let told = mails_once(&sent, 1).await;
    assert!(told.len() == 1 && told[0].contains("one-time password") && told[0].contains("Ana"), "they were not told: {told:?}");
    assert!(!told[0].contains(ONCE), "the one-time password was emailed");
    chooses("eli").await;
    assert!(s.audited("password_set").iter().all(|a| a["after"]["password"] == "(set)"), "the audit kept the password");

    // Someone turned off.
    s.k.accounts.set_status("eli", crate::accounts::Status::Disabled).await.unwrap();
    let (st, v) = s.post(&ana, "/v1/admin/people/eli/password", json!({ "password": ONCE })).await;
    assert_eq!((st, v["error"].as_str()), (409, Some("disabled")), "{v}");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admins_and_admin_targets_never_get_activation_links_from_workspace_invites() {
    let (port, sent) = smtp().await;
    let s = server_with(&mail(port), |_| Router::new()).await;
    let (ws, mo) = workspace(&s).await;
    let sam = s.token("sam").await;
    let ana = s.token("ana").await;
    crate::admin_app::guard::mark(&sam, chrono::Utc::now());

    let (st, v) = s.post(&sam, "/v1/admin/people", json!({ "email": "dee@example.com", "name": "Dee", "role": "member" })).await;
    assert_eq!(st, 201, "{v}");
    let dee_tok = v["invite_token"].as_str().unwrap().to_string();
    let (st, v) = s.post(&sam, "/v1/admin/people", json!({ "email": "adm@example.com", "name": "Adm", "role": "admin" })).await;
    assert_eq!(st, 201, "{v}");
    let adm_tok = v["invite_token"].as_str().unwrap().to_string();

    let (st, v) = s.post(&ana, "/v1/workspaces", json!({ "name": "AdminSpace" })).await;
    assert_eq!(st, 200, "{v}");
    let ws_ana = v["id"].as_str().unwrap().to_string();

    // Non-admin member inviting either pending account gets no activation link or token rotation.
    for target in ["dee@example.com", "adm@example.com"] {
        let (st, v) = s.post(&mo, &format!("/v1/workspaces/{ws}/invites"), json!({ "email": target })).await;
        assert_eq!(st, 200, "{target}: {v}");
        assert_eq!((v["no_password"].as_bool(), v["emailed"].as_bool()), (Some(true), Some(false)), "{target}: {v}");
        assert!(v.get("link").is_none() && v.get("path").is_none(), "link leaked to member: {v}");
    }

    // Even admins and owners cannot mint activation links for an admin account through workspace invites.
    for (actor, space) in [(&ana, &ws_ana), (&sam, &ws)] {
        let (st, v) = s.post(actor, &format!("/v1/workspaces/{space}/invites"), json!({ "email": "adm@example.com" })).await;
        assert_eq!(st, 200, "{v}");
        assert_eq!((v["no_password"].as_bool(), v["emailed"].as_bool()), (Some(true), Some(false)), "{v}");
        assert!(v.get("link").is_none() && v.get("path").is_none(), "admin activation link leaked via workspace invite: {v}");
    }

    assert!(sent.lock().unwrap().is_empty(), "refused invites sent activation email");

    // Original invite tokens were never rotated by refused workspace invites.
    let (st, _, session, _) = form(&s, "/invite", &[("token", &dee_tok), ("password", PW), ("confirm", PW)]).await;
    assert_eq!((st, session), (303, true), "dee's original invite token stopped working");
    let (st, _, session, _) = form(&s, "/invite", &[("token", &adm_tok), ("password", PW), ("confirm", PW)]).await;
    assert_eq!((st, session), (303, true), "adm's original invite token stopped working");
    s.done().await;
}
