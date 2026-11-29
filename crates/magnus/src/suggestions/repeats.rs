//! A suggestion is put to the person once (decisions/2026-11-29-suggestions-are-not-repeated.md).
//!
//! Before a new suggestion is made, it is compared with every suggestion the
//! person already has: the cards in their conversations and the suggestions
//! in For you, whichever run made them. One that says the same thing in other
//! words is a repeat, and is refused when the earlier one is still waiting,
//! was declined (at any time, with or without a reason), was put off not long
//! ago, or was accepted not long ago. The kernel compares the words itself, so
//! a suggestion whose words the model may not see (it came from a run that
//! read mail) is still found.
//!
//! "The same thing" is the share of the shorter suggestion's words that the
//! other has too: their title and goal, lowercased, without short words,
//! common words or anything with a digit in it (run numbers and commits
//! differ every time).

use super::Card;
use crate::state::{Answer, State as Projection};
use chrono::{DateTime, Duration, Utc};
use std::collections::BTreeSet;

/// The share of the shorter suggestion's words the other must have too for
/// the two to be one suggestion. Set against production's 93 suggestions of
/// 2026-11-12 to 2026-11-29: at this share every one held back repeated an
/// earlier one (CI checks reworded, the same flyer, the same supplier).
const SAME_SHARE: f64 = 0.55;

/// How long a suggestion the person put off ("Not now") holds back its repeats.
const LATER_HOLD_DAYS: i64 = 14;

/// How long an accepted suggestion holds back its repeats: the work is
/// already started or set up.
const ACCEPTED_HOLD_DAYS: i64 = 30;

/// Words shorter than this are left out.
const MIN_WORD_CHARS: usize = 3;

/// Words that say nothing about what the work is.
const COMMON: &[&str] = &[
    "the",
    "and",
    "for",
    "with",
    "from",
    "this",
    "that",
    "these",
    "those",
    "its",
    "their",
    "them",
    "they",
    "your",
    "you",
    "our",
    "are",
    "was",
    "not",
    "into",
    "than",
    "then",
    "whether",
    "any",
    "each",
    "one",
    "two",
    "three",
    "new",
    "recent",
    "latest",
    "current",
    "check",
    "inspect",
    "identify",
    "diagnose",
    "investigate",
    "recommend",
    "review",
    "find",
    "still",
    "after",
    "before",
    "what",
    "which",
    "who",
    "when",
    "where",
    "why",
    "how",
    "there",
    "here",
    "more",
    "most",
    "next",
    "first",
    "last",
    "nearby",
    "has",
    "have",
    "had",
    "can",
    "will",
    "should",
    "about",
    "over",
    "out",
];

/// What became of an earlier suggestion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Became {
    Waiting,
    Declined,
    PutOff,
    Accepted,
}

impl Became {
    fn words(self) -> &'static str {
        match self {
            Became::Waiting => "is still waiting for their answer",
            Became::Declined => "was declined",
            Became::PutOff => "was put off",
            Became::Accepted => "was accepted",
        }
    }
}

/// One of the person's earlier suggestions, as the comparison needs it.
#[derive(Clone, Debug)]
pub(crate) struct Earlier {
    pub id: String,
    words: BTreeSet<String>,
    pub became: Became,
    /// When it was suggested, or answered when the answer's time is known.
    pub at: DateTime<Utc>,
}

/// A word's plain form: lowercased, a common ending taken off.
fn stem(w: &str) -> String {
    for end in ["ing", "ed", "es", "s"] {
        if w.len() > 4 && w.ends_with(end) {
            return w[..w.len() - end.len()].to_string();
        }
    }
    w.to_string()
}

/// The words of a suggestion that say what it is.
pub(crate) fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= MIN_WORD_CHARS && !w.chars().any(|c| c.is_ascii_digit()) && !COMMON.contains(w))
        .map(stem)
        .collect()
}

/// The share of the shorter set's words the other has too.
fn share(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let shorter = a.len().min(b.len());
    if shorter == 0 {
        return 0.0;
    }
    a.intersection(b).count() as f64 / shorter as f64
}

fn card_text(d: &serde_json::Value) -> String {
    let goal = d["plan"].as_str().or(d["text"].as_str()).or(d["goal"].as_str()).unwrap_or_default();
    format!("{} {goal}", d["title"].as_str().unwrap_or_default())
}

/// Every suggestion the person has: the cards in their conversations (not a
/// schedule they asked for) and the suggestions in For you.
pub(crate) fn earlier(s: &Projection, person: &str, cards: Vec<Card>) -> Vec<Earlier> {
    let mut out: Vec<Earlier> = cards
        .into_iter()
        .filter(|c| !c.data["schedule"].is_string() && c.data["grant"] != true)
        .map(|c| {
            let (became, at) = match c.answer.as_ref() {
                None => (Became::Waiting, c.at),
                Some(a) => match a.answer {
                    Answer::Declined(_) => (Became::Declined, a.at),
                    Answer::Later => (Became::PutOff, a.at),
                    Answer::Confirmed(_) | Answer::Started(_) | Answer::Granted(_) => (Became::Accepted, a.at),
                },
            };
            Earlier { words: words(&card_text(&c.data)), id: c.id, became, at }
        })
        .collect();
    for i in s.inbox.items().values().filter(|i| i.person == person && i.kind == "suggestion") {
        let became = match i.resolution.as_ref().map(|r| r.0.as_str()) {
            None => Became::Waiting,
            Some("accept") => Became::Accepted,
            Some("reject" | "decline" | "dismiss") => Became::Declined,
            // Closed by the server (its run ended, say): it holds nothing back.
            Some(_) => continue,
        };
        out.push(Earlier { id: i.id.clone(), words: words(&card_text(&i.details)), became, at: i.created_at });
    }
    out
}

/// The earlier suggestion a new one repeats, if it may not be made: one still
/// waiting, declined, put off within `LATER_HOLD_DAYS` or accepted within
/// `ACCEPTED_HOLD_DAYS`.
pub(crate) fn repeated<'a>(earlier: &'a [Earlier], title: &str, goal: &str, now: DateTime<Utc>) -> Option<&'a Earlier> {
    let new = words(&format!("{title} {goal}"));
    earlier
        .iter()
        .filter(|e| match e.became {
            Became::Waiting | Became::Declined => true,
            Became::PutOff => now - e.at < Duration::days(LATER_HOLD_DAYS),
            Became::Accepted => now - e.at < Duration::days(ACCEPTED_HOLD_DAYS),
        })
        .filter(|e| share(&new, &e.words) >= SAME_SHARE)
        .max_by(|a, b| share(&new, &a.words).total_cmp(&share(&new, &b.words)))
}

/// The refusal the model reads: which suggestion it repeats and what became
/// of it, never its words (they may come from a run that read mail).
pub(crate) fn refusal(e: &Earlier) -> String {
    format!(
        "this repeats {}, which {} on {}. Do not suggest it again in any words: what the person declined stays declined, and one still waiting needs no second card. A retry will not help.",
        e.id,
        e.became.words(),
        e.at.format("%Y-%m-%d")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(days_ago: i64) -> DateTime<Utc> {
        Utc::now() - Duration::days(days_ago)
    }

    fn one(id: &str, text: &str, became: Became, days_ago: i64) -> Earlier {
        Earlier { id: id.into(), words: words(text), became, at: at(days_ago) }
    }

    #[test]
    fn the_same_ci_check_in_other_words_is_a_repeat() {
        let e = [one("item_1", "Triage Magnus Teams CI Inspect the failed magnus-teams fast workflow run 43781584637, identify the cause of its failure", Became::Declined, 12)];
        let again = repeated(&e, "Diagnose failed main checks", "Check whether magnus-teams fast CI has recovered; diagnose the failing fast workflow", Utc::now());
        assert_eq!(again.map(|e| e.id.as_str()), Some("item_1"));
    }

    #[test]
    fn different_work_is_not_a_repeat() {
        let e = [one("c1", "Prepare Amber's property flier from her six attachments", Became::Declined, 3)];
        assert!(repeated(&e, "Follow up with SteadyWin", "Check for a SteadyWin reply and draft a follow-up about the actuator drawing", Utc::now()).is_none());
    }

    #[test]
    fn a_declined_suggestion_holds_back_its_repeats_for_good() {
        let e = [one("c1", "Follow up with SteadyWin about the actuator drawing", Became::Declined, 400)];
        assert!(repeated(&e, "Draft SteadyWin follow-up", "Draft a follow-up to SteadyWin about the actuator drawing", Utc::now()).is_some());
    }

    #[test]
    fn put_off_and_accepted_hold_back_for_a_while_only() {
        let text = "Weekday GitHub review triage of open pull requests";
        let later = [one("c1", text, Became::PutOff, LATER_HOLD_DAYS + 1)];
        assert!(repeated(&later, "GitHub review triage", "Triage open pull requests each weekday", Utc::now()).is_none());
        let soon = [one("c1", text, Became::PutOff, 1)];
        assert!(repeated(&soon, "GitHub review triage", "Triage open pull requests each weekday", Utc::now()).is_some());
        let accepted = [one("c1", text, Became::Accepted, ACCEPTED_HOLD_DAYS + 1)];
        assert!(repeated(&accepted, "GitHub review triage", "Triage open pull requests each weekday", Utc::now()).is_none());
    }

    #[test]
    fn the_refusal_names_the_earlier_one_and_never_its_words() {
        let e = one("item_9", "Track the case follow-up with the lawyer", Became::Waiting, 0);
        let why = refusal(&e);
        assert!(why.contains("item_9") && why.contains("still waiting"), "{why}");
        assert!(!why.contains("lawyer"), "{why}");
    }

    #[test]
    fn numbers_and_short_words_say_nothing() {
        assert_eq!(words("At 43781584637 c7df252 it is ok"), BTreeSet::new());
    }

    /// The cause of the repeats in production: a review's suggestion in For
    /// you, declined, was in no ledger, so the next review made it again.
    #[test]
    fn a_suggestion_declined_in_for_you_holds_back_its_repeats() {
        let mut s = Projection::default();
        let ev = |s: &mut Projection, e: serde_json::Value| {
            let seq = s.last_seq + 1;
            s.apply(&crate::log::Event { seq, at: Utc::now(), actor: "person:sam".into(), ev: serde_json::from_value(e).unwrap() });
        };
        let details = serde_json::json!({ "suggestion": true, "title": "Triage Magnus Teams CI", "plan": "Inspect the failed magnus-teams fast workflow run 43518988687 and find its cause." });
        ev(
            &mut s,
            serde_json::json!({ "kind": "item", "id": "item_ci", "item_kind": "suggestion", "task": null, "run": null, "person": "sam", "summary": "Magnus suggests: Triage Magnus Teams CI", "details": details }),
        );
        let waiting = earlier(&s, "sam", vec![]);
        assert_eq!(waiting.iter().map(|e| (e.id.as_str(), e.became)).collect::<Vec<_>>(), vec![("item_ci", Became::Waiting)]);
        ev(&mut s, serde_json::json!({ "kind": "item_resolved", "id": "item_ci", "decision": "reject", "scope": null, "text": null }));
        let past = earlier(&s, "sam", vec![]);
        assert_eq!(past[0].became, Became::Declined);
        let again = repeated(&past, "Diagnose failed main checks", "Check whether the magnus-teams fast workflow failure at c7df252 has recovered", Utc::now());
        assert_eq!(again.map(|e| e.id.as_str()), Some("item_ci"));
        assert!(earlier(&s, "bob", vec![]).is_empty(), "another person's suggestions held back bob's");
    }
}
