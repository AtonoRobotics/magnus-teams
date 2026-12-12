//! A Word document's design (decisions/2026-12-11-designed-documents.md):
//! one of a few designs, an accent colour and typefaces, its page and the
//! lines above and below every page. Every look the document's blocks have
//! comes from here: Word's own styles (styles.xml), the app's page
//! (word-doc.js) and the PDF writer read the same `Look`, so a document
//! looks the same in all three. A document given no theme is a Modern one.

use super::media;
use serde::{Deserialize, Serialize};

/// The accent when none is given: a deep blue.
pub const DEFAULT_ACCENT: &str = "1F4E79";
/// A table's banded rows: the accent mixed into white, this much white.
const BAND_WHITE_SHARE: f32 = 0.92;
/// A stat card's ground: the accent mixed into white, this much white.
const CARD_WHITE_SHARE: f32 = 0.9;
/// A US Letter page and an A4 one, in twips.
const LETTER_TWIPS: (u32, u32) = (12240, 15840);
const A4_TWIPS: (u32, u32) = (11906, 16838);
/// The margin on every side, in twips: an inch.
pub const MARGIN_TWIPS: u32 = 1440;
/// How far the header and footer sit from the page's edge, in twips.
const HEADER_TWIPS: u32 = 708;
/// The longest typeface name kept.
const MAX_FONT_CHARS: usize = 64;
/// The longest header or footer line kept.
const MAX_LINE_CHARS: usize = 200;

/// The designs a document can have.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Design {
    /// Sans headings in the accent, a rule under each chapter heading.
    #[default]
    Modern,
    /// Serif type, dark headings, the accent in rules and tables.
    Classic,
    /// Black and grey, the accent only where it marks something.
    Minimal,
    /// Chapter headings on a band of the accent, a strong title.
    Bold,
}

/// What a callout says about its words.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Info,
    Success,
    Warning,
    Danger,
    Note,
}

impl Tone {
    pub const ALL: [Tone; 5] = [Tone::Info, Tone::Success, Tone::Warning, Tone::Danger, Tone::Note];

    /// Its name in a style's id: CalloutInfo, CalloutWarning.
    pub fn name(self) -> &'static str {
        match self {
            Tone::Info => "Info",
            Tone::Success => "Success",
            Tone::Warning => "Warning",
            Tone::Danger => "Danger",
            Tone::Note => "Note",
        }
    }

    /// From a style's name, any case.
    pub fn of(name: &str) -> Option<Tone> {
        Tone::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(name))
    }

    /// Its line and its ground, RRGGBB; an info callout is the accent's.
    pub fn colours(self, accent: &str) -> (String, String) {
        let pair = |line: &str, fill: &str| (line.to_string(), fill.to_string());
        match self {
            Tone::Info => (accent.to_string(), mix(accent, BAND_WHITE_SHARE)),
            Tone::Success => pair("15803D", "ECFDF3"),
            Tone::Warning => pair("B45309", "FFF8E6"),
            Tone::Danger => pair("B91C1C", "FEF2F2"),
            Tone::Note => pair("4B5563", "F3F4F6"),
        }
    }
}

/// A page's size.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PageSize {
    #[default]
    Letter,
    A4,
}

/// How a table is drawn.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TableStyle {
    /// A heading row on the accent, banded rows, lines between rows.
    #[default]
    Striped,
    /// Every cell ruled, the heading row on the accent.
    Grid,
    /// Lines between rows only, a bold heading row.
    Plain,
}

/// A document's design, as Magnus or the person sets it; all of it optional.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<Design>,
    /// #RRGGBB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageSize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub landscape: bool,
    /// The line at the top of every page after the first; the document's
    /// title when none is given, none when "".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// Words at the foot of every page, beside its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
    /// Whether pages are numbered, "Page 2 of 5"; they are when not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbers: Option<bool>,
}

/// A heading level's look.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct HeadingLook {
    pub size_pt: f32,
    pub colour: String,
    /// A rule under it, in the accent.
    pub rule: bool,
    /// Set in white on a band of the accent.
    pub band: bool,
    pub before_pt: f32,
    pub after_pt: f32,
}

/// A callout tone's colours in this design, RRGGBB.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ToneLook {
    pub tone: Tone,
    pub edge: String,
    pub ground: String,
}

/// The design worked out: what every writer draws with, and what the app
/// draws a document with (`GET /v1/artifacts/{id}` sends it as `look`).
/// Colours are RRGGBB.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Look {
    pub design: Design,
    pub accent: String,
    pub band: String,
    pub card: String,
    pub heading_font: String,
    pub body_font: String,
    pub text: String,
    pub muted: String,
    pub line: String,
    pub body_pt: f32,
    pub title_pt: f32,
    pub headings: [HeadingLook; 6],
    /// The page's width and height, in twips.
    pub page_twips: (u32, u32),
    pub header: Option<String>,
    pub footer: Option<String>,
    pub numbers: bool,
    /// Each callout tone's colours.
    pub tones: Vec<ToneLook>,
}

/// `c` mixed into white, `share` of it white: a pale tint of it.
pub fn mix(c: &str, share: f32) -> String {
    let (r, g, b) = media::rgb(c).unwrap_or((0.0, 0.0, 0.0));
    let to = |v: f32| ((v + (1.0 - v) * share) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("{:02X}{:02X}{:02X}", to(r), to(g), to(b))
}

/// A typeface name kept to what Word and a page take: letters, digits, spaces, dashes.
fn font_name(f: &str) -> Option<String> {
    let kept: String = f.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-')).take(MAX_FONT_CHARS).collect();
    let kept = kept.trim().to_string();
    (!kept.is_empty()).then_some(kept)
}

impl Theme {
    /// What is wrong with it, if anything, for its writer to fix.
    pub fn problem(&self) -> Option<String> {
        if let Some(a) = self.accent.as_deref().filter(|a| media::hex(a).is_none()) {
            return Some(format!("theme accent {a:?} is not a #RRGGBB colour"));
        }
        [("header", &self.header), ("footer", &self.footer)]
            .into_iter()
            .find_map(|(what, l)| l.as_deref().filter(|l| l.chars().count() > MAX_LINE_CHARS).map(|_| format!("theme {what} is longer than {MAX_LINE_CHARS} characters")))
    }

    /// The design worked out, for a document titled `title`.
    pub fn look(&self, title: &str) -> Look {
        let design = self.design.unwrap_or_default();
        let accent = self.accent.as_deref().and_then(media::hex).unwrap_or_else(|| DEFAULT_ACCENT.into());
        let (heading_font, body_font) = match design {
            Design::Classic => ("Georgia", "Cambria"),
            _ => ("Calibri", "Calibri"),
        };
        let heading_font = self.heading_font.as_deref().and_then(font_name).unwrap_or_else(|| heading_font.into());
        let body_font = self.body_font.as_deref().and_then(font_name).unwrap_or_else(|| body_font.into());
        let (text, muted, dark) = ("1F2937".to_string(), "6B7280".to_string(), "111827".to_string());
        let h = |size_pt: f32, colour: &str, rule: bool, band: bool, before_pt: f32, after_pt: f32| HeadingLook {
            size_pt,
            colour: colour.to_string(),
            rule,
            band,
            before_pt,
            after_pt,
        };
        let a = accent.as_str();
        let headings = match design {
            Design::Modern => [
                h(20.0, a, true, false, 24.0, 8.0),
                h(15.0, a, false, false, 18.0, 6.0),
                h(12.5, &dark, false, false, 14.0, 4.0),
                h(11.0, a, false, false, 12.0, 4.0),
                h(11.0, &dark, false, false, 10.0, 2.0),
                h(11.0, &muted, false, false, 10.0, 2.0),
            ],
            Design::Classic => [
                h(21.0, &dark, true, false, 24.0, 10.0),
                h(16.0, &dark, false, false, 18.0, 6.0),
                h(13.0, a, false, false, 14.0, 4.0),
                h(11.5, &dark, false, false, 12.0, 4.0),
                h(11.0, &dark, false, false, 10.0, 2.0),
                h(11.0, &muted, false, false, 10.0, 2.0),
            ],
            Design::Minimal => [
                h(18.0, &dark, false, false, 22.0, 6.0),
                h(14.0, &dark, false, false, 16.0, 4.0),
                h(12.0, &dark, false, false, 12.0, 4.0),
                h(11.0, &dark, false, false, 10.0, 2.0),
                h(11.0, &muted, false, false, 10.0, 2.0),
                h(10.5, &muted, false, false, 8.0, 2.0),
            ],
            Design::Bold => [
                h(19.0, "FFFFFF", false, true, 24.0, 10.0),
                h(15.0, a, true, false, 18.0, 6.0),
                h(12.5, a, false, false, 14.0, 4.0),
                h(11.0, &dark, false, false, 12.0, 4.0),
                h(11.0, &dark, false, false, 10.0, 2.0),
                h(11.0, &muted, false, false, 10.0, 2.0),
            ],
        };
        let (w, l) = match self.page.unwrap_or_default() {
            PageSize::Letter => LETTER_TWIPS,
            PageSize::A4 => A4_TWIPS,
        };
        let header = match self.header.as_deref() {
            Some(h) => Some(h.trim().to_string()).filter(|h| !h.is_empty()),
            None => Some(title.trim().to_string()).filter(|t| !t.is_empty()),
        };
        let tones = Tone::ALL
            .into_iter()
            .map(|tone| {
                let (edge, ground) = tone.colours(&accent);
                ToneLook { tone, edge, ground }
            })
            .collect();
        Look {
            tones,
            design,
            band: mix(&accent, BAND_WHITE_SHARE),
            card: mix(&accent, CARD_WHITE_SHARE),
            line: "D1D5DB".into(),
            title_pt: if design == Design::Bold { 34.0 } else { 30.0 },
            body_pt: if design == Design::Classic { 11.5 } else { 11.0 },
            accent,
            heading_font,
            body_font,
            text,
            muted,
            headings,
            page_twips: if self.landscape { (l, w) } else { (w, l) },
            header,
            footer: self.footer.as_deref().map(str::trim).filter(|f| !f.is_empty()).map(String::from),
            numbers: self.numbers.unwrap_or(true),
        }
    }
}

impl Look {
    /// The room between the margins, in twips.
    pub fn text_width_twips(&self) -> u32 {
        self.page_twips.0.saturating_sub(2 * MARGIN_TWIPS)
    }

    /// Where the header and footer sit from the page's edge, in twips.
    pub fn header_twips(&self) -> u32 {
        HEADER_TWIPS
    }
}

#[cfg(test)]
#[path = "word_theme_tests.rs"]
mod tests;
