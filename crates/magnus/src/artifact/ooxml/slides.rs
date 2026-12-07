//! A presentation as its parts: its slides, each a layout and what fills it
//! (title, subtitle, bullet items, text, a quote, a table). A .pptx is read
//! into this (`read`) and written from it (`ui::deck::pptx`, which names each
//! slide's layout in the file so it reads back the same); the app draws,
//! edits and sends it back as this, and Magnus reads and writes it as
//! markup, slides apart by `---` lines
//! (decisions/2026-12-06-every-artifact-is-its-file.md).
use super::view::{attr, bits, numbered, unescape, Bit, Zip};
use serde::{Deserialize, Serialize};

/// A presentation's slides.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub slides: Vec<Slide>,
}

fn empty(s: &str) -> bool {
    s.is_empty()
}

/// One slide. `layout` is `title`, `bullets`, `text`, `quote` or `table`;
/// a quote's words are its `text`, said by its `subtitle`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub layout: String,
    #[serde(default, skip_serializing_if = "empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
}

impl Slide {
    /// Its layout from what it holds: a table, bullets, a quote, text, or
    /// only a title.
    pub fn laid_out(mut self) -> Slide {
        self.layout = if !self.columns.is_empty() || !self.rows.is_empty() {
            "table"
        } else if !self.items.is_empty() {
            "bullets"
        } else if self.layout == "quote" && !self.text.is_empty() {
            "quote"
        } else if !self.text.is_empty() {
            "text"
        } else {
            "title"
        }
        .into();
        self
    }
}

/// The .pptx file of a presentation.
pub fn pptx(deck: &Deck) -> Vec<u8> {
    crate::ui::deck::pptx(&serde_json::to_value(deck).unwrap_or_default())
}

/// The presentation in a .pptx file's bytes, if it is one.
pub fn read(bytes: &[u8]) -> Option<Deck> {
    let zip = Zip::open(bytes)?;
    zip.text("ppt/presentation.xml")?;
    let slides = numbered(&zip, "ppt/slides/", "slide").into_iter().filter_map(|part| zip.text(part)).map(|xml| slide_of(&xml)).collect();
    Some(Deck { slides })
}

/// One slide's XML back as the slide: its layout from the slide's name,
/// its first text box the title, the next its body's lines.
fn slide_of(xml: &str) -> Slide {
    let (mut layout, mut boxes, mut para, mut inside) = (String::new(), Vec::<Vec<String>>::new(), String::new(), false);
    for bit in bits(xml) {
        match bit {
            Bit::Open("p:cSld", a) => layout = attr(a, "name").map(unescape).unwrap_or_default(),
            Bit::Open("p:sp", _) => boxes.push(vec![]),
            Bit::Open("a:t", a) if !a.ends_with('/') => inside = true,
            Bit::Close("a:t") => inside = false,
            Bit::Text(t) if inside => para.push_str(&unescape(t)),
            Bit::Close("a:p") => {
                if let Some(b) = boxes.last_mut() {
                    b.push(std::mem::take(&mut para));
                }
            }
            _ => {}
        }
    }
    let title = boxes.first().map(|b| b.join(" ").trim().to_string()).unwrap_or_default();
    let body: Vec<String> = boxes.iter().skip(1).flatten().cloned().collect();
    let lines = || body.iter().filter(|l| !l.trim().is_empty()).cloned();
    let mut s = Slide { layout: layout.clone(), title, ..Slide::default() };
    match layout.as_str() {
        "title" => s.subtitle = lines().collect::<Vec<_>>().join(" "),
        "bullets" => s.items = lines().map(|l| l.trim_start_matches('\u{2022}').trim().to_string()).collect(),
        "quote" => {
            let mut l = lines();
            s.text = l.next().unwrap_or_default().trim_matches(|c| c == '\u{201c}' || c == '\u{201d}').to_string();
            s.subtitle = l.collect::<Vec<_>>().join(" ");
        }
        "table" => {
            let mut l = lines().map(|x| x.split(" | ").map(String::from).collect::<Vec<_>>());
            s.columns = l.next().unwrap_or_default();
            s.rows = l.collect();
        }
        _ => s.text = body.join("\n").trim().to_string(),
    }
    s.laid_out()
}

/// A table cell in markup: its pipes escaped, on one line.
fn cell(c: &str) -> String {
    c.replace('|', "\\|").replace('\n', " ")
}

/// One slide as Magnus reads and writes it.
fn slide_markup(s: &Slide) -> String {
    let mut out: Vec<String> = (!s.title.is_empty()).then(|| format!("# {}", s.title)).into_iter().collect();
    if s.layout == "quote" {
        out.push(format!("> {}", s.text));
    }
    if !s.subtitle.is_empty() {
        out.push(format!("## {}", s.subtitle));
    }
    out.extend(s.items.iter().map(|i| format!("- {i}")));
    if !s.columns.is_empty() || !s.rows.is_empty() {
        let line = |r: &[String]| format!("| {} |", r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(" | "));
        out.push(line(&s.columns));
        out.push(format!("|{}|", vec!["---"; s.columns.len().max(1)].join("|")));
        out.extend(s.rows.iter().map(|r| line(r)));
    }
    if s.layout != "quote" && !s.text.is_empty() {
        out.push(s.text.clone());
    }
    out.join("\n")
}

/// The presentation as markup: each slide a `# title`, then `## subtitle`,
/// `- item` lines, a `> quote`, a table or plain text; slides apart by `---`.
pub fn markup_of(d: &Deck) -> String {
    d.slides.iter().map(slide_markup).collect::<Vec<_>>().join("\n\n---\n\n")
}

/// The presentation in markup; each slide's layout follows from what it holds.
pub fn of_markup(text: &str) -> Deck {
    let mut slides = vec![];
    let mut chunk: Vec<&str> = vec![];
    let mut flush = |chunk: &mut Vec<&str>| {
        let s = slide_from(chunk);
        chunk.clear();
        if s != Slide::default() {
            slides.push(s.laid_out());
        }
    };
    for line in text.lines() {
        if matches!(line.trim(), "---" | "***" | "___") {
            flush(&mut chunk);
        } else {
            chunk.push(line);
        }
    }
    flush(&mut chunk);
    Deck { slides }
}

/// One slide's markup lines as the slide; its layout is set after.
fn slide_from(lines: &[&str]) -> Slide {
    let mut s = Slide::default();
    let mut text: Vec<&str> = vec![];
    let mut table: Vec<Vec<String>> = vec![];
    for line in lines {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("# ") {
            s.title = h.trim().into();
        } else if let Some(h) = t.strip_prefix("## ") {
            s.subtitle = h.trim().into();
        } else if let Some(i) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            s.items.push(i.trim().into());
        } else if let Some(q) = t.strip_prefix('>') {
            s.layout = "quote".into();
            text.push(q.trim());
        } else if t.starts_with('|') {
            if !t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                let inner = t.trim_matches('|');
                table.push(inner.split('|').map(|c| c.trim().replace("\\", "")).collect());
            }
        } else if !t.is_empty() {
            text.push(t);
        }
    }
    s.text = text.join("\n");
    if !table.is_empty() {
        s.columns = table.remove(0);
        s.rows = table;
    }
    s
}

/// A presentation as units that merge one by one: a slide each.
pub fn units(d: &Deck) -> Vec<String> {
    d.slides.iter().filter_map(|s| serde_json::to_string(s).ok()).collect()
}

/// Merged units back as a presentation.
pub fn of_units<'a>(units: impl Iterator<Item = &'a str>) -> Option<Deck> {
    let slides: Option<Vec<Slide>> = units.map(|u| serde_json::from_str(u).ok()).collect();
    Some(Deck { slides: slides? })
}

#[cfg(test)]
#[path = "slides_tests.rs"]
mod tests;
