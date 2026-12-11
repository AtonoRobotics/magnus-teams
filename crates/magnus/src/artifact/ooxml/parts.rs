//! A file Magnus writes, as its parts, whichever it is: a Word document's
//! blocks, a spreadsheet's sheets, a presentation's slides, or a PDF's
//! blocks (`artifact::pdf`). The app draws and
//! edits these (`{"word": …}`, `{"sheet": …}`, `{"slides": …}`), Magnus reads
//! them as text, and two changes at once merge unit by unit.
use super::{markup, sheet, slides, word, xlsx, Word};
use crate::artifact::Format;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Parts {
    Word(Word),
    Sheet(sheet::Workbook),
    Slides(slides::Deck),
    Pdf(Word),
}

impl Parts {
    /// The file it is.
    pub fn format(&self) -> Format {
        match self {
            Parts::Word(_) => Format::Docx,
            Parts::Sheet(_) => Format::Xlsx,
            Parts::Slides(_) => Format::Pptx,
            Parts::Pdf(_) => Format::Pdf,
        }
    }

    /// An Office file's parts, if the bytes are that file.
    pub fn read(format: Format, bytes: &[u8]) -> Option<Parts> {
        match format {
            Format::Docx => word::read(bytes).map(Parts::Word),
            Format::Xlsx => xlsx::read(bytes).map(Parts::Sheet),
            Format::Pptx => slides::read(bytes).map(Parts::Slides),
            Format::Pdf => crate::artifact::pdf::read(bytes).map(Parts::Pdf),
            _ => None,
        }
    }

    /// Content Magnus wrote, as the parts of the file `format` is: the file's
    /// own structure in JSON; Err says what is wrong with it.
    pub fn of_content(format: Format, content: &serde_json::Value) -> Result<Parts, String> {
        let wrong = |e: serde_json::Error| format!("that is not a {}'s content: {e}", format.name());
        match format {
            Format::Docx | Format::Pdf => {
                let w: Word = serde_json::from_value(content.clone()).map_err(wrong)?;
                if let Some(p) = w.problem() {
                    return Err(format!("that is not a {}'s content: {p}", format.name()));
                }
                Ok(if format == Format::Pdf { Parts::Pdf(w) } else { Parts::Word(w) })
            }
            Format::Xlsx => {
                let wb: sheet::Workbook = serde_json::from_value(content.clone()).map_err(wrong)?;
                if let Some(p) = wb.problem() {
                    return Err(format!("that is not a {}'s content: {p}", format.name()));
                }
                let wb = wb.laid_out();
                if let Some(p) = xlsx::problem(&wb) {
                    return Err(format!("that is not a {}'s content: {p}", format.name()));
                }
                Ok(Parts::Sheet(wb))
            }
            Format::Pptx => {
                let d = serde_json::from_value::<slides::Deck>(content.clone()).map_err(wrong)?.laid_out();
                if let Some(p) = d.problem() {
                    return Err(format!("that is not a {}'s content: {p}", format.name()));
                }
                Ok(Parts::Slides(d))
            }
            f => Err(format!("a {} is its text", f.name())),
        }
    }

    /// The file written from them.
    pub fn file(&self, title: &str) -> Vec<u8> {
        match self {
            Parts::Word(w) => super::docx(title, w),
            Parts::Sheet(wb) => xlsx::write(wb),
            Parts::Slides(d) => slides::pptx(d),
            Parts::Pdf(w) => crate::artifact::pdf::write(title, w),
        }
    }

    /// As text to read: headings, lists and tables marked.
    pub fn markup(&self) -> String {
        match self {
            Parts::Word(w) | Parts::Pdf(w) => markup::markup_of(w),
            Parts::Sheet(wb) => sheet::markup_of(wb),
            Parts::Slides(d) => slides::markup_of(d),
        }
    }

    /// Units that merge one by one: a block, a sheet's name or row, a slide.
    pub fn units(&self) -> Vec<String> {
        match self {
            // Its design is a unit of its own, first, so a merge keeps it.
            Parts::Word(w) | Parts::Pdf(w) => w
                .theme
                .iter()
                .filter_map(|t| serde_json::to_string(&serde_json::json!({ "theme": t })).ok())
                .chain(w.blocks.iter().filter_map(|b| serde_json::to_string(b).ok()))
                .collect(),
            Parts::Sheet(wb) => sheet::units(wb),
            Parts::Slides(d) => slides::units(d),
        }
    }

    /// Merged units back as the parts of the file `format` is.
    pub fn of_units<'a>(format: Format, units: impl Iterator<Item = &'a str>) -> Option<Parts> {
        match format {
            Format::Docx | Format::Pdf => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Design {
                    theme: word::Theme,
                }
                let mut w = Word::default();
                for u in units {
                    match serde_json::from_str::<word::Block>(u) {
                        Ok(b) => w.blocks.push(b),
                        Err(_) => w.theme = Some(serde_json::from_str::<Design>(u).ok()?.theme),
                    }
                }
                Some(if format == Format::Pdf { Parts::Pdf(w) } else { Parts::Word(w) })
            }
            Format::Xlsx => sheet::of_units(units).map(Parts::Sheet),
            Format::Pptx => slides::of_units(units).map(Parts::Slides),
            _ => None,
        }
    }
}
