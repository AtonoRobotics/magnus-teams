//! Each computer's own certificate authority, so the proxy can read what its
//! TLS carries. Its key is in the vault and stays on this side of the proxy.

use crate::vault::Vault;
use anyhow::{anyhow, Context, Result};
use rcgen::{BasicConstraints, Certificate, CertificateParams, DnType, IsCa, KeyPair};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
struct Stored {
    cert_pem: String,
    key_pem: String,
}

pub(crate) const SECRET_PREFIX: &str = "computer-ca-";

pub(crate) fn secret_name(computer: &str) -> String {
    format!("{SECRET_PREFIX}{computer}")
}

fn ca_params(computer: &str) -> Result<CertificateParams> {
    let mut params = CertificateParams::new(Vec::<String>::new())?;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, format!("Magnus computer {computer}"));
    Ok(params)
}

fn stored(vault: &Vault, computer: &str) -> Result<Stored> {
    let name = secret_name(computer);
    if let Some(s) = vault.get(&name)? {
        return serde_json::from_str(s.expose()).context("a computer's CA is damaged");
    }
    let key = KeyPair::generate()?;
    let cert = ca_params(computer)?.self_signed(&key)?;
    let made = Stored { cert_pem: cert.pem(), key_pem: key.serialize_pem() };
    vault.put(&name, &serde_json::to_string(&made)?)?;
    Ok(made)
}

/// What the guest must trust.
pub fn certificate_pem(vault: &Vault, computer: &str) -> Result<String> {
    Ok(stored(vault, computer)?.cert_pem)
}

/// Most leaves kept at once; past it the oldest entries are evicted.
const MAX_CACHED_LEAVES: usize = 4096;
/// Most per-computer CAs kept parsed at once.
const MAX_CACHED_CAS: usize = 256;

struct CachedCa {
    cert_pem: String,
    cert: Certificate,
    key: KeyPair,
}

/// One leaf per computer and host, made once and kept. A browser that
/// ignores certificate errors (Playwright's `ignoreHTTPSErrors`) allows the
/// certificate it was shown and connects again. A new leaf on that next
/// connection is a new error, and Chromium gave up with
/// `ERR_TOO_MANY_RETRIES`: every https page in a throwaway browser failed
/// that way from 2026-11-10 to 2026-11-30.
type LeafCache = HashMap<(String, String), (std::time::Instant, Arc<rustls::ServerConfig>)>;

#[derive(Default)]
pub(super) struct Leaves {
    leaves: std::sync::Mutex<LeafCache>,
    cas: std::sync::Mutex<HashMap<String, (std::time::Instant, Arc<CachedCa>)>>,
}

impl Leaves {
    fn cached_ca(&self, vault: &Vault, computer: &str) -> Result<Arc<CachedCa>> {
        let stored_ca = stored(vault, computer)?;
        let now = std::time::Instant::now();
        {
            let mut cas = self.cas.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, ca)) = cas.get_mut(computer) {
                if ca.cert_pem == stored_ca.cert_pem {
                    *at = now;
                    return Ok(ca.clone());
                }
            }
        }
        let ca_key = KeyPair::from_pem(&stored_ca.key_pem)?;
        // The same name and key as the certificate the guest holds, which is all
        // a leaf's signature depends on.
        let ca_cert: Certificate = ca_params(computer)?.self_signed(&ca_key)?;
        let built = Arc::new(CachedCa { cert_pem: stored_ca.cert_pem, cert: ca_cert, key: ca_key });
        let mut cas = self.cas.lock().unwrap_or_else(|e| e.into_inner());
        if !cas.contains_key(computer) {
            while cas.len() >= MAX_CACHED_CAS {
                let Some(oldest) = cas.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
                cas.remove(&oldest);
            }
        }
        cas.insert(computer.to_string(), (now, built.clone()));
        Ok(built)
    }

    pub(super) fn server_config(&self, vault: &Vault, computer: &str, host: &str) -> Result<Arc<rustls::ServerConfig>> {
        anyhow::ensure!(!vault.is_sealed(), "the kill switch is engaged; the CA is unavailable");
        let key = (computer.to_string(), host.to_ascii_lowercase());
        let now = std::time::Instant::now();
        if let Some((at, c)) = self.leaves.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&key) {
            *at = now;
            return Ok(c.clone());
        }
        let ca = self.cached_ca(vault, computer)?;
        let made = leaf_config(&ca, host)?;
        let mut kept = self.leaves.lock().unwrap_or_else(|e| e.into_inner());
        Ok(insert_leaf_lru(&mut kept, key, made, now, MAX_CACHED_LEAVES))
    }

    pub(super) async fn server_config_async(self: &Arc<Self>, vault: Arc<Vault>, computer: String, host: String) -> Result<Arc<rustls::ServerConfig>> {
        anyhow::ensure!(!vault.is_sealed(), "the kill switch is engaged; the CA is unavailable");
        let key = (computer.clone(), host.to_ascii_lowercase());
        let now = std::time::Instant::now();
        if let Some((at, c)) = self.leaves.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&key) {
            *at = now;
            return Ok(c.clone());
        }
        let leaves = self.clone();
        tokio::task::spawn_blocking(move || leaves.server_config(&vault, &computer, &host)).await.context("egress cert worker")?
    }
}

fn insert_leaf_lru(kept: &mut LeafCache, key: (String, String), made: Arc<rustls::ServerConfig>, now: std::time::Instant, max: usize) -> Arc<rustls::ServerConfig> {
    if !kept.contains_key(&key) && max > 0 {
        while kept.len() >= max {
            let Some(oldest) = kept.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
            kept.remove(&oldest);
        }
    }
    let entry = kept.entry(key).or_insert((now, made));
    entry.0 = now;
    entry.1.clone()
}

fn leaf_config(ca: &CachedCa, host: &str) -> Result<Arc<rustls::ServerConfig>> {
    let leaf_key = KeyPair::generate()?;
    let leaf = CertificateParams::new(vec![host.to_string()])?.signed_by(&leaf_key, &ca.cert, &ca.key)?;
    let key = rustls::pki_types::PrivateKeyDer::try_from(leaf_key.serialize_der()).map_err(|e| anyhow!("{e}"))?;
    let mut config = rustls::ServerConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![leaf.der().clone()], key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// A TLS server identity for `host`, under this computer's CA.
#[cfg(test)]
fn server_config(vault: &Vault, computer: &str, host: &str) -> Result<Arc<rustls::ServerConfig>> {
    Leaves::default().server_config(vault, computer, host)
}

#[cfg(test)]
#[path = "ca_chromium_tests.rs"]
mod chromium_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn a_guest_that_trusts_the_ca_accepts_the_proxys_certificate() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let pem = certificate_pem(&vault, "a").unwrap();
        assert_eq!(pem, certificate_pem(&vault, "a").unwrap(), "the CA changed between uses");
        assert_ne!(pem, certificate_pem(&vault, "b").unwrap(), "two computers share a CA");

        let server = tokio_rustls::TlsAcceptor::from(server_config(&vault, "a", "site.test").unwrap());
        let mut roots = rustls::RootCertStore::empty();
        use rustls::pki_types::pem::PemObject;
        roots.add(rustls::pki_types::CertificateDer::from_pem_slice(pem.as_bytes()).unwrap()).unwrap();
        let client_config = rustls::ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let client = tokio_rustls::TlsConnector::from(Arc::new(client_config));
        let (a, b) = tokio::io::duplex(1 << 16);
        let served = tokio::spawn(async move {
            let mut s = server.accept(a).await.unwrap();
            s.write_all(b"ok").await.unwrap();
            s.shutdown().await.unwrap();
        });
        let name = rustls::pki_types::ServerName::try_from("site.test").unwrap();
        let mut stream = client.connect(name, b).await.expect("the guest refused the certificate");
        let mut got = vec![];
        stream.read_to_end(&mut got).await.unwrap();
        served.await.unwrap();
        assert_eq!(got, b"ok");
    }

    #[tokio::test]
    async fn ca_is_cached_across_hosts_and_refuses_when_vault_sealed() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(Vault::open(dir.path()).unwrap());
        let leaves = Arc::new(Leaves::default());
        let first = leaves.server_config_async(vault.clone(), "comp1".into(), "a.example".into()).await.unwrap();
        let cached_ca = leaves.cas.lock().unwrap().get("comp1").map(|(_, ca)| ca.clone()).unwrap();
        let second = leaves.server_config_async(vault.clone(), "comp1".into(), "b.example".into()).await.unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(Arc::ptr_eq(&cached_ca, &leaves.cas.lock().unwrap().get("comp1").unwrap().1));
        assert!(Arc::ptr_eq(&first, &leaves.server_config_async(vault.clone(), "comp1".into(), "A.EXAMPLE".into()).await.unwrap()));
        vault.seal();
        assert!(leaves.server_config_async(vault.clone(), "comp1".into(), "a.example".into()).await.is_err());
        assert!(leaves.server_config(&vault, "comp1", "a.example").is_err());
    }

    #[test]
    fn leaf_cache_evicts_oldest_without_clearing_recent() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let leaves = Leaves::default();
        let ca = leaves.cached_ca(&vault, "comp1").unwrap();
        let mut kept = HashMap::new();
        let t0 = std::time::Instant::now();
        let c1 = leaf_config(&ca, "one.test").unwrap();
        let c2 = leaf_config(&ca, "two.test").unwrap();
        let c3 = leaf_config(&ca, "three.test").unwrap();
        insert_leaf_lru(&mut kept, ("comp1".into(), "one.test".into()), c1, t0, 2);
        insert_leaf_lru(&mut kept, ("comp1".into(), "two.test".into()), c2, t0 + std::time::Duration::from_secs(1), 2);
        insert_leaf_lru(&mut kept, ("comp1".into(), "three.test".into()), c3, t0 + std::time::Duration::from_secs(2), 2);
        assert_eq!(kept.len(), 2);
        assert!(!kept.contains_key(&("comp1".into(), "one.test".into())));
        assert!(kept.contains_key(&("comp1".into(), "two.test".into())));
        assert!(kept.contains_key(&("comp1".into(), "three.test".into())));
    }
}
