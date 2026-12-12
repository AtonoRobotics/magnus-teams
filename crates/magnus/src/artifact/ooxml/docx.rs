//! A Word document written from its parts (`word::Word`) in its design
//! (`word_theme`): headings, paragraphs, lists, quotes, code, tables, rules,
//! charts, links, its title, callouts, stats and contents become Word's own
//! styles (`docx_style`), numbering, tables, fields and charts, with a
//! header and numbered footer, so the file reads and edits as one written in
//! Word, and `word::read` reads it back the same.
use super::docx_style;
use super::media::{self, PIXELS_PER_INCH};
use super::word::{Align, Block, Run, Stat, Word, BULLETS_NUM, MAX_IMAGE_WIDTH_IN, MAX_LIST_LEVEL};
use super::word_theme::{Look, TableStyle, Tone, MARGIN_TWIPS};
use super::{rels, xml, zip, HEAD, REL};

pub const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

pub(super) const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// The deepest heading the contents list.
const CONTENTS_LEVELS: u8 = 3;
/// How far down a cover page's title starts, in twips: two inches.
const COVER_DROP_TWIPS: u32 = 2880;
/// The first relationship id a link takes: styles and numbering come first.
const FIRST_LINK_REL: usize = 3;
/// A chart drawn across the text width (6.5 in), 3.5 in high.
const CHART_WIDTH_EMU: u64 = 5_943_600;
const CHART_HEIGHT_EMU: u64 = 3_200_400;
/// DrawingML's units (EMUs) in an inch.
const EMU_PER_INCH: f32 = 914_400.0;
/// The padding a shaded paragraph's colour reaches past its words, in points.
const FILL_PAD_PT: u32 = 6;

/// Text Word keeps as written: XML's escapes, and no character XML forbids.
fn text_of(s: &str) -> String {
    let kept: String = s.chars().filter(|c| matches!(c, '\t' | '\n' | '\r') || *c >= ' ').collect();
    xml(&kept)
}

/// A document being written: its body and the links its parts point to.
struct Doc {
    look: Look,
    /// The headings the contents list: their level and words, each marked `_Toc{n}`.
    heads: Vec<(u8, String)>,
    /// Headings marked so far, and whether the document lists them.
    marked: usize,
    contents: bool,
    body: String,
    links: Vec<String>,
    /// Chart parts, word/charts/chart{n}.xml, related as rIdChart{n}.
    charts: Vec<String>,
    /// Pictures, word/media/image{n}.{ext}, related as rIdImg{n}.
    images: Vec<(media::Kind, Vec<u8>)>,
    /// Charts and pictures drawn so far, each numbered for Word.
    drawings: usize,
    ordered_lists: usize,
}

/// Only safe external link schemes are emitted into `.rels`.
fn safe_link(u: &str) -> bool {
    let t = u.trim().to_ascii_lowercase();
    t.starts_with("http://") || t.starts_with("https://") || t.starts_with("mailto:")
}

impl Doc {
    fn run_xml(&mut self, r: &Run) -> String {
        let valid_link = r.link.as_deref().map(str::trim).filter(|u| safe_link(u));
        // In the order Word's schema keeps them: style, font, bold, italic,
        // strike, colour, size, underline, shading.
        let style = if r.code {
            r#"<w:rStyle w:val="CodeChar"/>"#
        } else if valid_link.is_some() {
            r#"<w:rStyle w:val="Hyperlink"/>"#
        } else {
            ""
        };
        let font = r.font.as_deref().map(str::trim).filter(|f| !f.is_empty()).map(|f| format!(r#"<w:rFonts w:ascii="{0}" w:hAnsi="{0}" w:cs="{0}"/>"#, xml(f))).unwrap_or_default();
        let on = |yes: bool, tag: &'static str| if yes { tag } else { "" };
        let colour = r.color.as_deref().and_then(media::hex).map(|c| format!(r#"<w:color w:val="{c}"/>"#)).unwrap_or_default();
        let size = r.size.map(|s| (s * 2.0).round() as u32).map(|h| format!(r#"<w:sz w:val="{h}"/><w:szCs w:val="{h}"/>"#)).unwrap_or_default();
        let shade = r.highlight.as_deref().and_then(media::hex).map(|c| format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{c}"/>"#)).unwrap_or_default();
        let props = format!(
            "{style}{font}{}{}{}{colour}{size}{}{shade}",
            on(r.bold, "<w:b/>"),
            on(r.italic, "<w:i/>"),
            on(r.strike, "<w:strike/>"),
            on(r.underline, r#"<w:u w:val="single"/>"#)
        );
        let run = format!(r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#, text_of(&r.text));
        match valid_link {
            Some(url) => {
                self.links.push(url.to_string());
                format!(r#"<w:hyperlink r:id="rId{}">{run}</w:hyperlink>"#, FIRST_LINK_REL + self.links.len() - 1)
            }
            None => run,
        }
    }

    fn para(&mut self, props: &str, runs: &[Run]) {
        let inner: String = runs.iter().map(|r| self.run_xml(r)).collect();
        self.body.push_str(&format!("<w:p><w:pPr>{props}</w:pPr>{inner}</w:p>"));
    }

    /// A paragraph of plain words in a style, with more of its properties.
    fn words(&mut self, style: &str, more: &str, text: &str) {
        self.body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>{more}</w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, text_of(text)));
    }

    /// A heading, marked for the contents when they list it.
    fn heading(&mut self, level: u8, runs: &[Run], align: Option<Align>) {
        let level = level.clamp(1, 6);
        let start = self.body.len();
        self.placed(&format!("Heading{level}"), runs, align, None);
        if self.contents && level <= CONTENTS_LEVELS {
            let n = self.marked;
            self.marked += 1;
            if let Some(at) = self.body[start..].find("</w:pPr>").map(|i| start + i + "</w:pPr>".len()) {
                self.body.insert_str(at, &format!(r#"<w:bookmarkStart w:id="{n}" w:name="_Toc{n}"/><w:bookmarkEnd w:id="{n}"/>"#));
            }
        }
    }

    /// The title, its subtitle and who and when, over the accent's line; a cover ends its page.
    fn title(&mut self, title: &str, subtitle: Option<&str>, meta: Option<&str>, cover: bool) {
        let drop = if cover { format!(r#"<w:spacing w:before="{COVER_DROP_TWIPS}"/>"#) } else { String::new() };
        self.words("Title", &drop, title);
        if let Some(s) = subtitle.filter(|s| !s.trim().is_empty()) {
            self.words("Subtitle", "", s);
        }
        if let Some(m) = meta.filter(|m| !m.trim().is_empty()) {
            self.words("DocMeta", "", m);
        }
        self.body.push_str(r#"<w:p><w:pPr><w:pStyle w:val="TitleRule"/></w:pPr></w:p>"#);
        if cover {
            self.page_break();
        }
    }

    fn page_break(&mut self) {
        self.body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
    }

    /// A callout: its title over its words in one box of its tone.
    fn callout(&mut self, tone: Tone, title: Option<&str>, runs: &[Run]) {
        if let Some(t) = title.filter(|t| !t.trim().is_empty()) {
            self.words(&format!("Callout{}Title", tone.name()), "", t);
        }
        if !runs.is_empty() || title.is_none() {
            self.styled(&format!("Callout{}", tone.name()), runs);
        }
    }

    /// A row of figures, each on a card of the accent's tint.
    fn stats(&mut self, stats: &[Stat]) {
        let n = stats.len().max(1) as u32;
        let width = self.look.text_width_twips() / n;
        let card = self.look.card.clone();
        let grid: String = (0..n).map(|_| format!(r#"<w:gridCol w:w="{width}"/>"#)).collect();
        let cells: String = stats
            .iter()
            .map(|s| {
                let p = |style: &str, t: &str| format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, text_of(t));
                format!(
                    r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="{card}"/><w:vAlign w:val="center"/></w:tcPr>{}{}</w:tc>"#,
                    p("StatValue", &s.value),
                    p("StatLabel", &s.label)
                )
            })
            .collect();
        self.body.push_str(&format!(r#"<w:tbl><w:tblPr><w:tblStyle w:val="MagnusStats"/><w:tblW w:w="{}" w:type="dxa"/><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid><w:tr><w:trPr><w:cantSplit/></w:trPr>{cells}</w:tr></w:tbl><w:p><w:pPr><w:spacing w:after="120"/></w:pPr></w:p>"#, width * n));
    }

    /// The contents: Word's own field, its entries the headings, each a link to it.
    fn contents(&mut self) {
        let field = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
        let mut out = String::from(
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:pPr><w:pStyle w:val="TOCHeading"/></w:pPr><w:r><w:t>Contents</w:t></w:r></w:p>"#,
        );
        let start = format!(r#"{}<w:r><w:instrText xml:space="preserve"> TOC \o "1-{CONTENTS_LEVELS}" \h \z \u </w:instrText></w:r>{}"#, field("begin"), field("separate"));
        if self.heads.is_empty() {
            out.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr>{start}{}</w:p>"#, field("end")));
        }
        for (i, (level, words)) in self.heads.iter().enumerate() {
            let first = if i == 0 { start.as_str() } else { "" };
            let end = if i + 1 == self.heads.len() { field("end") } else { String::new() };
            out.push_str(&format!(
                r#"<w:p><w:pPr><w:pStyle w:val="TOC{level}"/></w:pPr>{first}<w:hyperlink w:anchor="_Toc{i}" w:history="1"><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:hyperlink>{end}</w:p>"#,
                text_of(words)
            ));
        }
        out.push_str("</w:sdtContent></w:sdt>");
        self.body.push_str(&out);
    }

    fn styled(&mut self, style: &str, runs: &[Run]) {
        self.para(&format!(r#"<w:pStyle w:val="{style}"/>"#), runs);
    }

    /// A paragraph of a style, placed and shaded as it asks.
    fn placed(&mut self, style: &str, runs: &[Run], align: Option<Align>, fill: Option<&str>) {
        let mut props = format!(r#"<w:pStyle w:val="{style}"/>"#);
        if let Some(c) = fill.and_then(media::hex) {
            // Word keeps a paragraph's properties in this order: borders, then shading, then alignment.
            let side = |s: &str| format!(r#"<w:{s} w:val="single" w:sz="4" w:space="{FILL_PAD_PT}" w:color="{c}"/>"#);
            props.push_str(&format!(r#"<w:pBdr>{}{}{}{}</w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{c}"/>"#, side("top"), side("left"), side("bottom"), side("right")));
            props.push_str(&format!(r#"<w:ind w:left="{0}" w:right="{0}"/>"#, FILL_PAD_PT * 20));
        }
        if let Some(a) = align {
            props.push_str(&format!(r#"<w:jc w:val="{}"/>"#, a.word()));
        }
        self.para(&props, runs);
    }

    /// A picture, set inline at its width (its own size, fitted to the page,
    /// when none is given), with its caption under it.
    fn image(&mut self, src: &str, width: Option<f32>, align: Option<Align>, caption: Option<&str>) {
        let Ok((kind, bytes)) = media::of_url(src) else { return };
        let Some((px_w, px_h)) = media::pixels(&bytes) else { return };
        let inches = width.unwrap_or(px_w as f32 / PIXELS_PER_INCH).clamp(0.1, MAX_IMAGE_WIDTH_IN);
        let (cx, cy) = ((inches * EMU_PER_INCH) as u64, (inches * EMU_PER_INCH * px_h as f32 / px_w as f32) as u64);
        self.images.push((kind, bytes));
        self.drawings += 1;
        let (n, id) = (self.images.len(), self.drawings);
        let descr = xml(caption.unwrap_or(""));
        let jc = align.map(|a| format!(r#"<w:jc w:val="{}"/>"#, a.word())).unwrap_or_default();
        let keep = if caption.is_some() { "<w:keepNext/>" } else { "" };
        self.body.push_str(&format!(
            r#"<w:p><w:pPr>{keep}<w:spacing w:after="120"/>{jc}</w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Picture {n}" descr="{descr}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a="{A}" noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic xmlns:a="{A}"><a:graphicData uri="{PIC}"><pic:pic xmlns:pic="{PIC}"><pic:nvPicPr><pic:cNvPr id="{id}" name="image{n}.{ext}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg{n}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
            A = "http://schemas.openxmlformats.org/drawingml/2006/main",
            PIC = "http://schemas.openxmlformats.org/drawingml/2006/picture",
            ext = kind.ext(),
        ));
        if let Some(c) = caption.filter(|c| !c.is_empty()) {
            self.placed("Caption", &[Run { text: c.to_string(), ..Run::default() }], align, None);
        }
    }

    /// A table in the design's style: its heading row on the accent (or
    /// its own colour) in white, banded rows, figures set right.
    fn table(&mut self, rows: &[Vec<Vec<Run>>], header: Option<&str>, style: Option<TableStyle>) {
        let style = style.unwrap_or_default();
        let header = match style {
            TableStyle::Plain => header.and_then(media::hex),
            _ => header.and_then(media::hex).or_else(|| Some(self.look.accent.clone())),
        };
        let white = header.as_deref().is_some_and(media::dark);
        let band = (style == TableStyle::Striped).then(|| self.look.band.clone());
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let width = self.look.text_width_twips() as usize / cols;
        let id = match style {
            TableStyle::Striped => "MagnusTable",
            TableStyle::Grid => "MagnusGrid",
            TableStyle::Plain => "MagnusPlain",
        };
        let grid: String = (0..cols).map(|_| format!(r#"<w:gridCol w:w="{width}"/>"#)).collect();
        let mut t = format!(r#"<w:tbl><w:tblPr><w:tblStyle w:val="{id}"/><w:tblW w:w="{}" w:type="dxa"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>"#, width * cols);
        let right = super::word::set_right(rows);
        for (n, (row, right)) in rows.iter().zip(&right).enumerate() {
            let head = n == 0;
            t.push_str(if head { "<w:tr><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>" } else { "<w:tr><w:trPr><w:cantSplit/></w:trPr>" });
            for (c, &right) in right.iter().enumerate().take(cols) {
                let cell = row.get(c).map_or(&[][..], Vec::as_slice);
                let colour = |r: &Run| if head && white && r.color.is_none() { Some("#FFFFFF".to_string()) } else { r.color.clone() };
                let inner: String = cell.iter().map(|r| self.run_xml(&Run { bold: r.bold || head, color: colour(r), ..r.clone() })).collect();
                let fill = if head { header.clone() } else { band.clone().filter(|_| n % 2 == 0) };
                let shade = fill.map(|c| format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{c}"/>"#)).unwrap_or_default();
                let jc = if right { r#"<w:jc w:val="right"/>"# } else { "" };
                t.push_str(&format!(r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{shade}<w:vAlign w:val="center"/></w:tcPr><w:p><w:pPr><w:spacing w:after="0"/>{jc}</w:pPr>{inner}</w:p></w:tc>"#));
            }
            t.push_str("</w:tr>");
        }
        t.push_str("</w:tbl>");
        self.body.push_str(&t);
        // Room after it, as after a paragraph.
        self.body.push_str(r#"<w:p><w:pPr><w:spacing w:after="80"/></w:pPr></w:p>"#);
    }

    fn block(&mut self, b: &Block, last_ordered: &mut Option<usize>) {
        if !matches!(b, Block::Item { .. }) {
            *last_ordered = None;
        }
        match b {
            Block::Heading { level, runs, align } => self.heading(*level, runs, *align),
            Block::Para { runs, align, fill } => self.placed("Normal", runs, *align, fill.as_deref()),
            Block::Quote { runs } => self.styled("Quote", runs),
            Block::Rule => self.body.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr></w:pPr></w:p>"#),
            Block::Code { lines } => {
                for l in lines {
                    let r = format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, text_of(l));
                    self.body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>{r}</w:p>"#));
                }
            }
            Block::Table { rows, header, style } => self.table(rows, header.as_deref(), *style),
            Block::Title { title, subtitle, meta, cover } => self.title(title, subtitle.as_deref(), meta.as_deref(), *cover),
            Block::Callout { tone, title, runs } => self.callout(*tone, title.as_deref(), runs),
            Block::Stats { stats } => self.stats(stats),
            Block::Toc => self.contents(),
            Block::PageBreak => self.page_break(),
            Block::Image { src, width, align, caption } => self.image(src, *width, *align, caption.as_deref()),
            Block::Item { ordered, level, runs } => {
                let num = if *ordered {
                    *last_ordered.get_or_insert_with(|| {
                        self.ordered_lists += 1;
                        BULLETS_NUM + self.ordered_lists
                    })
                } else {
                    BULLETS_NUM
                };
                let level = (*level).min(MAX_LIST_LEVEL);
                self.para(&format!(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#), runs);
            }
            Block::Chart { part } => self.chart(part),
        }
    }

    /// A native chart, drawn inline across the text width.
    fn chart(&mut self, part: &str) {
        let lower = part.to_ascii_lowercase();
        if lower.contains("<!doctype") || lower.contains("<!entity") || !part.contains("<c:chartSpace") {
            return;
        }
        self.charts.push(part.to_string());
        self.drawings += 1;
        let (n, id) = (self.charts.len(), self.drawings);
        self.body.push_str(&format!(
            r#"<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{CHART_WIDTH_EMU}" cy="{CHART_HEIGHT_EMU}"/><wp:docPr id="{id}" name="Chart {n}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rIdChart{n}"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        ));
    }
}

/// Bullets for every unordered list; each ordered list numbers from 1.
fn numbering(ordered_lists: usize) -> String {
    let levels = |format: &str| -> String {
        (0..=usize::from(MAX_LIST_LEVEL))
            .map(|l| {
                let (fmt, text) = match format {
                    "bullet" => ("bullet", ["\u{2022}", "\u{25e6}", "\u{25aa}"][l % 3].to_string()),
                    _ => (["decimal", "lowerLetter", "lowerRoman"][l % 3], format!("%{}.", l + 1)),
                };
                format!(r#"<w:lvl w:ilvl="{l}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="360"/></w:pPr></w:lvl>"#, 720 * (l + 1))
            })
            .collect()
    };
    let ordered: String = (0..ordered_lists)
        .map(|n| format!(r#"<w:num w:numId="{}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#, BULLETS_NUM + 1 + n))
        .collect();
    format!(
        r#"{HEAD}<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>{}</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>{}</w:abstractNum><w:num w:numId="{BULLETS_NUM}"><w:abstractNumId w:val="0"/></w:num>{ordered}</w:numbering>"#,
        levels("bullet"),
        levels("decimal")
    )
}

/// The Word file titled `title` holding `word`, in its design.
pub fn docx(title: &str, word: &Word) -> Vec<u8> {
    let theme = word.theme.clone().unwrap_or_default();
    let look = theme.look(title);
    let contents = word.blocks.iter().any(|b| matches!(b, Block::Toc));
    let heads = if contents {
        word.blocks
            .iter()
            .filter_map(|b| match b {
                Block::Heading { level, runs, .. } if (1..=CONTENTS_LEVELS).contains(level) => Some((*level, runs.iter().map(|r| r.text.as_str()).collect::<String>())),
                _ => None,
            })
            .collect()
    } else {
        vec![]
    };
    let mut doc = Doc { look: look.clone(), heads, marked: 0, contents, body: String::new(), links: vec![], charts: vec![], images: vec![], drawings: 0, ordered_lists: 0 };
    let mut last_ordered = None;
    for b in &word.blocks {
        doc.block(b, &mut last_ordered);
    }
    let header = docx_style::header(&look);
    let footer = docx_style::footer(&look);
    let custom = word.theme.as_ref().and_then(docx_style::custom);
    // A document that opens on its title has no header or footer on that page.
    let first_page = matches!(word.blocks.first(), Some(Block::Title { .. }));
    let (w, h) = look.page_twips;
    let orient = if w > h { r#" w:orient="landscape""# } else { "" };
    let refs = header.as_ref().map(|_| r#"<w:headerReference w:type="default" r:id="rIdHeader"/>"#).unwrap_or_default().to_string()
        + footer.as_ref().map(|_| r#"<w:footerReference w:type="default" r:id="rIdFooter"/>"#).unwrap_or_default();
    let body = format!(
        r#"{HEAD}<w:document xmlns:w="{W}" xmlns:r="{REL}" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body>{}<w:p/><w:sectPr>{refs}<w:pgSz w:w="{w}" w:h="{h}"{orient}/><w:pgMar w:top="{m}" w:right="{m}" w:bottom="{m}" w:left="{m}" w:header="{hd}" w:footer="{hd}" w:gutter="0"/>{}</w:sectPr></w:body></w:document>"#,
        doc.body,
        if first_page { "<w:titlePg/>" } else { "" },
        m = MARGIN_TWIPS,
        hd = look.header_twips(),
    );
    let links: String = doc
        .links
        .iter()
        .enumerate()
        .map(|(i, url)| format!(r#"<Relationship Id="rId{}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#, FIRST_LINK_REL + i, xml(url)))
        .chain((1..=doc.charts.len()).map(|n| format!(r#"<Relationship Id="rIdChart{n}" Type="{REL}/chart" Target="charts/chart{n}.xml"/>"#)))
        .chain(doc.images.iter().enumerate().map(|(i, (k, _))| format!(r#"<Relationship Id="rIdImg{n}" Type="{REL}/image" Target="media/image{n}.{}"/>"#, k.ext(), n = i + 1)))
        .chain(header.as_ref().map(|_| format!(r#"<Relationship Id="rIdHeader" Type="{REL}/header" Target="header1.xml"/>"#)))
        .chain(footer.as_ref().map(|_| format!(r#"<Relationship Id="rIdFooter" Type="{REL}/footer" Target="footer1.xml"/>"#)))
        .collect();
    let doc_rels = rels(&[("styles", "styles.xml".into()), ("numbering", "numbering.xml".into())]).replace("</Relationships>", &format!("{links}</Relationships>"));
    let chart_types: String = (1..=doc.charts.len()).map(|n| format!(r#"<Override PartName="/word/charts/chart{n}.xml" ContentType="{}"/>"#, super::chart::CHART_TYPE)).collect();
    let part_types = [
        header.as_ref().map(|_| r#"<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>"#),
        footer.as_ref().map(|_| r#"<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>"#),
        custom.as_ref().map(|_| r#"<Override PartName="/docProps/custom.xml" ContentType="application/vnd.openxmlformats-officedocument.custom-properties+xml"/>"#),
    ]
    .into_iter()
    .flatten()
    .collect::<String>();
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>{chart_types}{part_types}</Types>"#
    );
    let custom_rel = if custom.is_some() {
        r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties" Target="docProps/custom.xml"/>"#
    } else {
        ""
    };
    let root = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>{custom_rel}</Relationships>"#
    );
    let core = format!(
        r#"{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>Magnus</dc:creator></cp:coreProperties>"#,
        text_of(title)
    );
    let charts = doc.charts.iter().enumerate().map(|(i, x)| (format!("word/charts/chart{}.xml", i + 1), x.clone().into_bytes()));
    let images = doc.images.iter().enumerate().map(|(i, (k, b))| (format!("word/media/image{}.{}", i + 1, k.ext()), b.clone()));
    let extra =
        [("word/header1.xml", header), ("word/footer1.xml", footer), ("docProps/custom.xml", custom)].into_iter().filter_map(|(n, x)| x.map(|x| (n.to_string(), x.into_bytes())));
    let parts: Vec<(String, Vec<u8>)> = [
        ("[Content_Types].xml".into(), types),
        ("_rels/.rels".into(), root),
        ("docProps/core.xml".into(), core),
        ("word/document.xml".into(), body),
        ("word/_rels/document.xml.rels".into(), doc_rels),
        ("word/styles.xml".into(), docx_style::styles(&look)),
        ("word/numbering.xml".into(), numbering(doc.ordered_lists)),
    ]
    .into_iter()
    .map(|(name, text): (String, String)| (name, text.into_bytes()))
    .chain(charts)
    .chain(images)
    .chain(extra)
    .collect();
    zip(&parts)
}

#[cfg(test)]
#[path = "docx_tests.rs"]
mod tests;
