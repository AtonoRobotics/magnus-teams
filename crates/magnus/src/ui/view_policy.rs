//! What a connector's view may load, and the policy of the frame it is
//! drawn in (`decisions/2026-12-05-connector-views-draw-under-their-own-policy.md`).
//!
//! An MCP Apps view names, in its resource's `_meta.ui.csp`, the outside
//! addresses it loads scripts, styles, fonts and pictures from
//! (`resourceDomains`), connects to (`connectDomains`) and frames
//! (`frameDomains`). Its frame's content security policy allows those, and
//! only those its connector's catalog manifest lists in `[view]`: what the
//! app says widens nothing the release did not review. A connector outside
//! the catalog, or one with no `[view]`, loads nothing from elsewhere.
//!
//! The frame is sandboxed without `allow-same-origin`, so the view's origin
//! is opaque: it reaches no cookie, storage or page of Magnus, and talks to
//! Magnus only by the messages the chat answers (`composed-frames.js`).
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most outside addresses one list of a view's policy holds.
pub const MAX_VIEW_SOURCES: usize = 32;
/// The longest host a source may name (RFC 1035).
const MAX_HOST_CHARS: usize = 253;
const MAX_LABEL_CHARS: usize = 63;

/// The outside addresses a catalog connector's views may use, at most:
/// each `https://host` or `https://*.domain` (`connect` may also be `wss://`).
#[derive(Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct ViewDomains {
    #[serde(default)]
    pub resource: Vec<String>,
    #[serde(default)]
    pub connect: Vec<String>,
    #[serde(default)]
    pub frame: Vec<String>,
}

/// What one view is allowed, of what it asked for.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Allowed {
    pub resource: Vec<String>,
    pub connect: Vec<String>,
    pub frame: Vec<String>,
}

/// A source as scheme, whether it covers subdomains, and host.
#[derive(Debug, PartialEq)]
struct Source<'a> {
    scheme: &'a str,
    wildcard: bool,
    host: &'a str,
}

fn label_ok(l: &str) -> bool {
    !l.is_empty() && l.len() <= MAX_LABEL_CHARS && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A source, if `s` is one: a scheme Magnus allows, then a host of two
/// labels at least, with no port, path, quote or space.
fn parse<'a>(s: &'a str, schemes: &[&str]) -> Option<Source<'a>> {
    let (scheme, rest) = s.split_once("://")?;
    if !schemes.contains(&scheme) {
        return None;
    }
    let (wildcard, host) = match rest.strip_prefix("*.") {
        Some(h) => (true, h),
        None => (false, rest),
    };
    let labels: Vec<&str> = host.split('.').collect();
    (host.len() <= MAX_HOST_CHARS && labels.len() >= 2 && labels.iter().all(|l| label_ok(l))).then_some(Source { scheme, wildcard, host })
}

const RESOURCE_SCHEMES: &[&str] = &["https"];
const CONNECT_SCHEMES: &[&str] = &["https", "wss"];

/// Whether the manifest's source `c` covers the view's source `s`: the
/// same address, or, for `*.domain`, any address under that domain.
fn covers(c: &Source, s: &Source) -> bool {
    if c.scheme != s.scheme {
        return false;
    }
    match c.wildcard {
        false => !s.wildcard && s.host == c.host,
        true => (s.wildcard && s.host == c.host) || s.host.ends_with(&format!(".{}", c.host)),
    }
}

/// A source as a view names it, in the form the policy writes: lowercase,
/// with no trailing slash; a bare host is an https one.
fn normal(s: &str) -> String {
    let s = s.trim().trim_end_matches('/').to_ascii_lowercase();
    match s.contains("://") {
        true => s,
        false => format!("https://{s}"),
    }
}

/// What is wrong with a manifest's `[view]`, if anything.
pub fn fault(d: &ViewDomains) -> Option<String> {
    let lists: [(&str, &Vec<String>, &[&str]); 3] = [("resource", &d.resource, RESOURCE_SCHEMES), ("connect", &d.connect, CONNECT_SCHEMES), ("frame", &d.frame, RESOURCE_SCHEMES)];
    for (name, list, schemes) in lists {
        if list.len() > MAX_VIEW_SOURCES {
            return Some(format!("view.{name} lists over {MAX_VIEW_SOURCES} sources"));
        }
        if let Some(bad) = list.iter().find(|s| parse(s, schemes).is_none()) {
            return Some(format!("view.{name}: {bad:?} is not an https address or *.domain"));
        }
    }
    None
}

/// Of what a view's `_meta.ui` asks for, what its connector's `[view]`
/// allows, and what it asked for that is left out.
pub fn allowed(ceiling: Option<&ViewDomains>, meta: &Value) -> (Allowed, Vec<String>) {
    let empty = ViewDomains::default();
    let ceiling = ceiling.unwrap_or(&empty);
    let mut dropped = vec![];
    let mut pick = |key: &str, of: &[String], schemes: &[&str]| -> Vec<String> {
        let asked = meta["csp"][key].as_array().into_iter().flatten().filter_map(Value::as_str).map(normal);
        let mut kept: Vec<String> = vec![];
        for s in asked {
            let ok = parse(&s, schemes).is_some_and(|src| of.iter().filter_map(|c| parse(c, schemes)).any(|c| covers(&c, &src)));
            match ok && kept.len() < MAX_VIEW_SOURCES {
                true if !kept.contains(&s) => kept.push(s),
                true => {}
                false => dropped.push(s),
            }
        }
        kept
    };
    let a = Allowed {
        resource: pick("resourceDomains", &ceiling.resource, RESOURCE_SCHEMES),
        connect: pick("connectDomains", &ceiling.connect, CONNECT_SCHEMES),
        frame: pick("frameDomains", &ceiling.frame, RESOURCE_SCHEMES),
    };
    (a, dropped)
}

/// The view's frame's content security policy: scripts and styles written
/// in the page, and from its allowed resource addresses; nothing else.
pub fn policy(a: &Allowed) -> String {
    let with = |base: &str, extra: &[String]| [base.to_string()].into_iter().chain(extra.iter().cloned()).collect::<Vec<_>>().join(" ");
    let or_none = |v: &[String]| if v.is_empty() { "'none'".to_string() } else { v.join(" ") };
    format!(
        "default-src 'none'; script-src {}; style-src {}; img-src {}; font-src {}; media-src {}; connect-src {}; frame-src {}; object-src 'none'; base-uri 'none'; form-action 'none'",
        with("'unsafe-inline'", &a.resource),
        with("'unsafe-inline'", &a.resource),
        with("data: blob:", &a.resource),
        with("data:", &a.resource),
        with("data: blob:", &a.resource),
        or_none(&a.connect),
        or_none(&a.frame),
    )
}

/// The value of attribute `name` in a lowercased tag, quoted or not.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}="))? + name.len() + 2;
    let rest = &tag[at..];
    match rest.chars().next()? {
        q @ ('"' | '\'') => rest[1..].split(q).next(),
        _ => rest.split(|c: char| c.is_whitespace() || c == '>').next(),
    }
}

/// Whether a view draws in its frame: every script and stylesheet it loads
/// from elsewhere comes from an address its policy allows. One loaded from
/// a relative address, or from one the policy does not allow, draws
/// nothing there, so it is not offered.
pub fn drawable(html: &str, resource: &[String]) -> bool {
    let lower = html.to_ascii_lowercase();
    let tags = |name: &'static str| lower.match_indices(name).filter_map(|(i, _)| lower[i..].find('>').map(|end| &lower[i..i + end])).collect::<Vec<_>>();
    let scripts = tags("<script").into_iter().filter_map(|t| attr(t, "src"));
    let styles = tags("<link").into_iter().filter(|t| t.contains("stylesheet") || t.contains("modulepreload") || t.contains("as=\"script\"")).filter_map(|t| attr(t, "href"));
    let allowed: Vec<Source> = resource.iter().filter_map(|r| parse(r, RESOURCE_SCHEMES)).collect();
    let loads_ok = |u: &str| -> bool {
        let Ok(url) = url::Url::parse(u) else { return false };
        let origin = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
        url.port().is_none() && parse(&origin, RESOURCE_SCHEMES).is_some_and(|src| allowed.iter().any(|c| covers(c, &src)))
    };
    // An @import is drawn only where some outside address is allowed at all.
    scripts.chain(styles).all(loads_ok) && !(allowed.is_empty() && lower.contains("@import"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CANVA: &str = r#"<head><link href="https://static.canva.com/web/a.css" rel="stylesheet"><link href="https://static.canva.com/web/b.js" rel="preload" as="script"></head><body><div id="root"></div><script crossorigin="anonymous" src="https://static.canva.com/web/c.js" defer></script></body>"#;

    fn domains(resource: &[&str], connect: &[&str]) -> ViewDomains {
        ViewDomains { resource: resource.iter().map(|s| s.to_string()).collect(), connect: connect.iter().map(|s| s.to_string()).collect(), frame: vec![] }
    }

    /// A view written whole in its page is drawn under any policy; one that
    /// loads its scripts or styles from elsewhere is drawn only where its
    /// policy allows that address (Canva's, from static.canva.com).
    #[test]
    fn a_view_is_drawn_where_its_policy_allows_what_it_loads() {
        assert!(drawable("<html><style>p{}</style><script>window.parent.postMessage({}, '*')</script><p>hi</p></html>", &[]));
        assert!(!drawable(CANVA, &[]));
        assert!(drawable(CANVA, &["https://static.canva.com".into()]));
        assert!(drawable(CANVA, &["https://*.canva.com".into()]));
        assert!(!drawable(CANVA, &["https://*.canva.example".into()]));
        assert!(!drawable("<script SRC='app.js'></script>", &["https://*.canva.com".into()]), "a relative address draws nothing");
        assert!(!drawable("<script src=https://static.canva.com:8443/a.js></script>", &["https://*.canva.com".into()]), "a port is no allowed address");
        assert!(!drawable("<style>@import url(https://x.example/a.css)</style>", &[]));
    }

    /// The app asks; the manifest decides. What Canva's manifest does not
    /// list is left out, and a view with no manifest is allowed nothing.
    #[test]
    fn a_view_is_allowed_only_what_its_manifest_lists() {
        let meta = json!({ "csp": {
            "resourceDomains": ["https://static.canva.com", "https://cdn.evil.example", "STATIC.CANVA.COM/"],
            "connectDomains": ["https://api.canva.com", "wss://live.canva.com", "http://api.canva.com", "*"],
            "frameDomains": ["https://www.canva.com"],
        }});
        let ceiling = domains(&["https://*.canva.com"], &["https://*.canva.com", "wss://*.canva.com"]);
        let (a, dropped) = allowed(Some(&ceiling), &meta);
        assert_eq!(a.resource, vec!["https://static.canva.com"]);
        assert_eq!(a.connect, vec!["https://api.canva.com", "wss://live.canva.com"]);
        assert!(a.frame.is_empty(), "frames are allowed only where the manifest lists them");
        assert_eq!(dropped, vec!["https://cdn.evil.example", "http://api.canva.com", "https://*", "https://www.canva.com"]);
        let (none, _) = allowed(None, &meta);
        assert_eq!(none, Allowed::default());
    }

    /// A wildcard covers what is under its domain, never the domain's
    /// neighbours or one that merely ends with its name.
    #[test]
    fn a_wildcard_covers_only_what_is_under_its_domain() {
        let c = parse("https://*.canva.com", RESOURCE_SCHEMES).unwrap();
        let under = |s: &str| covers(&c, &parse(s, RESOURCE_SCHEMES).unwrap());
        assert!(under("https://static.canva.com") && under("https://a.b.canva.com") && under("https://*.static.canva.com"));
        assert!(!under("https://canva.com") && !under("https://evilcanva.com") && !under("https://canva.com.evil.example"));
        let exact = parse("https://static.canva.com", RESOURCE_SCHEMES).unwrap();
        assert!(!covers(&exact, &parse("https://*.static.canva.com", RESOURCE_SCHEMES).unwrap()));
    }

    /// Nothing a view names can add a keyword, a directive or a scheme to
    /// its policy: only hosts the manifest lists are written in it.
    #[test]
    fn the_policy_holds_only_listed_hosts() {
        let meta = json!({ "csp": { "resourceDomains": ["https://static.canva.com; script-src *", "'unsafe-eval'", "data:", "https://static.canva.com"] } });
        let (a, _) = allowed(Some(&domains(&["https://*.canva.com"], &[])), &meta);
        let p = policy(&a);
        assert!(p.starts_with("default-src 'none'; script-src 'unsafe-inline' https://static.canva.com; "), "{p}");
        assert!(p.contains("connect-src 'none'") && p.contains("frame-src 'none'") && !p.contains("unsafe-eval") && !p.contains("script-src *"), "{p}");
        assert_eq!(policy(&Allowed::default()).matches("https://").count(), 0);
    }

    #[test]
    fn a_manifests_view_names_only_https_addresses() {
        assert_eq!(fault(&domains(&["https://*.canva.com"], &["wss://*.canva.com"])), None);
        for bad in ["*", "http://x.example", "https://x.example/path", "https://x.example:443", "https://localhost", "https://*", "https://x.example 'unsafe-eval'"] {
            assert!(fault(&domains(&[bad], &[])).is_some(), "{bad}");
        }
        assert!(fault(&domains(&["wss://x.example"], &[])).is_some(), "a resource is fetched over https");
    }
}
