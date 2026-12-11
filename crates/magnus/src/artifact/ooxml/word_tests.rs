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
        if let Block::Table { rows, .. } = b {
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

/// A file Word itself wrote: its Title style as the document's title, its own toggles, a bullet list numbered by its
/// numbering part, and runs split where they look the same.
#[test]
fn a_file_from_word_reads_too() {
    let doc = r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body><w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>Notes</w:t></w:r></w:p><w:p><w:r><w:rPr><w:b w:val="1"/></w:rPr><w:t xml:space="preserve">Bold </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>still</w:t></w:r><w:r><w:rPr><w:b w:val="0"/></w:rPr><w:t xml:space="preserve"> plain</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:t>first</w:t></w:r></w:p></w:body></w:document>"#;
    let numbering = r#"<?xml version="1.0"?><w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="3"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="7"><w:abstractNumId w:val="3"/></w:num></w:numbering>"#;
    let bytes = crate::artifact::ooxml::zip(&[("word/document.xml".to_string(), doc), ("word/numbering.xml".to_string(), numbering)]);
    let w = read(&bytes).unwrap();
    let run = |t: &str, bold: bool| Run { text: t.into(), bold, ..Run::default() };
    assert_eq!(
        w,
        Word {
            blocks: vec![
                Block::Title { title: "Notes".into(), subtitle: None, meta: None, cover: false },
                Block::para(vec![run("Bold still", true), run(" plain", false)]),
                Block::Item { ordered: true, level: 0, runs: vec![run("first", false)] },
            ],
            theme: None,
        }
    );
}

#[test]
fn what_is_not_a_word_file_reads_as_nothing() {
    assert_eq!(read(b"not a zip"), None);
}

/// A polished document: coloured, sized and highlighted words in a chosen
/// typeface, centred and shaded paragraphs, a coloured heading row and a
/// picture with its caption, all written to Word and read back the same.
pub(crate) fn polished() -> Word {
    use super::Align;
    let picture = crate::artifact::ooxml::media::data_url(&crate::artifact::ooxml::media::tests::png(40, 20)).unwrap();
    let r = |text: &str| Run { text: text.into(), ..Run::default() };
    Word {
        blocks: vec![
            Block::Heading {
                level: 1,
                runs: vec![Run { color: Some("#1F4E79".into()), size: Some(28.0), font: Some("Georgia".into()), ..r("Spring Retreat") }],
                align: Some(Align::Center),
            },
            Block::Para {
                runs: vec![r("Plan: "), Run { highlight: Some("#FFF2CC".into()), bold: true, ..r("book by Friday") }],
                align: Some(Align::Justify),
                fill: Some("#EAF2FB".into()),
            },
            Block::Image { src: picture, width: Some(3.5), align: Some(Align::Center), caption: Some("The lodge from the lake".into()) },
            Block::Table {
                rows: vec![vec![vec![r("Day")], vec![r("Plan")]], vec![vec![r("Fri")], vec![Run { color: Some("#C00000".into()), ..r("Arrive") }]]],
                header: Some("#7F1D1D".into()),
                style: None,
            },
            Block::para(vec![r("After the table.")]),
        ],
        theme: None,
    }
}

#[test]
fn rich_formatting_and_pictures_read_back_as_written() {
    let w = polished();
    assert_eq!(w.problem(), None);
    let file = docx("Retreat", &w);
    let back = read(&file).expect("not read");
    let mut expected = w.clone();
    // A table's first row is written bold, as a heading row.
    if let Block::Table { rows, .. } = &mut expected.blocks[3] {
        rows[0].iter_mut().flatten().for_each(|r| r.bold = true);
    }
    assert_eq!(back, expected);
    let parts = crate::artifact::ooxml::tests::unzip(&file);
    assert!(parts.contains_key("word/media/image1.png"), "the picture is in the file");
    assert!(parts["[Content_Types].xml"].contains(r#"<Default Extension="png" ContentType="image/png"/>"#));
    let doc = &parts["word/document.xml"];
    assert!(doc.contains(r#"<w:rFonts w:ascii="Georgia" w:hAnsi="Georgia" w:cs="Georgia"/><w:color w:val="1F4E79"/><w:sz w:val="56"/>"#), "{doc}");
    assert!(doc.contains(r#"<w:color w:val="FFFFFF"/>"#), "a dark heading row's words are white");
    assert!(doc.contains(r#"<pic:cNvPr id="1" name="image1.png"/>"#) && doc.contains(r#"<wp:extent cx="3200400" cy="1600200"/>"#), "{doc}");
}

#[test]
fn a_bad_colour_or_picture_is_named() {
    let mut w = polished();
    if let Block::Para { fill, .. } = &mut w.blocks[1] {
        *fill = Some("pale blue".into());
    }
    assert!(w.problem().unwrap().contains("pale blue"));
    let mut w = polished();
    if let Block::Image { src, .. } = &mut w.blocks[2] {
        *src = "https://example.com/lodge.png".into();
    }
    assert!(w.problem().unwrap().contains("data URL"));
}
