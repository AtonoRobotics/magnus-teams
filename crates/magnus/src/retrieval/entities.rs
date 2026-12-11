//! Deterministic entity & relation extractor for memory facts and queries.

use super::{ENTITY_NAME_MAX_CHARS, MAX_ENTITIES_PER_FACT, MAX_LINKS_PER_FACT};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// One extracted entity node belonging strictly to a single person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntitySpec {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub norm_name: String,
}

/// One extracted typed edge between two entities from a single memory fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpec {
    pub src_id: String,
    pub rel: String,
    pub dst_id: String,
}

/// Extracted entities and directed relation links for one memory fact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractedGraph {
    pub entities: Vec<EntitySpec>,
    pub links: Vec<LinkSpec>,
}

const STOPWORDS: &[&str] = &[
    "a",
    "an",
    "and",
    "after",
    "always",
    "are",
    "at",
    "before",
    "between",
    "by",
    "during",
    "every",
    "for",
    "from",
    "has",
    "have",
    "he",
    "her",
    "his",
    "i",
    "if",
    "in",
    "is",
    "it",
    "magnus",
    "may",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "never",
    "note",
    "on",
    "or",
    "our",
    "person",
    "please",
    "prefers",
    "she",
    "sometimes",
    "that",
    "the",
    "their",
    "them",
    "these",
    "they",
    "this",
    "to",
    "user",
    "usually",
    "often",
    "was",
    "we",
    "when",
    "where",
    "which",
    "who",
    "with",
    "would",
    "you",
    "your",
];

fn clamp_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

pub fn normalize_entity_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '@' | '.' | '-' | '_'));
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    clamp_chars(&collapsed, ENTITY_NAME_MAX_CHARS)
}

/// Deterministic content-addressed entity ID scoped to `(person, kind, norm_name)`.
pub fn entity_id(person: &str, kind: &str, norm_name: &str) -> String {
    let mut h = Sha256::new();
    h.update(person.as_bytes());
    h.update(b":");
    h.update(kind.as_bytes());
    h.update(b":");
    h.update(norm_name.as_bytes());
    format!("ent_{}", &hex::encode(h.finalize())[..16])
}

fn is_stopword(w: &str) -> bool {
    let lower = w.to_ascii_lowercase();
    STOPWORDS.contains(&lower.as_str())
}

fn push_entity(person: &str, out: &mut Vec<EntitySpec>, seen_ids: &mut BTreeSet<String>, kind: &str, display_name: &str) -> Option<String> {
    if out.len() >= MAX_ENTITIES_PER_FACT {
        return None;
    }
    let clean_name = clamp_chars(display_name.trim(), ENTITY_NAME_MAX_CHARS);
    let norm = normalize_entity_name(&clean_name);
    if norm.chars().count() < 2 || is_stopword(&norm) {
        return None;
    }
    let id = entity_id(person, kind, &norm);
    if seen_ids.insert(id.clone()) {
        out.push(EntitySpec { id: id.clone(), kind: kind.to_string(), name: clean_name, norm_name: norm });
    }
    Some(id)
}

fn strip_punct(token: &str) -> &str {
    token.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | '(' | ')' | '[' | ']' | '"' | '\''))
}

fn is_acronym(tok: &str) -> bool {
    let alnum: String = tok.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    alnum.len() >= 2 && alnum.chars().any(|c| c.is_ascii_alphabetic()) && alnum.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| c.is_ascii_uppercase())
}

fn is_capitalized_word(tok: &str) -> bool {
    let mut chars = tok.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_uppercase() && chars.any(|c| c.is_alphanumeric())
}

fn infer_relation(between: &str) -> &'static str {
    let b = between.to_ascii_lowercase();
    if b.contains("works at") || b.contains("employed by") || b.contains("member of") || b.contains("at ") {
        "works_at"
    } else if b.contains("reports to") || b.contains("managed by") {
        "reports_to"
    } else if b.contains("leads") || b.contains("owns") || b.contains("manages") || b.contains("chairs") {
        "leads"
    } else if b.contains("based in") || b.contains("located in") || b.contains("lives in") {
        "located_in"
    } else if b.contains("never") || b.contains("avoids") || b.contains("allergic") || b.contains("dislikes") {
        "avoids"
    } else if b.contains("prefers") || b.contains("likes") || b.contains("uses") {
        "prefers"
    } else {
        "related_to"
    }
}

/// Extract normalized entity nodes and typed relation edges from a memory fact and optional topic.
pub fn extract_fact_entities(person: &str, fact: &str, topic: Option<&str>) -> ExtractedGraph {
    let mut entities = Vec::new();
    let mut seen_ids = BTreeSet::new();
    let mut links = Vec::new();
    let mut seen_links: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut ordered_spans: Vec<(usize, String)> = Vec::new();

    // 1. Emails & their domains
    for (byte_idx, raw_tok) in fact.split_whitespace().enumerate() {
        let tok = strip_punct(raw_tok);
        if let Some((local, dom)) = tok.split_once('@') {
            if !local.is_empty() && dom.contains('.') && !dom.starts_with('.') && !dom.ends_with('.') {
                let email_id = push_entity(person, &mut entities, &mut seen_ids, "email", tok);
                let dom_id = push_entity(person, &mut entities, &mut seen_ids, "domain", dom);
                if let Some(eid) = &email_id {
                    ordered_spans.push((byte_idx, eid.clone()));
                }
                if let (Some(src), Some(dst)) = (email_id, dom_id) {
                    if src != dst && links.len() < MAX_LINKS_PER_FACT && seen_links.insert((src.clone(), "belongs_to_domain".into(), dst.clone())) {
                        links.push(LinkSpec { src_id: src, rel: "belongs_to_domain".into(), dst_id: dst });
                    }
                }
            }
        }
    }

    // 2. Proper-noun spans & ALL-CAPS acronyms in token sequence order
    let words_with_offsets: Vec<(usize, &str)> = {
        let mut items = Vec::new();
        let mut pos = 0usize;
        for part in fact.split_whitespace() {
            if let Some(rel) = fact[pos..].find(part) {
                let start = pos + rel;
                items.push((start, part));
                pos = start + part.len();
            }
        }
        items
    };

    let mut i = 0usize;
    while i < words_with_offsets.len() {
        let (start_byte, raw_first) = words_with_offsets[i];
        let first = strip_punct(raw_first);
        let at_sentence_start = i == 0 || words_with_offsets[i - 1].1.ends_with(['.', '!', '?']);
        if is_acronym(first) && !is_stopword(first) {
            if let Some(id) = push_entity(person, &mut entities, &mut seen_ids, "acronym", first) {
                ordered_spans.push((start_byte, id));
            }
            i += 1;
            continue;
        }
        if is_capitalized_word(first) && !first.contains('@') {
            let mut span_words: Vec<&str> = vec![first];
            let mut j = i + 1;
            while j < words_with_offsets.len() && span_words.len() < 4 {
                if words_with_offsets[j - 1].1.ends_with([',', '.', ';', ':', '!', '?']) {
                    break;
                }
                let next_w = strip_punct(words_with_offsets[j].1);
                if (is_capitalized_word(next_w) || is_acronym(next_w)) && !next_w.contains('@') {
                    span_words.push(next_w);
                    j += 1;
                } else {
                    break;
                }
            }
            let keep = span_words.len() >= 2 || (!is_stopword(first) && (!at_sentence_start || first.chars().count() >= 3));
            if keep {
                let joined = span_words.join(" ");
                if !is_stopword(&joined) {
                    if let Some(id) = push_entity(person, &mut entities, &mut seen_ids, "entity", &joined) {
                        ordered_spans.push((start_byte, id));
                    }
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }

    // 3. Directed edges between adjacent extracted entities in the fact text
    ordered_spans.sort_by_key(|(pos, _)| *pos);
    for pair in ordered_spans.windows(2) {
        if links.len() >= MAX_LINKS_PER_FACT {
            break;
        }
        let (pos_a, ref src_id) = pair[0];
        let (pos_b, ref dst_id) = pair[1];
        if src_id == dst_id {
            continue;
        }
        let between = fact.get(pos_a..pos_b).unwrap_or_default();
        let rel = infer_relation(between).to_string();
        if seen_links.insert((src_id.clone(), rel.clone(), dst_id.clone())) {
            links.push(LinkSpec { src_id: src_id.clone(), rel, dst_id: dst_id.clone() });
        }
    }

    // 4. Optional explicit topic + in_topic links
    if let Some(topic_raw) = topic.map(str::trim).filter(|t| !t.is_empty()) {
        if let Some(topic_id) = push_entity(person, &mut entities, &mut seen_ids, "topic", topic_raw) {
            for (_, ent_id) in &ordered_spans {
                if links.len() >= MAX_LINKS_PER_FACT {
                    break;
                }
                if ent_id != &topic_id && seen_links.insert((ent_id.clone(), "in_topic".into(), topic_id.clone())) {
                    links.push(LinkSpec { src_id: ent_id.clone(), rel: "in_topic".into(), dst_id: topic_id.clone() });
                }
            }
        }
    }

    ExtractedGraph { entities, links }
}

/// Extract normalized entity lookup phrases and significant words for graph retrieval.
pub fn query_entity_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut seen = BTreeSet::new();
    let extracted = extract_fact_entities("query", query, None);
    for e in extracted.entities {
        if seen.insert(e.norm_name.clone()) {
            terms.push(e.norm_name);
        }
    }
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '@' | '.' | '-' | '_'))
        .map(normalize_entity_name)
        .filter(|w| w.chars().count() >= 3 && !is_stopword(w))
        .collect();
    for pair in words.windows(2) {
        let bigram = format!("{} {}", pair[0], pair[1]);
        if seen.insert(bigram.clone()) {
            terms.push(bigram);
        }
    }
    for w in words {
        if seen.insert(w.clone()) {
            terms.push(w);
        }
    }
    terms.truncate(12);
    terms
}
