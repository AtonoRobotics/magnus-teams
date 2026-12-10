//! OS-specific process confinement for `magnus-local`:
//! - Linux (`linux.rs`): `bwrap` namespaces + read-only `/usr` + explicit folder binds.
//! - macOS (`macos.rs`): `sandbox-exec` Seatbelt profile with `(deny default)`.
//! - Windows and other platforms: fail closed until kernel-enforced
//!   confinement (such as AppContainer on Windows) is implemented and runtime-tested.

pub(crate) mod linux;
pub(crate) mod macos;

#[cfg(any(target_os = "linux", test))]
pub(crate) use linux::bubblewrap_args;
#[cfg(any(target_os = "macos", test))]
pub(crate) use macos::seatbelt_profile;

/// Only operating systems with kernel-enforced filesystem and network
/// confinement may run `local_exec` commands. Windows fails closed until
/// AppContainer confinement is implemented and runtime-tested.
pub(crate) fn ensure_exec_supported(os: &str) -> anyhow::Result<()> {
    if matches!(os, "linux" | "macos") {
        Ok(())
    } else {
        anyhow::bail!("commands cannot be confined on {os} yet, so they do not run")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Folders;

    fn folders() -> (tempfile::TempDir, Folders) {
        let d = tempfile::tempdir().unwrap();
        let f = Folders::new(&[d.path().to_path_buf()]).unwrap();
        (d, f)
    }

    #[test]
    fn a_macos_command_gets_no_network_keychain_or_home_unless_listed() {
        let (d, f) = folders();
        let p = seatbelt_profile(&f, false);
        assert!(p.starts_with("(version 1)\n(deny default)"), "{p}");
        assert!(p.contains(&d.path().canonicalize().unwrap().display().to_string()));
        assert!(!p.contains("network"), "{p}");
        assert!(!p.contains("Keychains") && !p.contains("SecurityServer") && !p.contains("/Users"), "{p}");
        assert!(seatbelt_profile(&f, true).contains("(allow network*)"));
    }

    #[test]
    fn a_folder_name_cannot_write_its_own_rules() {
        assert_eq!(macos::quoted("/a\"b\\c"), "\"/a\\\"b\\\\c\"");
        assert_eq!(macos::quoted("/a\nb\rc"), "\"/a\\nb\\rc\"");
    }

    #[test]
    fn only_an_approved_command_shares_the_network() {
        let (d, f) = folders();
        assert!(!bubblewrap_args(d.path(), &f, "true", false).iter().any(|a| a == "--share-net"));
        let with = bubblewrap_args(d.path(), &f, "true", true);
        assert!(with.iter().any(|a| a == "--share-net"));
        assert!(with.contains(&"/etc/resolv.conf".to_string()) && !with.contains(&"/etc/passwd".to_string()));
    }

    #[test]
    fn windows_exec_fails_closed() {
        let err = ensure_exec_supported("windows").unwrap_err();
        assert!(err.to_string().contains("cannot be confined"), "{err}");
        assert!(ensure_exec_supported("freebsd").is_err());
        assert!(ensure_exec_supported("linux").is_ok());
        assert!(ensure_exec_supported("macos").is_ok());
    }
}
