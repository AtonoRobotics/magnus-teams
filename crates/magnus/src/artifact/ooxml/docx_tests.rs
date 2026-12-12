use super::docx;
use crate::artifact::ooxml::markup::word_of;
use crate::artifact::ooxml::tests::unzip;

const PLAN: &str = "# Logistics pilot\n\nA plan for **two weeks** with _Jillian_, see [the board](https://example.com/b?x=1&y=2).\n\n## Steps\n\n1. Book trucks\n2. Call the depot\n   - morning slot\n\n- Fuel\n- Drivers\n\n> [!TIP]\n> Start small.\n\n| Week | Goal |\n|---|---|\n| 1 | Routes <ready> |\n\n---\n\n```\nlet x = 1;\n```\n\n```magnus-ui\ntable columns=Name,Score\n  row Ada,3\n```\n";

/// The file is a Word document every reader opens: the parts Word needs,
/// each listed in the content types, well-formed, with styles, numbering
/// and a link relationship, and the text escaped.
#[test]
fn an_artifact_becomes_a_word_document() {
    let parts = unzip(&docx("Logistics pilot", &word_of(PLAN)));
    for name in ["[Content_Types].xml", "_rels/.rels", "word/document.xml", "word/_rels/document.xml.rels", "word/styles.xml", "word/numbering.xml", "docProps/core.xml"] {
        assert!(parts.contains_key(name), "{name} is missing");
    }
    for (name, body) in &parts {
        assert!(body.starts_with("<?xml"), "{name}");
        assert_eq!(body.matches('<').count(), body.matches('>').count(), "{name} is not well-formed");
    }
    let doc = &parts["word/document.xml"];
    assert!(doc.contains(r#"<w:pStyle w:val="Heading1"/>"#) && doc.contains("Logistics pilot"));
    assert!(doc.contains("<w:b/>") && doc.contains("two weeks"));
    assert!(doc.contains("<w:numId w:val=\"2\"/>"), "the numbered list has its own numbering");
    assert!(doc.contains("<w:tbl>") && doc.contains("Routes &lt;ready&gt;"), "{doc}");
    assert!(doc.contains("Ada") && doc.contains("Score"), "the magnus-ui table is a table too");
    assert!(doc.contains(r#"<w:hyperlink r:id="rId3">"#));
    assert!(parts["word/_rels/document.xml.rels"].contains(r#"Target="https://example.com/b?x=1&amp;y=2" TargetMode="External""#));
    assert!(parts["word/numbering.xml"].contains(r#"<w:num w:numId="2">"#));
    assert!(parts["docProps/core.xml"].contains("<dc:title>Logistics pilot</dc:title>"));
    assert!(parts["[Content_Types].xml"].contains("wordprocessingml.document.main+xml"));
}

/// A magnus-ui chart is a native Word chart: a chart part, related from the
/// document, listed in the content types, and drawn inline where it stood.
#[test]
fn a_chart_is_a_native_word_chart() {
    let text = "Before.\n\n```magnus-ui\nbar_chart title=\"Loads\" labels=North,South values=10,20\n```\n\nAfter.\n";
    let parts = unzip(&docx("Loads", &word_of(text)));
    let chart = parts.get("word/charts/chart1.xml").expect("no chart part");
    assert!(chart.contains("<c:barChart>") && chart.contains("<c:v>South</c:v>") && chart.contains("<c:v>20</c:v>"), "{chart}");
    assert!(parts["word/_rels/document.xml.rels"]
        .contains(r#"Id="rIdChart1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart1.xml""#));
    assert!(parts["[Content_Types].xml"].contains(r#"PartName="/word/charts/chart1.xml""#));
    let doc = &parts["word/document.xml"];
    let (before, chart_at, after) = (doc.find("Before.").unwrap(), doc.find(r#"r:id="rIdChart1""#).expect("the chart is not drawn"), doc.find("After.").unwrap());
    assert!(before < chart_at && chart_at < after, "the chart moved");
    assert!(!doc.contains(">North<"), "the chart's labels are not also written out as lines");
}

/// Underline and strikethrough are Word's own marks.
#[test]
fn underline_and_strike_are_words_own() {
    let parts = unzip(&docx("Marks", &word_of("<u>under</u> and ~~struck~~")));
    let doc = &parts["word/document.xml"];
    assert!(doc.contains(r#"<w:u w:val="single"/></w:rPr><w:t xml:space="preserve">under</w:t>"#), "{doc}");
    assert!(doc.contains(r#"<w:strike/></w:rPr><w:t xml:space="preserve">struck</w:t>"#), "{doc}");
}

#[test]
fn disallowed_link_schemes_and_illegal_xml_chars_are_stripped() {
    assert_eq!(super::super::xml("a\x00\x07\x08\x0b\x0c\x1f\u{FFFE}\u{FFFF}\t\n\r b"), "a\t\n\r b");

    let parts = unzip(&docx("Clean\x00\x07", &word_of("[evil](javascript:alert(1)) and [ok](https://example.com) and [mail](mailto:a@b.c) txt\x00\x07")));
    let doc = &parts["word/document.xml"];
    assert!(!doc.contains("javascript:"), "{doc}");
    assert!(!doc.contains('\0') && !doc.contains('\x07'));
    let rels = &parts["word/_rels/document.xml.rels"];
    assert!(rels.contains("https://example.com"), "{rels}");
    assert!(rels.contains("mailto:a@b.c"), "{rels}");
    assert!(!rels.contains("javascript:"), "{rels}");
}

/// A designed document (decisions/2026-12-11-designed-documents.md): a
/// cover, contents, callouts, figures, a striped table and a page break are
/// Word's own styles, fields and tables; the page is numbered and headed;
/// and the file reads back as the document it was, design and all.
#[test]
fn a_designed_document_is_words_own_and_reads_back() {
    use crate::artifact::ooxml::word::{self, Block, Run, Stat, Theme, Tone, Word};
    use crate::artifact::ooxml::word_theme::Design;
    let r = |t: &str| vec![Run { text: t.into(), ..Run::default() }];
    let head = |t: &str| vec![Run { text: t.into(), bold: true, ..Run::default() }];
    let doc = Word {
        theme: Some(Theme { design: Some(Design::Modern), accent: Some("#0F766E".into()), footer: Some("Acme Freight".into()), ..Theme::default() }),
        blocks: vec![
            Block::Title { title: "Trucking pilot".into(), subtitle: Some("Plan and budget".into()), meta: Some("Prepared for Jillian · December 2026".into()), cover: true },
            Block::Toc,
            Block::heading(1, r("Why now")),
            Block::Callout { tone: Tone::Warning, title: Some("Decision needed".into()), runs: r("Approve the budget by Friday.") },
            Block::Stats { stats: vec![Stat { value: "$1,325".into(), label: "Budget".into() }, Stat { value: "2 weeks".into(), label: "Pilot".into() }] },
            Block::heading(2, r("Costs")),
            Block::table(vec![vec![head("Item"), head("Cost")], vec![r("Dispatch"), r("$450")], vec![r("Support"), r("$800")]]),
            Block::PageBreak,
            Block::Callout { tone: Tone::Note, title: None, runs: r("Figures are illustrative.") },
        ],
    };
    let file = docx("Trucking pilot", &doc);
    let parts = unzip(&file);
    let body = &parts["word/document.xml"];
    for want in [
        r#"<w:pStyle w:val="Title"/><w:spacing w:before="2880"/>"#,
        r#"<w:pStyle w:val="Subtitle"/>"#,
        r#"<w:br w:type="page"/>"#,
        r#"<w:docPartGallery w:val="Table of Contents"/>"#,
        r#"<w:hyperlink w:anchor="_Toc0" w:history="1">"#,
        r#"<w:bookmarkStart w:id="0" w:name="_Toc0"/>"#,
        r#"<w:pStyle w:val="CalloutWarningTitle"/>"#,
        r#"<w:tblStyle w:val="MagnusStats"/>"#,
        r#"<w:tblStyle w:val="MagnusTable"/>"#,
        r#"<w:shd w:val="clear" w:color="auto" w:fill="0F766E"/>"#,
        r#"<w:jc w:val="right"/></w:pPr><w:r><w:rPr></w:rPr><w:t xml:space="preserve">$450"#,
        r#"<w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val="FFFFFF"/></w:rPr><w:t xml:space="preserve">Cost"#,
        r#"<w:headerReference w:type="default" r:id="rIdHeader"/>"#,
        "<w:titlePg/>",
    ] {
        assert!(body.contains(want), "{want} is not in the document: {body}");
    }
    let styles = &parts["word/styles.xml"];
    assert!(styles.contains(r#"w:styleId="Heading1""#) && styles.contains(r#"<w:color w:val="0F766E"/>"#), "headings are in the accent");
    assert!(styles.contains(r#"w:styleId="CalloutWarning""#) && styles.contains("FFF8E6"), "a warning's box");
    assert!(parts["word/footer1.xml"].contains("Acme Freight") && parts["word/footer1.xml"].contains(r#"w:instr=" NUMPAGES ""#));
    assert!(parts["word/header1.xml"].contains("Trucking pilot"));
    assert!(parts["docProps/custom.xml"].contains("MagnusTheme"));
    for (name, b) in &parts {
        assert_eq!(b.matches('<').count(), b.matches('>').count(), "{name} is not well-formed");
    }
    assert_eq!(word::read(&file), Some(doc), "it reads back as it was");
}
