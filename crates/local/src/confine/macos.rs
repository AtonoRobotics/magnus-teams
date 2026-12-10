//! macOS `sandbox-exec` Seatbelt profile builder.
#![cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]

use crate::Folders;

/// System paths a program needs to start on macOS. Keychains and home directories are absent.
const MAC_READ: &[&str] = &["/usr", "/bin", "/sbin", "/System", "/private/var/db/dyld", "/opt/homebrew/bin", "/opt/homebrew/lib", "/opt/homebrew/Cellar", "/Library/Apple"];
/// System services a program needs. SecurityServer (Keychain) is omitted.
const MAC_SERVICES: &[&str] = &["com.apple.system.logger", "com.apple.system.notification_center", "com.apple.system.opendirectoryd.libinfo"];

pub(crate) fn quoted(path: &str) -> String {
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r"))
}

/// A `sandbox-exec` profile: nothing but the system, the granted folders, and
/// the network if this command was approved to use it.
pub(crate) fn seatbelt_profile(folders: &Folders, network: bool) -> String {
    let mut p = String::from("(version 1)\n(deny default)\n(allow process-fork)\n(allow process-exec)\n(allow signal (target same-sandbox))\n(allow sysctl-read)\n");
    for s in MAC_SERVICES {
        p.push_str(&format!("(allow mach-lookup (global-name {}))\n", quoted(s)));
    }
    for r in MAC_READ {
        p.push_str(&format!("(allow file-read* (subpath {}))\n", quoted(r)));
    }
    p.push_str("(allow file-read-metadata)\n(allow file* (literal \"/dev/null\") (literal \"/dev/urandom\") (literal \"/dev/random\"))\n");
    for f in folders.list() {
        p.push_str(&format!("(allow file* (subpath {}))\n", quoted(&f)));
    }
    if network {
        p.push_str("(allow network*)\n(allow mach-lookup (global-name \"com.apple.dnssd.service\"))\n");
    }
    p
}
