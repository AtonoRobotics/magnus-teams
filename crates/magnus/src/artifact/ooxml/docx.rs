//! A Word document written from its parts (`word::Word`): headings,
//! paragraphs, lists, quotes, code, tables, rules, charts and links become
//! Word's own styles, numbering, tables and charts, so the file reads and
//! edits as one written in Word, and `word::read` reads it back the same.
use super::media::{self, PIXELS_PER_INCH};
use super::word::{Align, Block, Run, Word, BULLETS_NUM, MAX_IMAGE_WIDTH_IN, MAX_LIST_LEVEL};
use super::{rels, xml, zip, HEAD, REL};

pub const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// The text width of a Letter page with one-inch margins, in twentieths of a point.
const TEXT_WIDTH_TWIPS: usize = 9360;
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
#[derive(Default)]
struct Doc {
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

impl Doc {
    fn run_xml(&mut self, r: &Run) -> String {
        // In the order Word's schema keeps them: style, font, bold, italic,
        // strike, colour, size, underline, shading.
        let style = if r.code {
            r#"<w:rStyle w:val="CodeChar"/>"#
        } else if r.link.is_some() {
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
        match &r.link {
            Some(url) => {
                self.links.push(url.clone());
                format!(r#"<w:hyperlink r:id="rId{}">{run}</w:hyperlink>"#, FIRST_LINK_REL + self.links.len() - 1)
            }
            None => run,
        }
    }

    fn para(&mut self, props: &str, runs: &[Run]) {
        let inner: String = runs.iter().map(|r| self.run_xml(r)).collect();
        self.body.push_str(&format!("<w:p><w:pPr>{props}</w:pPr>{inner}</w:p>"));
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

    fn table(&mut self, rows: &[Vec<Vec<Run>>], header: Option<&str>) {
        let header = header.and_then(media::hex);
        let white = header.as_deref().is_some_and(media::dark);
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let width = TEXT_WIDTH_TWIPS / cols;
        let grid: String = (0..cols).map(|_| format!(r#"<w:gridCol w:w="{width}"/>"#)).collect();
        let mut t = format!(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>"#);
        for (n, row) in rows.iter().enumerate() {
            t.push_str(if n == 0 { "<w:tr><w:trPr><w:tblHeader/></w:trPr>" } else { "<w:tr>" });
            for c in 0..cols {
                let cell = row.get(c).map_or(&[][..], Vec::as_slice);
                let head = n == 0;
                let colour = |r: &Run| if head && white && r.color.is_none() { Some("#FFFFFF".to_string()) } else { r.color.clone() };
                let inner: String = cell.iter().map(|r| self.run_xml(&Run { bold: r.bold || head, color: colour(r), ..r.clone() })).collect();
                let shade = header.as_deref().filter(|_| head).map(|c| format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{c}"/>"#)).unwrap_or_default();
                t.push_str(&format!(r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{shade}</w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr>{inner}</w:p></w:tc>"#));
            }
            t.push_str("</w:tr>");
        }
        t.push_str("</w:tbl>");
        self.body.push_str(&t);
    }

    fn block(&mut self, b: &Block, last_ordered: &mut Option<usize>) {
        if !matches!(b, Block::Item { .. }) {
            *last_ordered = None;
        }
        match b {
            Block::Heading { level, runs, align } => self.placed(&format!("Heading{}", level.clamp(&1, &6)), runs, *align, None),
            Block::Para { runs, align, fill } => self.placed("Normal", runs, *align, fill.as_deref()),
            Block::Quote { runs } => self.styled("Quote", runs),
            Block::Rule => self.body.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr></w:pPr></w:p>"#),
            Block::Code { lines } => {
                for l in lines {
                    let r = format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, text_of(l));
                    self.body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>{r}</w:p>"#));
                }
            }
            Block::Table { rows, header } => self.table(rows, header.as_deref()),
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
        self.charts.push(part.to_string());
        self.drawings += 1;
        let (n, id) = (self.charts.len(), self.drawings);
        self.body.push_str(&format!(
            r#"<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{CHART_WIDTH_EMU}" cy="{CHART_HEIGHT_EMU}"/><wp:docPr id="{id}" name="Chart {n}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rIdChart{n}"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        ));
    }
}

fn styles() -> String {
    let heading = |n: usize, half_points: u32| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:color w:val="1F2937"/><w:sz w:val="{half_points}"/></w:rPr></w:style>"#,
            n - 1
        )
    };
    let headings: String = [(1, 36), (2, 30), (3, 26), (4, 24), (5, 22), (6, 22)].iter().map(|(n, s)| heading(*n, *s)).collect();
    format!(
        r#"{HEAD}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{headings}<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="CBD5E1"/></w:pBdr><w:ind w:left="360"/></w:pPr><w:rPr><w:i/><w:color w:val="475569"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="200"/></w:pPr><w:rPr><w:i/><w:color w:val="4B5563"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style><w:style w:type="character" w:styleId="CodeChar"><w:name w:val="Code Char"/><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:left w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:right w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/></w:tblBorders><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#
    )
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

/// The Word file titled `title` holding `word`.
pub fn docx(title: &str, word: &Word) -> Vec<u8> {
    let mut doc = Doc::default();
    let mut last_ordered = None;
    for b in &word.blocks {
        doc.block(b, &mut last_ordered);
    }
    let body = format!(
        r#"{HEAD}<w:document xmlns:w="{W}" xmlns:r="{REL}" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body>{}<w:p/><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        doc.body
    );
    let links: String = doc
        .links
        .iter()
        .enumerate()
        .map(|(i, url)| format!(r#"<Relationship Id="rId{}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#, FIRST_LINK_REL + i, xml(url)))
        .chain((1..=doc.charts.len()).map(|n| format!(r#"<Relationship Id="rIdChart{n}" Type="{REL}/chart" Target="charts/chart{n}.xml"/>"#)))
        .chain(doc.images.iter().enumerate().map(|(i, (k, _))| format!(r#"<Relationship Id="rIdImg{n}" Type="{REL}/image" Target="media/image{n}.{}"/>"#, k.ext(), n = i + 1)))
        .collect();
    let doc_rels = rels(&[("styles", "styles.xml".into()), ("numbering", "numbering.xml".into())]).replace("</Relationships>", &format!("{links}</Relationships>"));
    let chart_types: String = (1..=doc.charts.len()).map(|n| format!(r#"<Override PartName="/word/charts/chart{n}.xml" ContentType="{}"/>"#, super::chart::CHART_TYPE)).collect();
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>{chart_types}</Types>"#
    );
    let root = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
    );
    let core = format!(
        r#"{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>Magnus</dc:creator></cp:coreProperties>"#,
        text_of(title)
    );
    let charts = doc.charts.iter().enumerate().map(|(i, x)| (format!("word/charts/chart{}.xml", i + 1), x.clone().into_bytes()));
    let images = doc.images.iter().enumerate().map(|(i, (k, b))| (format!("word/media/image{}.{}", i + 1, k.ext()), b.clone()));
    let parts: Vec<(String, Vec<u8>)> = [
        ("[Content_Types].xml".into(), types),
        ("_rels/.rels".into(), root),
        ("docProps/core.xml".into(), core),
        ("word/document.xml".into(), body),
        ("word/_rels/document.xml.rels".into(), doc_rels),
        ("word/styles.xml".into(), styles()),
        ("word/numbering.xml".into(), numbering(doc.ordered_lists)),
    ]
    .into_iter()
    .map(|(name, text): (String, String)| (name, text.into_bytes()))
    .chain(charts)
    .chain(images)
    .collect();
    zip(&parts)
}

#[cfg(test)]
#[path = "docx_tests.rs"]
mod tests;
