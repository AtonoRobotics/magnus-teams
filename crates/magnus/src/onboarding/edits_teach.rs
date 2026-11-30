//! "Edits teach": recurring human edits to staged drafts and pending
//! approvals propose communication style and preference facts on `#/you`.
//!
//! One edit is an exception; two or more independent edits showing the same
//! pattern (`MIN_NOTICED_SOURCES`) emit `Ev::FactNoticed` with the real
//! edited items as sources. Nothing enters memory until the person clicks
//! Keep on `#/you`, and Wrong suppresses re-proposing from the same sources.

use super::{Answer, Noticed, MAX_NOTICED_QUOTE_CHARS, MAX_NOTICED_SOURCES, MAX_SOURCE_LABEL_CHARS, MIN_NOTICED_SOURCES};
use crate::events::{Ev, FactNoticedPayload, NoticedSource};
use crate::kernel::Kernel;
use crate::memory_index::{same_fact, MAX_MEMORY_FACT_CHARS};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

/// Minimum original body length (in chars) before a cut counts as a brevity pattern.
const MIN_BODY_FOR_CONCISE_CHARS: usize = 120;
/// Minimum edited body length (in chars) so a near-empty stub is not treated as style.
const MIN_CONCISE_AFTER_CHARS: usize = 20;
/// Maximum percentage of original length retained for an edit to count as a brevity cut.
const CONCISE_KEEP_PERCENT: usize = 70;
/// Maximum length (in chars) of a greeting line at the top of a message.
const MAX_LINE_OPENER_CHARS: usize = 48;
/// Maximum length (in chars) of a sign-off line or phrase at the end of a message.
const MAX_SIGNOFF_CHARS: usize = 48;
/// Minimum bulleted lines in the original message before removing all bullets counts.
const MIN_BULLET_LINES: usize = 2;

const GREETING_WORDS: [&str; 8] = ["good morning", "good afternoon", "hey there", "hi there", "hello", "dear", "hey", "hi"];
const SIGNOFF_WORDS: [&str; 11] = ["warm regards", "kind regards", "best regards", "many thanks", "thank you", "sincerely", "regards", "cheers", "thanks", "best", "yours"];

/// One recurring pattern spotted in a single human edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub key: String,
    pub kind: &'static str,
    pub statement: String,
    pub quote: String,
}

#[derive(Clone, Debug)]
struct Observed {
    kind: &'static str,
    statement: String,
    sources: Vec<NoticedSource>,
}

/// In-memory accumulator of edit observations per `(person, pattern_key)`.
#[derive(Default, Debug)]
pub struct Tracker {
    seen: Mutex<HashMap<(String, String), Observed>>,
}

impl Tracker {
    /// Erase any unpromoted edit observations for `person`.
    pub fn forget(&self, person: &str) {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).retain(|(p, _), _| p != person);
    }

    /// Record `patterns` for `(person, handle)` and return any that reached `MIN_NOTICED_SOURCES`.
    fn record(&self, person: &str, handle: &str, label: &str, patterns: Vec<Pattern>) -> Vec<(String, &'static str, String, Vec<NoticedSource>)> {
        let mut map = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let clean_label: String = label.chars().take(MAX_SOURCE_LABEL_CHARS).collect();
        let mut ready = Vec::new();
        for pat in patterns {
            if pat.statement.chars().count() > MAX_MEMORY_FACT_CHARS {
                continue;
            }
            let entry = map.entry((person.to_string(), pat.key.clone())).or_insert_with(|| Observed { kind: pat.kind, statement: pat.statement.clone(), sources: Vec::new() });
            entry.statement = pat.statement;
            let quote: String = pat.quote.chars().take(MAX_NOTICED_QUOTE_CHARS).collect();
            let src = NoticedSource { handle: handle.to_string(), label: clean_label.clone(), quote, call: String::new() };
            if let Some(existing) = entry.sources.iter_mut().find(|s| s.handle == handle) {
                *existing = src;
            } else {
                entry.sources.push(src);
                if entry.sources.len() > MAX_NOTICED_SOURCES {
                    entry.sources.remove(0);
                }
            }
            if entry.sources.len() >= MIN_NOTICED_SOURCES {
                ready.push((pat.key, entry.kind, entry.statement.clone(), entry.sources.clone()));
            }
        }
        ready
    }
}

fn body_of(v: &Value) -> String {
    for k in ["body", "text", "message", "content"] {
        if let Some(s) = v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            return s.to_string();
        }
    }
    String::new()
}

fn non_empty_lines(s: &str) -> Vec<&str> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

fn greeting_opener(lines: &[&str]) -> Option<String> {
    let first = *lines.first()?;
    if lines.len() < 2 || first.chars().count() > MAX_LINE_OPENER_CHARS {
        return None;
    }
    let punct = first.chars().last().filter(|c| matches!(c, ',' | '!' | ':'))?;
    let core = first[..first.len() - punct.len_utf8()].trim();
    let lower = core.to_ascii_lowercase();
    for g in GREETING_WORDS {
        if lower == g || lower.starts_with(&format!("{g} ")) {
            let mut chars = g.chars();
            let titled = match chars.next() {
                Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                None => continue,
            };
            return Some(format!("{titled}{punct}"));
        }
    }
    None
}

fn is_signoff_line(line: &str) -> bool {
    let trimmed = line.trim_end_matches([',', '!', '.']).trim().to_ascii_lowercase();
    SIGNOFF_WORDS.contains(&trimmed.as_str())
}

fn looks_like_name(line: &str) -> bool {
    let count = line.chars().count();
    count > 0 && count <= 28 && line.split_whitespace().count() <= 3 && !line.contains(['.', '?', '@', ':'])
}

fn closing_phrase(lines: &[&str]) -> Option<String> {
    if lines.len() < 2 {
        return None;
    }
    let last = *lines.last()?;
    if (last.starts_with("— ") || last.starts_with("- ")) && last.chars().count() <= MAX_SIGNOFF_CHARS {
        return Some(last.to_string());
    }
    if is_signoff_line(last) && last.chars().count() <= MAX_SIGNOFF_CHARS {
        return Some(last.to_string());
    }
    if lines.len() >= 3 {
        let prev = lines[lines.len() - 2];
        if is_signoff_line(prev) && looks_like_name(last) {
            let combined = format!("{prev} {last}");
            if combined.chars().count() <= MAX_SIGNOFF_CHARS {
                return Some(combined);
            }
        }
    }
    None
}

fn bullet_lines(s: &str) -> usize {
    s.lines().map(str::trim_start).filter(|l| l.starts_with("- ") || l.starts_with("* ") || l.starts_with("• ")).count()
}

fn snippet(s: &str) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(120).collect()
}

/// Spot style and recipient preference differences between `before` and `after`.
pub fn detect_patterns(before: &Value, after: &Value) -> Vec<Pattern> {
    let mut out = Vec::new();
    let before_body = body_of(before);
    let after_body = body_of(after);

    if !after_body.is_empty() && before_body != after_body {
        let b_lines = non_empty_lines(&before_body);
        let a_lines = non_empty_lines(&after_body);

        if let Some(after_open) = greeting_opener(&a_lines) {
            if greeting_opener(&b_lines).as_deref() != Some(after_open.as_str()) {
                out.push(Pattern {
                    key: format!("greeting:{}", after_open.to_ascii_lowercase()),
                    kind: "style",
                    statement: format!("Opens messages with \"{after_open}\"."),
                    quote: format!("Changed greeting to \"{}\"", a_lines.first().copied().unwrap_or(&after_open)),
                });
            }
        }

        if let Some(after_close) = closing_phrase(&a_lines) {
            if closing_phrase(&b_lines).as_deref() != Some(after_close.as_str()) {
                out.push(Pattern {
                    key: format!("signoff:{}", after_close.to_ascii_lowercase()),
                    kind: "style",
                    statement: format!("Signs messages off with \"{after_close}\"."),
                    quote: format!("Signed off with \"{after_close}\""),
                });
            }
        }

        let b_chars = before_body.chars().count();
        let a_chars = after_body.chars().count();
        if b_chars >= MIN_BODY_FOR_CONCISE_CHARS && a_chars >= MIN_CONCISE_AFTER_CHARS && a_chars * 100 <= b_chars * CONCISE_KEEP_PERCENT {
            out.push(Pattern {
                key: "style:concise".into(),
                kind: "style",
                statement: "Prefers concise messages over long drafts.".into(),
                quote: format!("Shortened draft from {b_chars} to {a_chars} chars: \"{}\"", snippet(&after_body)),
            });
        }

        if before_body.contains('—') && !after_body.contains('—') {
            out.push(Pattern {
                key: "style:no_em_dash".into(),
                kind: "style",
                statement: "Avoids em-dashes in messages.".into(),
                quote: format!("Removed em-dashes: \"{}\"", snippet(&after_body)),
            });
        }

        if bullet_lines(&before_body) >= MIN_BULLET_LINES && bullet_lines(&after_body) == 0 && a_chars >= MIN_CONCISE_AFTER_CHARS {
            out.push(Pattern {
                key: "style:no_bullets".into(),
                kind: "style",
                statement: "Prefers plain paragraphs over bulleted lists in messages.".into(),
                quote: format!("Rewrote bullet list as prose: \"{}\"", snippet(&after_body)),
            });
        }
    }

    let before_cc: BTreeSet<String> = crate::tools::addresses(&before["cc"]).into_iter().map(|a| a.to_ascii_lowercase()).collect();
    for addr in crate::tools::addresses(&after["cc"]) {
        let lower = addr.to_ascii_lowercase();
        if !lower.is_empty() && !before_cc.contains(&lower) {
            out.push(Pattern {
                key: format!("cc:{lower}"),
                kind: "preference",
                statement: format!("Often copies {lower} on outgoing emails."),
                quote: format!("Added {lower} to Cc before sending"),
            });
        }
    }

    out
}

impl Kernel {
    /// Observe a human edit on a staged draft or pending approval, and emit
    /// `Ev::FactNoticed` once two or more independent edits show the same pattern.
    pub(crate) async fn observe_edit(&self, person: &str, run: &str, handle: &str, label: &str, before: &Value, after: &Value) {
        let patterns = detect_patterns(before, after);
        if patterns.is_empty() {
            return;
        }
        let ready = self.edits_teach.record(person, handle, label, patterns);
        if ready.is_empty() {
            return;
        }
        let remembered = match self.remembered(person, |_| true).await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("edits_teach could not check memory for {person}: {e:#}");
                return;
            }
        };
        for (key, kind, statement, sources) in ready {
            if remembered.iter().any(|m| same_fact(&statement, &m.fact)) {
                continue;
            }
            let handles: BTreeSet<&str> = sources.iter().map(|s| s.handle.as_str()).collect();
            let earlier: Vec<Noticed> = self.read(|s| s.onboarding.noticed_of(person).cloned().collect());
            let skip = earlier.iter().filter(|x| same_fact(&statement, &x.statement)).any(|x| match &x.answer {
                Some(Answer::Wrong) => handles.is_subset(&x.handles()),
                Some(Answer::Kept(_)) | None => true,
            });
            if skip {
                continue;
            }
            let handle_key = handles.into_iter().collect::<Vec<_>>().join(",");
            let id = crate::chat::derived("noticed", &format!("edit\n{person}\n{key}\n{handle_key}"));
            if self.read(|s| s.onboarding.noticed(&id).is_none()) {
                let payload = FactNoticedPayload { id, person: person.to_string(), run: run.to_string(), fact_kind: kind.to_string(), statement, sources };
                if let Err(e) = self.emit("kernel", Ev::FactNoticed(payload)).await {
                    tracing::warn!("edits_teach could not propose noticed fact for {person}: {e:#}");
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "edits_teach_tests.rs"]
mod tests;
