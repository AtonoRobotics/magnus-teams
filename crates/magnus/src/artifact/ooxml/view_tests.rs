use super::{attr, bits, column, view, Bit, Zip, MAX_ZIP_ENTRIES};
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

fn raw_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let nb = name.as_bytes();
        let nlen = (nb.len() as u16).to_le_bytes();
        let size = (data.len() as u32).to_le_bytes();
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size);
        out.extend_from_slice(&size);
        out.extend_from_slice(&nlen);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(data);

        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&[0; 4]);
        cd.extend_from_slice(&[0; 4]);
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&size);
        cd.extend_from_slice(&size);
        cd.extend_from_slice(&nlen);
        cd.extend_from_slice(&[0; 6]);
        cd.extend_from_slice(&[0; 6]);
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_len = cd.len() as u32;
    let count = (entries.len() as u16).to_le_bytes();
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&count);
    out.extend_from_slice(&count);
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn zip_open_rejects_aliased_offsets_and_excess_entries() {
    let mut aliased = raw_stored_zip(&[("a.xml", b"<a>1</a>"), ("b.xml", b"<b>2</b>")]);
    // Corrupt the second central-directory header's local offset (bytes 42..46) to match the first (0).
    let second_cd = aliased.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    aliased[second_cd + 42..second_cd + 46].copy_from_slice(&0u32.to_le_bytes());
    assert!(Zip::open(&aliased).is_none());

    let names: Vec<String> = (0..=MAX_ZIP_ENTRIES).map(|i| format!("f{i}.txt")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), b"x".as_slice())).collect();
    let too_many = raw_stored_zip(&entries);
    assert!(Zip::open(&too_many).is_none());
}

#[test]
fn zip_text_rejects_cumulative_unpacked_overflow() {
    let chunk = vec![b'a'; 17 * 1024 * 1024];
    let bytes = raw_stored_zip(&[("p1.xml", &chunk), ("p2.xml", &chunk), ("p3.xml", &chunk), ("p4.xml", &chunk)]);
    let zip = Zip::open(&bytes).expect("zip within entry count opens");
    assert!(zip.text("p1.xml").is_some());
    assert!(zip.text("p2.xml").is_some());
    assert!(zip.text("p3.xml").is_some());
    assert!(zip.text("p4.xml").is_none());
}

#[test]
fn xml_parser_handles_comments_self_closing_tags_and_attr_boundaries() {
    assert_eq!(attr(r#"customFormat="1" t="s""#, "t"), Some("s"));
    assert_eq!(attr("x='single'", "x"), Some("single"));
    let parsed: Vec<Bit<'_>> = bits(r#"<w:t/><f t="shared" si="0"/><!-- > --><w:t>ok</w:t>"#).collect();
    assert!(matches!(parsed.as_slice(), [Bit::Open("w:t", "", true), Bit::Open("f", _, true), Bit::Open("w:t", "", false), Bit::Text("ok"), Bit::Close("w:t")]));
}

#[test]
fn sheet_limits_column_saturation_and_docx_unmatched_cells_hold() {
    let _ = column("ZZZZZZZZZZZZZZZZ");

    let big_col_sheet = raw_stored_zip(&[
        ("xl/workbook.xml", br#"<workbook><sheets><sheet name="S" sheetId="1"/></sheets></workbook>"#),
        ("xl/worksheets/sheet1.xml", br#"<worksheet><sheetData><row r="1"><c r="ZZZZZZ1"><v>1</v></c></row></sheetData></worksheet>"#),
    ]);
    assert!(view("wide.xlsx", &big_col_sheet).is_some());

    let mut rows_xml = String::from("<worksheet><sheetData>");
    for r in 1..=(super::super::sheet::MAX_SHEET_ROWS + 5) {
        rows_xml.push_str(&format!(r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>r{r}</t></is></c></row>"#));
    }
    rows_xml.push_str("</sheetData></worksheet>");
    let tall_sheet =
        raw_stored_zip(&[("xl/workbook.xml", br#"<workbook><sheets><sheet name="S" sheetId="1"/></sheets></workbook>"#), ("xl/worksheets/sheet1.xml", rows_xml.as_bytes())]);
    let wb = super::super::sheet::read(&tall_sheet).expect("sheet reads");
    assert_eq!(wb.sheets[0].rows.len(), super::super::sheet::MAX_SHEET_ROWS);
    let expected_last = format!("r{}", super::super::sheet::MAX_SHEET_ROWS);
    assert_eq!(wb.sheets[0].rows.last().and_then(|r| r.first()).map(String::as_str), Some(expected_last.as_str()));

    let odd_docx = raw_stored_zip(&[("word/document.xml", br#"<w:document><w:body></w:tc><w:p><w:r><w:t>safe</w:t></w:r></w:p></w:body></w:document>"#)]);
    let shown = view("w.docx", &odd_docx).expect("docx renders");
    assert!(shown.contains("safe"), "{shown}");
}
