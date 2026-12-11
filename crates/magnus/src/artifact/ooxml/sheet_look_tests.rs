use super::*;
use crate::artifact::ooxml::sheet::Align;
use serde_json::json;

fn wb(v: serde_json::Value) -> Workbook {
    serde_json::from_value(v).unwrap()
}

/// The budget Magnus wrote on 2026-12-10 with no look at all: it comes out
/// as a titled table with a header row, banded rows, money as money and a
/// total row, not as bare text.
#[test]
fn a_sheet_given_no_look_is_laid_out_as_a_table() {
    let made = wb(json!({ "sheets": [{ "name": "Sample Budget", "rows": [
        ["TRUCKING PILOT | SAMPLE BUDGET"],
        ["Illustrative only; excludes fleet operating costs."],
        ["Item", "Unit cost (USD)", "Quantity", "Line total (USD)"],
        ["Dispatch onboarding", "450", "1", "=B4*C4"],
        ["Pilot support", "400", "2", "=B5*C5"],
        ["Measurement and closeout", "325", "1", "=B6*C6"],
        ["Contingency", "150", "1", "=B7*C7"],
        ["TOTAL", "", "", "=SUM(D4:D7)"],
    ] }] }))
    .laid_out();
    let s = &made.sheets[0];
    let at = |r: usize, c: usize| &s.rows[r][c].style;
    assert!(at(0, 0).bold && at(0, 0).size == Some(16.0) && at(0, 0).color.as_deref() == Some(DEFAULT_ACCENT), "the line above is its title: {:?}", at(0, 0));
    assert!(at(1, 0).italic, "and the next its subtitle");
    assert_eq!((at(2, 1).fill.as_deref(), at(2, 1).color.as_deref(), at(2, 1).bold), (Some(DEFAULT_ACCENT), Some("#FFFFFF"), true), "the header row");
    assert_eq!(at(3, 1).format.as_deref(), Some("$#,##0.00"), "a cost column reads as money");
    assert_eq!(at(3, 3).format.as_deref(), Some("$#,##0.00"), "and its formulas too");
    assert_eq!(at(3, 2).format, None, "a quantity is not money");
    assert!(at(3, 0).fill.is_none() && at(4, 0).fill.is_some(), "rows are banded");
    let total = at(7, 3);
    assert!(total.bold && total.border.as_ref().is_some_and(|b| b.bottom == Some(Line::Double)), "TOTAL is a total row: {total:?}");
    assert_eq!(s.freeze.as_deref(), Some("A4"), "the header stays in view");
    assert!(s.styles.is_empty() && s.table.is_none() && made.accent.is_none(), "its looks are written into its cells");
}

/// Looks Magnus names land on their ranges: columns first, then the table,
/// then the ranges in order, then each cell's own, which wins.
#[test]
fn looks_land_in_order_and_a_cells_own_wins() {
    let made = wb(json!({ "accent": "#0f766e", "sheets": [{ "name": "Plan",
        "columns": [{ "width": 30 }, { "width": 12, "format": "percent", "align": "center" }],
        "table": "A1:B3",
        "styles": [{ "range": "B2:B3", "look": "input" }, { "range": "A5:B6", "border": "outline" }],
        "rows": [["Step", "Share"], ["Plan", 0.25], ["Do", { "v": 0.75, "fill": "#ffffff" }]] }] }))
    .laid_out();
    let s = &made.sheets[0];
    let at = |r: usize, c: usize| &s.rows[r][c].style;
    assert_eq!(at(0, 0).fill.as_deref(), Some("#0F766E"), "the accent is the header's");
    assert_eq!(
        (at(1, 1).format.as_deref(), at(1, 1).align, at(1, 1).color.as_deref(), at(1, 1).fill.as_deref()),
        (Some("0%"), Some(Align::Center), Some("#0000FF"), Some("#FFF2CC"))
    );
    assert_eq!(at(2, 1).fill.as_deref(), Some("#FFFFFF"), "a cell's own fill wins");
    let b = |r: usize, c: usize| at(r, c).border.clone().unwrap_or_default();
    assert_eq!(
        (b(4, 0).top, b(4, 0).left, b(4, 0).right, b(5, 1).bottom, b(5, 1).right, b(5, 1).top),
        (Some(Line::Thin), Some(Line::Thin), None, Some(Line::Thin), Some(Line::Thin), None),
        "an outline is drawn around the range, empty cells made for it"
    );
    assert_eq!(s.columns.iter().map(|c| c.width).collect::<Vec<_>>(), [Some(30.0), Some(12.0)]);
    assert!(s.columns.iter().all(|c| c.style.is_plain()), "a column's look went into its cells");
}

/// A sheet the person edited in the app is written as it is: no table is
/// laid over plain rows they typed.
#[test]
fn the_persons_plain_rows_stay_plain() {
    let rows = wb(json!({ "sheets": [{ "name": "Mine", "rows": [["Week", "Loads"], ["1", "40"]] }] }));
    assert!(rows.resolved().sheets[0].rows.iter().flatten().all(|c| c.style.is_plain()));
    assert!(!rows.laid_out().sheets[0].rows[0][0].style.is_plain(), "only Magnus's own content is laid out");
}

/// The named formats Magnus uses, and codes passed as they are.
#[test]
fn named_formats_are_excel_codes() {
    assert_eq!(format_code("currency"), "$#,##0.00");
    assert_eq!(format_code("Percent1"), "0.0%");
    assert_eq!(format_code("date"), "mmm d, yyyy");
    assert_eq!(format_code("#,##0.0 \"km\""), "#,##0.0 \"km\"");
    assert_eq!(tint("#1F4E79", 1.0), "#FFFFFF");
    assert_eq!(tint("#1F4E79", 0.0), "#1F4E79");
}

/// A table set off from column A is drawn over its own columns only.
#[test]
fn a_table_away_from_column_a_keeps_to_its_columns() {
    let made = wb(json!({ "sheets": [{ "name": "S", "table": "B2:C4",
        "rows": [[], ["", "Route", "Miles", "note"], ["", "SEA", 174], ["", "Total", 174]] }] }))
    .laid_out();
    let s = &made.sheets[0];
    assert!(s.rows[1][1].style.bold && s.rows[1][2].style.bold, "its header: {:?}", s.rows[1]);
    assert!(s.rows[1][0].style.is_plain() && s.rows[1][3].style.is_plain(), "and nothing beside it: {:?}", s.rows[1]);
    assert!(s.rows[3][2].style.border.as_ref().is_some_and(|b| b.bottom == Some(Line::Double)), "its total row");
    assert_eq!(s.freeze.as_deref(), Some("A3"));
}
