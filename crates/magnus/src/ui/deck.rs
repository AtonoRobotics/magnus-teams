//! A deck drawn in a chat, as a file: its PowerPoint is written as a
//! presentation is (`artifact::ooxml::pptx`), its PDF directly here.
use crate::artifact::ooxml::slides::{Deck, Para, Slide};
use crate::artifact::ooxml::word::Run;
use serde_json::Value;

const PAGE_WIDTH_PT: u32 = 960;
const PAGE_HEIGHT_PT: u32 = 540;
const PAGE_MARGIN_PT: u32 = 48;
const TITLE_SIZE_PT: u32 = 32;
const BODY_SIZE_PT: u32 = 20;
const LINE_GAP_PT: u32 = 10;
/// Rough characters that fit a slide's width at body size.
const WRAP_CHARS: usize = 78;

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// A slide as a heading and lines of body, whatever its layout.
fn plain(slide: &Value) -> (String, Vec<String>) {
    let items = || slide["items"].as_array().map_or(vec![], |a| a.iter().filter_map(|i| i.as_str().map(String::from)).collect());
    match str_of(slide, "layout") {
        "title" => (str_of(slide, "title").to_string(), vec![str_of(slide, "subtitle").to_string()]),
        "bullets" => (str_of(slide, "title").to_string(), items().into_iter().map(|i| format!("\u{2022} {i}")).collect()),
        "quote" => (String::new(), vec![format!("\u{201c}{}\u{201d}", str_of(slide, "text")), str_of(slide, "subtitle").to_string()]),
        "image" => (str_of(slide, "title").to_string(), vec![format!("[{}]", str_of(slide, "file"))]),
        "table" => {
            let mut lines = Vec::new();
            if let Some(cols) = slide["columns"].as_array() {
                let header = cols.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" | ");
                if !header.is_empty() {
                    lines.push(header);
                }
            }
            if let Some(rows) = slide["rows"].as_array() {
                for row in rows {
                    if let Some(cells) = row.as_array() {
                        let line = cells.iter().map(|c| c.as_str().map(String::from).unwrap_or_else(|| c.to_string())).collect::<Vec<_>>().join(" | ");
                        lines.push(line);
                    }
                }
            }
            (str_of(slide, "title").to_string(), lines)
        }
        _ => (str_of(slide, "title").to_string(), str_of(slide, "text").split('\n').map(String::from).collect()),
    }
}

fn slides_of(deck: &Value) -> &[Value] {
    deck["slides"].as_array().map_or(&[], Vec::as_slice)
}

/// A drawn deck as a presentation: each slide's layout, words and table as
/// the presentation's own (`artifact::ooxml::slides`).
fn presentation(deck: &Value) -> Deck {
    let point = |text: String, bullet: bool| Para { runs: vec![Run { text, ..Run::default() }], bullet, ..Para::default() };
    let slides = slides_of(deck)
        .iter()
        .map(|s| {
            let (title, body) = plain(s);
            let mut slide = Slide { layout: "bullets".into(), title, ..Slide::default() };
            match str_of(s, "layout") {
                "title" => {
                    slide.layout = "title".into();
                    slide.subtitle = str_of(s, "subtitle").to_string();
                }
                "quote" => {
                    slide.layout = "quote".into();
                    slide.body = vec![point(str_of(s, "text").to_string(), false)];
                    slide.subtitle = str_of(s, "subtitle").to_string();
                }
                "bullets" => slide.body = s["items"].as_array().into_iter().flatten().filter_map(|i| i.as_str()).map(|i| point(i.to_string(), true)).collect(),
                "table" => {
                    let cells = |r: &Value| r.as_array().map_or(vec![], |a| a.iter().map(|c| c.as_str().map(String::from).unwrap_or_else(|| c.to_string())).collect::<Vec<_>>());
                    slide.layout = "table".into();
                    slide.table = std::iter::once(cells(&s["columns"])).chain(s["rows"].as_array().into_iter().flatten().map(cells)).filter(|r| !r.is_empty()).collect();
                    if slide.table.is_empty() {
                        slide.layout = "bullets".into();
                    }
                }
                _ => slide.body = body.into_iter().map(|l| point(l, false)).collect(),
            }
            slide
        })
        .collect();
    Deck { slides, ..Deck::default() }
}

/// The deck as a .pptx file.
pub fn pptx(deck: &Value) -> Vec<u8> {
    crate::artifact::ooxml::pptx::write(&presentation(deck))
}

/// Text for a PDF string: its own escapes, WinAnsi punctuation, and readable ASCII fallbacks.
pub(crate) fn pdf_text(s: &str) -> Vec<u8> {
    let mut out = vec![];
    for c in s.chars() {
        match c {
            '(' | ')' | '\\' => out.extend([b'\\', c as u8]),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\u{2022}' => out.push(0x95),
            '\u{2018}' => out.push(0x91),
            '\u{2019}' => out.push(0x92),
            '\u{201c}' => out.push(0x93),
            '\u{201d}' => out.push(0x94),
            '\u{2013}' => out.push(0x96),
            '\u{2014}' => out.push(0x97),
            '\u{2026}' => out.push(0x85),
            '\u{20ac}' => out.push(0x80),
            '\u{2192}' => out.extend_from_slice(b"->"),
            '\u{2190}' => out.extend_from_slice(b"<-"),
            '\u{2713}' | '\u{2714}' => out.extend_from_slice(b"[ok]"),
            '\u{00a0}' => out.push(b' '),
            c if (c as u32) < 256 => out.push(c as u32 as u8),
            _ => out.push(b'?'),
        }
    }
    out
}

fn wrapped(line: &str) -> Vec<String> {
    let (mut out, mut current) = (vec![], String::new());
    for word in line.split(' ') {
        if !current.is_empty() && current.chars().count() + word.chars().count() + 1 > WRAP_CHARS {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    out.push(current);
    out
}

fn page_stream(slide: &Value) -> Vec<u8> {
    let (title, body) = plain(slide);
    let mut out = Vec::new();
    let mut y = PAGE_HEIGHT_PT - PAGE_MARGIN_PT - TITLE_SIZE_PT;
    let put = |text: &str, font: &str, size: u32, y: u32, out: &mut Vec<u8>| {
        out.extend_from_slice(format!("BT /{font} {size} Tf {PAGE_MARGIN_PT} {y} Td (").as_bytes());
        out.extend(pdf_text(text));
        out.extend_from_slice(b") Tj ET\n");
    };
    if !title.is_empty() {
        put(&title, "F2", TITLE_SIZE_PT, y, &mut out);
        y = y.saturating_sub(TITLE_SIZE_PT + 2 * LINE_GAP_PT);
    }
    for line in body.iter().flat_map(|l| wrapped(l)) {
        if y < PAGE_MARGIN_PT {
            break;
        }
        put(&line, "F1", BODY_SIZE_PT, y, &mut out);
        y = y.saturating_sub(BODY_SIZE_PT + LINE_GAP_PT);
    }
    out
}

pub fn pdf(deck: &Value) -> Vec<u8> {
    let slides = slides_of(deck);
    // Objects: 1 catalog, 2 pages, 3 and 4 fonts, then a page and its stream each.
    let mut objects: Vec<Vec<u8>> = vec![];
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: String = (0..slides.len()).map(|i| format!("{} 0 R ", 5 + 2 * i)).collect();
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", slides.len()).into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    for (i, s) in slides.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH_PT} {PAGE_HEIGHT_PT}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                6 + 2 * i
            )
            .into_bytes(),
        );
        let stream = page_stream(s);
        let mut o = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        o.extend(stream);
        o.extend_from_slice(b"\nendstream");
        objects.push(o);
    }
    crate::artifact::pdf::assemble(&objects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn deck() -> Value {
        json!({ "type": "deck", "title": "Q3", "slides": [
            { "layout": "title", "title": "Q3 & beyond", "subtitle": "Results" },
            { "layout": "bullets", "title": "Wins", "items": ["One (first)", "Two"] },
        ] })
    }

    #[test]
    fn a_deck_exports_to_a_pptx_with_one_slide_each() {
        let bytes = pptx(&deck());
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"PK\x03\x04"));
        for part in ["[Content_Types].xml", "ppt/presentation.xml", "ppt/slides/slide1.xml", "ppt/slides/slide2.xml"] {
            assert!(text.contains(part), "{part}");
        }
        assert!(text.contains("Q3 &amp; beyond"), "not escaped");
        assert!(!text.contains("slide3.xml"));
    }

    #[test]
    fn a_deck_exports_to_a_pdf_with_one_page_each() {
        let bytes = pdf(&deck());
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Count 2"));
        assert!(text.contains("One \\(first\\)"), "not escaped");
        assert!(text.ends_with("%%EOF\n"));
    }
}
