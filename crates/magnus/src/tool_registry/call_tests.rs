use super::*;

fn call(name: &str, input: Value) -> Call {
    Call::of(&Block::ToolCall { id: "c1".into(), name: name.into(), input }).unwrap_or_else(|| panic!("{name} is no call"))
}

/// A found tool is called through `use_tool`: the call is the named tool's,
/// with its input; one that names no tool is no tool's call and is told what
/// `use_tool` takes.
#[test]
fn a_use_tool_call_is_the_call_of_the_tool_it_names() {
    let c = call("use_tool", json!({ "name": "google__gmail_search_threads", "input": { "query": "from:bank" } }));
    assert_eq!(c.called, Called::Tool { name: "google__gmail_search_threads".into(), input: json!({ "query": "from:bank" }) });
    assert_eq!((c.tool(), c.shown()), (Some("google__gmail_search_threads"), "google__gmail_search_threads"));
    let named = json!({ "name": "x", "input": {} });
    assert_eq!(call("memory_search", named.clone()).called, Called::Tool { name: "memory_search".into(), input: named }, "only use_tool is unwrapped");
    for bad in [json!({}), json!({ "name": "" }), json!({ "name": "use_tool", "input": {} })] {
        let c = call("use_tool", bad.clone());
        assert_eq!((c.tool(), c.input(), c.shown()), (None, None, "use_tool"), "{bad}");
        assert_eq!(c.called, Called::Unresolved { named: "use_tool".into(), takes: USE_TOOL_TAKES.into() }, "{bad}");
    }
    assert!(Call::of(&Block::Text { text: "use_tool".into() }).is_none());
}

/// A call through `use_tool` of a tool of several actions with an action it
/// does not take is that tool's unresolved call, told the actions it takes.
#[test]
fn a_found_tool_of_several_actions_that_names_none_is_told_what_it_takes() {
    let c = call("use_tool", json!({ "name": "their_computer", "input": { "action": "fly" } }));
    let Called::Unresolved { named, takes } = &c.called else { panic!("{:?} was read as a tool", c.called) };
    assert_eq!(named, "their_computer");
    assert!(takes.starts_with("their_computer takes action, one of: read, write"), "{takes}");
    assert!(!c.person_only());
}

/// A person-only tool's call is its person's alone however it was called.
#[test]
fn a_person_only_tool_called_through_use_tool_is_person_only() {
    let person_only = super::super::all().find(|d| d.person_only).map(|d| d.name).unwrap_or_else(|| panic!("no person-only tool"));
    assert!(call(person_only, json!({})).person_only());
    assert!(call("use_tool", json!({ "name": person_only, "input": { "note": "x" } })).person_only());
    assert!(!call("memory_search", json!({})).person_only());
}

/// `Call::of` is the one reader of a call's tool: no other code takes a
/// `Block::ToolCall` apart, so none judges or shows a call by the name the
/// model said (a `use_tool`, a tool of several actions).
#[test]
fn nothing_else_reads_a_tool_calls_name() {
    let pattern = regex::Regex::new(r"Block::ToolCall \{([^}]*)\}\s*(=>|=[^=>]|\|)").unwrap_or_else(|e| panic!("{e}"));
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![src];
    let mut readers = vec![];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{e}")) {
            let path = e.unwrap_or_else(|e| panic!("{e}")).path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "tests.rs" || path.ends_with("tool_registry/call.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
            let code = text.split("#[cfg(test)]").next().unwrap_or_default();
            for m in pattern.captures_iter(code) {
                if m[1].contains("name") {
                    readers.push(format!("{}: {}", path.display(), &m[0]));
                }
            }
        }
    }
    assert!(readers.is_empty(), "read a call through tool_registry::Call instead: {readers:#?}");
}

/// A tool's input is an object. One given as a string, a number or a list,
/// through `use_tool` or directly, is no tool's call and is told what it
/// takes; no tool is handed it (a computer's tool once panicked writing into
/// a string). None at all is an empty object.
#[test]
fn an_input_that_is_not_an_object_reaches_no_tool() {
    for bad in [json!("{\"path\": \"/home/mo/a.txt\"}"), json!(7), json!(["/home/mo/a.txt"]), json!(true)] {
        let c = call("use_tool", json!({ "name": "local_read_file", "input": bad.clone() }));
        assert_eq!(c.called, Called::Unresolved { named: "local_read_file".into(), takes: USE_TOOL_TAKES.into() }, "{bad}");
        let c = call("local_read_file", bad.clone());
        let Called::Unresolved { named, takes } = &c.called else { panic!("{bad} was handed to the tool: {:?}", c.called) };
        assert_eq!(named, "local_read_file");
        assert!(takes.contains("takes its input as an object"), "{takes}");
        let c = call("use_tool", json!({ "name": "their_computer", "input": bad.clone() }));
        let Called::Unresolved { takes, .. } = &c.called else { panic!("{bad} was handed to their_computer: {:?}", c.called) };
        assert!(takes.starts_with("their_computer takes action"), "{takes}");
    }
    assert_eq!(call("use_tool", json!({ "name": "local_read_file" })).input(), Some(&json!({})));
    assert_eq!(call("local_read_file", Value::Null).input(), Some(&json!({})));
}
