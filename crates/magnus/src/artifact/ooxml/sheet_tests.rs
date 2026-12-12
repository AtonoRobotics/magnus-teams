use super::*;
use serde_json::json;

/// A cell is what Magnus or the person typed: a string, a number, true or
/// false, or an object with its look; it goes back out as plainly as it can.
#[test]
fn a_cell_is_written_as_plainly_as_it_can_be() {
    let cells: Vec<Cell> =
        serde_json::from_value(json!(["Item", 450, 0.15, true, null, { "v": "=B4*C4", "bold": true, "format": "currency" }, { "formula": "SUM(D4:D7)" }, { "value": 12 }]))
            .unwrap();
    assert_eq!(cells.iter().map(|c| c.v.as_str()).collect::<Vec<_>>(), ["Item", "450", "0.15", "TRUE", "", "=B4*C4", "=SUM(D4:D7)", "12"]);
    assert!(cells[5].style.bold && cells[5].style.format.as_deref() == Some("currency"));
    assert_eq!(serde_json::to_value(&cells[0]).unwrap(), json!("Item"), "a plain cell is its text");
    let worked = Cell { v: "=B4*C4".into(), shown: "$450.00".into(), kind: Kind::Number, style: Style { bold: true, ..Style::default() } };
    assert_eq!(serde_json::to_value(&worked).unwrap(), json!({ "v": "=B4*C4", "shown": "$450.00", "kind": "number", "bold": true }));
    let back: Cell = serde_json::from_value(serde_json::to_value(&worked).unwrap()).unwrap();
    assert_eq!(back, worked, "it reads back as it was sent");
}

/// A look Magnus gets wrong is refused with what is wrong, not dropped.
#[test]
fn a_wrong_look_is_named() {
    let bad = |v: serde_json::Value| serde_json::from_value::<Cell>(v).unwrap_err().to_string();
    assert!(bad(json!({ "v": "x", "colour": "#FF0000" })).contains("colour"), "an unknown field is named");
    assert!(bad(json!({ "v": "x", "fill": "red" })).contains("#RRGGBB"));
    assert!(bad(json!({ "v": "x", "border": "zigzag" })).contains("outline"));
    let s: RangeStyle = serde_json::from_value(json!({ "range": "A3:D3", "look": "header", "border": "outline" })).unwrap();
    assert!(s.outline && s.style.look == Some(Look::Header));
    assert!(serde_json::from_value::<RangeStyle>(json!({ "range": "nowhere", "bold": true })).unwrap_err().to_string().contains("not a range"));
    let c: Column = serde_json::from_value(json!({ "width": 14, "format": "currency" })).unwrap();
    assert_eq!((c.width, c.style.format.as_deref()), (Some(14.0), Some("currency")));
    assert_eq!(serde_json::from_value::<Column>(json!(30)).unwrap().width, Some(30.0));
}

/// Ranges as Excel writes them.
#[test]
fn ranges_read_as_excel_writes_them() {
    assert_eq!(Area::parse("B3"), Some(Area { top: 2, left: 1, bottom: Some(2), right: Some(1) }));
    assert_eq!(Area::parse("$D$8:a3"), Some(Area { top: 2, left: 0, bottom: Some(7), right: Some(3) }));
    assert_eq!(Area::parse("C:C"), Some(Area { top: 0, left: 2, bottom: None, right: Some(2) }));
    assert_eq!(Area::parse("5:5"), Some(Area { top: 4, left: 0, bottom: Some(4), right: None }));
    assert_eq!(Area::parse("AA1").map(|a| a.left), Some(26));
    for bad in ["", "A0", "1A", "A1:B", "ABCD1", "A1:3"] {
        assert_eq!(Area::parse(bad), None, "{bad}");
    }
    assert_eq!((letters(0), letters(25), letters(26), letters(701)), ("A".into(), "Z".into(), "AA".into(), "ZZ".into()));
    assert_eq!(cell_name(7, 3), "D8");
}

fn budget() -> Workbook {
    serde_json::from_value(json!({ "sheets": [
        { "name": "Costs", "freeze": "A2", "merge": ["A6:C6"], "columns": [24], "rows": [
            ["Item", "Cost", "Qty", "Total"],
            ["Trucks", 1200, 2, "=B2*C2"],
            ["Fuel | diesel", 300, 4, "=B3*C3"],
            [],
            ["Sum", "", "", { "v": "=SUM(D2:D3)", "shown": "3600", "kind": "number" }],
        ] },
        { "name": "Notes", "rows": [["Note"], ["007"]] },
    ] }))
    .unwrap()
}

/// Magnus reads a sheet as a table: a formula's cell its result, then its formula.
#[test]
fn a_workbook_reads_as_text_and_merges_by_row() {
    let wb = budget();
    let text = markup_of(&wb);
    assert!(text.contains("## Costs\n\n| Item | Cost | Qty | Total |\n|---|---|---|---|\n| Trucks | 1200 | 2 | =B2*C2 |\n| Fuel \\| diesel |"), "{text}");
    assert!(text.contains("| Sum |  |  | 3600 (=SUM(D2:D3)) |"), "a worked-out formula reads as its result: {text}");
    assert_eq!(of_units(units(&wb).iter().map(String::as_str)), Some(wb), "its merge units read back the same, layout and all");
}

/// A spreadsheet Magnus cannot keep is refused with why.
#[test]
fn a_workbook_that_cannot_be_kept_says_why() {
    let mut wb = budget();
    assert_eq!(wb.problem(), None);
    wb.sheets[1].name = "costs".into();
    assert!(wb.problem().unwrap().contains("two sheets"));
    wb.sheets[1].name = "a/b".into();
    assert!(wb.problem().unwrap().contains("without"));
    wb.sheets[1].name = "Notes".into();
    wb.accent = Some("navy".into());
    assert!(wb.problem().unwrap().contains("accent"));
    assert!(Workbook::default().problem().is_some());
}
