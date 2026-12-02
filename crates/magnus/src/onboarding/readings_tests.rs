//! Discovery reads every connected work app, with no opt-in of its own
//! (decisions/2026-11-29-onboarding-gathers-context.md): connecting Asana
//! alone starts it, an app connected after it gets a reading of its own
//! once, and Asana, Shopify, Linear and Notion tell an owner or admin about the company,
//! never a member.

use super::context_tests::{app, discovery_of, mail, on_big_stacks, profile, read_as, stepped};
use super::discovery_ids;
use super::noticed_tests::boot;
use super::readings::follow_up_ids;
use crate::admin_app::tests::Server;
use crate::chat::derived;
use crate::events::Ev;
use crate::state::State;
use crate::tools_core::tests::{act, POLLS, POLL_EVERY};
use serde_json::json;

/// Wait until `f` holds of the state; fail when it never does.
async fn until(s: &Server, what: &str, f: impl Fn(&State) -> bool) {
    for _ in 0..POLLS {
        if s.k.read(&f) {
            return;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    panic!("never: {what}");
}

/// mo connects `name`, for the first time or again.
async fn connect(s: &Server, name: &str) {
    s.k.emit("person:mo", Ev::AppConnected { app: name.into(), person: "mo".into(), account: None }).await.unwrap();
    s.k.open_after_connect("mo", name);
}

fn ended(st: &State, task: &str) -> bool {
    st.tasks.get(task).and_then(|t| st.runs.get(&t.run_id)).is_some_and(|r| r.status.terminal())
}

/// Connecting Asana alone, no mail or calendar, starts discovery at once:
/// no app needs an opt-in first. Asana is no mail, so its ideas go to
/// Explore and no welcome opens. Notion, connected after, gets a reading
/// of its own, once; connected again, none.
#[test]
fn connecting_asana_alone_starts_discovery_and_a_later_app_is_read_once() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "asana", &["get_me", "get_my_tasks", "get_teams"]).await;
        app(&s, "notion", &["search"]).await;
        connect(&s, "asana").await;
        until(&s, "mo's discovery started at Asana's connection", |st| st.tasks.contains_key(&discovery_ids("mo").0)).await;
        until(&s, "Asana's ideas went to Explore", |st| st.tasks.contains_key(&derived("task", "opener:mo:app:asana"))).await;
        assert!(s.k.read(|st| st.onboarding.welcome("mo").is_none()), "Asana opened the welcome");
        until(&s, "mo's discovery ended", |st| ended(st, &discovery_ids("mo").0)).await;
        let notion = follow_up_ids("mo", "notion").0;
        connect(&s, "notion").await;
        until(&s, "Notion's own reading started", |st| st.tasks.contains_key(&notion)).await;
        let r = s.k.read(|st| st.runs[&st.tasks[&notion].run_id].clone());
        assert!(super::is_discovery(&r), "Notion's reading may not notice");
        until(&s, "Notion's reading ended", |st| ended(st, &notion)).await;
        connect(&s, "notion").await;
        connect(&s, "asana").await;
        tokio::time::sleep(POLL_EVERY * 10).await;
        let readings = s.k.read(|st| st.runs.values().filter(|r| r.person == "mo" && super::is_discovery(r)).count());
        assert_eq!(readings, 2, "an app connected again was read again");
        assert!(!s.k.read(|st| st.tasks.contains_key(&follow_up_ids("mo", "asana").0)), "Asana, read by the first, was read on its own");
        s.done().await;
    });
}

/// Asana tells an admin how the company works: its groups (two of them, a
/// pattern) say who handles what, and its status overview (stated by the
/// projects' owners) how a project is going. Kept, they are the company's.
#[test]
fn asana_tells_an_admin_who_handles_what_and_how_projects_go() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "asana", &["get_teams", "get_status_overview"]).await;
        let run = discovery_of(&s, "ana").await;
        let groups = json!({ "data": [{ "gid": "tm1", "name": "Finance and payments" }, { "gid": "tm2", "name": "Purchasing and suppliers" }] });
        read_as(&s, &run, "a1", "asana__get_teams", groups).await;
        let status = json!({ "data": [{ "gid": "p1", "name": "Spring range launch", "status": "On track" }] });
        read_as(&s, &run, "a2", "asana__get_status_overview", status).await;
        let who = json!({ "kind": "company_who", "statement": "Finance: payments; Purchasing: suppliers", "sources": [mail("tm1", "Finance and payments"), mail("tm2", "Purchasing and suppliers")] });
        let (text, is_error) = act(&s, &run, 0, "notice_fact", who).await;
        assert!(!is_error, "{text}");
        let projects =
            json!({ "kind": "company_projects", "statement": "Spring range launch: on track", "sources": [profile("asana__get_status_overview", "status", "On track")] });
        let (text, is_error) = act(&s, &run, 1, "notice_fact", projects).await;
        assert!(!is_error, "a project's stated status was refused: {text}");
        let ana = stepped(&s, "ana").await;
        let (_, got) = s.get(&ana, "/v1/memory/noticed").await;
        let ids: Vec<String> = got["noticed"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids.len(), 2, "{got}");
        let change = json!({ "who": "Finance: payments; Purchasing: suppliers", "projects": "Spring range launch: on track", "kept": ids });
        let (status, got) = s.call(&ana, reqwest::Method::PUT, "/v1/onboarding/company", Some(change)).await;
        assert_eq!(status, 200, "{got}");
        assert_eq!(got["projects"], "Spring range launch: on track");
        let (_, got) = s.get(&ana, "/v1/memory/noticed").await;
        assert_eq!(got, json!({ "noticed": [] }), "the kept proposals are still open");
        s.done().await;
    });
}

/// Shopify tells an admin what the company sells, from its tools by their
/// names: the store's name (stated by `get-shop-info`), what it sells (two
/// products of `search_products`), and how sales go (stated by
/// `run-analytics-query`). One product alone is no pattern.
#[test]
fn shopify_tells_an_admin_the_shop_what_it_sells_and_how_sales_go() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "shopify", &["get-shop-info", "search_products", "run-analytics-query"]).await;
        let run = discovery_of(&s, "ana").await;
        let shop = json!({ "shop": { "name": "Acme Coffee Roasters", "primaryDomain": { "host": "acmecoffee.example" }, "currencyCode": "EUR", "country": "DE" } });
        read_as(&s, &run, "s1", "shopify__get-shop-info", shop).await;
        let products = json!({ "products": [{ "id": "gid://shopify/Product/1", "title": "Ethiopia single-origin beans" }, { "id": "gid://shopify/Product/2", "title": "Espresso blend beans, 1 kg" }] });
        read_as(&s, &run, "s2", "shopify__search_products", products).await;
        let sales = json!({ "tableData": { "rows": [{ "month": "2026-10", "orders": 1180 }, { "month": "2026-11", "orders": 1240 }] } });
        read_as(&s, &run, "s3", "shopify__run-analytics-query", sales).await;
        let name = json!({ "kind": "company_name", "statement": "Acme Coffee Roasters", "sources": [profile("shopify__get-shop-info", "name", "Acme Coffee Roasters")] });
        let (text, is_error) = act(&s, &run, 0, "notice_fact", name).await;
        assert!(!is_error, "the store's name was refused: {text}");
        let one = json!({ "kind": "company_does", "statement": "It roasts and sells coffee beans.", "sources": [mail("gid://shopify/Product/1", "single-origin beans")] });
        let (text, is_error) = act(&s, &run, 1, "notice_fact", one).await;
        assert!(is_error && text.contains("at least 2 sources"), "one product made a pattern: {text}");
        let does = json!({ "kind": "company_does", "statement": "It roasts and sells coffee beans.", "sources": [mail("gid://shopify/Product/1", "single-origin beans"), mail("gid://shopify/Product/2", "Espresso blend beans")] });
        let (text, is_error) = act(&s, &run, 2, "notice_fact", does).await;
        assert!(!is_error, "{text}");
        let sold = json!({ "kind": "company_sales", "statement": "About 1,200 orders a month, up since October.", "sources": [profile("shopify__run-analytics-query", "orders", "1240")] });
        let (text, is_error) = act(&s, &run, 3, "notice_fact", sold).await;
        assert!(!is_error, "the store's own figure was refused: {text}");
        let kinds: Vec<String> = s.k.read(|st| st.onboarding.noticed_of("ana").map(|n| n.kind.clone()).collect());
        assert_eq!(kinds, vec!["company_name", "company_does", "company_sales"]);
        s.done().await;
    });
}

/// A member's reading proposes nothing about the company, from Asana as
/// from anywhere: their groups read, a company kind is refused, and their
/// own priority from their Asana tasks is taken.
#[test]
fn a_members_reading_proposes_no_company_facts_from_asana() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "asana", &["get_teams", "get_my_tasks"]).await;
        let run = discovery_of(&s, "mo").await;
        let groups = json!({ "data": [{ "gid": "tm1", "name": "Finance and payments" }, { "gid": "tm2", "name": "Purchasing and suppliers" }] });
        read_as(&s, &run, "a1", "asana__get_teams", groups).await;
        let who = json!({ "kind": "company_who", "statement": "Finance: payments; Purchasing: suppliers", "sources": [mail("tm1", "Finance and payments"), mail("tm2", "Purchasing and suppliers")] });
        let (text, is_error) = act(&s, &run, 0, "notice_fact", who).await;
        assert!(is_error && text.contains("owner or admin"), "a member's reading proposed the company: {text}");
        let tasks = json!({ "data": [{ "gid": "t1", "name": "Freight tender: cut costs" }, { "gid": "t2", "name": "Renegotiate freight costs" }] });
        read_as(&s, &run, "a2", "asana__get_my_tasks", tasks).await;
        let p = json!({ "kind": "priority", "statement": "Mo is cutting freight costs.", "sources": [mail("t1", "Freight tender: cut costs"), mail("t2", "Renegotiate freight costs")] });
        let (text, is_error) = act(&s, &run, 1, "notice_fact", p).await;
        assert!(!is_error, "{text}");
        let kinds: Vec<String> = s.k.read(|st| st.onboarding.noticed_of("mo").map(|n| n.kind.clone()).collect());
        assert_eq!(kinds, vec!["priority"]);
        s.done().await;
    });
}

/// `run` ends, as a reading with no model does or as the test ends it,
/// and what follows a reading's end runs.
async fn end(s: &Server, run: &str) {
    // A reading the test set running again has no driver to stop it.
    for _ in 0..POLLS {
        if s.k.read(|st| st.runs[run].status != crate::state::Status::Running) {
            break;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    if !s.k.read(|st| st.runs[run].status.terminal()) {
        s.k.emit("kernel", Ev::Completed { run: run.into(), summary: "Read the apps.".into(), view: None, spoken: None }).await.unwrap();
    }
    s.k.onboarding_after_end(run).await.unwrap();
}

/// The readings of mo's that have started.
fn readings(s: &Server) -> Vec<String> {
    s.k.read(|st| st.runs.values().filter(|r| r.person == "mo" && super::is_discovery(r)).map(|r| r.task.clone()).collect())
}

/// Two apps connected while discovery runs are each read on their own once
/// it ends, one after the other: the second is not lost for having been
/// connected before the first one's reading started. An app connected
/// before discovery started is never read again on its own. The
/// connections are recorded alone here, so only the readings' ends decide.
#[test]
fn apps_connected_while_discovery_runs_are_each_read_after_it() {
    on_big_stacks(async {
        let s = boot().await;
        let connected = |app: &str| Ev::AppConnected { app: app.into(), person: "mo".into(), account: None };
        app(&s, "google", &["search"]).await;
        s.k.emit("person:mo", connected("google")).await.unwrap();
        app(&s, "asana", &["get_my_tasks"]).await;
        app(&s, "notion", &["search"]).await;
        let first = discovery_of(&s, "mo").await;
        s.k.emit("person:mo", connected("asana")).await.unwrap();
        s.k.emit("person:mo", connected("notion")).await.unwrap();
        end(&s, &first).await;
        let (asana, notion) = (follow_up_ids("mo", "asana").0, follow_up_ids("mo", "notion").0);
        until(&s, "a reading of one of them started", |st| st.tasks.contains_key(&asana) || st.tasks.contains_key(&notion)).await;
        let next = s.k.read(|st| if st.tasks.contains_key(&asana) { asana.clone() } else { notion.clone() });
        let run = s.k.read(|st| st.tasks[&next].run_id.clone());
        end(&s, &run).await;
        until(&s, "the other's reading started", |st| st.tasks.contains_key(&asana) && st.tasks.contains_key(&notion)).await;
        let other = s.k.read(|st| st.tasks[if next == asana { &notion } else { &asana }].run_id.clone());
        end(&s, &other).await;
        tokio::time::sleep(POLL_EVERY * 10).await;
        assert_eq!(readings(&s).len(), 3, "{:?}", readings(&s));
        assert!(!s.k.read(|st| st.tasks.contains_key(&follow_up_ids("mo", "google").0)), "Gmail, connected before discovery, was read on its own");
        s.done().await;
    });
}

/// A connection that lands just as discovery ends, in either order, starts
/// the app's reading exactly once.
#[test]
fn a_connection_as_discovery_ends_is_read_exactly_once() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "asana", &["get_my_tasks"]).await;
        let first = discovery_of(&s, "mo").await;
        let ending = async {
            if !s.k.read(|st| st.runs[&first].status.terminal()) {
                s.k.emit("kernel", Ev::Completed { run: first.clone(), summary: "Read the apps.".into(), view: None, spoken: None }).await.unwrap();
            }
            s.k.onboarding_after_end(&first).await.unwrap();
        };
        tokio::join!(connect(&s, "asana"), ending);
        let asana = follow_up_ids("mo", "asana").0;
        until(&s, "Asana's reading started", |st| st.tasks.contains_key(&asana)).await;
        tokio::time::sleep(POLL_EVERY * 10).await;
        assert_eq!(readings(&s).len(), 2, "{:?}", readings(&s));
        s.done().await;
    });
}

/// Connecting Linear alone, no mail or calendar, starts discovery at once.
#[test]
fn connecting_linear_alone_starts_discovery() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "linear", &["list_issues", "list_teams"]).await;
        connect(&s, "linear").await;
        until(&s, "mo's discovery started at Linear's connection", |st| st.tasks.contains_key(&discovery_ids("mo").0)).await;
        assert!(s.k.read(|st| st.onboarding.welcome("mo").is_none()), "Linear opened the welcome");
        s.done().await;
    });
}

/// Linear tells an admin who handles what (two of its groups, by id) and how
/// a project is going (its state, a typed value, stated on its own). A
/// project's free text is no stated field.
#[test]
fn linear_tells_an_admin_its_teams_and_how_a_project_is_going() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "linear", &["list_teams", "list_projects"]).await;
        let run = discovery_of(&s, "ana").await;
        let groups = json!({ "nodes": [{ "id": "tm-1", "name": "Platform", "description": "Owns the core product and its API" }, { "id": "tm-2", "name": "Payments", "description": "Owns billing and invoices" }] });
        read_as(&s, &run, "l1", "linear__list_teams", groups).await;
        let projects = json!({ "projects": [{ "id": "pr-1", "name": "Spring checkout", "state": "started", "progress": 0.45, "description": "Going well, ahead of plan" }] });
        read_as(&s, &run, "l2", "linear__list_projects", projects).await;
        let who = json!({ "kind": "company_who", "statement": "Platform: the core product; Payments: billing", "sources": [mail("tm-1", "Owns the core product"), mail("tm-2", "Owns billing and invoices")] });
        let (text, is_error) = act(&s, &run, 0, "notice_fact", who).await;
        assert!(!is_error, "{text}");
        let going = |field: &str, quote: &str| json!({ "kind": "company_projects", "statement": "Spring checkout: started, 45% done", "sources": [profile("linear__list_projects", field, quote)] });
        let (text, is_error) = act(&s, &run, 1, "notice_fact", going("description", "Going well, ahead of plan")).await;
        assert!(is_error && text.contains("not a stated field"), "a project's free text was taken as stated: {text}");
        let (text, is_error) = act(&s, &run, 2, "notice_fact", going("state", "started")).await;
        assert!(!is_error, "a project's state was refused: {text}");
        let kinds: Vec<String> = s.k.read(|st| st.onboarding.noticed_of("ana").map(|n| n.kind.clone()).collect());
        assert_eq!(kinds, vec!["company_who", "company_projects"]);
        s.done().await;
    });
}

/// The company's own Notion pages tell an admin what it does, quoted as
/// mail is: two pages make it; one is no pattern.
#[test]
fn notion_pages_tell_an_admin_what_the_company_does() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "notion", &["search", "fetch"]).await;
        let run = discovery_of(&s, "ana").await;
        read_as(&s, &run, "n1", "notion__fetch", json!({ "id": "pg-about", "title": "About Acme", "text": "Acme makes espresso machines for cafés and offices." })).await;
        read_as(&s, &run, "n2", "notion__fetch", json!({ "id": "pg-handbook", "title": "Handbook", "text": "We build and service espresso machines across Germany." })).await;
        let does = |sources: Vec<serde_json::Value>| json!({ "kind": "company_does", "statement": "It makes and services espresso machines.", "sources": sources });
        let (text, is_error) = act(&s, &run, 0, "notice_fact", does(vec![mail("pg-about", "makes espresso machines")])).await;
        assert!(is_error && text.contains("at least 2 sources"), "one page made a pattern: {text}");
        let (text, is_error) = act(&s, &run, 1, "notice_fact", does(vec![mail("pg-about", "makes espresso machines"), mail("pg-handbook", "service espresso machines")])).await;
        assert!(!is_error, "{text}");
        let n = s.k.read(|st| st.onboarding.noticed_of("ana").next().cloned().unwrap());
        assert_eq!(n.kind, "company_does");
        s.done().await;
    });
}

/// A member's reading proposes nothing about the company from Linear or
/// Notion; their own Linear issues show a priority.
#[test]
fn a_members_reading_proposes_no_company_facts_from_linear_or_notion() {
    on_big_stacks(async {
        let s = boot().await;
        app(&s, "linear", &["list_projects", "list_issues"]).await;
        app(&s, "notion", &["fetch"]).await;
        let run = discovery_of(&s, "mo").await;
        read_as(&s, &run, "l1", "linear__list_projects", json!({ "projects": [{ "id": "pr-1", "name": "Spring checkout", "state": "started" }] })).await;
        read_as(&s, &run, "n1", "notion__fetch", json!({ "id": "pg-about", "text": "Acme makes espresso machines for cafés and offices." })).await;
        read_as(&s, &run, "n2", "notion__fetch", json!({ "id": "pg-handbook", "text": "We build and service espresso machines across Germany." })).await;
        let projects = json!({ "kind": "company_projects", "statement": "Spring checkout: started", "sources": [profile("linear__list_projects", "state", "started")] });
        let (text, is_error) = act(&s, &run, 0, "notice_fact", projects).await;
        assert!(is_error && text.contains("owner or admin"), "a member's reading proposed the company from Linear: {text}");
        let does = json!({ "kind": "company_does", "statement": "It makes espresso machines.", "sources": [mail("pg-about", "makes espresso machines"), mail("pg-handbook", "service espresso machines")] });
        let (text, is_error) = act(&s, &run, 1, "notice_fact", does).await;
        assert!(is_error && text.contains("owner or admin"), "a member's reading proposed the company from Notion: {text}");
        let issues = json!({ "issues": [{ "id": "is-1", "title": "Checkout: cut payment errors", "assignee": "mo" }, { "id": "is-2", "title": "Payment errors on retry", "assignee": "mo" }] });
        read_as(&s, &run, "l2", "linear__list_issues", issues).await;
        let p = json!({ "kind": "priority", "statement": "Mo is cutting payment errors at checkout.", "sources": [mail("is-1", "cut payment errors"), mail("is-2", "Payment errors on retry")] });
        let (text, is_error) = act(&s, &run, 2, "notice_fact", p).await;
        assert!(!is_error, "{text}");
        let kinds: Vec<String> = s.k.read(|st| st.onboarding.noticed_of("mo").map(|n| n.kind.clone()).collect());
        assert_eq!(kinds, vec!["priority"]);
        s.done().await;
    });
}

/// Deciding a follow-up reading takes no state read inside another. Its
/// check of the tools a reading already called looks up each tool's app,
/// which reads the state; done under the decision's own read, it
/// deadlocked production once a commit waited between the two
/// (2026-12-01).
#[test]
fn deciding_a_follow_up_takes_no_read_inside_another() {
    on_big_stacks(async {
        let s = boot().await;
        let connected = |app: &str| Ev::AppConnected { app: app.into(), person: "mo".into(), account: None };
        app(&s, "google", &["search"]).await;
        s.k.emit("person:mo", connected("google")).await.unwrap();
        app(&s, "asana", &["get_my_tasks"]).await;
        app(&s, "notion", &["search"]).await;
        let first = discovery_of(&s, "mo").await;
        let intent = crate::events::IntentPayload {
            run: first.clone(),
            call_id: "c1".into(),
            step_id: "s1.0".into(),
            key: "k1".into(),
            tool: "asana__get_my_tasks".into(),
            input: json!({}),
            issuer: "model".into(),
        };
        s.k.emit("kernel", Ev::Intent(intent)).await.unwrap();
        end(&s, &first).await;
        s.k.emit("person:mo", connected("notion")).await.unwrap();
        crate::kernel::read_nesting::take_nested();
        let due = s.k.follow_up_due("mo", super::readings::Trigger::Connected("notion"));
        assert_eq!(crate::kernel::read_nesting::take_nested(), 0, "a state read was taken inside another");
        assert_eq!(due.map(|(app, _)| app).as_deref(), Some("notion"), "Notion's reading was not due");
        s.done().await;
    });
}
