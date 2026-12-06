//! A Word document from an artifact's text: Markdown with magnus-ui blocks,
//! the same source the app draws. Headings, paragraphs, lists, quotes, code,
//! tables, rules and links become Word's own styles, numbering and tables,
//! so the file reads and edits as one written in Word. A magnus-ui block
//! becomes what it shows: a table for rows, lines for its words.
use super::{rels, xml, zip, HEAD, REL};
use serde_json::Value;

pub const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// The text width of a Letter page with one-inch margins, in twentieths of a point.
const TEXT_WIDTH_TWIPS: usize = 9360;
/// The deepest list level Word numbers.
const MAX_LIST_LEVEL: usize = 8;
/// The first relationship id a link takes: styles and numbering come first.
const FIRST_LINK_REL: usize = 3;
/// The bullet list's numbering; ordered lists take the ids after it.
const BULLETS_NUM: usize = 1;
/// A chart drawn across the text width (6.5 in), 3.5 in high.
const CHART_WIDTH_EMU: u64 = 5_943_600;
const CHART_HEIGHT_EMU: u64 = 3_200_400;

/// One block of the document, in order.
#[derive(Debug, PartialEq)]
enum Block {
    Heading(usize, String),
    Para(String),
    Item { ordered: bool, level: usize, text: String },
    Quote(String),
    Code(Vec<String>),
    Table(Vec<Vec<String>>),
    Rule,
    Ui(String),
}

fn heading(line: &str) -> Option<(usize, String)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[hashes..];
    ((1..=6).contains(&hashes) && rest.starts_with(' ')).then(|| (hashes, rest.trim().trim_end_matches('#').trim().to_string()))
}

fn item(line: &str) -> Option<(bool, usize, String)> {
    let indent = line.chars().take_while(|c| *c == ' ').count() + line.chars().take_while(|c| *c == '\t').count() * 4;
    let t = line.trim_start();
    let level = (indent / 2).min(MAX_LIST_LEVEL);
    for mark in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(mark) {
            return Some((false, level, rest.trim().to_string()));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let rest = &t[digits..];
    (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "))).then(|| (true, level, rest[2..].trim().to_string()))
}

fn is_rule(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.chars().all(|x| x.to_string() == *c))
}

fn cells(line: &str) -> Vec<String> {
    let t = line.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn is_separator(line: &str) -> bool {
    cells(line).iter().all(|c| !c.is_empty() && c.chars().all(|x| matches!(x, '-' | ':' | ' ')))
}

/// The text's blocks.
fn blocks(text: &str) -> Vec<Block> {
    let mut out = vec![];
    let mut para: Vec<String> = vec![];
    let flush = |para: &mut Vec<String>, out: &mut Vec<Block>| {
        if !para.is_empty() {
            out.push(Block::Para(para.join(" ")));
            para.clear();
        }
    };
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if let Some(info) = t.strip_prefix("```") {
            flush(&mut para, &mut out);
            let body: Vec<String> = lines.by_ref().take_while(|l| !l.trim_start().starts_with("```")).map(String::from).collect();
            out.push(if info.starts_with("magnus-ui") { Block::Ui(body.join("\n")) } else { Block::Code(body) });
        } else if t.is_empty() {
            flush(&mut para, &mut out);
        } else if let Some((n, h)) = heading(t) {
            flush(&mut para, &mut out);
            out.push(Block::Heading(n, h));
        } else if is_rule(t) {
            flush(&mut para, &mut out);
            out.push(Block::Rule);
        } else if t.starts_with('|') {
            flush(&mut para, &mut out);
            let mut rows = vec![cells(t)];
            while let Some(next) = lines.peek().map(|l| l.trim()).filter(|l| l.starts_with('|')) {
                if !is_separator(next) {
                    rows.push(cells(next));
                }
                lines.next();
            }
            out.push(Block::Table(rows));
        } else if let Some(q) = t.strip_prefix('>') {
            flush(&mut para, &mut out);
            let q = q.trim();
            // A callout's marker (`> [!TIP]`) is how the app draws it, not words.
            if !(q.starts_with("[!") && q.ends_with(']')) && !q.is_empty() {
                out.push(Block::Quote(q.to_string()));
            }
        } else if let Some((ordered, level, text)) = item(line) {
            flush(&mut para, &mut out);
            out.push(Block::Item { ordered, level, text });
        } else {
            para.push(t.to_string());
        }
    }
    flush(&mut para, &mut out);
    out
}

/// A run of text and how it looks.
#[derive(Default, Clone, Debug, PartialEq)]
struct Run {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<String>,
}

/// Markdown's inline marks: bold, italic, code, links and images (as their words).
fn runs(text: &str) -> Vec<Run> {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut now, mut bold, mut italic) = (vec![], String::new(), false, false);
    let push = |out: &mut Vec<Run>, now: &mut String, r: Run| {
        if !now.is_empty() {
            out.push(Run { text: std::mem::take(now), ..r });
        }
    };
    let find = |from: usize, what: &[char]| (from..chars.len().saturating_sub(what.len() - 1)).find(|i| chars[*i..*i + what.len()] == *what);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let style = Run { bold, italic, ..Run::default() };
        if c == '\\' && i + 1 < chars.len() {
            now.push(chars[i + 1]);
            i += 2;
        } else if c == '`' {
            if let Some(end) = find(i + 1, &['`']) {
                push(&mut out, &mut now, style.clone());
                out.push(Run { text: chars[i + 1..end].iter().collect(), code: true, ..style });
                i = end + 1;
            } else {
                now.push(c);
                i += 1;
            }
        } else if (c == '*' || c == '_') && chars.get(i + 1) == Some(&c) {
            push(&mut out, &mut now, style);
            bold = !bold;
            i += 2;
        } else if (c == '*' || c == '_') && (c == '*' || i == 0 || !chars[i - 1].is_alphanumeric()) && (italic || chars.get(i + 1).is_some_and(|n| !n.is_whitespace())) {
            push(&mut out, &mut now, style);
            italic = !italic;
            i += 1;
        } else if c == '[' || (c == '!' && chars.get(i + 1) == Some(&'[')) {
            let open = if c == '!' { i + 1 } else { i };
            let link = find(open + 1, &[']', '(']).and_then(|close| find(close + 2, &[')']).map(|end| (close, end)));
            match link {
                Some((close, end)) => {
                    push(&mut out, &mut now, style.clone());
                    let words: String = chars[open + 1..close].iter().collect();
                    let url: String = chars[close + 2..end].iter().collect();
                    let external = c != '!' && ["http://", "https://", "mailto:"].iter().any(|p| url.starts_with(p));
                    for mut r in runs(&words) {
                        r.bold |= bold;
                        r.italic |= italic;
                        r.link = external.then(|| url.clone());
                        out.push(r);
                    }
                    i = end + 1;
                }
                None => {
                    now.push(c);
                    i += 1;
                }
            }
        } else {
            now.push(c);
            i += 1;
        }
    }
    push(&mut out, &mut now, Run { bold, italic, ..Run::default() });
    out
}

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

impl Doc {
    fn run_xml(&mut self, r: &Run) -> String {
        let mut props = String::new();
        if r.code {
            props.push_str(r#"<w:rStyle w:val="CodeChar"/>"#);
        } else if r.link.is_some() {
            props.push_str(r#"<w:rStyle w:val="Hyperlink"/>"#);
        }
        if r.bold {
            props.push_str("<w:b/>");
        }
        if r.italic {
            props.push_str("<w:i/>");
        }
        let run = format!(r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#, text_of(&r.text));
        match &r.link {
            Some(url) => {
                self.links.push(url.clone());
                format!(r#"<w:hyperlink r:id="rId{}">{run}</w:hyperlink>"#, FIRST_LINK_REL + self.links.len() - 1)
            }
            None => run,
        }
    }

    fn para(&mut self, props: &str, text: &str) {
        let inner: String = runs(text).iter().map(|r| self.run_xml(r)).collect();
        self.body.push_str(&format!("<w:p><w:pPr>{props}</w:pPr>{inner}</w:p>"));
    }

    fn styled(&mut self, style: &str, text: &str) {
        self.para(&format!(r#"<w:pStyle w:val="{style}"/>"#), text);
    }

    fn table(&mut self, rows: &[Vec<String>]) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let width = TEXT_WIDTH_TWIPS / cols;
        let grid: String = (0..cols).map(|_| format!(r#"<w:gridCol w:w="{width}"/>"#)).collect();
        let mut t = format!(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>"#);
        for (n, row) in rows.iter().enumerate() {
            t.push_str(if n == 0 { "<w:tr><w:trPr><w:tblHeader/></w:trPr>" } else { "<w:tr>" });
            for c in 0..cols {
                let cell = row.get(c).map_or("", String::as_str);
                let inner: String = runs(cell).iter().map(|r| self.run_xml(&Run { bold: r.bold || n == 0, ..r.clone() })).collect();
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
            Block::Heading(n, h) => self.styled(&format!("Heading{n}"), h),
            Block::Para(p) => self.styled("Normal", p),
            Block::Quote(q) => self.styled("Quote", q),
            Block::Rule => self.body.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr></w:pPr></w:p>"#),
            Block::Code(lines) => {
                for l in lines {
                    let r = format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, text_of(l));
                    self.body.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>{r}</w:p>"#));
                }
            }
            Block::Table(rows) => self.table(rows),
            Block::Item { ordered, level, text } => {
                let num = if *ordered {
                    *last_ordered.get_or_insert_with(|| {
                        self.ordered_lists += 1;
                        BULLETS_NUM + self.ordered_lists
                    })
                } else {
                    BULLETS_NUM
                };
                self.para(&format!(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#), text);
            }
            Block::Ui(spec) => {
                let names = crate::ui::catalog::names();
                match crate::ui::spec::compile(spec, &names) {
                    Ok(components) => components.iter().for_each(|c| self.ui(c)),
                    Err(_) => self.block(&Block::Code(spec.lines().map(String::from).collect()), last_ordered),
                }
            }
        }
    }

    /// A native chart, drawn inline across the text width.
    fn chart(&mut self, chart: &super::chart::Chart) {
        self.charts.push(chart.xml());
        let n = self.charts.len();
        self.body.push_str(&format!(
            r#"<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{CHART_WIDTH_EMU}" cy="{CHART_HEIGHT_EMU}"/><wp:docPr id="{n}" name="Chart {n}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rIdChart{n}"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        ));
    }

    /// A magnus-ui component as what it shows: rows as a table, a list's
    /// items as bullets, and its words as lines.
    fn ui(&mut self, c: &Value) {
        if let Some(chart) = super::chart::Chart::of(c) {
            return self.chart(&chart);
        }
        let Some(o) = c.as_object() else {
            if let Some(s) = c.as_str() {
                self.styled("Normal", s);
            }
            return;
        };
        let words = |v: &Value| v.as_str().map(String::from).or_else(|| v.as_number().map(ToString::to_string));
        if let Some(t) = o.get("title").and_then(words) {
            self.para(r#"<w:pStyle w:val="Normal"/><w:keepNext/>"#, &format!("**{t}**"));
        }
        if let (Some(label), Some(value)) = (o.get("label").and_then(words), o.get("value").and_then(words)) {
            self.styled("Normal", &format!("{label}: **{value}**"));
        }
        let rows: Option<Vec<Vec<String>>> = o.get("rows").and_then(Value::as_array).map(|rows| {
            let line = |r: &Value| r.as_array().map_or_else(|| words(r).into_iter().collect(), |cells| cells.iter().map(|x| words(x).unwrap_or_else(|| x.to_string())).collect());
            let head: Vec<String> = o.get("columns").and_then(Value::as_array).map(|h| h.iter().filter_map(words).collect()).unwrap_or_default();
            (!head.is_empty()).then_some(head).into_iter().chain(rows.iter().map(line)).collect()
        });
        if let Some(rows) = rows.filter(|r| !r.is_empty()) {
            self.table(&rows);
        }
        for (k, v) in o {
            match (k.as_str(), v) {
                ("title" | "label" | "value" | "rows" | "columns" | "type" | "id" | "view" | "file" | "placeholder" | "tone" | "variant" | "icon" | "color", _) => {}
                ("items", Value::Array(items)) if items.iter().all(Value::is_string) => {
                    for i in items.iter().filter_map(Value::as_str) {
                        self.para(&format!(r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="{BULLETS_NUM}"/></w:numPr>"#), i);
                    }
                }
                (_, Value::String(s)) => self.styled("Normal", s),
                (_, Value::Array(a)) => a.iter().for_each(|x| self.ui(x)),
                (_, Value::Object(_)) => self.ui(v),
                _ => {}
            }
        }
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
        (0..=MAX_LIST_LEVEL)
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

/// The Word file for an artifact titled `title` whose source is `text`.
pub fn docx(title: &str, text: &str) -> Vec<u8> {
    let mut doc = Doc::default();
    let mut last_ordered = None;
    for b in blocks(text) {
        doc.block(&b, &mut last_ordered);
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
