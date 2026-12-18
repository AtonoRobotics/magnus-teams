//! A spreadsheet's file, made and read by a spreadsheet engine (IronCalc,
//! decisions/2026-12-11-spreadsheets-are-spreadsheets.md): every formula is
//! worked out as Excel works it out, over 300 of Excel's functions, and the
//! file keeps each formula with its result, its cells' looks, its columns'
//! widths, the rows and columns that stay in view, and merged cells. The
//! app's edits are worked out by the same engine (`computed`), so what the
//! person sees, what Magnus reads and what Excel opens agree.
use super::sheet::{hex, Align, Area, Border, Cell, Column, Kind, Line, Sheet, Style, VAlign, Workbook, MAX_SHEET_COLUMNS, MAX_SHEET_ROWS};
use ironcalc::base::expressions::types::Area as Span;
use ironcalc::base::types::{Alignment, Border as Edges, BorderItem, BorderStyle, CellType, Color, HorizontalAlignment, Style as Look, VerticalAlignment};
use ironcalc::base::{Model, COLUMN_WIDTH_FACTOR};
use std::io::Cursor;

/// A spreadsheet's media type.
pub const XLSX_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

const LOCALE: &str = "en";
const TIMEZONE: &str = "UTC";
const LANGUAGE: &str = "en";
const BOOK_NAME: &str = "Workbook";
/// Excel's typeface and size for a cell given none.
const BODY_FONT: &str = "Calibri";
const BODY_SIZE_PT: i32 = 11;
/// A column's width when none is set, in characters.
const DEFAULT_WIDTH_CHARS: f64 = 10.0;
/// The narrowest and widest a column is made to fit its cells, in characters.
const MIN_FIT_WIDTH_CHARS: f64 = 8.0;
const MAX_FIT_WIDTH_CHARS: f64 = 60.0;
/// Room left beside a column's longest value, in characters.
const FIT_PADDING_CHARS: f64 = 2.0;
/// Office's theme colours, in the order a file's theme index counts them.
const THEME_COLOURS: [&str; 10] = ["#FFFFFF", "#000000", "#E7E6E6", "#44546A", "#4472C4", "#ED7D31", "#A5A5A5", "#FFC000", "#5B9BD5", "#70AD47"];

/// An engine's row or column number (1 on) for an index (0 on).
fn one_based(i: usize) -> i32 {
    i32::try_from(i + 1).unwrap_or(i32::MAX)
}

fn sheet_index(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

fn line_of(l: Line) -> BorderStyle {
    match l {
        Line::Thin | Line::Dashed => BorderStyle::Thin,
        Line::Medium => BorderStyle::Medium,
        Line::Thick => BorderStyle::Thick,
        Line::Double => BorderStyle::Double,
        Line::Dotted => BorderStyle::Dotted,
    }
}

fn line_from(b: &BorderStyle) -> Line {
    match b {
        BorderStyle::Medium | BorderStyle::MediumDashed | BorderStyle::MediumDashDot | BorderStyle::MediumDashDotDot | BorderStyle::SlantDashDot => Line::Medium,
        BorderStyle::Thick => Line::Thick,
        BorderStyle::Double => Line::Double,
        BorderStyle::Dotted => Line::Dotted,
        BorderStyle::Thin => Line::Thin,
    }
}

/// A colour as the engine holds it.
fn colour(c: &Option<String>) -> Color {
    c.as_deref().and_then(hex).map_or(Color::None, Color::Rgb)
}

/// A colour the engine holds, as #RRGGBB: a theme's colour with its tint.
fn colour_from(c: &Color) -> Option<String> {
    match c {
        // "#RRGGBB", or "AARRGGBB" as a file may hold it.
        Color::Rgb(s) => hex(s.get(s.len().saturating_sub(6)..).unwrap_or(s)),
        Color::Theme(i, tint) => {
            let base = THEME_COLOURS.get(usize::try_from(*i).ok()?)?;
            hex(&ironcalc::base::colors::hex_with_tint_to_rgb(base, *tint))
        }
        Color::None => None,
    }
}

/// A cell's look as the engine writes it.
fn look_of(st: &Style) -> Look {
    let mut l = Look::default();
    l.font.name = st.font.clone().unwrap_or_else(|| BODY_FONT.into());
    l.font.sz = st.size.map_or(BODY_SIZE_PT, |p| p.round().clamp(1.0, 409.0) as i32);
    (l.font.b, l.font.i, l.font.u, l.font.strike) = (st.bold, st.italic, st.underline, st.strike);
    l.font.color = colour(&st.color);
    l.fill.color = colour(&st.fill);
    l.num_fmt = st.format.clone().unwrap_or_else(|| "general".into());
    if st.align.is_some() || st.valign.is_some() || st.wrap {
        l.alignment = Some(Alignment {
            horizontal: match st.align {
                Some(Align::Left) => HorizontalAlignment::Left,
                Some(Align::Center) => HorizontalAlignment::Center,
                Some(Align::Right) => HorizontalAlignment::Right,
                None => HorizontalAlignment::General,
            },
            vertical: match st.valign {
                Some(VAlign::Top) => VerticalAlignment::Top,
                Some(VAlign::Middle) => VerticalAlignment::Center,
                Some(VAlign::Bottom) | None => VerticalAlignment::Bottom,
            },
            wrap_text: st.wrap,
        });
    }
    if let Some(b) = &st.border {
        let side = |s: Option<Line>| s.map(|s| BorderItem { style: line_of(s), color: colour(&b.color.clone().or_else(|| Some("#000000".into()))) });
        (l.border.top, l.border.bottom, l.border.left, l.border.right) = (side(b.top), side(b.bottom), side(b.left), side(b.right));
    }
    l
}

/// The engine's look of a cell as ours: only what differs from a plain cell.
fn style_from(l: &Look) -> Style {
    let font = (!l.font.name.is_empty() && l.font.name != BODY_FONT && l.font.name != "Inter").then(|| l.font.name.clone());
    let size = (l.font.sz != BODY_SIZE_PT && l.font.sz != Look::default().font.sz).then_some(f64::from(l.font.sz));
    let (align, valign, wrap) = l.alignment.as_ref().map_or((None, None, false), |a| {
        let h = match a.horizontal {
            HorizontalAlignment::Left => Some(Align::Left),
            HorizontalAlignment::Center | HorizontalAlignment::CenterContinuous => Some(Align::Center),
            HorizontalAlignment::Right => Some(Align::Right),
            _ => None,
        };
        let v = match a.vertical {
            VerticalAlignment::Top => Some(VAlign::Top),
            VerticalAlignment::Center => Some(VAlign::Middle),
            _ => None,
        };
        (h, v, a.wrap_text)
    });
    let e: &Edges = &l.border;
    let sides = [&e.top, &e.bottom, &e.left, &e.right];
    let border = sides.iter().any(|s| s.is_some()).then(|| {
        let side = |s: &Option<BorderItem>| s.as_ref().map(|i| line_from(&i.style));
        let color = sides.iter().find_map(|s| s.as_ref().and_then(|i| colour_from(&i.color))).filter(|c| c != "#000000");
        Border { top: side(&e.top), bottom: side(&e.bottom), left: side(&e.left), right: side(&e.right), color }
    });
    Style {
        bold: l.font.b,
        italic: l.font.i,
        underline: l.font.u,
        strike: l.font.strike,
        color: colour_from(&l.font.color).filter(|c| c != "#000000"),
        fill: colour_from(&l.fill.color),
        size,
        font,
        align,
        valign,
        wrap,
        format: (!l.num_fmt.eq_ignore_ascii_case("general")).then(|| l.num_fmt.clone()),
        border,
        look: None,
    }
}

/// The engine holding a workbook, every formula worked out. Err names a
/// part the engine cannot take: a sheet name, a cell, a merge.
fn engine(wb: &Workbook) -> Result<Model<'static>, String> {
    let mut m = Model::new_empty(BOOK_NAME, LOCALE, TIMEZONE, LANGUAGE)?;
    if let Some(f) = m.workbook.styles.fonts.first_mut() {
        f.name = BODY_FONT.into();
        f.sz = BODY_SIZE_PT;
    }
    for (i, s) in wb.sheets.iter().enumerate() {
        let n = sheet_index(i);
        if i == 0 {
            if s.name != "Sheet1" {
                m.rename_sheet("Sheet1", &s.name).map_err(|e| format!("sheet \"{}\": {e}", s.name))?;
            }
        } else {
            m.add_sheet(&s.name).map_err(|e| format!("sheet \"{}\": {e}", s.name))?;
        }
        for (r, row) in s.rows.iter().enumerate().take(MAX_SHEET_ROWS) {
            for (c, cell) in row.iter().enumerate().take(MAX_SHEET_COLUMNS) {
                let (row, col) = (one_based(r), one_based(c));
                // The look first: a value typed as money or a percentage gives a plain cell its format.
                if !cell.style.is_plain() {
                    m.set_cell_style(n, row, col, &look_of(&cell.style))?;
                }
                if !cell.v.is_empty() {
                    m.set_user_input(n, row, col, cell.v.clone()).map_err(|e| format!("{}!{}: {e}", s.name, super::sheet::cell_name(r, c)))?;
                }
            }
        }
        for (c, col) in s.columns.iter().enumerate() {
            if let Some(w) = col.width {
                m.set_column_width(n, one_based(c), w.clamp(1.0, 255.0) * COLUMN_WIDTH_FACTOR)?;
            }
        }
        if let Some(a) = s.freeze.as_deref().and_then(Area::parse) {
            m.set_frozen_rows(n, i32::try_from(a.top).unwrap_or(0))?;
            m.set_frozen_columns(n, i32::try_from(a.left).unwrap_or(0))?;
        }
        for range in &s.merge {
            let Some(a) = Area::parse(range) else { continue };
            let (h, w) = a.size(s.rows.len(), s.width());
            let span = Span { sheet: n, row: one_based(a.top), column: one_based(a.left), width: i32::try_from(w).unwrap_or(1), height: i32::try_from(h).unwrap_or(1) };
            m.merge_cells(&span).map_err(|e| format!("{}!{range}: {e}", s.name))?;
        }
    }
    m.evaluate();
    Ok(m)
}

/// What a sheet's columns fit to: its widest shown value, a line on its own
/// (a title) left out.
fn fitted(s: &Sheet) -> Vec<f64> {
    let mut widths = vec![0.0_f64; s.width()];
    for row in &s.rows {
        let filled = row.iter().filter(|c| !c.reads().is_empty()).count();
        for (c, cell) in row.iter().enumerate() {
            let longest = cell.reads().lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
            if filled == 1 && row.len() > 1 && c == 0 && longest > MAX_FIT_WIDTH_CHARS / 2.0 {
                continue;
            }
            let bold = if cell.style.bold { 1.1 } else { 1.0 };
            widths[c] = widths[c].max(longest * bold * cell.style.size.map_or(1.0, |p| p / f64::from(BODY_SIZE_PT)));
        }
    }
    widths.into_iter().map(|w| (w + FIT_PADDING_CHARS).clamp(MIN_FIT_WIDTH_CHARS, MAX_FIT_WIDTH_CHARS)).collect()
}

/// What is wrong with a workbook as the engine takes it, if anything.
pub fn problem(wb: &Workbook) -> Option<String> {
    engine(wb).err()
}

/// The workbook with what each cell shows worked out.
pub fn computed(wb: &Workbook) -> Result<Workbook, String> {
    let m = engine(wb)?;
    let mut out = wb.clone();
    for (i, s) in out.sheets.iter_mut().enumerate() {
        for (r, row) in s.rows.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                shown_in(&m, sheet_index(i), r, c, cell);
            }
        }
    }
    Ok(out)
}

/// A cell's shown value and kind, from the engine.
fn shown_in(m: &Model, n: u32, r: usize, c: usize, cell: &mut Cell) {
    let (row, col) = (one_based(r), one_based(c));
    cell.shown = m.get_formatted_cell_value(n, row, col).unwrap_or_default();
    cell.kind = match m.get_cell_type(n, row, col) {
        Ok(CellType::Number) => Kind::Number,
        Ok(CellType::LogicalValue) => Kind::Logical,
        Ok(CellType::ErrorValue) => Kind::Error,
        _ => Kind::Text,
    };
    if cell.shown == cell.v && cell.kind == Kind::Text {
        cell.shown.clear();
    }
}

/// Columns Magnus gave no width fitted to what their cells show.
fn fit_columns(m: &mut Model, wb: &Workbook) -> Result<(), String> {
    for (i, s) in wb.sheets.iter().enumerate() {
        let n = sheet_index(i);
        let mut shown = s.clone();
        for (r, row) in shown.rows.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                shown_in(m, n, r, c, cell);
            }
        }
        for (c, w) in fitted(&shown).into_iter().enumerate() {
            if s.columns.get(c).and_then(|x| x.width).is_none() {
                m.set_column_width(n, one_based(c), w * COLUMN_WIDTH_FACTOR)?;
            }
        }
    }
    Ok(())
}

/// The .xlsx file of a workbook, its looks written into its cells, its
/// formulas with their results, and its columns fitted where Magnus gave no width.
pub fn write(wb: &Workbook) -> Vec<u8> {
    let wb = wb.resolved();
    let file = |m: &Model| ironcalc::export::save_xlsx_to_writer(m, Cursor::new(Vec::new())).map(Cursor::into_inner).map_err(|e| e.to_string());
    let made = engine(&wb).and_then(|mut m| {
        fit_columns(&mut m, &wb)?;
        file(&m)
    });
    match made {
        Ok(bytes) => bytes,
        Err(e) => {
            // A workbook the engine refuses was refused when Magnus gave it
            // (`problem`); one that slips by is kept as its typed values.
            tracing::warn!("a spreadsheet the engine refused: {e}");
            let plain = Workbook {
                sheets: wb
                    .sheets
                    .iter()
                    .map(|s| Sheet { name: s.name.clone(), rows: s.rows.iter().map(|r| r.iter().map(|c| Cell::text(c.v.clone())).collect()).collect(), ..Sheet::default() })
                    .collect(),
                accent: None,
            };
            engine(&plain).and_then(|m| file(&m)).unwrap_or_default()
        }
    }
}

/// The spreadsheet in an .xlsx file's bytes, if it is one: each cell what
/// was typed in it, what it shows and its look.
/// A file the engine cannot read is not a spreadsheet to it, whether it
/// says so or panics: a foreign file never takes down the task reading it
/// (2026-12-17: one without `<cellStyles>` did, at every start).
pub fn read(bytes: &[u8]) -> Option<Workbook> {
    let fixed = super::xlsx_repair::repaired(bytes);
    let bytes = fixed.as_deref().unwrap_or(bytes);
    match std::panic::catch_unwind(|| read_book(bytes)) {
        Ok(book) => book,
        Err(_) => {
            tracing::warn!("the spreadsheet engine failed on a file ({} bytes); it is not read as a spreadsheet", bytes.len());
            None
        }
    }
}

fn read_book(bytes: &[u8]) -> Option<Workbook> {
    let book = ironcalc::import::load_from_xlsx_bytes(bytes, BOOK_NAME, LOCALE, TIMEZONE).ok()?;
    let mut m = Model::from_workbook(book, LANGUAGE).ok()?;
    m.evaluate();
    let mut sheets = vec![];
    for (i, ws) in m.workbook.worksheets.iter().enumerate() {
        let n = sheet_index(i);
        let d = ws.dimension();
        let last_row = usize::try_from(d.max_row).unwrap_or(0).min(MAX_SHEET_ROWS);
        let last_col = usize::try_from(d.max_column).unwrap_or(0).min(MAX_SHEET_COLUMNS);
        let mut s = Sheet { name: ws.name.clone(), ..Sheet::default() };
        for r in 0..last_row {
            for c in 0..last_col {
                let (row, col) = (one_based(r), one_based(c));
                if m.is_empty_cell(n, row, col).unwrap_or(true) && m.get_cell_style_or_none(n, row, col).ok().flatten().is_none() {
                    continue;
                }
                let v = match m.get_cell_formula(n, row, col).ok().flatten() {
                    Some(f) => f,
                    None => m.get_localized_cell_content(n, row, col).unwrap_or_default(),
                };
                let style = m.get_style_for_cell(n, row, col).map(|l| style_from(&l)).unwrap_or_default();
                if v.is_empty() && style.is_plain() {
                    continue;
                }
                let cell = s.cell_mut(r, c);
                (cell.v, cell.style) = (v, style);
                shown_in(&m, n, r, c, cell);
            }
        }
        s.columns = (0..last_col)
            .map(|c| m.get_column_width(n, one_based(c)).ok().map(|px| px / COLUMN_WIDTH_FACTOR))
            .map(|w| Column { width: w.filter(|w| (w - DEFAULT_WIDTH_CHARS).abs() > 0.05).map(|w| (w * 10.0).round() / 10.0), style: Style::default() })
            .collect();
        while s.columns.last().is_some_and(|c| c.width.is_none()) {
            s.columns.pop();
        }
        let (fr, fc) = (m.get_frozen_rows_count(n).unwrap_or(0), m.get_frozen_columns_count(n).unwrap_or(0));
        if fr > 0 || fc > 0 {
            s.freeze = Some(super::sheet::cell_name(usize::try_from(fr).unwrap_or(0), usize::try_from(fc).unwrap_or(0)));
        }
        s.merge = m
            .get_merged_cells(n)
            .map(|cells| {
                cells
                    .iter()
                    .map(|mc| {
                        let at = |r: i32, c: i32| super::sheet::cell_name(usize::try_from(r - 1).unwrap_or(0), usize::try_from(c - 1).unwrap_or(0));
                        format!("{}:{}", at(mc.row, mc.column), at(mc.row + mc.height - 1, mc.column + mc.width - 1))
                    })
                    .collect()
            })
            .unwrap_or_default();
        sheets.push(s.trimmed());
    }
    Some(Workbook { sheets, accent: None })
}

/// A one-sheet spreadsheet of plain rows: a chat table kept as a file.
pub fn xlsx(title: &str, rows: &[Vec<String>]) -> Vec<u8> {
    write(&Workbook::of_rows(title, rows))
}

#[cfg(test)]
#[path = "xlsx_tests.rs"]
mod tests;
