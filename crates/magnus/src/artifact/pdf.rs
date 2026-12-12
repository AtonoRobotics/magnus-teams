//! A PDF Magnus writes itself, from a document's blocks (`ooxml::Word`):
//! pages laid out with headings, paragraphs and their bold, italic,
//! underlined and linked words, lists, quotes, code, tables and rules
//! (decisions/2026-12-06-magnus-writes-its-files.md), drawn in the
//! document's design (`word_theme::Look`) as its Word file is, so the two
//! look alike (decisions/2026-12-11-designed-documents.md). The blocks are
//! kept in the file too, so a PDF Magnus made reads back as the document it
//! is and is changed as that, not as text pulled out of the pages.
use super::ooxml::media::{self, PdfImage, PIXELS_PER_INCH};
use super::ooxml::word::{Align, Block, Run};
use super::ooxml::word_theme::{Design, Look, MARGIN_TWIPS};
use super::ooxml::Word;
use crate::ui::deck::pdf_text;

#[path = "pdf_design.rs"]
mod design;

/// Twips (twentieths of a point) in a point.
const TWIPS_PER_PT: f32 = 20.0;
const MARGIN_PT: f32 = MARGIN_TWIPS as f32 / TWIPS_PER_PT;
const CODE_SIZE_PT: f32 = 9.5;
const INDENT_PT: f32 = 18.0;
const CELL_PAD_PT: f32 = 4.0;
/// Line height as a multiple of the font size.
const LEADING: f32 = 1.35;
/// Space after a block, as a multiple of its font size.
const AFTER: f32 = 0.6;
/// The space between words, as a multiple of the font size.
const SPACE: f32 = 0.28;
/// How far a line's words sit above the foot of its line, as a multiple of the font size.
const LIFT: f32 = 0.25;
/// Points in an inch.
const POINTS_PER_INCH: f32 = 72.0;
/// The room a shaded paragraph's colour reaches past its words.
const FILL_PAD_PT: f32 = 6.0;
/// A quote's bar: its width, and the room between it and the words.
const QUOTE_BAR_PT: f32 = 3.0;
const QUOTE_GAP_PT: f32 = 12.0;
/// A quote's words, and code's ground, as Word's styles have them.
const QUOTE_HEX: &str = "374151";
const CODE_GROUND_HEX: &str = "F3F4F6";
/// The dictionary that holds a PDF's document, so it reads back.
const DOC_MARK: &[u8] = b"/Type /MagnusDoc /Length ";
/// The deepest heading the contents list.
const CONTENTS_LEVELS: u8 = 3;

/// A colour as red, green and blue, each 0 to 1.
type Rgb = (f32, f32, f32);
const WHITE: Rgb = (1.0, 1.0, 1.0);

/// An RRGGBB colour, black if it is not one.
fn rgb_of(c: &str) -> Rgb {
    media::rgb(c).unwrap_or((0.0, 0.0, 0.0))
}

/// A word as it is set: its text and look. One that starts with NUL
/// continues the word before it, with no space between.
#[derive(Clone, Default)]
struct Piece {
    text: String,
    font: &'static str,
    underline: bool,
    link: bool,
    /// Its own colour, and the colour behind it.
    colour: Option<Rgb>,
    back: Option<Rgb>,
    /// Its own size in points, over the block's.
    size: Option<f32>,
}

impl Piece {
    fn plain(text: String, font: &'static str) -> Piece {
        Piece { text, font, ..Piece::default() }
    }
}

/// Helvetica's widths, in thousandths of the size, of the printable ASCII
/// characters from the space on (its font metrics). A classic document's
/// Times is a little narrower, so its words are measured a little wide.
const HELVETICA_WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667,
    722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556,
    278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
/// A character outside them, and how much wider the bold faces set.
const OTHER_WIDTH: u16 = 556;
const BOLD_WIDER: f32 = 1.06;
/// Courier's fixed width, in thousandths of the size.
const COURIER_WIDTH: f32 = 600.0;

/// How wide a word is set, from its face's character widths.
fn width(w: &Piece, size: f32) -> f32 {
    let size = w.size.unwrap_or(size);
    let text = w.text.trim_start_matches('\u{0}');
    if w.font == "F5" {
        return text.chars().count() as f32 * COURIER_WIDTH / 1000.0 * size;
    }
    let per: u32 = text.chars().map(|c| u32::from((c as usize).checked_sub(32).and_then(|i| HELVETICA_WIDTHS.get(i)).copied().unwrap_or(OTHER_WIDTH))).sum();
    let bold = if matches!(w.font, "F2" | "F4") { BOLD_WIDER } else { 1.0 };
    per as f32 / 1000.0 * size * bold
}

/// How wide a line of words is set.
fn line_width(line: &[Piece], size: f32) -> f32 {
    let space = size * SPACE;
    line.iter().map(|w| width(w, size) + if w.text.starts_with('\u{0}') { 0.0 } else { space }).sum::<f32>() - space
}

fn font_of(r: &Run, base_bold: bool, base_italic: bool) -> &'static str {
    let (b, i) = (r.bold || base_bold, r.italic || base_italic);
    match (r.code, b, i) {
        (true, _, _) => "F5",
        (_, true, true) => "F4",
        (_, true, false) => "F2",
        (_, false, true) => "F3",
        _ => "F1",
    }
}

/// Runs as words, each keeping its run's look; spaces fall between words.
fn words(runs: &[Run], bold: bool, italic: bool) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    // Whether the text so far ends between words.
    let mut apart = true;
    for r in runs {
        for (i, piece) in r.text.split(' ').enumerate() {
            if piece.is_empty() {
                continue;
            }
            let w = Piece {
                text: piece.to_string(),
                font: font_of(r, bold, italic),
                underline: r.underline,
                link: r.link.is_some(),
                colour: r.color.as_deref().and_then(media::rgb),
                back: r.highlight.as_deref().and_then(media::rgb),
                size: r.size,
            };
            // A run that starts mid-word (a bold letter) stays in its word.
            let glued = i == 0 && !apart && !out.is_empty();
            out.push(if glued { Piece { text: format!("\u{0}{}", w.text), ..w } } else { w });
        }
        if !r.text.is_empty() {
            apart = r.text.ends_with(' ');
        }
    }
    out
}

/// Plain words of one look.
fn said(text: &str, bold: bool, colour: Rgb) -> Vec<Piece> {
    tint(words(&[Run { text: text.to_string(), bold, ..Run::default() }], false, false), colour)
}

/// Words given a colour where they have none of their own.
fn tint(ws: Vec<Piece>, c: Rgb) -> Vec<Piece> {
    ws.into_iter().map(|w| if w.colour.is_none() && !w.link { Piece { colour: Some(c), ..w } } else { w }).collect()
}

/// A box drawn behind lines of words as they are set: its ground, a line
/// down its left side, where it reaches across, and its room above the
/// first line and below the last.
#[derive(Clone, Copy)]
struct Shade {
    ground: Option<Rgb>,
    edge: Option<(Rgb, f32)>,
    x0: f32,
    x1: f32,
    top: f32,
    bottom: f32,
}

/// Pages being written: each a content stream.
struct Pages {
    done: Vec<Vec<u8>>,
    now: Vec<u8>,
    y: f32,
    /// The pictures drawn, /Im1 on, each written once.
    images: Vec<PdfImage>,
    look: Look,
    /// The page's width and height, in points.
    width: f32,
    height: f32,
    /// The page, from 1, each heading the contents list lands on, in order.
    heads: Vec<usize>,
    /// Those pages from a first layout, for the contents; none on that first one.
    toc_pages: Vec<usize>,
}

impl Pages {
    fn new(look: &Look, toc_pages: Vec<usize>) -> Pages {
        let (width, height) = (look.page_twips.0 as f32 / TWIPS_PER_PT, look.page_twips.1 as f32 / TWIPS_PER_PT);
        Pages { done: vec![], now: vec![], y: height - MARGIN_PT, images: vec![], look: look.clone(), width, height, heads: vec![], toc_pages }
    }

    /// The left and right margins.
    fn edges(&self) -> (f32, f32) {
        (MARGIN_PT, self.width - MARGIN_PT)
    }

    /// The colour words are set in when they have none of their own.
    fn ink(&self) -> Rgb {
        rgb_of(&self.look.text)
    }

    /// Room for `h` more points down the page, starting a new one if not.
    fn room(&mut self, h: f32) {
        if self.y - h < MARGIN_PT && !self.now.is_empty() {
            self.page_break();
        }
    }

    /// What follows starts a new page, unless this one is still empty.
    fn page_break(&mut self) {
        if !self.now.is_empty() {
            self.done.push(std::mem::take(&mut self.now));
            self.y = self.height - MARGIN_PT;
        }
    }

    /// A box filled with a colour.
    fn fill(&mut self, (r, g, b): Rgb, x: f32, y: f32, w: f32, h: f32) {
        self.now.extend_from_slice(format!("{r:.3} {g:.3} {b:.3} rg {x:.1} {y:.1} {w:.1} {h:.1} re f\n").as_bytes());
    }

    /// A line `thick` points thick across from `x0` to `x1`.
    fn line(&mut self, (r, g, b): Rgb, thick: f32, x0: f32, x1: f32, y: f32) {
        self.now.extend_from_slice(format!("q {thick:.2} w {r:.3} {g:.3} {b:.3} RG {x0:.1} {y:.1} m {x1:.1} {y:.1} l S Q\n").as_bytes());
    }

    fn put(&mut self, w: &Piece, x: f32, y: f32, size: f32) {
        let size = w.size.unwrap_or(size);
        if let Some(back) = w.back {
            self.fill(back, x - 1.0, y - size * LIFT, width(w, size) + 2.0, size * 1.15);
        }
        let (r, g, b) = match w.colour {
            Some(c) => c,
            None if w.link => rgb_of(&self.look.accent),
            None => self.ink(),
        };
        self.now.extend_from_slice(format!("{r:.3} {g:.3} {b:.3} rg BT /{} {size:.1} Tf {x:.1} {y:.1} Td (", w.font).as_bytes());
        self.now.extend(pdf_text(w.text.trim_start_matches('\u{0}')));
        self.now.extend_from_slice(b") Tj ET\n");
        if w.underline || w.link {
            let len = width(w, size);
            self.line((r, g, b), 0.5, x, x + len, y - 1.5);
        }
    }

    /// The box behind a strip of lines, `h` points tall from `y` up.
    fn strip(&mut self, s: &Shade, y: f32, h: f32) {
        if let Some(g) = s.ground {
            self.fill(g, s.x0, y, s.x1 - s.x0, h);
        }
        if let Some((e, thick)) = s.edge {
            self.fill(e, s.x0, y, thick, h);
        }
    }

    /// Words set in lines between `left` and `right`, from the current y.
    fn flow(&mut self, ws: &[Piece], left: f32, right: f32, size: f32) {
        self.flow_as(ws, left, right, size, None, None);
    }

    /// Words set in lines, placed as `align` says, on `shade` if given.
    fn flow_as(&mut self, ws: &[Piece], left: f32, right: f32, size: f32, align: Option<Align>, shade: Option<Shade>) {
        let lines = lines_of(ws, right - left, size, size * SPACE);
        let count = lines.len();
        if let Some(s) = shade.filter(|s| s.top > 0.0) {
            self.room(size * LEADING + s.top);
            self.strip(&s, self.y - s.top, s.top);
            self.y -= s.top;
        }
        for (n, line) in lines.into_iter().enumerate() {
            let tall = line.iter().map(|w| w.size.unwrap_or(size)).fold(size, f32::max) * LEADING;
            self.room(tall);
            if let Some(s) = shade {
                let pad = if n + 1 == count { s.bottom } else { 0.0 };
                self.strip(&s, self.y - tall - pad, tall + pad);
            }
            self.y -= tall;
            let used = line_width(&line, size);
            let mut x = match align {
                Some(Align::Center) => left + (right - left - used).max(0.0) / 2.0,
                Some(Align::Right) => right - used,
                _ => left,
            };
            let space = size * SPACE;
            for w in line {
                if w.text.starts_with('\u{0}') {
                    x -= space;
                }
                self.put(&w, x, self.y, size);
                x += width(&w, size) + space;
            }
        }
        if let Some(s) = shade {
            if count == 0 && s.bottom > 0.0 {
                self.strip(&s, self.y - s.bottom, s.bottom);
            }
            self.y -= s.bottom;
        }
    }

    /// A picture across `width` points at most, placed as `align` says.
    fn image(&mut self, src: &str, width_in: Option<f32>, align: Option<Align>, left: f32, right: f32) {
        let Some(img) = media::of_url(src).ok().and_then(|(_, b)| media::pdf_image(&b)) else { return };
        let room = right - left;
        let natural = width_in.unwrap_or(img.width as f32 / PIXELS_PER_INCH) * POINTS_PER_INCH;
        let mut w = natural.min(room);
        let mut h = w * img.height as f32 / img.width as f32;
        let page = self.height - 2.0 * MARGIN_PT;
        if h > page {
            (w, h) = (w * page / h, page);
        }
        self.room(h);
        self.y -= h;
        let x = match align {
            Some(Align::Center) => left + (room - w) / 2.0,
            Some(Align::Right) => right - w,
            _ => left,
        };
        self.images.push(img);
        self.now.extend_from_slice(format!("q {w:.1} 0 0 {h:.1} {x:.1} {:.1} cm /Im{} Do Q\n", self.y, self.images.len()).as_bytes());
        self.y -= self.look.body_pt * AFTER;
    }

    /// The pages, each with its header and footer, and the pictures they draw.
    fn finish(mut self, opens_with_title: bool) -> (Vec<Vec<u8>>, Vec<PdfImage>) {
        if !self.now.is_empty() || self.done.is_empty() {
            self.done.push(std::mem::take(&mut self.now));
        }
        let total = self.done.len();
        for i in 0..total {
            self.now = std::mem::take(&mut self.done[i]);
            self.furniture(i + 1, total, opens_with_title);
            self.done[i] = std::mem::take(&mut self.now);
        }
        (self.done, self.images)
    }
}

/// Words broken into lines that fit `room` points.
fn lines_of(ws: &[Piece], room: f32, size: f32, space: f32) -> Vec<Vec<Piece>> {
    let (mut lines, mut line, mut used) = (vec![], Vec::<Piece>::new(), 0.0);
    for w in ws {
        let wide = width(w, size);
        let glued = w.text.starts_with('\u{0}');
        if !line.is_empty() && !glued && used + space + wide > room {
            lines.push(std::mem::take(&mut line));
            used = 0.0;
        }
        used += if line.is_empty() { wide } else { space + wide };
        line.push(w.clone());
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The document laid out once, the contents' pages taken from `toc_pages`.
fn lay(doc: &Word, look: &Look, toc_pages: Vec<usize>) -> Pages {
    let mut p = Pages::new(look, toc_pages);
    let (left, right) = p.edges();
    let body = look.body_pt;
    let entries: Vec<(u8, String)> = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading { level, runs, .. } if (1..=CONTENTS_LEVELS).contains(level) => Some((*level, runs.iter().map(|r| r.text.as_str()).collect())),
            _ => None,
        })
        .collect();
    let mut numbers: Vec<u32> = vec![];
    for b in &doc.blocks {
        if !matches!(b, Block::Item { ordered: true, .. }) {
            numbers.clear();
        }
        match b {
            Block::Heading { level, runs, align } => p.heading(*level, runs, *align),
            Block::Para { runs, align, fill } => {
                let fill = fill.as_deref().and_then(media::rgb);
                let inset = if fill.is_some() { FILL_PAD_PT } else { 0.0 };
                let shade = fill.map(|g| Shade { ground: Some(g), edge: None, x0: left, x1: right, top: FILL_PAD_PT, bottom: FILL_PAD_PT });
                p.flow_as(&words(runs, false, false), left + inset, right - inset, body, *align, shade);
                p.y -= body * AFTER;
            }
            Block::Item { ordered, level, runs } => {
                let level = (*level).min(crate::artifact::ooxml::word::MAX_LIST_LEVEL);
                let at = left + INDENT_PT * f32::from(level + 1);
                let mark = if *ordered {
                    let depth = usize::from(level);
                    numbers.resize(depth + 1, 0);
                    numbers[depth] += 1;
                    format!("{}.", numbers[depth])
                } else {
                    "\u{2022}".to_string()
                };
                p.room(body * LEADING);
                let y = p.y - body * LEADING;
                p.put(&Piece::plain(mark, "F1"), at - INDENT_PT * 0.9, y, body);
                p.flow(&words(runs, false, false), at, right, body);
                p.y -= body * AFTER * 0.4;
            }
            Block::Quote { runs } => {
                let at = left + INDENT_PT + QUOTE_GAP_PT;
                let bar = Shade { ground: None, edge: Some((rgb_of(&look.accent), QUOTE_BAR_PT)), x0: at - QUOTE_GAP_PT - QUOTE_BAR_PT, x1: right, top: 0.0, bottom: 0.0 };
                p.flow_as(&tint(words(runs, false, true), rgb_of(QUOTE_HEX)), at, right - INDENT_PT - QUOTE_GAP_PT, body + 1.0, None, Some(bar));
                p.y -= body * AFTER;
            }
            Block::Code { lines } => {
                let tall = CODE_SIZE_PT * LEADING;
                for l in lines {
                    let w = Piece::plain(l.clone(), "F5");
                    p.room(tall);
                    p.fill(rgb_of(CODE_GROUND_HEX), left, p.y - tall, right - left, tall);
                    p.y -= tall;
                    p.put(&w, left + INDENT_PT * 0.5, p.y + CODE_SIZE_PT * LIFT, CODE_SIZE_PT);
                }
                p.y -= body * AFTER;
            }
            Block::Table { rows, header, style } => p.table(rows, header.as_deref(), *style),
            Block::Image { src, width, align, caption } => {
                p.image(src, *width, *align, left, right);
                if let Some(c) = caption.as_deref().filter(|c| !c.is_empty()) {
                    let ws = tint(words(&[Run { text: c.to_string(), italic: true, ..Run::default() }], false, false), rgb_of(&look.muted));
                    p.y += body * AFTER * 0.5;
                    p.flow_as(&ws, left, right, body - 2.0, *align, None);
                    p.y -= body * AFTER;
                }
            }
            Block::Rule => {
                p.room(body);
                p.y -= body * 0.5;
                let y = p.y;
                p.line(rgb_of(&look.line), 0.75, left, right, y);
                p.y -= body * 0.5;
            }
            Block::Title { title, subtitle, meta, cover } => p.title(title, subtitle.as_deref(), meta.as_deref(), *cover),
            Block::Callout { tone, title, runs } => p.callout(*tone, title.as_deref(), runs),
            Block::Stats { stats } => p.stats(stats),
            Block::Toc => p.contents(&entries),
            Block::PageBreak => p.page_break(),
            Block::Chart { .. } => {}
        }
    }
    p
}

/// The document laid out as pages, one content stream each, and the pictures
/// they draw. A document with contents is laid out twice: once to learn
/// which page each heading lands on, then with those pages listed.
fn pages(doc: &Word, look: &Look) -> (Vec<Vec<u8>>, Vec<PdfImage>) {
    let opens_with_title = matches!(doc.blocks.first(), Some(Block::Title { .. }));
    let first = lay(doc, look, vec![]);
    if !doc.blocks.iter().any(|b| matches!(b, Block::Toc)) {
        return first.finish(opens_with_title);
    }
    lay(doc, look, first.heads).finish(opens_with_title)
}

/// Numbered objects written out as a PDF file, the first the catalog.
pub(crate) fn assemble(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

fn stream(dict: &str, body: &[u8]) -> Vec<u8> {
    let mut o = format!("<< {dict}{} >>\nstream\n", body.len()).into_bytes();
    o.extend_from_slice(body);
    o.extend_from_slice(b"\nendstream");
    o
}

/// The PDF of a document, its blocks kept in it.
pub fn write(title: &str, doc: &Word) -> Vec<u8> {
    let look = doc.theme.clone().unwrap_or_default().look(title);
    let (pages, images) = pages(doc, &look);
    let (page_w, page_h) = (look.page_twips.0 as f32 / TWIPS_PER_PT, look.page_twips.1 as f32 / TWIPS_PER_PT);
    // A classic document is set in a serif, as its Word file is; the others in a sans.
    let faces: [&str; 5] = match look.design {
        Design::Classic => ["Times-Roman", "Times-Bold", "Times-Italic", "Times-BoldItalic", "Courier"],
        _ => ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique", "Courier"],
    };
    // 1 catalog, 2 pages, 3 info, 4 the document, 5–9 fonts, then a page and its stream each.
    let first_page = 10;
    let mut objects: Vec<Vec<u8>> = vec![];
    objects.push(b"<< /Type /Catalog /Pages 2 0 R /MagnusDoc 4 0 R >>".to_vec());
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", first_page + 2 * i)).collect();
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes());
    let mut info = b"<< /Title (".to_vec();
    info.extend(pdf_text(title));
    info.extend_from_slice(b") /Producer (Magnus) >>");
    objects.push(info);
    objects.push(stream(&String::from_utf8_lossy(DOC_MARK), serde_json::to_string(doc).unwrap_or_default().as_bytes()));
    for f in faces {
        objects.push(format!("<< /Type /Font /Subtype /Type1 /BaseFont /{f} /Encoding /WinAnsiEncoding >>").into_bytes());
    }
    let fonts = "/F1 5 0 R /F2 6 0 R /F3 7 0 R /F4 8 0 R /F5 9 0 R";
    // The pictures follow the pages: each an image, and its transparency after it if it has one.
    let mut next = first_page + 2 * pages.len();
    let mut named = String::new();
    let mut pictures: Vec<Vec<u8>> = vec![];
    for (i, img) in images.iter().enumerate() {
        named.push_str(&format!("/Im{} {next} 0 R ", i + 1));
        let mask = img.alpha.as_ref().map(|_| format!(" /SMask {} 0 R", next + 1)).unwrap_or_default();
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{} /BitsPerComponent 8 /Filter /{}{mask} /Length ",
            img.width, img.height, img.space, img.filter
        );
        pictures.push(stream(&dict, &img.data));
        next += 1;
        if let Some(a) = &img.alpha {
            pictures.push(stream(
                &format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length ", img.width, img.height),
                a,
            ));
            next += 1;
        }
    }
    let xobjects = if named.is_empty() { String::new() } else { format!(" /XObject << {named}>>") };
    for (i, content) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.1} {page_h:.1}] /Resources << /Font << {fonts} >>{xobjects} >> /Contents {} 0 R >>",
                first_page + 1 + 2 * i
            )
            .into_bytes(),
        );
        objects.push(stream("/Length ", content));
    }
    objects.extend(pictures);
    assemble(&objects)
}

/// The document a PDF Magnus wrote keeps, if it is one.
pub fn read(bytes: &[u8]) -> Option<Word> {
    let pos = bytes.windows(DOC_MARK.len()).rposition(|w| w == DOC_MARK)?;
    let at = pos.checked_add(DOC_MARK.len())?;
    let digits: String = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
    let len: usize = digits.parse().ok()?;
    let rel_start = bytes[at..].windows(7).position(|w| w == b"stream\n")?;
    let start = at.checked_add(rel_start)?.checked_add(7)?;
    let end = start.checked_add(len)?;
    serde_json::from_slice(bytes.get(start..end)?).ok()
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
