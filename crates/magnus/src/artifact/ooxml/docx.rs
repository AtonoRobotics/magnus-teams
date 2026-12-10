//! A Word document written from its parts (`word::Word`): headings,
//! paragraphs, lists, quotes, code, tables, rules, charts and links become
//! Word's own styles, numbering, tables and charts, so the file reads and
//! edits as one written in Word, and `word::read` reads it back the same.
use super::word::{Block, Run, Word, BULLETS_NUM, MAX_LIST_LEVEL};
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
        let mut props = String::new();
        if r.code {
            props.push_str(r#"<w:rStyle w:val="CodeChar"/>"#);
        } else if valid_link.is_some() {
            props.push_str(r#"<w:rStyle w:val="Hyperlink"/>"#);
        }
        if r.bold {
            props.push_str("<w:b/>");
        }
        if r.italic {
            props.push_str("<w:i/>");
        }
        if r.underline {
            props.push_str(r#"<w:u w:val="single"/>"#);
        }
        if r.strike {
            props.push_str("<w:strike/>");
        }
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

    fn styled(&mut self, style: &str, runs: &[Run]) {
        self.para(&format!(r#"<w:pStyle w:val="{style}"/>"#), runs);
    }

    fn table(&mut self, rows: &[Vec<Vec<Run>>]) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let width = TEXT_WIDTH_TWIPS / cols;
        let grid: String = (0..cols).map(|_| format!(r#"<w:gridCol w:w="{width}"/>"#)).collect();
        let mut t = format!(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>"#);
        for (n, row) in rows.iter().enumerate() {
            t.push_str(if n == 0 { "<w:tr><w:trPr><w:tblHeader/></w:trPr>" } else { "<w:tr>" });
            for c in 0..cols {
                let cell = row.get(c).map_or(&[][..], Vec::as_slice);
                let inner: String = cell.iter().map(|r| self.run_xml(&Run { bold: r.bold || n == 0, ..r.clone() })).collect();
                t.push_str(&format!(r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/></w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr>{inner}</w:p></w:tc>"#));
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
            Block::Heading { level, runs } => self.styled(&format!("Heading{}", level.clamp(&1, &6)), runs),
            Block::Para { runs } => self.styled("Normal", runs),
            Block::Quote { runs } => self.styled("Quote", runs),
            Block::Rule => self.body.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr></w:pPr></w:p>"#),
            Block::Code { lines } => {
                for l in lines {
                    let r = format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, text_of(l));
                    self.body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>{r}</w:p>"#));
                }
            }
            Block::Table { rows } => self.table(rows),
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
        let n = self.charts.len();
        self.body.push_str(&format!(
            r#"<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{CHART_WIDTH_EMU}" cy="{CHART_HEIGHT_EMU}"/><wp:docPr id="{n}" name="Chart {n}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rIdChart{n}"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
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
        r#"{HEAD}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{headings}<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="CBD5E1"/></w:pBdr><w:ind w:left="360"/></w:pPr><w:rPr><w:i/><w:color w:val="475569"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style><w:style w:type="character" w:styleId="CodeChar"><w:name w:val="Code Char"/><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:left w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:right w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"/></w:tblBorders><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#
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
        .collect();
    let doc_rels = rels(&[("styles", "styles.xml".into()), ("numbering", "numbering.xml".into())]).replace("</Relationships>", &format!("{links}</Relationships>"));
    let chart_types: String = (1..=doc.charts.len()).map(|n| format!(r#"<Override PartName="/word/charts/chart{n}.xml" ContentType="{}"/>"#, super::chart::CHART_TYPE)).collect();
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>{chart_types}</Types>"#
    );
    let root = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
    );
    let core = format!(
        r#"{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>Magnus</dc:creator></cp:coreProperties>"#,
        text_of(title)
    );
    let charts = doc.charts.iter().enumerate().map(|(i, x)| (format!("word/charts/chart{}.xml", i + 1), x.clone()));
    let parts: Vec<(String, String)> = [
        ("[Content_Types].xml".into(), types),
        ("_rels/.rels".into(), root),
        ("docProps/core.xml".into(), core),
        ("word/document.xml".into(), body),
        ("word/_rels/document.xml.rels".into(), doc_rels),
        ("word/styles.xml".into(), styles()),
        ("word/numbering.xml".into(), numbering(doc.ordered_lists)),
    ]
    .into_iter()
    .chain(charts)
    .collect();
    zip(&parts)
}

#[cfg(test)]
#[path = "docx_tests.rs"]
mod tests;
