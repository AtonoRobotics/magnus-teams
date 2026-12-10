use super::*;

fn run(text: &str) -> Run {
    Run { text: text.into(), ..Run::default() }
}

fn doc() -> Word {
    Word {
        blocks: vec![
            Block::Heading { level: 1, runs: vec![run("Route sheet (day 1)")] },
            Block::Para { runs: vec![run("Pick up at "), Run { text: "Reno".into(), bold: true, ..Run::default() }, run(" by 7:00.")] },
            Block::Item { ordered: true, level: 0, runs: vec![run("Load")] },
            Block::Item { ordered: true, level: 0, runs: vec![run("Drive")] },
            Block::Table { rows: vec![vec![vec![run("Stop")], vec![run("Window")]], vec![vec![run("Sparks")], vec![run("8–9")]]] },
            Block::Rule,
        ],
    }
}

/// A PDF Magnus writes is a PDF of the document's words, set in their
/// faces, and keeps the document, so it reads back as that.
#[test]
fn a_document_is_written_as_a_pdf_and_reads_back() {
    let file = write("Route sheet", &doc());
    let text = String::from_utf8_lossy(&file);
    assert!(text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n"));
    assert!(text.contains("/F2 22.0 Tf") && text.contains("(Route) Tj") && text.contains("\\(day) Tj"), "a heading is set large and bold, its text escaped");
    assert!(text.contains("/F2 11.0 Tf") && text.contains("(Reno) Tj"), "a bold word is bold");
    assert!(text.contains("(1.) Tj") && text.contains("(2.) Tj"), "numbered items count");
    assert!(text.contains("/Title (Route sheet)"));
    assert_eq!(read(&file), Some(doc()));
    assert_eq!(read(b"%PDF-1.4 not ours"), None);
}

/// A long document runs onto more pages.
#[test]
fn a_long_document_runs_onto_more_pages() {
    let long = Word { blocks: (0..120).map(|i| Block::Para { runs: vec![run(&format!("Line {i} of the route notes."))] }).collect() };
    let text = String::from_utf8_lossy(&write("Notes", &long)).into_owned();
    let count: usize = text.split("/Count ").nth(1).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
    assert!(count >= 3, "{count} pages");
}

/// A bold letter inside a word stays in the word.
#[test]
fn a_run_that_starts_mid_word_stays_in_it() {
    let ws = words(&[run("pre"), Run { text: "fix".into(), bold: true, ..Run::default() }, run(" and more")], false, false);
    assert_eq!(ws.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["pre", "\u{0}fix", "and", "more"]);
}

#[test]
fn extreme_list_level_newline_escaping_and_trailing_doc_mark_hold() {
    let deep = Word { blocks: vec![Block::Item { ordered: true, level: 255, runs: vec![run("deep")] }] };
    assert!(!pages(&deep).is_empty());

    let escaped = pdf_text("first\nsecond\rthird");
    assert!(!escaped.contains(&b'\n') && !escaped.contains(&b'\r'), "{escaped:?}");

    let real = Word { blocks: vec![Block::Heading { level: 1, runs: vec![run("Real")] }] };
    let mut bytes = b"%PDF-1.4\n% /Type /MagnusDoc /Length 999999\nstream\n".to_vec();
    bytes.extend_from_slice(&write("Real", &real));
    let got = read(&bytes).expect("trailing real marker reads");
    assert_eq!(got, real);
}
