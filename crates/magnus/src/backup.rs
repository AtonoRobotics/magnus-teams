//! Backups of the event log and the vault (K10): one encrypted file each
//! time, made on a schedule and on the owner's request, each one restored
//! in memory as soon as it is written (every event replayed, every secret
//! decrypted) so a backup that would not restore is known at once. Kept no
//! longer than `keep_days` (the record: key-store backups no longer than the
//! legal deletion deadline). `magnus restore` puts one back into an empty
//! database and state directory.
//!
//! The file is XChaCha20-Poly1305 under the backup key (`[backup] key_file`),
//! which is not the vault's key, written and read a chunk at a time
//! (`backup_file`). Whoever holds the file and that key holds
//! the server's history and secrets, so the key belongs off the server.

use crate::config::Config;
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::{bail, Context, Result};
use base64::Engine;
use chacha20poly1305::{aead::Aead, KeyInit, XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const MAGIC_V1: &[u8] = b"MAGNUS-BACKUP-1\n";
const FORMAT_V1: &str = "magnus-backup/1";
/// Rows of the log on their way from the database to the backup file, at most.
const DUMP_QUEUE_ROWS: usize = 256;
/// The field that holds the shared projects' files (`shared::pack_files`), named so since format 1.
pub(crate) const SHARED_FILES: &str = "team_files";
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

#[path = "backup_restore.rs"]
mod restoring;
pub use restoring::restore;

fn key(cfg: &Config, create: bool) -> Result<XChaCha20Poly1305> {
    let path = cfg.backup_key_file();
    if create {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        let mut k = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut k);
        #[cfg(unix)]
        let open = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&path)
        };
        #[cfg(not(unix))]
        let open = std::fs::OpenOptions::new().create_new(true).write(true).open(&path);
        match open {
            Ok(mut f) => {
                use std::io::Write;
                let res = (|| -> Result<()> {
                    f.write_all(&k)?;
                    f.sync_all()?;
                    Ok(())
                })();
                if let Err(e) = res {
                    let _ = std::fs::remove_file(&path);
                    return Err(e);
                }
                if let Some(d) = path.parent() {
                    if let Ok(dir) = std::fs::File::open(d) {
                        let _ = dir.sync_all();
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    } else if !path.exists() {
        bail!("no backup key at {}: put the key kept with the backups there", path.display());
    }
    let k = std::fs::read(&path).with_context(|| format!("read the backup key {}", path.display()))?;
    anyhow::ensure!(k.len() == 32, "the backup key is not 32 bytes");
    XChaCha20Poly1305::new_from_slice(&k).map_err(|_| anyhow::anyhow!("backup key"))
}

/// A format 1 backup, written by releases before 2026-12-17 (and by tests,
/// to show those still read): one sealed document.
#[cfg(test)]
pub(crate) fn seal_v1(cipher: &XChaCha20Poly1305, plain: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let ct = cipher.encrypt(XNonce::from_slice(&nonce), plain).map_err(|_| anyhow::anyhow!("encrypt the backup"))?;
    Ok([MAGIC_V1, &nonce[..], &ct].concat())
}

/// A format 1 backup, whole (`backup_file` reads both formats).
pub(crate) fn open_v1(cipher: &XChaCha20Poly1305, file: &[u8]) -> Result<Value> {
    let body = file.strip_prefix(MAGIC_V1).context("not a Magnus backup")?;
    anyhow::ensure!(body.len() > 24, "the backup is truncated");
    let plain = cipher.decrypt(XNonce::from_slice(&body[..24]), &body[24..]).map_err(|_| anyhow::anyhow!("the backup does not decrypt with this key"))?;
    let v: Value = serde_json::from_slice(&plain)?;
    anyhow::ensure!(v["format"] == FORMAT_V1, "unknown backup format {}", v["format"]);
    Ok(v)
}

/// Restore a backup in memory, an event at a time: every event parses and
/// replays in order; then (`finish`) every vault secret decrypts with the
/// backed-up vault key, and the databases and other stores read back.
#[derive(Default)]
pub(crate) struct Check {
    state: crate::state::State,
    last: i64,
    events: usize,
}

impl Check {
    pub(crate) fn event(&mut self, e: &Value) -> Result<()> {
        let seq = e["seq"].as_i64().context("an event without seq")?;
        anyhow::ensure!(seq > self.last, "events out of order at {seq}");
        self.last = seq;
        self.events += 1;
        if !e["content"].is_null() {
            let salt_ok = e["salt"].as_str().filter(|s| !s.is_empty()).and_then(|s| hex::decode(s).ok()).is_some();
            anyhow::ensure!(salt_ok, "event {seq} has no valid salt");
        }
        // As the log loads it: its content put back, and a kind from a later
        // release skipped.
        let body = crate::log::join(e["body"].clone(), Some(e["content"].clone()).filter(|c| !c.is_null()));
        let Some(ev) = crate::log::parse_stored(seq, &body)? else { return Ok(()) };
        let at = chrono::DateTime::parse_from_rfc3339(e["at"].as_str().unwrap_or_default()).with_context(|| format!("event {seq} has no time"))?.with_timezone(&chrono::Utc);
        self.state.apply(&crate::log::Event { seq, at, actor: e["actor"].as_str().unwrap_or_default().into(), ev });
        Ok(())
    }

    /// The rest of the backup, `v` (with or without its events), after
    /// every event: how many there were, and the last.
    pub(crate) fn finish(self, v: &Value) -> Result<(usize, i64)> {
        let (events, last) = (self.events, self.last);
        drop(self.state);
        finish_check(v, events, last)
    }
}

/// Check a backup file of either format, a piece at a time; its document
/// without events (`backup_file::Doc`), how many events and the last.
pub(crate) fn check_file(cipher: &XChaCha20Poly1305, path: &Path) -> Result<(Value, usize, i64)> {
    let mut c = Check::default();
    let doc = crate::backup_file::read(cipher, path, |p| match p {
        crate::backup_file::Part::Event(e) => c.event(&e),
        crate::backup_file::Part::Header(_) => Ok(()),
    })?;
    let (n, last) = c.finish(&doc)?;
    Ok((doc, n, last))
}

/// Restore a whole backup document in memory (`Check`).
pub fn check(v: &Value) -> Result<(usize, i64)> {
    let mut c = Check::default();
    for e in v["events"].as_array().context("no events")? {
        c.event(e)?;
    }
    c.finish(v)
}

fn finish_check(v: &Value, events: usize, last: i64) -> Result<(usize, i64)> {
    anyhow::ensure!(v["through_seq"].as_i64() == Some(last), "the backup ends at {last}, not at {}", v["through_seq"]);
    let vk = B64.decode(v["vault"]["key"].as_str().unwrap_or_default())?;
    crate::vault::check(&vk, v["vault"]["secrets"].as_str().unwrap_or("{}"))?;
    // Each database the server depends on reads back whole (#296).
    for d in v["databases"].as_array().into_iter().flatten() {
        let name = d["name"].as_str().unwrap_or_default();
        let dump = B64.decode(d["dump"].as_str().unwrap_or_default()).with_context(|| format!("the dump of {name}"))?;
        pg_tool("pg_restore", &["--list"], &[], &dump).with_context(|| format!("the dump of {name} does not read back"))?;
    }
    // The accounts tables and the paired devices, when the backup holds
    // them (#466).
    crate::person_stores::check(v)?;
    Ok((events, last))
}

/// A database the backup holds: its name, its URL without the password (for
/// the tools' command line, which others on the machine can read), and the
/// password (given to them in the environment).
fn database(label: &str, url: &str) -> Result<(String, String, String)> {
    let mut u = url::Url::parse(url).with_context(|| format!("{label} holds a URL that does not parse"))?;
    let name = u.path().trim_start_matches('/').to_string();
    anyhow::ensure!(!name.is_empty() && u.scheme().starts_with("postgres"), "{label}: {} names no Postgres database", u.host_str().unwrap_or_default());
    let password =
        percent_encoding::percent_decode_str(u.password().unwrap_or_default()).decode_utf8().with_context(|| format!("{label}: {name} password is not UTF-8"))?.into_owned();
    u.set_password(None).map_err(|_| anyhow::anyhow!("{label}: {name} has no password to take out"))?;
    Ok((name, u.to_string(), password))
}

/// Run `pg_dump` or `pg_restore`, with `input` on its stdin; its stdout.
pub(crate) fn pg_tool(tool: &str, args: &[&str], env: &[(&str, &str)], input: &[u8]) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut child = std::process::Command::new(tool)
        .args(args)
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("run {tool}"))?;
    let mut stdin = child.stdin.take().context("stdin")?;
    let input = input.to_vec();
    let feed = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output()?;
    let _ = feed.join();
    anyhow::ensure!(out.status.success(), "{tool}: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(out.stdout)
}

/// Each configured database, dumped (custom format, no owners or grants:
/// a restore makes them the restoring role's).
fn dump_databases(cfg: &Config) -> Result<Vec<Value>> {
    cfg.backup
        .databases
        .iter()
        .map(|url| {
            let (name, dsn, password) = database("[backup] databases", url)?;
            let dump = pg_tool("pg_dump", &["--format=custom", "--no-owner", "--no-privileges", "--dbname", &dsn], &[("PGPASSWORD", &password)], &[])
                .with_context(|| format!("back up the database {name}"))?;
            Ok(json!({ "name": name, "dump": B64.encode(dump) }))
        })
        .collect()
}

/// Put each database the backup holds back, into the one `[backup]
/// databases` names with that name; all are found before any is written.
fn restore_databases(cfg: &Config, v: &Value) -> Result<usize> {
    let mut plan = Vec::new();
    for d in v["databases"].as_array().into_iter().flatten() {
        let name = d["name"].as_str().unwrap_or_default();
        let target = cfg.backup.databases.iter().map(|u| database("[backup] databases", u)).collect::<Result<Vec<_>>>()?.into_iter().find(|(n, ..)| n == name);
        let Some((_, dsn, password)) = target else { bail!("the backup holds the database {name}, which [backup] databases does not name") };
        plan.push((name.to_string(), dsn, password, B64.decode(d["dump"].as_str().unwrap_or_default())?));
    }
    for (name, dsn, password, dump) in &plan {
        pg_tool("pg_restore", &["--clean", "--if-exists", "--no-owner", "--no-privileges", "--single-transaction", "--dbname", dsn], &[("PGPASSWORD", password)], dump)
            .with_context(|| format!("restore the database {name}"))?;
    }
    Ok(plan.len())
}

impl Kernel {
    /// Back up now: write the file, restore it in memory, record both, and
    /// drop backups older than `keep_days`.
    pub async fn back_up(&self, actor: &str) -> Result<Value> {
        let _one = backing_up().lock().await;
        // Its time is when it starts, before anything is read: an erasure
        // after this reaches it (`person_stores`), however long the dumps take.
        let made = chrono::Utc::now();
        let file = format!("magnus-{}.backup", made.format("%Y%m%dT%H%M%S%.3fZ"));
        let cfg = self.cfg.clone();
        let (cipher, dir) = tokio::task::spawn_blocking(move || -> Result<(XChaCha20Poly1305, std::path::PathBuf)> {
            let cipher = key(&cfg, true)?;
            let dir = cfg.backup_dir();
            std::fs::create_dir_all(&dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
            }
            Ok((cipher, dir))
        })
        .await??;
        let path = dir.join(&file);
        // The log goes into the file as it is read, a row at a time; the
        // rest after it (`backup_file`).
        let (rows_tx, mut rows_rx) = tokio::sync::mpsc::channel::<Value>(DUMP_QUEUE_ROWS);
        let (doc_tx, doc_rx) = tokio::sync::oneshot::channel::<Value>();
        let (c, p) = (cipher.clone(), path.clone());
        let writer = tokio::task::spawn_blocking(move || -> Result<u64> {
            let mut w = crate::backup_file::Writer::create(&c, &p)?;
            w.header(&json!(made))?;
            while let Some(e) = rows_rx.blocking_recv() {
                w.event(&e)?;
            }
            let doc = doc_rx.blocking_recv().context("the backup was given up")?;
            w.finish(&doc)
        });
        let dumped = match self.log.dump_each(&self.cfg.database.url, rows_tx).await {
            Ok(d) => d,
            Err(e) => {
                drop(doc_tx);
                // The writer's own failure, when it stopped first, is the reason.
                return Err(match writer.await {
                    Ok(Err(w)) => w.context("write the backup"),
                    _ => e,
                });
            }
        };
        let (vault_key, secrets) = self.vault.raw()?;
        let cfg = self.cfg.clone();
        let databases = tokio::task::spawn_blocking(move || dump_databases(&cfg)).await??;
        // Every other store that holds a person (`person_stores`).
        let accounts = crate::person_stores::take_accounts(&self.cfg).await?;
        let devices = crate::person_stores::take_devices(&self.cfg)?;
        let cfg = self.cfg.clone();
        let shared_files = tokio::task::spawn_blocking(move || crate::shared::pack_files(&cfg)).await??;
        let dbs = databases.len();
        // Each part moved in, not copied (as `json!` would).
        let doc = Value::Object(
            [
                ("made_at", json!(made)),
                ("through_seq", json!(dumped.through_seq)),
                ("scrubbed_through", json!(dumped.scrubbed_through)),
                ("vault", json!({ "key": B64.encode(vault_key), "secrets": secrets })),
                ("databases", Value::Array(databases)),
                ("accounts", accounts),
                ("devices", devices),
                (SHARED_FILES, Value::Array(shared_files)),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        );
        let accounts = if doc.get("accounts").is_some() { ", the accounts tables read back" } else { "" };
        doc_tx.send(doc).map_err(|_| anyhow::anyhow!("the backup's writer stopped"))?;
        let byte_len = usize::try_from(writer.await??)?;
        let (through, events) = (dumped.through_seq, dumped.events);
        self.emit(actor, Ev::BackupMade { file: file.clone(), through_seq: through, events, bytes: byte_len }).await?;
        // The restore test, on the file as written, a piece at a time.
        let checked = tokio::task::spawn_blocking(move || check_file(&cipher, &path).map(|(_, n, last)| (n, last))).await.map_err(anyhow::Error::from).and_then(|r| r);
        // What the backup read and freed goes back to the system, or the
        // server keeps it, and grows by it with every backup (`memory`).
        let held = crate::memory::resident_bytes();
        crate::memory::give_back();
        tracing::info!("backup {file}: memory given back, {:?} -> {:?} bytes resident", held, crate::memory::resident_bytes());
        let (ok, detail) = match &checked {
            Ok((n, last)) => (true, format!("restored in memory: {n} events through {last}, every secret decrypts, {dbs} databases read back{accounts}")),
            Err(e) => (false, format!("{e:#}")),
        };
        self.emit("kernel", Ev::BackupChecked { file: file.clone(), ok, detail: detail.clone() }).await?;
        let dir_for_prune = dir.clone();
        let keep_days = self.backup_keep_days();
        let removed = tokio::task::spawn_blocking(move || prune(&dir_for_prune, keep_days)).await??;
        // Off host, when a destination is configured: the directory as it
        // is now, pruned; a failed copy is recorded, not a failed backup.
        let (copied, copy_detail) = match self.cfg.backup.copy_to.clone().filter(|d| !d.trim().is_empty()) {
            Some(dest) => {
                let (ok, detail) = mirror(&dir, &dest, self.cfg.backup.copy_timeout_secs).await;
                self.emit("kernel", Ev::BackupCopied { file: file.clone(), ok, detail: detail.clone() }).await?;
                (Some(ok), Some(detail))
            }
            None => (None, None),
        };
        Ok(json!({
            "file": file, "through_seq": through, "events": events, "bytes": byte_len,
            "restored": ok, "detail": detail, "removed": removed, "copied": copied, "copy_detail": copy_detail,
        }))
    }
}

/// Mirror the backups directory to the configured off-host destination
/// (#297): rsync, deletions included so a pruned backup leaves there too.
/// Whether it held, and why not.
pub(crate) async fn mirror(dir: &Path, dest: &str, timeout_secs: u32) -> (bool, String) {
    if dest.trim().starts_with('-') {
        return (false, format!("invalid backup copy destination {dest:?}"));
    }
    let from = format!("{}/", dir.display());
    let mut cmd = tokio::process::Command::new("rsync");
    cmd.args(["-a", "--delete", "--", &from, dest]).kill_on_drop(true);
    let run = cmd.output();
    let out = match tokio::time::timeout(std::time::Duration::from_secs(timeout_secs.max(1) as u64), run).await {
        Err(_) => return (false, format!("the copy to {dest} took longer than {timeout_secs} seconds")),
        Ok(Err(e)) => return (false, format!("the copy to {dest} would not start ({e:#})")),
        Ok(Ok(out)) => out,
    };
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect::<String>();
        return (false, format!("the copy to {dest} failed ({})", if why.is_empty() { out.status.to_string() } else { why }));
    }
    let dir_owned = dir.to_path_buf();
    let n = tokio::task::spawn_blocking(move || std::fs::read_dir(&dir_owned).map(|d| d.count()).unwrap_or(0)).await.unwrap_or(0);
    (true, format!("mirrored {n} files to {dest}"))
}

impl Kernel {
    /// Take removed content out of every backup kept, so a removed item is
    /// gone from the backups when it is gone from the server, not a
    /// month later. Each backup records the last removal it has had applied
    /// (`scrubbed_through`); one made before that removal is rewritten, its
    /// removed events' content and salt dropped, and encrypted again. Run
    /// after each removal, at start (for a removal cut short) and hourly
    /// while a backup could not be rewritten.
    ///
    /// A backup that cannot be read or rewritten does not stop the others;
    /// it is recorded (`BackupScrubPending`) and the scrub fails, so an
    /// erasure is not called complete while a backup still holds its
    /// content, until a later scrub rewrites it (`BackupsScrubbed`) (#195).
    pub async fn scrub_backups(&self) -> Result<usize> {
        let removals = self.log.removals().await?;
        let erasures = self.log.of_kinds(&["person_erased"], i64::MAX).await?;
        // Every store that holds a person, not only the log's content: an
        // erasure that removed no content still takes their login, vault
        // entries and devices out of the backups (`person_stores`).
        let erased = self.erased().await?;
        if erased.is_empty() {
            return Ok(0);
        }
        let mut markers: Vec<i64> = removals.iter().map(|r| r.0).chain(erasures.iter().map(|e| e.0)).collect();
        markers.sort_unstable();
        markers.dedup();
        let latest = markers.last().copied().unwrap_or(0);
        // With no scrub left pending, every backup has had the removals up
        // to the one before the latest.
        let before = markers.iter().rev().nth(1).copied().unwrap_or(0);
        let dir = self.cfg.backup_dir();
        // A directory backups were made in that is gone now (a disk not
        // mounted) is not one without backups: they are only out of reach.
        let made = self.read(|s| s.server_ops.last_backup().is_some() || s.server_ops.scrub_pending().is_some());
        let shown = dir.display().to_string();
        let _one = backing_up().lock().await;
        let cfg = self.cfg.clone();
        let dir_for_task = dir.clone();
        type ScrubFound = (usize, Vec<(String, i64, String)>);
        let found = tokio::task::spawn_blocking(move || -> std::result::Result<ScrubFound, String> {
            // What has been removed, where a restore of a backup that
            // could not be rewritten finds it (`restore`), and every
            // removal recorded before, in this log's history or another's.
            let gone = crate::person_stores::note(&cfg, erased);
            let files = match try_list(&dir_for_task) {
                Ok(files) => files,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && !made => vec![],
                Err(e) => return Err(format!("the backups directory {} cannot be read: {e}", dir_for_task.display())),
            };
            let cipher = match key(&cfg, false) {
                Ok(c) => c,
                Err(e) => return Ok((0, files.into_iter().map(|(name, _)| (name, 0, format!("{e:#}"))).collect())),
            };
            let mut rewritten = 0;
            let mut left: Vec<(String, i64, String)> = vec![];
            for (name, _) in files {
                let mut done = 0;
                match scrub_one(&cipher, &dir_for_task.join(&name), &gone, latest, &mut done) {
                    Ok(true) => rewritten += 1,
                    Ok(false) => {}
                    Err(e) => left.push((name, done, format!("{e:#}"))),
                }
            }
            Ok((rewritten, left))
        })
        .await?;
        let (rewritten, mut left) = match found {
            Ok(found) => found,
            // Not looked at, so not rewritten: whatever they held, they
            // still hold. The backups already pending stay so; with none,
            // the directory is, for the latest removal.
            Err(detail) => {
                let (from, files) = self.read(|s| s.server_ops.scrub_pending().map(|p| (p.from, p.files.clone()))).filter(|(_, f)| !f.is_empty()).unwrap_or((before, vec![shown]));
                (0, files.into_iter().map(|f| (f, from, detail.clone())).collect())
            }
        };
        let copy_to = self.cfg.backup.copy_to.clone().filter(|d| !d.trim().is_empty());
        let had_pending = self.read(|s| s.server_ops.scrub_pending().is_some());
        if left.is_empty() {
            if let Some(dest) = copy_to.filter(|_| rewritten > 0 || had_pending) {
                let (ok, detail) = mirror(&dir, &dest, self.cfg.backup.copy_timeout_secs).await;
                if !ok {
                    left.push((format!("off-host:{dest}"), before, detail));
                }
            }
        }
        if left.is_empty() {
            if had_pending {
                self.emit("kernel", Ev::BackupsScrubbed { through: latest }).await?;
            }
            return Ok(rewritten);
        }
        let from = left.iter().map(|l| l.1).min().unwrap_or(0);
        let files: Vec<String> = left.iter().map(|l| l.0.clone()).collect();
        let detail = left.iter().map(|(f, _, e)| format!("{f}: {e}")).collect::<Vec<_>>().join("; ");
        // Once per change, not at every retry.
        let same = self.read(|s| s.server_ops.scrub_pending().is_some_and(|p| (p.from, p.through, &p.files) == (from, latest, &files)));
        if !same {
            self.emit("kernel", Ev::BackupScrubPending { from, through: latest, files: files.clone(), detail: detail.clone() }).await?;
        }
        bail!("{} backups still hold removed content: {detail}", files.len())
    }
}

/// Take everything erased out of one backup, every store that holds a
/// person (`person_stores`), and mark it as having had the removals
/// through `latest`; whether it was rewritten. `done` is the last removal
/// it had, once it is read.
///
/// A piece at a time: read once to see whether anything goes, and only
/// then written again beside it and put in its place (in format 2).
fn scrub_one(cipher: &XChaCha20Poly1305, path: &Path, erased: &crate::person_stores::Erased, latest: i64, done: &mut i64) -> Result<bool> {
    use crate::backup_file::Part;
    let mut drops = false;
    let mut doc = crate::backup_file::read(cipher, path, |p| {
        if let Part::Event(mut e) = p {
            drops |= crate::person_stores::drop_event_content(&mut e, erased);
        }
        Ok(())
    })?;
    *done = doc["scrubbed_through"].as_i64().unwrap_or(0);
    drops |= crate::person_stores::drop_erased(&mut doc, erased)?;
    if !drops && *done >= latest {
        return Ok(false);
    }
    doc["scrubbed_through"] = json!(latest.max(*done));
    let mut w = crate::backup_file::Writer::create(cipher, path)?;
    crate::backup_file::read(cipher, path, |p| match p {
        Part::Header(h) => w.header(&h["made_at"]),
        Part::Event(mut e) => {
            crate::person_stores::drop_event_content(&mut e, erased);
            w.event(&e)
        }
    })?;
    w.finish(&doc)?;
    Ok(true)
}

/// A backup file as it reads under the backup key, whole, its events in it.
#[cfg(test)]
pub(crate) fn read(cfg: &Config, path: &Path) -> Result<Value> {
    let mut events = vec![];
    let mut doc = crate::backup_file::read(&key(cfg, false)?, path, |p| {
        if let crate::backup_file::Part::Event(e) = p {
            events.push(e);
        }
        Ok(())
    })?;
    doc["events"] = Value::Array(events);
    Ok(doc)
}

pub(crate) fn backing_up() -> &'static tokio::sync::Mutex<()> {
    static M: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    M.get_or_init(Default::default)
}

/// Backups past their keeping time, by the time in their name.
pub(crate) fn prune(dir: &Path, keep_days: u32) -> Result<Vec<String>> {
    let cutoff = chrono::Utc::now() - chrono::Duration::days(keep_days as i64);
    let mut removed = vec![];
    if !dir.exists() {
        return Ok(removed);
    }
    for e in std::fs::read_dir(dir)? {
        let name = e?.file_name().to_string_lossy().to_string();
        let Some(t) = made_at(&name) else { continue };
        if t < cutoff {
            std::fs::remove_file(dir.join(&name))?;
            removed.push(name);
        }
    }
    Ok(removed)
}

/// When the newest backup in `dir` was made, by its name.
fn newest(dir: &Path) -> Option<chrono::DateTime<chrono::Utc>> {
    list(dir).iter().filter_map(|(n, _)| made_at(n)).max()
}

fn made_at(name: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let ts = name.strip_prefix("magnus-")?.strip_suffix(".backup")?;
    chrono::NaiveDateTime::parse_from_str(ts, "%Y%m%dT%H%M%S%.3fZ").ok().map(|t| t.and_utc())
}

/// Back up every `every_hours`, counted from the last backup, so a restart
/// (an update, a crash) does not put the next one off; a first backup soon
/// after the first start. Old backups are dropped on every round, whether
/// or not a new one could be made.
pub fn schedule(k: Arc<Kernel>) {
    let every = k.cfg.backup.every_hours;
    let dir = k.cfg.backup_dir();
    let fallback_secs = k.cfg.backup.fallback_wait_secs;
    let retry_secs = k.cfg.backup.retry_wait_secs;
    // The window is read each round: an admin may change it (`retention.rs`).
    tokio::spawn(async move {
        {
            let _one = backing_up().lock().await;
            if let Err(e) = prune(&dir, k.backup_keep_days()) {
                tracing::error!("dropping old backups: {e:#}");
            }
        }
        if every == 0 {
            return;
        }
        let period = chrono::Duration::hours(every as i64);
        loop {
            let wait = next_wait(newest(&dir), chrono::Utc::now(), period, fallback_secs);
            tokio::time::sleep(wait).await;
            if let Err(e) = k.back_up("kernel:backup").await {
                tracing::error!("scheduled backup: {e:#}");
            }
            {
                let _one = backing_up().lock().await;
                if let Err(e) = prune(&dir, k.backup_keep_days()) {
                    tracing::error!("dropping old backups: {e:#}");
                }
            }
            // A failing backup is tried again after the configured wait,
            // not at once.
            if let Some(wait) = retry_wait(newest(&dir), chrono::Utc::now(), period, retry_secs) {
                tokio::time::sleep(wait).await;
            }
        }
    });
}

/// How long before the next scheduled backup: from the last backup, or soon
/// after the first start when there is none yet.
fn next_wait(newest: Option<chrono::DateTime<chrono::Utc>>, now: chrono::DateTime<chrono::Utc>, period: chrono::Duration, fallback_secs: u32) -> std::time::Duration {
    let wait = match newest {
        Some(at) => (at + period - now).max(chrono::Duration::seconds(60)),
        None => chrono::Duration::minutes(10).min(period),
    };
    to_std_or(wait, fallback_secs)
}

/// How long after this round before the next, when the round left no fresh
/// backup behind: the configured retry wait, else nothing.
fn retry_wait(newest: Option<chrono::DateTime<chrono::Utc>>, now: chrono::DateTime<chrono::Utc>, period: chrono::Duration, retry_secs: u32) -> Option<std::time::Duration> {
    let stale = newest.is_none_or(|at| now - at > period);
    stale.then(|| std::time::Duration::from_secs(retry_secs as u64))
}

/// A chrono wait as the sleeper takes it, or the configured fallback when it
/// cannot be converted.
fn to_std_or(wait: chrono::Duration, fallback_secs: u32) -> std::time::Duration {
    wait.to_std().unwrap_or(std::time::Duration::from_secs(fallback_secs as u64))
}

/// The backups as the owner's Settings and the admin's Operations show
/// them: where, how often, how long kept, the latest and whether it
/// restored, the off-host copy, and backups still holding removed content.
pub fn status(k: &Kernel) -> Value {
    let dir = k.cfg.backup_dir();
    let files: Vec<Value> = list(&dir).into_iter().map(|(f, b)| json!({ "file": f, "bytes": b })).collect();
    let last = k.read(|s| s.server_ops.last_backup().cloned()).map(|(file, ok, detail, at)| json!({ "file": file, "restored": ok, "detail": detail, "at": at }));
    let copy = k.read(|s| s.server_ops.last_copy().cloned()).map(|(file, ok, detail, at)| json!({ "file": file, "copied": ok, "detail": detail, "at": at }));
    let c = &k.cfg.backup;
    // Backups that still hold removed content, erased people's among it (#195).
    let pending = k.read(|s| s.server_ops.scrub_pending().cloned().map(|p| json!({ "files": p.files, "detail": p.detail, "since": p.at, "erasures": s.erasures.pending() })));
    json!({ "dir": dir, "every_hours": c.every_hours, "keep_days": k.backup_keep_days(), "copy_to": c.copy_to, "on_server_disk": c.dir.is_none(), "latest": last, "copy": copy, "files": files, "scrub_pending": pending })
}

pub fn list(dir: &Path) -> Vec<(String, u64)> {
    try_list(dir).unwrap_or_default()
}

/// The backups in `dir`, or why it could not be read: a directory that is
/// missing or unreadable is not one without backups (#195).
fn try_list(dir: &Path) -> std::io::Result<Vec<(String, u64)>> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with("magnus-") && n.ends_with(".backup") {
            out.push((n, e.metadata().map(|m| m.len()).unwrap_or(0)));
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_fallback_wait_is_honoured() {
        // A wait that cannot be converted sleeps the configured fallback.
        assert_eq!(to_std_or(chrono::Duration::seconds(-1), 7), std::time::Duration::from_secs(7));
        // A wait that converts is untouched by it.
        assert_eq!(to_std_or(chrono::Duration::seconds(30), 7), std::time::Duration::from_secs(30));
    }

    #[test]
    fn configured_retry_wait_is_honoured() {
        let now = chrono::Utc::now();
        let period = chrono::Duration::hours(24);
        // No backup, or none within the period: the configured retry wait.
        assert_eq!(retry_wait(None, now, period, 120), Some(std::time::Duration::from_secs(120)));
        assert_eq!(retry_wait(Some(now - chrono::Duration::hours(25)), now, period, 120), Some(std::time::Duration::from_secs(120)));
        // A fresh backup: no retry wait at all.
        assert_eq!(retry_wait(Some(now - chrono::Duration::hours(1)), now, period, 120), None);
        // The defaults keep the old behaviour: a minute, an hour.
        let cfg = crate::config::Backup::default();
        assert_eq!(cfg.fallback_wait_secs, 60);
        assert_eq!(cfg.retry_wait_secs, 3600);
    }

    #[test]
    fn next_wait_counts_from_the_last_backup() {
        let now = chrono::Utc::now();
        let period = chrono::Duration::hours(24);
        // A backup an hour ago: about 23 hours hence.
        let wait = next_wait(Some(now - chrono::Duration::hours(1)), now, period, 60);
        assert!(wait > std::time::Duration::from_secs(22 * 3600));
        assert!(wait <= std::time::Duration::from_secs(23 * 3600));
        // None yet: soon after the first start.
        let wait = next_wait(None, now, period, 60);
        assert_eq!(wait, std::time::Duration::from_secs(600));
    }

    #[test]
    fn database_preserves_plus_and_ampersand_in_password() {
        let (name, dsn, pw) = database("[backup] databases", "postgres://magnus:a+b&c%25d@db.local:5432/magnus").unwrap();
        assert_eq!(name, "magnus");
        assert_eq!(dsn, "postgres://magnus@db.local:5432/magnus");
        assert_eq!(pw, "a+b&c%d");
    }

    #[tokio::test]
    async fn mirror_rejects_option_like_destination() {
        let dir = tempfile::tempdir().unwrap();
        let (ok, detail) = mirror(dir.path(), "--rsh=sh", 5).await;
        assert!(!ok);
        assert!(detail.contains("invalid"), "{detail}");
    }

    #[test]
    fn check_rejects_content_event_without_valid_salt() {
        let doc = json!({
            "format": FORMAT_V1,
            "through_seq": 1,
            "events": [{
                "seq": 1,
                "at": "2026-12-10T00:00:00Z",
                "kind": "failed",
                "actor": "kernel",
                "run_id": null,
                "body": { "kind": "failed", "run": "r1" },
                "salt": null,
                "content": { "reason": "boom" }
            }],
            "vault": { "key": B64.encode([0u8; 32]), "secrets": "{}" }
        });
        assert!(check(&doc).is_err());
    }
}
