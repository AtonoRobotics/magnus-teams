//! A spreadsheet's looks written into its cells (decisions/2026-12-11-spreadsheets-are-spreadsheets.md).
//! Magnus styles ranges at once, names looks (a title, a header row, a
//! total row, an input cell) and marks a range as a table; each becomes
//! the fields of every cell it covers, so the file, the app and Excel show
//! the same thing and the person edits plain cell styles afterwards. A
//! sheet Magnus gave no look at all is laid out as a table from its first
//! row of headings, so no spreadsheet comes out as bare text.
use super::sheet::{hex, Area, Border, Cell, Column, Kind, Line, Look, Sheet, Style, VAlign, Workbook};
use std::collections::BTreeMap;

/// The accent a workbook's looks are drawn in when it names none: Magnus's navy.
pub const DEFAULT_ACCENT: &str = "#1F4E79";
/// The share of white mixed into the accent for a table's banded rows.
const BAND_WHITE_SHARE: f64 = 0.88;
/// The thin rule between a table's rows.
const RULE_COLOUR: &str = "#D9D9D9";
/// The colour of a total row's lines.
const TOTAL_LINE_COLOUR: &str = "#404040";
/// A title's size, in points.
const TITLE_SIZE_PT: f64 = 16.0;
/// A note's size, in points.
const NOTE_SIZE_PT: f64 = 9.0;

/// A named number format as Excel writes it; anything else is taken as a code already.
pub fn format_code(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "" | "general" => "general",
        "number" => "#,##0.00",
        "integer" | "whole" => "#,##0",
        "currency" => "$#,##0.00",
        "currency0" | "whole_currency" => "$#,##0",
        "accounting" => r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#,
        "percent" => "0%",
        "percent1" => "0.0%",
        "percent2" => "0.00%",
        "date" => "mmm d, yyyy",
        "short_date" => "m/d/yyyy",
        "datetime" => "m/d/yyyy h:mm",
        "time" => "h:mm AM/PM",
        "text" => "@",
        _ => return name.trim().to_string(),
    }
    .to_string()
}

/// `c` with `share` of white mixed in.
fn tint(c: &str, share: f64) -> String {
    let h = hex(c).unwrap_or_else(|| DEFAULT_ACCENT.into());
    let ch = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_or(0.0, f64::from);
    let mix = |v: f64| (v + (255.0 - v) * share).round().clamp(0.0, 255.0);
    format!("#{:02X}{:02X}{:02X}", mix(ch(1)) as u8, mix(ch(3)) as u8, mix(ch(5)) as u8)
}

/// A named look's fields, drawn in `accent`.
pub fn look_style(l: Look, accent: &str) -> Style {
    let s = |f: &dyn Fn(&mut Style)| {
        let mut s = Style::default();
        f(&mut s);
        s
    };
    let colours = |text: &str, fill: &str| {
        s(&|x| {
            x.color = Some(text.into());
            x.fill = Some(fill.into());
        })
    };
    match l {
        Look::Title => s(&|x| {
            x.bold = true;
            x.size = Some(TITLE_SIZE_PT);
            x.color = Some(accent.into());
        }),
        Look::Subtitle => s(&|x| {
            x.italic = true;
            x.color = Some("#595959".into());
        }),
        Look::Header => s(&|x| {
            x.bold = true;
            x.color = Some("#FFFFFF".into());
            x.fill = Some(accent.into());
            x.valign = Some(VAlign::Middle);
            x.wrap = true;
            x.border = Some(Border { bottom: Some(Line::Thin), color: Some(accent.into()), ..Border::default() });
        }),
        Look::Total => s(&|x| {
            x.bold = true;
            x.border = Some(Border { top: Some(Line::Thin), bottom: Some(Line::Double), color: Some(TOTAL_LINE_COLOUR.into()), ..Border::default() });
        }),
        Look::Note => s(&|x| {
            x.italic = true;
            x.size = Some(NOTE_SIZE_PT);
            x.color = Some("#7F7F7F".into());
        }),
        Look::Input => colours("#0000FF", "#FFF2CC"),
        Look::Good => colours("#006100", "#C6EFCE"),
        Look::Bad => colours("#9C0006", "#FFC7CE"),
        Look::Neutral => colours("#9C5700", "#FFEB9C"),
    }
}

/// A cell's look with its named look written out: what the cell sets itself wins.
fn written(style: &Style, accent: &str) -> Style {
    let mut out = match style.look {
        Some(l) => look_style(l, accent).with(&Style { look: None, ..style.clone() }),
        None => style.clone(),
    };
    out.look = None;
    if let Some(f) = &out.format {
        let code = format_code(f);
        out.format = (code != "general").then_some(code);
    }
    if let Some(c) = out.color.as_deref().and_then(hex) {
        out.color = Some(c);
    }
    if let Some(c) = out.fill.as_deref().and_then(hex) {
        out.fill = Some(c);
    }
    out
}

/// Whether a typed value is words: not empty, a number or a formula.
fn is_words(c: &Cell) -> bool {
    let v = c.v.trim();
    !v.is_empty() && !c.is_formula() && v.replace([',', '$', '%'], "").parse::<f64>().is_err()
}

/// Headings that mark a column of money.
const MONEY_WORDS: [&str; 12] = ["$", "cost", "price", "amount", "total", "usd", "revenue", "budget", "spend", "fee", "salary", "income"];

/// Where a sheet given no look at all has its table: from its first row of
/// two or more headings to its last row, and the rows above it as its title.
fn found_table(s: &Sheet) -> Option<(usize, usize, usize)> {
    let filled = |r: &Vec<Cell>| r.iter().filter(|c| !c.v.trim().is_empty()).count();
    let head = s.rows.iter().position(|r| filled(r) >= 2 && r.iter().filter(|c| !c.v.trim().is_empty()).all(is_words))?;
    let last = s.rows.iter().rposition(|r| filled(r) > 0)?;
    (last > head).then(|| (head, last, s.rows[head..=last].iter().map(Vec::len).max().unwrap_or(1)))
}

/// Whether Magnus gave a sheet any look of its own.
fn styled(s: &Sheet) -> bool {
    !s.styles.is_empty() || s.table.is_some() || s.columns.iter().any(|c| !c.style.is_plain()) || s.rows.iter().flatten().any(|c| !c.style.is_plain())
}

/// A sheet with each of its looks written into its cells' own.
fn resolve(sheet: &Sheet, accent: &str, find_table: bool) -> Sheet {
    let mut s = sheet.clone();
    let mut layers: Vec<(Area, Style)> = vec![];
    let mut edges: Vec<(Area, Border)> = vec![];
    // The table: Magnus's, or one found in a sheet given no look.
    let table = match &s.table {
        Some(t) => Area::parse(t).map(|a| {
            let (r, c) = a.within(s.rows.len(), s.width());
            (*r.start(), *r.end(), *c.end() + 1 - *c.start())
        }),
        None if find_table && !styled(&s) => found_table(&s).inspect(|&(head, _, _)| {
            // A line on its own above the table is its title, and those after it its subtitles.
            for (i, row) in s.rows.iter().enumerate().take(head) {
                let filled: Vec<usize> = row.iter().enumerate().filter(|(_, c)| !c.v.trim().is_empty()).map(|(i, _)| i).collect();
                if let [col] = filled[..] {
                    let look = if i == 0 { Look::Title } else { Look::Subtitle };
                    layers.push((Area { top: i, left: col, bottom: Some(i), right: Some(col) }, Style { look: Some(look), ..Style::default() }));
                }
            }
        }),
        None => None,
    };
    if let Some((head, last, width)) = table {
        let left = s.table.as_deref().and_then(Area::parse).map_or(0, |a| a.left);
        let right = (left + width).saturating_sub(1).max(left);
        let row = |r: usize| Area { top: r, left, bottom: Some(r), right: Some(right) };
        layers.push((row(head), Style { look: Some(Look::Header), ..Style::default() }));
        let totals = last > head + 1 && s.rows.get(last).and_then(|r| r.iter().find(|c| !c.v.trim().is_empty())).is_some_and(|c| c.v.trim().to_lowercase().starts_with("total"));
        for (i, r) in (head + 1..=last).enumerate() {
            if totals && r == last {
                layers.push((row(r), Style { look: Some(Look::Total), ..Style::default() }));
                continue;
            }
            let rule = Border { bottom: Some(Line::Thin), color: Some(RULE_COLOUR.into()), ..Border::default() };
            let fill = (i % 2 == 1).then(|| tint(accent, BAND_WHITE_SHARE));
            layers.push((row(r), Style { fill, border: Some(rule), ..Style::default() }));
        }
        // Money columns of a table found on its own read as money.
        if s.table.is_none() {
            for c in left..=right {
                let heading = s.rows[head].get(c).map(|h| h.v.to_lowercase()).unwrap_or_default();
                let numbers = (head + 1..=last).filter_map(|r| s.rows[r].get(c)).filter(|x| !x.v.trim().is_empty());
                if MONEY_WORDS.iter().any(|w| heading.contains(w)) && numbers.clone().count() > 0 && numbers.clone().all(|x| !is_words(x)) {
                    layers.push((Area { top: head + 1, left: c, bottom: Some(last), right: Some(c) }, Style { format: Some("currency".into()), ..Style::default() }));
                }
            }
        }
        if s.freeze.is_none() {
            s.freeze = Some(super::sheet::cell_name(head + 1, 0));
        }
    }
    for r in &s.styles {
        let Some(a) = Area::parse(&r.range) else { continue };
        layers.push((a, r.style.clone()));
        if r.outline {
            edges.push((a, Border { color: r.style.border.as_ref().and_then(|b| b.color.clone()), ..Border::default() }));
        }
    }
    // Columns' looks first, then the table's and ranges', then each cell's own.
    let rows = layers.iter().filter_map(|(a, _)| a.bottom).map(|b| b + 1).chain([s.rows.len()]).max().unwrap_or(0);
    let cols = layers.iter().filter_map(|(a, _)| a.right).map(|r| r + 1).chain([s.width()]).max().unwrap_or(0);
    // Only the cells a look covers are kept here.
    let mut look: BTreeMap<(usize, usize), Style> = BTreeMap::new();
    for (c, col) in s.columns.iter().enumerate().filter(|(_, c)| !c.style.is_plain()) {
        for r in 0..s.rows.len() {
            if s.rows[r].get(c).is_some_and(|x| !x.v.is_empty()) {
                look.insert((r, c), col.style.clone());
            }
        }
    }
    for (a, st) in &layers {
        let (rr, cc) = a.within(rows, cols);
        for r in rr {
            for c in cc.clone() {
                let at = look.entry((r, c)).or_default();
                *at = at.with(st);
            }
        }
    }
    for (a, b) in &edges {
        let (rr, cc) = a.within(rows, cols);
        let (top, bottom, left, right) = (*rr.start(), *rr.end(), *cc.start(), *cc.end());
        for r in rr {
            for c in cc.clone() {
                let side = |on: bool| on.then_some(Line::Thin);
                look.entry((r, c)).or_default().border =
                    Some(Border { top: side(r == top), bottom: side(r == bottom), left: side(c == left), right: side(c == right), color: b.color.clone() });
            }
        }
    }
    for ((r, c), st) in look {
        let own = s.rows.get(r).and_then(|x| x.get(c)).map(|x| x.style.clone());
        let w = written(&own.as_ref().map_or(st.clone(), |o| st.with(o)), accent);
        // A look on an empty cell (a fill, a border) makes the cell.
        if !w.is_plain() || own.is_some() {
            s.cell_mut(r, c).style = w;
        }
    }
    for c in s.rows.iter_mut().flatten() {
        c.style = written(&c.style, accent);
    }
    s.columns = s.columns.iter().map(|c| Column { width: c.width, style: Style::default() }).collect();
    while s.columns.last().is_some_and(|c| c.width.is_none()) {
        s.columns.pop();
    }
    s.styles = vec![];
    s.table = None;
    s
}

impl Workbook {
    /// The workbook as it is kept: every look written into its cells, and
    /// what each cell shows left for the engine to work out.
    pub fn resolved(&self) -> Workbook {
        self.written(false)
    }

    /// A workbook Magnus wrote, as it is kept: as `resolved`, and a sheet
    /// given no look at all laid out as a table under its title.
    pub fn laid_out(&self) -> Workbook {
        self.written(true)
    }

    fn written(&self, find_table: bool) -> Workbook {
        let accent = self.accent.as_deref().and_then(hex).unwrap_or_else(|| DEFAULT_ACCENT.into());
        let sheets = self
            .sheets
            .iter()
            .map(|s| {
                let mut s = resolve(s, &accent, find_table);
                for c in s.rows.iter_mut().flatten() {
                    c.shown.clear();
                    c.kind = Kind::Text;
                }
                s
            })
            .collect();
        Workbook { sheets, accent: None }
    }
}

#[cfg(test)]
#[path = "sheet_look_tests.rs"]
mod tests;
