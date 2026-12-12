//! A presentation as its parts, as PowerPoint holds one: a theme (its
//! colours and typefaces) and slides. A slide has a designed layout that
//! places what it holds: a title and subtitle, rich text (`Para`, runs as a
//! Word document has them), a second column, a picture, a table, a native
//! chart, big numbers. It can also have shapes and text boxes placed anywhere,
//! its own background and speaker notes. A .pptx is written from this
//! (`pptx::write`) and read back into it (`pptx_read::read`). The app draws
//! and edits it, and Magnus writes it as JSON
//! (decisions/2026-12-10-real-presentations.md).
use super::media;
use super::word::{Align, Run};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// The layouts a slide can have, each placing what the slide holds.
pub const LAYOUTS: [&str; 11] = ["title", "section", "bullets", "two_column", "picture", "cover", "quote", "table", "chart", "stats", "blank"];
/// The shapes a slide can hold anywhere on it.
pub const SHAPES: [&str; 8] = ["text", "rect", "rounded", "ellipse", "arrow", "picture", "table", "chart"];
/// Where a shape's words sit, top to bottom.
pub const ANCHORS: [&str; 3] = ["top", "middle", "bottom"];
/// A widescreen slide, the size Magnus makes, in inches.
pub const WIDE_WIDTH_IN: f32 = 13.333;
pub const WIDE_HEIGHT_IN: f32 = 7.5;
/// The sizes a slide can be, in inches: PowerPoint's own limits.
const SLIDE_SIDE_RANGE_IN: RangeInclusive<f32> = 1.0..=56.0;
/// The sizes words on a slide can be set in, in points.
const SLIDE_SIZE_RANGE_PT: RangeInclusive<f32> = 6.0..=200.0;
/// The most big numbers a stats slide shows side by side.
pub const MAX_STATS: usize = 4;
/// The deepest a point is indented.
pub const MAX_LEVEL: u8 = 4;
/// The most rows and columns a slide's table has, heading row included.
pub const MAX_TABLE_ROWS: usize = 16;
pub const MAX_TABLE_COLUMNS: usize = 8;
/// The most rows and columns a table placed anywhere has: a deck from
/// elsewhere may hold a bigger one than a laid-out table slide.
pub const MAX_SHAPE_TABLE_ROWS: usize = 64;
pub const MAX_SHAPE_TABLE_COLUMNS: usize = 16;

fn no(b: &bool) -> bool {
    !*b
}
fn zero(n: &u8) -> bool {
    *n == 0
}
fn empty(s: &str) -> bool {
    s.is_empty()
}

/// A presentation: its theme and its slides.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    #[serde(default, skip_serializing_if = "Theme::is_plain")]
    pub theme: Theme,
    /// Its slides' size, when it is not widescreen: a 4:3 deck is 10 by 7.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SlideSize>,
    pub slides: Vec<Slide>,
}

/// A slide's width and height in inches.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SlideSize {
    pub width: f32,
    pub height: f32,
}

impl Deck {
    /// Its slides' width and height in inches.
    pub fn inches(&self) -> (f32, f32) {
        self.size.map_or((WIDE_WIDTH_IN, WIDE_HEIGHT_IN), |s| (s.width, s.height))
    }
}

/// A presentation's look: its colours, #RRGGBB, and typefaces. What is left
/// out is the plain white theme.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_font: Option<String>,
}

/// The plain theme's colours and typefaces.
pub const PLAIN_BACKGROUND: &str = "FFFFFF";
pub const PLAIN_TEXT: &str = "1F2937";
pub const PLAIN_ACCENT: &str = "2563EB";
pub const PLAIN_FONT: &str = "Calibri";

impl Theme {
    pub fn is_plain(&self) -> bool {
        *self == Theme::default()
    }
    fn colour(c: &Option<String>, plain: &str) -> String {
        c.as_deref().and_then(media::hex).unwrap_or_else(|| plain.to_string())
    }
    /// Its background, RRGGBB.
    pub fn background(&self) -> String {
        Theme::colour(&self.background, PLAIN_BACKGROUND)
    }
    pub fn text(&self) -> String {
        Theme::colour(&self.text, PLAIN_TEXT)
    }
    pub fn accent(&self) -> String {
        Theme::colour(&self.accent, PLAIN_ACCENT)
    }
    pub fn heading_font(&self) -> String {
        self.heading_font.clone().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| PLAIN_FONT.into())
    }
    pub fn body_font(&self) -> String {
        self.body_font.clone().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| PLAIN_FONT.into())
    }
    /// The theme as a file keeps it: a colour or typeface that is the plain
    /// one's is left out.
    pub fn kept(background: String, text: String, accent: String, heading: String, body: String) -> Theme {
        let hash = |c: String, plain: &str| (c != plain).then(|| format!("#{c}"));
        let face = |f: String| (f != PLAIN_FONT && !f.is_empty()).then_some(f);
        Theme {
            background: hash(background, PLAIN_BACKGROUND),
            text: hash(text, PLAIN_TEXT),
            accent: hash(accent, PLAIN_ACCENT),
            heading_font: face(heading),
            body_font: face(body),
        }
    }
}

/// `a` mixed toward `b` by `t` (0 is `a`, 1 is `b`), both RRGGBB.
pub fn mix(a: &str, b: &str, t: f32) -> String {
    let (ra, ga, ba) = media::rgb(a).unwrap_or((0.0, 0.0, 0.0));
    let (rb, gb, bb) = media::rgb(b).unwrap_or((1.0, 1.0, 1.0));
    let c = |x: f32, y: f32| ((x + (y - x) * t) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("{:02X}{:02X}{:02X}", c(ra, rb), c(ga, gb), c(ba, bb))
}

/// A paragraph of a slide's text: its runs, whether it is a bulleted point,
/// how far it is indented and where its lines sit.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Para {
    pub runs: Vec<Run>,
    #[serde(default, skip_serializing_if = "no")]
    pub bullet: bool,
    #[serde(default, skip_serializing_if = "zero")]
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
}

impl Para {
    /// Its words.
    pub fn plain(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
}

/// A native chart: bars or lines, its category labels and named series.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    /// `bar` or `line`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "empty")]
    pub title: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
}

/// A big number and what it counts.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Stat {
    pub value: String,
    pub label: String,
}

/// Something placed anywhere on a slide: a text box, a shape with words in
/// it, or a picture. x, y, w and h are in percent of the slide's width and
/// height, from its top left corner.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// One of `SHAPES`.
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body: Vec<Para>,
    /// A picture's data URL.
    #[serde(default, skip_serializing_if = "empty")]
    pub src: String,
    /// A table's rows of cell words, its heading row first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    /// A chart's numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<Chart>,
    /// Where its words sit: one of `ANCHORS`; left out, at the top of a text
    /// box and in the middle of any other shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
}

/// One slide.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    /// One of `LAYOUTS`. Left out, it follows from what the slide holds (`laid_out`).
    #[serde(default)]
    pub layout: String,
    #[serde(default, skip_serializing_if = "empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "empty")]
    pub subtitle: String,
    /// The slide's text; a quote's words on a quote slide.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body: Vec<Para>,
    /// The second column of a two-column slide.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub right: Vec<Para>,
    /// The picture of a picture or cover slide, a data URL.
    #[serde(default, skip_serializing_if = "empty")]
    pub picture: String,
    /// A table's rows of cells, the first its heading row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<Chart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<Stat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<Shape>,
    /// Its own background, #RRGGBB, over the theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Speaker notes.
    #[serde(default, skip_serializing_if = "empty")]
    pub notes: String,
}

impl Slide {
    /// Its layout, from what it holds when none is named.
    pub fn laid_out(mut self) -> Slide {
        if self.layout.is_empty() {
            self.layout = if !self.picture.is_empty() {
                if self.body.is_empty() {
                    "cover"
                } else {
                    "picture"
                }
            } else if !self.table.is_empty() {
                "table"
            } else if self.chart.is_some() {
                "chart"
            } else if !self.stats.is_empty() {
                "stats"
            } else if !self.right.is_empty() {
                "two_column"
            } else if !self.body.is_empty() {
                "bullets"
            } else if self.title.is_empty() && !self.shapes.is_empty() {
                "blank"
            } else {
                "title"
            }
            .into();
        }
        self
    }

    /// What is wrong with the slide, said so it can be put right.
    fn problem(&self) -> Option<String> {
        if !LAYOUTS.contains(&self.layout.as_str()) {
            return Some(format!("layout {:?} is not one of {}", self.layout, LAYOUTS.join(", ")));
        }
        let needs = |what: &str, missing: bool| missing.then(|| format!("a {} slide has a {what}", self.layout));
        match self.layout.as_str() {
            "picture" | "cover" => needs("picture", self.picture.is_empty()),
            "table" => needs("table", self.table.is_empty()),
            "chart" => needs("chart", self.chart.is_none()),
            "stats" => needs("stats", self.stats.is_empty()),
            _ => None,
        }
        .or_else(|| colour(&self.background, "background"))
        .or_else(|| (!self.picture.is_empty()).then(|| media::of_url(&self.picture).err()).flatten())
        .or_else(|| self.body.iter().chain(&self.right).find_map(para_problem))
        .or_else(|| (self.stats.len() > MAX_STATS).then(|| format!("a slide shows at most {MAX_STATS} stats")))
        .or_else(|| {
            (self.table.len() > MAX_TABLE_ROWS || self.table.iter().any(|r| r.len() > MAX_TABLE_COLUMNS))
                .then(|| format!("a slide's table has at most {MAX_TABLE_ROWS} rows and {MAX_TABLE_COLUMNS} columns"))
        })
        .or_else(|| self.chart.as_ref().and_then(chart_problem))
        .or_else(|| self.shapes.iter().find_map(shape_problem))
    }
}

fn colour(c: &Option<String>, what: &str) -> Option<String> {
    c.as_deref().filter(|c| media::hex(c).is_none()).map(|c| format!("{what} {c:?} is not a #RRGGBB colour"))
}

fn para_problem(p: &Para) -> Option<String> {
    (p.level > MAX_LEVEL).then(|| format!("a paragraph's level is 0 to {MAX_LEVEL}")).or_else(|| {
        p.runs.iter().find_map(|r| {
            colour(&r.color, "color")
                .or_else(|| colour(&r.highlight, "highlight"))
                .or_else(|| r.size.filter(|s| !SLIDE_SIZE_RANGE_PT.contains(s)).map(|s| format!("size {s} is not between 6 and 200 points")))
        })
    })
}

fn chart_problem(c: &Chart) -> Option<String> {
    if c.kind != "bar" && c.kind != "line" {
        return Some(format!("a chart's kind is bar or line, not {:?}", c.kind));
    }
    (c.series.is_empty() || c.series.iter().all(|s| s.values.is_empty())).then(|| "a chart has a series with values".to_string())
}

fn table_problem(rows: &[Vec<String>], what: &str) -> Option<String> {
    if rows.is_empty() {
        return Some(format!("{what} has rows"));
    }
    (rows.len() > MAX_SHAPE_TABLE_ROWS || rows.iter().any(|r| r.len() > MAX_SHAPE_TABLE_COLUMNS))
        .then(|| format!("{what} has at most {MAX_SHAPE_TABLE_ROWS} rows and {MAX_SHAPE_TABLE_COLUMNS} columns"))
}

fn shape_problem(s: &Shape) -> Option<String> {
    if !SHAPES.contains(&s.kind.as_str()) {
        return Some(format!("a shape's kind is one of {}, not {:?}", SHAPES.join(", "), s.kind));
    }
    let inside = |v: f32| (0.0..=100.0).contains(&v);
    if !(inside(s.x) && inside(s.y) && s.w > 0.0 && s.h > 0.0 && s.x + s.w <= 100.5 && s.y + s.h <= 100.5) {
        return Some("a shape's x, y, w and h are percent of the slide and it stays on it".into());
    }
    match s.kind.as_str() {
        "picture" => return media::of_url(&s.src).err(),
        "table" => return table_problem(&s.rows, "a table shape"),
        "chart" => return s.chart.as_ref().map_or_else(|| Some("a chart shape has a chart".into()), chart_problem),
        _ => {}
    }
    if let Some(a) = s.anchor.as_deref().filter(|a| !ANCHORS.contains(a)) {
        return Some(format!("a shape's anchor is one of {}, not {a:?}", ANCHORS.join(", ")));
    }
    colour(&s.fill, "fill").or_else(|| colour(&s.line, "line")).or_else(|| s.body.iter().find_map(para_problem))
}

impl Deck {
    /// What is wrong with the presentation, said so it can be put right.
    pub fn problem(&self) -> Option<String> {
        let t = &self.theme;
        let side = |v: f32| SLIDE_SIDE_RANGE_IN.contains(&v);
        let size = self.size.filter(|s| !side(s.width) || !side(s.height)).map(|_| "a slide's width and height are 1 to 56 inches".to_string());
        size.or_else(|| colour(&t.background, "theme background"))
            .or_else(|| colour(&t.text, "theme text"))
            .or_else(|| colour(&t.accent, "theme accent"))
            .or_else(|| self.slides.iter().enumerate().find_map(|(i, s)| s.problem().map(|p| format!("slide {}: {p}", i + 1))))
    }

    /// Each slide with its layout.
    pub fn laid_out(self) -> Deck {
        Deck { theme: self.theme, size: self.size, slides: self.slides.into_iter().map(Slide::laid_out).collect() }
    }
}

/// The .pptx file of a presentation.
pub fn pptx(deck: &Deck) -> Vec<u8> {
    super::pptx::write(deck)
}

/// The presentation in a .pptx file's bytes, if it is one.
pub fn read(bytes: &[u8]) -> Option<Deck> {
    super::pptx_read::read(bytes)
}

fn paras_markup(ps: &[Para]) -> impl Iterator<Item = String> + '_ {
    ps.iter().map(|p| format!("{}{}{}", "  ".repeat(usize::from(p.level)), if p.bullet { "- " } else { "" }, p.plain()))
}

/// One slide as words.
fn slide_markup(s: &Slide) -> String {
    let mut out: Vec<String> = (!s.title.is_empty()).then(|| format!("# {}", s.title)).into_iter().collect();
    if !s.subtitle.is_empty() {
        out.push(format!("## {}", s.subtitle));
    }
    if s.layout == "quote" {
        out.extend(paras_markup(&s.body).map(|l| format!("> {l}")));
    } else {
        out.extend(paras_markup(&s.body));
    }
    out.extend(paras_markup(&s.right));
    if !s.picture.is_empty() {
        out.push("[picture]".into());
    }
    if let Some((head, rows)) = s.table.split_first() {
        let line = |r: &[String]| format!("| {} |", r.iter().map(|c| c.replace('|', "\\|").replace('\n', " ")).collect::<Vec<_>>().join(" | "));
        out.push(line(head));
        out.push(format!("|{}|", vec!["---"; head.len().max(1)].join("|")));
        out.extend(rows.iter().map(|r| line(r)));
    }
    if let Some(c) = &s.chart {
        out.push(format!("[{} chart{}: {}]", c.kind, if c.title.is_empty() { String::new() } else { format!(" {}", c.title) }, c.labels.join(", ")));
    }
    out.extend(s.stats.iter().map(|st| format!("{}: {}", st.value, st.label)));
    out.extend(s.shapes.iter().flat_map(|sh| paras_markup(&sh.body)).filter(|l| !l.trim().is_empty()));
    if !s.notes.is_empty() {
        out.push(format!("Notes: {}", s.notes));
    }
    out.join("\n")
}

/// The presentation as words: each slide a `# title`, then `## subtitle`,
/// its text, table, chart and numbers; slides apart by `---`.
pub fn markup_of(d: &Deck) -> String {
    d.slides.iter().map(slide_markup).collect::<Vec<_>>().join("\n\n---\n\n")
}

/// A presentation as units that merge one by one: its theme, then a slide each.
pub fn units(d: &Deck) -> Vec<String> {
    // The theme unit carries the slide size, both the whole deck's.
    let theme = serde_json::json!({ "theme": d.theme, "size": d.size }).to_string();
    std::iter::once(theme).chain(d.slides.iter().filter_map(|s| serde_json::to_string(s).ok())).collect()
}

/// Merged units back as a presentation.
pub fn of_units<'a>(units: impl Iterator<Item = &'a str>) -> Option<Deck> {
    let mut deck = Deck::default();
    for u in units {
        let v: serde_json::Value = serde_json::from_str(u).ok()?;
        match v.get("theme") {
            Some(t) => {
                deck.theme = serde_json::from_value(t.clone()).ok()?;
                deck.size = serde_json::from_value(v.get("size").cloned().unwrap_or_default()).ok()?;
            }
            None => deck.slides.push(serde_json::from_value(v).ok()?),
        }
    }
    Some(deck)
}

#[cfg(test)]
#[path = "slides_tests.rs"]
pub(crate) mod tests;
