//! Bot Framework JWT (RS256/ES256) signature verification, JWKS caching, and
//! strict outbound `serviceUrl` validation to prevent webhook spoofing and SSRF
//! for the Microsoft Teams channel (`msteams`).

use anyhow::{anyhow, bail, Context, Result};
use axum::http::HeaderMap;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::signature::{self, UnparsedPublicKey};
use serde::Deserialize;
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// Maximum clock skew tolerated on Bot Framework JWT `exp` / `nbf` claims.
pub const JWT_CLOCK_SKEW_SECS: i64 = 5 * 60;
/// Maximum lifetime of cached JWKS keys before proactive refresh.
pub const JWKS_CACHE_SECS: Duration = Duration::from_secs(60 * 60);
/// Minimum interval between forced JWKS refreshes on unknown `kid`.
pub const JWKS_REFRESH_MIN_SECS: Duration = Duration::from_secs(30);
/// Hard cap on downloaded JWKS document size (256 KiB).
pub const JWKS_MAX_BYTES: usize = 256 * 1024;
const CONNECT_WAIT_SECS: Duration = Duration::from_secs(10);
const CALL_TIMEOUT_SECS: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Deserialize)]
pub struct JwtHeader {
    #[serde(default)]
    pub alg: String,
    #[serde(default)]
    pub kid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BotClaims {
    #[serde(default)]
    pub iss: String,
    #[serde(default)]
    pub aud: Value,
    #[serde(default)]
    pub exp: Option<i64>,
    #[serde(default)]
    pub nbf: Option<i64>,
    #[serde(default)]
    pub tid: Option<String>,
    #[serde(default, rename = "serviceUrl")]
    pub service_url: Option<String>,
}

struct CachedJwks {
    fetched_at: Instant,
    keys: Vec<Value>,
}

#[derive(Default)]
pub struct JwksCache {
    inner: Mutex<Option<CachedJwks>>,
}

impl JwksCache {
    /// Fetch or return cached JWKS keys; if `force_kid` misses in cache and
    /// `JWKS_REFRESH_MIN_SECS` elapsed since last fetch, refresh once.
    pub async fn find_key(&self, jwks_url: &str, kid: &str, force_refresh: bool) -> Result<Value> {
        let mut guard = self.inner.lock().await;
        let fresh = guard.as_ref().is_some_and(|c| c.fetched_at.elapsed() < JWKS_CACHE_SECS);
        let too_soon = guard.as_ref().is_some_and(|c| c.fetched_at.elapsed() < JWKS_REFRESH_MIN_SECS);
        if !fresh || (force_refresh && !too_soon) {
            let http = crate::egress_client::configured(CONNECT_WAIT_SECS, CALL_TIMEOUT_SECS)?;
            let resp = http.get(jwks_url).send().await.context("fetch msteams JWKS")?;
            anyhow::ensure!(resp.status().is_success(), "msteams JWKS returned HTTP {}", resp.status());
            let doc: Value = crate::egress_client::read_bounded_json(resp, JWKS_MAX_BYTES).await.context("decode msteams JWKS")?;
            let keys = doc["keys"].as_array().cloned().unwrap_or_default();
            *guard = Some(CachedJwks { fetched_at: Instant::now(), keys });
        }
        let keys = guard.as_ref().map(|c| &c.keys).ok_or_else(|| anyhow!("JWKS unavailable"))?;
        keys.iter().find(|k| k["kid"].as_str() == Some(kid)).cloned().ok_or_else(|| anyhow!("signing key {kid:?} not present in JWKS"))
    }
}

/// Validate `serviceUrl` against HTTPS + Microsoft Bot Framework suffixes
/// (`.botframework.com`, `.trafficmanager.net`) or operator-configured `allowed_service_urls`.
pub fn validate_service_url(settings: &super::Settings, raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    anyhow::ensure!(!trimmed.is_empty() && !trimmed.contains('|'), "serviceUrl is empty or contains invalid separator");
    let u = url::Url::parse(trimmed).map_err(|e| anyhow!("invalid serviceUrl {raw:?}: {e}"))?;
    anyhow::ensure!(u.username().is_empty() && u.password().is_none() && u.query().is_none() && u.fragment().is_none(), "serviceUrl contains disallowed URL components");
    let host = u.host_str().ok_or_else(|| anyhow!("serviceUrl missing host"))?.to_ascii_lowercase();

    for allowed in &settings.allowed_service_urls {
        let au = url::Url::parse(allowed.trim().trim_end_matches('/')).map_err(|e| anyhow!("invalid allowed_service_urls entry: {e}"))?;
        if au.scheme() == u.scheme() && au.host_str().is_some_and(|h| h.eq_ignore_ascii_case(&host)) && au.port_or_known_default() == u.port_or_known_default() {
            let prefix = au.path().trim_end_matches('/');
            let upath = u.path().trim_end_matches('/');
            if prefix.is_empty() || upath == prefix || upath.starts_with(&format!("{prefix}/")) {
                return Ok(trimmed.to_string());
            }
        }
    }

    anyhow::ensure!(u.scheme() == "https", "msteams serviceUrl must use https://");
    let trusted_suffix = ["botframework.com", "trafficmanager.net"].iter().any(|s| host == *s || host.ends_with(&format!(".{s}")));
    anyhow::ensure!(trusted_suffix, "msteams serviceUrl host {host} is not trusted");
    Ok(trimmed.to_string())
}

fn verify_jws_signature(alg: &str, signing_input: &str, sig_b64: &str, jwk: &Value) -> Result<()> {
    let bytes = B64.decode(sig_b64).context("decode JWT signature")?;
    let field = |k: &str| -> Result<Vec<u8>> { B64.decode(jwk[k].as_str().ok_or_else(|| anyhow!("JWK missing {k}"))?).with_context(|| format!("decode JWK {k}")) };
    let res = match (alg, jwk["kty"].as_str()) {
        ("RS256", Some("RSA")) => {
            signature::RsaPublicKeyComponents { n: field("n")?, e: field("e")? }.verify(&signature::RSA_PKCS1_2048_8192_SHA256, signing_input.as_bytes(), &bytes)
        }
        ("ES256", Some("EC")) if jwk["crv"].as_str() == Some("P-256") => {
            let point = [vec![4u8], field("x")?, field("y")?].concat();
            UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, point).verify(signing_input.as_bytes(), &bytes)
        }
        (a, k) => bail!("unsupported JWT alg {a:?} / key type {:?}", k),
    };
    res.map_err(|_| anyhow!("JWT signature verification failed"))
}

fn audience_matches(aud: &Value, expected: &str) -> bool {
    match aud {
        Value::String(s) => s == expected,
        Value::Array(arr) => arr.iter().any(|v| v.as_str() == Some(expected)),
        _ => false,
    }
}

fn issuer_allowed(settings: &super::Settings, iss: &str) -> bool {
    if !settings.allowed_issuers.is_empty() {
        return settings.allowed_issuers.iter().any(|a| a.trim() == iss);
    }
    iss == "https://api.botframework.com"
        || iss.starts_with("https://api.botframework.com/")
        || iss.starts_with("https://sts.windows.net/")
        || iss.starts_with("https://login.microsoftonline.com/")
}

/// Verify the `Authorization: Bearer <jwt>` Bot Framework token cryptographically
/// against JWKS and validate `alg`, `aud`, `exp`, `nbf`, `iss`, and optional `tid`.
pub async fn verify_jwt(settings: &super::Settings, cache: &JwksCache, headers: &HeaderMap, now: i64) -> Result<BotClaims> {
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).ok_or_else(|| anyhow!("missing authorization header"))?;
    let token = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")).ok_or_else(|| anyhow!("missing bearer token"))?.trim();
    let mut parts = token.split('.');
    let (Some(h_b64), Some(p_b64), Some(s_b64), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        bail!("malformed JWT");
    };
    let h_raw = B64.decode(h_b64).context("decode JWT header")?;
    let header: JwtHeader = serde_json::from_slice(&h_raw).context("parse JWT header")?;
    if !matches!(header.alg.as_str(), "RS256" | "ES256") {
        bail!("refused disallowed JWT algorithm {:?}", header.alg);
    }
    let kid = header.kid.as_deref().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("JWT header missing kid"))?;
    let signing_input = format!("{h_b64}.{p_b64}");

    let jwk = match cache.find_key(&settings.jwks_url, kid, false).await {
        Ok(k) => k,
        Err(_) => cache.find_key(&settings.jwks_url, kid, true).await?,
    };
    verify_jws_signature(&header.alg, &signing_input, s_b64, &jwk)?;

    let p_raw = B64.decode(p_b64).context("decode JWT payload")?;
    let claims: BotClaims = serde_json::from_slice(&p_raw).context("parse JWT claims")?;

    anyhow::ensure!(audience_matches(&claims.aud, &settings.app_id), "JWT audience mismatch");
    let exp = claims.exp.ok_or_else(|| anyhow!("JWT missing exp claim"))?;
    anyhow::ensure!(exp + JWT_CLOCK_SKEW_SECS >= now, "JWT expired");
    if let Some(nbf) = claims.nbf {
        anyhow::ensure!(nbf - JWT_CLOCK_SKEW_SECS <= now, "JWT not yet valid");
    }
    anyhow::ensure!(issuer_allowed(settings, &claims.iss), "untrusted JWT issuer {:?}", claims.iss);
    if let Some(expected_tid) = settings.tenant_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        anyhow::ensure!(claims.tid.as_deref() == Some(expected_tid), "JWT tenant_id mismatch");
    }
    Ok(claims)
}
