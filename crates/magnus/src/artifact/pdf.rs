//! A PDF Magnus writes itself, from a document's blocks (`ooxml::Word`):
//! pages laid out with headings, paragraphs and their bold, italic,
//! underlined and linked words, lists, quotes, code, tables and rules
//! (decisions/2026-12-06-magnus-writes-its-files.md). The blocks are kept in
//! the file too, so a PDF Magnus made reads back as the document it is and
//! is changed as that, not as text pulled out of the pages.
use super::ooxml::media::{self, PdfImage, PIXELS_PER_INCH};
use super::ooxml::word::{Align, Block, Run};
use super::ooxml::Word;
use crate::ui::deck::pdf_text;

const PAGE_WIDTH_PT: f32 = 612.0;
const PAGE_HEIGHT_PT: f32 = 792.0;
const MARGIN_PT: f32 = 72.0;
const BODY_SIZE_PT: f32 = 11.0;
const CODE_SIZE_PT: f32 = 9.5;
const INDENT_PT: f32 = 18.0;
const CELL_PAD_PT: f32 = 4.0;
/// Line height as a multiple of the font size.
const LEADING: f32 = 1.35;
/// Space after a block, as a multiple of its font size.
const AFTER: f32 = 0.6;
/// Points in an inch.
const POINTS_PER_INCH: f32 = 72.0;
/// The room a shaded paragraph's colour reaches past its words.
const FILL_PAD_PT: f32 = 6.0;
/// The dictionary that holds a PDF's document, so it reads back.
const DOC_MARK: &[u8] = b"/Type /MagnusDoc /Length ";

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 22.0,
        2 => 17.0,
        3 => 14.0,
        _ => 12.0,
    }
}

/// A word as it is set: its text and look. One that starts with NUL
/// continues the word before it, with no space between.
#[derive(Clone, Default)]
struct Piece {
    text: String,
    font: &'static str,
    underline: bool,
    link: bool,
    /// Its own colour, and the colour behind it, as red, green and blue.
    colour: Option<(f32, f32, f32)>,
    back: Option<(f32, f32, f32)>,
    /// Its own size in points, over the block's.
    size: Option<f32>,
}

impl Piece {
    fn plain(text: String, font: &'static str) -> Piece {
        Piece { text, font, ..Piece::default() }
    }
}

/// Helvetica's average width per point of size, by face; Courier's is fixed.
fn width(w: &Piece, size: f32) -> f32 {
    let per = match w.font {
        "F5" => 0.6,
        "F2" | "F4" => 0.56,
        _ => 0.5,
    };
    w.text.chars().count() as f32 * per * w.size.unwrap_or(size)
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

/// Pages being written: each a content stream.
struct Pages {
    done: Vec<Vec<u8>>,
    now: Vec<u8>,
    y: f32,
    /// The pictures drawn, /Im1 on, each written once.
    images: Vec<PdfImage>,
}

impl Pages {
    fn new() -> Pages {
        Pages { done: vec![], now: vec![], y: PAGE_HEIGHT_PT - MARGIN_PT, images: vec![] }
    }

    /// Room for `h` more points down the page, starting a new one if not.
    fn room(&mut self, h: f32) {
        if self.y - h < MARGIN_PT && !self.now.is_empty() {
            self.done.push(std::mem::take(&mut self.now));
            self.y = PAGE_HEIGHT_PT - MARGIN_PT;
        }
    }

    /// A box filled with a colour.
    fn fill(&mut self, (r, g, b): (f32, f32, f32), x: f32, y: f32, w: f32, h: f32) {
        self.now.extend_from_slice(format!("{r:.3} {g:.3} {b:.3} rg {x:.1} {y:.1} {w:.1} {h:.1} re f\n").as_bytes());
    }

    fn put(&mut self, w: &Piece, x: f32, y: f32, size: f32, grey: bool) {
        let size = w.size.unwrap_or(size);
        if let Some(back) = w.back {
            self.fill(back, x - 1.0, y - size * 0.25, width(w, size) + 2.0, size * 1.15);
        }
        let colour = match w.colour {
            Some((r, g, b)) => format!("{r:.3} {g:.3} {b:.3} rg"),
            None if w.link => "0.16 0.32 0.75 rg".into(),
            None if grey => "0.35 0.35 0.38 rg".into(),
            None => "0 0 0 rg".into(),
        };
        self.now.extend_from_slice(format!("{colour} BT /{} {size:.1} Tf {x:.1} {y:.1} Td (", w.font).as_bytes());
        self.now.extend(pdf_text(w.text.trim_start_matches('\u{0}')));
        self.now.extend_from_slice(b") Tj ET\n");
        if w.underline || w.link {
            let len = width(w, size);
            self.now.extend_from_slice(format!("0.5 w {x:.1} {:.1} m {:.1} {:.1} l S\n", y - 1.5, x + len, y - 1.5).as_bytes());
        }
    }

    /// Words set in lines between `left` and `right`, from the current y,
    /// placed as `align` says, on `fill` if given.
    fn flow(&mut self, ws: &[Piece], left: f32, right: f32, size: f32, grey: bool) {
        self.flow_as(ws, left, right, size, grey, None, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn flow_as(&mut self, ws: &[Piece], left: f32, right: f32, size: f32, grey: bool, align: Option<Align>, fill: Option<(f32, f32, f32)>) {
        let space = size * 0.28;
        let lines = lines_of(ws, right - left, size, space);
        let count = lines.len();
        if let Some(c) = fill {
            self.room(size * LEADING + FILL_PAD_PT);
            self.fill(c, left - FILL_PAD_PT, self.y - FILL_PAD_PT, right - left + 2.0 * FILL_PAD_PT, FILL_PAD_PT);
            self.y -= FILL_PAD_PT;
        }
        for (n, line) in lines.into_iter().enumerate() {
            let tall = line.iter().map(|w| w.size.unwrap_or(size)).fold(size, f32::max) * LEADING;
            self.room(tall);
            if let Some(c) = fill {
                let pad = if n + 1 == count { FILL_PAD_PT } else { 0.0 };
                self.fill(c, left - FILL_PAD_PT, self.y - tall - pad, right - left + 2.0 * FILL_PAD_PT, tall + pad);
            }
            self.y -= tall;
            let used: f32 = line.iter().map(|w| width(w, size) + space).sum::<f32>() - space;
            let mut x = match align {
                Some(Align::Center) => left + (right - left - used).max(0.0) / 2.0,
                Some(Align::Right) => right - used,
                _ => left,
            };
            for w in line {
                let glued = w.text.starts_with('\u{0}');
                if glued {
                    x -= space;
                }
                self.put(&w, x, self.y, size, grey);
                x += width(&w, size) + space;
            }
        }
    }

    /// A picture across `width` points at most, placed as `align` says.
    fn image(&mut self, src: &str, width_in: Option<f32>, align: Option<Align>, left: f32, right: f32) {
        let Some(img) = media::of_url(src).ok().and_then(|(_, b)| media::pdf_image(&b)) else { return };
        let room = right - left;
        let natural = width_in.unwrap_or(img.width as f32 / PIXELS_PER_INCH) * POINTS_PER_INCH;
        let mut w = natural.min(room);
        let mut h = w * img.height as f32 / img.width as f32;
        let page = PAGE_HEIGHT_PT - 2.0 * MARGIN_PT;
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
        self.y -= BODY_SIZE_PT * AFTER;
    }

    fn rule(&mut self, x0: f32, x1: f32, y: f32) {
        self.now.extend_from_slice(format!("0.75 w 0.6 0.6 0.6 RG {x0:.1} {y:.1} m {x1:.1} {y:.1} l S 0 0 0 RG\n").as_bytes());
    }

    fn finish(mut self) -> (Vec<Vec<u8>>, Vec<PdfImage>) {
        if !self.now.is_empty() || self.done.is_empty() {
            self.done.push(self.now);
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

fn table(p: &mut Pages, rows: &[Vec<Vec<Run>>], header: Option<&str>) {
    let head_fill = header.and_then(media::rgb);
    let white = header.is_some_and(media::dark);
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let col = (PAGE_WIDTH_PT - 2.0 * MARGIN_PT) / cols as f32;
    let size = BODY_SIZE_PT - 1.0;
    let space = size * 0.28;
    for (r, row) in rows.iter().enumerate() {
        let cells: Vec<Vec<Vec<Piece>>> =
            (0..cols).map(|c| lines_of(&words(row.get(c).map_or(&[][..], Vec::as_slice), r == 0, false), col - 2.0 * CELL_PAD_PT, size, space)).collect();
        let tall = cells.iter().map(Vec::len).max().unwrap_or(1).max(1) as f32 * size * LEADING + 2.0 * CELL_PAD_PT;
        p.room(tall);
        let top = p.y;
        for (c, lines) in cells.iter().enumerate() {
            let x = MARGIN_PT + c as f32 * col;
            if let Some(c) = head_fill.filter(|_| r == 0) {
                p.fill(c, x, top - tall, col, tall);
            }
            p.now.extend_from_slice(format!("0.5 w 0.7 0.7 0.7 RG {x:.1} {:.1} {col:.1} {tall:.1} re S 0 0 0 RG\n", top - tall).as_bytes());
            let mut y = top - CELL_PAD_PT;
            for line in lines {
                y -= size * LEADING;
                let mut lx = x + CELL_PAD_PT;
                for w in line {
                    let on_dark = Piece { colour: Some((1.0, 1.0, 1.0)), ..w.clone() };
                    let w = if r == 0 && white && w.colour.is_none() { &on_dark } else { w };
                    p.put(w, lx, y + size * 0.25, size, false);
                    lx += width(w, size) + space;
                }
            }
        }
        p.y = top - tall;
    }
    p.y -= BODY_SIZE_PT * AFTER;
}

/// The document laid out as pages, one content stream each, and the pictures they draw.
fn pages(doc: &Word) -> (Vec<Vec<u8>>, Vec<PdfImage>) {
    let mut p = Pages::new();
    let (left, right) = (MARGIN_PT, PAGE_WIDTH_PT - MARGIN_PT);
    let mut numbers: Vec<u32> = vec![];
    for b in &doc.blocks {
        if !matches!(b, Block::Item { ordered: true, .. }) {
            numbers.clear();
        }
        match b {
            Block::Heading { level, runs, align } => {
                let size = heading_size(*level);
                p.y -= size * 0.4;
                p.flow_as(&words(runs, true, false), left, right, size, false, *align, None);
                p.y -= size * AFTER * 0.6;
            }
            Block::Para { runs, align, fill } => {
                let fill = fill.as_deref().and_then(media::rgb);
                let inset = if fill.is_some() { FILL_PAD_PT } else { 0.0 };
                p.flow_as(&words(runs, false, false), left + inset, right - inset, BODY_SIZE_PT, false, *align, fill);
                p.y -= BODY_SIZE_PT * AFTER;
            }
            Block::Item { ordered, level, runs } => {
                let at = left + INDENT_PT * f32::from(*level + 1);
                let mark = if *ordered {
                    let depth = usize::from(*level);
                    numbers.resize(depth + 1, 0);
                    numbers[depth] += 1;
                    format!("{}.", numbers[depth])
                } else {
                    "\u{2022}".to_string()
                };
                p.room(BODY_SIZE_PT * LEADING);
                let y = p.y - BODY_SIZE_PT * LEADING;
                p.put(&Piece::plain(mark, "F1"), at - INDENT_PT * 0.9, y, BODY_SIZE_PT, false);
                p.flow(&words(runs, false, false), at, right, BODY_SIZE_PT, false);
                p.y -= BODY_SIZE_PT * AFTER * 0.4;
            }
            Block::Quote { runs } => {
                p.flow(&words(runs, false, true), left + INDENT_PT, right - INDENT_PT, BODY_SIZE_PT + 1.0, true);
                p.y -= BODY_SIZE_PT * AFTER;
            }
            Block::Code { lines } => {
                for l in lines {
                    let w = Piece::plain(l.clone(), "F5");
                    p.room(CODE_SIZE_PT * LEADING);
                    p.y -= CODE_SIZE_PT * LEADING;
                    p.put(&w, left + INDENT_PT * 0.5, p.y, CODE_SIZE_PT, false);
                }
                p.y -= BODY_SIZE_PT * AFTER;
            }
            Block::Table { rows, header } => table(&mut p, rows, header.as_deref()),
            Block::Image { src, width, align, caption } => {
                p.image(src, *width, *align, left, right);
                if let Some(c) = caption.as_deref().filter(|c| !c.is_empty()) {
                    let ws = words(&[Run { text: c.to_string(), italic: true, color: Some("#4B5563".into()), ..Run::default() }], false, false);
                    p.y += BODY_SIZE_PT * AFTER * 0.5;
                    p.flow_as(&ws, left, right, BODY_SIZE_PT - 2.0, false, *align, None);
                    p.y -= BODY_SIZE_PT * AFTER;
                }
            }
            Block::Rule => {
                p.room(BODY_SIZE_PT);
                p.y -= BODY_SIZE_PT * 0.5;
                p.rule(left, right, p.y);
                p.y -= BODY_SIZE_PT * 0.5;
            }
            Block::Chart { .. } => {}
        }
    }
    p.finish()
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
    let (pages, images) = pages(doc);
    const FONTS: [&str; 5] = ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique", "Courier"];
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
    for f in FONTS {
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
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH_PT} {PAGE_HEIGHT_PT}] /Resources << /Font << {fonts} >>{xobjects} >> /Contents {} 0 R >>",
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
    let at = bytes.windows(DOC_MARK.len()).position(|w| w == DOC_MARK)? + DOC_MARK.len();
    let digits: String = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
    let len: usize = digits.parse().ok()?;
    let start = at + bytes[at..].windows(7).position(|w| w == b"stream\n")? + 7;
    serde_json::from_slice(bytes.get(start..start + len)?).ok()
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
