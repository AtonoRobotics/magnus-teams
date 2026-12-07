//! An Office file as its parts, whichever it is: a Word document's blocks,
//! a spreadsheet's sheets or a presentation's slides. The app draws and
//! edits these (`{"word": …}`, `{"sheet": …}`, `{"slides": …}`), Magnus reads
//! and writes them as markup, and two changes at once merge unit by unit.
use super::{markup, sheet, slides, word, Word};
use crate::artifact::Format;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Parts {
    Word(Word),
    Sheet(sheet::Workbook),
    Slides(slides::Deck),
}

impl Parts {
    /// The file it is.
    pub fn format(&self) -> Format {
        match self {
            Parts::Word(_) => Format::Docx,
            Parts::Sheet(_) => Format::Xlsx,
            Parts::Slides(_) => Format::Pptx,
        }
    }

    /// An Office file's parts, if the bytes are that file.
    pub fn read(format: Format, bytes: &[u8]) -> Option<Parts> {
        match format {
            Format::Docx => word::read(bytes).map(Parts::Word),
            Format::Xlsx => sheet::read(bytes).map(Parts::Sheet),
            Format::Pptx => slides::read(bytes).map(Parts::Slides),
            Format::Md => None,
        }
    }

    /// The file written from them.
    pub fn file(&self, title: &str) -> Vec<u8> {
        match self {
            Parts::Word(w) => super::docx(title, w),
            Parts::Sheet(wb) => super::workbook(wb),
            Parts::Slides(d) => slides::pptx(d),
        }
    }

    /// As Magnus reads and writes it.
    pub fn markup(&self) -> String {
        match self {
            Parts::Word(w) => markup::markup_of(w),
            Parts::Sheet(wb) => sheet::markup_of(wb),
            Parts::Slides(d) => slides::markup_of(d),
        }
    }

    /// Markup Magnus wrote, as the parts of the Office file `format` is.
    pub fn of_markup(format: Format, title: &str, text: &str) -> Option<Parts> {
        match format {
            Format::Docx => Some(Parts::Word(markup::word_of(text))),
            Format::Xlsx => Some(Parts::Sheet(sheet::of_markup(text, title))),
            Format::Pptx => Some(Parts::Slides(slides::of_markup(text))),
            Format::Md => None,
        }
    }

    /// Whether it holds anything: a sheet with rows, a slide.
    pub fn is_empty(&self) -> bool {
        match self {
            Parts::Word(w) => w.blocks.is_empty(),
            Parts::Sheet(wb) => wb.sheets.iter().all(|s| s.rows.is_empty()),
            Parts::Slides(d) => d.slides.is_empty(),
        }
    }

    /// Units that merge one by one: a block, a sheet's name or row, a slide.
    pub fn units(&self) -> Vec<String> {
        match self {
            Parts::Word(w) => w.blocks.iter().filter_map(|b| serde_json::to_string(b).ok()).collect(),
            Parts::Sheet(wb) => sheet::units(wb),
            Parts::Slides(d) => slides::units(d),
        }
    }

    /// Merged units back as the parts of the file `format` is.
    pub fn of_units<'a>(format: Format, units: impl Iterator<Item = &'a str>) -> Option<Parts> {
        match format {
            Format::Docx => {
                let blocks: Option<Vec<word::Block>> = units.map(|u| serde_json::from_str(u).ok()).collect();
                Some(Parts::Word(Word { blocks: blocks? }))
            }
            Format::Xlsx => sheet::of_units(units).map(Parts::Sheet),
            Format::Pptx => slides::of_units(units).map(Parts::Slides),
            Format::Md => None,
        }
    }
}
