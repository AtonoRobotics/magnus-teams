//! The designed blocks of a PDF: headings, the title, callouts, stats, the
//! contents and tables, and every page's header and footer, each drawn as
//! the document's Word file draws it (`ooxml::docx_style`).
use super::super::ooxml::media;
use super::super::ooxml::word::{Run, Stat};
use super::super::ooxml::word_theme::{TableStyle, Tone};
use super::{line_width, lines_of, rgb_of, said, tint, width, words, Pages, Piece, Rgb, Shade, CELL_PAD_PT, LEADING, LIFT, SPACE, TWIPS_PER_PT, WHITE};

/// A cover's title sits this far down its page: two inches.
const COVER_DROP_PT: f32 = 144.0;
/// The title's colour, and its subtitle's, when not on a band.
const TITLE_HEX: &str = "111827";
const SUBTITLE_HEX: &str = "4B5563";
const SUBTITLE_PT: f32 = 14.0;
const META_PT: f32 = 9.0;
/// The room between the title's lines.
const TITLE_GAP_PT: f32 = 4.0;
/// The room around a title or a heading set on a band of the accent.
const TITLE_BAND_PAD_PT: f32 = 12.0;
const HEADING_BAND_PAD_PT: f32 = 5.0;
/// The accent's line under the title: its thickness, its share of the
/// text's width, and the room after it.
const TITLE_RULE_PT: f32 = 3.0;
const TITLE_RULE_SHARE: f32 = 0.75;
const TITLE_AFTER_PT: f32 = 18.0;
/// The accent's line under a chapter heading, and the room above it.
const HEADING_RULE_PT: f32 = 1.0;
const HEADING_RULE_GAP_PT: f32 = 4.0;
/// A callout's room inside its box, and the line on its left.
const CALLOUT_PAD_PT: f32 = 10.0;
const CALLOUT_EDGE_PT: f32 = 3.0;
const CALLOUT_TITLE_GAP_PT: f32 = 2.0;
/// A stat card's figure, its label, the room inside it, between cards and after them.
const STAT_VALUE_PT: f32 = 24.0;
const STAT_LABEL_PT: f32 = 8.5;
const STAT_PAD_PT: f32 = 8.0;
const STAT_GAP_PT: f32 = 4.5;
const STAT_AFTER_PT: f32 = 6.0;
/// The contents: its heading, each level's step in, the room kept for page
/// numbers, the room after each line, and its dots.
const TOC_HEADING_PT: f32 = 14.0;
const TOC_BEFORE_PT: f32 = 12.0;
const TOC_HEADING_AFTER_PT: f32 = 6.0;
const TOC_INDENT_PT: f32 = 12.0;
const TOC_NUMBER_ROOM_PT: f32 = 30.0;
const TOC_AFTER_PT: f32 = 3.0;
const DOT_GAP_PT: f32 = 3.0;
const DOT_STEP_PT: f32 = 2.5;
const DOT_PT: f32 = 0.8;
/// A table's lines between rows, and its accent line under a striped one.
const TABLE_LINE_PT: f32 = 0.5;
const TABLE_EDGE_PT: f32 = 1.0;
/// The header and footer's size, and the room under the header to its rule.
const FURNITURE_PT: f32 = 8.5;
const HEADER_RULE_GAP_PT: f32 = 4.0;

impl Pages {
    /// A heading in its level's look: its size and colour, a rule under
    /// it or a band of the accent behind it.
    pub(super) fn heading(&mut self, level: u8, runs: &[Run], align: Option<super::Align>) {
        let h = self.look.headings[usize::from(level.clamp(1, 6)) - 1].clone();
        let (left, right) = self.edges();
        let accent = rgb_of(&self.look.accent);
        if !self.now.is_empty() {
            self.y -= h.before_pt;
        }
        // Kept with the line after it.
        self.room(h.size_pt * LEADING * 2.0);
        let ws = tint(words(runs, true, false), rgb_of(&h.colour));
        if h.band {
            let band = Shade { ground: Some(accent), edge: None, x0: left, x1: right, top: HEADING_BAND_PAD_PT, bottom: HEADING_BAND_PAD_PT };
            self.flow_as(&ws, left + HEADING_BAND_PAD_PT, right - HEADING_BAND_PAD_PT, h.size_pt, align, Some(band));
        } else {
            self.flow_as(&ws, left, right, h.size_pt, align, None);
        }
        if level <= super::CONTENTS_LEVELS {
            self.heads.push(self.done.len() + 1);
        }
        if h.rule {
            self.y -= HEADING_RULE_GAP_PT;
            let y = self.y;
            self.line(accent, HEADING_RULE_PT, left, right, y);
        }
        self.y -= h.after_pt;
    }

    /// The title, its subtitle and who and when, over the accent's line; a
    /// cover sits lower and ends its page.
    pub(super) fn title(&mut self, title: &str, subtitle: Option<&str>, meta: Option<&str>, cover: bool) {
        let (left, right) = self.edges();
        let accent = rgb_of(&self.look.accent);
        if cover {
            self.y -= COVER_DROP_PT;
        }
        let size = self.look.title_pt;
        if self.look.headings[0].band {
            let band = Shade { ground: Some(accent), edge: None, x0: left, x1: right, top: TITLE_BAND_PAD_PT, bottom: TITLE_BAND_PAD_PT };
            self.flow_as(&said(title, true, WHITE), left + TITLE_BAND_PAD_PT, right - TITLE_BAND_PAD_PT, size, None, Some(band));
            self.y -= TITLE_BAND_PAD_PT;
        } else {
            self.flow_as(&said(title, true, rgb_of(TITLE_HEX)), left, right, size, None, None);
            self.y -= TITLE_GAP_PT;
        }
        if let Some(s) = subtitle.filter(|s| !s.trim().is_empty()) {
            self.flow(&said(s, false, rgb_of(SUBTITLE_HEX)), left, right, SUBTITLE_PT);
            self.y -= TITLE_GAP_PT;
        }
        if let Some(m) = meta.filter(|m| !m.trim().is_empty()) {
            let muted = rgb_of(&self.look.muted);
            self.flow(&said(&m.to_uppercase(), false, muted), left, right, META_PT);
            self.y -= TITLE_GAP_PT;
        }
        self.y -= TITLE_GAP_PT;
        let y = self.y;
        self.line(accent, TITLE_RULE_PT, left, left + (right - left) * TITLE_RULE_SHARE, y);
        self.y -= TITLE_AFTER_PT;
        if cover {
            self.page_break();
        }
    }

    /// A callout: its title over its words in one box of its tone, a line of
    /// the tone down its left side.
    pub(super) fn callout(&mut self, tone: Tone, title: Option<&str>, runs: &[Run]) {
        let (edge, ground) = tone.colours(&self.look.accent);
        let (edge, ground) = (rgb_of(&edge), rgb_of(&ground));
        let (left, right) = self.edges();
        let (tl, tr) = (left + CALLOUT_EDGE_PT + CALLOUT_PAD_PT, right - CALLOUT_PAD_PT);
        let body = self.look.body_pt;
        let shade = Shade { ground: Some(ground), edge: Some((edge, CALLOUT_EDGE_PT)), x0: left, x1: right, top: CALLOUT_PAD_PT, bottom: CALLOUT_PAD_PT };
        let title = title.filter(|t| !t.trim().is_empty());
        let has_words = runs.iter().any(|r| !r.text.trim().is_empty());
        if let Some(t) = title {
            let bottom = if has_words { CALLOUT_TITLE_GAP_PT } else { CALLOUT_PAD_PT };
            self.flow_as(&said(t, true, edge), tl, tr, body, None, Some(Shade { bottom, ..shade }));
        }
        if has_words || title.is_none() {
            let top = if title.is_some() { 0.0 } else { CALLOUT_PAD_PT };
            self.flow_as(&words(runs, false, false), tl, tr, body, None, Some(Shade { top, ..shade }));
        }
        self.y -= body * super::AFTER;
    }

    /// A row of figures, each on a card of the accent's tint: the figure big
    /// in the accent, what it counts small under it.
    pub(super) fn stats(&mut self, stats: &[Stat]) {
        if stats.is_empty() {
            return;
        }
        let (left, right) = self.edges();
        let n = stats.len() as f32;
        let card_w = (right - left - STAT_GAP_PT * (n - 1.0)) / n;
        let room = card_w - 2.0 * STAT_PAD_PT;
        let (accent, muted, card) = (rgb_of(&self.look.accent), rgb_of(&self.look.muted), rgb_of(&self.look.card));
        let cards: Vec<(Lines, Lines)> = stats
            .iter()
            .map(|s| {
                let value = lines_of(&said(&s.value, true, accent), room, STAT_VALUE_PT, STAT_VALUE_PT * SPACE);
                let label = lines_of(&said(&s.label.to_uppercase(), false, muted), room, STAT_LABEL_PT, STAT_LABEL_PT * SPACE);
                (value, label)
            })
            .collect();
        let tall = cards.iter().map(|(v, l)| v.len().max(1) as f32 * STAT_VALUE_PT * LEADING + l.len() as f32 * STAT_LABEL_PT * LEADING).fold(0.0, f32::max) + 2.0 * STAT_PAD_PT;
        self.room(tall);
        let top = self.y;
        for (i, (value, label)) in cards.iter().enumerate() {
            let x = left + i as f32 * (card_w + STAT_GAP_PT);
            self.fill(card, x, top - tall, card_w, tall);
            let mut y = top - STAT_PAD_PT;
            for (lines, size) in [(value, STAT_VALUE_PT), (label, STAT_LABEL_PT)] {
                for line in lines {
                    y -= size * LEADING;
                    self.centred(line, x, x + card_w, y + size * LIFT, size);
                }
            }
        }
        self.y = top - tall - STAT_AFTER_PT;
    }

    /// A line of words centred between `x0` and `x1`, set on `y`.
    fn centred(&mut self, line: &[Piece], x0: f32, x1: f32, y: f32, size: f32) {
        let space = size * SPACE;
        let mut x = x0 + (x1 - x0 - line_width(line, size)).max(0.0) / 2.0;
        for w in line {
            if w.text.starts_with('\u{0}') {
                x -= space;
            }
            self.put(w, x, y, size);
            x += width(w, size) + space;
        }
    }

    /// The contents: a heading, then each heading of the document stepped
    /// in by its level, the page it lands on after a line of dots.
    pub(super) fn contents(&mut self, entries: &[(u8, String)]) {
        let (left, right) = self.edges();
        let body = self.look.body_pt;
        let (accent, muted, ink) = (rgb_of(&self.look.accent), rgb_of(&self.look.muted), self.ink());
        if !self.now.is_empty() {
            self.y -= TOC_BEFORE_PT;
        }
        self.room(TOC_HEADING_PT * LEADING + body * LEADING);
        self.flow(&said("Contents", true, accent), left, right, TOC_HEADING_PT);
        self.y -= TOC_HEADING_AFTER_PT;
        for (i, (level, text)) in entries.iter().enumerate() {
            let at = left + TOC_INDENT_PT * f32::from(level.saturating_sub(1));
            let end = right - TOC_NUMBER_ROOM_PT;
            let colour = if *level >= 3 { muted } else { ink };
            let ws = said(text, *level == 1, colour);
            self.flow(&ws, at, end, body);
            let Some(page) = self.toc_pages.get(i).copied() else {
                self.y -= TOC_AFTER_PT;
                continue;
            };
            let last = lines_of(&ws, end - at, body, body * SPACE).pop().unwrap_or_default();
            let words_end = at + line_width(&last, body).max(0.0);
            let number = Piece { text: page.to_string(), font: if *level == 1 { "F2" } else { "F1" }, colour: Some(colour), ..Piece::default() };
            let number_at = right - width(&number, body);
            let y = self.y;
            self.put(&number, number_at, y, body);
            self.dots(muted, words_end + DOT_GAP_PT, number_at - DOT_GAP_PT, y + DOT_PT);
            self.y -= TOC_AFTER_PT;
        }
        self.y -= body * super::AFTER;
    }

    /// A row of dots from `x0` to `x1`, a contents line's leader.
    fn dots(&mut self, (r, g, b): Rgb, x0: f32, x1: f32, y: f32) {
        if x1 > x0 {
            self.now.extend_from_slice(format!("q {DOT_PT:.2} w 1 J [0 {DOT_STEP_PT:.1}] 0 d {r:.3} {g:.3} {b:.3} RG {x0:.1} {y:.1} m {x1:.1} {y:.1} l S Q\n").as_bytes());
        }
    }

    /// A table in the design's style: its heading row on the accent (or its
    /// own colour) in white and repeated on each page it runs onto, banded
    /// rows, lines between rows or round every cell, figures set right.
    pub(super) fn table(&mut self, rows: &[Vec<Vec<Run>>], header: Option<&str>, style: Option<TableStyle>) {
        let style = style.unwrap_or_default();
        let head_hex = match style {
            TableStyle::Plain => header.and_then(media::hex),
            _ => header.and_then(media::hex).or_else(|| Some(self.look.accent.clone())),
        };
        let head_fill = head_hex.as_deref().and_then(media::rgb);
        let white = head_hex.as_deref().is_some_and(media::dark);
        let band = (style == TableStyle::Striped).then(|| rgb_of(&self.look.band));
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let (left, right) = self.edges();
        let col = (right - left) / cols as f32;
        let size = self.look.body_pt;
        let set_right = crate::artifact::ooxml::word::set_right(rows);
        let laid: Vec<Row> = rows
            .iter()
            .enumerate()
            .map(|(n, row)| {
                let head = n == 0;
                let cells: Vec<(Lines, bool)> = (0..cols)
                    .map(|c| {
                        let cell = row.get(c).map_or(&[][..], Vec::as_slice);
                        let ws = words(cell, head, false);
                        let ws = if head && white { tint(ws, WHITE) } else { ws };
                        (lines_of(&ws, col - 2.0 * CELL_PAD_PT, size, size * SPACE), set_right[n][c])
                    })
                    .collect();
                let tall = cells.iter().map(|(l, _)| l.len()).max().unwrap_or(1).max(1) as f32 * size * LEADING + 2.0 * CELL_PAD_PT;
                let fill = if head { head_fill } else { band.filter(|_| n % 2 == 0) };
                Row { cells, tall, fill }
            })
            .collect();
        for (n, row) in laid.iter().enumerate() {
            let page = self.done.len();
            self.room(row.tall);
            if n > 0 && self.done.len() != page {
                if let Some(head) = laid.first() {
                    self.row(head, style, col, size);
                }
            }
            self.row(row, style, col, size);
        }
        if style == TableStyle::Striped {
            let y = self.y;
            self.line(rgb_of(&self.look.accent), TABLE_EDGE_PT, left, right, y);
        }
        self.y -= size * super::AFTER;
    }

    /// One row of a table, from the current y down.
    fn row(&mut self, row: &Row, style: TableStyle, col: f32, size: f32) {
        let (left, right) = self.edges();
        let line = rgb_of(&self.look.line);
        let top = self.y;
        let foot = top - row.tall;
        if let Some(c) = row.fill {
            self.fill(c, left, foot, right - left, row.tall);
        }
        for (c, (lines, figure)) in row.cells.iter().enumerate() {
            let x = left + c as f32 * col;
            let mut y = top - CELL_PAD_PT;
            for l in lines {
                y -= size * LEADING;
                let mut lx = if *figure { x + col - CELL_PAD_PT - line_width(l, size) } else { x + CELL_PAD_PT };
                for w in l {
                    if w.text.starts_with('\u{0}') {
                        lx -= size * SPACE;
                    }
                    self.put(w, lx, y + size * LIFT, size);
                    lx += width(w, size) + size * SPACE;
                }
            }
            if style == TableStyle::Grid {
                let (r, g, b) = line;
                self.now.extend_from_slice(format!("q {TABLE_LINE_PT:.2} w {r:.3} {g:.3} {b:.3} RG {x:.1} {foot:.1} {col:.1} {:.1} re S Q\n", row.tall).as_bytes());
            }
        }
        match style {
            TableStyle::Striped => self.line(line, TABLE_LINE_PT, left, right, top),
            TableStyle::Plain => self.line(line, TABLE_LINE_PT, left, right, foot),
            TableStyle::Grid => {}
        }
        self.y = foot;
    }

    /// A page's header and footer: the header line, right, with a rule
    /// under it on every page after the first; the footer's words, left, and
    /// "Page N of M", right, on every page but a title's first one.
    pub(super) fn furniture(&mut self, page: usize, total: usize, opens_with_title: bool) {
        let (left, right) = self.edges();
        let muted = rgb_of(&self.look.muted);
        let from_edge = self.look.header_twips() as f32 / TWIPS_PER_PT;
        if page > 1 {
            if let Some(h) = self.look.header.clone() {
                let y = self.height - from_edge - FURNITURE_PT;
                let ws = said(&h, false, muted);
                let x = right - line_width(&ws, FURNITURE_PT);
                self.set(&ws, x.max(left), y);
                let line = rgb_of(&self.look.line);
                self.line(line, TABLE_LINE_PT, left, right, y - HEADER_RULE_GAP_PT);
            }
        }
        if page == 1 && opens_with_title {
            return;
        }
        if let Some(f) = self.look.footer.clone() {
            self.set(&said(&f, false, muted), left, from_edge);
        }
        if self.look.numbers {
            let ws = said(&format!("Page {page} of {total}"), false, muted);
            let x = right - line_width(&ws, FURNITURE_PT);
            self.set(&ws, x, from_edge);
        }
    }

    /// Words set on one line from `x`, at the header and footer's size.
    fn set(&mut self, ws: &[Piece], mut x: f32, y: f32) {
        for w in ws {
            self.put(w, x, y, FURNITURE_PT);
            x += width(w, FURNITURE_PT) + FURNITURE_PT * SPACE;
        }
    }
}

/// Words broken into lines.
type Lines = Vec<Vec<Piece>>;

/// A table's row laid out: each cell's lines and whether it is a figure,
/// its height and the colour behind it.
struct Row {
    cells: Vec<(Lines, bool)>,
    tall: f32,
    fill: Option<Rgb>,
}
