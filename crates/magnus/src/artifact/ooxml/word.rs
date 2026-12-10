//! A Word document as its parts: the paragraphs, headings, lists, quotes,
//! code, tables, rules and charts of its body, each paragraph a list of runs
//! with how they look. A .docx file is read into this (`read`) and written
//! from it (`docx::docx`); the app draws, edits and sends it back as this,
//! so a document stays a Word file throughout
//! (decisions/2026-12-06-a-document-is-its-file.md).
use super::view::{attr, bits, unescape, Bit, Zip};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The deepest list level Word numbers.
pub const MAX_LIST_LEVEL: u8 = 8;
/// The bullet list's numbering; ordered lists take the ids after it.
pub const BULLETS_NUM: usize = 1;

/// A Word document's body.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub blocks: Vec<Block>,
}

/// One block of the body, in order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    Para {
        runs: Vec<Run>,
    },
    Item {
        ordered: bool,
        level: u8,
        runs: Vec<Run>,
    },
    Quote {
        runs: Vec<Run>,
    },
    Code {
        lines: Vec<String>,
    },
    Table {
        rows: Vec<Vec<Vec<Run>>>,
    },
    Rule,
    /// A native chart, its part's XML kept as it was.
    Chart {
        part: String,
    },
}

fn no(b: &bool) -> bool {
    !*b
}

/// A run of text and how it looks.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub text: String,
    #[serde(default, skip_serializing_if = "no")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub code: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl Run {
    /// The same look, other words.
    pub fn with(&self, text: String) -> Run {
        Run { text, ..self.clone() }
    }
}

impl Block {
    /// Its words, without how they look.
    pub fn plain(&self) -> String {
        let of = |runs: &[Run]| runs.iter().map(|r| r.text.as_str()).collect::<String>();
        match self {
            Block::Heading { runs, .. } | Block::Para { runs } | Block::Item { runs, .. } | Block::Quote { runs } => of(runs),
            Block::Code { lines } => lines.join("\n"),
            Block::Table { rows } => rows.iter().map(|r| r.iter().map(|c| of(c)).collect::<Vec<_>>().join(" | ")).collect::<Vec<_>>().join("\n"),
            Block::Rule | Block::Chart { .. } => String::new(),
        }
    }
}

/// Whether a toggle such as `<w:b/>` is on: absent value, or anything but off.
fn on(attrs: &str) -> bool {
    !matches!(attr(attrs, "w:val"), Some("0" | "false" | "none"))
}

/// The numberings that count rather than bullet: numId to whether level 0 is a number.
fn ordered_numbers(numbering: &str) -> BTreeMap<String, bool> {
    let (mut formats, mut abstract_id, mut level0) = (BTreeMap::<String, bool>::new(), String::new(), false);
    let (mut nums, mut num_id) = (BTreeMap::new(), String::new());
    for bit in bits(numbering) {
        match bit {
            Bit::Open("w:abstractNum", a, _) => abstract_id = attr(a, "w:abstractNumId").unwrap_or("").into(),
            Bit::Open("w:lvl", a, _) => level0 = attr(a, "w:ilvl") == Some("0"),
            Bit::Open("w:numFmt", a, _) if level0 => {
                formats.insert(abstract_id.clone(), attr(a, "w:val") != Some("bullet"));
            }
            Bit::Open("w:num", a, _) => num_id = attr(a, "w:numId").unwrap_or("").into(),
            Bit::Open("w:abstractNumId", a, _) => {
                nums.insert(num_id.clone(), attr(a, "w:val").unwrap_or("").to_string());
            }
            _ => {}
        }
    }
    nums.into_iter().map(|(n, a)| (n, formats.get(&a).copied().unwrap_or(false))).collect()
}

/// The targets of a part's relationships, by id.
fn targets(rels: &str) -> BTreeMap<String, String> {
    bits(rels)
        .filter_map(|b| match b {
            Bit::Open("Relationship", a, _) => Some((attr(a, "Id")?.to_string(), unescape(attr(a, "Target")?))),
            _ => None,
        })
        .collect()
}

/// A table row: its cells, each its runs.
type Row = Vec<Vec<Run>>;

/// A paragraph being read.
#[derive(Default)]
struct Para {
    style: String,
    level: u8,
    num: String,
    rule: bool,
    runs: Vec<Run>,
}

/// The document in a .docx file's bytes, if it is one.
pub fn read(bytes: &[u8]) -> Option<Word> {
    let zip = Zip::open(bytes)?;
    let xml = zip.text("word/document.xml")?;
    let rels = zip.text("word/_rels/document.xml.rels").map(|r| targets(&r)).unwrap_or_default();
    let ordered = zip.text("word/numbering.xml").map(|n| ordered_numbers(&n)).unwrap_or_default();
    let mut blocks: Vec<Block> = vec![];
    let (mut p, mut run, mut link) = (Para::default(), Run::default(), None::<String>);
    let (mut in_ppr, mut in_text, mut in_run, mut charts) = (false, false, false, 0usize);
    // Table rows being read; a cell's paragraphs join into its runs.
    let (mut table, mut row, mut cell, mut depth): (Vec<Row>, Row, Vec<Run>, usize) = (vec![], vec![], vec![], 0);
    for bit in bits(&xml) {
        match bit {
            Bit::Open("w:pPr", _, false) => in_ppr = true,
            Bit::Close("w:pPr") => in_ppr = false,
            Bit::Open("w:pStyle", a, _) => p.style = attr(a, "w:val").unwrap_or("").to_ascii_lowercase(),
            Bit::Open("w:ilvl", a, _) if in_ppr => p.level = attr(a, "w:val").and_then(|v| v.parse().ok()).unwrap_or(0).min(MAX_LIST_LEVEL),
            Bit::Open("w:numId", a, _) if in_ppr => p.num = attr(a, "w:val").unwrap_or("").into(),
            Bit::Open("w:bottom", _, _) if in_ppr => p.rule = true,
            Bit::Open("w:hyperlink", a, false) => link = attr(a, "r:id").and_then(|id| rels.get(id)).cloned(),
            Bit::Close("w:hyperlink") => link = None,
            Bit::Open("w:r", _, false) => {
                in_run = true;
                run = Run { link: link.clone(), ..Run::default() };
            }
            Bit::Close("w:r") => in_run = false,
            Bit::Open("w:b", a, _) if in_run && !in_ppr => run.bold = on(a),
            Bit::Open("w:i", a, _) if in_run && !in_ppr => run.italic = on(a),
            Bit::Open("w:u", a, _) if in_run && !in_ppr => run.underline = on(a),
            Bit::Open("w:strike", a, _) if in_run && !in_ppr => run.strike = on(a),
            Bit::Open("w:rStyle", a, _) if in_run => {
                let s = attr(a, "w:val").unwrap_or("").to_ascii_lowercase();
                run.code |= s.contains("code");
            }
            Bit::Open("w:t", _, false) => in_text = true,
            Bit::Close("w:t") => in_text = false,
            Bit::Text(t) if in_text && in_run => p.runs.push(run.with(unescape(t))),
            Bit::Open("w:tab", _, _) if in_run => p.runs.push(run.with("\t".into())),
            Bit::Open("w:br", _, _) if in_run => p.runs.push(run.with("\n".into())),
            Bit::Open("c:chart", a, _) if charts < super::view::MAX_DOC_CHARTS => {
                if let Some(part) = attr(a, "r:id").and_then(|id| rels.get(id)).and_then(|t| zip.text(&format!("word/{}", t.trim_start_matches('/').trim_start_matches("word/")))) {
                    charts += 1;
                    blocks.push(Block::Chart { part });
                }
            }
            Bit::Open("w:tbl", _, false) => {
                depth += 1;
                table.clear();
            }
            Bit::Open("w:tr", _, false) => row.clear(),
            Bit::Open("w:tc", _, false) => cell.clear(),
            Bit::Close("w:tc") => row.push(std::mem::take(&mut cell)),
            Bit::Close("w:tr") => table.push(std::mem::take(&mut row)),
            Bit::Close("w:tbl") => {
                depth = depth.saturating_sub(1);
                blocks.push(Block::Table { rows: std::mem::take(&mut table) });
            }
            Bit::Close("w:p") => {
                let para = std::mem::take(&mut p);
                if depth > 0 {
                    if !cell.is_empty() && !para.runs.is_empty() {
                        cell.push(Run { text: " ".into(), ..Run::default() });
                    }
                    cell.extend(para.runs);
                } else {
                    push_para(&mut blocks, para, &ordered);
                }
            }
            _ => {}
        }
    }
    Some(Word { blocks: merged(blocks) })
}

/// One paragraph as the block it is: its style says which.
fn push_para(blocks: &mut Vec<Block>, p: Para, ordered: &BTreeMap<String, bool>) {
    let runs = joined(p.runs);
    let style = p.style.as_str();
    if let Some(level) = style.strip_prefix("heading").and_then(|n| n.parse::<u8>().ok()).or((style == "title").then_some(1)) {
        blocks.push(Block::Heading { level: level.clamp(1, 6), runs });
    } else if style == "code" {
        blocks.push(Block::Code { lines: vec![runs.iter().map(|r| r.text.as_str()).collect()] });
    } else if !p.num.is_empty() && p.num != "0" {
        blocks.push(Block::Item { ordered: ordered.get(&p.num).copied().unwrap_or(false), level: p.level, runs });
    } else if style.contains("quote") {
        blocks.push(Block::Quote { runs });
    } else if runs.is_empty() {
        if p.rule {
            blocks.push(Block::Rule);
        }
    } else {
        blocks.push(Block::Para { runs });
    }
}

/// Runs that look the same, side by side, as one.
fn joined(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = vec![];
    for r in runs.into_iter().filter(|r| !r.text.is_empty()) {
        match out.last_mut() {
            Some(last) if last.with(String::new()) == r.with(String::new()) => last.text.push_str(&r.text),
            _ => out.push(r),
        }
    }
    out
}

/// Code lines written one paragraph each, back as one block.
fn merged(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    for b in blocks {
        match (out.last_mut(), b) {
            (Some(Block::Code { lines }), Block::Code { lines: more }) => lines.extend(more),
            (_, b) => out.push(b),
        }
    }
    out
}

#[cfg(test)]
#[path = "word_tests.rs"]
mod tests;
