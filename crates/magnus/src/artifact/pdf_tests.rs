use super::*;
use crate::artifact::ooxml::word::Stat;
use crate::artifact::ooxml::word_theme::{Design, PageSize, TableStyle, Theme, Tone};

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
        theme: None,
    }
}

/// A PDF Magnus writes is a PDF of the document's words, set in their
/// faces, and keeps the document, so it reads back as that.
#[test]
fn a_document_is_written_as_a_pdf_and_reads_back() {
    let file = write("Route sheet", &doc());
    let text = String::from_utf8_lossy(&file);
    assert!(text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n"));
    assert!(text.contains("/F2 20.0 Tf") && text.contains("(Route) Tj") && text.contains("\\(day) Tj"), "a heading is set large and bold, its text escaped");
    assert!(text.contains("/F2 11.0 Tf") && text.contains("(Reno) Tj"), "a bold word is bold");
    assert!(text.contains("(1.) Tj") && text.contains("(2.) Tj"), "numbered items count");
    assert!(text.contains("/Title (Route sheet)"));
    assert_eq!(read(&file), Some(doc()));
    assert_eq!(read(b"%PDF-1.4 not ours"), None);
}

/// A long document runs onto more pages.
#[test]
fn a_long_document_runs_onto_more_pages() {
    let long = Word { blocks: (0..120).map(|i| Block::para(vec![run(&format!("Line {i} of the route notes."))])).collect(), theme: None };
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
    let deep = Word { blocks: vec![Block::Item { ordered: true, level: 255, runs: vec![run("deep")] }], theme: None };
    let look = Theme::default().look("Deep");
    assert!(!pages(&deep, &look).0.is_empty());

    let escaped = pdf_text("first\nsecond\rthird");
    assert!(!escaped.contains(&b'\n') && !escaped.contains(&b'\r'), "{escaped:?}");

    let real = Word { blocks: vec![Block::heading(1, vec![run("Real")])], theme: None };
    let mut bytes = b"%PDF-1.4\n% /Type /MagnusDoc /Length 999999\nstream\n".to_vec();
    bytes.extend_from_slice(&write("Real", &real));
    let got = read(&bytes).expect("trailing real marker reads");
    assert_eq!(got, real);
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

/// How many pages a PDF has.
fn page_count(text: &str) -> usize {
    text.split("/Count ").nth(1).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// A designed document: a cover, contents, a callout, stats, a page break
/// and a striped table, in a Bold design with a footer.
fn designed() -> Word {
    let cell = |t: &str| vec![run(t)];
    Word {
        blocks: vec![
            Block::Title { title: "Field Report".into(), subtitle: Some("Spring routes".into()), meta: Some("Operations, May".into()), cover: true },
            Block::Toc,
            Block::heading(1, vec![run("Summary")]),
            Block::Callout { tone: Tone::Warning, title: Some("Watch".into()), runs: vec![run("Two stops moved.")] },
            Block::Stats { stats: vec![Stat { value: "42".into(), label: "Stops".into() }, Stat { value: "$1,200".into(), label: "Fuel".into() }] },
            Block::PageBreak,
            Block::heading(2, vec![run("Stops")]),
            Block::Table {
                rows: vec![vec![cell("Stop"), cell("Miles")], vec![cell("Reno"), cell("12")], vec![cell("Sparks"), cell("1,400")], vec![cell("Carson"), cell("30")]],
                header: None,
                style: None,
            },
        ],
        theme: Some(Theme { design: Some(Design::Bold), accent: Some("#0F766E".into()), footer: Some("Magnus Freight".into()), ..Theme::default() }),
    }
}

/// A designed document's PDF draws its design as the Word file does: the
/// cover on a page of its own, the contents with the pages its headings
/// land on, the callout's tone, the stat cards, the table's heading row on
/// the accent and its banded rows, and "Page N of M" on every page but the
/// cover; and it reads back as the document, its design included.
#[test]
fn a_designed_document_is_drawn_in_its_design() {
    let w = designed();
    let pdf = write("Field Report", &w);
    assert_eq!(read(&pdf), Some(w.clone()), "it reads back, its theme too");
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert_eq!(page_count(&text), 3, "the cover, then contents to the break, then the table");
    let look = w.theme.clone().unwrap_or_default().look("Field Report");
    let (r, g, b) = rgb_of(&look.accent);
    let accent_fill = format!("{r:.3} {g:.3} {b:.3} rg");
    assert!(text.contains(&format!("{accent_fill} {MARGIN_PT:.1} ")), "the title band and the table's heading row are on the accent");
    let (r, g, b) = rgb_of(&look.band);
    assert!(text.contains(&format!("{r:.3} {g:.3} {b:.3} rg")), "the striped table's rows are banded");
    let (r, g, b) = rgb_of("FFF8E6");
    assert!(text.contains(&format!("{r:.3} {g:.3} {b:.3} rg")), "the warning callout is on its ground");
    let (r, g, b) = rgb_of(&look.card);
    assert!(text.contains(&format!("{r:.3} {g:.3} {b:.3} rg")), "the stats are on cards");
    assert!(text.contains("/F2 24.0 Tf") && text.contains("(STOPS) Tj"), "a stat's figure is big, its label in capitals");
    assert!(text.contains("(Contents) Tj") && text.contains("(Summary) Tj"), "the contents lists the headings");
    assert!(text.contains("(2) Tj") && text.contains("(3) Tj") && text.contains("[0 2.5] 0 d"), "with the pages they land on, after dots");
    assert!(text.contains("(Page) Tj") && text.contains("(2) Tj") && text.contains("(of) Tj") && text.contains("(Freight) Tj"), "the footer is drawn");
    assert_eq!(text.matches("(Page) Tj").count(), 2, "every page but the cover is numbered");
    assert_eq!(text.matches("(Report) Tj").count(), 1 + 2, "the title, and the header on the pages after the first");
    assert!(!text.contains("(SPRING) Tj") && text.contains("(Spring) Tj") && text.contains("(OPERATIONS,) Tj"), "the subtitle as written, the meta in capitals");
}

/// A classic document is set in a serif on its own page size, turned.
#[test]
fn a_classic_document_is_set_in_a_serif_on_its_page() {
    let w = Word {
        blocks: vec![Block::para(vec![run("Dear reader.")])],
        theme: Some(Theme { design: Some(Design::Classic), page: Some(PageSize::A4), landscape: true, ..Theme::default() }),
    };
    let text = String::from_utf8_lossy(&write("Letter", &w)).into_owned();
    assert!(text.contains("/BaseFont /Times-Roman") && !text.contains("/BaseFont /Helvetica"), "set in Times");
    assert!(text.contains("/MediaBox [0 0 841.9 595.3]"), "an A4 page on its side");
    assert!(text.contains("/F1 11.5 Tf"), "at the classic body size");
    assert!(!text.contains("(Letter) Tj"), "a one-page document has no header");
}

/// A grid table rules every cell; figures are set right.
#[test]
fn a_grid_table_rules_its_cells_and_sets_figures_right() {
    let cell = |t: &str| vec![run(t)];
    let w = Word {
        blocks: vec![Block::Table { rows: vec![vec![cell("Item"), cell("Cost")], vec![cell("Tyres"), cell("$400")]], header: None, style: Some(TableStyle::Grid) }],
        theme: None,
    };
    let text = String::from_utf8_lossy(&write("Costs", &w)).into_owned();
    assert_eq!(text.matches(" re S Q").count(), 4, "each cell is ruled");
    let x = |word: &str| -> f32 {
        let at = text.find(&format!("({word}) Tj")).unwrap();
        let before = &text[..at];
        let td = before.rfind(" Td").unwrap();
        let line = &before[..td];
        line.rsplit(' ').nth(1).unwrap().parse().unwrap()
    };
    assert!(x("$400") > x("Tyres") + 200.0, "the figure sits at the right of its cell");
}
