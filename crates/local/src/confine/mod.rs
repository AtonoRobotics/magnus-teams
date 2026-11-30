//! OS-specific process confinement for `magnus-local`:
//! - Linux (`linux.rs`): `bwrap` namespaces + read-only `/usr` + explicit folder binds.
//! - macOS (`macos.rs`): `sandbox-exec` Seatbelt profile with `(deny default)`.
//! - Windows (`windows.rs`): Job Object (`KILL_ON_JOB_CLOSE`, active-process cap,
//!   clipboard/UI restrictions) + stripped privileges + isolated sandbox home.

pub(crate) mod linux;
pub(crate) mod macos;
pub(crate) mod windows;

#[cfg(any(target_os = "linux", test))]
pub(crate) use linux::bubblewrap_args;
#[cfg(any(target_os = "macos", test))]
pub(crate) use macos::seatbelt_profile;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Folders;
    use base64::Engine;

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
    fn windows_plan_enforces_job_limits_ui_restrictions_isolated_profile_and_network_guard() {
        let (d, f) = folders();
        let real = d.path().canonicalize().unwrap();
        let offline = windows::build_plan("Get-ChildItem", &real, &f, "C:\\Windows", false);
        assert_eq!(offline.job_limits & windows::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, windows::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE);
        assert_eq!(offline.job_limits & windows::JOB_OBJECT_LIMIT_ACTIVE_PROCESS, windows::JOB_OBJECT_LIMIT_ACTIVE_PROCESS);
        assert_eq!(offline.ui_restrictions & windows::JOB_OBJECT_UILIMIT_READCLIPBOARD, windows::JOB_OBJECT_UILIMIT_READCLIPBOARD);
        assert_eq!(offline.max_active_processes, windows::WINDOWS_MAX_ACTIVE_PROCESSES);
        assert!(offline.env["USERPROFILE"].starts_with(&real.display().to_string()), "USERPROFILE leaked outside granted folder: {:?}", offline.env);
        assert_eq!(offline.env.get("HTTPS_PROXY").map(String::as_str), Some("http://127.0.0.1:1"));

        let encoded = offline.args.last().unwrap();
        let raw = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap();
        let utf16: Vec<u16> = raw.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
        let script = String::from_utf16(&utf16).unwrap();
        assert!(script.contains("DefaultWebProxy"), "offline command lacked proxy sinkhole: {script}");
        assert!(script.contains("Get-ChildItem"));

        let online = windows::build_plan("Invoke-RestMethod https://example.com", &real, &f, "C:\\Windows", true);
        assert!(!online.env.contains_key("HTTPS_PROXY"));
    }
}
