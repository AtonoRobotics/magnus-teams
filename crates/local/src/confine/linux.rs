//! Linux bubblewrap (`bwrap`) confinement arguments.
#![cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]

use crate::Folders;
use std::path::Path;

const SYSTEM_ROOTS: &[&str] = &["/bin", "/sbin", "/lib", "/lib64"];
/// What a command needs to find a host and trust it, and nothing else of `/etc`.
const NET_FILES: &[&str] = &["/etc/resolv.conf", "/etc/hosts", "/etc/ssl", "/etc/ca-certificates", "/etc/nsswitch.conf"];

pub(crate) fn bubblewrap_args(cwd: &Path, folders: &Folders, command: &str, network: bool) -> Vec<String> {
    let mut a: Vec<String> =
        ["--unshare-all", "--die-with-parent", "--new-session", "--ro-bind", "/usr", "/usr", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/run"]
            .map(String::from)
            .to_vec();
    for root in SYSTEM_ROOTS {
        match std::fs::read_link(root) {
            Ok(target) => a.extend(["--symlink".to_string(), target.display().to_string(), root.to_string()]),
            Err(_) if Path::new(root).exists() => a.extend(["--ro-bind".to_string(), root.to_string(), root.to_string()]),
            Err(_) => {}
        }
    }
    if network {
        a.push("--share-net".to_string());
        for f in NET_FILES {
            a.extend(["--ro-bind-try".to_string(), f.to_string(), f.to_string()]);
        }
    }
    for f in folders.list() {
        a.extend(["--bind".to_string(), f.clone(), f]);
    }
    a.extend(["--chdir".to_string(), cwd.display().to_string(), "--".to_string(), "/bin/sh".to_string(), "-c".to_string(), command.to_string()]);
    a
}
