//! The separate site connectors' views are drawn on (`[server] view_origin`,
//! `decisions/2026-12-05-views-on-a-site-of-their-own.md`).
//!
//! A view drawn on a site of its own gets a real origin, with storage, and
//! still reaches nothing of Magnus: a different registered domain is a
//! different site, so the browser sends Magnus's session cookie on none of
//! its requests and lets it read no page of Magnus. With `https://*.domain`
//! each connector's views get a host of their own under that domain, so one
//! app's view reaches no other app's storage. Checked when the config is
//! read, so a server never starts with a view site that is its own.
use crate::public_url::PublicUrl;
use serde::{Deserialize, Deserializer};
use sha2::Digest;

/// How many hex digits of a connector's hash name its view host.
const LABEL_HEX_DIGITS: usize = 16;
/// The longest label a host may have (RFC 1035).
const MAX_LABEL_CHARS: usize = 63;

/// `https://views.example` (every view on one host) or
/// `https://*.views.example` (each connector's on a host of its own).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewOrigin {
    wildcard: bool,
    host: String,
}

fn label_ok(l: &str) -> bool {
    !l.is_empty() && l.len() <= MAX_LABEL_CHARS && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A host's site, as near as Magnus tells without the public suffix list:
/// its last two labels. Two hosts under one of those are taken as one site,
/// which at worst refuses a view site that would have been safe.
fn site(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').collect();
    labels[labels.len().saturating_sub(2)..].join(".")
}

impl ViewOrigin {
    pub fn parse(s: &str) -> Result<ViewOrigin, String> {
        let bad = |why: &str| format!("[server] view_origin {s:?} {why}");
        let (wildcard, rest) = match s.strip_prefix("https://*.") {
            Some(r) => (true, format!("https://{r}")),
            None => (false, s.to_string()),
        };
        let u = url::Url::parse(&rest).map_err(|e| bad(&format!("is not an address: {e}")))?;
        if u.scheme() != "https" {
            return Err(bad("must start with https://"));
        }
        let host = u.domain().unwrap_or_default().to_ascii_lowercase();
        let labels: Vec<&str> = host.split('.').collect();
        if labels.len() < 2 || !labels.iter().all(|l| label_ok(l)) || host.ends_with(".local") || host.ends_with(".localhost") {
            return Err(bad("must name a domain on the internet, not an address or a local name"));
        }
        if u.port().is_some() || !matches!(u.path(), "" | "/") || !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() {
            return Err(bad("must be only https:// and a host (or *.domain): no port, path, user, query or fragment"));
        }
        Ok(ViewOrigin { wildcard, host })
    }

    /// Whether this view site can be used with the server at `public`: the
    /// server has an address on the internet, and the view site is not on
    /// the server's own site.
    pub fn check(&self, public: Option<&PublicUrl>) -> Result<(), String> {
        let public = public.ok_or("[server] view_origin needs [server] public_url: views are framed from the server's own address")?;
        let own = url::Url::parse(public.as_str()).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
        if site(&self.host) == site(&own) {
            return Err(format!(
                "[server] view_origin is on the server's own site ({}): a browser sends Magnus's session cookie to the server on a view's requests from there. Use a domain registered apart from it",
                site(&own)
            ));
        }
        Ok(())
    }

    /// The host connector `app`'s views are served on.
    pub fn host_for(&self, app: &str) -> String {
        match self.wildcard {
            true => {
                let hash = hex::encode(sha2::Sha256::digest(app.as_bytes()));
                format!("{}.{}", &hash[..LABEL_HEX_DIGITS], self.host)
            }
            false => self.host.clone(),
        }
    }

    /// Whether a request's `Host` names a view host of this site.
    pub fn serves(&self, host: &str) -> bool {
        let host = host.split(':').next().unwrap_or_default().to_ascii_lowercase();
        match self.wildcard {
            true => host.strip_suffix(&format!(".{}", self.host)).is_some_and(label_ok),
            false => host == self.host,
        }
    }

    /// The view hosts as a content security policy names them.
    pub fn frame_src(&self) -> String {
        match self.wildcard {
            true => format!("https://*.{}", self.host),
            false => format!("https://{}", self.host),
        }
    }
}

impl<'de> Deserialize<'de> for ViewOrigin {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        ViewOrigin::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_and_a_domain_is_taken() {
        assert!(ViewOrigin::parse("https://views.example").is_ok());
        assert!(ViewOrigin::parse("https://*.views.example/").is_ok());
        for bad in [
            "http://views.example",
            "https://views.example/frames",
            "https://views.example:8443",
            "https://localhost",
            "https://192.0.2.1",
            "https://x.local",
            "https://*",
            "views.example",
            "https://u@views.example",
        ] {
            assert!(ViewOrigin::parse(bad).is_err(), "{bad}");
        }
    }

    /// The server's own site would get Magnus's session cookie sent from a
    /// view's page, so it is refused; so is a view site with no server address.
    #[test]
    fn a_view_site_is_never_the_servers_own() {
        let public = PublicUrl::parse("https://magnus.pyrallon.ai").unwrap();
        for same in ["https://views.pyrallon.ai", "https://*.pyrallon.ai", "https://magnus.pyrallon.ai", "https://*.views.pyrallon.ai"] {
            assert!(ViewOrigin::parse(same).unwrap().check(Some(&public)).is_err(), "{same}");
        }
        let apart = ViewOrigin::parse("https://*.magnusviews.example").unwrap();
        assert!(apart.check(Some(&public)).is_ok());
        assert!(apart.check(None).is_err());
    }

    /// Each connector's views get a host of their own, the same each time,
    /// and the site serves exactly its view hosts.
    #[test]
    fn each_connector_has_a_host_of_its_own() {
        let v = ViewOrigin::parse("https://*.magnusviews.example").unwrap();
        let canva = v.host_for("canva");
        assert_eq!(canva, v.host_for("canva"));
        assert_ne!(canva, v.host_for("notion"));
        assert!(canva.ends_with(".magnusviews.example") && canva.len() == LABEL_HEX_DIGITS + ".magnusviews.example".len());
        assert!(v.serves(&canva) && v.serves(&format!("{}:443", canva.to_uppercase())));
        assert!(!v.serves("magnusviews.example") && !v.serves("a.b.magnusviews.example") && !v.serves("evil.example") && !v.serves("magnus.pyrallon.ai"));
        assert_eq!(v.frame_src(), "https://*.magnusviews.example");
        let one = ViewOrigin::parse("https://views.example").unwrap();
        assert_eq!(one.host_for("canva"), "views.example");
        assert!(one.serves("views.example") && !one.serves("a.views.example"));
    }
}
