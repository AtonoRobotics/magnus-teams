use super::{block_markup, markup_of, runs, word_of};
use crate::artifact::ooxml::word::{Block, Run};

pub(crate) const PLAN: &str = "# Logistics pilot\n\nA plan for **two weeks** with _Jillian_, see [the board](https://example.com/b?x=1&y=2).\n\n## Steps\n\n1. Book trucks\n2. Call the depot\n   - morning slot\n\n- Fuel\n- Drivers\n\n> [!TIP]\n> Start small.\n\n| Week | Goal |\n|---|---|\n| 1 | Routes <ready> |\n\n---\n\n```\nlet x = 1;\n```\n\n```magnus-ui\ntable columns=Name,Score\n  row Ada,3\n```\n";

#[test]
fn markdown_reads_as_blocks() {
    let b = word_of(PLAN).blocks;
    let r = |t: &str| vec![Run { text: t.into(), ..Run::default() }];
    assert_eq!(b[0], Block::Heading { level: 1, runs: r("Logistics pilot") });
    assert!(matches!(&b[1], Block::Para { runs } if runs.iter().any(|x| x.bold && x.text == "two weeks")));
    assert_eq!(b[3], Block::Item { ordered: true, level: 0, runs: r("Book trucks") });
    assert_eq!(b[5], Block::Item { ordered: false, level: 1, runs: r("morning slot") });
    assert!(b.contains(&Block::Quote { runs: r("Start small.") }), "the callout's marker is not words: {b:?}");
    assert!(b.contains(&Block::Table { rows: vec![vec![r("Week"), r("Goal")], vec![r("1"), r("Routes <ready>")]] }), "{b:?}");
    assert!(b.contains(&Block::Rule) && b.contains(&Block::Code { lines: vec!["let x = 1;".into()] }), "{b:?}");
    assert!(matches!(b.last(), Some(Block::Table { rows }) if rows[0][0][0].text == "Name"), "the magnus-ui table is a table: {b:?}");
}

#[test]
fn inline_marks_become_runs() {
    let r = runs("a **b** *c* `d` [e](https://x.org) snake_case_word ~~f~~ <u>g</u>");
    let bold: Vec<&str> = r.iter().filter(|x| x.bold).map(|x| x.text.as_str()).collect();
    assert_eq!(bold, ["b"]);
    assert!(r.iter().any(|x| x.italic && x.text == "c"));
    assert!(r.iter().any(|x| x.code && x.text == "d"));
    assert!(r.contains(&Run { text: "e".into(), link: Some("https://x.org".into()), ..Run::default() }));
    assert!(r.iter().any(|x| x.text.contains("snake_case_word") && !x.italic), "{r:?}");
    assert!(r.iter().any(|x| x.strike && x.text == "f") && r.iter().any(|x| x.underline && x.text == "g"), "{r:?}");
}

/// What Magnus reads of a document is what it would write: the markup of
/// each block reads back as the same block, marks and all.
#[test]
fn the_markup_reads_back_as_the_same_document() {
    let w = word_of(&format!("{PLAN}\n\nA *mix* of **bold _and_ more**, ~~gone~~, <u>under</u>, a\\*star and [a **link**](https://x.org/a_b).\n"));
    assert_eq!(word_of(&markup_of(&w)), w, "{}", markup_of(&w));
    for b in &w.blocks {
        assert_eq!(word_of(&block_markup(b)).blocks.first(), Some(b), "{}", block_markup(b));
    }
}
