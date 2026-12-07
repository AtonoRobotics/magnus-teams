use super::{read, Block, Run, Word};
use crate::artifact::ooxml::docx;
use crate::artifact::ooxml::markup::{tests::PLAN, word_of};

/// A Word file reads back as the document it was written from: every
/// heading, list, quote, code block, table, rule and chart, with its marks.
#[test]
fn a_word_file_reads_back_as_what_was_written() {
    let w = word_of(&format!("{PLAN}\n\nWith <u>under</u>, ~~struck~~ and *leaning* words.\n\n```magnus-ui\nbar_chart title=\"Loads\" labels=North,South values=10,20\n```\n"));
    let back = read(&docx("Plan", &w)).expect("not read");
    // A table's first row is written bold, as a heading row.
    let mut expected = w.clone();
    for b in &mut expected.blocks {
        if let Block::Table { rows } = b {
            rows[0].iter_mut().flatten().for_each(|r| r.bold = true);
        }
    }
    assert_eq!(back, expected);
    assert!(back.blocks.iter().any(|b| matches!(b, Block::Chart { part } if part.contains("<c:barChart>"))), "the chart is kept");
}

/// Written from what was read, the file reads the same again: editing never
/// loses what it does not touch.
#[test]
fn a_word_file_written_again_is_the_same() {
    let w = read(&docx("Plan", &word_of(PLAN))).unwrap();
    assert_eq!(read(&docx("Plan", &w)).unwrap(), w);
}

/// A file Word itself wrote: its own toggles, a bullet list numbered by its
/// numbering part, and runs split where they look the same.
#[test]
fn a_file_from_word_reads_too() {
    let doc = r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body><w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>Notes</w:t></w:r></w:p><w:p><w:r><w:rPr><w:b w:val="1"/></w:rPr><w:t xml:space="preserve">Bold </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>still</w:t></w:r><w:r><w:rPr><w:b w:val="0"/></w:rPr><w:t xml:space="preserve"> plain</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:t>first</w:t></w:r></w:p></w:body></w:document>"#;
    let numbering = r#"<?xml version="1.0"?><w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="3"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="7"><w:abstractNumId w:val="3"/></w:num></w:numbering>"#;
    let bytes = crate::artifact::ooxml::zip(&[("word/document.xml".into(), doc.into()), ("word/numbering.xml".into(), numbering.into())]);
    let w = read(&bytes).unwrap();
    let run = |t: &str, bold: bool| Run { text: t.into(), bold, ..Run::default() };
    assert_eq!(
        w,
        Word {
            blocks: vec![
                Block::Heading { level: 1, runs: vec![run("Notes", false)] },
                Block::Para { runs: vec![run("Bold still", true), run(" plain", false)] },
                Block::Item { ordered: true, level: 0, runs: vec![run("first", false)] },
            ]
        }
    );
}

#[test]
fn what_is_not_a_word_file_reads_as_nothing() {
    assert_eq!(read(b"not a zip"), None);
}
