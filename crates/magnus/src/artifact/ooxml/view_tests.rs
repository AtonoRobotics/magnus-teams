use super::view;
use crate::artifact::ooxml::{docx, xlsx};
use std::io::Write;

#[test]
fn a_word_document_opens_as_its_headings_lists_and_tables() {
    let file = docx(
        "Pilot",
        &crate::artifact::ooxml::markup::word_of("# Logistics pilot\n\nTwo weeks with **Jillian** & <crew>.\n\n- Fuel\n- Drivers\n\n| Week | Goal |\n|---|---|\n| 1 | Routes |\n"),
    );
    let html = view("pilot.docx", &file).unwrap();
    assert!(html.contains("Logistics pilot</h"), "{html}");
    assert!(html.contains("Two weeks with Jillian &amp; &lt;crew&gt;."), "the words are kept and escaped: {html}");
    assert!(html.contains("<li>Fuel</li><li>Drivers</li>"), "{html}");
    assert!(html.contains("<td><div>Week</div></td>") && html.contains("<div>Routes</div>"), "{html}");
}

#[test]
fn a_workbook_opens_as_a_table_per_sheet() {
    let file = xlsx("Loads", &[vec!["Week".into(), "Loads".into()], vec!["1".into(), "12".into()]]);
    let html = view("loads.xlsx", &file).unwrap();
    assert!(html.contains("<td>Week</td><td>Loads</td>"), "{html}");
    assert!(html.contains("<td>1</td><td>12</td>"), "{html}");
}

#[test]
fn a_deck_opens_as_its_slides() {
    let deck = serde_json::json!({ "type": "deck", "title": "Q3", "slides": [
        { "layout": "title", "title": "Q3 & beyond", "subtitle": "Results" },
        { "layout": "bullets", "title": "Wins", "items": ["One", "Two"] },
    ] });
    let html = view("q3.pptx", &crate::ui::deck::pptx(&deck)).unwrap();
    assert!(html.contains("<h2>Q3 &amp; beyond</h2><p>Results</p>"), "{html}");
    assert!(html.contains("<h2>Wins</h2><p>\u{2022} One</p><p>\u{2022} Two</p>"), "{html}");
}

/// Word itself compresses its parts; a zip of one deflated part.
fn deflated(name: &str, body: &str) -> Vec<u8> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(body.as_bytes()).unwrap();
    let data = enc.finish().unwrap();
    let crc = crc32fast::hash(body.as_bytes());
    let mut out = Vec::new();
    let head = |sig: &[u8], to: &mut Vec<u8>| {
        to.extend_from_slice(sig);
        to.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0]);
        for v in [crc, data.len() as u32, body.len() as u32] {
            to.extend_from_slice(&v.to_le_bytes());
        }
        to.extend_from_slice(&(name.len() as u16).to_le_bytes());
        to.extend_from_slice(&[0, 0]);
    };
    head(&[0x50, 0x4b, 3, 4], &mut out);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&data);
    let central = out.len();
    out.extend_from_slice(&[0x50, 0x4b, 1, 2, 20, 0]);
    head(&[], &mut out);
    out.extend_from_slice(&[0; 14]);
    out.extend_from_slice(name.as_bytes());
    let size = out.len() - central;
    out.extend_from_slice(&[0x50, 0x4b, 5, 6, 0, 0, 0, 0, 1, 0, 1, 0]);
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&(central as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[test]
fn a_compressed_word_document_opens_too() {
    let xml = r#"<w:document><w:body><w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Plan</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Ship </w:t></w:r><w:r><w:t>it&amp;go</w:t></w:r></w:p></w:body></w:document>"#;
    let html = view("plan.docx", &deflated("word/document.xml", xml)).unwrap();
    assert_eq!(html, "<h2>Plan</h2><p>Ship it&amp;go</p>");
}

#[test]
fn other_files_and_broken_ones_are_not_drawn() {
    assert!(view("notes.txt", b"hello").is_none());
    assert!(view("broken.docx", b"PK not really").is_none());
}
