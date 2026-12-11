//! Shared SSRF validation for model adapter provider and auth URLs.

use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

/// Cloud metadata hostnames always blocked, even when private LAN access is enabled.
const ALWAYS_BLOCKED_HOSTS: &[&str] = &["metadata.google.internal", "metadata.goog", "metadata", "instance-data", "169.254.169.254", "100.100.100.200"];

/// Validate one adapter URL against scheme, authority, metadata, loopback, and private LAN rules.
pub fn validate_provider_url(raw: &str, allow_private_lan: bool, allow_loopback: bool) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("provider URL cannot be empty".into());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("invalid provider URL {trimmed:?}: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("unsupported scheme {:?} in provider URL {trimmed:?}", parsed.scheme()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err(format!("provider URL cannot contain credentials or fragments: {trimmed:?}"));
    }
    let Some(host) = parsed.host() else {
        return Err(format!("provider URL has no host: {trimmed:?}"));
    };

    match host {
        Host::Ipv4(v4) => classify_v4(v4, parsed.scheme(), allow_private_lan, allow_loopback, trimmed)?,
        Host::Ipv6(v6) => classify_v6(v6, parsed.scheme(), allow_private_lan, allow_loopback, trimmed)?,
        Host::Domain(domain) => classify_domain(domain, parsed.scheme(), allow_private_lan, allow_loopback, trimmed)?,
    }
    Ok(parsed.to_string())
}

/// Validate provider and OAuth endpoint URLs inside an adapter's JSON settings.
pub fn validate_adapter_settings(settings: &Value, server_allow_private: bool, allow_loopback: bool, honor_setting_private: bool) -> Result<(), String> {
    let Some(obj) = settings.as_object() else {
        return Ok(());
    };
    let explicit_private = honor_setting_private && obj.get("allow_private_network").and_then(Value::as_bool) == Some(true);
    let allow_private_lan = server_allow_private || explicit_private;

    for key in ["base_url", "client_version_url"] {
        if let Some(raw) = obj.get(key).and_then(Value::as_str) {
            validate_provider_url(raw, allow_private_lan, allow_loopback).map_err(|e| format!("adapter setting {key}: {e}"))?;
        }
    }
    if let Some(auth) = obj.get("auth").and_then(Value::as_object) {
        for key in ["device_url", "token_url", "poll_url", "verification_url"] {
            if let Some(raw) = auth.get(key).and_then(Value::as_str) {
                validate_provider_url(raw, allow_private_lan, allow_loopback).map_err(|e| format!("adapter auth.{key}: {e}"))?;
            }
        }
    }
    Ok(())
}

fn is_always_blocked_v4(v: Ipv4Addr) -> bool {
    let [a, b, _, _] = v.octets();
    // 0.0.0.0/8, 169.254.0.0/16 link-local/IMDS, 224+/4 multicast & reserved
    a == 0 || (a == 169 && b == 254) || a >= 224
}

fn is_private_lan_v4(v: Ipv4Addr) -> bool {
    let [a, b, c, _] = v.octets();
    a == 10 // 10.0.0.0/8
        || (a == 100 && (64..128).contains(&b)) // 100.64.0.0/10 CGNAT / Alibaba metadata 100.100.100.200 handled above
        || (a == 172 && (16..32).contains(&b)) // 172.16.0.0/12
        || (a == 192 && b == 0 && (c == 0 || c == 2)) // IETF / TEST-NET-1
        || (a == 192 && b == 168) // 192.168.0.0/16
        || (a == 198 && (18..=19).contains(&b)) // benchmarking
        || (a == 198 && b == 51 && c == 100) // TEST-NET-2
        || (a == 203 && b == 0 && c == 113) // TEST-NET-3
}

fn classify_v4(v4: Ipv4Addr, scheme: &str, allow_private_lan: bool, allow_loopback: bool, raw: &str) -> Result<(), String> {
    if is_always_blocked_v4(v4) || v4.octets() == [100, 100, 100, 200] {
        return Err(format!("blocked non-routable or metadata IPv4 address in {raw:?}"));
    }
    if v4.is_loopback() {
        if allow_loopback {
            return Ok(());
        }
        return Err(format!("loopback IPv4 address is not allowed here: {raw:?}"));
    }
    if is_private_lan_v4(v4) {
        if allow_private_lan {
            return Ok(());
        }
        return Err(format!("private IPv4 address requires allow_private_network=true: {raw:?}"));
    }
    if scheme != "https" {
        return Err(format!("public provider URL must use https: {raw:?}"));
    }
    Ok(())
}

fn is_always_blocked_v6(v6: Ipv6Addr) -> bool {
    let s = v6.segments();
    v6.is_unspecified()
        || v6.is_multicast()
        // fe80::/10 link-local, fec0::/10 deprecated site-local
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] & 0xffc0) == 0xfec0
        // AWS IMDSv2 IPv6 fd00:ec2::/32
        || (s[0] == 0xfd00 && s[1] == 0x0ec2)
        // ::/96 IPv4-compatible
        || (s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0)
        // 64:ff9b::/96 & 64:ff9b:1::/48 NAT64
        || (s[0] == 0x0064 && s[1] == 0xff9b && ((s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0) || s[2] == 1))
        // 100::/64 discard, 2001::/32 Teredo, 2002::/16 6to4
        || (s[0] == 0x0100 && s[1] == 0 && s[2] == 0 && s[3] == 0)
        || (s[0] == 0x2001 && s[1] == 0)
        || s[0] == 0x2002
}

fn classify_v6(v6: Ipv6Addr, scheme: &str, allow_private_lan: bool, allow_loopback: bool, raw: &str) -> Result<(), String> {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return classify_v4(v4, scheme, allow_private_lan, allow_loopback, raw);
    }
    let s = v6.segments();
    // SIIT IPv4-translated ::ffff:0:x.x.x.x
    if s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0xffff && s[5] == 0 {
        let v4 = Ipv4Addr::from(((s[6] as u32) << 16) | (s[7] as u32));
        return classify_v4(v4, scheme, allow_private_lan, allow_loopback, raw);
    }
    if v6.is_loopback() {
        if allow_loopback {
            return Ok(());
        }
        return Err(format!("loopback IPv6 address is not allowed here: {raw:?}"));
    }
    if is_always_blocked_v6(v6) {
        return Err(format!("blocked link-local, metadata, or transition IPv6 address in {raw:?}"));
    }
    // fc00::/7 ULA or 2001:db8::/32 doc
    if (s[0] & 0xfe00) == 0xfc00 || (s[0] == 0x2001 && s[1] == 0x0db8) {
        if allow_private_lan {
            return Ok(());
        }
        return Err(format!("private IPv6 address requires allow_private_network=true: {raw:?}"));
    }
    if scheme != "https" {
        return Err(format!("public provider URL must use https: {raw:?}"));
    }
    Ok(())
}

fn classify_domain(domain: &str, scheme: &str, allow_private_lan: bool, allow_loopback: bool, raw: &str) -> Result<(), String> {
    let bare = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if ALWAYS_BLOCKED_HOSTS.contains(&bare.as_str()) {
        return Err(format!("blocked metadata hostname in {raw:?}"));
    }
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => classify_v4(v4, scheme, allow_private_lan, allow_loopback, raw),
            IpAddr::V6(v6) => classify_v6(v6, scheme, allow_private_lan, allow_loopback, raw),
        };
    }
    if bare == "localhost" || bare.ends_with(".localhost") {
        if allow_loopback {
            return Ok(());
        }
        return Err(format!("loopback hostname is not allowed here: {raw:?}"));
    }
    let is_lan_domain =
        !bare.contains('.') || bare.ends_with(".local") || bare.ends_with(".internal") || bare.ends_with(".lan") || bare.ends_with(".home") || bare.ends_with(".arpa");
    if is_lan_domain {
        if allow_private_lan {
            return Ok(());
        }
        return Err(format!("private or internal hostname requires allow_private_network=true: {raw:?}"));
    }
    if scheme != "https" {
        return Err(format!("public provider URL must use https: {raw:?}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn allows_public_https_and_gated_local_urls() {
        assert!(validate_provider_url("https://api.openai.com/v1", false, false).is_ok());
        assert!(validate_provider_url("https://generativelanguage.googleapis.com/v1beta", false, false).is_ok());
        assert!(validate_provider_url("http://127.0.0.1:8080/v1", false, true).is_ok());
        assert!(validate_provider_url("http://[::1]:11434/v1", false, true).is_ok());
        assert!(validate_provider_url("http://localhost:8000/v1", false, true).is_ok());
        assert!(validate_provider_url("http://10.0.1.25:8000/v1", true, false).is_ok());
        assert!(validate_provider_url("http://vllm:8000/v1", true, false).is_ok());
    }

    #[test]
    fn blocks_ssrf_metadata_schemes_credentials_and_cleartext_public() {
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://user:pass@api.openai.com/v1",
            "https://api.openai.com/v1#frag",
            "http://api.openai.com/v1",
            "http://169.254.169.254/latest/meta-data",
            "https://169.254.169.254/v1",
            "http://0xa9fea9fe/latest",
            "http://[::ffff:169.254.169.254]/v1",
            "http://[fd00:ec2::254]/latest",
            "http://metadata.google.internal/computeMetadata/v1",
            "http://100.100.100.200/latest",
            "http://0.0.0.0:8000/v1",
            "http://[::]/v1",
            "http://[fe80::1]/v1",
            "http://10.0.0.1:8000/v1",
            "http://192.168.1.10:11434/v1",
            "http://172.16.0.5:8000/v1",
            "http://vllm:8000/v1",
        ] {
            assert!(validate_provider_url(bad, false, true).is_err(), "expected rejection (private=false) for {bad:?}");
        }

        // Metadata / unspecified / link-local stay blocked EVEN with allow_private_lan=true & allow_loopback=true.
        for always_bad in [
            "http://169.254.169.254/latest",
            "http://[fd00:ec2::254]/latest",
            "http://[::ffff:169.254.169.254]/latest",
            "http://metadata.google.internal/v1",
            "http://100.100.100.200/v1",
            "http://0.0.0.0:8000/v1",
            "http://[fe80::1]/v1",
            "http://[64:ff9b::10.0.0.1]/v1",
        ] {
            assert!(validate_provider_url(always_bad, true, true).is_err(), "expected unconditional rejection for {always_bad:?}");
        }

        // Loopback denied when allow_loopback=false.
        assert!(validate_provider_url("http://127.0.0.1:8080/v1", false, false).is_err());
        assert!(validate_provider_url("http://localhost:8080/v1", false, false).is_err());
    }

    #[test]
    fn validates_adapter_settings_urls() {
        let ok = json!({ "base_url": "http://10.0.1.5:8000/v1", "allow_private_network": true });
        assert!(validate_adapter_settings(&ok, false, true, true).is_ok());
        assert!(validate_adapter_settings(&ok, false, true, false).is_err());

        let bad_meta = json!({ "base_url": "http://169.254.169.254/latest", "allow_private_network": true });
        assert!(validate_adapter_settings(&bad_meta, true, true, true).is_err());

        let bad_auth = json!({ "base_url": "https://api.example/v1", "auth": { "token_url": "http://10.0.0.1/token" } });
        assert!(validate_adapter_settings(&bad_auth, false, true, true).is_err());
    }
}
