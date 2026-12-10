//! A spreadsheet as its parts: its sheets, each a name and rows of cells,
//! a cell's text what it shows or, starting with `=`, its formula. An .xlsx
//! is read into this (`read`) and written from it (`xlsx::workbook`); the
//! app draws, edits and sends it back as this, and Magnus reads and writes
//! it as markup: each sheet a `## name` heading over a table
//! (decisions/2026-12-06-every-artifact-is-its-file.md).
use super::view::{attr, bits, column, numbered, texts_in, unescape, Bit, Zip};
use serde::{Deserialize, Serialize};

/// The most rows a sheet is read with.
pub const MAX_SHEET_ROWS: usize = 5000;
/// The most columns a row is read with.
pub const MAX_SHEET_COLUMNS: usize = 200;

/// A spreadsheet's sheets.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
}

/// One sheet: its name and its rows, the first the header.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    /// Its rows without the empty cells and rows that trail them.
    fn trimmed(mut self) -> Sheet {
        for r in &mut self.rows {
            while r.last().is_some_and(|c| c.is_empty()) {
                r.pop();
            }
        }
        while self.rows.last().is_some_and(Vec::is_empty) {
            self.rows.pop();
        }
        self
    }
}

/// The spreadsheet in an .xlsx file's bytes, if it is one.
pub fn read(bytes: &[u8]) -> Option<Workbook> {
    let zip = Zip::open(bytes)?;
    let book = zip.text("xl/workbook.xml")?;
    let shared = zip.text("xl/sharedStrings.xml").map(|x| texts_in(&x, "si", "t")).unwrap_or_default();
    let names: Vec<String> = bits(&book).filter_map(|b| if let Bit::Open("sheet", a, _) = b { attr(a, "name").map(unescape) } else { None }).collect();
    let mut sheets = vec![];
    for (i, part) in numbered(&zip, "xl/worksheets/", "sheet").into_iter().take(super::view::MAX_WORKBOOK_SHEETS).enumerate() {
        let Some(xml) = zip.text(part) else { continue };
        let name = names.get(i).cloned().unwrap_or_else(|| format!("Sheet{}", i + 1));
        sheets.push(Sheet { name, rows: rows_of(&xml, &shared) }.trimmed());
    }
    Some(Workbook { sheets })
}

/// A worksheet's rows: each cell its formula (`=…`) or what it shows.
fn rows_of(xml: &str, shared: &[String]) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = vec![];
    let (mut col, mut kind, mut value, mut formula, mut inside, mut over) = (0, String::new(), String::new(), String::new(), "", false);
    for bit in bits(xml) {
        match bit {
            Bit::Open("row", a, false) => {
                // A row's number places it: rows with nothing in them are left out of the file.
                let at = attr(a, "r").and_then(|r| r.parse::<usize>().ok()).unwrap_or(rows.len() + 1);
                over = at > MAX_SHEET_ROWS;
                while !over && rows.len() < at {
                    rows.push(vec![]);
                }
            }
            Bit::Open("c", a, _) => {
                col = attr(a, "r").map_or_else(|| rows.last().map_or(0, Vec::len), column);
                kind = attr(a, "t").unwrap_or("").to_string();
                value.clear();
                formula.clear();
            }
            Bit::Open(t @ ("v" | "t" | "f"), _, false) => inside = t,
            Bit::Close("v" | "t" | "f") => inside = "",
            Bit::Text(t) if inside == "f" => formula.push_str(&unescape(t)),
            Bit::Text(t) if !inside.is_empty() => value.push_str(&unescape(t)),
            Bit::Close("c") if !over && col < MAX_SHEET_COLUMNS => {
                let shown = if !formula.is_empty() {
                    format!("={formula}")
                } else {
                    match kind.as_str() {
                        "s" => value.trim().parse::<usize>().ok().and_then(|n| shared.get(n).cloned()).unwrap_or_default(),
                        "b" => (if value == "1" { "TRUE" } else { "FALSE" }).to_string(),
                        _ => std::mem::take(&mut value),
                    }
                };
                if let Some(row) = rows.last_mut() {
                    if row.len() <= col {
                        row.resize(col + 1, String::new());
                    }
                    row[col] = shown;
                }
            }
            _ => {}
        }
    }
    rows
}

/// A cell written in a markup table: its pipes escaped, on one line.
fn cell_markup(c: &str) -> String {
    c.replace('\\', "\\\\").replace('|', "\\|").replace('\n', " ")
}

/// The workbook as Magnus reads and writes it: each sheet a `## name`
/// heading over its table, the first row the header.
pub fn markup_of(wb: &Workbook) -> String {
    wb.sheets
        .iter()
        .map(|s| {
            let width = s.rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
            let line = |r: &Vec<String>| format!("| {} |", (0..width).map(|i| cell_markup(r.get(i).map_or("", String::as_str))).collect::<Vec<_>>().join(" | "));
            let mut lines: Vec<String> = s.rows.iter().map(line).collect();
            if !lines.is_empty() {
                lines.insert(1, format!("|{}|", vec!["---"; width].join("|")));
            }
            format!("## {}\n\n{}", s.name, lines.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A workbook as units that merge one by one: a sheet's name, then its rows.
pub fn units(wb: &Workbook) -> Vec<String> {
    let mut out = vec![];
    for s in &wb.sheets {
        out.push(serde_json::json!({ "sheet": s.name }).to_string());
        out.extend(s.rows.iter().map(|r| serde_json::json!({ "row": r }).to_string()));
    }
    out
}

/// Merged units back as a workbook.
pub fn of_units<'a>(units: impl Iterator<Item = &'a str>) -> Option<Workbook> {
    let mut sheets: Vec<Sheet> = vec![];
    for u in units {
        let v: serde_json::Value = serde_json::from_str(u).ok()?;
        if let Some(name) = v["sheet"].as_str() {
            sheets.push(Sheet { name: name.into(), rows: vec![] });
        } else {
            let row: Vec<String> = serde_json::from_value(v["row"].clone()).ok()?;
            sheets.last_mut()?.rows.push(row);
        }
    }
    Some(Workbook { sheets })
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
