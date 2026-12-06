use super::{blocks, docx, runs, Block, Run};
use crate::artifact::ooxml::tests::unzip;

const PLAN: &str = "# Logistics pilot\n\nA plan for **two weeks** with _Jillian_, see [the board](https://example.com/b?x=1&y=2).\n\n## Steps\n\n1. Book trucks\n2. Call the depot\n   - morning slot\n\n- Fuel\n- Drivers\n\n> [!TIP]\n> Start small.\n\n| Week | Goal |\n|---|---|\n| 1 | Routes <ready> |\n\n---\n\n```\nlet x = 1;\n```\n\n```magnus-ui\ntable columns=Name,Score\n  row Ada,3\n```\n";

#[test]
fn markdown_reads_as_blocks() {
    let b = blocks(PLAN);
    assert_eq!(b[0], Block::Heading(1, "Logistics pilot".into()));
    assert!(matches!(&b[1], Block::Para(p) if p.contains("two weeks")));
    assert_eq!(b[3], Block::Item { ordered: true, level: 0, text: "Book trucks".into() });
    assert_eq!(b[5], Block::Item { ordered: false, level: 1, text: "morning slot".into() });
    assert!(b.contains(&Block::Quote("Start small.".into())), "the callout's marker is not words: {b:?}");
    assert!(b.contains(&Block::Table(vec![vec!["Week".into(), "Goal".into()], vec!["1".into(), "Routes <ready>".into()]])), "{b:?}");
    assert!(b.contains(&Block::Rule) && b.contains(&Block::Code(vec!["let x = 1;".into()])), "{b:?}");
    assert!(matches!(b.last(), Some(Block::Ui(s)) if s.starts_with("table")), "{b:?}");
}

#[test]
fn inline_marks_become_runs() {
    let r = runs("a **b** *c* `d` [e](https://x.org) snake_case_word");
    let bold: Vec<&str> = r.iter().filter(|x| x.bold).map(|x| x.text.as_str()).collect();
    assert_eq!(bold, ["b"]);
    assert!(r.iter().any(|x| x.italic && x.text == "c"));
    assert!(r.iter().any(|x| x.code && x.text == "d"));
    assert!(r.contains(&Run { text: "e".into(), link: Some("https://x.org".into()), ..Run::default() }));
    assert!(r.iter().any(|x| x.text.contains("snake_case_word") && !x.italic), "{r:?}");
}

/// The file is a Word document every reader opens: the parts Word needs,
/// each listed in the content types, well-formed, with styles, numbering
/// and a link relationship, and the text escaped.
#[test]
fn an_artifact_becomes_a_word_document() {
    let parts = unzip(&docx("Logistics pilot", PLAN));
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
    let parts = unzip(&docx("Loads", text));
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
