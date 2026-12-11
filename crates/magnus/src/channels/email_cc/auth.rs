//! Gateway HMAC verification, RFC 5322 email parsing, loop/bounce
//! suppression, and strict fail-closed SPF/DKIM/DMARC sender verification
//! for inbound Email-CC traffic.

use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::{BTreeMap, HashSet};

/// Maximum age accepted for gateway-signed webhook requests, in seconds.
pub const REQUEST_MAX_AGE_SECS: i64 = 5 * 60;
/// Hard cap on inbound webhook JSON body size (10 MiB).
pub const MAX_INBOUND_BODY_BYTES: usize = 10 * 1024 * 1024;
/// Default configured per-message inbound size cap (2 MiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum extracted text length handed to the intake pipeline.
pub const MAX_TEXT_CHARS: usize = 32_000;
/// Maximum number of attachments accepted per inbound email.
pub const MAX_ATTACHMENTS: usize = 10;

/// Parsed verification result from SPF, DKIM, or DMARC checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AuthVerdict {
    Pass,
    Fail,
    SoftFail,
    Neutral,
    #[default]
    None,
    TempError,
    PermError,
}

impl AuthVerdict {
    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pass" => Self::Pass,
            "fail" => Self::Fail,
            "softfail" => Self::SoftFail,
            "neutral" => Self::Neutral,
            "temperror" => Self::TempError,
            "permerror" => Self::PermError,
            _ => Self::None,
        }
    }
}

/// Explicit structured authentication metadata supplied by the mail gateway.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EmailAuth {
    #[serde(default)]
    pub spf: Option<AuthVerdict>,
    #[serde(default)]
    pub dkim: Option<AuthVerdict>,
    #[serde(default)]
    pub dmarc: Option<AuthVerdict>,
    #[serde(default)]
    pub dkim_domain: Option<String>,
}

/// Optional base64-encoded email attachment supplied by the mail gateway.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InboundAttachment {
    pub filename: String,
    #[serde(default)]
    pub media_type: Option<String>,
    pub content_b64: String,
}

/// Normalized inbound email payload posted by a trusted inbound mail gateway.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InboundEmail {
    pub from: String,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub auth: Option<EmailAuth>,
    #[serde(default)]
    pub authentication_results: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub attachments: Vec<InboundAttachment>,
}

/// Verified sender, recipient split, and message metadata after all checks pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedMail {
    pub from: String,
    pub message_id: String,
    pub other_recipients: Vec<String>,
}

/// Failure details returned when an inbound email fails sender verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthReject {
    pub reason: String,
}

impl AuthReject {
    fn new(reason: impl Into<String>) -> Self {
        Self { reason: reason.into() }
    }
}

/// Verify the inbound mail gateway HMAC-SHA256 signature and replay timestamp.
/// Headers: `x-magnus-timestamp` (unix seconds) and `x-magnus-signature: sha256=<hex>`
/// computed over `"{timestamp}." + raw_body`.
pub fn verify_gateway(secret: &str, headers: &HeaderMap, body: &[u8], now: i64) -> Option<&'static str> {
    let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).map(str::trim);
    let Some(ts) = header("x-magnus-timestamp").and_then(|t| t.parse::<i64>().ok()) else {
        return Some("missing or invalid timestamp");
    };
    if (now - ts).abs() > REQUEST_MAX_AGE_SECS {
        return Some("stale timestamp");
    }
    let Some(sig) = header("x-magnus-signature").and_then(|s| s.strip_prefix("sha256=")).and_then(|h| hex::decode(h).ok()) else {
        return Some("missing signature");
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return Some("empty webhook secret");
    };
    mac.update(format!("{ts}.").as_bytes());
    mac.update(body);
    mac.verify_slice(&sig).is_err().then_some("invalid signature")
}

/// Compute `sha256=<hex>` for tests and trusted gateway integrations.
pub fn sign_gateway(secret: &str, ts: i64, body: &[u8]) -> String {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return String::new();
    };
    mac.update(format!("{ts}.").as_bytes());
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Extract a lowercase `local@domain` address from an RFC 5322 mailbox string
/// (for example `"Ada Lovelace <Ada@Corp.Example>"` -> `"ada@corp.example"`).
pub fn extract_addr_spec(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "<>" {
        return None;
    }
    let inner = if let (Some(l), Some(r)) = (trimmed.rfind('<'), trimmed.rfind('>')) {
        if l < r {
            trimmed[l + 1..r].trim()
        } else {
            return None;
        }
    } else {
        trimmed
    };
    if inner.contains(char::is_whitespace) || inner.contains(['<', '>', ',']) {
        return None;
    }
    let (local, domain) = inner.split_once('@')?;
    if local.is_empty() || domain.is_empty() || domain.contains('@') || !domain.contains('.') {
        return None;
    }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return None;
    }
    if !inner.bytes().all(|b| b.is_ascii() && !b.is_ascii_control()) {
        return None;
    }
    Some(inner.to_ascii_lowercase())
}

/// Return the lowercase domain component of a validated address.
pub fn email_domain(addr: &str) -> Option<&str> {
    addr.split_once('@').map(|(_, d)| d)
}

fn domain_aligned(from_domain: &str, signing_domain: &str) -> bool {
    let d = signing_domain.trim().trim_start_matches('.').to_ascii_lowercase();
    !d.is_empty() && (from_domain == d || from_domain.ends_with(&format!(".{d}")))
}

/// Detect bounce/auto-responder/self-loop messages so Magnus never enters an email loop.
pub fn is_auto_or_loop(settings_address: &str, mail: &InboundEmail) -> bool {
    let target = extract_addr_spec(settings_address);
    if mail.from.trim().is_empty() || mail.from.trim() == "<>" {
        return true;
    }
    if let (Some(from), Some(t)) = (extract_addr_spec(&mail.from), target.as_deref()) {
        if from == t {
            return true;
        }
    }
    for (k, v) in &mail.headers {
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_ascii_lowercase();
        if key == "auto-submitted" && !val.is_empty() && val != "no" {
            return true;
        }
        if key == "precedence" && matches!(val.as_str(), "bulk" | "junk" | "list" | "auto_reply") {
            return true;
        }
        if key == "x-autoreply" && matches!(val.as_str(), "yes" | "true" | "1") {
            return true;
        }
    }
    false
}

/// Parse an RFC 8601 `Authentication-Results` header into verdict fields.
pub fn parse_auth_results(raw: &str) -> EmailAuth {
    let mut out = EmailAuth::default();
    let lower = raw.to_ascii_lowercase();
    for clause in lower.split(';') {
        let tokens: Vec<&str> = clause.split_whitespace().collect();
        for tok in &tokens {
            if let Some(v) = tok.strip_prefix("spf=") {
                let v = clean_verdict(v);
                out.spf = Some(AuthVerdict::parse_str(v));
            } else if let Some(v) = tok.strip_prefix("dkim=") {
                let v = clean_verdict(v);
                out.dkim = Some(AuthVerdict::parse_str(v));
            } else if let Some(v) = tok.strip_prefix("dmarc=") {
                let v = clean_verdict(v);
                out.dmarc = Some(AuthVerdict::parse_str(v));
            } else if out.dkim == Some(AuthVerdict::Pass) {
                if let Some(dom) = tok.strip_prefix("header.d=").or_else(|| tok.strip_prefix("header.i=")) {
                    let dom = dom.trim_matches(|c: char| matches!(c, '(' | ')' | ';' | ','));
                    let dom = dom.rsplit('@').next().unwrap_or(dom);
                    if !dom.is_empty() {
                        out.dkim_domain = Some(dom.to_string());
                    }
                }
            }
        }
    }
    out
}

fn clean_verdict(s: &str) -> &str {
    s.trim_matches(|c: char| !c.is_ascii_alphanumeric())
}

fn combine_verdict(a: Option<AuthVerdict>, b: Option<AuthVerdict>) -> AuthVerdict {
    match (a, b) {
        (Some(va), Some(vb)) => {
            if va == AuthVerdict::Pass && vb == AuthVerdict::Pass {
                AuthVerdict::Pass
            } else if va != AuthVerdict::Pass {
                va
            } else {
                vb
            }
        }
        (Some(v), None) | (None, Some(v)) => v,
        (None, None) => AuthVerdict::None,
    }
}

/// Enforce fail-closed SPF, DKIM, optional DMARC, DKIM organizational alignment,
/// domain allowlisting, and recipient presence before any mail enters `Kernel`.
pub fn verify_sender_auth(settings: &super::Settings, mail: &InboundEmail) -> Result<VerifiedMail, AuthReject> {
    let from = extract_addr_spec(&mail.from).ok_or_else(|| AuthReject::new("invalid sender address"))?;
    let from_domain = email_domain(&from).ok_or_else(|| AuthReject::new("sender address missing domain"))?;

    let header_ar =
        mail.authentication_results.as_deref().or_else(|| mail.headers.iter().find(|(k, _)| k.trim().eq_ignore_ascii_case("authentication-results")).map(|(_, v)| v.as_str()));
    let parsed = header_ar.map(parse_auth_results).unwrap_or_default();
    let structured = mail.auth.as_ref();
    let spf = combine_verdict(structured.and_then(|a| a.spf), parsed.spf);
    let dkim = combine_verdict(structured.and_then(|a| a.dkim), parsed.dkim);
    let dmarc = combine_verdict(structured.and_then(|a| a.dmarc), parsed.dmarc);

    if spf != AuthVerdict::Pass {
        return Err(AuthReject::new(format!("SPF verification did not pass ({spf:?})")));
    }
    if dkim != AuthVerdict::Pass {
        return Err(AuthReject::new(format!("DKIM verification did not pass ({dkim:?})")));
    }
    if settings.require_dmarc && dmarc != AuthVerdict::Pass {
        return Err(AuthReject::new(format!("DMARC verification did not pass ({dmarc:?})")));
    }

    let struct_dom = structured.and_then(|a| a.dkim_domain.as_deref()).map(|d| d.trim().to_ascii_lowercase());
    let header_dom = parsed.dkim_domain;
    if let (Some(sd), Some(hd)) = (struct_dom.as_deref(), header_dom.as_deref()) {
        if sd != hd {
            return Err(AuthReject::new("conflicting DKIM signing domains"));
        }
    }
    if let Some(dkim_dom) = struct_dom.or(header_dom) {
        if !domain_aligned(from_domain, &dkim_dom) {
            return Err(AuthReject::new(format!("DKIM domain {dkim_dom} is not aligned with sender {from_domain}")));
        }
    }

    if !settings.allowed_domains.is_empty() {
        let ok = settings.allowed_domains.iter().any(|d| domain_aligned(from_domain, d));
        if !ok {
            return Err(AuthReject::new(format!("sender domain {from_domain} is not in allowed_domains")));
        }
    }

    let target = extract_addr_spec(&settings.address).ok_or_else(|| AuthReject::new("server email_cc address is invalid"))?;
    let mut addressed = false;
    let mut others = Vec::new();
    let mut seen = HashSet::new();
    for raw in mail.to.iter().chain(mail.cc.iter()) {
        if let Some(addr) = extract_addr_spec(raw) {
            if addr == target {
                addressed = true;
            } else if addr != from && seen.insert(addr.clone()) {
                others.push(addr);
            }
        }
    }
    if !addressed {
        return Err(AuthReject::new("message was not addressed or CC'd to this server"));
    }

    Ok(VerifiedMail { from, message_id: mail.message_id.trim().to_string(), other_recipients: others })
}
