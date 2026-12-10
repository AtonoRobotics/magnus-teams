//! A .pptx made elsewhere (PowerPoint, Keynote, Google Slides) read as it
//! looks (decisions/2026-12-10-presentations-render-in-magnus.md): every
//! text box, shape, picture, table and chart where its slide puts it, with
//! its fill, outline and words in their sizes, colours and typefaces. What a
//! slide leaves out comes from its layout and master as PowerPoint takes it:
//! a placeholder's place and text styles, the background, and the master's
//! own logos and bars. Theme colours are resolved with their tints and
//! shades, and grouped shapes are placed where the group puts them. Each
//! slide reads as a blank slide of shapes, so it draws, edits and writes
//! back as it was.
use super::media;
use super::package::{unescape, Zip};
use super::pptx_read::{chart_of, events, Ev};
use super::slides::{Para, Shape, Slide, MAX_LEVEL, MAX_SHAPE_TABLE_COLUMNS, MAX_SHAPE_TABLE_ROWS};
use super::word::{Align, Run};
use std::collections::BTreeMap;

/// The sizes PowerPoint gives words a file names none for, in points.
const TITLE_PT: f32 = 44.0;
const BODY_PT: [f32; 5] = [28.0, 24.0, 20.0, 18.0, 18.0];
const OTHER_PT: f32 = 18.0;
/// The size words on a slide are kept within, in points.
const MIN_PT: f32 = 6.0;
const MAX_PT: f32 = 200.0;
/// The thinnest a line is drawn, in percent of the slide.
const LINE_PERCENT: f32 = 0.25;
/// The smallest a shape is kept, in percent of the slide.
const MIN_PERCENT: f32 = 0.05;
/// DrawingML's whole: 100000 is 100%.
const WHOLE: f32 = 100_000.0;

/// A part as a tree of its elements.
#[derive(Default, Debug)]
struct Node {
    name: String,
    attrs: String,
    kids: Vec<Node>,
    text: String,
}

fn tree(xml: &str) -> Node {
    let mut stack = vec![Node { name: "#root".into(), ..Node::default() }];
    let fold = |stack: &mut Vec<Node>, to: usize| {
        while stack.len() > to.max(1) {
            if let Some(node) = stack.pop() {
                if let Some(parent) = stack.last_mut() {
                    parent.kids.push(node);
                }
            }
        }
    };
    for e in events(xml) {
        match e {
            Ev::Open(name, attrs) => stack.push(Node { name: name.into(), attrs: attrs.into(), ..Node::default() }),
            Ev::Close(name) => {
                if let Some(at) = stack.iter().rposition(|n| n.name == name).filter(|at| *at > 0) {
                    fold(&mut stack, at);
                }
            }
            Ev::Text(t) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&unescape(t));
                }
            }
        }
    }
    fold(&mut stack, 1);
    stack.pop().unwrap_or_default()
}

impl Node {
    fn get(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
    fn path(&self, names: &[&str]) -> Option<&Node> {
        names.iter().try_fold(self, |n, name| n.get(name))
    }
    /// The first element of that name anywhere under this one.
    fn find(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find_map(|k| if k.name == name { Some(k) } else { k.find(name) })
    }
    fn attr(&self, key: &str) -> Option<String> {
        pairs(&self.attrs).into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn num(&self, key: &str) -> Option<f32> {
        self.attr(key).and_then(|v| v.parse().ok())
    }
    /// The words of every `a:t` under it.
    fn words(&self) -> String {
        if self.name == "a:t" {
            return self.text.clone();
        }
        self.kids.iter().map(Node::words).collect()
    }
}

/// An element's attributes as names and values.
fn pairs(attrs: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = attrs;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].trim().to_string();
        let after = &rest[eq + 2..];
        let Some(end) = after.find('"') else { break };
        out.push((key, unescape(&after[..end])));
        rest = &after[end + 1..];
    }
    out
}

/// A part, its tree and its relationships: id to type and target.
struct Part {
    name: String,
    root: Node,
    rels: BTreeMap<String, (String, String, bool)>,
}

impl Part {
    fn open(zip: &Zip, name: &str) -> Option<Part> {
        let root = tree(&zip.text(name)?);
        let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
        let rels = zip.text(&format!("{dir}/_rels/{file}.rels")).map_or_else(BTreeMap::new, |x| {
            tree(&x)
                .find("Relationships")
                .map(|r| {
                    r.kids
                        .iter()
                        .filter_map(|k| {
                            let kind = k.attr("Type")?.rsplit('/').next()?.to_string();
                            Some((k.attr("Id")?, (kind, k.attr("Target")?, k.attr("TargetMode").as_deref() == Some("External"))))
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        Some(Part { name: name.to_string(), root, rels })
    }
    /// The part a relationship of this kind leads to.
    fn linked(&self, kind: &str) -> Option<String> {
        self.rels.values().find(|(k, _, ext)| k == kind && !ext).map(|(_, to, _)| super::pptx_read::resolved(&self.name, to))
    }
    fn target(&self, id: &str) -> Option<String> {
        self.rels.get(id).filter(|(_, _, ext)| !ext).map(|(_, to, _)| super::pptx_read::resolved(&self.name, to))
    }
    fn link(&self, id: &str) -> Option<String> {
        self.rels.get(id).filter(|(_, _, ext)| *ext).map(|(_, to, _)| to.clone())
    }
    fn tree(&self) -> Option<&Node> {
        self.root.find("p:cSld").and_then(|c| c.get("p:spTree"))
    }
}

/// The theme's colours by name and its typefaces, with the master's mapping
/// of text and background colours onto them.
struct Palette {
    scheme: BTreeMap<String, String>,
    map: BTreeMap<String, String>,
    major: String,
    minor: String,
}

impl Palette {
    fn of(theme: Option<&Node>, master: &Node) -> Palette {
        let mut scheme = BTreeMap::new();
        let (mut major, mut minor) = (String::from("Calibri"), String::from("Calibri"));
        if let Some(t) = theme {
            if let Some(cs) = t.find("a:clrScheme") {
                for c in &cs.kids {
                    let v = c.get("a:srgbClr").and_then(|x| x.attr("val")).or_else(|| c.get("a:sysClr").and_then(|x| x.attr("lastClr")));
                    if let Some(v) = v.as_deref().and_then(media::hex) {
                        scheme.insert(c.name.trim_start_matches("a:").to_string(), v);
                    }
                }
            }
            let face = |n: &str| t.find(n).and_then(|f| f.get("a:latin")).and_then(|l| l.attr("typeface")).filter(|f| !f.is_empty());
            major = face("a:majorFont").unwrap_or(major);
            minor = face("a:minorFont").unwrap_or(minor);
        }
        let map = master.find("p:clrMap").map(|m| pairs(&m.attrs).into_iter().collect()).unwrap_or_default();
        Palette { scheme, map, major, minor }
    }

    /// A colour element (srgbClr, schemeClr, sysClr, prstClr) as RRGGBB.
    fn colour(&self, c: &Node, placeholder: Option<&str>) -> Option<String> {
        let base = match c.name.as_str() {
            "a:srgbClr" => c.attr("val").as_deref().and_then(media::hex),
            "a:sysClr" => c.attr("lastClr").as_deref().and_then(media::hex),
            "a:prstClr" => named(&c.attr("val").unwrap_or_default()).map(String::from),
            "a:schemeClr" => {
                let v = c.attr("val").unwrap_or_default();
                if v == "phClr" {
                    placeholder.map(String::from)
                } else {
                    let v = self.map.get(&v).cloned().unwrap_or_else(|| default_map(&v).to_string());
                    self.scheme.get(&v).cloned()
                }
            }
            _ => None,
        }?;
        Some(modified(&base, c))
    }

    /// The colour inside a fill element (solidFill, a gradient's first stop, a pattern's foreground).
    fn fill(&self, f: &Node, placeholder: Option<&str>) -> Option<String> {
        match f.name.as_str() {
            "a:solidFill" | "a:fgClr" => f.kids.iter().find_map(|c| self.colour(c, placeholder)),
            "a:gradFill" => f.find("a:gs").and_then(|g| g.kids.iter().find_map(|c| self.colour(c, placeholder))),
            "a:pattFill" => f.get("a:fgClr").and_then(|g| self.fill(g, placeholder)),
            _ => None,
        }
    }

    fn face(&self, typeface: &str) -> String {
        match typeface {
            "+mj-lt" | "+mj-ea" | "+mj-cs" => self.major.clone(),
            "+mn-lt" | "+mn-ea" | "+mn-cs" => self.minor.clone(),
            f => f.to_string(),
        }
    }
}

/// PowerPoint's usual mapping when a master names none.
fn default_map(v: &str) -> &str {
    match v {
        "bg1" => "lt1",
        "tx1" => "dk1",
        "bg2" => "lt2",
        "tx2" => "dk2",
        v => v,
    }
}

fn named(v: &str) -> Option<&'static str> {
    Some(match v {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "gray" | "grey" => "808080",
        "orange" => "FFA500",
        _ => return None,
    })
}

/// A colour changed as its element says: lighter, darker, tinted or shaded.
fn modified(hex: &str, c: &Node) -> String {
    let Some((mut r, mut g, mut b)) = media::rgb(hex) else { return hex.to_string() };
    for m in &c.kids {
        let v = m.num("val").unwrap_or(WHOLE) / WHOLE;
        match m.name.as_str() {
            "a:lumMod" | "a:lumOff" => {
                let (h, s, l) = hsl(r, g, b);
                let l = if m.name == "a:lumMod" { l * v } else { l + v };
                (r, g, b) = rgb_of(h, s, l.clamp(0.0, 1.0));
            }
            "a:tint" => (r, g, b) = (1.0 - (1.0 - r) * v, 1.0 - (1.0 - g) * v, 1.0 - (1.0 - b) * v),
            "a:shade" => (r, g, b) = (r * v, g * v, b * v),
            _ => {}
        }
    }
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{:02X}{:02X}{:02X}", to(r), to(g), to(b))
}

fn hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn rgb_of(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s == 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// A placeholder: its type and number.
struct Ph {
    kind: String,
    idx: Option<String>,
}

impl Ph {
    fn of(item: &Node) -> Option<Ph> {
        let nv = item.kids.iter().find(|k| k.name.starts_with("p:nv"))?;
        let ph = nv.get("p:nvPr")?.get("p:ph")?;
        Some(Ph { kind: ph.attr("type").unwrap_or_else(|| "body".into()), idx: ph.attr("idx") })
    }
    /// Whether it is a title, whose words are the title style's.
    fn titled(&self) -> bool {
        self.kind == "title" || self.kind == "ctrTitle"
    }
    /// Its kind as a master names it.
    fn class(&self) -> &str {
        match self.kind.as_str() {
            "title" | "ctrTitle" => "title",
            "subTitle" | "obj" | "body" => "body",
            k => k,
        }
    }
    /// The placeholder in a layout or master this one takes what it leaves out from.
    fn in_tree<'a>(&self, tree: &'a Node, master: bool) -> Option<&'a Node> {
        let all: Vec<(&Node, Ph)> = tree.kids.iter().filter_map(|k| Ph::of(k).map(|p| (k, p))).collect();
        let by_idx = || all.iter().find(|(_, p)| !master && self.idx.is_some() && p.idx == self.idx);
        let by_kind = || all.iter().find(|(_, p)| p.kind == self.kind);
        let by_class = || all.iter().find(|(_, p)| p.class() == self.class());
        by_idx().or_else(by_kind).or_else(by_class).map(|(n, _)| *n)
    }
}

/// A place in EMU: x, y, width, height.
type Rect = (f32, f32, f32, f32);

/// A group's placing of its children: scale and offset on each axis.
#[derive(Clone, Copy)]
struct Placing {
    sx: f32,
    sy: f32,
    dx: f32,
    dy: f32,
}

impl Placing {
    const NONE: Placing = Placing { sx: 1.0, sy: 1.0, dx: 0.0, dy: 0.0 };
    fn apply(self, (x, y, w, h): Rect) -> Rect {
        (self.dx + x * self.sx, self.dy + y * self.sy, w * self.sx, h * self.sy)
    }
}

fn rect_of(xfrm: &Node) -> Option<Rect> {
    let off = xfrm.get("a:off")?;
    let ext = xfrm.get("a:ext")?;
    Some((off.num("x")?, off.num("y")?, ext.num("cx")?, ext.num("cy")?))
}

/// The text styles a placeholder's words fall back to, last to first.
struct Styles<'a> {
    title: Option<&'a Node>,
    body: Option<&'a Node>,
    other: Option<&'a Node>,
}

/// One slide being read: its parts, colours and where everything goes.
struct Reading<'a> {
    zip: &'a Zip<'a>,
    pal: &'a Palette,
    styles: Styles<'a>,
    layout: Option<&'a Node>,
    master: Option<&'a Node>,
    size: (f32, f32),
    shapes: Vec<Shape>,
}

/// The chain an item takes what it leaves out from: itself, then its
/// layout's placeholder, then its master's.
fn inherited<'n>(layout: Option<&'n Node>, master: Option<&'n Node>, item: &'n Node, ph: Option<&Ph>) -> Vec<&'n Node> {
    let mut v = vec![item];
    if let Some(ph) = ph {
        v.extend(layout.and_then(|t| ph.in_tree(t, false)));
        v.extend(master.and_then(|t| ph.in_tree(t, true)));
    }
    v
}

impl Reading<'_> {
    fn percent(&self, (x, y, w, h): Rect) -> Option<(f32, f32, f32, f32)> {
        let (sw, sh) = self.size;
        let (x0, y0) = ((x / sw * 100.0).clamp(0.0, 100.0), (y / sh * 100.0).clamp(0.0, 100.0));
        let (x1, y1) = (((x + w) / sw * 100.0).clamp(0.0, 100.0), ((y + h) / sh * 100.0).clamp(0.0, 100.0));
        let r = |v: f32| (v * 100.0).round() / 100.0;
        (x1 - x0 >= MIN_PERCENT && y1 - y0 >= MIN_PERCENT).then(|| (r(x0), r(y0), r(x1 - x0), r(y1 - y0)))
    }

    /// Everything in a tree of shapes, in the order it is drawn.
    fn items(&mut self, part: &Part, tree: &Node, placing: Placing, placeholders: bool) {
        for item in &tree.kids {
            let ph = Ph::of(item);
            if ph.is_some() && !placeholders {
                continue;
            }
            match item.name.as_str() {
                "p:sp" | "p:cxnSp" => self.shape(part, item, ph.as_ref(), placing),
                "p:pic" => self.picture(part, item, ph.as_ref(), placing),
                "p:graphicFrame" => self.frame(part, item, placing),
                "p:grpSp" => {
                    let inner = item.path(&["p:grpSpPr", "a:xfrm"]).and_then(|x| {
                        let (ox, oy, ex, ey) = rect_of(x)?;
                        let (cx, cy) = (x.get("a:chOff")?, x.get("a:chExt")?);
                        let (cox, coy, cex, cey) = (cx.num("x")?, cx.num("y")?, cy.num("cx")?.max(1.0), cy.num("cy")?.max(1.0));
                        let (sx, sy) = (ex / cex, ey / cey);
                        Some(Placing { sx: placing.sx * sx, sy: placing.sy * sy, dx: placing.dx + placing.sx * (ox - cox * sx), dy: placing.dy + placing.sy * (oy - coy * sy) })
                    });
                    self.items(part, item, inner.unwrap_or(placing), placeholders);
                }
                _ => {}
            }
        }
    }

    fn place(&self, chain: &[&Node], placing: Placing, tag: &str) -> Option<(f32, f32, f32, f32)> {
        let rect = chain.iter().find_map(|n| n.get(tag).and_then(|s| s.get("a:xfrm")).or_else(|| n.get("p:xfrm")).and_then(rect_of))?;
        self.percent(placing.apply(rect))
    }

    fn shape(&mut self, part: &Part, item: &Node, ph: Option<&Ph>, placing: Placing) {
        let chain = inherited(self.layout, self.master, item, ph);
        let Some((x, y, w, h)) = self.place(&chain, placing, "p:spPr") else { return };
        let sp = chain.iter().find_map(|n| n.get("p:spPr").filter(|s| s.get("a:prstGeom").is_some() || s.get("a:custGeom").is_some()));
        let geom = sp.and_then(|s| s.get("a:prstGeom")).and_then(|g| g.attr("prst")).unwrap_or_else(|| "rect".into());
        let style = item.get("p:style");
        // Its fill: its own, else its style's, else none.
        let own_fill = chain.iter().find_map(|n| n.get("p:spPr").and_then(|s| s.kids.iter().find(|k| k.name.ends_with("Fill") && k.name != "a:blipFill")));
        let style_colour = |r: &str| style.and_then(|s| s.get(r)).filter(|f| f.num("idx").unwrap_or(0.0) > 0.0).and_then(|f| f.kids.iter().find_map(|c| self.pal.colour(c, None)));
        let fill = match own_fill {
            Some(f) if f.name == "a:noFill" => None,
            Some(f) => self.pal.fill(f, style_colour("a:fillRef").as_deref()),
            None => style_colour("a:fillRef"),
        };
        let ln = chain.iter().find_map(|n| n.get("p:spPr").and_then(|s| s.get("a:ln")));
        let line = match ln.and_then(|l| l.kids.iter().find(|k| k.name.ends_with("Fill"))) {
            Some(f) if f.name == "a:noFill" => None,
            Some(f) => self.pal.fill(f, style_colour("a:lnRef").as_deref()),
            None => style_colour("a:lnRef"),
        };
        // A line is drawn as a thin box of its colour.
        if item.name == "p:cxnSp" || geom == "line" || geom.contains("Connector") {
            if let Some(c) = line {
                let (w, h) = (w.max(LINE_PERCENT), h.max(LINE_PERCENT));
                self.shapes.push(Shape { kind: "rect".into(), x, y, w: w.min(100.0 - x), h: h.min(100.0 - y), fill: Some(format!("#{c}")), ..Shape::default() });
            }
            return;
        }
        let font_colour = style.and_then(|s| s.get("a:fontRef")).and_then(|f| f.kids.iter().find_map(|c| self.pal.colour(c, None)));
        let body = self.paragraphs(part, &chain, ph, font_colour.as_deref());
        if body.iter().all(|p| p.runs.is_empty()) && fill.is_none() && line.is_none() {
            return;
        }
        let kind = match geom.as_str() {
            "roundRect" | "snip1Rect" | "round1Rect" | "round2SameRect" => "rounded",
            "ellipse" | "circle" => "ellipse",
            "rightArrow" | "chevron" | "homePlate" => "arrow",
            _ if fill.is_none() && line.is_none() => "text",
            _ => "rect",
        };
        let anchor = chain.iter().find_map(|n| n.path(&["p:txBody", "a:bodyPr"]).and_then(|b| b.attr("anchor")));
        let anchor = match (anchor.as_deref(), kind) {
            (Some("ctr"), "text") => Some("middle"),
            (Some("b"), _) => Some("bottom"),
            (Some("t") | None, k) if k != "text" => Some("top"),
            _ => None,
        };
        let hex = |c: Option<String>| c.map(|c| format!("#{c}"));
        self.shapes.push(Shape { kind: kind.into(), x, y, w, h, fill: hex(fill), line: hex(line), body, anchor: anchor.map(String::from), ..Shape::default() });
    }

    /// A shape's paragraphs with every run's look as it shows.
    fn paragraphs(&self, part: &Part, chain: &[&Node], ph: Option<&Ph>, font_colour: Option<&str>) -> Vec<Para> {
        let Some(body) = chain[0].get("p:txBody") else { return vec![] };
        let scale = body.path(&["a:bodyPr", "a:normAutofit"]).and_then(|a| a.num("fontScale")).map_or(1.0, |s| s / WHOLE);
        let style = match ph {
            Some(p) if p.titled() => self.styles.title,
            Some(_) => self.styles.body,
            None => self.styles.other,
        };
        let mut out = vec![];
        for p in body.kids.iter().filter(|k| k.name == "a:p") {
            let ppr = p.get("a:pPr");
            let level = ppr.and_then(|x| x.num("lvl")).unwrap_or(0.0) as u8;
            let lvl = format!("a:lvl{}pPr", level + 1);
            // The level's properties, nearest first: the paragraph, its
            // shape's list styles up the chain, then the master's style.
            let mut levels: Vec<&Node> = ppr.into_iter().collect();
            levels.extend(chain.iter().filter_map(|n| n.path(&["p:txBody", "a:lstStyle"]).and_then(|l| l.get(&lvl))));
            levels.extend(style.and_then(|s| s.get(&lvl)));
            let first = |f: &dyn Fn(&Node) -> Option<String>| levels.iter().find_map(|n| f(n));
            let align = first(&|n| n.attr("algn")).and_then(|a| match a.as_str() {
                "ctr" => Some(Align::Center),
                "r" => Some(Align::Right),
                "just" | "dist" => Some(Align::Justify),
                _ => None,
            });
            let bullet = levels
                .iter()
                .find_map(|n| {
                    if n.get("a:buNone").is_some() {
                        Some(false)
                    } else if n.get("a:buChar").is_some() || n.get("a:buAutoNum").is_some() || n.get("a:buBlip").is_some() {
                        Some(true)
                    } else {
                        None
                    }
                })
                .unwrap_or(false);
            let defs: Vec<&Node> = levels.iter().filter_map(|n| n.get("a:defRPr")).collect();
            let size = defs.iter().find_map(|d| d.num("sz")).map(|s| s / 100.0).unwrap_or(match ph {
                Some(p) if p.titled() => TITLE_PT,
                Some(_) => BODY_PT[usize::from(level.min(4))],
                None => OTHER_PT,
            });
            let base = Para { bullet, level: level.min(MAX_LEVEL), align, runs: vec![] };
            let mut para = base.clone();
            for r in &p.kids {
                if r.name == "a:br" {
                    out.push(std::mem::replace(&mut para, base.clone()));
                    continue;
                }
                if r.name != "a:r" && r.name != "a:fld" {
                    continue;
                }
                let text = r.get("a:t").map(|t| t.text.clone()).unwrap_or_default();
                if text.is_empty() {
                    continue;
                }
                let rpr = r.get("a:rPr");
                let props: Vec<&Node> = rpr.into_iter().chain(defs.iter().copied()).collect();
                let flag = |k: &str| props.iter().find_map(|n| n.attr(k)).is_some_and(|v| v == "1" || v == "true");
                let colour = props
                    .iter()
                    .find_map(|n| n.kids.iter().find(|k| k.name == "a:solidFill" || k.name == "a:gradFill").and_then(|f| self.pal.fill(f, None)))
                    .or_else(|| font_colour.map(String::from))
                    .or_else(|| self.pal.scheme.get(self.pal.map.get("tx1").map_or("dk1", String::as_str)).cloned());
                let face = props.iter().find_map(|n| n.get("a:latin").and_then(|l| l.attr("typeface"))).map(|f| self.pal.face(&f)).unwrap_or_else(|| {
                    if ph.is_some_and(Ph::titled) {
                        self.pal.major.clone()
                    } else {
                        self.pal.minor.clone()
                    }
                });
                let sz = rpr.and_then(|n| n.num("sz")).map_or(size, |s| s / 100.0);
                let link = rpr.and_then(|n| n.get("a:hlinkClick")).and_then(|h| h.attr("r:id")).and_then(|id| part.link(&id));
                para.runs.push(Run {
                    text,
                    bold: flag("b"),
                    italic: flag("i"),
                    underline: props.iter().find_map(|n| n.attr("u")).is_some_and(|u| u != "none"),
                    strike: props.iter().find_map(|n| n.attr("strike")).is_some_and(|s| s != "noStrike"),
                    size: Some(((sz * scale).clamp(MIN_PT, MAX_PT) * 10.0).round() / 10.0),
                    color: colour.map(|c| format!("#{c}")),
                    font: Some(face),
                    link,
                    ..Run::default()
                });
            }
            out.push(para);
        }
        while out.last().is_some_and(|p| p.runs.is_empty()) {
            out.pop();
        }
        out
    }

    fn picture(&mut self, part: &Part, item: &Node, ph: Option<&Ph>, placing: Placing) {
        let chain = inherited(self.layout, self.master, item, ph);
        let Some((x, y, w, h)) = self.place(&chain, placing, "p:spPr") else { return };
        let Some(src) = item.find("a:blip").and_then(|b| b.attr("r:embed")).and_then(|id| self.data_url(part, &id)) else { return };
        self.shapes.push(Shape { kind: "picture".into(), x, y, w, h, src, ..Shape::default() });
    }

    /// A picture of the part's as a data URL, when it is one a slide takes.
    fn data_url(&self, part: &Part, id: &str) -> Option<String> {
        media::data_url(&self.zip.bytes(&part.target(id)?)?).filter(|u| media::of_url(u).is_ok())
    }

    /// A table or chart in its frame.
    fn frame(&mut self, part: &Part, item: &Node, placing: Placing) {
        let Some((x, y, w, h)) = item.get("p:xfrm").and_then(rect_of).and_then(|r| self.percent(placing.apply(r))) else { return };
        let Some(data) = item.find("a:graphicData") else { return };
        if let Some(tbl) = data.get("a:tbl") {
            let rows: Vec<Vec<String>> = tbl
                .kids
                .iter()
                .filter(|r| r.name == "a:tr")
                .take(MAX_SHAPE_TABLE_ROWS)
                .map(|r| {
                    r.kids
                        .iter()
                        .filter(|c| c.name == "a:tc")
                        .take(MAX_SHAPE_TABLE_COLUMNS)
                        .map(|c| {
                            c.kids.iter().filter(|k| k.name == "a:txBody").flat_map(|b| b.kids.iter().filter(|p| p.name == "a:p").map(Node::words)).collect::<Vec<_>>().join("\n")
                        })
                        .collect()
                })
                .collect();
            if !rows.is_empty() {
                self.shapes.push(Shape { kind: "table".into(), x, y, w, h, rows, ..Shape::default() });
            }
        } else if let Some(c) = data.find("c:chart") {
            let chart = c.attr("r:id").and_then(|id| part.target(&id)).and_then(|p| self.zip.text(&p)).and_then(|x| chart_of(&x));
            if chart.is_some() {
                self.shapes.push(Shape { kind: "chart".into(), x, y, w, h, chart, ..Shape::default() });
            }
        }
    }

    /// The slide's background: its own, else its layout's, else its master's.
    fn background(&mut self, parts: &[&Part]) -> Option<String> {
        for p in parts {
            let Some(bg) = p.root.find("p:cSld").and_then(|c| c.get("p:bg")) else { continue };
            if let Some(pr) = bg.get("p:bgPr") {
                if let Some(id) = pr.get("a:blipFill").and_then(|b| b.find("a:blip")).and_then(|b| b.attr("r:embed")) {
                    if let Some(src) = self.data_url(p, &id) {
                        self.shapes.insert(0, Shape { kind: "picture".into(), x: 0.0, y: 0.0, w: 100.0, h: 100.0, src, ..Shape::default() });
                    }
                    return None;
                }
                return pr.kids.iter().find_map(|f| self.pal.fill(f, None));
            }
            if let Some(r) = bg.get("p:bgRef") {
                return r.kids.iter().find_map(|c| self.pal.colour(c, None));
            }
        }
        None
    }
}

/// Whether a part shows its master's shapes.
fn shows_master(root: &Node) -> bool {
    root.kids.first().and_then(|k| k.attr("showMasterSp")).is_none_or(|v| v != "0")
}

/// The presentation's slide size in EMU.
pub(super) fn slide_size(zip: &Zip) -> (f32, f32) {
    let p = zip.text("ppt/presentation.xml").map(|x| tree(&x));
    let sz = p.as_ref().and_then(|p| p.find("p:sldSz"));
    (sz.and_then(|s| s.num("cx")).unwrap_or(12_192_000.0), sz.and_then(|s| s.num("cy")).unwrap_or(6_858_000.0))
}

/// One slide from elsewhere, as it looks.
pub(super) fn slide(zip: &Zip, name: &str) -> Option<Slide> {
    let part = Part::open(zip, name)?;
    let layout = part.linked("slideLayout").and_then(|l| Part::open(zip, &l));
    let master = layout.as_ref().and_then(|l| l.linked("slideMaster")).and_then(|m| Part::open(zip, &m));
    let theme = master.as_ref().and_then(|m| m.linked("theme")).and_then(|t| zip.text(&t)).map(|x| tree(&x));
    let empty = Node::default();
    let pal = Palette::of(theme.as_ref(), master.as_ref().map_or(&empty, |m| &m.root));
    let presentation = zip.text("ppt/presentation.xml").map(|x| tree(&x));
    let tx = master.as_ref().and_then(|m| m.root.find("p:txStyles"));
    let styles = Styles {
        title: tx.and_then(|t| t.get("p:titleStyle")),
        body: tx.and_then(|t| t.get("p:bodyStyle")),
        other: presentation.as_ref().and_then(|p| p.find("p:defaultTextStyle")).or_else(|| tx.and_then(|t| t.get("p:otherStyle"))),
    };
    let mut r =
        Reading { zip, pal: &pal, styles, layout: layout.as_ref().and_then(Part::tree), master: master.as_ref().and_then(Part::tree), size: slide_size(zip), shapes: vec![] };
    if shows_master(&part.root) {
        if let (Some(m), true) = (&master, layout.as_ref().is_none_or(|l| shows_master(&l.root))) {
            if let Some(t) = m.tree() {
                r.items(m, t, Placing::NONE, false);
            }
        }
        if let Some(l) = &layout {
            if let Some(t) = l.tree() {
                r.items(l, t, Placing::NONE, false);
            }
        }
    }
    if let Some(t) = part.tree() {
        r.items(&part, t, Placing::NONE, true);
    }
    let order: Vec<&Part> = [Some(&part), layout.as_ref(), master.as_ref()].into_iter().flatten().collect();
    let background = r.background(&order).or_else(|| pal.scheme.get(pal.map.get("bg1").map_or("lt1", String::as_str)).cloned());
    let notes = part.linked("notesSlide").and_then(|n| Part::open(zip, &n)).and_then(|n| {
        let t = n.tree()?;
        let body = t.kids.iter().find(|k| Ph::of(k).is_some_and(|p| p.kind == "body"))?;
        Some(
            body.kids
                .iter()
                .filter(|k| k.name == "p:txBody")
                .flat_map(|b| b.kids.iter().filter(|p| p.name == "a:p").map(Node::words))
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string(),
        )
    });
    Some(Slide { layout: "blank".into(), background: background.map(|c| format!("#{c}")), shapes: r.shapes, notes: notes.unwrap_or_default(), ..Slide::default() })
}

#[cfg(test)]
#[path = "pptx_foreign_tests.rs"]
mod tests;
