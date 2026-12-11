//! Typed destination pattern compiler, verifier, and narrow proposal engine.
//!
//! Replaces unvalidated string/LIKE destination manipulation with a closed ADT
//! ([`DestinationPattern`]) compiled into hardened Cedar `like` clauses,
//! self-verified inline via Cedar evaluation, and used to synthesize safe
//! 1-click approval rules from inbox cards and historical approvals.

use crate::config::Person;
use crate::policy::{self, ToolFacts};
use crate::rules::{normalized, Compiled, Effect, REVERSIBLE_TOOLS_WILDCARD};
use crate::tools::{Audience, Risk};
use serde::Serialize;

/// Maximum 1-click rule proposals attached to a single inbox approval card.
pub(crate) const MAX_PATTERN_PROPOSALS: usize = 3;
/// Maximum byte length of a single path-prefix segment in `prefix/*`.
const MAX_PREFIX_SEGMENT_LEN: usize = 64;
/// Maximum byte length of a DNS domain name per RFC 1035.
const MAX_DNS_DOMAIN_LEN: usize = 253;
/// Maximum byte length of a single DNS label per RFC 1035.
const MAX_DNS_LABEL_LEN: usize = 63;

/// Consumer/freemail domains where `@domain` auto-allow rules are never permitted
/// (every random third party on the provider could match).
const PUBLIC_EMAIL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "yahoo.com",
    "ymail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "fastmail.com",
    "aol.com",
    "zoho.com",
    "gmx.com",
    "mail.com",
    "yandex.com",
    "qq.com",
    "163.com",
];

/// Multi-tenant SaaS/cloud/tunnel domains where `*.domain` auto-allow rules
/// would open egress across unrelated tenants.
const SHARED_HOST_DOMAINS: &[&str] = &[
    "github.com",
    "githubusercontent.com",
    "github.io",
    "gitlab.com",
    "gitlab.io",
    "bitbucket.io",
    "googleapis.com",
    "appspot.com",
    "run.app",
    "cloudfunctions.net",
    "amazonaws.com",
    "s3.amazonaws.com",
    "compute.amazonaws.com",
    "execute-api.amazonaws.com",
    "cloudfront.net",
    "azurewebsites.net",
    "blob.core.windows.net",
    "azurefd.net",
    "trafficmanager.net",
    "vercel.app",
    "netlify.app",
    "herokuapp.com",
    "pages.dev",
    "workers.dev",
    "r2.dev",
    "fly.dev",
    "render.com",
    "onrender.com",
    "railway.app",
    "up.railway.app",
    "firebaseapp.com",
    "web.app",
    "deno.dev",
    "slack.com",
    "discord.com",
    "notion.so",
    "google.com",
    "microsoft.com",
    "dropbox.com",
    "box.com",
    "ngrok.io",
    "ngrok-free.app",
];

/// Public two-label ccTLD registries that may never serve as a domain wildcard.
const PUBLIC_TWO_LABEL_SUFFIXES: &[&str] = &["co.uk", "org.uk", "gov.uk", "ac.uk", "com.au", "edu.au", "co.jp", "com.br", "co.in", "com.cn", "co.nz", "co.za"];

/// Typed destination pattern compiled into rule clauses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestinationPattern {
    Exact(String),
    EmailDomain(String),
    HostSubdomain(String),
    PathPrefix(String),
}

/// Safe narrow rule proposal surfaced on an inbox approval card.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct PatternProposal {
    pub id: String,
    pub label: String,
    pub tool: String,
    pub destinations: Vec<String>,
    pub summary: String,
}

fn has_control_or_newline(s: &str) -> bool {
    s.chars().any(char::is_control)
}

pub(crate) fn is_valid_dns_label(label: &str) -> bool {
    !label.is_empty() && label.len() <= MAX_DNS_LABEL_LEN && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn is_valid_dns_domain(dom: &str) -> bool {
    if dom.is_empty() || dom.len() > MAX_DNS_DOMAIN_LEN || dom.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    let labels: Vec<&str> = dom.split('.').collect();
    if labels.len() < 2 || !labels.iter().all(|l| is_valid_dns_label(l)) {
        return false;
    }
    if labels.last().is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    !PUBLIC_TWO_LABEL_SUFFIXES.contains(&dom)
}

fn is_shared_host(dom: &str) -> bool {
    SHARED_HOST_DOMAINS.iter().any(|&s| dom == s || dom.ends_with(&format!(".{s}")))
}

fn is_valid_prefix_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= MAX_PREFIX_SEGMENT_LEN
        && seg != "."
        && seg != ".."
        && !seg.contains("..")
        && seg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn escape_cedar_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '\\' || c == '*' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn cedar_str(s: &str) -> Result<String, String> {
    serde_json::to_string(s).map_err(|e| e.to_string())
}

impl DestinationPattern {
    /// Parse and validate a normalized destination string under `effect` safety rules.
    pub fn parse(raw: &str, effect: Effect) -> Result<Self, String> {
        let norm = normalized(raw);
        if norm.is_empty() || has_control_or_newline(&norm) {
            return Err("destination pattern cannot be empty or contain control characters".to_string());
        }
        if let Some(dom) = norm.strip_prefix('@') {
            if !is_valid_dns_domain(dom) {
                return Err(format!("invalid email domain wildcard {norm:?}"));
            }
            if effect == Effect::Allow && PUBLIC_EMAIL_DOMAINS.contains(&dom) {
                return Err(format!("domain wildcard {norm:?} is a public email provider and cannot be auto-allowed"));
            }
            return Ok(Self::EmailDomain(dom.to_string()));
        }
        if let Some(dom) = norm.strip_prefix("*.") {
            if !is_valid_dns_domain(dom) {
                return Err(format!("invalid subdomain wildcard {norm:?}"));
            }
            if effect == Effect::Allow && is_shared_host(dom) {
                return Err(format!("host wildcard {norm:?} targets a shared hosting domain and cannot be auto-allowed"));
            }
            return Ok(Self::HostSubdomain(dom.to_string()));
        }
        if let Some(prefix) = norm.strip_suffix("/*") {
            if !is_valid_prefix_segment(prefix) {
                return Err(format!("invalid path prefix wildcard {norm:?}"));
            }
            return Ok(Self::PathPrefix(prefix.to_string()));
        }
        if effect == Effect::Allow && norm.contains('*') {
            return Err(format!("unsupported wildcard destination {norm:?}; use exact destination, @domain, *.domain, or prefix/*"));
        }
        Ok(Self::Exact(norm))
    }

    /// Canonical wire string stored in `Compiled::destinations`.
    pub fn canonical(&self) -> String {
        match self {
            Self::Exact(s) => s.clone(),
            Self::EmailDomain(d) => format!("@{d}"),
            Self::HostSubdomain(d) => format!("*.{d}"),
            Self::PathPrefix(p) => format!("{p}/*"),
        }
    }

    /// Deterministic in-kernel match equivalent to the compiled Cedar clause.
    pub fn matches(&self, destination: &str) -> bool {
        let d = destination.trim().to_ascii_lowercase();
        if d.is_empty() || has_control_or_newline(&d) {
            return false;
        }
        match self {
            Self::Exact(e) => d == *e,
            Self::EmailDomain(dom) => {
                let Some((local, host)) = d.split_once('@') else {
                    return false;
                };
                !local.is_empty() && !host.contains('@') && !d.chars().any(char::is_whitespace) && host == *dom
            }
            Self::HostSubdomain(dom) => {
                if d.contains(['@', '/', ':', '\\']) || d.chars().any(char::is_whitespace) {
                    return false;
                }
                d.strip_suffix(&format!(".{dom}")).is_some_and(|sub| !sub.is_empty() && sub.split('.').all(is_valid_dns_label))
            }
            Self::PathPrefix(prefix) => {
                let Some((org, item)) = d.split_once('/') else {
                    return false;
                };
                org == *prefix && !item.is_empty() && !item.contains(['/', '\\', '@', '*']) && item != "." && item != ".."
            }
        }
    }

    /// Emit a hardened Cedar boolean expression matching this non-Exact pattern.
    pub fn to_cedar_clause(&self) -> Result<String, String> {
        match self {
            Self::Exact(e) => Ok(format!("context.destination == {}", cedar_str(e)?)),
            Self::EmailDomain(dom) => {
                let pat = cedar_str(&format!("*@{}", escape_cedar_like(dom)))?;
                Ok(format!("(!(context.destination like \"*@*@*\") && context.destination like {pat})"))
            }
            Self::HostSubdomain(dom) => {
                let pat = cedar_str(&format!("*.{}", escape_cedar_like(dom)))?;
                Ok(format!("(!(context.destination like \"*@*\") && !(context.destination like \"*/*\") && !(context.destination like \"*:*\") && context.destination like {pat})"))
            }
            Self::PathPrefix(prefix) => {
                let pat = cedar_str(&format!("{}/*", escape_cedar_like(prefix)))?;
                Ok(format!(
                    "(!(context.destination like \"*/*/*\") && !(context.destination like \"*..*\") && !(context.destination like \"*@*\") && context.destination like {pat})"
                ))
            }
        }
    }
}

/// Self-verify a newly compiled `Allow` policy against positive and negative
/// adversarial probes via Cedar before persisting or activating it.
pub(crate) fn verify_compiled(person_id: &str, compiled: &Compiled, patterns: &[DestinationPattern]) -> Result<(), String> {
    if compiled.effect != Effect::Allow || patterns.is_empty() {
        return Ok(());
    }
    let person = Person { id: person_id.to_string(), name: String::new(), token: None, groups: Vec::new(), roles: Vec::new() };
    let (tool_name, risk) = if compiled.tool == REVERSIBLE_TOOLS_WILDCARD {
        (format!("{}__probe_write", compiled.connector), Risk::ReversibleWrite)
    } else {
        (compiled.tool.clone(), Risk::Irreversible)
    };
    let facts = ToolFacts { name: &tool_name, app: &compiled.connector, risk, audience: Audience::Public };

    let check = |probe: &str, want: bool, desc: &str| -> Result<(), String> {
        let got = policy::rule_covers(&compiled.cedar, &person, &facts, probe).map_err(|e| format!("rule self-verification failed: {e}"))?;
        if got != want {
            return Err(format!("compiled Cedar rule failed self-verification for {desc} (probe {probe:?}: expected {want}, got {got})"));
        }
        Ok(())
    };

    for pat in patterns {
        match pat {
            DestinationPattern::Exact(e) => {
                check(e, true, "exact match")?;
                if e != "probe@never-match.invalid" {
                    check("probe@never-match.invalid", false, "exact negative probe")?;
                }
            }
            DestinationPattern::EmailDomain(dom) => {
                check(&format!("probe@{dom}"), true, "email domain positive probe")?;
                check(&format!("probe@evil-{dom}"), false, "prefix lookalike domain")?;
                check(&format!("probe@{dom}.evil.org"), false, "suffix lookalike domain")?;
                check(&format!("a@evil.com@{dom}"), false, "multi-at address smuggling")?;
            }
            DestinationPattern::HostSubdomain(dom) => {
                check(&format!("sub.{dom}"), true, "subdomain positive probe")?;
                check(&format!("evil-{dom}"), false, "sibling lookalike host")?;
                check(&format!("user@sub.{dom}"), false, "userinfo/email smuggling")?;
                check(&format!("{dom}.evil.org"), false, "suffix lookalike host")?;
                check(&format!("sub.{dom}/path"), false, "path smuggling in host")?;
            }
            DestinationPattern::PathPrefix(prefix) => {
                check(&format!("{prefix}/item"), true, "path prefix positive probe")?;
                check("other/item", false, "other prefix")?;
                check(&format!("{prefix}/../other"), false, "dot-dot traversal")?;
                check(&format!("{prefix}/a/b"), false, "nested multi-slash path")?;
            }
        }
    }
    Ok(())
}

/// Evaluate whether `dest` matches any canonical destination pattern stored in a compiled rule.
pub(crate) fn compiled_destinations_match(destinations: &[String], _effect: Effect, dest: &str) -> bool {
    let norm = normalized(dest);
    if norm.is_empty() {
        return false;
    }
    destinations.iter().any(|raw| {
        if raw.starts_with('@') || raw.starts_with("*.") || raw.ends_with("/*") {
            DestinationPattern::parse(raw, Effect::Ask).is_ok_and(|pat| pat.matches(&norm))
        } else {
            !raw.contains('*') && DestinationPattern::Exact(normalized(raw)).matches(&norm)
        }
    })
}

/// Derive a safe shared structural pattern (`@domain`, `*.domain`, or `prefix/*`)
/// only when ALL normalized destinations belong to the exact same safe group.
pub(crate) fn shared_narrow_pattern(destinations: &[String]) -> Option<DestinationPattern> {
    if destinations.is_empty() {
        return None;
    }
    let norms: Vec<String> = destinations.iter().map(|d| normalized(d)).collect();
    if norms.iter().any(|n| n.is_empty() || has_control_or_newline(n)) {
        return None;
    }

    // 1. Uniform non-public email domain.
    let mut email_doms = Vec::with_capacity(norms.len());
    for n in &norms {
        if let Some((local, dom)) = n.split_once('@') {
            if !local.is_empty() && !dom.contains('@') && !n.chars().any(char::is_whitespace) {
                email_doms.push(dom);
                continue;
            }
        }
        email_doms.clear();
        break;
    }
    if let Some(&first) = email_doms.first() {
        if email_doms.iter().all(|&d| d == first) {
            if let Ok(pat) = DestinationPattern::parse(&format!("@{first}"), Effect::Allow) {
                return Some(pat);
            }
        }
    }

    // 2. Uniform path prefix (`org/item`).
    let mut prefixes = Vec::with_capacity(norms.len());
    for n in &norms {
        if !n.contains('@') {
            if let Some((org, item)) = n.split_once('/') {
                if is_valid_prefix_segment(org) && !item.is_empty() && !item.contains(['/', '\\', '*']) && item != "." && item != ".." {
                    prefixes.push(org);
                    continue;
                }
            }
        }
        prefixes.clear();
        break;
    }
    if let Some(&first) = prefixes.first() {
        if prefixes.iter().all(|&p| p == first) {
            if let Ok(pat) = DestinationPattern::parse(&format!("{first}/*"), Effect::Allow) {
                return Some(pat);
            }
        }
    }

    // 3. Uniform non-shared parent host (`sub.acme.example` -> `*.acme.example`).
    let mut parents = Vec::with_capacity(norms.len());
    for n in &norms {
        if !n.contains(['@', '/', ':', '\\', '*']) && n.split('.').count() >= 3 && n.split('.').all(is_valid_dns_label) {
            if let Some((_, parent)) = n.split_once('.') {
                parents.push(parent);
                continue;
            }
        }
        parents.clear();
        break;
    }
    if let Some(&first) = parents.first() {
        if parents.iter().all(|&p| p == first) {
            if let Ok(pat) = DestinationPattern::parse(&format!("*.{first}"), Effect::Allow) {
                return Some(pat);
            }
        }
    }

    None
}

fn short_tool_verb(tool: &str) -> String {
    tool.split_once("__").map_or(tool, |(_, r)| r).replace('_', " ")
}

/// Generate up to `MAX_PATTERN_PROPOSALS` validated 1-click allow rule proposals
/// for an eligible inbox approval card.
pub fn propose_for_ask(app: &str, tool: &str, risk: &str, destinations: &[String], rule_eligible: bool) -> Vec<PatternProposal> {
    if !rule_eligible || app.is_empty() || tool.is_empty() || matches!(risk, "financial" | "payment" | "prohibited") {
        return Vec::new();
    }
    let norm_dests: Vec<String> = {
        let mut v: Vec<String> = destinations.iter().map(|d| normalized(d)).filter(|d| !d.is_empty()).collect();
        v.sort();
        v.dedup();
        v
    };
    let mut candidates = Vec::new();
    let verb = short_tool_verb(tool);

    let exact_desc = if norm_dests.is_empty() { "with no external destination".to_string() } else { format!("to {}", norm_dests.join(", ")) };
    candidates.push(PatternProposal {
        id: "exact".into(),
        label: if norm_dests.is_empty() { format!("Always allow {verb} in {app}") } else { format!("Always allow {verb} {exact_desc}") },
        tool: tool.into(),
        destinations: norm_dests.clone(),
        summary: format!("Always allow {tool} in {app} {exact_desc}"),
    });

    let shared = shared_narrow_pattern(&norm_dests);
    if let Some(pat) = &shared {
        let canon = pat.canonical();
        let id = match pat {
            DestinationPattern::EmailDomain(_) => format!("domain:{canon}"),
            DestinationPattern::HostSubdomain(_) => format!("host:{canon}"),
            DestinationPattern::PathPrefix(_) => format!("prefix:{canon}"),
            DestinationPattern::Exact(_) => format!("exact:{canon}"),
        };
        candidates.push(PatternProposal {
            id,
            label: format!("Always allow {verb} to {canon}"),
            tool: tool.into(),
            destinations: vec![canon.clone()],
            summary: format!("Always allow {tool} in {app} to {canon}"),
        });
    }

    if risk == "reversible_write" && !matches!(app, "local" | "computer") && !norm_dests.is_empty() {
        let group_dests = shared.as_ref().map(|p| vec![p.canonical()]).unwrap_or_else(|| norm_dests.clone());
        let target_desc = group_dests.join(", ");
        candidates.push(PatternProposal {
            id: "reversible_group".into(),
            label: format!("Always allow reversible writes in {app} to {target_desc}"),
            tool: REVERSIBLE_TOOLS_WILDCARD.into(),
            destinations: group_dests,
            summary: format!("Always allow reversible writes in {app} to {target_desc}"),
        });
    }

    candidates.into_iter().filter(|c| crate::rules::compile("__check__", app, &c.tool, &c.destinations, false, Effect::Allow).is_ok()).take(MAX_PATTERN_PROPOSALS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_patterns_and_blocks_public_or_smuggled_wildcards_on_allow() {
        assert_eq!(DestinationPattern::parse("@Acme.Example", Effect::Allow).unwrap(), DestinationPattern::EmailDomain("acme.example".into()));
        assert_eq!(DestinationPattern::parse("*.Internal.Acme.Example", Effect::Allow).unwrap(), DestinationPattern::HostSubdomain("internal.acme.example".into()));
        assert_eq!(DestinationPattern::parse("AtonoRobotics/*", Effect::Allow).unwrap(), DestinationPattern::PathPrefix("atonorobotics".into()));

        for blocked in ["@gmail.com", "@outlook.com", "@co.uk", "*.amazonaws.com", "*.github.com", "*.co.uk", "*@*", "*/*", "a*b@acme.example", "../secret/*", ""] {
            assert!(DestinationPattern::parse(blocked, Effect::Allow).is_err(), "expected Effect::Allow to reject {blocked:?}");
        }

        // Ask and Block rules may constrain public providers so restrictive rules keep working.
        assert!(DestinationPattern::parse("@gmail.com", Effect::Block).is_ok());
        assert!(DestinationPattern::parse("*.github.com", Effect::Ask).is_ok());
    }

    #[test]
    fn semantic_matcher_blocks_smuggling_and_traversal() {
        let email = DestinationPattern::EmailDomain("acme.example".into());
        assert!(email.matches("alice@acme.example"));
        assert!(!email.matches("a@evil.com@acme.example"));
        assert!(!email.matches("alice@evil-acme.example"));
        assert!(!email.matches("alice@acme.example.evil.org"));

        let host = DestinationPattern::HostSubdomain("acme.example".into());
        assert!(host.matches("api.acme.example"));
        assert!(!host.matches("evil-acme.example"));
        assert!(!host.matches("user@api.acme.example"));
        assert!(!host.matches("api.acme.example/evil"));

        let prefix = DestinationPattern::PathPrefix("atonorobotics".into());
        assert!(prefix.matches("atonorobotics/magnus-teams"));
        assert!(!prefix.matches("atonorobotics/../secret"));
        assert!(!prefix.matches("atonorobotics/a/b"));
        assert!(!prefix.matches("other/magnus-teams"));
    }

    #[test]
    fn proposals_offer_narrow_patterns_only_when_safe() {
        let corp = propose_for_ask("gmail", "gmail__send", "irreversible", &["alice@acme.example".into()], true);
        let ids: Vec<&str> = corp.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["exact", "domain:@acme.example"]);

        let pub_mail = propose_for_ask("gmail", "gmail__send", "irreversible", &["alice@gmail.com".into()], true);
        let pub_ids: Vec<&str> = pub_mail.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(pub_ids, vec!["exact"]);

        let mixed = propose_for_ask("gmail", "gmail__send", "irreversible", &["a@acme.example".into(), "b@partner.example".into()], true);
        assert_eq!(mixed.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["exact"]);

        let rev_repo = propose_for_ask("github", "github__update_issue", "reversible_write", &["atonorobotics/magnus-teams".into()], true);
        let rev_ids: Vec<&str> = rev_repo.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(rev_ids, vec!["exact", "prefix:atonorobotics/*", "reversible_group"]);

        assert!(propose_for_ask("payments", "payments__charge", "financial", &["vendor@acme.example".into()], true).is_empty());
        assert!(propose_for_ask("computer", "computer_click", "irreversible", &["api.acme.example".into()], false).is_empty());
    }
}
