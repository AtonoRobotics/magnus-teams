//! Writing an artifact. A change is made on a base version and lands as the
//! version after the head; one made on an older base merges by paragraph
//! with whatever landed since, as a co-edited text file does. Changes land
//! one at a time (`WRITES`), so two never land on the same head.
use super::{Change, Kind, MAX_ARTIFACT_BYTES, MAX_TITLE_CHARS};
use crate::events::Ev;
use crate::kernel::{new_id, Kernel};
use crate::shared::coedit::merge::{self, Choices, Conflict, Format, Merged};
use anyhow::{Context, Result};
use chrono::Utc;

static WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What a write came to.
#[derive(Debug, PartialEq)]
pub enum Wrote {
    /// It is this version now; `merged` when it was made on an older one.
    Version { id: String, version: u32, merged: bool },
    /// Made on an older version, and these parts were changed since too.
    Conflicts { head: u32, conflicts: Vec<Conflict> },
    /// It cannot land as it is, and why.
    Refused(String),
    /// The person has no such artifact.
    Missing,
}

/// A write: whose, from which run if Magnus's, and what.
pub struct Write<'a> {
    pub person: &'a str,
    pub run: Option<&'a str>,
    pub title: Option<&'a str>,
    pub text: &'a str,
}

impl Write<'_> {
    fn actor(&self) -> String {
        match self.run {
            Some(_) => "kernel".into(),
            None => format!("person:{}", self.person),
        }
    }
}

/// Why this source or title cannot be kept, if so: too big, or a block that
/// does not draw.
fn refusal(w: &Write<'_>) -> Option<String> {
    if w.text.len() > MAX_ARTIFACT_BYTES {
        return Some(format!("an artifact holds at most {MAX_ARTIFACT_BYTES} bytes"));
    }
    if w.title.is_some_and(|t| t.chars().count() > MAX_TITLE_CHARS) {
        return Some(format!("a title is at most {MAX_TITLE_CHARS} characters"));
    }
    if crate::ui::docs::fences(w.text).iter().any(|f| f.html) {
        return Some("an artifact's blocks are magnus-ui; magnus-html stays in answers".into());
    }
    crate::ui::docs::problems(w.text, w.person, &[])
}

/// A title from the text: its first heading, else its first line.
pub(super) fn title_of(text: &str) -> String {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("```"));
    let first = lines().find(|l| l.starts_with('#')).or_else(|| lines().next()).unwrap_or("Untitled");
    first.trim_start_matches('#').trim().chars().take(MAX_TITLE_CHARS).collect()
}

impl Kernel {
    /// A new artifact, version 1.
    pub(crate) async fn artifact_make(&self, w: Write<'_>, kind: Kind) -> Result<Wrote> {
        if let Some(why) = refusal(&w) {
            return Ok(Wrote::Refused(why));
        }
        let title = w.title.map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| title_of(w.text), String::from);
        let id = new_id("art");
        let made = Change::Made { id: id.clone(), person: w.person.into(), kind, title, text: w.text.into(), run: w.run.map(String::from), at: Utc::now() };
        self.emit(&w.actor(), Ev::Artifact(made)).await?;
        Ok(Wrote::Version { id, version: 1, merged: false })
    }

    /// A new version of `id`, made on `base`.
    pub(crate) async fn artifact_edit(&self, id: &str, base: u32, w: Write<'_>) -> Result<Wrote> {
        let _held = WRITES.lock().await;
        let found = self.read(|s| s.artifacts.of(w.person, id).map(|a| (a.version, a.text.clone(), a.title.clone(), a.versions.iter().find(|m| m.number == base).map(|m| m.seq))));
        let Some((head, head_text, head_title, base_seq)) = found else { return Ok(Wrote::Missing) };
        if let Some(why) = refusal(&w) {
            return Ok(Wrote::Refused(why));
        }
        let (text, merged) = if base == head {
            (w.text.to_string(), false)
        } else {
            let Some(seq) = base_seq.filter(|_| base < head) else { return Ok(Wrote::Refused(format!("{id} has no version {base}; it is at {head}"))) };
            let was = self.artifact_text_at(seq).await?.context("an artifact's base version is gone")?;
            match merge::merge(Format::Text, was.as_bytes(), w.text.as_bytes(), head_text.as_bytes(), &Choices::new()) {
                Merged::Clean(b) => (String::from_utf8_lossy(&b).into_owned(), true),
                Merged::Conflicts(conflicts) => return Ok(Wrote::Conflicts { head, conflicts }),
            }
        };
        let title = w.title.map(str::trim).filter(|t| !t.is_empty() && *t != head_title).map(String::from);
        if text == head_text && title.is_none() {
            return Ok(Wrote::Version { id: id.into(), version: head, merged });
        }
        let version = head + 1;
        let edited = Change::Edited { id: id.into(), person: w.person.into(), version, base, title, text, run: w.run.map(String::from), at: Utc::now() };
        self.emit(&w.actor(), Ev::Artifact(edited)).await?;
        Ok(Wrote::Version { id: id.into(), version, merged })
    }

    /// The text of the version whose event is at `seq`.
    pub(crate) async fn artifact_text_at(&self, seq: i64) -> Result<Option<String>> {
        let bodies = self.log.contents(&[seq]).await?;
        Ok(bodies.get(&seq).and_then(|b| b["text"].as_str()).map(String::from))
    }

    /// Deletes `person`'s artifact `id`: false when there is none.
    pub(crate) async fn artifact_delete(&self, person: &str, id: &str) -> Result<bool> {
        let _held = WRITES.lock().await;
        if self.read(|s| s.artifacts.of(person, id).is_none()) {
            return Ok(false);
        }
        self.emit(&format!("person:{person}"), Ev::Artifact(Change::Deleted { id: id.into(), person: person.into(), at: Utc::now() })).await?;
        Ok(true)
    }
}
