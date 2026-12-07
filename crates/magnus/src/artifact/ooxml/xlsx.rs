//! A spreadsheet written from its sheets (`sheet::Workbook`): each sheet's
//! first row its bold header, numbers kept as numbers so they sum and sort
//! in Excel, and a cell starting with `=` a formula.
use super::sheet::{Sheet, Workbook};
use super::{rels, xml, zip, HEAD};

pub const XLSX_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// The longest sheet name Excel takes.
const MAX_SHEET_NAME_CHARS: usize = 31;
/// The widest a column is drawn, in characters.
const MAX_COLUMN_CHARS: usize = 60;

/// A column's letters: 0 is A, 26 is AA.
fn column(mut n: usize) -> String {
    let mut out = vec![];
    loop {
        out.push((b'A' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out.iter().rev().collect()
}

/// A cell's text as a number, when it reads as one and keeps nothing a
/// number would lose (a leading zero, a plus sign, grouping).
fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    let digits = t.trim_start_matches('-');
    let lost = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
    if t.is_empty() || lost || t.starts_with('+') || t.len() > 15 {
        return None;
    }
    t.parse::<f64>().ok().filter(|f| f.is_finite())
}

/// A sheet's name: Excel refuses some characters and long names.
fn sheet_name(title: &str) -> String {
    let clean: String = title.chars().filter(|c| !matches!(c, '\\' | '/' | '?' | '*' | '[' | ']' | ':')).take(MAX_SHEET_NAME_CHARS).collect();
    if clean.trim().is_empty() {
        "Sheet1".into()
    } else {
        clean.trim().to_string()
    }
}

fn kept(s: &str) -> String {
    xml(&s.chars().filter(|c| matches!(c, '\t' | '\n' | '\r') || *c >= ' ').collect::<String>())
}

/// The .xlsx file for a table titled `title`.
pub fn xlsx(title: &str, rows: &[Vec<String>]) -> Vec<u8> {
    workbook(&Workbook { sheets: vec![Sheet { name: title.to_string(), rows: rows.to_vec() }] })
}

/// One sheet's XML: its first row the bold header, a cell starting with `=`
/// a formula, numbers kept as numbers.
fn sheet_xml(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: String = (0..cols)
        .map(|c| {
            let w = rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0).clamp(8, MAX_COLUMN_CHARS) + 2;
            format!(r#"<col min="{n}" max="{n}" width="{w}" customWidth="1"/>"#, n = c + 1)
        })
        .collect();
    let mut data = String::new();
    for (r, row) in rows.iter().enumerate() {
        data.push_str(&format!(r#"<row r="{}">"#, r + 1));
        for (c, cell) in row.iter().enumerate() {
            let at = format!("{}{}", column(c), r + 1);
            let style = if r == 0 { r#" s="1""# } else { "" };
            if let Some(f) = cell.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
                data.push_str(&format!(r#"<c r="{at}"{style}><f>{}</f></c>"#, kept(f)));
                continue;
            }
            match number(cell).filter(|_| r > 0) {
                Some(n) => data.push_str(&format!(r#"<c r="{at}"{style}><v>{n}</v></c>"#)),
                None if cell.is_empty() => {}
                None => data.push_str(&format!(r#"<c r="{at}"{style} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, kept(cell))),
            }
        }
        data.push_str("</row>");
    }
    let cols_xml = if cols > 0 { format!("<cols>{widths}</cols>") } else { String::new() };
    let frozen = if rows.len() > 1 {
        r#"<sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>"#
    } else {
        ""
    };
    format!(r#"{HEAD}<worksheet xmlns="{MAIN}">{frozen}{cols_xml}<sheetData>{data}</sheetData></worksheet>"#)
}

/// The .xlsx file of a workbook, a sheet per sheet. Excel works out its
/// formulas when it opens it.
pub fn workbook(wb: &Workbook) -> Vec<u8> {
    let empty = [Sheet { name: "Sheet1".into(), rows: vec![] }];
    let sheets: &[Sheet] = if wb.sheets.is_empty() { &empty } else { &wb.sheets };
    let mut names: Vec<String> = vec![];
    for s in sheets {
        let base = sheet_name(&s.name);
        let mut name = base.clone();
        let mut n = 2;
        while names.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
            let tail = format!(" {n}");
            name = format!("{}{tail}", base.chars().take(MAX_SHEET_NAME_CHARS - tail.len()).collect::<String>());
            n += 1;
        }
        names.push(name);
    }
    let listed: String = names.iter().enumerate().map(|(i, n)| format!(r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#, xml(n), i + 1, i + 1)).collect();
    let workbook = format!(r#"{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{}"><sheets>{listed}</sheets><calcPr fullCalcOnLoad="1"/></workbook>"#, super::REL);
    let styles = format!(
        r#"{HEAD}<styleSheet xmlns="{MAIN}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs></styleSheet>"#
    );
    let overrides: String = (1..=sheets.len())
        .map(|i| format!(r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#))
        .collect();
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{overrides}<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#
    );
    let mut book_rels: Vec<(&str, String)> = (1..=sheets.len()).map(|i| ("worksheet", format!("worksheets/sheet{i}.xml"))).collect();
    book_rels.push(("styles", "styles.xml".into()));
    let mut files = vec![
        ("[Content_Types].xml".to_string(), types),
        ("_rels/.rels".into(), rels(&[("officeDocument", "xl/workbook.xml".into())])),
        ("xl/workbook.xml".into(), workbook),
        ("xl/_rels/workbook.xml.rels".into(), rels(&book_rels)),
        ("xl/styles.xml".into(), styles),
    ];
    files.extend(sheets.iter().enumerate().map(|(i, s)| (format!("xl/worksheets/sheet{}.xml", i + 1), sheet_xml(&s.rows))));
    zip(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact::ooxml::tests::unzip;

    #[test]
    fn columns_are_lettered_as_excel_does() {
        assert_eq!([0, 25, 26, 27, 701, 702].map(column), ["A", "Z", "AA", "AB", "ZZ", "AAA"]);
    }

    #[test]
    fn numbers_stay_numbers_and_codes_stay_text() {
        assert_eq!(number("41.7"), Some(41.7));
        assert_eq!(number("-3"), Some(-3.0));
        assert_eq!(number("0.5"), Some(0.5));
        assert_eq!(number("007"), None, "a code keeps its zeros");
        assert_eq!(number("+18%"), None);
        assert_eq!(number("1,200"), None);
    }

    /// A table becomes a workbook Excel opens: its parts listed, the header
    /// bold, numbers as values, text escaped.
    #[test]
    fn a_table_becomes_a_workbook() {
        let rows = vec![vec!["Week".to_string(), "Loads".to_string()], vec!["1 <start>".to_string(), "12".to_string()], vec!["2".to_string(), "007".to_string()]];
        let parts = unzip(&xlsx("Pilot: loads/week", &rows));
        for name in ["[Content_Types].xml", "_rels/.rels", "xl/workbook.xml", "xl/_rels/workbook.xml.rels", "xl/worksheets/sheet1.xml", "xl/styles.xml"] {
            assert!(parts.contains_key(name), "{name} is missing");
        }
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        assert!(sheet.contains(r#"<c r="A1" s="1" t="inlineStr"><is><t xml:space="preserve">Week</t>"#), "{sheet}");
        assert!(sheet.contains(r#"<c r="B2"><v>12</v></c>"#), "{sheet}");
        assert!(sheet.contains("1 &lt;start&gt;") && sheet.contains(">007<"), "{sheet}");
        assert!(parts["xl/workbook.xml"].contains(r#"<sheet name="Pilot loadsweek""#), "{}", parts["xl/workbook.xml"]);
    }
}
