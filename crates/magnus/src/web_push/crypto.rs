//! Zero-PII Web Push cryptography using `ring` alone:
//! - RFC 8292 VAPID ES256 JWT signing (`Authorization: vapid t=..., k=...`)
//! - RFC 8291 + RFC 8188 `aes128gcm` Web Push payload encryption

use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::hkdf::{KeyType, Salt, HKDF_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Lifetime of signed VAPID JWTs in seconds (12 hours, well within RFC 8292's 24h max).
pub const VAPID_EXP_SECS: i64 = 12 * 3600;
/// RFC 8188 default record size for `aes128gcm` encryption.
pub const RECORD_SIZE: u32 = 4096;
/// RFC 8291 salt and authentication secret sizes in bytes.
pub const SALT_LEN: usize = 16;
pub const AUTH_SECRET_LEN: usize = 16;
/// Uncompressed P-256 SEC1 public key byte length (`0x04 || x(32) || y(32)`).
pub const P256_PUBLIC_LEN: usize = 65;

/// Strict Zero-PII payload pushed to the service worker:
/// carries ONLY routing/badge counts — never task text, prompts, names,
/// recipients, amounts, or secrets.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ZeroPiiPing {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask_id: Option<String>,
    pub pending: usize,
    pub url: String,
}

impl ZeroPiiPing {
    pub fn approval(ask_id: &str, pending: usize) -> Self {
        Self { kind: "approval_pending".into(), ask_id: Some(ask_id.to_string()), pending, url: format!("/#/approve?ask={ask_id}") }
    }

    pub fn test_ping(pending: usize) -> Self {
        Self { kind: "test_ping".into(), ask_id: None, pending, url: "/#/approve".into() }
    }
}

struct HkdfLen(usize);

impl KeyType for HkdfLen {
    fn len(&self) -> usize {
        self.0
    }
}

/// Server VAPID ES256 keypair backed by PKCS#8 bytes stored in `Vault`.
pub struct VapidKeyPair {
    pair: EcdsaKeyPair,
}

impl VapidKeyPair {
    pub fn generate_pkcs8() -> Result<Vec<u8>> {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).map_err(|_| anyhow!("failed generating VAPID keypair"))?;
        Ok(doc.as_ref().to_vec())
    }

    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self> {
        let rng = SystemRandom::new();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8, &rng).map_err(|_| anyhow!("invalid stored VAPID keypair"))?;
        Ok(Self { pair })
    }

    pub fn public_key_bytes(&self) -> &[u8] {
        self.pair.public_key().as_ref()
    }

    pub fn public_key_b64url(&self) -> String {
        B64.encode(self.public_key_bytes())
    }

    /// Build the RFC 8292 `Authorization: vapid t=<jwt>, k=<pub>` header for `endpoint`.
    pub fn authorization_header(&self, endpoint: &str, subject: &str, now: i64) -> Result<String> {
        let parsed = url::Url::parse(endpoint).with_context(|| format!("invalid push endpoint {endpoint:?}"))?;
        let origin = parsed.origin();
        anyhow::ensure!(origin.is_tuple(), "push endpoint must have an http/https origin");
        let aud = origin.ascii_serialization();
        let header_b64 = B64.encode(json!({ "typ": "JWT", "alg": "ES256" }).to_string().as_bytes());
        let claims_b64 = B64.encode(
            json!({
                "aud": aud,
                "exp": now + VAPID_EXP_SECS,
                "sub": subject,
            })
            .to_string()
            .as_bytes(),
        );
        let signing_input = format!("{header_b64}.{claims_b64}");
        let rng = SystemRandom::new();
        let sig = self.pair.sign(&rng, signing_input.as_bytes()).map_err(|_| anyhow!("VAPID JWT signing failed"))?;
        let sig_b64 = B64.encode(sig.as_ref());
        Ok(format!("vapid t={signing_input}.{sig_b64}, k={}", self.public_key_b64url()))
    }
}

fn derive_cek_and_nonce(salt: &[u8; SALT_LEN], ikm: &[u8; 32]) -> Result<([u8; 16], [u8; 12])> {
    let prk = Salt::new(HKDF_SHA256, salt).extract(ikm);
    let mut cek = [0u8; 16];
    let cek_info: [&[u8]; 1] = [b"Content-Encoding: aes128gcm\0"];
    prk.expand(&cek_info, HkdfLen(16)).map_err(|_| anyhow!("HKDF CEK expand failed"))?.fill(&mut cek).map_err(|_| anyhow!("HKDF CEK fill failed"))?;

    let mut nonce = [0u8; 12];
    let nonce_info: [&[u8]; 1] = [b"Content-Encoding: nonce\0"];
    prk.expand(&nonce_info, HkdfLen(12)).map_err(|_| anyhow!("HKDF nonce expand failed"))?.fill(&mut nonce).map_err(|_| anyhow!("HKDF nonce fill failed"))?;
    Ok((cek, nonce))
}

fn derive_webpush_ikm(shared: &[u8], ua_auth: &[u8], ua_p256dh: &[u8], as_pub: &[u8]) -> Result<[u8; 32]> {
    let prk_key = Salt::new(HKDF_SHA256, ua_auth).extract(shared);
    let mut info = Vec::with_capacity(14 + ua_p256dh.len() + as_pub.len());
    info.extend_from_slice(b"WebPush: info\0");
    info.extend_from_slice(ua_p256dh);
    info.extend_from_slice(as_pub);
    let slices = [info.as_slice()];
    let mut ikm = [0u8; 32];
    prk_key.expand(&slices, HkdfLen(32)).map_err(|_| anyhow!("HKDF WebPush info expand failed"))?.fill(&mut ikm).map_err(|_| anyhow!("HKDF WebPush info fill failed"))?;
    Ok(ikm)
}

/// Encrypt `plaintext` using RFC 8291 (`ECDH_P256` + `WebPush: info` HKDF)
/// and RFC 8188 (`aes128gcm` framing).
pub fn encrypt_aes128gcm(ua_p256dh: &[u8], ua_auth: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    anyhow::ensure!(ua_p256dh.len() == P256_PUBLIC_LEN && ua_p256dh[0] == 0x04, "invalid p256dh key");
    anyhow::ensure!(ua_auth.len() == AUTH_SECRET_LEN, "invalid auth secret length");
    anyhow::ensure!(plaintext.len() + 18 <= RECORD_SIZE as usize, "push payload exceeds single aes128gcm record");

    let rng = SystemRandom::new();
    let as_priv = EphemeralPrivateKey::generate(&ECDH_P256, &rng).map_err(|_| anyhow!("failed generating ephemeral ECDH key"))?;
    let as_pub = as_priv.compute_public_key().map_err(|_| anyhow!("failed computing ephemeral public key"))?;
    let as_pub_bytes = as_pub.as_ref();
    anyhow::ensure!(as_pub_bytes.len() == P256_PUBLIC_LEN, "unexpected ephemeral key length");

    let ua_pub = UnparsedPublicKey::new(&ECDH_P256, ua_p256dh);
    let ikm = agree_ephemeral(as_priv, &ua_pub, |shared| derive_webpush_ikm(shared, ua_auth, ua_p256dh, as_pub_bytes)).map_err(|_| anyhow!("ECDH key agreement failed"))??;

    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt).map_err(|_| anyhow!("failed generating random salt"))?;
    let (cek, nonce_bytes) = derive_cek_and_nonce(&salt, &ikm)?;

    let mut buffer = Vec::with_capacity(plaintext.len() + 17);
    buffer.extend_from_slice(plaintext);
    // RFC 8188 final-record padding delimiter (0x02).
    buffer.push(0x02);

    let unbound = UnboundKey::new(&AES_128_GCM, &cek).map_err(|_| anyhow!("AES-128-GCM key error"))?;
    let aead_key = LessSafeKey::new(unbound);
    aead_key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce_bytes), Aad::empty(), &mut buffer).map_err(|_| anyhow!("AES-128-GCM encryption failed"))?;

    let mut out = Vec::with_capacity(SALT_LEN + 4 + 1 + as_pub_bytes.len() + buffer.len());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    out.push(as_pub_bytes.len() as u8);
    out.extend_from_slice(as_pub_bytes);
    out.extend_from_slice(&buffer);
    Ok(out)
}

/// Test-only RFC 8291/8188 `aes128gcm` decryptor to verify full cryptographic round-trip.
#[cfg(test)]
pub fn decrypt_aes128gcm(ua_priv: EphemeralPrivateKey, ua_p256dh: &[u8], ua_auth: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
    if payload.len() < SALT_LEN + 5 + P256_PUBLIC_LEN + 16 {
        anyhow::bail!("aes128gcm payload too short");
    }
    let salt: [u8; SALT_LEN] = payload[..SALT_LEN].try_into().map_err(|_| anyhow!("salt slice"))?;
    let id_len = payload[SALT_LEN + 4] as usize;
    let key_start = SALT_LEN + 5;
    let body_start = key_start + id_len;
    if body_start > payload.len() {
        anyhow::bail!("aes128gcm header exceeds payload");
    }
    let as_pub = &payload[key_start..body_start];
    let peer = UnparsedPublicKey::new(&ECDH_P256, as_pub);
    let ikm = agree_ephemeral(ua_priv, &peer, |shared| derive_webpush_ikm(shared, ua_auth, ua_p256dh, as_pub)).map_err(|_| anyhow!("ECDH decrypt agreement failed"))??;
    let (cek, nonce_bytes) = derive_cek_and_nonce(&salt, &ikm)?;

    let mut ciphertext = payload[body_start..].to_vec();
    let unbound = UnboundKey::new(&AES_128_GCM, &cek).map_err(|_| anyhow!("AES key"))?;
    let aead_key = LessSafeKey::new(unbound);
    let plain = aead_key.open_in_place(Nonce::assume_unique_for_key(nonce_bytes), Aad::empty(), &mut ciphertext).map_err(|_| anyhow!("AES-128-GCM tag check failed"))?;
    let delim_pos = plain.iter().rposition(|&b| b != 0).ok_or_else(|| anyhow!("missing RFC 8188 delimiter"))?;
    anyhow::ensure!(plain[delim_pos] == 0x02, "unexpected padding delimiter {:02x}", plain[delim_pos]);
    Ok(plain[..delim_pos].to_vec())
}
