use super::*;
use crate::artifact::ooxml::sheet::{Line, Look};
use serde_json::json;

fn wb(v: serde_json::Value) -> Workbook {
    serde_json::from_value(v).unwrap()
}

fn shown(w: &Workbook, sheet: usize, r: usize, c: usize) -> String {
    w.sheets[sheet].rows[r][c].reads().to_string()
}

/// The spreadsheet the owner asked for on 2026-12-10, written by the
/// engine: real formulas that keep their results, so Excel, a preview and
/// the app all show the totals, and they read back as formulas to edit.
#[test]
fn formulas_are_kept_with_their_results() {
    let budget = wb(json!({ "sheets": [{ "name": "Budget", "rows": [
        ["Item", "Unit cost", "Quantity", "Total"],
        ["Dispatch onboarding", 450, 1, "=B2*C2"],
        ["Pilot support", 400, 2, "=B3*C3"],
        ["Total", "", "", "=SUM(D2:D3)"],
    ] }] }))
    .laid_out();
    let file = write(&budget);
    let xml = crate::artifact::ooxml::package::Zip::open(&file).and_then(|z| z.text("xl/worksheets/sheet1.xml")).expect("a worksheet");
    assert!(xml.contains("<f>B3*C3</f><v>800</v>"), "a formula's result is in the file: {xml}");
    assert!(xml.contains("<f>SUM(D2:D3)</f><v>1250</v>"), "{xml}");
    let back = read(&file).unwrap();
    let total = &back.sheets[0].rows[3][3];
    assert_eq!((total.v.as_str(), total.shown.as_str(), total.kind), ("=SUM(D2:D3)", "$1,250.00", Kind::Number), "it reads back as the formula and its result");
    assert_eq!(back.sheets[0].rows[1][1].v, "450", "a number reads as typed");
    assert!(back.sheets[0].rows[0][0].style.bold && back.sheets[0].rows[0][0].style.fill.is_some(), "its looks read back");
    assert!(total.style.border.as_ref().is_some_and(|b| b.bottom == Some(Line::Double)));
    assert_eq!(back.sheets[0].freeze.as_deref(), Some("A2"));
    assert!(back.sheets[0].columns.first().and_then(|c| c.width).is_some_and(|w| w >= 19.0), "a column is fitted to its words: {:?}", back.sheets[0].columns);
}

/// Excel's functions, as Excel works them out: lookups, conditions,
/// conditional sums, text, dates, rounding and finance, across sheets.
#[test]
fn excels_functions_are_worked_out() {
    let book = wb(json!({ "sheets": [
        { "name": "Loads", "rows": [
            ["Route", "Miles", "Rate", "Status"],
            ["SEA-PDX", 174, 2.1, "open"],
            ["PDX-BOI", 430, 1.85, "closed"],
            ["SEA-SPO", 280, 2.4, "open"],
        ] },
        { "name": "Summary", "rows": [
            ["Open miles", "=SUMIF(Loads!D2:D4,\"open\",Loads!B2:B4)"],
            ["Closed loads", "=COUNTIFS(Loads!D2:D4,\"closed\")"],
            ["PDX-BOI rate", "=VLOOKUP(\"PDX-BOI\",Loads!A2:C4,3,FALSE)"],
            ["Best rate route", "=INDEX(Loads!A2:A4,MATCH(MAX(Loads!C2:C4),Loads!C2:C4,0))"],
            ["Busy", "=IF(B1>400,\"yes\",\"no\")"],
            ["Label", "=UPPER(LEFT(Loads!A2,3))&\"-\"&TEXT(B1,\"#,##0\")"],
            ["Average", "=ROUND(AVERAGE(Loads!C2:C4),2)"],
            ["Days", "=DAYS(DATE(2026,12,31),DATE(2026,12,11))"],
            ["Payment", "=ROUND(PMT(0.05/12,36,-50000),2)"],
            ["Lookup", "=XLOOKUP(\"SEA-SPO\",Loads!A2:A4,Loads!B2:B4)"],
            ["Broken", "=1/0"],
        ] },
    ] }));
    let done = computed(&book).unwrap();
    let got: Vec<String> = (0..11).map(|r| shown(&done, 1, r, 1)).collect();
    assert_eq!(got, ["454", "1", "1.85", "SEA-SPO", "yes", "SEA-454", "2.12", "20", "1498.54", "280", "#DIV/0!"]);
    assert_eq!(done.sheets[1].rows[10][1].kind, Kind::Error);
    assert_eq!(done.sheets[1].rows[0][1].v, "=SUMIF(Loads!D2:D4,\"open\",Loads!B2:B4)", "the formula stays what was typed");
}

/// An edit in the app is worked out at once: change a quantity and the
/// totals that use it follow.
#[test]
fn an_edit_is_worked_out_again() {
    let mut book = wb(json!({ "sheets": [{ "name": "S", "rows": [["2", "3", "=A1*B1", "=C1+1"]] }] }));
    assert_eq!(shown(&computed(&book).unwrap(), 0, 0, 3), "7");
    book.sheets[0].rows[0][1].v = "10".into();
    assert_eq!(shown(&computed(&book).unwrap(), 0, 0, 3), "21");
    book.sheets[0].rows[0][2].v = "=A1*".into();
    assert!(computed(&book).is_err() || shown(&computed(&book).unwrap(), 0, 0, 2).starts_with('#'), "a broken formula is an error, not a crash");
}

/// Merged cells, frozen panes, widths, fonts and every border survive the file.
#[test]
fn a_sheets_layout_survives_its_file() {
    let book = wb(json!({ "sheets": [{ "name": "Layout", "freeze": "B3", "merge": ["A1:C1"], "columns": [30, 12],
        "styles": [{ "range": "A1", "look": "title" }, { "range": "A2:C2", "border": "all", "italic": true, "font": "Georgia", "size": 13, "align": "right", "wrap": true }],
        "rows": [["Quarterly plan"], ["a", "b", "c"]] }] }))
    .laid_out();
    let back = read(&write(&book)).unwrap();
    let s = &back.sheets[0];
    assert_eq!((s.freeze.as_deref(), s.merge.clone()), (Some("B3"), vec!["A1:C1".to_string()]));
    assert_eq!(s.columns.iter().take(2).map(|c| c.width).collect::<Vec<_>>(), [Some(30.0), Some(12.0)]);
    let a2 = &s.rows[1][0].style;
    assert_eq!((a2.italic, a2.font.as_deref(), a2.size, a2.align, a2.wrap), (true, Some("Georgia"), Some(13.0), Some(Align::Right), true));
    let b = a2.border.clone().unwrap_or_default();
    assert_eq!((b.top, b.bottom, b.left, b.right), (Some(Line::Thin), Some(Line::Thin), Some(Line::Thin), Some(Line::Thin)));
    assert_eq!(s.rows[0][0].style, crate::artifact::ooxml::sheet_look::look_style(Look::Title, crate::artifact::ooxml::sheet_look::DEFAULT_ACCENT));
}

/// A file Excel wrote: shared strings, a cached value beside its formula, a
/// theme colour, an empty row skipped. Not a spreadsheet: nothing.
#[test]
fn a_sheet_written_by_excel_reads() {
    let x = |s: &str| s.to_string();
    let file = crate::artifact::ooxml::zip(&[
        (
            x("[Content_Types].xml"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#,
            ),
        ),
        (
            x("_rels/.rels"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
        ),
        (
            x("xl/workbook.xml"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Weeks" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
        ),
        (
            x("xl/_rels/workbook.xml.rels"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
            ),
        ),
        (
            x("xl/styles.xml"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#,
            ),
        ),
        (
            x("xl/sharedStrings.xml"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="2"><si><t>Week</t></si><si><t>Double</t></si></sst>"#,
            ),
        ),
        (
            x("xl/worksheets/sheet1.xml"),
            x(
                r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="3"><c r="A3"><v>2</v></c><c r="B3"><f>A3*2</f><v>4</v></c></row></sheetData></worksheet>"#,
            ),
        ),
    ]);
    let book = read(&file).expect("Excel's file reads");
    let s = &book.sheets[0];
    assert_eq!(s.name, "Weeks");
    assert_eq!((s.rows[0][0].v.as_str(), s.rows[0][1].v.as_str()), ("Week", "Double"));
    assert!(s.rows[1].is_empty(), "the empty row stays empty");
    assert_eq!((s.rows[2][1].v.as_str(), s.rows[2][1].reads()), ("=A3*2", "4"));
    assert_eq!(read(b"not a zip"), None);
}

/// A spreadsheet the engine cannot take is refused with where.
#[test]
fn a_cell_the_engine_refuses_is_named() {
    let book = wb(json!({ "sheets": [{ "name": "S", "merge": ["A1:B1"], "rows": [["a", "b"]] }] }));
    assert!(problem(&book).is_some_and(|p| p.contains("A1:B1")), "{:?}", problem(&book));
    assert!(!write(&book).is_empty(), "what slips by is still kept as its values");
}

/// Production 2026-12-17: a file without `<cellStyles>` (Excel needs none)
/// panicked the engine, and the task reading it died at every start. It
/// reads whole now.
#[test]
fn a_file_without_cell_styles_reads() {
    let file = write(&wb(json!({ "sheets": [{ "name": "Loads", "rows": [["Week", "Loads"], ["1", 12]] }] })));
    let parts = crate::artifact::ooxml::package::Zip::open(&file).expect("a package");
    let styles = parts.text("xl/styles.xml").expect("styles");
    let start = styles.find("<cellStyles").expect("the engine writes cell styles");
    let end = styles.find("</cellStyles>").expect("closed") + "</cellStyles>".len();
    let bare = format!("{}{}", &styles[..start], &styles[end..]);
    let entries: Vec<(String, Vec<u8>)> =
        parts.names().map(|n| (n.to_string(), if n == "xl/styles.xml" { bare.clone().into_bytes() } else { parts.bytes(n).expect("a part") })).collect();
    let back = read(&crate::artifact::ooxml::zip(&entries)).expect("it reads as a spreadsheet");
    assert_eq!(shown(&back, 0, 1, 1), "12");
}
