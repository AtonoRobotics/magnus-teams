//! What a foreign .xlsx needs before the spreadsheet engine reads it. Some
//! programs that write .xlsx leave out the styles part's `<cellStyles>`,
//! which Excel does without, and the engine (ironcalc 0.9) panics on it.
//! Such a file gets Excel's one default style, "Normal", and reads whole.
use super::package::Zip;

const STYLES: &str = "xl/styles.xml";
const NORMAL: &str = r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>"#;

/// The file with its styles repaired, or `None` when it needs nothing (or
/// is not a package this can repair).
pub(super) fn repaired(bytes: &[u8]) -> Option<Vec<u8>> {
    let parts = Zip::open(bytes)?;
    let mut styles = parts.text(STYLES)?;
    if styles.contains("cellStyles>") || styles.contains("<cellStyles ") || styles.contains(":cellStyles ") {
        return None;
    }
    // After `cellXfs`, where the schema puts it; else last in the sheet.
    let at = match styles.find("</cellXfs>") {
        Some(i) => i + "</cellXfs>".len(),
        None => styles.rfind("</styleSheet>")?,
    };
    styles.insert_str(at, NORMAL);
    let mut entries = Vec::new();
    for name in parts.names() {
        let body = if name == STYLES { styles.clone().into_bytes() } else { parts.bytes(name)? };
        entries.push((name.to_string(), body));
    }
    Some(super::zip(&entries))
}

#[cfg(test)]
mod tests {
    use super::super::tests::unzip;
    use super::*;

    #[test]
    fn styles_without_cell_styles_get_normal_and_others_are_left() {
        let styles = r#"<styleSheet><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="1"><xf xfId="0"/></cellXfs></styleSheet>"#;
        let file = super::super::zip(&[("xl/styles.xml".to_string(), styles), ("xl/workbook.xml".to_string(), "<workbook/>")]);
        let fixed = unzip(&repaired(&file).expect("repaired"));
        assert_eq!(fixed["xl/styles.xml"], styles.replace("</cellXfs>", &format!("</cellXfs>{NORMAL}")));
        assert_eq!(fixed["xl/workbook.xml"], "<workbook/>");
        let whole = super::super::zip(&[("xl/styles.xml".to_string(), fixed["xl/styles.xml"].clone())]);
        assert!(repaired(&whole).is_none(), "a file with cell styles is left as it is");
        assert!(repaired(b"not a zip").is_none());
    }
}
