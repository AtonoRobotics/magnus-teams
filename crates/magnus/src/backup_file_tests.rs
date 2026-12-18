use super::*;
use chacha20poly1305::KeyInit;

fn cipher() -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(&[7u8; 32].into())
}

fn doc() -> Value {
    json!({ "made_at": "2026-12-17T00:00:00Z", "through_seq": 3000, "scrubbed_through": 12,
        "vault": { "key": "k", "secrets": "{}" }, "databases": [], "accounts": null, "devices": {}, "team_files": [] })
}

fn event(seq: i64) -> Value {
    json!({ "seq": seq, "at": "2026-12-17T00:00:00Z", "kind": "notice", "body": { "pad": "x".repeat(700) }, "content": null, "salt": null })
}

fn write(path: &Path, n: i64) -> u64 {
    let mut w = Writer::create(&cipher(), path).unwrap();
    w.header(&json!("2026-12-17T00:00:00Z")).unwrap();
    for seq in 1..=n {
        w.event(&event(seq)).unwrap();
    }
    w.finish(&doc()).unwrap()
}

fn read_all(path: &Path) -> Result<(Vec<Value>, Value)> {
    let mut events = vec![];
    let mut headers = 0;
    let d = read(&cipher(), path, |p| {
        match p {
            Part::Header(h) => {
                assert_eq!(events.len(), 0, "the header comes first");
                assert_eq!(h["made_at"], "2026-12-17T00:00:00Z");
                headers += 1;
            }
            Part::Event(e) => events.push(e),
        }
        Ok(())
    })?;
    assert_eq!(headers, 1);
    Ok((events, d))
}

/// Thousands of events across several chunks come back in order, with the
/// rest and the end; the file says nothing in the clear.
#[test]
fn a_backup_reads_back_a_piece_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("magnus-a.backup");
    let bytes = write(&path, 3000);
    assert!(bytes > 2 * CHUNK_BYTES as u64, "the test spans chunks: {bytes}");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), bytes);
    let raw = std::fs::read(&path).unwrap();
    assert!(!raw.windows(6).any(|w| w == b"notice"), "the file is readable");
    let (events, d) = read_all(&path).unwrap();
    assert_eq!(events.len(), 3000);
    assert!(events.iter().enumerate().all(|(i, e)| e["seq"] == json!(i + 1)));
    assert_eq!((d["format"].clone(), d["through_seq"].clone(), d["scrubbed_through"].clone(), d["events"].clone()), (json!(FORMAT), json!(3000), json!(12), Value::Null));
    assert_eq!(d["vault"]["key"], "k");
}

/// A changed byte, a missing last chunk, or a chunk from another file: none opens.
#[test]
fn a_changed_or_cut_backup_does_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("magnus-a.backup");
    write(&path, 3000);
    let raw = std::fs::read(&path).unwrap();
    let mut changed = raw.clone();
    changed[raw.len() / 2] ^= 1;
    std::fs::write(&path, &changed).unwrap();
    assert!(read_all(&path).is_err(), "a changed byte read");
    // Cut after the first chunk: the rest, and the end, are missing.
    let first = MAGIC.len() + NONCE_PREFIX_BYTES;
    let len = u32::from_le_bytes(raw[first + 1..first + 5].try_into().unwrap()) as usize;
    std::fs::write(&path, &raw[..first + 5 + len]).unwrap();
    assert!(read_all(&path).unwrap_err().to_string().contains("cut off"));
    // The first chunk marked as the last does not open: the flag is sealed.
    let mut last = raw[..first + 5 + len].to_vec();
    last[first] = LAST;
    std::fs::write(&path, &last).unwrap();
    assert!(read_all(&path).is_err(), "a chunk marked last read");
}

/// A backup given up part way leaves nothing: no file, no temporary one.
#[test]
fn a_backup_given_up_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("magnus-a.backup");
    let mut w = Writer::create(&cipher(), &path).unwrap();
    w.header(&json!("2026-12-17T00:00:00Z")).unwrap();
    w.event(&event(1)).unwrap();
    drop(w);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// A backup made before format 2 still reads, whole, the same way.
#[test]
fn a_format_1_backup_still_reads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("magnus-a.backup");
    let mut v1 = doc();
    v1["format"] = json!("magnus-backup/1");
    v1["events"] = json!([event(1), event(2)]);
    std::fs::write(&path, crate::backup::seal_v1(&cipher(), &serde_json::to_vec(&v1).unwrap()).unwrap()).unwrap();
    let (events, d) = read_all(&path).unwrap();
    assert_eq!(events, vec![event(1), event(2)]);
    assert_eq!((d["format"].clone(), d["through_seq"].clone(), d.get("events").is_none()), (json!("magnus-backup/1"), json!(3000), true));
}

/// An end that does not count the events read is refused.
#[test]
fn an_end_that_miscounts_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("magnus-a.backup");
    let mut w = Writer::create(&cipher(), &path).unwrap();
    w.header(&json!("2026-12-17T00:00:00Z")).unwrap();
    w.event(&event(1)).unwrap();
    w.events = 2;
    w.finish(&doc()).unwrap();
    assert!(read_all(&path).unwrap_err().to_string().contains("not the 2 it says"));
}
