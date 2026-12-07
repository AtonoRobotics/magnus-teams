use super::*;
use crate::artifact::ooxml::workbook;

fn budget() -> Workbook {
    let row = |r: &[&str]| r.iter().map(|c| c.to_string()).collect::<Vec<_>>();
    Workbook {
        sheets: vec![
            Sheet {
                name: "Costs".into(),
                rows: vec![
                    row(&["Item", "Cost", "Qty", "Total"]),
                    row(&["Trucks", "1200", "2", "=B2*C2"]),
                    row(&["Fuel | diesel", "300", "4", "=B3*C3"]),
                    row(&["Sum", "", "", "=SUM(D2:D3)"]),
                ],
            },
            Sheet { name: "Notes".into(), rows: vec![row(&["Note"]), row(&["007"])] },
        ],
    }
}

/// The .xlsx written from a workbook reads back as the same workbook:
/// formulas as formulas, codes as text, every sheet under its name.
#[test]
fn a_workbook_reads_back_from_its_file() {
    let wb = budget();
    let file = workbook(&wb);
    let parts = crate::artifact::ooxml::tests::unzip(&file);
    assert!(parts["xl/worksheets/sheet1.xml"].contains("<f>B2*C2</f>"), "a formula is a formula: {}", parts["xl/worksheets/sheet1.xml"]);
    assert!(parts["xl/workbook.xml"].contains(r#"<sheet name="Notes" sheetId="2""#), "{}", parts["xl/workbook.xml"]);
    assert_eq!(read(&file), Some(wb.clone()));
    assert!(
        markup_of(&wb).contains("## Costs\n\n| Item | Cost | Qty | Total |\n|---|---|---|---|\n| Trucks | 1200 | 2 | =B2*C2 |\n| Fuel \\| diesel |"),
        "it reads as text: {}",
        markup_of(&wb)
    );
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
