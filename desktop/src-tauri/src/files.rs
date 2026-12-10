//! Which server calls deliver a file the person keeps: the app fetches only
//! these as bytes, to show or to save in their Downloads folder.
use crate::{allowed, Res};

pub(crate) fn file_path(path: &str) -> Res<()> {
    allowed(path)?;
    let route = path.split('?').next().unwrap_or_default();
    let parts: Vec<&str> = route.trim_start_matches('/').split('/').collect();
    let named = |i: usize| parts.get(i).is_some_and(|p| !p.is_empty());
    let output = parts.len() == 5 && parts[1] == "tasks" && parts[3] == "outputs";
    let library = parts.len() == 3 && parts[1] == "files" && named(2);
    // A shared project's file: to save, or to open in the app's editor.
    let project_file = parts.len() == 5 && parts[1] == "workspaces" && named(2) && parts[3] == "files" && named(4);
    let export = parts.len() == 6 && parts[1] == "chat" && parts[3] == "entries" && parts[5] == "export";
    // A cloud computer's file, or many of its files in one archive.
    let computer_file = parts.len() == 5 && parts[1] == "computers" && named(2) && parts[3] == "files" && parts[4] == "raw";
    let computer_export = parts.len() == 4 && parts[1] == "computers" && named(2) && parts[3] == "export";
    // A file Magnus made on one of the person's own computers.
    let local_file = parts.len() == 6 && parts[1] == "local" && parts[2] == "computers" && named(3) && parts[4] == "files" && parts[5] == "raw";
    // A document Magnus keeps, as a Word file; an export of everything made;
    // a composed answer's document in a format; an app's definition.
    let artifact_file = parts.len() == 4 && parts[1] == "artifacts" && named(2) && parts[3] == "file";
    let made_export = parts.len() == 3 && parts[1] == "exports" && named(2);
    let doc_export = parts.len() == 6 && parts[1] == "ui" && parts[2] == "docs" && named(3) && parts[4] == "export" && named(5);
    let definition = parts.len() == 4 && parts[1] == "connectors" && named(2) && parts[3] == "definition";
    if !(output || library || project_file || export || computer_file || computer_export || local_file || artifact_file || made_export || doc_export || definition) {
        return Err("not a file".into());
    }
    Ok(())
}

const MAX_DOWNLOAD_COLLISIONS: usize = 1000;

pub(crate) fn save_unique(dir: &std::path::Path, safe_name: &str, data: &[u8]) -> Res<std::path::PathBuf> {
    use std::io::Write;
    let (stem, ext) = match safe_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (safe_name.to_string(), String::new()),
    };
    for n in 0..=MAX_DOWNLOAD_COLLISIONS {
        let candidate = if n == 0 { safe_name.to_string() } else { format!("{stem} ({n}){ext}") };
        let target = dir.join(candidate);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(mut f) => {
                f.write_all(data).map_err(|e| format!("save {}: {e}", target.display()))?;
                return Ok(target);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("save {}: {e}", target.display())),
        }
    }
    Err("too many files with the same name in Downloads".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_unique_never_overwrites_existing_files_or_dangling_symlinks() {
        let dir = std::env::temp_dir().join(format!("magnus-dl-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = save_unique(&dir, "report.txt", b"one").unwrap();
        assert_eq!(first, dir.join("report.txt"));
        #[cfg(unix)]
        {
            let link_target = dir.join("secret.txt");
            std::os::unix::fs::symlink(&link_target, dir.join("report (1).txt")).unwrap();
            let next = save_unique(&dir, "report.txt", b"two").unwrap();
            assert_eq!(next, dir.join("report (2).txt"));
            assert!(!link_target.exists());
        }
        #[cfg(not(unix))]
        {
            let next = save_unique(&dir, "report.txt", b"two").unwrap();
            assert_eq!(next, dir.join("report (1).txt"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_calls_that_deliver_a_file_are_fetched_as_one() {
        assert!(file_path("/v1/tasks/t1/outputs/o1").is_ok());
        assert!(file_path("/v1/files/file_1").is_ok());
        assert!(file_path("/v1/chat/th1/entries/a:t1/export").is_ok());
        assert!(file_path("/v1/chat/th1/entries/a:t1/share").is_err());
        assert!(file_path("/v1/tasks/t1").is_err());
        assert!(file_path("/v1/files").is_err());
        assert!(file_path("/v1/files/file_1/info").is_err());
        assert!(file_path("/v1/workspaces/w1/files/plan.md").is_ok(), "a shared project's file");
        assert!(file_path("/v1/workspaces/w1/files/plan.md?base=2").is_ok());
        assert!(file_path("/v1/workspaces/w1/files").is_err());
        assert!(file_path("/v1/workspaces/w1/files/").is_err());
        assert!(file_path("/v1/workspaces/w1/coedit/plan.md").is_err());
    }

    #[test]
    fn every_download_the_app_offers_is_fetched_as_a_file() {
        // Each refused with "not a file" until 2026-12-06 (the owner's Word
        // download of a document).
        assert!(file_path("/v1/artifacts/art_1/file").is_ok());
        assert!(file_path("/v1/exports/ex_1").is_ok());
        assert!(file_path("/v1/ui/docs/d1/export/pdf").is_ok());
        assert!(file_path("/v1/connectors/asana/definition").is_ok());
        assert!(file_path("/v1/artifacts/art_1").is_err(), "the JSON call is not a file");
        assert!(file_path("/v1/artifacts//file").is_err());
        assert!(file_path("/v1/exports").is_err());
    }

    #[test]
    fn a_computers_files_download_one_at_a_time_or_in_bulk() {
        assert!(file_path("/v1/computers/c1/files/raw?path=%2Fworkspace%2Fa.txt").is_ok());
        assert!(file_path("/v1/computers/c1/export?paths=%2Fworkspace%2Fnotes%2F").is_ok());
        assert!(file_path("/v1/computers/c1/export").is_ok());
        assert!(file_path("/v1/local/computers/l1/files/raw?path=%2Fhome%2Fa%2Fx.md").is_ok());
        assert!(file_path("/v1/computers/c1/files?path=%2Fworkspace%2Fa.txt").is_err(), "the JSON call is not a file");
        assert!(file_path("/v1/computers//export").is_err());
        assert!(file_path("/v1/local/computers/l1/files").is_err());
        assert!(file_path("/v1/computers/c1/screen").is_err());
    }
}
