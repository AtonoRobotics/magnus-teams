//! The connector catalog: the manifests of the connectors that ship in
//! Magnus (`catalog/*.toml`), compiled into the server so the release's
//! signature covers them (connectors spec, "Catalog and connector
//! manifests"). A manifest's tool classes count as the organisation owner's
//! classification (owner's ruling 5). Every catalog connector is in every
//! Library, already set up: no one, person or admin, is asked for a client
//! ID, secret or address (connectors spec rev 46, "What the user sees").
//! A connector whose provider needs Alpha Vector's own client signs in
//! through it (`catalog/registrations.toml`); its secret, when it has one,
//! is Alpha Vector's, provisioned to the server until the relay holds it.

use crate::config::{Connector, ToolClass};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const SOURCES: &[&str] = &[
    include_str!("../../../catalog/google.toml"),
    include_str!("../../../catalog/microsoft.toml"),
    include_str!("../../../catalog/sentry.toml"),
    include_str!("../../../catalog/huggingface.toml"),
    include_str!("../../../catalog/gitlab.toml"),
    include_str!("../../../catalog/supabase.toml"),
    include_str!("../../../catalog/cloudflare.toml"),
    include_str!("../../../catalog/slack.toml"),
    include_str!("../../../catalog/github.toml"),
    include_str!("../../../catalog/vercel.toml"),
    include_str!("../../../catalog/asana.toml"),
    include_str!("../../../catalog/linear.toml"),
    include_str!("../../../catalog/notion.toml"),
    include_str!("../../../catalog/shopify.toml"),
    include_str!("../../../catalog/stripe.toml"),
    include_str!("../../../catalog/xero.toml"),
    include_str!("../../../catalog/quickbooks.toml"),
    include_str!("../../../catalog/canva.toml"),
];

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub name: String,
    pub summary: String,
    /// The Library's card and page (connectors spec, Catalog and connector
    /// manifests): who makes it ("by …"), its category chip, what Magnus can
    /// do with it, each scope in plain words, and what it can and cannot do
    /// here. `letters` and `tint` draw its tile until the provider's own mark
    /// is in its listing.
    pub publisher: String,
    pub category: String,
    pub abilities: Vec<String>,
    pub asks: Vec<String>,
    pub can: String,
    pub cannot: String,
    pub letters: String,
    pub tint: String,
    /// `remote` or `brokered`.
    pub kind: String,
    /// Remote: the provider's MCP address. Brokered: the server image's
    /// digest, `sha256:<hex>` (connectors spec, the manifest's fields).
    pub endpoint: String,
    /// Brokered: the provider API hosts its microVM may reach, and the
    /// provider's authorization server people sign in at.
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub issuer: Option<String>,
    /// Brokered, per store: the domain each connection's own store is
    /// under (`myshopify.com`). Its sign-in is at the store, so it names no
    /// issuer, and its microVM reaches that store's host alone.
    #[serde(default)]
    pub store_domain: Option<String>,
    pub audience: String,
    pub label: String,
    /// `dcr` (Magnus registers itself), `preregistered` (Alpha Vector's
    /// own client with `provider`) or `cimd` (this server's client ID
    /// metadata document is the client ID, `connectors::client_metadata`).
    pub registration: String,
    #[serde(default)]
    pub provider: Option<String>,
    /// Exactly the access asked for at sign-in.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Every tool's class.
    #[serde(default)]
    pub tools: BTreeMap<String, String>,
    /// What each tool reaches, where declared (approvals spec, The approval
    /// model): `self` for the person's own account. A tool left out is
    /// unknown, and asks as before.
    #[serde(default)]
    pub reach: BTreeMap<String, String>,
    /// The provider's page where a person removes Magnus's access, named
    /// when Disconnect could not revoke it there.
    #[serde(default)]
    pub remove_access: Option<String>,
    /// Whether the sign-in sends PKCE. On, unless the provider's client
    /// cannot take it (Slack's confidential client: opting in is
    /// irreversible and would make it public).
    #[serde(default = "pkce_on")]
    pub pkce: bool,
    /// A redirect the provider registered exactly. The desktop sends this
    /// at sign-in, and the token exchange repeats it. Absent: the desktop
    /// picks a free loopback port.
    #[serde(default)]
    pub redirect_uri: Option<String>,
    /// Where the server sends the browser on, when `redirect_uri` is the
    /// public https address. The desktop listens here.
    #[serde(default)]
    pub handoff: Option<String>,
    /// The provider sends a sign-in back only to a loopback address, or
    /// to hosts on its own list, though it registers any (Canva). It is
    /// connected from the desktop app alone: a browser is told so rather
    /// than sent to the provider's refusal.
    #[serde(default)]
    pub loopback_only: bool,
    /// Where a tool's action goes, read from what it acts on.
    #[serde(default)]
    pub destinations: BTreeMap<String, crate::gate_reads::Destination>,
    /// How the gate asks whether the person has mailed an address before.
    #[serde(default)]
    pub sent: Option<crate::gate_reads::SentSearch>,
    /// How the world is read back after a tool's action (spec rev 147).
    #[serde(default)]
    pub read_back: BTreeMap<String, crate::read_back::ReadBack>,
    /// What the server finishes after a tool's action: a job waited out,
    /// and what it made shown in the chat (`app_jobs`).
    #[serde(default)]
    pub after: BTreeMap<String, crate::app_jobs::After>,
    /// The outside addresses the app's views may load from, connect to and
    /// frame, at most: of what a view asks for, its frame allows only these
    /// (`ui::view_policy`). None: a view loads nothing from elsewhere.
    #[serde(default)]
    pub view: Option<crate::ui::view_policy::ViewDomains>,
    /// The reads that tell Magnus of something new in the app, polled on
    /// their interval once a person connects it (`watch_reads`).
    #[serde(default)]
    pub watch: Vec<crate::config::Watch>,
}

fn pkce_on() -> bool {
    true
}

pub fn manifests() -> &'static [Manifest] {
    static M: OnceLock<Vec<Manifest>> = OnceLock::new();
    // Compiled in and parsed by a unit test; were one broken, it would be left out rather than the server stop.
    M.get_or_init(|| SOURCES.iter().filter_map(|s| toml::from_str(s).map_err(|e| tracing::error!("a catalog manifest does not parse: {e}")).ok()).collect())
}

/// The Library's category chips, in their order.
pub const CATEGORIES: [&str; 5] = ["email", "files", "code", "work", "design"];

pub fn manifest(id: &str) -> Option<&'static Manifest> {
    manifests().iter().find(|m| m.id == id)
}

/// Alpha Vector's own client with a provider.
#[derive(Deserialize, Clone, Debug)]
pub struct Client {
    /// None for a provider whose client exists only on the servers it was
    /// provisioned to (`release/provision-registrations.sh`): sign-in waits
    /// for that.
    #[serde(default)]
    pub client_id: Option<String>,
    /// `desktop` or `confidential` (a secret at the token exchange), or
    /// `public` (none).
    pub kind: String,
    /// Microsoft: who signs in through the client (`common`: anyone from any
    /// organisation, or with a personal account), which its connectors'
    /// issuer names.
    #[serde(default)]
    pub authority: Option<String>,
    /// The registration a sign-in from a web browser goes through: this
    /// one's own name when its client also lists a server's return address,
    /// another's when the provider wants a separate client for that (Google
    /// a web one beside the desktop one). None: from the desktop app only.
    #[serde(default)]
    pub web: Option<String>,
    /// The servers' return addresses (`<public_url>/connected`) this client
    /// lists with its provider. A server whose own is not here sends a
    /// browser to the desktop app instead of to a provider that refuses it.
    #[serde(default)]
    pub returns: Vec<String>,
}

impl Client {
    pub fn needs_secret(&self) -> bool {
        self.kind != "public"
    }
}

/// Alpha Vector's client with `provider`, if it has one.
pub fn client(provider: &str) -> Option<&'static Client> {
    static C: OnceLock<BTreeMap<String, Client>> = OnceLock::new();
    // Compiled in and parsed by a unit test; were it broken, no provider would have a client rather than the server stop.
    C.get_or_init(|| {
        toml::from_str(include_str!("../../../catalog/registrations.toml")).unwrap_or_else(|e| {
            tracing::error!("the catalog's registrations do not parse: {e}");
            BTreeMap::new()
        })
    })
    .get(provider)
}

/// The vault name of Alpha Vector's provisioned secret for a provider.
pub fn registration_name(provider: &str) -> String {
    format!("registration_{provider}")
}

/// A manifest as one of the organisation's apps. Its client ID is read
/// from the registration at sign-in, never kept here.
pub fn connector(m: &Manifest) -> Connector {
    Connector {
        owner: None,
        filter_login_codes: false,
        keep_login_codes: false,
        name: m.id.clone(),
        transport: if m.kind == "brokered" { crate::transport::BROKERED.into() } else { crate::transport::MCP_HTTP.into() },
        url: m.endpoint.clone(),
        credential: Some(crate::connectors::credential_name(&m.id)),
        audience: m.audience.clone(),
        label: m.label.clone(),
        access_groups: vec![],
        blocked_groups: vec![],
        idempotency: "none".into(),
        tools: m.tools.iter().map(|(t, risk)| (t.clone(), ToolClass { risk: risk.clone(), label: None, reach: m.reach.get(t).cloned() })).collect(),
        auth: Some(crate::connectors::OAUTH.into()),
        client_id: None,
        system_of_record: false,
        scopes: m.scopes.clone(),
        registration: m.provider.clone().filter(|_| m.registration == "preregistered"),
        cimd: m.registration == "cimd",
        title: Some(m.name.clone()),
        summary: Some(m.summary.clone()),
        catalog: true,
        hosts: m.hosts.clone(),
        issuer: m.issuer.clone(),
        store_domain: m.store_domain.clone(),
        pkce: m.pkce,
        redirect_uri: m.redirect_uri.clone(),
        handoff: m.handoff.clone(),
        destinations: m.destinations.clone(),
        sent: m.sent.clone(),
        read_back: m.read_back.clone(),
        after: m.after.clone(),
        watch: m.watch.clone(),
    }
}

/// What is wrong with a manifest's kind and where it points, if anything:
/// a remote one names its MCP address and nothing a brokered one does; a
/// brokered one names its image by digest, the hosts it may reach and
/// where people sign in, or, per store, the domain its stores are under
/// (each store is its own sign-in, and its own one host).
pub fn kind_problem(m: &Manifest) -> Option<String> {
    match m.kind.as_str() {
        "remote" if !m.endpoint.starts_with("https://") => Some(format!("{}: a remote connector's endpoint is its https address", m.id)),
        "remote" if !m.hosts.is_empty() || m.issuer.is_some() || m.store_domain.is_some() => {
            Some(format!("{}: a remote connector names no hosts, issuer or store domain: its server says where to sign in", m.id))
        }
        "remote" => None,
        "brokered" => {
            if let Err(e) = crate::brokered::digest(&m.endpoint) {
                return Some(format!("{}: {e}", m.id));
            }
            if m.hosts.iter().any(|h| h.is_empty() || h.contains('/') || h.contains('*')) || (m.hosts.is_empty() && m.store_domain.is_none()) {
                return Some(format!("{}: a brokered connector names each provider host its microVM may reach, exactly", m.id));
            }
            match (&m.store_domain, &m.issuer) {
                (Some(d), _) if !crate::brokered::store_domain_ok(d) => Some(format!("{}: store_domain is a domain, such as myshopify.com", m.id)),
                (Some(_), None) => None,
                (Some(_), Some(_)) => Some(format!("{}: a store's sign-in is at the store: it names no issuer", m.id)),
                (None, Some(i)) if i.starts_with("https://") => None,
                (None, _) => Some(format!("{}: a brokered connector names the https address where people sign in", m.id)),
            }
        }
        k => Some(format!("{}: unknown kind {k}", m.id)),
    }
}

#[cfg(test)]
mod tests {
    /// Every manifest parses, names a known kind, registration, audience,
    /// label and tool class, and a preregistered one names its provider.
    #[test]
    fn every_manifest_is_well_formed() {
        let ms = super::manifests();
        assert!(!ms.is_empty());
        assert_eq!(ms.len(), super::SOURCES.len(), "a manifest does not parse: it was left out");
        let mut ids = std::collections::HashSet::new();
        for m in ms {
            assert!(ids.insert(m.id.clone()), "{} twice", m.id);
            well_formed(m, &["dcr", "preregistered", "cimd"]);
        }
        for p in ["google", "microsoft", "github", "vercel", "slack"] {
            let c = super::client(p).unwrap_or_else(|| panic!("{p}"));
            assert!(c.client_id.as_deref().is_some_and(|i| !i.is_empty()) && ["desktop", "confidential", "public"].contains(&c.kind.as_str()), "{p}: {c:?}");
        }
    }

    /// The apps people are most woken by tell Magnus of something new
    /// without anyone reading them: each polls a watched read, and the
    /// connector made from it carries the watch.
    #[test]
    fn the_main_apps_poll_a_watched_read() {
        for id in ["google", "microsoft", "slack", "github", "shopify", "stripe", "xero", "linear", "notion", "sentry", "gitlab", "canva"] {
            let m = super::manifest(id).unwrap_or_else(|| panic!("{id}"));
            assert!(m.watch.iter().any(|w| w.poll_minutes.is_some()), "{id} polls nothing");
            assert_eq!(super::connector(m).watch, m.watch, "{id}");
        }
    }

    /// Shopify is brokered over each store's own Admin API: the store is
    /// named at sign-in, its microVM reaches that one store, and every write
    /// (`create-draft-order`, `update-order-note`, `add-order-tags`) is
    /// `reversible_write` with `reach = "self"`.
    #[test]
    fn shopify_and_systems_of_record_enforce_brokered_hosts_and_self_scoped_drafts() {
        let m = super::manifest("shopify").unwrap();
        let c = super::connector(m);
        assert_eq!((m.kind.as_str(), c.store_domain.as_deref(), c.registration.as_deref(), c.issuer.as_deref()), ("brokered", Some("myshopify.com"), Some("shopify"), None));
        assert!(c.hosts.is_empty(), "a store's host comes from its sign-in alone");
        assert_eq!(m.scopes, ["read_products", "read_orders", "read_reports", "read_inventory", "write_draft_orders", "write_orders"]);
        for tool in ["get-shop-info", "search_products", "search_collections", "run-analytics-query", "list-draft-orders", "get-draft-order"] {
            assert_eq!(m.tools.get(tool).map(String::as_str), Some("read"), "{tool}");
        }
        for tool in ["create-draft-order", "update-order-note", "add-order-tags"] {
            assert_eq!(m.tools.get(tool).map(String::as_str), Some("reversible_write"), "{tool}");
            assert_eq!(m.reach.get(tool).map(String::as_str), Some("self"), "{tool}");
        }
        assert_eq!(m.label, "private+untrusted");
        let client = super::client("shopify").unwrap();
        assert_eq!((client.client_id.as_deref(), client.needs_secret()), (None, true));

        let google = super::manifest("google").unwrap();
        assert_eq!(google.kind, "brokered");
        for host in [
            "gmail.googleapis.com",
            "www.googleapis.com",
            "docs.googleapis.com",
            "sheets.googleapis.com",
            "slides.googleapis.com",
            "tasks.googleapis.com",
            "forms.googleapis.com",
            "chat.googleapis.com",
        ] {
            assert!(google.hosts.iter().any(|h| h == host), "google missing host {host}");
        }
        let microsoft = super::manifest("microsoft").unwrap();
        assert_eq!(microsoft.kind, "brokered");
        assert_eq!(microsoft.hosts, ["graph.microsoft.com"]);
        for fin in ["stripe", "xero", "quickbooks"] {
            let fm = super::manifest(fin).unwrap();
            assert_eq!(fm.kind, "brokered", "{fin}");
            assert_eq!(fm.reach.get("create_draft_invoice").map(String::as_str), Some("self"), "{fin}");
        }
    }

    /// Asana's V2 server takes only a registered client, and matches its
    /// redirect exactly: Alpha Vector's client, at one fixed loopback
    /// address, with PKCE (Asana requires it for a loopback redirect). Its
    /// client ID is the provisioned one: the catalog names none.
    #[test]
    fn asana_signs_in_through_alpha_vectors_client_at_one_loopback_address() {
        let m = super::manifest("asana").unwrap();
        let c = super::connector(m);
        assert_eq!((c.registration.as_deref(), c.redirect_uri.as_deref(), c.pkce), (Some("asana"), Some("http://127.0.0.1:17322/callback"), true));
        let client = super::client("asana").unwrap();
        assert_eq!((client.client_id.as_deref(), client.needs_secret()), (None, true));
        assert_eq!(m.tools.len(), 44, "every tool the server lists is classed");
        for t in ["delete_task", "add_comment", "update_tasks"] {
            assert_eq!(m.tools[t], "irreversible", "{t}");
        }
    }

    /// What a card tells the person matches rev 140: connecting grants the
    /// app's use, and a write or send asks only when it is outside what was
    /// asked (decisions/2026-11-10-catalog-says-what-asks.md).
    fn promises_only_the_four_asks(m: &super::Manifest) {
        let texts = [&m.summary, &m.can, &m.cannot].into_iter().chain(&m.abilities).chain(&m.asks);
        for t in texts {
            for old in ["with your approval", "when you allow it", "asks you before each", "without asking you first"] {
                let fits = old == "without asking you first" && t.contains("you did not ask for without asking you first");
                assert!(fits || !t.contains(old), "{}: \"{t}\" promises an ask rev 140 removed", m.id);
            }
        }
    }

    fn well_formed(m: &super::Manifest, registrations: &[&str]) {
        promises_only_the_four_asks(m);
        assert!(!m.id.contains("__") && m.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "{}", m.id);
        assert_eq!(super::kind_problem(m), None);
        assert!(registrations.contains(&m.registration.as_str()), "{}", m.id);
        assert_eq!(m.registration == "preregistered", m.provider.is_some(), "{}", m.id);
        // A client ID metadata document names the one redirect, this
        // server's callback, and signs in with no secret, so with PKCE.
        if m.registration == "cimd" {
            assert!(m.redirect_uri.is_none() && m.handoff.is_none() && m.pkce, "{}: a document's sign-in names no redirect of its own", m.id);
        }
        // Where the person removes Magnus when the app cannot end a sign-in itself.
        assert!(m.remove_access.as_deref().is_some_and(|u| u.starts_with("https://")), "{}: no page where the person removes Magnus", m.id);
        assert!(crate::tools::Audience::parse(&m.audience).is_some(), "{}", m.id);
        assert!(crate::tools::Label::parse(&m.label).is_some(), "{}", m.id);
        for (t, risk) in &m.tools {
            assert!(["read", "reversible_write", "irreversible", "financial", "prohibited"].contains(&risk.as_str()), "{}: {t} is {risk}", m.id);
        }
        // A reach is declared only for a tool the manifest classes, and fits its class.
        for (t, reach) in &m.reach {
            let risk = m.tools.get(t).unwrap_or_else(|| panic!("{}: reach for {t}, which it does not class", m.id));
            assert!(crate::tools::reach_fits(reach, risk), "{}: {t} is {risk} and cannot reach {reach:?}", m.id);
        }
        for (t, d) in &m.destinations {
            assert_eq!(d.fault(t, |t| m.tools.get(t).cloned()), None, "{}", m.id);
            assert!(m.tools.contains_key(t), "{}: destinations for {t}, which it does not have", m.id);
        }
        if let Some(s) = &m.sent {
            assert_eq!(s.fault(|t| m.tools.get(t).cloned()), None, "{}", m.id);
        }
        for (t, rb) in &m.read_back {
            assert_eq!(rb.fault(t, |t| m.tools.get(t).cloned()), None, "{}", m.id);
        }
        assert_eq!(crate::read_back::unread_send(&m.tools, &m.read_back), None, "{}", m.id);
        for (t, after) in &m.after {
            assert!(m.tools.contains_key(t), "{}: after {t}, which it does not have", m.id);
            assert_eq!(after.fault(t, |t| m.tools.get(t).cloned()), None, "{}", m.id);
        }
        assert_eq!(crate::watch_reads::fault(&m.id, &m.watch, |t| m.tools.get(t).cloned()), None);
        if let Some(v) = &m.view {
            assert_eq!(crate::ui::view_policy::fault(v), None, "{}", m.id);
            assert_eq!(m.kind, "remote", "{}: only a remote app ships views", m.id);
        }
        assert!(m.watch.iter().all(|w| !w.items.is_empty()), "{}: an app's answer is an object: its items are in it", m.id);
        // What the Library shows: a category chip, abilities, a plain line
        // for every scope asked for, and never a protocol word.
        assert!(super::CATEGORIES.contains(&m.category.as_str()), "{}: category {}", m.id, m.category);
        assert!(!m.publisher.is_empty() && !m.abilities.is_empty() && !m.can.is_empty() && !m.cannot.is_empty(), "{}: its listing is incomplete", m.id);
        assert_eq!(m.asks.len(), m.scopes.len(), "{}: one plain line for each scope asked for", m.id);
        assert!((1..=2).contains(&m.letters.chars().count()) && m.tint.starts_with('#') && m.tint.len() == 7, "{}: its tile", m.id);
        let shown = [&m.summary, &m.can, &m.cannot].into_iter().chain(&m.abilities).chain(&m.asks).map(|s| s.to_lowercase()).collect::<Vec<_>>();
        for word in ["mcp", "oauth", "scope", "token", "api", "port"] {
            assert!(shown.iter().all(|s| !s.split(|c: char| !c.is_alphanumeric()).any(|w| w == word)), "{}: protocol word {word:?} in what the Library shows", m.id);
        }
        // A preregistered connector is set up already: its provider's client is in the catalog.
        if let Some(p) = &m.provider {
            let c = super::client(p).unwrap_or_else(|| panic!("{}: no client for {p} in catalog/registrations.toml", m.id));
            // A Microsoft connector signs in where its client's authority is.
            if let Some(a) = &c.authority {
                assert_eq!(m.issuer.as_deref(), Some(format!("https://login.microsoftonline.com/{a}/v2.0").as_str()), "{}: not its client's authority", m.id);
                // Work and personal accounts both sign in: `organizations`
                // turns personal accounts away, `consumers` work ones.
                assert_eq!(a, "common", "{}: personal or work accounts cannot sign in", m.id);
            }
        }
        match (&m.redirect_uri, &m.handoff) {
            (None, None) => {}
            (Some(u), None) => assert!(crate::oauth::loopback(u).is_ok(), "{}: its redirect is not a loopback address", m.id),
            (Some(u), Some(h)) => {
                assert_eq!(u, crate::connectors::SLACK_OAUTH_CALLBACK_PATH, "{}: the https redirect, a path on the server's public address", m.id);
                assert_eq!(h, crate::connectors::SLACK_HANDOFF, "{}: the handoff", m.id);
            }
            (None, Some(_)) => panic!("{}: a handoff needs the registered redirect", m.id),
        }
    }

    /// A brokered manifest names its image by digest and the hosts it may
    /// reach, and points nowhere else; one that leaves either out, or names
    /// an address, is refused.
    #[test]
    fn a_brokered_manifest_names_its_image_and_hosts() {
        let base = |kind: &str, endpoint: &str, rest: &str| -> super::Manifest {
            toml::from_str(&format!(
                "id = \"x\"\nversion = \"1\"\nname = \"X\"\nsummary = \"s\"\npublisher = \"p\"\ncategory = \"email\"\nabilities = []\nasks = []\ncan = \"c\"\ncannot = \"c\"\nletters = \"X\"\ntint = \"#000000\"\naudience = \"private\"\nlabel = \"private+untrusted\"\nregistration = \"dcr\"\nkind = \"{kind}\"\nendpoint = \"{endpoint}\"\n{rest}"
            ))
            .unwrap()
        };
        let digest = format!("sha256:{}", "ab".repeat(32));
        let ok = base("brokered", &digest, "hosts = [\"gmail.googleapis.com\"]\nissuer = \"https://accounts.google.com\"");
        let store = base("brokered", &digest, "store_domain = \"myshopify.com\"");
        assert_eq!(super::kind_problem(&store), None);
        assert_eq!(super::kind_problem(&ok), None);
        let c = super::connector(&ok);
        assert_eq!((c.transport.as_str(), c.url.as_str(), c.hosts.as_slice()), ("brokered", digest.as_str(), &["gmail.googleapis.com".to_string()][..]));
        for (endpoint, rest) in [
            ("https://gmailmcp.googleapis.com/mcp/v1", "hosts = [\"gmail.googleapis.com\"]\nissuer = \"https://accounts.google.com\""),
            ("sha256:abc", "hosts = [\"gmail.googleapis.com\"]\nissuer = \"https://accounts.google.com\""),
            (digest.as_str(), "issuer = \"https://accounts.google.com\""),
            (digest.as_str(), "hosts = [\"*.googleapis.com\"]\nissuer = \"https://accounts.google.com\""),
            (digest.as_str(), "hosts = [\"gmail.googleapis.com\"]"),
            (digest.as_str(), "store_domain = \"myshopify.com\"\nissuer = \"https://accounts.google.com\""),
            (digest.as_str(), "store_domain = \"*.myshopify.com\""),
            (digest.as_str(), "store_domain = \"com\""),
        ] {
            assert!(super::kind_problem(&base("brokered", endpoint, rest)).is_some(), "{endpoint} {rest}");
        }
        assert!(super::kind_problem(&base("remote", "https://a.example/mcp", "hosts = [\"a.example\"]")).is_some());
    }
}
