//! Ed25519 Signed Compliance Evidence Pack & Hash-Chained SIEM NDJSON Export.
//! Produces tamper-evident compliance attestations and deterministic SHA-256
//! hash-chained audit streams without exposing private user content or secrets.

use super::mount::{audited, Audit};
use super::people::refuse;
use super::security::PURGE_WINDOW_DAYS;
use super::Admin;
use crate::kernel::Kernel;
use anyhow::{anyhow, ensure, Context, Result};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::{DateTime, Utc};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

pub const COMPLIANCE_KEY_SECRET: &str = "compliance_signing_key_pkcs8";
pub const BUNDLE_SCHEMA_VERSION: &str = "magnus.compliance.v1";
pub const GENESIS_HASH_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";
pub const MAX_AUDIT_CHAIN_ENTRIES: usize = 10_000;

#[derive(Clone, Debug, Deserialize, Default)]
pub struct AuditFilter {
    #[serde(default)]
    pub actor: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub until: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChainedAuditEntry {
    pub seq: i64,
    pub at: String,
    pub admin: String,
    pub name: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_sha256: Option<String>,
    pub prev_hash: String,
    pub entry_hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditChain {
    pub genesis_hash: String,
    pub head_hash: String,
    pub entry_count: usize,
    pub truncated: bool,
    pub entries: Vec<ChainedAuditEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BundlePeriod {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlsPosture {
    pub oidc_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oidc_issuer: Option<String>,
    pub code_required: bool,
    pub lockout_enabled: bool,
    pub idle_minutes: i64,
    pub max_hours: i64,
    pub trash_keep_days: u32,
    pub backup_keep_days: u32,
    pub purge_window_days: u32,
    pub kill_switch_engaged: bool,
    pub active_workspace_rules: usize,
    pub auto_review_acts: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_backup_restored: Option<bool>,
    pub channels: BTreeMap<String, bool>,
    pub web_push_zero_pii_devices: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GovernanceMetrics {
    pub policy_layer_hashes: BTreeMap<String, String>,
    pub boundary_allowed: usize,
    pub boundary_asked: usize,
    pub boundary_denied: usize,
    pub open_developer_access_sessions: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErasureProofs {
    pub total_erasures: usize,
    pub pending_backup_scrubs: usize,
    pub removal_seqs: Vec<(i64, bool)>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompliancePayload {
    pub schema_version: String,
    pub generated_at: String,
    pub server_version: String,
    pub period: BundlePeriod,
    pub controls_posture: ControlsPosture,
    pub governance_metrics: GovernanceMetrics,
    pub erasure_proofs: ErasureProofs,
    pub audit_chain: AuditChain,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BundleSignature {
    pub algorithm: String,
    pub public_key_b64: String,
    pub payload_sha256: String,
    pub signature_b64: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComplianceBundle {
    pub payload: CompliancePayload,
    pub signature: BundleSignature,
}

pub(super) fn routes() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/admin/compliance/public-key", get(public_key)).route("/v1/admin/compliance/bundle", get(bundle)).route("/v1/admin/audit/ndjson", get(audit_ndjson))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

type TimeBounds = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

fn entry_hash(entry: &ChainedAuditEntry) -> String {
    let preimage = json!({
        "prev_hash": entry.prev_hash,
        "seq": entry.seq,
        "at": entry.at,
        "admin": entry.admin,
        "name": entry.name,
        "action": entry.action,
        "target": entry.target,
        "source": entry.source,
        "after_sha256": entry.after_sha256,
    });
    sha256_hex(crate::boundary::canonical(&preimage).as_bytes())
}

/// Read or lazily generate the server's Ed25519 compliance attestation signing keypair in `Vault`.
pub fn signing_keypair(k: &Kernel) -> Result<Ed25519KeyPair> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sec) = k.vault.get(COMPLIANCE_KEY_SECRET)? {
        let bytes = hex::decode(sec.expose().trim()).context("decode stored compliance Ed25519 key")?;
        return Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| anyhow!("invalid stored Ed25519 compliance key"));
    }
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| anyhow!("failed generating Ed25519 compliance keypair"))?;
    k.vault.put(COMPLIANCE_KEY_SECRET, &hex::encode(doc.as_ref()))?;
    Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| anyhow!("failed parsing generated Ed25519 compliance keypair"))
}

fn parse_bounds(filter: &AuditFilter) -> Result<TimeBounds, String> {
    let parse_one = |label: &str, raw: Option<&str>| -> Result<Option<DateTime<Utc>>, String> {
        let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        DateTime::parse_from_rfc3339(text).map(|dt| Some(dt.with_timezone(&Utc))).map_err(|_| format!("{label} must be an RFC 3339 timestamp"))
    };
    Ok((parse_one("since", filter.since.as_deref())?, parse_one("until", filter.until.as_deref())?))
}

/// Construct a deterministic SHA-256 hash chain over filtered chronological audit entries.
pub fn build_audit_chain(k: &Kernel, filter: &AuditFilter, since: Option<DateTime<Utc>>, until: Option<DateTime<Utc>>) -> AuditChain {
    let has = |v: &Value, field: &str, want: Option<&String>| {
        let Some(needle) = want.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            return true;
        };
        v[field].as_str().is_some_and(|x| x.to_lowercase().contains(&needle.to_lowercase()))
    };

    let matched: Vec<(i64, DateTime<Utc>, Value)> = k.read(|s| {
        s.org
            .audit()
            .iter()
            .filter(|(_, at, _)| since.is_none_or(|t| *at >= t) && until.is_none_or(|t| *at <= t))
            .filter(|(_, _, v)| {
                (has(v, "admin", filter.actor.as_ref()) || has(v, "name", filter.actor.as_ref()))
                    && has(v, "action", filter.action.as_ref())
                    && has(v, "target", filter.target.as_ref())
            })
            .cloned()
            .collect()
    });

    let total = matched.len();
    let truncated = total > MAX_AUDIT_CHAIN_ENTRIES;
    let skip = total.saturating_sub(MAX_AUDIT_CHAIN_ENTRIES);

    let mut entries = Vec::with_capacity(total.saturating_sub(skip));
    let mut prev_hash = GENESIS_HASH_HEX.to_string();
    for (seq, at, v) in matched.into_iter().skip(skip) {
        let at_str = at.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
        let admin = v["admin"].as_str().unwrap_or_default().to_string();
        let name = v["name"].as_str().unwrap_or_default().to_string();
        let action = v["action"].as_str().unwrap_or_default().to_string();
        let target = v["target"].as_str().filter(|s| !s.is_empty()).map(String::from);
        let source = v["source"].as_str().filter(|s| !s.is_empty()).map(String::from);
        let after_sha256 = v.get("after").filter(|x| !x.is_null()).map(|a| sha256_hex(crate::boundary::canonical(a).as_bytes()));
        let mut entry = ChainedAuditEntry { seq, at: at_str, admin, name, action, target, source, after_sha256, prev_hash, entry_hash: String::new() };
        entry.entry_hash = entry_hash(&entry);
        prev_hash = entry.entry_hash.clone();
        entries.push(entry);
    }

    AuditChain { genesis_hash: GENESIS_HASH_HEX.to_string(), head_hash: prev_hash, entry_count: entries.len(), truncated, entries }
}

/// Build and sign a complete tamper-evident compliance bundle using the server's Ed25519 keypair.
pub async fn build_bundle(k: &Kernel, filter: &AuditFilter) -> Result<ComplianceBundle> {
    let (since, until) = parse_bounds(filter).map_err(|why| anyhow!("{why}"))?;
    let sign_policy = k.accounts.policy().await?;
    let now = Utc::now();

    let channels = BTreeMap::from([
        (crate::channels::telegram::CHANNEL.to_string(), crate::channels::telegram::available(k)),
        (crate::channels::slack::CHANNEL.to_string(), crate::channels::slack::available(k)),
        (crate::channels::email_cc::CHANNEL.to_string(), crate::channels::email_cc::available(k)),
        (crate::channels::msteams::CHANNEL.to_string(), crate::channels::msteams::available(k)),
        (crate::channels::whatsapp::CHANNEL.to_string(), crate::channels::whatsapp::available(k)),
    ]);

    let oidc_issuer = k.oidc.get().map(|o| o.issuer().to_string());
    let (trash_keep_days, backup_keep_days) = (k.trash_keep_days(), k.backup_keep_days());
    let auto_review_acts = k.auto_review_acts();

    let (controls_posture, governance_metrics, erasure_proofs) = k.read(|s| {
        let mut policy_layer_hashes = BTreeMap::new();
        for (layer, cedar) in s.org.policies() {
            policy_layer_hashes.insert(layer.clone(), sha256_hex(cedar.as_bytes()));
        }

        let mut boundary_allowed = 0usize;
        let mut boundary_asked = 0usize;
        let mut boundary_denied = 0usize;
        for r in s.runs.values() {
            for d in &r.decisions {
                match d.outcome.as_str() {
                    "allow" | "auto_allow" => boundary_allowed += 1,
                    "ask" | "stage" => boundary_asked += 1,
                    "deny" | "block" => boundary_denied += 1,
                    _ => {}
                }
            }
        }

        let open_developer_access_sessions = s.computers.all().flat_map(|c| c.operators.iter()).filter(|o| !o.ended && o.until > now).count();

        let controls = ControlsPosture {
            oidc_enabled: oidc_issuer.is_some(),
            oidc_issuer: oidc_issuer.clone(),
            code_required: sign_policy.code_required,
            lockout_enabled: sign_policy.lockout_enabled,
            idle_minutes: sign_policy.idle_minutes,
            max_hours: sign_policy.max_hours,
            trash_keep_days,
            backup_keep_days,
            purge_window_days: PURGE_WINDOW_DAYS,
            kill_switch_engaged: s.vault.kill_switch(),
            active_workspace_rules: s.org.admin().rules.len(),
            auto_review_acts,
            latest_backup_restored: s.server_ops.last_backup().map(|b| b.1),
            channels: channels.clone(),
            web_push_zero_pii_devices: s.web_push.active_subscription_count(),
        };
        let governance = GovernanceMetrics { policy_layer_hashes, boundary_allowed, boundary_asked, boundary_denied, open_developer_access_sessions };
        let erasure = ErasureProofs { total_erasures: s.erasures.total_count(), pending_backup_scrubs: s.erasures.pending(), removal_seqs: s.erasures.removal_records() };
        (controls, governance, erasure)
    });

    let audit_chain = build_audit_chain(k, filter, since, until);
    let payload = CompliancePayload {
        schema_version: BUNDLE_SCHEMA_VERSION.to_string(),
        generated_at: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        server_version: crate::update::version().to_string(),
        period: BundlePeriod { since: since.map(|t| t.to_rfc3339()), until: until.map(|t| t.to_rfc3339()) },
        controls_posture,
        governance_metrics,
        erasure_proofs,
        audit_chain,
    };

    let payload_bytes = crate::boundary::canonical(&serde_json::to_value(&payload)?).into_bytes();
    let payload_sha256 = sha256_hex(&payload_bytes);
    let keypair = signing_keypair(k)?;
    let sig = keypair.sign(&payload_bytes);
    let signature =
        BundleSignature { algorithm: "Ed25519".to_string(), public_key_b64: B64.encode(keypair.public_key().as_ref()), payload_sha256, signature_b64: B64.encode(sig.as_ref()) };

    Ok(ComplianceBundle { payload, signature })
}

/// Offline tamper-evident verification of a signed `ComplianceBundle` and its hash chain.
pub fn verify_bundle(bundle: &ComplianceBundle) -> Result<()> {
    ensure!(bundle.payload.schema_version == BUNDLE_SCHEMA_VERSION, "unsupported bundle schema {}", bundle.payload.schema_version);
    ensure!(bundle.signature.algorithm == "Ed25519", "unsupported signature algorithm {}", bundle.signature.algorithm);

    let payload_bytes = crate::boundary::canonical(&serde_json::to_value(&bundle.payload)?).into_bytes();
    let actual_digest = sha256_hex(&payload_bytes);
    ensure!(actual_digest == bundle.signature.payload_sha256, "payload digest mismatch");

    let pk_bytes = B64.decode(&bundle.signature.public_key_b64).context("decode public key")?;
    let sig_bytes = B64.decode(&bundle.signature.signature_b64).context("decode signature")?;
    UnparsedPublicKey::new(&ED25519, &pk_bytes).verify(&payload_bytes, &sig_bytes).map_err(|_| anyhow!("Ed25519 signature verification failed"))?;

    let chain = &bundle.payload.audit_chain;
    ensure!(chain.genesis_hash == GENESIS_HASH_HEX, "invalid genesis hash");
    ensure!(chain.entry_count == chain.entries.len(), "audit chain entry_count mismatch");

    let mut expected_prev = GENESIS_HASH_HEX.to_string();
    for entry in &chain.entries {
        ensure!(entry.prev_hash == expected_prev, "audit chain broken before seq {}", entry.seq);
        let expected_hash = entry_hash(entry);
        ensure!(entry.entry_hash == expected_hash, "audit entry hash mismatch at seq {}", entry.seq);
        expected_prev = entry.entry_hash.clone();
    }
    ensure!(expected_prev == chain.head_hash, "audit chain head_hash mismatch");
    Ok(())
}

async fn public_key(State(k): State<Arc<Kernel>>) -> Response {
    match signing_keypair(&k) {
        Ok(kp) => Json(json!({ "algorithm": "Ed25519", "public_key_b64": B64.encode(kp.public_key().as_ref()) })).into_response(),
        Err(e) => {
            tracing::error!("compliance: {e:#}");
            refuse(StatusCode::SERVICE_UNAVAILABLE, "vault", "compliance signing key unavailable")
        }
    }
}

async fn bundle(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>, Query(filter): Query<AuditFilter>) -> Response {
    if let Err(why) = parse_bounds(&filter) {
        return refuse(StatusCode::BAD_REQUEST, "invalid", &why);
    }
    let audit = Audit { action: "compliance_bundle_exported".into(), target: Some("compliance".into()), before: None, after: Some(json!({ "schema": BUNDLE_SCHEMA_VERSION })) };
    audited(&k, &a, audit, async {
        match build_bundle(&k, &filter).await {
            Ok(bundle) => Json(json!({ "filename": "magnus-compliance-bundle.json", "bundle": bundle })).into_response(),
            Err(e) => {
                tracing::error!("compliance: {e:#}");
                refuse(StatusCode::INTERNAL_SERVER_ERROR, "failed", "could not build compliance bundle")
            }
        }
    })
    .await
}

async fn audit_ndjson(State(k): State<Arc<Kernel>>, Extension(a): Extension<Admin>, Query(filter): Query<AuditFilter>) -> Response {
    let (since, until) = match parse_bounds(&filter) {
        Ok(b) => b,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, "invalid", &why),
    };
    let audit = Audit { action: "audit_ndjson_exported".into(), target: Some("audit".into()), before: None, after: Some(json!({ "format": "ndjson" })) };
    audited(&k, &a, audit, async {
        let chain = build_audit_chain(&k, &filter, since, until);
        let mut ndjson = String::new();
        for entry in &chain.entries {
            if let Ok(line) = serde_json::to_string(entry) {
                ndjson.push_str(&line);
                ndjson.push('\n');
            }
        }
        Json(json!({
            "filename": "magnus-audit.ndjson",
            "count": chain.entry_count,
            "head_hash": chain.head_hash,
            "ndjson": ndjson,
        }))
        .into_response()
    })
    .await
}
