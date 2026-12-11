//! What a memory may be, when two facts are the same, and filing one
//! (`Kernel::file_fact`): every writer of a fact files it here, the model's
//! `memory_write` and the memory pass, a fact the person adds in Settings
//! or through the API, and their About you answers
//! (decisions/2026-12-04-file-a-fact.md).
//! Memory is `Ev::Memory` events with their content rows; recall searches
//! it where it is kept (`recall::Recall::search`).

use crate::events::{Ev, MemoryPayload};
use crate::kernel::{new_id, Kernel};
use crate::recall::Remembered;
use crate::state::Run;
use crate::tools::Label;
use anyhow::Result;
use std::collections::HashSet;

/// Named constants with explicit units (AGENTS.md Code Standard).
pub const MAX_MEMORY_WRITES_PER_RUN: usize = 12;
/// A memory is one short sentence about the person, whoever files it. The
/// longest the person-taught facts in production ran was under 400
/// characters; the longer entries were run checkpoints and status reports.
pub const MAX_MEMORY_FACT_CHARS: usize = 300;
/// The most bytes a character takes in UTF-8.
const MAX_UTF8_BYTES_PER_CHAR: usize = 4;
// The longest fact fits the facts loaded into a run: a fact too long to
// load would be remembered and never shown.
const _: () = assert!(MAX_MEMORY_FACT_CHARS * MAX_UTF8_BYTES_PER_CHAR <= crate::memory_context::MAX_LOADED_MEMORY_BYTES);
pub const DEDUP_TOKEN_OVERLAP_THRESHOLD: f32 = 0.85;
/// Maximum trimmed character length allowed for a memory fact's `topic`.
pub const MAX_MEMORY_TOPIC_CHARS: usize = 64;

/// Jaccard overlap of the words of two texts, for near-duplicate facts.
pub fn token_overlap_similarity(a: &str, b: &str) -> f32 {
    let tokens = |s: &str| -> HashSet<String> { s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 2).map(|w| w.to_ascii_lowercase()).collect() };
    let sa = tokens(a);
    let sb = tokens(b);
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    let inter = sa.intersection(&sb).count() as f32;
    let union = sa.union(&sb).count() as f32;
    inter / union
}

/// Words that turn a fact around. "Don't" splits into "don" and "t", so
/// "t" stands for every "n't".
const NEGATIONS: &[&str] = &[
    "not", "no", "never", "nor", "none", "nothing", "nobody", "neither", "without", "cannot", "t", "dont", "doesnt", "didnt", "isnt", "arent", "wasnt", "werent", "wont", "cant",
    "shouldnt", "wouldnt", "longer",
];

pub(crate) fn negation_count(s: &str) -> usize {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).filter(|w| NEGATIONS.contains(&w.as_str())).count()
}

/// Whether `fact` repeats `existing`: the same words whatever the case,
/// spacing or punctuation, at any length, or a near duplicate when long
/// enough for word overlap to mean anything. A fact that says no where the
/// other says yes is never a near duplicate, however many words they share:
/// "The person never wants ..." corrects "The person wants ...".
pub fn same_fact(fact: &str, existing: &str) -> bool {
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
    let (a, b) = (words(fact), words(existing));
    !a.is_empty() && (a == b || (a.len() >= 4 && negation_count(fact) == negation_count(existing) && token_overlap_similarity(fact, existing) >= DEDUP_TOKEN_OVERLAP_THRESHOLD))
}

/// Why `fact` may not be remembered, if it may not: memory keeps short
/// facts, so not an empty one and not a paragraph (a run's checkpoint or
/// report). The one length rule for every writer.
pub fn length_refusal(fact: &str) -> Option<String> {
    let n = fact.trim().chars().count();
    if n == 0 {
        return Some("Not remembered: there is no fact.".into());
    }
    (n > MAX_MEMORY_FACT_CHARS).then(|| format!("Not remembered: a fact is one short sentence about the person, at most {MAX_MEMORY_FACT_CHARS} characters, and this is {n}."))
}

/// Why `topic` may not be stored on a memory fact, if it exceeds `MAX_MEMORY_TOPIC_CHARS` or contains control characters.
pub fn topic_refusal(topic: Option<&str>) -> Option<String> {
    let topic = topic.map(str::trim).filter(|t| !t.is_empty())?;
    if topic.chars().any(char::is_control) {
        return Some("Not remembered: the memory topic contains invalid control characters.".into());
    }
    let n = topic.chars().count();
    (n > MAX_MEMORY_TOPIC_CHARS).then(|| format!("Not remembered: the memory topic is at most {MAX_MEMORY_TOPIC_CHARS} characters, and this is {n}."))
}

/// Who tells Magnus a fact, which decides its taint and whom it is by.
pub(crate) enum Teller<'a> {
    /// The person themselves: in Settings, through the API, in About you,
    /// or a noticed fact they kept. Their own words are clean.
    Person,
    /// A run's model (`memory_write`) or, with `pass`, its memory pass: the
    /// fact carries the run's taint and private sources.
    Run { run: &'a Run, pass: bool },
}

/// A fact to file.
pub(crate) struct Filing<'a> {
    pub person: &'a str,
    pub fact: &'a str,
    pub topic: Option<&'a str>,
    pub teller: Teller<'a>,
    /// A new answer under `topic` (About you): only a fact under the same
    /// topic that says exactly this is the same one. A near duplicate is the
    /// old answer it replaces ("… at Acme Berlin" for "… at Acme Munich").
    pub answers_topic: bool,
}

/// What filing a fact did.
#[derive(Debug, PartialEq)]
pub(crate) enum Filed {
    /// Filed as this new memory.
    New(String),
    /// This memory, at least as clean, already says it.
    Known(String),
    /// Not filed, and why.
    Refused(String),
}

/// Whether `fact` says what `m` says, as `f` is filed.
fn says_the_same(f: &Filing<'_>, m: &Remembered) -> bool {
    let topic = f.topic.map(str::trim).filter(|t| !t.is_empty());
    if f.answers_topic {
        let line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        return m.topic.as_deref() == topic && line(f.fact) == line(&m.fact);
    }
    same_fact(f.fact.trim(), &m.fact)
}

impl Kernel {
    /// File a fact of `f.person`'s. The same fact already kept at least as
    /// clean, or tainted in another way, is the one kept. The same fact kept
    /// only from a strictly less clean run
    /// (one that read a page, or private data) does not stand in for this
    /// one: it is filed, and the tainted copy goes to the person's trash, so
    /// their own words are loaded into later runs and searched as clean.
    pub(crate) async fn file_fact(&self, f: Filing<'_>) -> Result<Filed> {
        if let Some(why) = length_refusal(f.fact) {
            return Ok(Filed::Refused(why));
        }
        if let Some(why) = topic_refusal(f.topic) {
            return Ok(Filed::Refused(why));
        }
        let (label, sources, run, by, actor) = match &f.teller {
            Teller::Person => (Label::PRINCIPAL, vec![], String::new(), Some("person".to_string()), format!("person:{}", f.person)),
            Teller::Run { run, pass } => (
                Label { untrusted: run.untrusted, private: run.private },
                run.private_from.iter().cloned().collect(),
                run.id.clone(),
                pass.then(|| "memory_pass".to_string()),
                "kernel".to_string(),
            ),
        };
        let trimmed_fact = f.fact.trim();
        let known = self.remembered(f.person, |_| true).await?;
        let mut same: Vec<&Remembered> = known.iter().filter(|m| says_the_same(&f, m)).collect();

        let fact_words = trimmed_fact.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).count();
        let semantic_emb = if !f.answers_topic && self.cfg.knowledge.embeddings.is_some() && fact_words >= crate::retrieval::SEMANTIC_DEDUP_MIN_WORDS {
            self.embed_vec(crate::spend::allowance::Owner::Person(f.person.to_string()), trimmed_fact).await.unwrap_or_else(|e| {
                tracing::warn!("embed fact for semantic dedup: {e:#}");
                None
            })
        } else {
            None
        };
        if let Some(emb) = semantic_emb.as_ref().filter(|_| !known.is_empty()) {
            let live_seqs: Vec<i64> = known.iter().map(|m| m.entry.seq).collect();
            match self.recall.nearest_memory_neighbors(f.person, &live_seqs, emb, 5).await {
                Ok(neighbors) => {
                    let new_neg = negation_count(trimmed_fact);
                    for (seq, sim) in neighbors {
                        if sim < crate::retrieval::SEMANTIC_DEDUP_COSINE_THRESHOLD {
                            continue;
                        }
                        let Some(m) = known.iter().find(|k| k.entry.seq == seq) else {
                            continue;
                        };
                        if negation_count(&m.fact) == new_neg && !same.iter().any(|existing| existing.entry.id == m.entry.id) {
                            same.push(m);
                        }
                    }
                }
                Err(e) => tracing::warn!("semantic dedup neighbor lookup: {e:#}"),
            }
        }

        // A copy stands in for this one unless it is strictly less clean:
        // one tainted in another way (private where this one read a page)
        // is kept as it is, so no copy loses a label to a later write.
        let stands_in = |m: &Remembered| m.entry.label == label || m.entry.label.join(label) != m.entry.label;
        if let Some(kept) = same.iter().find(|m| m.entry.label.join(label) == label).or_else(|| same.iter().find(|m| stands_in(m))) {
            return Ok(Filed::Known(kept.entry.id.clone()));
        }
        let id = new_id("mem");
        if let Some(emb) = semantic_emb {
            self.recall.stash_pending_embedding(&id, emb);
        }
        let topic = f.topic.map(str::trim).filter(|t| !t.is_empty()).map(String::from);
        let payload = MemoryPayload { id: id.clone(), person: f.person.into(), run, fact: trimmed_fact.into(), topic, label, sources, by };
        if let Err(e) = self.emit(&actor, Ev::Memory(payload)).await {
            let _ = self.recall.take_pending_embedding(&id);
            return Err(e);
        }
        for old in same {
            if !matches!(self.trash(f.person, false, &old.entry.id).await, Ok(Ok(()))) {
                tracing::warn!("could not put {}'s less clean copy {} of {id} in the trash", f.person, old.entry.id);
            }
        }
        Ok(Filed::New(id))
    }
}

#[cfg(test)]
#[path = "memory_index_tests.rs"]
mod filing_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_duplicates_are_found_by_word_overlap() {
        assert!(same_fact("User prefers concise bullet summaries in status emails", "User prefers concise bullet summaries in all status emails"), "one word more");
        assert!(!same_fact("User prefers concise summaries", "Office moved to Austin Texas"));
    }

    #[test]
    fn a_fact_that_says_no_where_the_other_says_yes_is_a_correction() {
        let wants = "The person wants a weekly project progress summary by email";
        assert!(
            token_overlap_similarity(wants, "The person never wants a weekly project progress summary by email") >= DEDUP_TOKEN_OVERLAP_THRESHOLD,
            "the words alone look the same"
        );
        for corrected in [
            "The person never wants a weekly project progress summary by email",
            "The person doesn't want a weekly project progress summary by email",
            "The person no longer wants a weekly project progress summary by email",
        ] {
            assert!(!same_fact(corrected, wants), "{corrected}");
            assert!(!same_fact(wants, corrected), "{corrected}");
        }
        let never = "The person never wants a weekly project progress summary by email";
        assert!(same_fact("The person never wants a weekly project progress summary by any email", never), "the same no, a word more, is still one fact");
    }

    #[test]
    fn the_same_fact_is_one_memory_at_any_length() {
        assert!(same_fact("Calls me Mags.", "calls me mags"), "short facts repeat too");
        assert!(same_fact("The person prefers to call the assistant Mags.", "The person prefers to call the assistant Mags"));
        assert!(!same_fact("Calls me Mags.", "Calls me Sam."));
        assert!(!same_fact("", ""), "nothing is not a fact");
    }

    #[test]
    fn memory_refuses_paragraphs() {
        assert_eq!(length_refusal("The person is allergic to peanuts."), None);
        let checkpoint = "RUN 1 CHECKPOINT phase=awaiting_continuity_check ".repeat(8);
        assert!(length_refusal(&checkpoint).is_some_and(|r| r.contains("short sentence")), "a run's checkpoint is not a memory");
        assert!(length_refusal("  ").is_some());
    }

    #[test]
    fn memory_refuses_oversized_or_control_topics() {
        assert_eq!(topic_refusal(None), None);
        assert_eq!(topic_refusal(Some("preferences")), None);
        assert_eq!(topic_refusal(Some(&"a".repeat(MAX_MEMORY_TOPIC_CHARS))), None);
        assert!(topic_refusal(Some(&"a".repeat(MAX_MEMORY_TOPIC_CHARS + 1))).is_some());
        assert!(topic_refusal(Some("bad\ntopic")).is_some());
        assert!(topic_refusal(Some("bad\0topic")).is_some());
    }
}
