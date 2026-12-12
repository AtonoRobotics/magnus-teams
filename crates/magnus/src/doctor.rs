//! Production preflight diagnostics (`magnus doctor` CLI and `GET /v1/admin/doctor`).
//! Evaluates configuration safety, model tier routing, catalog workflows, sandbox/browser
//! isolation, vault integrity, Postgres/pgvector availability, security posture, and channel
//! readiness without exposing secrets or database passwords.

use crate::admin_app::operations;
use crate::admin_app::security::PURGE_WINDOW_DAYS;
use crate::channels::{email_cc, msteams, slack, telegram, whatsapp};
use crate::config::Config;
use crate::kernel::Kernel;
use crate::vault::Vault;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

const DB_PROBE_TIMEOUT_SECS: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Pass,
    Warn,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckItem {
    pub id: String,
    pub area: String,
    pub severity: Severity,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub version: String,
    pub ready: bool,
    pub pass: usize,
    pub warn: usize,
    pub fail: usize,
    pub checks: Vec<CheckItem>,
}

impl DoctorReport {
    fn from_checks(checks: Vec<CheckItem>) -> Self {
        let mut pass = 0usize;
        let mut warn = 0usize;
        let mut fail = 0usize;
        for c in &checks {
            match c.severity {
                Severity::Pass => pass += 1,
                Severity::Warn => warn += 1,
                Severity::Fail => fail += 1,
            }
        }
        Self { version: crate::update::version().to_string(), ready: fail == 0, pass, warn, fail, checks }
    }
}

fn pass(id: &str, area: &str, summary: impl Into<String>) -> CheckItem {
    CheckItem { id: id.into(), area: area.into(), severity: Severity::Pass, summary: summary.into(), remediation: None }
}

fn warn(id: &str, area: &str, summary: impl Into<String>, fix: impl Into<String>) -> CheckItem {
    CheckItem { id: id.into(), area: area.into(), severity: Severity::Warn, summary: summary.into(), remediation: Some(fix.into()) }
}

fn fail(id: &str, area: &str, summary: impl Into<String>, fix: impl Into<String>) -> CheckItem {
    CheckItem { id: id.into(), area: area.into(), severity: Severity::Fail, summary: summary.into(), remediation: Some(fix.into()) }
}

fn safe_db_target(raw_url: &str) -> String {
    match url::Url::parse(raw_url) {
        Ok(u) => {
            let host = u.host_str().unwrap_or("localhost");
            let db = u.path().trim_start_matches('/');
            if let Some(port) = u.port() {
                format!("{host}:{port}/{db}")
            } else {
                format!("{host}/{db}")
            }
        }
        Err(_) => "configured Postgres URL".into(),
    }
}

pub(crate) fn safe_public_origin(raw: &str) -> String {
    match url::Url::parse(raw) {
        Ok(u) if u.has_host() => {
            let host = u.host_str().unwrap_or_default();
            let host_disp = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() };
            match u.port() {
                Some(port) => format!("{}://{}:{port}", u.scheme(), host_disp),
                None => format!("{}://{}", u.scheme(), host_disp),
            }
        }
        _ => "configured public URL".into(),
    }
}

fn check_static_config(cfg: &Config) -> Vec<CheckItem> {
    let mut out = Vec::new();

    match &cfg.server.public_url {
        Some(u) if u.as_str().starts_with("https://") => {
            out.push(pass("config.public_url", "config", format!("HTTPS public URL configured ({})", safe_public_origin(u.as_str()))));
        }
        Some(_) => {
            out.push(warn("config.public_url", "config", "public_url is not using https://", "Configure an https:// [server] public_url for webhooks and mobile PWA push."));
        }
        None => {
            out.push(warn(
                "config.public_url",
                "config",
                "No [server] public_url configured",
                "Set an https:// [server] public_url to enable OAuth redirects, webhooks, and mobile approvals.",
            ));
        }
    }

    if cfg.web.allow_private_networks {
        out.push(warn(
            "config.network_isolation",
            "security",
            "[web] allow_private_networks is true",
            "Disable [web] allow_private_networks in production to block SSRF to internal addresses.",
        ));
    } else {
        out.push(pass("config.network_isolation", "security", "Private network egress blocked by default"));
    }

    let has_default_adapter = cfg.adapters.iter().any(|a| a.id == cfg.model.adapter);
    if !has_default_adapter {
        out.push(fail(
            "models.routing",
            "models",
            format!("Default adapter {:?} is missing from [[adapters]]", cfg.model.adapter),
            "Configure a matching [[adapters]] entry for [model] adapter or pick a configured adapter.",
        ));
    } else if cfg.model.fast_model().is_some() || cfg.model.nano_model().is_some() {
        out.push(pass("models.routing", "models", format!("Primary model {}/{} and fast/nano tier routing configured", cfg.model.adapter, cfg.model.name)));
    } else {
        out.push(warn(
            "models.routing",
            "models",
            format!("Primary model {}/{} has no fast/nano tier configured", cfg.model.adapter, cfg.model.name),
            "Configure [model] fast and/or nano to offload sub-agents and triage calls.",
        ));
    }

    match crate::routines::load() {
        Ok(list) => {
            let known = crate::workflow::known_tools_for(None);
            let mut wf_count = 0usize;
            let mut bad_wf = None;
            for r in list {
                if let Some(spec) = &r.workflow {
                    wf_count += 1;
                    if let Err(why) = crate::workflow::validate_spec(spec, Some(&known)) {
                        bad_wf = Some((r.id.clone(), why));
                        break;
                    }
                }
            }
            if let Some((rid, why)) = bad_wf {
                out.push(fail(
                    "routines.catalog",
                    "workflows",
                    format!("Catalog routine {rid} failed workflow validation: {why}"),
                    "Fix or remove the invalid catalog routine workflow definition.",
                ));
            } else {
                out.push(pass("routines.catalog", "workflows", format!("Loaded {} catalog routines ({wf_count} compiled workflows validated)", list.len())));
            }
        }
        Err(why) => {
            out.push(fail("routines.catalog", "workflows", format!("Catalog routines failed to load: {why}"), "Fix malformed catalog/routines/*.toml definitions."));
        }
    }

    if let Some(browser) = &cfg.browser {
        match crate::browser::check_jail(&browser.bwrap) {
            Ok(()) => out.push(pass("sandbox.browser", "sandbox", "Bubblewrap browser jail starts cleanly")),
            Err(e) => {
                out.push(fail("sandbox.browser", "sandbox", format!("Browser jail unavailable: {e}"), "Install and verify the bubblewrap jail helper (`install-browser-jail.sh`)."))
            }
        }
    } else {
        out.push(pass("sandbox.browser", "sandbox", "Headless browser sandbox not enabled"));
    }

    out
}

async fn check_database(url: &str) -> CheckItem {
    let target = safe_db_target(url);
    let res = tokio::time::timeout(DB_PROBE_TIMEOUT_SECS, async {
        let client = crate::log::connect(url).await?;
        let _: i32 = client.query_one("SELECT 1", &[]).await?.get(0);
        let pgvector: bool = client.query_one("SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'vector')", &[]).await?.get(0);
        Ok::<bool, anyhow::Error>(pgvector)
    })
    .await;

    match res {
        Ok(Ok(true)) => pass("database.event_log", "database", format!("Postgres ({target}) reachable with pgvector extension active")),
        Ok(Ok(false)) => warn(
            "database.event_log",
            "database",
            format!("Postgres ({target}) reachable without pgvector extension"),
            "Enable `CREATE EXTENSION vector` in Postgres for HNSW semantic retrieval.",
        ),
        Ok(Err(_)) => {
            fail("database.event_log", "database", format!("Cannot connect to Postgres ({target})"), "Verify Postgres is running and [database] url credentials permit connection.")
        }
        Err(_) => fail("database.event_log", "database", format!("Timed out connecting to Postgres ({target})"), "Verify Postgres network reachability and service health."),
    }
}

fn check_vault(vault: &Vault) -> CheckItem {
    if vault.is_sealed() {
        return fail("vault.readable", "security", "Vault is sealed (kill switch engaged)", "Release the server kill switch once incident review is complete.");
    }
    match vault.raw() {
        Ok((key, secrets)) => match crate::vault::check(&key, &secrets) {
            Ok(()) => match vault.names() {
                Ok(names) => pass("vault.readable", "security", format!("Vault unlocked and verified ({} entries)", names.len())),
                Err(_) => fail("vault.readable", "security", "Vault index could not be enumerated", "Inspect vault file permissions in state_dir/vault."),
            },
            Err(_) => fail("vault.readable", "security", "Vault integrity decryption failed", "Restore state_dir/vault from a verified backup."),
        },
        Err(_) => fail("vault.readable", "security", "Vault key or store could not be read", "Check permissions and presence of state_dir/vault."),
    }
}

fn vault_has(vault: &Vault, key: &str) -> bool {
    vault.get(key).ok().flatten().is_some_and(|s| !s.expose().trim().is_empty())
}

fn check_channels(cfg: &Config, vault: &Vault, slack_installed: Option<bool>) -> Vec<CheckItem> {
    let mut out = Vec::new();

    if cfg.telegram.as_ref().is_some_and(|t| t.enabled) {
        if vault_has(vault, telegram::TOKEN_SECRET) {
            out.push(pass("channel.telegram", "channels", "Telegram bot token present in vault"));
        } else {
            out.push(fail("channel.telegram", "channels", "Telegram enabled but bot token missing from vault", format!("Store vault secret {:?}", telegram::TOKEN_SECRET)));
        }
    }

    if let Some(sl) = cfg.slack_bot.as_ref().filter(|s| s.enabled) {
        let req_secret = if sl.socket_mode { slack::APP_TOKEN } else { slack::SIGNING_SECRET };
        if !vault_has(vault, req_secret) {
            out.push(fail("channel.slack", "channels", format!("Slack enabled but secret {req_secret:?} missing from vault"), format!("Store vault secret {req_secret:?}")));
        } else if slack_installed == Some(false) {
            out.push(warn(
                "channel.slack",
                "channels",
                "Slack credentials present but no workspace is installed yet",
                "Complete Add to Slack or connect a workspace bot token in Admin.",
            ));
        } else {
            out.push(pass("channel.slack", "channels", "Slack channel secrets configured"));
        }
    }

    if let Some(ec) = cfg.email_cc.as_ref().filter(|e| e.enabled) {
        let has_secret = vault_has(vault, email_cc::WEBHOOK_SECRET);
        let has_transport = ec.relay_url.is_some() || cfg.mail.is_some();
        if !has_secret || !has_transport {
            let why = if !has_secret { "gateway HMAC secret missing from vault" } else { "neither relay_url nor [mail] SMTP transport is configured" };
            out.push(fail(
                "channel.email_cc",
                "channels",
                format!("Email-CC enabled but {why}"),
                format!("Configure {:?} in vault and [mail] or [email_cc] relay_url.", email_cc::WEBHOOK_SECRET),
            ));
        } else {
            out.push(pass("channel.email_cc", "channels", "Email-CC HMAC secret and reply transport configured"));
        }
        if !ec.require_dmarc || ec.allowed_domains.is_empty() {
            out.push(warn(
                "channel.email_cc.policy",
                "channels",
                "Email-CC strict sender policy weakened (require_dmarc=false or allowed_domains empty)",
                "Enable [email_cc] require_dmarc = true and restrict allowed_domains to trusted sender domains.",
            ));
        } else {
            out.push(pass("channel.email_cc.policy", "channels", "Email-CC enforces DMARC alignment and sender domain allowlist"));
        }
    }

    if let Some(ms) = cfg.msteams.as_ref().filter(|m| m.enabled) {
        if vault_has(vault, msteams::APP_SECRET) {
            out.push(pass("channel.msteams", "channels", "Microsoft Teams app secret present in vault"));
        } else {
            out.push(fail("channel.msteams", "channels", "Microsoft Teams enabled but app secret missing from vault", format!("Store vault secret {:?}", msteams::APP_SECRET)));
        }
        if ms.tenant_id.as_deref().map(str::trim).is_none_or(str::is_empty) {
            out.push(warn("channel.msteams.tenant", "channels", "Microsoft Teams tenant_id is unset", "Pin [msteams] tenant_id to restrict Bot Framework tokens to your tenant."));
        } else {
            out.push(pass("channel.msteams.tenant", "channels", "Microsoft Teams tenant_id pinned"));
        }
    }

    if cfg.whatsapp.as_ref().is_some_and(|w| w.enabled) {
        let missing: Vec<&str> = [whatsapp::ACCESS_TOKEN_SECRET, whatsapp::APP_SECRET, whatsapp::VERIFY_TOKEN_SECRET].into_iter().filter(|name| !vault_has(vault, name)).collect();
        if missing.is_empty() {
            out.push(pass("channel.whatsapp", "channels", "WhatsApp Cloud API access, app, and verify secrets configured"));
        } else {
            out.push(fail(
                "channel.whatsapp",
                "channels",
                format!("WhatsApp enabled but vault secret(s) missing: {}", missing.join(", ")),
                "Store the required WhatsApp secrets in vault.",
            ));
        }
    }

    out
}

/// Run all production preflight checks against a live booted `Kernel`.
pub async fn run_live(k: &Arc<Kernel>) -> DoctorReport {
    let mut checks = check_static_config(&k.cfg);
    checks.push(check_vault(&k.vault));
    checks.push(check_database(&k.cfg.database.url).await);

    let (trash_days, backup_days) = (k.trash_keep_days(), k.backup_keep_days());
    let last_backup = k.read(|s| s.server_ops.last_backup().cloned());
    if trash_days > PURGE_WINDOW_DAYS || backup_days > PURGE_WINDOW_DAYS {
        checks.push(fail(
            "security.retention",
            "security",
            format!("Retention window exceeds GDPR purge ceiling ({PURGE_WINDOW_DAYS}d)"),
            "Lower trash/backup retention days to at most 30 days in Admin Security.",
        ));
    } else {
        match last_backup {
            Some((file, false, _, _)) => checks.push(fail(
                "security.retention",
                "security",
                format!("Latest backup ({file}) restore check failed"),
                "Verify backup key and inspect Admin Operations backups.",
            )),
            Some((file, true, _, _)) => {
                checks.push(pass("security.retention", "security", format!("Retention <= {PURGE_WINDOW_DAYS}d and latest backup ({file}) verified restorable")))
            }
            None => checks.push(warn(
                "security.retention",
                "security",
                format!("Retention <= {PURGE_WINDOW_DAYS}d; no backup restore check recorded yet"),
                "Run a manual backup check in Admin Operations.",
            )),
        }
    }

    let oidc_on = k.oidc.get().is_some();
    match k.accounts.policy().await {
        Ok(p) if oidc_on || (p.code_required && p.lockout_enabled) => {
            checks.push(pass("security.identity", "security", if oidc_on { "Identity provider (OIDC) active" } else { "Mandatory 2FA and account lockout active" }));
        }
        Ok(_) => {
            checks.push(warn(
                "security.identity",
                "security",
                "Neither OIDC nor mandatory two-factor + lockout is active",
                "Enable OIDC or require authenticator codes + lockout in Admin Security.",
            ));
        }
        Err(_) => {
            checks.push(fail("security.identity", "security", "Could not read account sign-in policy", "Check Postgres account tables via `magnus migrate`."));
        }
    }

    if k.cfg.computer.is_some() {
        let cap = operations::capacity(k).await;
        if cap["answers"] == true && cap["service"]["behind"] != true {
            checks.push(pass("sandbox.computer", "sandbox", "Computer VM service healthy and matching server release"));
        } else if cap["answers"] == true {
            checks.push(warn("sandbox.computer", "sandbox", "Computer VM service version lags behind server", "Update `magnus-computerd` to match server version."));
        } else {
            checks.push(fail("sandbox.computer", "sandbox", "Computer VM service is not answering", "Verify `magnus-computerd` socket and service status."));
        }
    } else {
        checks.push(pass("sandbox.computer", "sandbox", "Computer VM service not enabled"));
    }

    let slack_installed = Some(!k.read(|s| s.channels.installs(slack::CHANNEL)).is_empty());
    checks.extend(check_channels(&k.cfg, &k.vault, slack_installed));

    match crate::web_push::vapid_keypair(k) {
        Ok(_) if k.cfg.server.public_url.is_none() => {
            checks.push(warn(
                "web_push.vapid",
                "channels",
                "Web Push VAPID keypair ready; HTTPS public_url absent",
                "Set HTTPS [server] public_url so mobile PWAs can subscribe to Web Push.",
            ));
        }
        Ok(_) => checks.push(pass("web_push.vapid", "channels", "Web Push ES256 VAPID keypair active")),
        Err(_) => checks.push(fail("web_push.vapid", "channels", "Web Push VAPID keypair could not be read or initialized", "Ensure vault is unlocked and writable.")),
    }

    DoctorReport::from_checks(checks)
}

/// Run preflight diagnostics offline from a parsed configuration (`magnus doctor`).
pub async fn run_cli(cfg: &Config) -> DoctorReport {
    let mut checks = check_static_config(cfg);

    match Vault::open(&cfg.server.state_dir) {
        Ok(vault) => {
            checks.push(check_vault(&vault));
            let db_item = check_database(&cfg.database.url).await;
            let db_ok = db_item.severity != Severity::Fail;
            checks.push(db_item);

            if cfg.trash.keep_days > PURGE_WINDOW_DAYS || cfg.backup.keep_days > PURGE_WINDOW_DAYS {
                checks.push(fail("security.retention", "security", format!("Configured retention exceeds {PURGE_WINDOW_DAYS} days"), "Lower [trash]/[backup] keep_days <= 30."));
            } else {
                checks.push(pass("security.retention", "security", format!("Configured retention within {PURGE_WINDOW_DAYS}d window")));
            }

            if cfg.sign_in.oidc.is_some() {
                checks.push(pass("security.identity", "security", "OIDC identity provider configured"));
            } else if db_ok {
                match crate::accounts::Accounts::open(&cfg.database.url, cfg.sign_in.clone()).await {
                    Ok(acc) => match acc.policy().await {
                        Ok(p) if p.code_required && p.lockout_enabled => checks.push(pass("security.identity", "security", "Mandatory 2FA and account lockout active")),
                        _ => checks.push(warn(
                            "security.identity",
                            "security",
                            "Neither OIDC nor mandatory two-factor + lockout is active",
                            "Configure OIDC or enforce 2FA + lockout.",
                        )),
                    },
                    Err(_) => checks.push(warn("security.identity", "security", "Unable to inspect sign-in policy table", "Run `magnus migrate` before serving.")),
                }
            } else {
                checks.push(warn("security.identity", "security", "Database offline; sign-in policy unchecked", "Verify database connectivity."));
            }

            checks.push(pass(
                "sandbox.computer",
                "sandbox",
                if cfg.computer.is_some() { "Computer service configured (liveness verified at serve time)" } else { "Computer service not configured" },
            ));
            checks.extend(check_channels(cfg, &vault, None));

            match vault.get(crate::web_push::VAPID_SECRET) {
                Ok(Some(sec)) => {
                    let parsed = hex::decode(sec.expose().trim()).ok().and_then(|b| crate::web_push::crypto::VapidKeyPair::from_pkcs8(&b).ok());
                    if parsed.is_some() {
                        checks.push(pass("web_push.vapid", "channels", "Stored Web Push VAPID keypair valid"));
                    } else {
                        checks.push(fail(
                            "web_push.vapid",
                            "channels",
                            "Stored Web Push VAPID keypair is corrupt",
                            format!("Purge and regenerate vault entry {:?}", crate::web_push::VAPID_SECRET),
                        ));
                    }
                }
                Ok(None) if cfg.server.public_url.is_none() => {
                    checks.push(warn(
                        "web_push.vapid",
                        "channels",
                        "VAPID keypair initializes on first boot; public_url absent",
                        "Set HTTPS [server] public_url for PWA Web Push.",
                    ));
                }
                Ok(None) => checks.push(pass("web_push.vapid", "channels", "VAPID keypair will be generated on server start")),
                Err(_) => checks.push(fail("web_push.vapid", "channels", "Failed reading Web Push VAPID vault entry", "Verify vault integrity.")),
            }
        }
        Err(_) => {
            checks.push(fail("vault.readable", "security", "Vault could not be opened", "Check state_dir/vault permissions and ownership."));
            checks.push(check_database(&cfg.database.url).await);
        }
    }

    DoctorReport::from_checks(checks)
}
