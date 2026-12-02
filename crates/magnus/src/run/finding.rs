//! Tools found on demand (`find_tools`): a person's connected apps past
//! `tools::LOAD_ALL`, and the built-ins that drive a browser or a computer.
//!
//! Every model call carries the definitions of every tool it is offered.
//! The browser's and the computer's are 27 tools in production's set-up,
//! about 10 KB in every call, though most work never opens either. They are
//! offered once the run finds them, a whole group at once: finding one
//! browser tool brings all of the browser's.
//!
//! A tool found mid-run changes the tool list, which comes first in the
//! prompt, so the provider reads the whole prompt again uncached: in
//! production 200 of one person's 320 runs found tools, mostly the same mail
//! and calendar ones, and each find cost a full re-read. So a run is offered
//! from its start the tools its person's runs found in the week before it
//! started, the most found first, and finds mid-run only what is new.

use super::*;
use crate::tool_registry::{decl, Need, Offer};

/// The sandbox's tools ordinary work uses: delivering a file and reading an
/// attachment. They stay offered.
const ALWAYS_OFFERED: &[&str] = &["deliver_file", "open_attachment", "import_attachment"];
/// The most app tools one search answers with.
const MAX_APP_HITS: usize = 8;
/// How much of a tool's description a search shows, in characters.
const SHOWN_DESCRIPTION_CHARS: usize = 300;
/// How far back a run looks for the tools its person's runs found.
const RECENTLY_FOUND_DAYS: i64 = 7;
/// The most recently found tools a run is offered from its start.
const MAX_RECENTLY_FOUND: usize = 40;

/// The group an on-demand built-in loads with, if it is one: the browser's
/// tools, or the computer's (its sandbox, its desktop and its own browser).
pub(crate) fn group(name: &str) -> Option<&'static str> {
    if ALWAYS_OFFERED.contains(&name) {
        return None;
    }
    match decl(name)?.offer {
        Offer::Run(Need::Browser) => Some("browser"),
        Offer::Run(Need::Sandbox | Need::Computer) => Some("computer"),
        _ => None,
    }
}

fn words_of(query: &str) -> Vec<String> {
    query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(String::from).collect()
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
    /// those found, and the on-demand built-ins only once found, with
    /// `find_tools` while anything is left to find. `every` is all of them.
    pub(super) fn with_found(&self, run: &Run, mut specs: Vec<ToolSpec>, apps: Vec<ToolSpec>, every: bool) -> Vec<ToolSpec> {
        if every {
            specs.extend(apps);
            return specs;
        }
        let mut found = self.found_tools(run);
        found.extend(self.recently_found(run));
        let offered = specs.len();
        specs.retain(|t| group(&t.name).is_none() || found.contains(&t.name));
        let mut finding = specs.len() < offered;
        if apps.len() > tools::LOAD_ALL {
            specs.extend(apps.into_iter().filter(|t| found.contains(&t.name)));
            finding = true;
        } else {
            specs.extend(apps);
        }
        if finding {
            specs.push(tools::find_tools_spec());
        }
        specs
    }

    /// The tools the person's runs found in the week before this run
    /// started, the most found first: the same at every call of the run.
    /// A sub-agent has what its parent named, and no more.
    pub(crate) fn recently_found(&self, run: &Run) -> std::collections::BTreeSet<String> {
        let since = run.created_at - chrono::Duration::days(RECENTLY_FOUND_DAYS);
        self.read(|s| {
            if s.sub_agents.get(&run.id).is_some() {
                return Default::default();
            }
            let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
            for r in s.runs.values().filter(|r| r.person == run.person && r.id != run.id && r.created_at >= since && r.created_at < run.created_at) {
                for i in r.intents.values().filter(|i| i.tool == "find_tools") {
                    let found = i.result.as_ref().filter(|res| !res.is_error).and_then(|res| res.data.as_ref()).and_then(|d| d["found"].as_array().cloned()).unwrap_or_default();
                    for n in found.iter().filter_map(|n| n.as_str()) {
                        *counts.entry(n.to_string()).or_default() += 1;
                    }
                }
            }
            let mut most: Vec<(String, usize)> = counts.into_iter().collect();
            most.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            most.into_iter().take(MAX_RECENTLY_FOUND).map(|(n, _)| n).collect()
        })
    }

    /// `find_tools`: the tools of the run's connected apps whose name or
    /// description holds the words asked for, best first, at most eight; and
    /// every tool of a browser or computer group any of whose tools does. From
    /// the next model call they are offered with their definitions.
    pub async fn find_tools(&self, run: &Run, query: &str) -> Value {
        let words = words_of(query);
        let mut hits: Vec<(usize, ToolSpec)> = self.app_tool_specs(run).await.into_iter().map(|t| (score(&words, &t), t)).filter(|(n, _)| *n > 0).collect();
        hits.sort_by_key(|a| std::cmp::Reverse(a.0));
        hits.truncate(MAX_APP_HITS);
        let builtins: Vec<ToolSpec> = self.server_builtins().into_iter().filter(|t| group(&t.name).is_some()).collect();
        let groups: std::collections::BTreeSet<&str> = builtins.iter().filter(|t| score(&words, t) > 0).filter_map(|t| group(&t.name)).collect();
        hits.extend(builtins.into_iter().filter(|t| group(&t.name).is_some_and(|g| groups.contains(g))).map(|t| (0, t)));
        if hits.is_empty() {
            return json!({ "tools": [], "found": [], "note": "No tool matches. Try other words, or find_apps for an app the person has not connected." });
        }
        let short = |d: &str| d.chars().take(SHOWN_DESCRIPTION_CHARS).collect::<String>();
        json!({
            "tools": hits.iter().map(|(_, t)| json!({ "name": t.name, "does": short(&t.description) })).collect::<Vec<_>>(),
            "found": hits.iter().map(|(_, t)| t.name.clone()).collect::<Vec<_>>(),
        })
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
}
