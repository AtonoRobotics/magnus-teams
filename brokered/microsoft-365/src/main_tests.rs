use crate::tools;
use std::collections::BTreeSet;

#[test]
fn every_tool_is_classed_in_the_manifest() {
    let m: toml::Table = include_str!("../../../catalog/microsoft.toml").parse().unwrap();
    let mut classed: Vec<&str> = m["tools"].as_table().unwrap().keys().map(String::as_str).collect();
    let mut listed: Vec<&str> = tools().iter().map(|t| t.name).collect();
    let unique: BTreeSet<&str> = listed.iter().copied().collect();
    assert_eq!(unique.len(), listed.len(), "duplicate tool name in magnus-microsoft-365");
    classed.sort();
    listed.sort();
    assert_eq!(classed, listed);
}

#[test]
fn every_tool_has_object_schemas() {
    let ts = tools();
    assert_eq!(ts.len(), 39);
    for t in &ts {
        assert_eq!(t.input["type"], "object", "{}", t.name);
        assert_eq!(t.output["type"], "object", "{}", t.name);
    }
}
