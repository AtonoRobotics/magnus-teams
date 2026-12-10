//! A Word document as its parts: the paragraphs, headings, lists, quotes,
//! code, tables, rules and charts of its body, each paragraph a list of runs
//! with how they look. A .docx file is read into this (`read`) and written
//! from it (`docx::docx`); the app draws, edits and sends it back as this,
//! so a document stays a Word file throughout
//! (decisions/2026-12-06-a-document-is-its-file.md).
use super::media;
use super::package::{attr, bits, unescape, Bit, Zip};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The smallest and largest type a run is set in, in points.
const SIZE_RANGE_PT: std::ops::RangeInclusive<f32> = 4.0..=96.0;
/// The widest a picture is set, in inches: the text width of a Letter page.
pub const MAX_IMAGE_WIDTH_IN: f32 = 6.5;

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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<Align>,
    },
    Para {
        runs: Vec<Run>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<Align>,
        /// The colour behind the paragraph, as a callout box has, #RRGGBB.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<String>,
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
        /// The heading row's colour, #RRGGBB; its words turn white on a dark one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header: Option<String>,
    },
    Rule,
    /// A native chart, its part's XML kept as it was.
    Chart {
        part: String,
    },
    /// A picture in the text (`media`): a PNG or JPEG as a data URL.
    Image {
        src: String,
        /// How wide it is set, in inches; its own size, fitted to the page, when none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<Align>,
        /// The line under it, which also describes it to readers that cannot see it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
}

/// Where a paragraph's lines sit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    /// Word's name for it (`w:jc`).
    pub fn word(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
            Align::Justify => "both",
        }
    }

    /// From Word's name, or a page's.
    pub fn of(name: &str) -> Option<Align> {
        match name {
            "left" | "start" => Some(Align::Left),
            "center" => Some(Align::Center),
            "right" | "end" => Some(Align::Right),
            "both" | "justify" | "distribute" => Some(Align::Justify),
            _ => None,
        }
    }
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
    /// Its colour, #RRGGBB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The colour behind it, #RRGGBB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// Its size in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    /// Its typeface, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
}

impl Run {
    /// The same look, other words.
    pub fn with(&self, text: String) -> Run {
        Run { text, ..self.clone() }
    }
}

impl Block {
    /// A plain paragraph.
    pub fn para(runs: Vec<Run>) -> Block {
        Block::Para { runs, align: None, fill: None }
    }

    /// A heading, set as its level is.
    pub fn heading(level: u8, runs: Vec<Run>) -> Block {
        Block::Heading { level, runs, align: None }
    }

    /// A table with a plain heading row.
    pub fn table(rows: Vec<Vec<Vec<Run>>>) -> Block {
        Block::Table { rows, header: None }
    }

    /// Its words, without how they look.
    pub fn plain(&self) -> String {
        let of = |runs: &[Run]| runs.iter().map(|r| r.text.as_str()).collect::<String>();
        match self {
            Block::Heading { runs, .. } | Block::Para { runs, .. } | Block::Item { runs, .. } | Block::Quote { runs } => of(runs),
            Block::Code { lines } => lines.join("\n"),
            Block::Image { caption, .. } => caption.clone().unwrap_or_default(),
            Block::Table { rows, .. } => rows.iter().map(|r| r.iter().map(|c| of(c)).collect::<Vec<_>>().join(" | ")).collect::<Vec<_>>().join("\n"),
            Block::Rule | Block::Chart { .. } => String::new(),
        }
    }
}

impl Word {
    /// What is wrong with it, if anything, for the writer of it to fix: a
    /// colour that is not #RRGGBB, a size out of range, a picture that is not
    /// a PNG or JPEG data URL.
    pub fn problem(&self) -> Option<String> {
        let colour = |c: &Option<String>, what: &str| c.as_deref().filter(|c| media::hex(c).is_none()).map(|c| format!("{what} {c:?} is not a #RRGGBB colour"));
        let run = |r: &Run| {
            colour(&r.color, "color")
                .or_else(|| colour(&r.highlight, "highlight"))
                .or_else(|| r.size.filter(|s| !SIZE_RANGE_PT.contains(s)).map(|s| format!("size {s} is not between 4 and 96 points")))
        };
        let runs = |rs: &[Run]| rs.iter().find_map(run);
        self.blocks.iter().find_map(|b| match b {
            Block::Heading { runs: rs, .. } | Block::Item { runs: rs, .. } | Block::Quote { runs: rs } => runs(rs),
            Block::Para { runs: rs, fill, .. } => colour(fill, "fill").or_else(|| runs(rs)),
            Block::Table { rows, header } => colour(header, "header").or_else(|| rows.iter().flatten().find_map(|c| runs(c))),
            Block::Image { src, width, .. } => media::of_url(src)
                .err()
                .or_else(|| width.filter(|w| !(*w > 0.0 && *w <= MAX_IMAGE_WIDTH_IN)).map(|w| format!("width {w} is not between 0 and {MAX_IMAGE_WIDTH_IN} inches"))),
            Block::Code { .. } | Block::Rule | Block::Chart { .. } => None,
        })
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
            Bit::Open("w:abstractNum", a) => abstract_id = attr(a, "w:abstractNumId").unwrap_or("").into(),
            Bit::Open("w:lvl", a) => level0 = attr(a, "w:ilvl") == Some("0"),
            Bit::Open("w:numFmt", a) if level0 => {
                formats.insert(abstract_id.clone(), attr(a, "w:val") != Some("bullet"));
            }
            Bit::Open("w:num", a) => num_id = attr(a, "w:numId").unwrap_or("").into(),
            Bit::Open("w:abstractNumId", a) => {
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
            Bit::Open("Relationship", a) => Some((attr(a, "Id")?.to_string(), unescape(attr(a, "Target")?))),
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
    align: Option<Align>,
    fill: Option<String>,
    runs: Vec<Run>,
    /// A picture in it: its data URL, width in inches and description.
    image: Option<(String, Option<f32>, Option<String>)>,
}

/// English Microsoft Word's highlighter colours, by name.
fn highlighter(name: &str) -> Option<&'static str> {
    Some(match name {
        "yellow" => "#FFFF00",
        "green" => "#00FF00",
        "cyan" => "#00FFFF",
        "magenta" => "#FF00FF",
        "blue" => "#0000FF",
        "red" => "#FF0000",
        "darkBlue" => "#000080",
        "darkCyan" => "#008080",
        "darkGreen" => "#008000",
        "darkMagenta" => "#800080",
        "darkRed" => "#800000",
        "darkYellow" => "#808000",
        "darkGray" => "#808080",
        "lightGray" => "#C0C0C0",
        "black" => "#000000",
        _ => return None,
    })
}

/// A colour attribute as a document keeps it, #RRGGBB; none for "auto".
fn colour_of(attrs: &str, name: &str) -> Option<String> {
    attr(attrs, name).filter(|v| *v != "auto").and_then(media::hex).map(|h| format!("#{h}"))
}

/// DrawingML's units (EMUs) in an inch.
const EMU_PER_INCH: f32 = 914_400.0;

/// The document in a .docx file's bytes, if it is one.
pub fn read(bytes: &[u8]) -> Option<Word> {
    let zip = Zip::open(bytes)?;
    let xml = zip.text("word/document.xml")?;
    let rels = zip.text("word/_rels/document.xml.rels").map(|r| targets(&r)).unwrap_or_default();
    let ordered = zip.text("word/numbering.xml").map(|n| ordered_numbers(&n)).unwrap_or_default();
    let part = |target: &str| format!("word/{}", target.trim_start_matches('/').trim_start_matches("word/"));
    let mut blocks: Vec<Block> = vec![];
    let (mut p, mut run, mut link) = (Para::default(), Run::default(), None::<String>);
    let (mut in_ppr, mut in_rpr, mut in_text, mut in_run, mut in_tcpr) = (false, false, false, false, false);
    // A picture being read: its width and description, until its data.
    let (mut extent, mut descr) = (None::<f32>, None::<String>);
    // Table rows being read; a cell's paragraphs join into its runs.
    let (mut table, mut row, mut cell, mut depth): (Vec<Row>, Row, Vec<Run>, usize) = (vec![], vec![], vec![], 0);
    let mut header: Option<String> = None;
    for bit in bits(&xml) {
        match bit {
            Bit::Open("w:pPr", _) => in_ppr = true,
            Bit::Close("w:pPr") => in_ppr = false,
            Bit::Open("w:rPr", _) => in_rpr = true,
            Bit::Close("w:rPr") => in_rpr = false,
            Bit::Open("w:tcPr", _) => in_tcpr = true,
            Bit::Close("w:tcPr") => in_tcpr = false,
            Bit::Open("w:pStyle", a) => p.style = attr(a, "w:val").unwrap_or("").to_ascii_lowercase(),
            Bit::Open("w:ilvl", a) if in_ppr => p.level = attr(a, "w:val").and_then(|v| v.parse().ok()).unwrap_or(0).min(MAX_LIST_LEVEL),
            Bit::Open("w:numId", a) if in_ppr => p.num = attr(a, "w:val").unwrap_or("").into(),
            Bit::Open("w:bottom", _) if in_ppr => p.rule = true,
            Bit::Open("w:jc", a) if in_ppr && !in_rpr => p.align = attr(a, "w:val").and_then(Align::of),
            Bit::Open("w:shd", a) if in_ppr && !in_rpr => p.fill = colour_of(a, "w:fill"),
            Bit::Open("w:shd", a) if in_tcpr && table.is_empty() && row.is_empty() => header = colour_of(a, "w:fill"),
            Bit::Open("w:hyperlink", a) => link = attr(a, "r:id").and_then(|id| rels.get(id)).cloned(),
            Bit::Close("w:hyperlink") => link = None,
            Bit::Open("w:r", _) => {
                in_run = true;
                run = Run { link: link.clone(), ..Run::default() };
            }
            Bit::Close("w:r") => in_run = false,
            Bit::Open("w:b", a) if in_run && !in_ppr => run.bold = on(a),
            Bit::Open("w:i", a) if in_run && !in_ppr => run.italic = on(a),
            Bit::Open("w:u", a) if in_run && !in_ppr => run.underline = on(a),
            Bit::Open("w:strike", a) if in_run && !in_ppr => run.strike = on(a),
            Bit::Open("w:color", a) if in_run && !in_ppr => run.color = colour_of(a, "w:val"),
            Bit::Open("w:shd", a) if in_run && !in_ppr => run.highlight = colour_of(a, "w:fill"),
            Bit::Open("w:highlight", a) if in_run && !in_ppr => run.highlight = attr(a, "w:val").and_then(highlighter).map(String::from),
            Bit::Open("w:sz", a) if in_run && !in_ppr => run.size = attr(a, "w:val").and_then(|v| v.parse::<f32>().ok()).map(|h| h / 2.0),
            Bit::Open("w:rFonts", a) if in_run && !in_ppr => run.font = attr(a, "w:ascii").map(unescape),
            Bit::Open("w:rStyle", a) if in_run => {
                let s = attr(a, "w:val").unwrap_or("").to_ascii_lowercase();
                run.code |= s.contains("code");
            }
            Bit::Open("w:t", a) if !a.ends_with('/') => in_text = true,
            Bit::Close("w:t") => in_text = false,
            Bit::Text(t) if in_text && in_run => p.runs.push(run.with(unescape(t))),
            Bit::Open("w:tab", _) if in_run => p.runs.push(run.with("\t".into())),
            Bit::Open("w:br", _) if in_run => p.runs.push(run.with("\n".into())),
            Bit::Open("wp:extent", a) => extent = attr(a, "cx").and_then(|v| v.parse::<f32>().ok()).map(|cx| (cx / EMU_PER_INCH * 100.0).round() / 100.0),
            Bit::Open("wp:docPr", a) => descr = attr(a, "descr").map(unescape).filter(|d| !d.is_empty()),
            Bit::Open("a:blip", a) => {
                if let Some(src) = attr(a, "r:embed").and_then(|id| rels.get(id)).and_then(|t| zip.bytes(&part(t))).and_then(|b| media::data_url(&b)) {
                    p.image = Some((src, extent.take(), descr.take()));
                }
            }
            Bit::Open("c:chart", a) => {
                (extent, descr) = (None, None);
                if let Some(chart) = attr(a, "r:id").and_then(|id| rels.get(id)).and_then(|t| zip.text(&part(t))) {
                    blocks.push(Block::Chart { part: chart });
                }
            }
            Bit::Open("w:tbl", _) => {
                depth += 1;
                table.clear();
                header = None;
            }
            Bit::Open("w:tr", _) => row.clear(),
            Bit::Open("w:tc", _) => cell.clear(),
            Bit::Close("w:tc") => row.push(std::mem::take(&mut cell)),
            Bit::Close("w:tr") => table.push(std::mem::take(&mut row)),
            Bit::Close("w:tbl") => {
                depth = depth.saturating_sub(1);
                let mut rows = std::mem::take(&mut table);
                // White words are what a dark heading row gives them, not their own colour.
                if let (Some(first), Some(h)) = (rows.first_mut(), header.as_deref()) {
                    if media::dark(h) {
                        first.iter_mut().flatten().filter(|r| r.color.as_deref() == Some("#FFFFFF")).for_each(|r| r.color = None);
                    }
                }
                blocks.push(Block::Table { rows, header: header.take() });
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
fn push_para(blocks: &mut Vec<Block>, mut p: Para, ordered: &BTreeMap<String, bool>) {
    if let Some((src, width, caption)) = p.image.take() {
        blocks.push(Block::Image { src, width, align: p.align, caption });
    }
    let runs = joined(p.runs);
    let style = p.style.as_str();
    if let Some(level) = style.strip_prefix("heading").and_then(|n| n.parse::<u8>().ok()).or((style == "title").then_some(1)) {
        blocks.push(Block::Heading { level: level.clamp(1, 6), runs, align: p.align });
    } else if style == "caption" && matches!(blocks.last(), Some(Block::Image { .. })) {
        // The line under a picture is its caption.
        if let Some(Block::Image { caption, .. }) = blocks.last_mut() {
            *caption = Some(runs.iter().map(|r| r.text.as_str()).collect());
        }
    } else if style == "code" {
        blocks.push(Block::Code { lines: vec![runs.iter().map(|r| r.text.as_str()).collect()] });
    } else if !p.num.is_empty() && p.num != "0" {
        blocks.push(Block::Item { ordered: ordered.get(&p.num).copied().unwrap_or(false), level: p.level, runs });
    } else if style.contains("quote") {
        blocks.push(Block::Quote { runs });
    } else if runs.is_empty() {
        if p.rule && p.fill.is_none() {
            blocks.push(Block::Rule);
        }
    } else {
        blocks.push(Block::Para { runs, align: p.align, fill: p.fill });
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
pub(crate) mod tests;
