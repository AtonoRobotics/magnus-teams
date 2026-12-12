//! A spreadsheet as its parts: its sheets, each a name, rows of cells, its
//! columns' widths, the rows and columns that stay in view, and merged
//! cells. A cell is what was typed in it (words, a number, or a formula
//! starting with `=`), what it shows once worked out, and its look: font,
//! colours, borders, alignment and number format. An .xlsx is read into
//! this and written from it by the spreadsheet engine (`xlsx`); the app
//! draws, edits and sends it back as this, and Magnus writes it as JSON
//! with ranges styled at once and named looks (`sheet_look`).
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// The most rows a sheet is read with.
pub const MAX_SHEET_ROWS: usize = 5000;
/// The most columns a row is read with.
pub const MAX_SHEET_COLUMNS: usize = 200;
/// The longest a sheet's name may be, as Excel allows.
pub const MAX_SHEET_NAME_CHARS: usize = 31;

/// A spreadsheet's sheets, and the colour its looks are drawn in.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    /// #RRGGBB the header, title and banding looks use; Magnus's navy if none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
}

/// One sheet.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    /// Each column's width and look, from A on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<Column>,
    /// The first cell that scrolls: "A2" keeps row 1 in view, "B2" row 1 and column A.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze: Option<String>,
    /// Ranges drawn as one cell, as "A1:D1".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merge: Vec<String>,
    /// Looks given to ranges at once; written into each cell's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<RangeStyle>,
    /// A range drawn as a table: a header row, banded rows, a total row if its last starts "Total".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
}

/// What a cell's value is, once worked out.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Text,
    Number,
    Logical,
    Error,
}

/// One cell: what was typed, what it shows, and its look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Words, a number, TRUE or FALSE, or a formula starting with `=`.
    pub v: String,
    /// What it shows, as its number format draws its value; empty until worked out.
    pub shown: String,
    pub kind: Kind,
    pub style: Style,
}

impl Cell {
    pub fn text(v: impl Into<String>) -> Cell {
        Cell { v: v.into(), ..Cell::default() }
    }

    pub fn is_formula(&self) -> bool {
        self.v.starts_with('=')
    }

    /// What it reads as: what it shows once worked out, else what was typed.
    pub fn reads(&self) -> &str {
        if self.shown.is_empty() {
            &self.v
        } else {
            &self.shown
        }
    }
}

/// A cell's look. Every field may be left out.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Style {
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    /// The text's #RRGGBB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The cell's #RRGGBB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<VAlign>,
    #[serde(skip_serializing_if = "is_false")]
    pub wrap: bool,
    /// A named format (`format_code`) or an Excel number format code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    /// A named look, drawn in the workbook's accent; written out as the fields it sets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Style {
    /// This look with `over`'s fields laid on it: what `over` sets wins.
    pub fn with(&self, over: &Style) -> Style {
        let pick = |a: &Option<String>, b: &Option<String>| b.clone().or_else(|| a.clone());
        Style {
            bold: self.bold || over.bold,
            italic: self.italic || over.italic,
            underline: self.underline || over.underline,
            strike: self.strike || over.strike,
            color: pick(&self.color, &over.color),
            fill: pick(&self.fill, &over.fill),
            size: over.size.or(self.size),
            font: pick(&self.font, &over.font),
            align: over.align.or(self.align),
            valign: over.valign.or(self.valign),
            wrap: self.wrap || over.wrap,
            format: pick(&self.format, &over.format),
            border: match (&self.border, &over.border) {
                (Some(a), Some(b)) => Some(a.with(b)),
                (a, b) => b.clone().or_else(|| a.clone()),
            },
            look: over.look.or(self.look),
        }
    }

    pub fn is_plain(&self) -> bool {
        *self == Style::default()
    }

    /// What is wrong with it, if anything: a colour that is not #RRGGBB.
    pub fn problem(&self) -> Option<String> {
        let edge = self.border.as_ref().and_then(|b| b.color.as_ref());
        let bad = [self.color.as_ref(), self.fill.as_ref(), edge].into_iter().flatten().find(|c| hex(c).is_none());
        bad.map(|c| format!("{c} is not a #RRGGBB colour"))
    }
}

/// A colour as #RRGGBB, upper case, from "#rrggbb" or "rrggbb".
pub fn hex(c: &str) -> Option<String> {
    let h = c.trim().trim_start_matches('#');
    (h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_uppercase()))
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

/// The named looks: drawn from the workbook's accent (`sheet_look`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    Title,
    Subtitle,
    Header,
    Total,
    Note,
    Input,
    Good,
    Bad,
    Neutral,
}

/// A border line's weight.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Line {
    Thin,
    Medium,
    Thick,
    Double,
    Dotted,
    Dashed,
}

/// A cell's borders, side by side, and their colour.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Border {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl Border {
    fn with(&self, over: &Border) -> Border {
        Border {
            top: over.top.or(self.top),
            bottom: over.bottom.or(self.bottom),
            left: over.left.or(self.left),
            right: over.right.or(self.right),
            color: over.color.clone().or_else(|| self.color.clone()),
        }
    }

    /// A border written as words: "all", "top", "bottom", "left", "right",
    /// "total" (a line over and a double line under) or "outline" (around a
    /// range; on one cell, all four sides).
    pub fn named(name: &str) -> Option<Border> {
        let thin = Some(Line::Thin);
        Some(match name {
            "all" | "outline" => Border { top: thin, bottom: thin, left: thin, right: thin, color: None },
            "top" => Border { top: thin, ..Border::default() },
            "bottom" => Border { bottom: thin, ..Border::default() },
            "left" => Border { left: thin, ..Border::default() },
            "right" => Border { right: thin, ..Border::default() },
            "total" => Border { top: thin, bottom: Some(Line::Double), ..Border::default() },
            "none" => Border::default(),
            _ => return None,
        })
    }
}

/// A column: its width in characters, and a look its cells take.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub width: Option<f64>,
    pub style: Style,
}

/// A look given to a range: "B4:D9", "A3:D3", "C:C" or "5:5".
#[derive(Clone, Debug, PartialEq)]
pub struct RangeStyle {
    pub range: String,
    pub style: Style,
    /// A border drawn around the range's edge rather than every cell's.
    pub outline: bool,
}

/// An object's fields as a look, with `keys` taken out first.
fn style_of(mut m: Map<String, Value>, keys: &[&str]) -> Result<(Style, Map<String, Value>), String> {
    let mut taken = Map::new();
    for k in keys {
        if let Some(v) = m.remove(*k) {
            taken.insert((*k).to_string(), v);
        }
    }
    if let Some(Value::String(b)) = m.get("border") {
        let named = Border::named(b).ok_or_else(|| format!("border is all, top, bottom, left, right, total, outline or none, or {{top, bottom, left, right, color}}, not {b}"))?;
        if b == "outline" {
            taken.insert("outline".into(), Value::Bool(true));
        }
        m.insert("border".into(), serde_json::to_value(named).map_err(|e| e.to_string())?);
    }
    let style: Style = serde_json::from_value(Value::Object(m)).map_err(|e| e.to_string())?;
    if let Some(p) = style.problem() {
        return Err(p);
    }
    Ok((style, taken))
}

/// A style's fields with `extra` before them, as one object.
fn with_style(extra: Vec<(&str, Value)>, style: &Style) -> Result<Value, String> {
    let mut m = Map::new();
    for (k, v) in extra {
        m.insert(k.into(), v);
    }
    if let Value::Object(s) = serde_json::to_value(style).map_err(|e| e.to_string())? {
        m.extend(s);
    }
    Ok(Value::Object(m))
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Null => Cell::default(),
            Value::String(s) => Cell::text(s),
            Value::Number(n) => Cell::text(n.to_string()),
            Value::Bool(b) => Cell::text(if b { "TRUE" } else { "FALSE" }),
            Value::Object(m) => {
                let (style, mut taken) = style_of(m, &["v", "value", "formula", "shown", "kind"]).map_err(D::Error::custom)?;
                let typed = |v: Option<Value>| match v {
                    Some(Value::String(s)) => s,
                    Some(Value::Number(n)) => n.to_string(),
                    Some(Value::Bool(b)) => (if b { "TRUE" } else { "FALSE" }).into(),
                    _ => String::new(),
                };
                let formula = typed(taken.remove("formula"));
                let v = if formula.is_empty() {
                    let v = typed(taken.remove("v"));
                    if v.is_empty() {
                        typed(taken.remove("value"))
                    } else {
                        v
                    }
                } else if formula.starts_with('=') {
                    formula
                } else {
                    format!("={formula}")
                };
                let kind = taken.remove("kind").and_then(|k| serde_json::from_value(k).ok()).unwrap_or_default();
                Cell { v, shown: typed(taken.remove("shown")), kind, style }
            }
            Value::Array(_) => return Err(D::Error::custom("a cell is a string, a number, true or false, or {v, ...its look}")),
        })
    }
}

impl Serialize for Cell {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.style.is_plain() && self.shown.is_empty() && self.kind == Kind::Text {
            return s.serialize_str(&self.v);
        }
        let mut extra = vec![("v", Value::String(self.v.clone()))];
        if !self.shown.is_empty() {
            extra.push(("shown", Value::String(self.shown.clone())));
        }
        if self.kind != Kind::Text {
            extra.push(("kind", serde_json::to_value(self.kind).map_err(serde::ser::Error::custom)?));
        }
        with_style(extra, &self.style).map_err(serde::ser::Error::custom)?.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Column {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            Value::Null => Ok(Column::default()),
            Value::Number(n) => Ok(Column { width: n.as_f64(), style: Style::default() }),
            Value::Object(m) => {
                let (style, taken) = style_of(m, &["width"]).map_err(D::Error::custom)?;
                Ok(Column { width: taken.get("width").and_then(Value::as_f64), style })
            }
            _ => Err(D::Error::custom("a column is its width in characters, or {width, ...its cells' look}")),
        }
    }
}

impl Serialize for Column {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match (self.width, self.style.is_plain()) {
            (Some(w), true) => s.serialize_f64(w),
            (None, true) => s.serialize_none(),
            (w, false) => with_style(w.map(|w| ("width", Value::from(w))).into_iter().collect(), &self.style).map_err(serde::ser::Error::custom)?.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for RangeStyle {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let Value::Object(m) = Value::deserialize(d)? else {
            return Err(D::Error::custom("a style is {range, ...the look its cells take}"));
        };
        let (style, taken) = style_of(m, &["range"]).map_err(D::Error::custom)?;
        let range = taken.get("range").and_then(Value::as_str).ok_or_else(|| D::Error::custom("a style names its range, as \"A1:D1\""))?.to_string();
        if Area::parse(&range).is_none() {
            return Err(D::Error::custom(format!("{range} is not a range: A1, A1:D8, C:C or 5:5")));
        }
        Ok(RangeStyle { range, style, outline: taken.contains_key("outline") })
    }
}

impl Serialize for RangeStyle {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut style = self.style.clone();
        let mut extra = vec![("range", Value::String(self.range.clone()))];
        if self.outline {
            style.border = None;
            extra.push(("border", Value::String("outline".into())));
        }
        with_style(extra, &style).map_err(serde::ser::Error::custom)?.serialize(s)
    }
}

/// A block of cells, 0-based and inclusive; a whole row or column is open at its far end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub top: usize,
    pub left: usize,
    pub bottom: Option<usize>,
    pub right: Option<usize>,
}

/// A column's letters: 0 is A, 26 is AA.
pub fn letters(mut n: usize) -> String {
    let mut s = String::new();
    n += 1;
    while n > 0 {
        let r = (n - 1) % 26;
        s.insert(0, char::from(b'A' + u8::try_from(r).unwrap_or(0)));
        n = (n - 1) / 26;
    }
    s
}

/// A cell's name: (0, 0) is A1.
pub fn cell_name(row: usize, col: usize) -> String {
    format!("{}{}", letters(col), row + 1)
}

/// "B3" as (row 2, column 1); "B" or "3" alone as one side of it.
fn reference(s: &str) -> Option<(Option<usize>, Option<usize>)> {
    let s = s.trim().replace('$', "").to_ascii_uppercase();
    let split = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let (l, d) = s.split_at(split);
    if !l.chars().all(|c| c.is_ascii_uppercase()) || !d.chars().all(|c| c.is_ascii_digit()) || (l.is_empty() && d.is_empty()) || l.len() > 3 {
        return None;
    }
    let col = (!l.is_empty()).then(|| l.bytes().fold(0usize, |n, b| n * 26 + usize::from(b - b'A' + 1)) - 1);
    let row = match d {
        "" => None,
        d => Some(d.parse::<usize>().ok()?.checked_sub(1)?),
    };
    Some((row, col))
}

impl Area {
    /// "A1", "A1:D8", "C:C" or "5:5".
    pub fn parse(s: &str) -> Option<Area> {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        let (r0, c0) = reference(a)?;
        let (r1, c1) = reference(b)?;
        // Both ends name the same sides: two cells, two columns or two rows.
        if r0.is_some() != r1.is_some() || c0.is_some() != c1.is_some() {
            return None;
        }
        let (top, bottom) = match (r0, r1) {
            (Some(x), Some(y)) => (x.min(y), Some(x.max(y))),
            _ => (0, None),
        };
        let (left, right) = match (c0, c1) {
            (Some(x), Some(y)) => (x.min(y), Some(x.max(y))),
            _ => (0, None),
        };
        Some(Area { top, left, bottom, right })
    }

    /// Its rows and columns, an open end closed at `rows` by `cols`.
    pub fn within(&self, rows: usize, cols: usize) -> (std::ops::RangeInclusive<usize>, std::ops::RangeInclusive<usize>) {
        (self.top..=self.bottom.unwrap_or(rows.saturating_sub(1)), self.left..=self.right.unwrap_or(cols.saturating_sub(1)))
    }

    /// Its size in rows and columns, an open end closed as `within` does.
    pub fn size(&self, rows: usize, cols: usize) -> (usize, usize) {
        let (r, c) = self.within(rows, cols);
        (r.end().saturating_sub(*r.start()) + 1, c.end().saturating_sub(*c.start()) + 1)
    }
}

impl Sheet {
    /// The widest row's length.
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Its rows without the empty cells and rows that trail them.
    pub fn trimmed(mut self) -> Sheet {
        let empty = |c: &Cell| c.v.is_empty() && c.style.is_plain();
        for r in &mut self.rows {
            while r.last().is_some_and(empty) {
                r.pop();
            }
        }
        while self.rows.last().is_some_and(Vec::is_empty) {
            self.rows.pop();
        }
        self
    }

    /// The cell at (row, col), made if it is not there yet.
    pub fn cell_mut(&mut self, row: usize, col: usize) -> &mut Cell {
        if self.rows.len() <= row {
            self.rows.resize_with(row + 1, Vec::new);
        }
        let r = &mut self.rows[row];
        if r.len() <= col {
            r.resize_with(col + 1, Cell::default);
        }
        &mut r[col]
    }
}

impl Workbook {
    /// One sheet of plain rows.
    pub fn of_rows(name: &str, rows: &[Vec<String>]) -> Workbook {
        let rows = rows.iter().map(|r| r.iter().map(Cell::text).collect()).collect();
        Workbook { sheets: vec![Sheet { name: name.chars().take(MAX_SHEET_NAME_CHARS).collect(), rows, ..Sheet::default() }], accent: None }
    }

    /// What is wrong with it as a spreadsheet, if anything.
    pub fn problem(&self) -> Option<String> {
        if self.sheets.is_empty() {
            return Some("a spreadsheet has at least one sheet".into());
        }
        if let Some(a) = &self.accent {
            if hex(a).is_none() {
                return Some(format!("accent {a} is not a #RRGGBB colour"));
            }
        }
        let mut names = std::collections::BTreeSet::new();
        for s in &self.sheets {
            let n = s.name.trim();
            if n.is_empty() || n.chars().count() > MAX_SHEET_NAME_CHARS || n.contains(['[', ']', ':', '*', '?', '/', '\\']) {
                return Some(format!("sheet name \"{n}\" must be 1-{MAX_SHEET_NAME_CHARS} characters without [ ] : * ? / \\"));
            }
            if !names.insert(n.to_lowercase()) {
                return Some(format!("two sheets are named \"{n}\""));
            }
            if s.rows.len() > MAX_SHEET_ROWS || s.width() > MAX_SHEET_COLUMNS {
                return Some(format!("a sheet holds at most {MAX_SHEET_ROWS} rows of {MAX_SHEET_COLUMNS} columns"));
            }
            let ranges = s.merge.iter().chain(s.table.iter()).chain(s.freeze.iter());
            if let Some(r) = ranges.into_iter().find(|r| Area::parse(r).is_none()) {
                return Some(format!("{r} is not a cell or range"));
            }
        }
        None
    }
}

/// A cell written in a markup table: its pipes escaped, on one line.
fn cell_markup(c: &Cell) -> String {
    let shown = c.reads().replace('\\', "\\\\").replace('|', "\\|").replace('\n', " ");
    if c.is_formula() && !c.shown.is_empty() {
        format!("{shown} ({})", c.v.replace('|', "\\|"))
    } else {
        shown
    }
}

/// The workbook as Magnus reads it: each sheet a `## name` heading over its
/// table, a formula's cell its value and, after it, the formula.
pub fn markup_of(wb: &Workbook) -> String {
    wb.sheets
        .iter()
        .map(|s| {
            let width = s.width().max(1);
            let blank = Cell::default();
            let line = |r: &Vec<Cell>| format!("| {} |", (0..width).map(|i| cell_markup(r.get(i).unwrap_or(&blank))).collect::<Vec<_>>().join(" | "));
            let mut lines: Vec<String> = s.rows.iter().map(line).collect();
            if !lines.is_empty() {
                lines.insert(1, format!("|{}|", vec!["---"; width].join("|")));
            }
            format!("## {}\n\n{}", s.name, lines.join("\n"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A workbook as units that merge one by one: a sheet's name and layout, then its rows.
pub fn units(wb: &Workbook) -> Vec<String> {
    let mut out = vec![];
    for s in &wb.sheets {
        out.push(serde_json::json!({ "sheet": s.name, "columns": s.columns, "freeze": s.freeze, "merge": s.merge }).to_string());
        out.extend(s.rows.iter().map(|r| serde_json::json!({ "row": r }).to_string()));
    }
    out
}

/// Merged units back as a workbook.
pub fn of_units<'a>(units: impl Iterator<Item = &'a str>) -> Option<Workbook> {
    let mut sheets: Vec<Sheet> = vec![];
    for u in units {
        let v: Value = serde_json::from_str(u).ok()?;
        if let Some(name) = v["sheet"].as_str() {
            sheets.push(Sheet {
                name: name.into(),
                columns: serde_json::from_value(v["columns"].clone()).unwrap_or_default(),
                freeze: v["freeze"].as_str().map(str::to_string),
                merge: serde_json::from_value(v["merge"].clone()).unwrap_or_default(),
                ..Sheet::default()
            });
        } else {
            let row: Vec<Cell> = serde_json::from_value(v["row"].clone()).ok()?;
            sheets.last_mut()?.rows.push(row);
        }
    }
    Some(Workbook { sheets, accent: None })
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
