//! A backup file, written and read a piece at a time, so a backup holds one
//! chunk of the log in memory, not all of it (format 2; a whole backup in
//! memory, several times over, ran the server out of memory on 2026-12-14).
//!
//! The file is `MAGIC`, a random nonce prefix, then chunks, each sealed in
//! turn (the STREAM construction: a chunk out of order, missing or cut off
//! does not open). Each chunk is one byte saying whether it is the last, its
//! sealed length and the sealed bytes. Inside is one JSON record per line:
//! `{"header": {format, made_at}}`, `{"event": row}` for each event in
//! order, `{"rest": {...}}` (the vault, databases, accounts, devices and
//! shared files: `REST`), and
//! `{"end": {events, through_seq, scrubbed_through}}`.
//!
//! A format 1 file (one sealed JSON document) still reads, whole, as it was
//! written; it is written again in format 2 when a scrub changes it.
use anyhow::{bail, Context, Result};
use chacha20poly1305::aead::stream::{DecryptorBE32, EncryptorBE32};
use chacha20poly1305::XChaCha20Poly1305;
use rand::RngCore;
use serde_json::{json, Value};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

pub(crate) const MAGIC: &[u8] = b"MAGNUS-BACKUP-2\n";
pub(crate) const FORMAT: &str = "magnus-backup/2";
/// The plaintext in each chunk but the last.
const CHUNK_BYTES: usize = 1 << 20;
/// The most one sealed chunk may hold, read back.
const MAX_SEALED_BYTES: usize = CHUNK_BYTES + 64;
/// XChaCha20's 24-byte nonce less STREAM's 5 bytes of counter and flag.
const NONCE_PREFIX_BYTES: usize = 19;
const MORE: u8 = 0;
const LAST: u8 = 1;

/// The fields of a backup other than its events: its header and end, and
/// the rest (`REST`: the vault, databases, accounts, devices, shared files), as
/// one document without `events`, in the shape `person_stores` and the
/// restore read.
pub(crate) type Doc = Value;

/// A backup being written to `<dir>/.<name>.<random>.tmp`, put in place as
/// `<dir>/<name>` by `finish`, so a backup cut short is never one.
pub(crate) struct Writer {
    enc: Option<EncryptorBE32<XChaCha20Poly1305>>,
    out: BufWriter<std::fs::File>,
    plain: Vec<u8>,
    tmp: PathBuf,
    path: PathBuf,
    bytes: u64,
    events: u64,
}

impl Writer {
    pub(crate) fn create(cipher: &XChaCha20Poly1305, path: &Path) -> Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let mut suffix = [0u8; 8];
        rand::rngs::OsRng.fill_bytes(&mut suffix);
        let name = path.file_name().and_then(|n| n.to_str()).context("a backup file name")?;
        let tmp = path.with_file_name(format!(".{name}.{}.tmp", hex::encode(suffix)));
        let file = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp).with_context(|| format!("create {}", tmp.display()))?;
        let mut prefix = [0u8; NONCE_PREFIX_BYTES];
        rand::rngs::OsRng.fill_bytes(&mut prefix);
        let mut out = BufWriter::new(file);
        out.write_all(MAGIC)?;
        out.write_all(&prefix)?;
        let enc = EncryptorBE32::from_aead(cipher.clone(), prefix.as_ref().into());
        Ok(Writer { enc: Some(enc), out, plain: Vec::with_capacity(CHUNK_BYTES * 2), tmp, path: path.to_path_buf(), bytes: (MAGIC.len() + NONCE_PREFIX_BYTES) as u64, events: 0 })
    }

    /// The header, first: when the backup was made.
    pub(crate) fn header(&mut self, made_at: &Value) -> Result<()> {
        self.record("header", &json!({ "format": FORMAT, "made_at": made_at }))
    }

    /// The next event.
    pub(crate) fn event(&mut self, e: &Value) -> Result<()> {
        self.events += 1;
        self.record("event", e)
    }

    /// One record, a line of JSON.
    fn record(&mut self, tag: &str, v: &Value) -> Result<()> {
        serde_json::to_writer(&mut self.plain, &json!({ tag: v }))?;
        self.plain.push(b'\n');
        while self.plain.len() > CHUNK_BYTES {
            let rest = self.plain.split_off(CHUNK_BYTES);
            let chunk = std::mem::replace(&mut self.plain, rest);
            let enc = self.enc.as_mut().context("the backup is finished")?;
            let sealed = enc.encrypt_next(chunk.as_slice()).map_err(|_| anyhow::anyhow!("encrypt the backup"))?;
            self.chunk(MORE, &sealed)?;
        }
        Ok(())
    }

    fn chunk(&mut self, flag: u8, sealed: &[u8]) -> Result<()> {
        self.out.write_all(&[flag])?;
        self.out.write_all(&u32::try_from(sealed.len())?.to_le_bytes())?;
        self.out.write_all(sealed)?;
        self.bytes += 5 + sealed.len() as u64;
        Ok(())
    }

    /// The rest and the end of `doc` (see `Doc`), the last chunk sealed and
    /// the file put in place; its size.
    pub(crate) fn finish(mut self, doc: &Doc) -> Result<u64> {
        let pick = |fields: &[&str]| Value::Object(fields.iter().filter_map(|f| doc.get(*f).map(|v| (f.to_string(), v.clone()))).collect());
        self.record("rest", &pick(REST))?;
        let mut end = pick(END);
        end["events"] = json!(self.events);
        self.record("end", &end)?;
        let enc = self.enc.take().context("the backup is finished")?;
        let sealed = enc.encrypt_last(self.plain.as_slice()).map_err(|_| anyhow::anyhow!("encrypt the backup"))?;
        self.chunk(LAST, &sealed)?;
        self.out.flush()?;
        self.out.get_ref().sync_all()?;
        std::fs::rename(&self.tmp, &self.path).with_context(|| format!("put {} in place", self.path.display()))?;
        if let Some(dir) = self.path.parent().and_then(|d| std::fs::File::open(d).ok()) {
            let _ = dir.sync_all();
        }
        Ok(self.bytes)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if self.enc.is_some() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// A format 2 backup, one record at a time.
struct Reader {
    dec: Option<DecryptorBE32<XChaCha20Poly1305>>,
    file: BufReader<std::fs::File>,
    plain: Vec<u8>,
    at: usize,
}

impl Reader {
    fn next(&mut self) -> Result<Option<(String, Value)>> {
        loop {
            if let Some(n) = self.plain[self.at..].iter().position(|b| *b == b'\n') {
                let line = &self.plain[self.at..self.at + n];
                self.at += n + 1;
                let v: Value = serde_json::from_slice(line).context("a backup record does not parse")?;
                let Value::Object(m) = v else { bail!("a backup record is not an object") };
                let Some((tag, v)) = m.into_iter().next() else { bail!("an empty backup record") };
                return Ok(Some((tag, v)));
            }
            let Some(dec) = self.dec.as_mut() else {
                anyhow::ensure!(self.at == self.plain.len(), "the backup ends inside a record");
                return Ok(None);
            };
            let mut head = [0u8; 5];
            self.file.read_exact(&mut head).context("the backup is cut off")?;
            let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
            anyhow::ensure!(len <= MAX_SEALED_BYTES, "a backup chunk is too long");
            let mut sealed = vec![0u8; len];
            self.file.read_exact(&mut sealed).context("the backup is cut off")?;
            let opened = match head[0] {
                MORE => dec.decrypt_next(sealed.as_slice()),
                LAST => match self.dec.take() {
                    Some(d) => d.decrypt_last(sealed.as_slice()),
                    None => bail!("the backup goes on after its end"),
                },
                _ => bail!("a backup chunk is not marked"),
            }
            .map_err(|_| anyhow::anyhow!("the backup does not decrypt with this key"))?;
            self.plain.drain(..self.at);
            self.at = 0;
            self.plain.extend_from_slice(&opened);
        }
    }
}

/// What a read hands on, in order: the header (`made_at`), then each event.
pub(crate) enum Part {
    Header(Value),
    Event(Value),
}

/// Read a backup of either format, each part to `each` in order; its
/// other fields as one document (see `Doc`). A format 2 file is checked
/// whole: its records in order, and as many events as its end says.
pub(crate) fn read(cipher: &XChaCha20Poly1305, path: &Path, mut each: impl FnMut(Part) -> Result<()>) -> Result<Doc> {
    let mut file = BufReader::new(std::fs::File::open(path).with_context(|| format!("read {}", path.display()))?);
    let mut magic = vec![0u8; MAGIC.len()];
    let n = read_up_to(&mut file, &mut magic)?;
    if n < MAGIC.len() || magic != MAGIC {
        // Format 1: one sealed document, read whole.
        drop(file);
        let mut doc = crate::backup::open_v1(cipher, &std::fs::read(path)?)?;
        let events = match doc.as_object_mut().and_then(|d| d.remove("events")) {
            Some(Value::Array(a)) => a,
            _ => bail!("no events"),
        };
        each(Part::Header(json!({ "made_at": doc["made_at"] })))?;
        for e in events {
            each(Part::Event(e))?;
        }
        return Ok(doc);
    }
    let mut prefix = [0u8; NONCE_PREFIX_BYTES];
    file.read_exact(&mut prefix).context("the backup is cut off")?;
    let dec = DecryptorBE32::from_aead(cipher.clone(), prefix.as_ref().into());
    let mut r = Reader { dec: Some(dec), file, plain: Vec::new(), at: 0 };
    let mut doc = serde_json::Map::new();
    let mut events = 0u64;
    let mut stage = 0;
    while let Some((tag, v)) = r.next()? {
        match (tag.as_str(), stage) {
            ("header", 0) => {
                anyhow::ensure!(v["format"] == FORMAT, "unknown backup format {}", v["format"]);
                each(Part::Header(json!({ "made_at": v["made_at"] })))?;
                doc.extend(v.as_object().cloned().unwrap_or_default());
                stage = 1;
            }
            ("event", 1) => {
                events += 1;
                each(Part::Event(v))?;
            }
            ("rest", 1) => {
                doc.extend(v.as_object().cloned().unwrap_or_default());
                stage = 2;
            }
            ("end", 2) => {
                anyhow::ensure!(v["events"].as_u64() == Some(events), "the backup holds {events} events, not the {} it says", v["events"]);
                doc.extend(v.as_object().cloned().unwrap_or_default());
                stage = 3;
            }
            (tag, _) => bail!("a backup record out of place: {tag}"),
        }
    }
    anyhow::ensure!(stage == 3, "the backup is cut off");
    doc.remove("events");
    Ok(Value::Object(doc))
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// The fields of a backup's `rest` record, of a document.
pub(crate) const REST: &[&str] = &["vault", "databases", "accounts", "devices", crate::backup::SHARED_FILES];
/// The fields of a backup's `end` record.
pub(crate) const END: &[&str] = &["events", "through_seq", "scrubbed_through"];

#[cfg(test)]
#[path = "backup_file_tests.rs"]
mod tests;
