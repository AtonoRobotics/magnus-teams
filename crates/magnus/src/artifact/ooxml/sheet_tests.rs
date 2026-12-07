use super::*;
use crate::artifact::ooxml::workbook;

const BUDGET: &str = "# Budget\n\n## Costs\n\n| Item | Cost | Qty | Total |\n|---|---|---|---|\n| Trucks | 1200 | 2 | =B2*C2 |\n| Fuel \\| diesel | 300 | 4 | =B3*C3 |\n| Sum | | | =SUM(D2:D3) |\n\n## Notes\n\n| Note |\n|---|\n| 007 |\n";

/// Magnus writes a spreadsheet as markup: each sheet a heading over its
/// table, formulas kept whole (`*` is not italics) and pipes escaped.
#[test]
fn a_spreadsheet_is_written_as_sheets_of_tables() {
    let wb = of_markup(BUDGET, "Budget");
    assert_eq!(wb.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Costs", "Notes"], "the # title is not a sheet");
    let costs = &wb.sheets[0];
    assert_eq!(costs.rows[1], ["Trucks", "1200", "2", "=B2*C2"]);
    assert_eq!(costs.rows[2][0], "Fuel | diesel");
    assert_eq!(costs.rows[3], ["Sum", "", "", "=SUM(D2:D3)"]);
    assert_eq!(of_markup("| A |\n|---|\n| 1 |", "Loads").sheets[0].name, "Loads", "a table under no heading is named by the title");
}

/// The .xlsx written from a workbook reads back as the same workbook:
/// formulas as formulas, codes as text, every sheet under its name.
#[test]
fn a_workbook_reads_back_from_its_file() {
    let wb = of_markup(BUDGET, "Budget");
    let file = workbook(&wb);
    let parts = crate::artifact::ooxml::tests::unzip(&file);
    assert!(parts["xl/worksheets/sheet1.xml"].contains("<f>B2*C2</f>"), "a formula is a formula: {}", parts["xl/worksheets/sheet1.xml"]);
    assert!(parts["xl/workbook.xml"].contains(r#"<sheet name="Notes" sheetId="2""#), "{}", parts["xl/workbook.xml"]);
    assert_eq!(read(&file), Some(wb.clone()));
    assert_eq!(of_markup(&markup_of(&wb), "x"), wb, "its markup reads back the same: {}", markup_of(&wb));
    assert_eq!(of_units(units(&wb).iter().map(String::as_str)), Some(wb), "its merge units read back the same");
}

/// A file Excel wrote: shared strings, a cell's value beside its formula,
/// a row number skipping an empty row.
#[test]
fn a_sheet_written_by_excel_reads() {
    let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="3"><c r="A3"><v>2</v></c><c r="B3"><f>A3*2</f><v>4</v></c></row></sheetData></worksheet>"#;
    let rows = rows_of(sheet, &["Week".into(), "Double".into()]);
    assert_eq!(rows, vec![vec!["Week".to_string(), "Double".into()], vec![], vec!["2".into(), "=A3*2".into()]]);
    assert_eq!(read(b"not a zip"), None);
}
