//! An Office file read back for the side panel: a Word document, an Excel
//! workbook or a PowerPoint deck drawn as plain HTML, so it opens in Magnus
//! with no Office or other program. Only its words, headings, lists and
//! tables are drawn; nothing in the file runs.

use std::io::Read;

/// The most one part of a file may hold once unpacked.
const MAX_PART_BYTES: usize = 32 << 20;
/// The most entries a zip archive may hold.
const MAX_ZIP_ENTRIES: usize = 1024;
/// The most cumulative unpacked bytes read from one archive.
const MAX_TOTAL_UNPACKED_BYTES: usize = 64 << 20;
/// The most rows drawn from one sheet.
const MAX_SHEET_ROWS: usize = 2000;
/// The most columns drawn from one sheet.
const MAX_SHEET_COLUMNS: usize = 200;
pub(super) const MAX_WORKBOOK_SHEETS: usize = 100;
pub(super) const MAX_DECK_SLIDES: usize = 500;
pub(super) const MAX_DOC_CHARTS: usize = 64;

/// The file drawn as HTML, when it is an Office file this can read.
pub fn view(name: &str, bytes: &[u8]) -> Option<String> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let parts = Zip::open(bytes)?;
    match ext.as_str() {
        "docx" => Some(word(&parts.text("word/document.xml")?)),
        "xlsx" => Some(sheets(&parts)),
        "pptx" => Some(slides(&parts)),
        _ => None,
    }
}

/// The parts of a zip, read from its central directory.
pub(super) struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<(String, u16, usize, usize)>,
    unpacked: std::cell::Cell<usize>,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}

impl<'a> Zip<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        let end = (0..bytes.len().saturating_sub(21)).rev().find(|&i| bytes[i..].starts_with(&[0x50, 0x4b, 5, 6]))?;
        let (count, mut at) = (u16_at(bytes, end + 10)?, u32_at(bytes, end + 16)?);
        if usize::from(count) > MAX_ZIP_ENTRIES {
            return None;
        }
        let mut entries = Vec::with_capacity(usize::from(count));
        let mut seen_offsets = std::collections::HashSet::with_capacity(usize::from(count));
        for _ in 0..count {
            if !bytes.get(at..)?.starts_with(&[0x50, 0x4b, 1, 2]) {
                return None;
            }
            let (method, size, n, extra, note, local) = (
                u16_at(bytes, at + 10)?,
                u32_at(bytes, at + 20)?,
                u16_at(bytes, at + 28)? as usize,
                u16_at(bytes, at + 30)? as usize,
                u16_at(bytes, at + 32)? as usize,
                u32_at(bytes, at + 42)?,
            );
            if !seen_offsets.insert(local) || !bytes.get(local..)?.starts_with(&[0x50, 0x4b, 3, 4]) {
                return None;
            }
            let name_end = at.checked_add(46)?.checked_add(n)?;
            let name = String::from_utf8_lossy(bytes.get(at + 46..name_end)?).into_owned();
            let hdr_len = 30usize.checked_add(u16_at(bytes, local + 26)? as usize)?.checked_add(u16_at(bytes, local + 28)? as usize)?;
            let data_start = local.checked_add(hdr_len)?;
            let data_end = data_start.checked_add(size)?;
            bytes.get(data_start..data_end)?;
            entries.push((name, method, size, local));
            at = name_end.checked_add(extra)?.checked_add(note)?;
        }
        Some(Zip { bytes, entries, unpacked: std::cell::Cell::new(0) })
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.0.as_str())
    }

    pub(super) fn text(&self, name: &str) -> Option<String> {
        let (_, method, size, local) = self.entries.iter().find(|e| e.0 == name)?;
        let b = self.bytes;
        let start = local.checked_add(30)?.checked_add(u16_at(b, local + 26)? as usize)?.checked_add(u16_at(b, local + 28)? as usize)?;
        let rem = MAX_TOTAL_UNPACKED_BYTES.saturating_sub(self.unpacked.get());
        let cap = MAX_PART_BYTES.min(rem);
        let raw = b.get(start..start.checked_add(*size)?)?;
        let mut out = Vec::new();
        match method {
            0 => {
                if *size > cap {
                    return None;
                }
                out.extend_from_slice(raw);
            }
            8 => {
                flate2::read::DeflateDecoder::new(raw).take(cap as u64 + 1).read_to_end(&mut out).ok()?;
            }
            _ => return None,
        }
        if out.len() > cap {
            return None;
        }
        self.unpacked.set(self.unpacked.get().saturating_add(out.len()));
        Some(String::from_utf8_lossy(&out).into_owned())
    }
}

/// XML as a run of tags and the text between them. The `bool` in `Open` is `true` for self-closing tags.
pub(super) enum Bit<'a> {
    Open(&'a str, &'a str, bool),
    Close(&'a str),
    Text(&'a str),
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), c) if c == q => quote = None,
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

pub(super) fn bits(xml: &str) -> impl Iterator<Item = Bit<'_>> {
    let mut rest = xml;
    std::iter::from_fn(move || loop {
        if rest.is_empty() {
            return None;
        }
        if rest.starts_with("<!--") {
            let after = &rest[4..];
            let end = after.find("-->")?;
            rest = &after[end + 3..];
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let after = &rest[9..];
            let end = after.find("]]>")?;
            rest = &after[end + 3..];
            continue;
        }
        if let Some(tag) = rest.strip_prefix('<') {
            let end = find_tag_end(tag)?;
            let inner = tag[..end].trim();
            rest = &tag[end + 1..];
            if inner.starts_with('?') || inner.starts_with('!') {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Bit::Close(name.trim()));
            }
            let empty = inner.ends_with('/');
            let inner = inner.strip_suffix('/').unwrap_or(inner).trim_end();
            let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            return Some(Bit::Open(name, attrs, empty));
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let text = &rest[..end];
        rest = &rest[end..];
        return Some(Bit::Text(text));
    })
}

/// An attribute's value, by its exact name.
pub(super) fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut s = attrs.trim_start();
    while !s.is_empty() {
        let eq = s.find('=')?;
        let key = s[..eq].trim();
        let after_eq = s[eq + 1..].trim_start();
        let quote = after_eq.chars().next().filter(|&c| c == '"' || c == '\'')?;
        let rest = &after_eq[1..];
        let end = rest.find(quote)?;
        let val = &rest[..end];
        if key == name {
            return Some(val);
        }
        s = rest[end + 1..].trim_start();
    }
    None
}

/// XML's escapes undone.
pub(super) fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let code = &tail[1..end];
        let c = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => code.strip_prefix("#x").map_or_else(|| code.strip_prefix('#').and_then(|n| n.parse().ok()), |h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A Word document's paragraphs, headings, lists and tables.
fn word(xml: &str) -> String {
    let (mut out, mut para, mut in_text) = (String::new(), String::new(), false);
    let (mut heading, mut listed, mut cells) = (0u8, false, 0usize);
    let mut in_list = false;
    for bit in bits(xml) {
        match bit {
            Bit::Open("w:t", _, false) => in_text = true,
            Bit::Close("w:t") => in_text = false,
            Bit::Text(t) if in_text => para.push_str(&esc(&unescape(t))),
            Bit::Open("w:tab", _, _) => para.push(' '),
            Bit::Open("w:br", _, _) => para.push_str("<br>"),
            Bit::Open("w:pStyle", a, _) => {
                let style = attr(a, "w:val").unwrap_or("").to_ascii_lowercase();
                heading = match style.strip_prefix("heading").and_then(|n| n.parse::<u8>().ok()) {
                    Some(n) => n.clamp(1, 6),
                    None if style == "title" => 1,
                    None => 0,
                };
                listed |= style.starts_with("list");
            }
            Bit::Open("w:numPr", _, _) => listed = true,
            Bit::Open("w:tbl", _, false) => out.push_str("<table>"),
            Bit::Close("w:tbl") => out.push_str("</table>"),
            Bit::Open("w:tr", _, false) => out.push_str("<tr>"),
            Bit::Close("w:tr") => out.push_str("</tr>"),
            Bit::Open("w:tc", _, false) => {
                cells += 1;
                out.push_str("<td>");
            }
            Bit::Close("w:tc") if cells > 0 => {
                cells -= 1;
                out.push_str("</td>");
            }
            Bit::Close("w:p") => {
                let text = std::mem::take(&mut para);
                if cells > 0 {
                    if !text.is_empty() {
                        out.push_str(&format!("<div>{text}</div>"));
                    }
                } else {
                    if listed && !in_list {
                        out.push_str("<ul>");
                    } else if !listed && in_list {
                        out.push_str("</ul>");
                    }
                    in_list = listed;
                    match (listed, heading) {
                        (true, _) => out.push_str(&format!("<li>{text}</li>")),
                        (false, 0) if text.is_empty() => {}
                        (false, 0) => out.push_str(&format!("<p>{text}</p>")),
                        (false, n) => out.push_str(&format!("<h{n}>{text}</h{n}>")),
                    }
                }
                (heading, listed) = (0, false);
            }
            _ => {}
        }
    }
    if in_list {
        out.push_str("</ul>");
    }
    out
}

/// Parts named `<dir><stem><n>.xml`, in number order.
pub(super) fn numbered<'z>(parts: &'z Zip, dir: &str, stem: &str) -> Vec<&'z str> {
    let mut found: Vec<(u32, &str)> = parts.names().filter_map(|n| Some((n.strip_prefix(dir)?.strip_prefix(stem)?.strip_suffix(".xml")?.parse().ok()?, n))).collect();
    found.sort();
    found.into_iter().map(|(_, n)| n).collect()
}

/// The texts of `<t>` elements inside each `item` element.
pub(super) fn texts_in(xml: &str, item: &str, text: &str) -> Vec<String> {
    let (mut all, mut now, mut inside) = (Vec::new(), String::new(), false);
    for bit in bits(xml) {
        match bit {
            Bit::Open(n, _, false) if n == text => inside = true,
            Bit::Close(n) if n == text => inside = false,
            Bit::Text(t) if inside => now.push_str(&unescape(t)),
            Bit::Close(n) if n == item => all.push(std::mem::take(&mut now)),
            _ => {}
        }
    }
    all
}

/// A column's number from a cell reference: A1 is 0, AB7 is 27.
pub(super) fn column(r: &str) -> usize {
    r.chars().take_while(char::is_ascii_alphabetic).fold(0usize, |n, c| n.saturating_mul(26).saturating_add(c.to_ascii_uppercase() as usize - 'A' as usize + 1)).saturating_sub(1)
}

/// Each sheet of a workbook as a table, under its name.
fn sheets(parts: &Zip) -> String {
    let shared = parts.text("xl/sharedStrings.xml").map(|x| texts_in(&x, "si", "t")).unwrap_or_default();
    let names: Vec<String> = parts
        .text("xl/workbook.xml")
        .map(|x| bits(&x).filter_map(|b| if let Bit::Open("sheet", a, _) = b { attr(a, "name").map(unescape) } else { None }).collect())
        .unwrap_or_default();
    let mut out = String::new();
    for (i, part) in numbered(parts, "xl/worksheets/", "sheet").into_iter().take(MAX_WORKBOOK_SHEETS).enumerate() {
        let Some(xml) = parts.text(part) else { continue };
        let mut rows: Vec<Vec<String>> = Vec::new();
        let (mut col, mut kind, mut value, mut inside, mut over) = (0, String::new(), String::new(), false, false);
        for bit in bits(&xml) {
            match bit {
                Bit::Open("row", _, false) => {
                    if rows.len() < MAX_SHEET_ROWS {
                        rows.push(Vec::new());
                        over = false;
                    } else {
                        over = true;
                    }
                }
                Bit::Open("c", a, _) => {
                    col = attr(a, "r").map_or_else(|| rows.last().map_or(0, Vec::len), column);
                    kind = attr(a, "t").unwrap_or("").to_string();
                    value.clear();
                }
                Bit::Open("v" | "t", _, false) => inside = true,
                Bit::Close("v" | "t") => inside = false,
                Bit::Text(t) if inside => value.push_str(&unescape(t)),
                Bit::Close("c") if !over && col < MAX_SHEET_COLUMNS => {
                    let shown = match kind.as_str() {
                        "s" => value.trim().parse::<usize>().ok().and_then(|n| shared.get(n).cloned()).unwrap_or_default(),
                        "b" => (if value == "1" { "TRUE" } else { "FALSE" }).to_string(),
                        _ => std::mem::take(&mut value),
                    };
                    if let Some(row) = rows.last_mut() {
                        if row.len() <= col {
                            row.resize(col + 1, String::new());
                        }
                        row[col] = shown;
                    }
                }
                _ => {}
            }
        }
        let name = names.get(i).cloned().unwrap_or_else(|| format!("Sheet {}", i + 1));
        out.push_str(&format!("<h2>{}</h2><table>", esc(&name)));
        for row in rows.iter().filter(|r| r.iter().any(|c| !c.is_empty())) {
            out.push_str(&format!("<tr>{}</tr>", row.iter().map(|c| format!("<td>{}</td>", esc(c))).collect::<String>()));
        }
        out.push_str("</table>");
    }
    out
}

/// Each slide of a deck: its first line as its title, the rest under it.
fn slides(parts: &Zip) -> String {
    let mut out = String::new();
    for (i, part) in numbered(parts, "ppt/slides/", "slide").into_iter().take(MAX_DECK_SLIDES).enumerate() {
        let Some(xml) = parts.text(part) else { continue };
        let lines: Vec<String> = texts_in(&xml, "a:p", "a:t").into_iter().filter(|l| !l.trim().is_empty()).collect();
        let (title, rest) = lines.split_first().map_or((format!("Slide {}", i + 1), &[][..]), |(t, r)| (t.clone(), r));
        out.push_str(&format!("<section class=\"slide\"><h2>{}</h2>", esc(&title)));
        for l in rest {
            out.push_str(&format!("<p>{}</p>", esc(l)));
        }
        out.push_str("</section>");
    }
    out
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
