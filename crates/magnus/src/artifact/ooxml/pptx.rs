//! A presentation written as PowerPoint writes one: a theme of its colours
//! and typefaces, a master, and each slide's places as text boxes, pictures,
//! a native table or chart, with its shapes, background and speaker notes.
//! Every place is named by its role and each slide by its layout, so the file
//! reads back as the slides it was written from (`pptx_read`).
use super::chart::{Chart as Drawn, CHART_TYPE};
use super::media;
use super::slide_layout::{accent, ink, look, placed, shape_look, Frame, Look, Role};
use super::slides::{mix, Deck, Para, Shape, Slide, Theme};
use super::word::{Align, Run};
use super::{xml, zip, HEAD, REL};

pub const SLIDE_WIDTH_EMU: u64 = 12_192_000;
pub const SLIDE_HEIGHT_EMU: u64 = 6_858_000;
/// How far each level of points is indented, and a bullet hangs.
const LEVEL_INDENT_EMU: u64 = 342_900;
const BULLET_HANG_EMU: u64 = 285_750;
/// The space before a paragraph, in hundredths of a point.
const PARA_GAP_CENTIPT: u32 = 600;
/// A shape's and a table cell's inner margins.
const SHAPE_INSET_EMU: u64 = 91_440;
const CELL_INSET_EMU: u64 = 45_720;
/// A shape's outline, and a table's rules.
const LINE_EMU: u64 = 19_050;
const RULE_EMU: u64 = 6_350;
/// How dark a cover's shading is, in thousandths of a percent.
const SHADE_ALPHA: u32 = 55_000;
/// The typeface code is set in.
pub const CODE_FONT: &str = "Consolas";
/// The levels of a text box's list style.
const LEVELS: u8 = 5;

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const GROUP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const CT: &str = "application/vnd.openxmlformats-officedocument";

fn emu(percent: f32, of: u64) -> u64 {
    (f64::from(percent) / 100.0 * of as f64).round().max(0.0) as u64
}

/// EMUs in an inch.
pub const EMU_PER_INCH: f32 = 914_400.0;

fn xfrm(tag: &str, f: Frame, (wide, high): (u64, u64)) -> String {
    format!(r#"<{tag}><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></{tag}>"#, emu(f.x, wide), emu(f.y, high), emu(f.w, wide).max(1), emu(f.h, high).max(1))
}

/// A shape's description attribute, when it has one.
fn described(descr: &str) -> String {
    if descr.is_empty() {
        String::new()
    } else {
        format!(r#" descr="{}""#, xml(descr))
    }
}

fn solid(c: &str) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{c}"/></a:solidFill>"#)
}

/// A slide's relationships: its layout first, then its pictures, charts, links and notes.
struct Rels(Vec<(&'static str, String, bool)>);

impl Rels {
    fn add(&mut self, kind: &'static str, target: String, external: bool) -> String {
        self.0.push((kind, target, external));
        format!("rId{}", self.0.len())
    }
    fn xml(&self) -> String {
        let all: String = self
            .0
            .iter()
            .enumerate()
            .map(|(i, (kind, to, ext))| {
                let mode = if *ext { r#" TargetMode="External""# } else { "" };
                format!(r#"<Relationship Id="rId{}" Type="{REL}/{kind}" Target="{}"{mode}/>"#, i + 1, xml(to))
            })
            .collect();
        format!(r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{all}</Relationships>"#)
    }
}

/// What the slides add to the file beyond themselves.
#[derive(Default)]
struct Out {
    media: Vec<(String, Vec<u8>)>,
    charts: Vec<String>,
}

/// One slide being written: its relationships and the next shape's id.
struct Writing<'a> {
    rels: Rels,
    out: &'a mut Out,
    id: u32,
    accent: String,
    /// The slide's width and height in EMU.
    size: (u64, u64),
}

impl Writing<'_> {
    fn next(&mut self) -> u32 {
        self.id += 1;
        self.id
    }

    fn run(&mut self, r: &Run) -> String {
        let mut attrs = String::from(r#"lang="en-US""#);
        if let Some(s) = r.size {
            attrs.push_str(&format!(r#" sz="{}""#, (s * 100.0).round() as u32));
        }
        for (on, a) in [(r.bold, r#" b="1""#), (r.italic, r#" i="1""#), (r.underline, r#" u="sng""#), (r.strike, r#" strike="sngStrike""#)] {
            if on {
                attrs.push_str(a);
            }
        }
        let mut inner = String::new();
        if let Some(c) = r.color.as_deref().and_then(media::hex) {
            inner.push_str(&solid(&c));
        }
        if let Some(c) = r.highlight.as_deref().and_then(media::hex) {
            inner.push_str(&format!(r#"<a:highlight><a:srgbClr val="{c}"/></a:highlight>"#));
        }
        if let Some(f) = r.font.as_deref().or(r.code.then_some(CODE_FONT)) {
            let f = xml(f);
            inner.push_str(&format!(r#"<a:latin typeface="{f}"/><a:cs typeface="{f}"/>"#));
        }
        if let Some(link) = r.link.as_deref().filter(|l| l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:")) {
            let id = self.rels.add("hyperlink", link.to_string(), true);
            inner.push_str(&format!(r#"<a:hlinkClick r:id="{id}"/>"#));
        }
        format!(r#"<a:r><a:rPr {attrs} dirty="0">{inner}</a:rPr><a:t>{}</a:t></a:r>"#, xml(&r.text))
    }

    fn para(&mut self, p: &Para) -> String {
        let level = u64::from(p.level);
        let mut attrs =
            format!(r#" marL="{}" indent="{}""#, LEVEL_INDENT_EMU * level + if p.bullet { BULLET_HANG_EMU } else { 0 }, if p.bullet { -(BULLET_HANG_EMU as i64) } else { 0 });
        if p.level > 0 {
            attrs.push_str(&format!(r#" lvl="{}""#, p.level));
        }
        if let Some(a) = p.align {
            attrs.push_str(&format!(r#" algn="{}""#, align(a)));
        }
        let bullet =
            if p.bullet { format!(r#"<a:buClr><a:srgbClr val="{}"/></a:buClr><a:buFont typeface="Arial"/><a:buChar char="&#8226;"/>"#, self.accent) } else { "<a:buNone/>".into() };
        let runs: String = p.runs.iter().map(|r| self.run(r)).collect();
        let runs = if runs.is_empty() { r#"<a:endParaRPr lang="en-US" dirty="0"/>"#.to_string() } else { runs };
        format!(r#"<a:p><a:pPr{attrs}><a:spcBef><a:spcPts val="{PARA_GAP_CENTIPT}"/></a:spcBef>{bullet}</a:pPr>{runs}</a:p>"#)
    }

    /// A box of words in a place, its look the default for every level.
    #[allow(clippy::too_many_arguments)]
    fn text_box(&mut self, name: &str, descr: &str, f: Frame, geom: &str, fill: &str, line: &str, inset: u64, paras: &[Para], l: &Look) -> String {
        let id = self.next();
        let level: String = (1..=LEVELS)
            .map(|n| {
                format!(
                    r#"<a:lvl{n}pPr algn="{}"><a:defRPr sz="{}" b="{}" i="{}">{}<a:latin typeface="{}"/><a:cs typeface="{}"/></a:defRPr></a:lvl{n}pPr>"#,
                    l.align,
                    (l.size * 100.0).round() as u32,
                    u8::from(l.bold),
                    u8::from(l.italic),
                    solid(&l.color),
                    xml(&l.font),
                    xml(&l.font)
                )
            })
            .collect();
        let body: String = paras.iter().map(|p| self.para(p)).collect();
        let body = if body.is_empty() { r#"<a:p><a:endParaRPr lang="en-US" dirty="0"/></a:p>"#.to_string() } else { body };
        let descr = described(descr);
        let tx = if geom == "rect" && fill == "<a:noFill/>" { r#" txBox="1""# } else { "" };
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{}"{descr}/><p:cNvSpPr{tx}/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="{geom}"><a:avLst/></a:prstGeom>{fill}{line}</p:spPr><p:txBody><a:bodyPr wrap="square" lIns="{inset}" tIns="{inset}" rIns="{inset}" bIns="{inset}" anchor="{}" rtlCol="0"><a:normAutofit/></a:bodyPr><a:lstStyle>{level}</a:lstStyle>{body}</p:txBody></p:sp>"#,
            xml(name),
            xfrm("a:xfrm", f, self.size),
            l.anchor
        )
    }

    /// A picture filling its place, cropped to it rather than stretched.
    fn picture(&mut self, name: &str, descr: &str, f: Frame, src: &str) -> String {
        let Ok((kind, bytes)) = media::of_url(src) else { return String::new() };
        let crop = media::pixels(&bytes).map_or(String::new(), |(w, h)| {
            let (pic, place) = (f64::from(w) / f64::from(h), (f64::from(f.w) * self.size.0 as f64) / (f64::from(f.h) * self.size.1 as f64).max(1.0));
            let cut = |keep: f64| ((1.0 - keep) / 2.0 * 100_000.0).round() as u32;
            if pic > place {
                let c = cut(place / pic);
                format!(r#"<a:srcRect l="{c}" r="{c}"/>"#)
            } else if pic < place {
                let c = cut(pic / place);
                format!(r#"<a:srcRect t="{c}" b="{c}"/>"#)
            } else {
                String::new()
            }
        });
        let n = self.out.media.len() + 1;
        let file = format!("image{n}.{}", kind.ext());
        self.out.media.push((format!("ppt/media/{file}"), bytes));
        let rid = self.rels.add("image", format!("../media/{file}"), false);
        let id = self.next();
        let descr = described(descr);
        format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="{}"{descr}/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#,
            xml(name),
            xfrm("a:xfrm", f, self.size)
        )
    }

    /// A native table: its heading row in the accent, its rows banded.
    fn table(&mut self, name: &str, descr: &str, f: Frame, rows: &[Vec<String>], s: &Slide, t: &Theme) -> String {
        let id = self.next();
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let (width, height) = (emu(f.w, self.size.0), emu(f.h, self.size.1));
        let row_h = height / rows.len().max(1) as u64;
        let size = match rows.len() {
            0..=6 => 1600,
            7..=10 => 1400,
            _ => 1200,
        };
        let (back, text, head) = (super::slide_layout::backdrop(s, t), ink(s, t), t.accent());
        let head_ink = if media::dark(&head) { "FFFFFF".to_string() } else { t.text() };
        let (band, rule) = (mix(&back, &head, 0.07), mix(&text, &back, 0.8));
        let grid: String = (0..cols).map(|_| format!(r#"<a:gridCol w="{}"/>"#, width / cols as u64)).collect();
        let body: String = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let (fill, color, bold) = match i {
                    0 => (head.clone(), head_ink.clone(), r#" b="1""#),
                    i if i % 2 == 0 => (band.clone(), text.clone(), ""),
                    _ => (back.clone(), text.clone(), ""),
                };
                let cells: String = (0..cols)
                    .map(|c| {
                        let words = row.get(c).map_or("", String::as_str);
                        let p = if words.is_empty() {
                            r#"<a:endParaRPr lang="en-US" dirty="0"/>"#.to_string()
                        } else {
                            format!(r#"<a:r><a:rPr lang="en-US" sz="{size}"{bold} dirty="0">{}<a:latin typeface="{}"/></a:rPr><a:t>{}</a:t></a:r>"#, solid(&color), xml(&t.body_font()), xml(words))
                        };
                        format!(
                            r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{p}</a:p></a:txBody><a:tcPr marL="{SHAPE_INSET_EMU}" marR="{SHAPE_INSET_EMU}" marT="{CELL_INSET_EMU}" marB="{CELL_INSET_EMU}" anchor="ctr"><a:lnB w="{RULE_EMU}">{}</a:lnB>{}</a:tcPr></a:tc>"#,
                            solid(&rule),
                            solid(&fill)
                        )
                    })
                    .collect();
                format!(r#"<a:tr h="{row_h}">{cells}</a:tr>"#)
            })
            .collect();
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{}"{}/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"/><a:tblGrid>{grid}</a:tblGrid>{body}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
            xml(name),
            described(descr),
            xfrm("p:xfrm", f, self.size)
        )
    }

    /// A native chart, its numbers in its own part.
    fn chart(&mut self, name: &str, descr: &str, f: Frame, c: &super::slides::Chart) -> String {
        let drawn =
            Drawn { bar: c.kind != "line", title: c.title.clone(), labels: c.labels.clone(), series: c.series.iter().map(|s| (s.name.clone(), s.values.clone())).collect() };
        self.out.charts.push(drawn.xml());
        let rid = self.rels.add("chart", format!("../charts/chart{}.xml", self.out.charts.len()), false);
        let id = self.next();
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{}"{}/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri="{C}"><c:chart xmlns:c="{C}" r:id="{rid}"/></a:graphicData></a:graphic></p:graphicFrame>"#,
            xml(name),
            described(descr),
            xfrm("p:xfrm", f, self.size)
        )
    }

    /// A shape placed anywhere on the slide.
    fn shape(&mut self, n: usize, sh: &Shape, s: &Slide, t: &Theme) -> String {
        let f = Frame { x: sh.x, y: sh.y, w: sh.w, h: sh.h };
        let name = format!("Shape {}", n + 1);
        match sh.kind.as_str() {
            "picture" => return self.picture(&name, &sh.kind, f, &sh.src),
            "table" => return self.table(&name, &sh.kind, f, &sh.rows, s, t),
            "chart" => return sh.chart.as_ref().map_or(String::new(), |c| self.chart(&name, &sh.kind, f, c)),
            _ => {}
        }
        let geom = match sh.kind.as_str() {
            "rounded" => "roundRect",
            "ellipse" => "ellipse",
            "arrow" => "rightArrow",
            _ => "rect",
        };
        let fill = sh.fill.as_deref().and_then(media::hex).map_or("<a:noFill/>".to_string(), |c| solid(&c));
        let line = sh.line.as_deref().and_then(media::hex).map_or("<a:ln><a:noFill/></a:ln>".to_string(), |c| format!(r#"<a:ln w="{LINE_EMU}">{}</a:ln>"#, solid(&c)));
        let mut l = shape_look(&sh.kind, sh.fill.as_deref(), s, t);
        if let Some(a) = sh.anchor.as_deref() {
            l.anchor = match a {
                "middle" => "ctr",
                "bottom" => "b",
                _ => "t",
            };
        }
        self.text_box(&name, &sh.kind, f, geom, &fill, &line, SHAPE_INSET_EMU, &sh.body, &l)
    }
}

fn align(a: Align) -> &'static str {
    match a {
        Align::Left => "l",
        Align::Center => "ctr",
        Align::Right => "r",
        Align::Justify => "just",
    }
}

fn words(text: &str) -> Vec<Para> {
    if text.is_empty() {
        vec![]
    } else {
        vec![Para { runs: vec![Run { text: text.into(), ..Run::default() }], ..Para::default() }]
    }
}

/// A big number and its label, as one box.
fn stat_paras(value: &str, label: &str, l: &Look, muted: &str, font: &str) -> Vec<Para> {
    let big = Run { text: value.into(), bold: true, size: Some(l.size), color: Some(format!("#{}", l.color)), font: Some(l.font.clone()), ..Run::default() };
    let small = Run { text: label.into(), size: Some(16.0), color: Some(format!("#{muted}")), font: Some(font.to_string()), ..Run::default() };
    vec![Para { runs: vec![big], align: Some(Align::Center), ..Para::default() }, Para { runs: vec![small], align: Some(Align::Center), ..Para::default() }]
}

fn slide_xml(s: &Slide, t: &Theme, w: &mut Writing) -> String {
    let none = "<a:noFill/>";
    let no_line = "<a:ln><a:noFill/></a:ln>";
    let mut tree = String::new();
    for (role, f) in placed(s) {
        let l = look(role, s, t);
        tree.push_str(&match role {
            Role::Title => w.text_box("Title", "", f, "rect", none, no_line, 0, &words(&s.title), &l),
            Role::Subtitle => w.text_box("Subtitle", "", f, "rect", none, no_line, 0, &words(&s.subtitle), &l),
            Role::Body => w.text_box("Body", "", f, "rect", none, no_line, 0, &s.body, &l),
            Role::Right => w.text_box("Right", "", f, "rect", none, no_line, 0, &s.right, &l),
            Role::Picture => w.picture("Picture", "", f, &s.picture),
            Role::Table if !s.table.is_empty() => w.table("Table", "", f, &s.table, s, t),
            Role::Chart => s.chart.as_ref().map_or(String::new(), |c| w.chart("Chart", "", f, c)),
            Role::Stat(i) => {
                let st = s.stats.get(i).cloned().unwrap_or_default();
                let muted = look(Role::Subtitle, s, t).color;
                let accented = Look { color: accent(s, t), ..l.clone() };
                w.text_box(&role.name(), "", f, "rect", none, no_line, 0, &stat_paras(&st.value, &st.label, &accented, &muted, &t.body_font()), &accented)
            }
            Role::Bar => w.text_box("Bar", "", f, "rect", &solid(&accent(s, t)), no_line, 0, &[], &l),
            Role::Shade => {
                let fill = format!(r#"<a:solidFill><a:srgbClr val="000000"><a:alpha val="{SHADE_ALPHA}"/></a:srgbClr></a:solidFill>"#);
                w.text_box("Shade", "", f, "rect", &fill, no_line, 0, &[], &l)
            }
            Role::Mark => w.text_box("Mark", "", f, "rect", none, no_line, 0, &words("\u{201c}"), &l),
            Role::Table => String::new(),
        });
    }
    for (n, sh) in s.shapes.iter().enumerate() {
        tree.push_str(&w.shape(n, sh, s, t));
    }
    let back = match (&s.background, s.layout.as_str()) {
        (Some(c), _) => media::hex(c),
        (None, "section") => Some(t.accent()),
        _ => None,
    };
    let bg = back.map_or(String::new(), |c| format!(r#"<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>"#, solid(&c)));
    format!(r#"{HEAD}<p:sld {NS}><p:cSld name="{}">{bg}<p:spTree>{GROUP}{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#, xml(&s.layout))
}

fn notes_xml(notes: &str) -> String {
    let paras: String = notes
        .split('\n')
        .map(|l| if l.is_empty() { "<a:p/>".to_string() } else { format!(r#"<a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>{}</a:t></a:r></a:p>"#, xml(l)) })
        .collect();
    format!(
        r#"{HEAD}<p:notes {NS}><p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#
    )
}

/// The theme part: the presentation's colours and typefaces, where
/// PowerPoint's design tools find them.
fn theme(t: &Theme) -> String {
    let c = |name: &str, v: &str| format!(r#"<a:{name}><a:srgbClr val="{v}"/></a:{name}>"#);
    let colours = [
        c("dk1", &t.text()),
        c("lt1", &t.background()),
        c("dk2", &mix(&t.text(), &t.background(), 0.2)),
        c("lt2", &mix(&t.background(), &t.text(), 0.06)),
        c("accent1", &t.accent()),
        c("accent2", "F59E0B"),
        c("accent3", "10B981"),
        c("accent4", "EF4444"),
        c("accent5", "8B5CF6"),
        c("accent6", "64748B"),
        c("hlink", &t.accent()),
        c("folHlink", &mix(&t.accent(), &t.text(), 0.4)),
    ]
    .concat();
    let face = |f: String| format!(r#"<a:latin typeface="{}"/><a:ea typeface=""/><a:cs typeface=""/>"#, xml(&f));
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = r#"<a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#;
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        r#"{HEAD}<a:theme xmlns:a="{A}" name="Magnus"><a:themeElements><a:clrScheme name="Magnus">{colours}</a:clrScheme><a:fontScheme name="Magnus"><a:majorFont>{}</a:majorFont><a:minorFont>{}</a:minorFont></a:fontScheme><a:fmtScheme name="Magnus"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#,
        face(t.heading_font()),
        face(t.body_font())
    )
}

/// The presentation's .pptx file.
pub fn write(deck: &Deck) -> Vec<u8> {
    let t = &deck.theme;
    let (wide, high) = deck.inches();
    let size = ((wide * EMU_PER_INCH).round() as u64, (high * EMU_PER_INCH).round() as u64);
    let mut out = Out::default();
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let mut notes = 0;
    for (i, s) in deck.slides.iter().enumerate() {
        let n = i + 1;
        let mut w = Writing { rels: Rels(vec![("slideLayout", "../slideLayouts/slideLayout1.xml".into(), false)]), out: &mut out, id: 1, accent: accent(s, t), size };
        let body = slide_xml(s, t, &mut w);
        let mut rels = w.rels;
        if !s.notes.is_empty() {
            notes += 1;
            rels.add("notesSlide", format!("../notesSlides/notesSlide{notes}.xml"), false);
            files.push((format!("ppt/notesSlides/notesSlide{notes}.xml"), notes_xml(&s.notes).into_bytes()));
            let back = Rels(vec![("notesMaster", "../notesMasters/notesMaster1.xml".into(), false), ("slide", format!("../slides/slide{n}.xml"), false)]);
            files.push((format!("ppt/notesSlides/_rels/notesSlide{notes}.xml.rels"), back.xml().into_bytes()));
        }
        files.push((format!("ppt/slides/slide{n}.xml"), body.into_bytes()));
        files.push((format!("ppt/slides/_rels/slide{n}.xml.rels"), rels.xml().into_bytes()));
    }
    let n = deck.slides.len();
    let over = |part: String, kind: &str| format!(r#"<Override PartName="/{part}" ContentType="{CT}.{kind}"/>"#);
    let mut types: Vec<String> = vec![
        over("ppt/presentation.xml".into(), "presentationml.presentation.main+xml"),
        over("ppt/slideMasters/slideMaster1.xml".into(), "presentationml.slideMaster+xml"),
        over("ppt/slideLayouts/slideLayout1.xml".into(), "presentationml.slideLayout+xml"),
        over("ppt/notesMasters/notesMaster1.xml".into(), "presentationml.notesMaster+xml"),
        over("ppt/theme/theme1.xml".into(), "theme+xml"),
        over("ppt/theme/theme2.xml".into(), "theme+xml"),
    ];
    types.extend((1..=n).map(|i| over(format!("ppt/slides/slide{i}.xml"), "presentationml.slide+xml")));
    types.extend((1..=notes).map(|i| over(format!("ppt/notesSlides/notesSlide{i}.xml"), "presentationml.notesSlide+xml")));
    types.extend((1..=out.charts.len()).map(|i| format!(r#"<Override PartName="/ppt/charts/chart{i}.xml" ContentType="{CHART_TYPE}"/>"#)));
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/>{}</Types>"#,
        types.concat()
    );
    let ids: String = (1..=n).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 255 + i, i + 2)).collect();
    let presentation = format!(
        r#"{HEAD}<p:presentation {NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id="rId2"/></p:notesMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="{SLIDE_HEIGHT_EMU}" cy="{SLIDE_WIDTH_EMU}"/></p:presentation>"#,
        size.0, size.1
    );
    let mut presentation_rels = Rels(vec![("slideMaster", "slideMasters/slideMaster1.xml".into(), false), ("notesMaster", "notesMasters/notesMaster1.xml".into(), false)]);
    for i in 1..=n {
        presentation_rels.add("slide", format!("slides/slide{i}.xml"), false);
    }
    presentation_rels.add("theme", "theme/theme1.xml".into(), false);
    let tree = format!("<p:spTree>{GROUP}</p:spTree>");
    let map = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
    let master_bg = format!(r#"<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>"#, solid(&t.background()));
    let text = |s: &str| s.as_bytes().to_vec();
    files.extend([
        ("[Content_Types].xml".to_string(), text(&types)),
        ("_rels/.rels".to_string(), text(&Rels(vec![("officeDocument", "ppt/presentation.xml".into(), false)]).xml())),
        ("ppt/presentation.xml".to_string(), text(&presentation)),
        ("ppt/_rels/presentation.xml.rels".to_string(), text(&presentation_rels.xml())),
        ("ppt/theme/theme1.xml".to_string(), text(&theme(t))),
        ("ppt/theme/theme2.xml".to_string(), text(&theme(t))),
        (
            "ppt/slideMasters/slideMaster1.xml".to_string(),
            text(&format!(
                r#"{HEAD}<p:sldMaster {NS}><p:cSld>{master_bg}{tree}</p:cSld>{map}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
            )),
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".to_string(),
            text(&Rels(vec![("slideLayout", "../slideLayouts/slideLayout1.xml".into(), false), ("theme", "../theme/theme1.xml".into(), false)]).xml()),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".to_string(),
            text(&format!(r#"{HEAD}<p:sldLayout {NS} type="blank"><p:cSld name="Blank">{tree}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#)),
        ),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_string(), text(&Rels(vec![("slideMaster", "../slideMasters/slideMaster1.xml".into(), false)]).xml())),
        ("ppt/notesMasters/notesMaster1.xml".to_string(), text(&format!(r#"{HEAD}<p:notesMaster {NS}><p:cSld>{tree}</p:cSld>{map}</p:notesMaster>"#))),
        ("ppt/notesMasters/_rels/notesMaster1.xml.rels".to_string(), text(&Rels(vec![("theme", "../theme/theme2.xml".into(), false)]).xml())),
    ]);
    files.extend(out.charts.iter().enumerate().map(|(i, c)| (format!("ppt/charts/chart{}.xml", i + 1), c.as_bytes().to_vec())));
    files.extend(out.media);
    zip(&files)
}
