use super::*;

fn run(text: &str) -> Run {
    Run { text: text.into(), ..Run::default() }
}

fn doc() -> Word {
    Word {
        blocks: vec![
            Block::heading(1, vec![run("Route sheet (day 1)")]),
            Block::para(vec![run("Pick up at "), Run { text: "Reno".into(), bold: true, ..Run::default() }, run(" by 7:00.")]),
            Block::Item { ordered: true, level: 0, runs: vec![run("Load")] },
            Block::Item { ordered: true, level: 0, runs: vec![run("Drive")] },
            Block::table(vec![vec![vec![run("Stop")], vec![run("Window")]], vec![vec![run("Sparks")], vec![run("8–9")]]]),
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
    let long = Word { blocks: (0..120).map(|i| Block::para(vec![run(&format!("Line {i} of the route notes."))])).collect() };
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

/// A polished document's PDF draws its colours, shading and picture, and
/// reads back as the document.
#[test]
fn a_pdf_draws_colours_shading_and_pictures() {
    let w = crate::artifact::ooxml::word::tests::polished();
    let pdf = write("Retreat", &w);
    assert_eq!(read(&pdf), Some(w));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/XObject << /Im1 ") && text.contains("/Subtype /Image /Width 40 /Height 20 /ColorSpace /DeviceRGB"), "the picture is an image");
    assert!(text.contains("/SMask "), "its transparency is kept");
    assert!(text.contains("/Im1 Do"), "the picture is drawn");
    assert!(text.contains("0.122 0.306 0.475 rg"), "the heading's colour is drawn");
    assert!(text.contains("0.918 0.949 0.984 rg"), "the shaded paragraph's colour is drawn");
}
