//! Tools found on demand (`find_tools`): a person's connected apps past
//! `tools::LOAD_ALL`, and the built-ins that drive a browser or a computer.
//!
//! Every model call carries the definitions of every tool it is offered.
//! The browser's and the computer's are 27 tools in production's set-up,
//! about 10 KB in every call, though most work never opens either.
//!
//! The tool list comes first in the prompt, so any change to it makes the
//! provider read the whole prompt again uncached. Found tools were added to
//! it from the next call: in production that was 30% of all uncached input,
//! and starting runs with the 40 tools their person found most did not
//! help, since one person's runs found 311 different tools in a week. So a
//! run's tool list never changes for what it finds: `find_tools` answers
//! with the full definitions, which the transcript keeps after the cached
//! prefix, and the model calls a found tool through `use_tool`
//! (`tool_registry::called`). The boundary judges the named tool, as for any call.

use super::*;
use crate::tool_registry::{decl, Need, Offer};

/// The sandbox's tools ordinary work uses: delivering a file and reading an
/// attachment. They stay offered.
const ALWAYS_OFFERED: &[&str] = &["deliver_file", "open_attachment", "import_attachment"];
/// The most app tools one search answers with.
const MAX_APP_HITS: usize = 8;
/// The most a search's answer holds of definitions, in bytes, so that it is
/// read whole (`MAX_RESULT_IN_CONTEXT`): a group's tools first, then app
/// tools best first while they fit. Something found is always given.
const MAX_FOUND_BYTES: usize = 14_000;

/// The group an on-demand built-in loads with, if it is one: the browser's
/// tools, or the computer's (its sandbox, its desktop and its own browser).
pub(crate) fn group(name: &str) -> Option<&'static str> {
    if ALWAYS_OFFERED.contains(&name) {
        return None;
    }
    match decl(name)?.offer {
        Offer::Run(Need::Browser) => Some("browser"),
        Offer::Run(Need::Sandbox | Need::Computer | Need::Screen) => Some("computer"),
        _ => None,
    }
}

fn words_of(query: &str) -> Vec<String> {
    query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 2).map(String::from).collect()
}

/// Built-in group explicitly named by a query word, if any.
fn named_group(word: &str) -> Option<&'static str> {
    match word {
        "browser" | "webpage" | "website" => Some("browser"),
        "computer" | "sandbox" | "desktop" | "shell" | "terminal" => Some("computer"),
        _ => None,
    }
}

/// How many of `words` the tool's name or description holds.
fn score(words: &[String], t: &ToolSpec) -> usize {
    let hay = format!("{} {}", t.name.replace('_', " "), t.description).to_lowercase();
    words.iter().filter(|w| hay.contains(w.as_str())).count()
}

impl Kernel {
    /// The built-ins this server can carry out.
    pub(super) fn server_builtins(&self) -> Vec<ToolSpec> {
        tools::builtin_specs(self.sandboxes.available(), self.web.can_search(), self.browser.available() || self.cfg.computer.is_some(), self.cfg.computer.is_some())
    }

    /// Of `specs`, every tool a call is offered: past `LOAD_ALL` app tools
    /// none, and no on-demand built-in, with `find_tools` and `use_tool`
    /// while anything is left to find; for a sub-agent, those its parent
    /// named too. `every` is all of them. What a run finds never changes it.
    pub(super) fn with_found(&self, run: &Run, mut specs: Vec<ToolSpec>, apps: Vec<ToolSpec>, every: bool) -> Vec<ToolSpec> {
        if every {
            specs.extend(apps);
            return specs;
        }
        let named: std::collections::BTreeSet<String> = self.read(|s| s.sub_agents.get(&run.id).map(|sa| sa.tools.iter().cloned().collect()).unwrap_or_default());
        let offered = specs.len();
        let given = |t: &str| named.contains(t) || crate::tool_registry::actions::merged_of(t).is_some_and(|m| named.contains(m.name));
        specs.retain(|t| group(&t.name).is_none() || given(&t.name));
        let mut finding = specs.len() < offered;
        if apps.len() > tools::LOAD_ALL {
            specs.extend(apps.into_iter().filter(|t| named.contains(&t.name)));
            finding = true;
        } else {
            specs.extend(apps);
        }
        if finding {
            specs.extend(tools::finding_specs());
        }
        specs
    }

    /// `find_tools`: the run's tools whose name or description holds the
    /// words asked for, each with its full definition, to call with
    /// `use_tool`: every tool of a browser or computer group explicitly named
    /// or matching as well as the best app tool, and the connected apps' best
    /// first, at most eight, within `MAX_FOUND_BYTES`.
    pub async fn find_tools(&self, run: &Run, query: &str) -> Value {
        let words = words_of(query);
        let mut hits: Vec<(usize, ToolSpec)> = self.app_tool_specs(run).await.into_iter().map(|t| (score(&words, &t), t)).filter(|(n, _)| *n > 0).collect();
        hits.sort_by_key(|a| std::cmp::Reverse(a.0));
        hits.truncate(MAX_APP_HITS);
        let best = hits.first().map(|h| h.0).unwrap_or(1);
        let builtins: Vec<ToolSpec> = self.server_builtins().into_iter().filter(|t| group(&t.name).is_some()).collect();
        let mut groups: std::collections::BTreeSet<&str> = builtins.iter().filter(|t| score(&words, t) >= best).filter_map(|t| group(&t.name)).collect();
        for g in words.iter().filter_map(|w| named_group(w)) {
            if builtins.iter().any(|t| group(&t.name) == Some(g)) {
                groups.insert(g);
            }
        }
        let size = |t: &ToolSpec| serde_json::to_string(t).map(|j| j.len()).unwrap_or(0);
        let mut found = crate::tool_registry::actions::merge(self.admitted(run, builtins.into_iter().filter(|t| group(&t.name).is_some_and(|g| groups.contains(g))).collect()));
        let mut bytes: usize = found.iter().map(size).sum();
        for t in self.admitted(run, hits.into_iter().map(|(_, t)| t).collect()) {
            if !found.is_empty() && bytes + size(&t) > MAX_FOUND_BYTES {
                break;
            }
            bytes += size(&t);
            found.push(t);
        }
        if found.is_empty() {
            return json!({ "tools": [], "note": "No tool matches. Try other words, or find_apps for an app the person has not connected." });
        }
        json!({ "tools": found.iter().map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.input_schema })).collect::<Vec<_>>() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_and_computer_tools_are_on_demand_and_delivery_is_not() {
        assert_eq!(group("browser_navigate"), Some("browser"));
        assert_eq!(group("computer_exec"), Some("computer"));
        assert_eq!(group("sandbox_exec"), Some("computer"));
        for t in ALWAYS_OFFERED.iter().chain(&["task_complete", "find_tools", "memory_search"]) {
            assert_eq!(group(t), None, "{t} is on demand");
        }
        for t in ALWAYS_OFFERED {
            assert!(decl(t).is_some(), "{t} is no tool");
        }
    }

    /// The on-demand groups are what made every call carry them: a run's
    /// default offer, with everything the server has, is that much smaller.
    #[test]
    fn the_groups_hold_most_of_the_servers_own_tools() {
        let all = tools::builtin_specs(true, true, true, true);
        let bytes = |v: &[&ToolSpec]| v.iter().map(|t| serde_json::to_string(t).map(|s| s.len()).unwrap_or(0)).sum::<usize>();
        let on_demand: Vec<&ToolSpec> = all.iter().filter(|t| group(&t.name).is_some()).collect();
        assert!(on_demand.len() >= 25, "{} on demand", on_demand.len());
        assert!(bytes(&on_demand) > 8_000, "{} bytes on demand", bytes(&on_demand));
    }

    #[test]
    fn words_and_named_groups_handle_short_and_mixed_queries() {
        assert_eq!(words_of("ui vm db a"), vec!["ui", "vm", "db"]);
        assert_eq!(named_group("browser"), Some("browser"));
        assert_eq!(named_group("sandbox"), Some("computer"));
        assert_eq!(named_group("computer"), Some("computer"));
        assert_eq!(named_group("gmail"), None);
    }
}
