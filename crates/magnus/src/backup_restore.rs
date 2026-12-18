//! `magnus restore`, a piece at a time: the backup checked, then its events
//! put back as they are read again (`backup_file`), and the rest after.
use super::*;

/// `magnus restore`: a backup into an empty event log and an empty vault.
pub async fn restore(cfg: &Config, admin_url: &str, from: &Path) -> Result<(usize, i64)> {
    let cfg_c = cfg.clone();
    let from_p = from.to_path_buf();
    type Checked = (Value, usize, i64, XChaCha20Poly1305, crate::person_stores::Erased);
    let (v, n, last, cipher, erased) = tokio::task::spawn_blocking(move || -> Result<Checked> {
        let cipher = key(&cfg_c, false)?;
        // Everything but the events, which are read again as they are put back.
        let (mut v, n, last) = check_file(&cipher, &from_p)?;
        // A backup that could not be rewritten after a removal (an erasure)
        // still holds what was removed: it is left out here too, from every
        // store that holds a person (#195, `person_stores`).
        let erased = crate::person_stores::for_restore(&cfg_c, &from_p)?;
        crate::person_stores::drop_erased(&mut v, &erased)?;
        Ok((v, n, last, cipher, erased))
    })
    .await??;
    let devices = crate::person_stores::devices_file(&v)?;
    let devices_path = crate::devices::file(&cfg.server.state_dir);
    let devices_dir = devices_path.parent().map(Path::to_path_buf).unwrap_or_else(|| cfg.server.state_dir.clone());
    let old_devices = std::fs::read(&devices_path).ok();
    let vault_dir = cfg.server.state_dir.join("vault");
    if vault_dir.join("secrets.json").exists() || vault_dir.join("sealed").exists() || vault_dir.join("revoking.json").exists() {
        bail!("{} already holds vault state; restore into an empty state directory", vault_dir.display());
    }
    crate::log::migrate(admin_url, &cfg.database.url, None).await?;
    let admin = crate::log::connect(admin_url).await?;
    let mut db = admin;
    // No kernel may run on the log while it is restored: it would keep its
    // empty state and its vault key, and write over the restored ones.
    crate::log::hold(&db).await.context("a kernel is running on this event log; stop it before restoring")?;
    let tx = db.transaction().await?;
    let have: i64 = tx.query_one("SELECT (SELECT count(*) FROM public.events) + (SELECT count(*) FROM public.content)", &[]).await?.get(0);
    if have > 0 {
        bail!("the event log and its content already hold {have} rows; restore into empty ones");
    }
    let (rows_tx, mut rows) = tokio::sync::mpsc::channel::<Value>(DUMP_QUEUE_ROWS);
    let from_p = from.to_path_buf();
    let reader = tokio::task::spawn_blocking(move || {
        crate::backup_file::read(&cipher, &from_p, |p| match p {
            crate::backup_file::Part::Event(mut e) => {
                crate::person_stores::drop_event_content(&mut e, &erased);
                rows_tx.blocking_send(e).map_err(|_| anyhow::anyhow!("the restore stopped"))
            }
            crate::backup_file::Part::Header(_) => Ok(()),
        })
    });
    while let Some(e) = rows.recv().await {
        let at = chrono::DateTime::parse_from_rfc3339(e["at"].as_str().unwrap_or_default())?.with_timezone(&chrono::Utc);
        tx.execute(
            "INSERT INTO public.events (seq, at, kind, actor, run_id, body) OVERRIDING SYSTEM VALUE VALUES ($1, $2, $3, $4, $5, $6)",
            &[&e["seq"].as_i64(), &at, &e["kind"].as_str(), &e["actor"].as_str(), &e["run_id"].as_str(), &e["body"]],
        )
        .await?;
        if !e["content"].is_null() {
            let salt_hex = e["salt"].as_str().filter(|s| !s.is_empty()).with_context(|| format!("event {} has no salt", e["seq"]))?;
            let salt = hex::decode(salt_hex).with_context(|| format!("event {} has invalid salt", e["seq"]))?;
            tx.execute("INSERT INTO public.content (seq, salt, body) VALUES ($1, $2, $3)", &[&e["seq"].as_i64(), &salt, &e["content"]]).await?;
        }
    }
    reader.await?.context("read the backup again")?;
    if last > 0 {
        tx.execute("SELECT setval(pg_get_serial_sequence('public.events', 'seq'), $1)", &[&last]).await?;
    }
    // The backup does not say whose each row is; the events do.
    tx.batch_execute(crate::log::CONTENT_OWNERS).await?;
    tx.batch_execute(crate::shared::missions::OPEN_WEB_OWNERS).await?;
    tx.batch_execute(&crate::knowledge_owner::owners_sql()).await?;
    // The vault first, then the log's commit: a vault that cannot be
    // written leaves the log empty, so the restore can be run again; a
    // commit that fails takes the written vault back out.
    let write_vault = || -> Result<()> {
        std::fs::create_dir_all(&vault_dir)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&vault_dir, std::fs::Permissions::from_mode(0o700))?;
        crate::vault::write_private(&vault_dir.join("key"), &B64.decode(v["vault"]["key"].as_str().unwrap_or_default())?)?;
        crate::vault::write_private(&vault_dir.join("secrets.json"), v["vault"]["secrets"].as_str().unwrap_or("{}").as_bytes())?;
        // The paired devices, so a paired computer is not refused after a
        // restore until it is paired again.
        if let Some(d) = &devices {
            std::fs::create_dir_all(&devices_dir)?;
            std::fs::set_permissions(&devices_dir, std::fs::Permissions::from_mode(0o700))?;
            crate::vault::write_private(&devices_path, d)?;
        }
        Ok(())
    };
    // The databases the server depends on, while the log's transaction is
    // still open: one that cannot be put back leaves the log empty, so the
    // restore can be run again (#296).
    let (c, w) = (cfg.clone(), v.clone());
    tokio::task::spawn_blocking(move || restore_databases(&c, &w)).await??;
    let (c, w) = (cfg.clone(), v.clone());
    tokio::task::spawn_blocking(move || crate::shared::unpack_files(&c, &w)).await??;
    // The accounts tables likewise (#466), without a session: emptied and
    // loaded on their own connection (a data load cannot run inside the
    // log's transaction, and must not meet rows a run before it left),
    // while the log's transaction is still open.
    crate::person_stores::put_back_accounts(cfg, &v).await?;
    let old_key = std::fs::read(vault_dir.join("key")).ok();
    let undo = || {
        let _ = std::fs::remove_file(vault_dir.join("secrets.json"));
        match &old_devices {
            Some(d) => {
                let _ = crate::vault::write_private(&devices_path, d);
            }
            None => {
                let _ = std::fs::remove_file(&devices_path);
            }
        }
        match &old_key {
            Some(k) => {
                let _ = crate::vault::write_private(&vault_dir.join("key"), k);
            }
            None => {
                let _ = std::fs::remove_file(vault_dir.join("key"));
            }
        }
    };
    if let Err(e) = write_vault() {
        undo();
        return Err(e.context("write the restored vault"));
    }
    if let Err(e) = tx.commit().await {
        undo();
        return Err(anyhow::Error::from(e).context("commit the restored log"));
    }
    Ok((n, last))
}
