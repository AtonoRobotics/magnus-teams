use super::*;

fn known() -> BTreeSet<String> {
    ["google-gmail", "microsoft-outlook", "github"].iter().map(|s| s.to_string()).collect()
}

const GOOD: &str = r#"
id = "overdue-invoices"
title = "Overdue invoice sweep"
outcome = "Every overdue invoice has a reminder drafted"
category = "Receivables"
requires = ["google-gmail", "microsoft-outlook"]
when = "weekdays 09:00"
principal = "person"
instructions = """
Invoices more than {days} days past due. Every reminder stays a draft for my approval; nothing is sent.
"""

[[inputs]]
key = "days"
label = "Days past due"
placeholder = "7"
default = "7"
"#;

fn with(from: &str, to: &str) -> String {
    assert!(GOOD.contains(from), "{from} is in the fixture");
    GOOD.replace(from, to)
}

fn err(text: &str) -> String {
    parse_all(&[("overdue-invoices.toml", text)], &known()).unwrap_err()
}

#[test]
fn every_file_in_the_catalogue_is_compiled_in() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/routines");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with(".toml")).collect();
    on_disk.sort();
    let mut listed: Vec<String> = SOURCES.iter().map(|(f, _)| f.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "catalog/routines and SOURCES list the same files");
}

#[test]
fn the_shipped_catalogue_loads() {
    let all = load().unwrap();
    assert!(all.len() >= 30, "about 30 entries, has {}", all.len());
    for c in CATEGORIES {
        assert!(all.iter().any(|r| r.category == c), "an entry in {c}");
    }
    for r in all {
        // An email or a send is a draft the person approves: said as what done is.
        if r.instructions.contains("drafted") {
            assert!(r.instructions.contains("a draft for my approval"), "{}: drafts wait for approval", r.id);
        }
        for i in &r.inputs {
            assert!(!i.placeholder.is_empty(), "{}: {} has a placeholder", r.id, i.key);
        }
    }
}

#[test]
fn a_good_entry_parses() {
    let all = parse_all(&[("overdue-invoices.toml", GOOD)], &known()).unwrap();
    let r = &all[0];
    assert_eq!(r.id, "overdue-invoices");
    assert_eq!(r.when, "weekdays 09:00");
    assert_eq!(r.inputs[0].default.as_deref(), Some("7"));
    assert!(!r.per_account);
    assert!(!r.instructions.ends_with('\n'), "instructions are trimmed");
}

#[test]
fn a_bad_entry_is_refused_naming_its_file() {
    let e = err("id = ");
    assert!(e.starts_with("catalog/routines/overdue-invoices.toml: "), "{e}");
    let e = err(&with("principal = \"person\"", "principal = \"person\"\ncolour = \"red\""));
    assert!(e.contains("overdue-invoices.toml") && e.contains("colour"), "an unknown field: {e}");
}

#[test]
fn an_unknown_connector_is_refused() {
    let e = err(&with("\"microsoft-outlook\"]", "\"xero\"]"));
    assert!(e.contains("overdue-invoices.toml") && e.contains("\"xero\""), "{e}");
}

#[test]
fn each_field_is_checked() {
    for (from, to, says) in [
        ("category = \"Receivables\"", "category = \"Sales\"", "category"),
        ("when = \"weekdays 09:00\"", "when = \"whenever\"", "when"),
        ("when = \"weekdays 09:00\"", "when = \"once 2026-12-01T09:00\"", "when"),
        ("principal = \"person\"", "principal = \"company\"", "principal"),
        ("id = \"overdue-invoices\"", "id = \"overdue\"", "file name"),
        ("id = \"overdue-invoices\"", "id = \"Overdue Invoices\"", "lowercase"),
        ("outcome = \"Every overdue invoice has a reminder drafted\"", "outcome = \"\"", "outcome"),
        ("{days} days", "{dayz} days", "input days is not used"),
        ("past due.", "past due {amount}.", "{amount}"),
        ("Invoices more", "First think about the invoices more", "reasoning script"),
        ("requires = [\"google-gmail\", \"microsoft-outlook\"]", "requires = []\nper_account = true", "per_account"),
    ] {
        let e = err(&with(from, to));
        assert!(e.contains(says), "{to}: {e}");
    }
    let twice = parse_all(&[("overdue-invoices.toml", GOOD), ("overdue-invoices.toml", GOOD)], &known()).unwrap_err();
    assert!(twice.contains("used twice"), "{twice}");
}

#[test]
fn on_demand_and_every_repeating_schedule_are_accepted() {
    for when in ["on-demand", "17:30", "weekdays 08:00", "weekly mon 09:00", "weekly mon,thu 09:00", "monthly 25 09:00"] {
        let text = with("when = \"weekdays 09:00\"", &format!("when = \"{when}\""));
        assert!(parse_all(&[("overdue-invoices.toml", &text)], &known()).is_ok(), "{when}");
    }
}

fn entry(id: &str, category: &str, title: &str, requires: &[&str]) -> Routine {
    Routine {
        id: id.into(),
        title: title.into(),
        outcome: "Done.".into(),
        category: category.into(),
        requires: requires.iter().map(|s| s.to_string()).collect(),
        when: "weekdays 09:00".into(),
        instructions: "The work.".into(),
        inputs: vec![],
        per_account: false,
        principal: "person".into(),
    }
}

#[test]
fn available_is_one_of_requires_connected_or_none_needed() {
    let all = [entry("a", "Office ops", "Needs nothing", &[]), entry("b", "Inbox", "Mail", &["google-gmail", "microsoft-outlook"]), entry("c", "Inbox", "Code", &["github"])];
    let connected: BTreeSet<String> = ["microsoft-outlook".to_string()].into();
    let c = for_person(&all, &connected, |id| id.to_uppercase());
    let by = |id: &str| c.routines.iter().find(|e| e.id == id).unwrap();
    assert!(by("a").available, "needs no app");
    assert!(by("b").available, "one of its apps is connected");
    assert!(!by("c").available, "its app is not connected");
    assert_eq!(
        by("b").requires,
        vec![
            App { id: "google-gmail".into(), name: "GOOGLE-GMAIL".into(), connected: false },
            App { id: "microsoft-outlook".into(), name: "MICROSOFT-OUTLOOK".into(), connected: true }
        ]
    );
}

#[test]
fn the_catalogue_sorts_available_first_then_by_category_then_title() {
    let all = [
        entry("z", "Inbox", "Zebra", &["github"]),
        entry("o", "Office ops", "Orders", &[]),
        entry("m", "Inbox", "Morning", &[]),
        entry("b", "Inbox", "Brief", &[]),
        entry("p", "Purchasing", "Purchase", &[]),
    ];
    let c = for_person(&all, &BTreeSet::new(), str::to_string);
    let ids: Vec<&str> = c.routines.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["b", "m", "p", "o", "z"]);
}

#[test]
fn the_wire_shape_is_the_documented_one() {
    let all = parse_all(&[("overdue-invoices.toml", GOOD)], &known()).unwrap();
    let v = serde_json::to_value(for_person(&all, &BTreeSet::new(), str::to_string)).unwrap();
    let e = &v["routines"][0];
    let mut keys: Vec<&str> = e.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["available", "category", "id", "inputs", "instructions", "outcome", "per_account", "requires", "title", "when"]);
    assert_eq!(e["requires"][0], serde_json::json!({ "id": "google-gmail", "name": "google-gmail", "connected": false }));
    assert_eq!(e["inputs"][0], serde_json::json!({ "key": "days", "label": "Days past due", "placeholder": "7", "default": "7" }));
}
