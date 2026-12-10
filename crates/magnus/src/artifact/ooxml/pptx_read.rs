//! A .pptx read back into its slides (`slides::Deck`). A file Magnus wrote
//! (`pptx::write`) names each slide's layout and each place's role, so it
//! reads back as it was written: its theme, rich text, pictures, table,
//! chart, numbers, shapes, background and notes. A file from PowerPoint reads
//! as its first box's words for the title and the other boxes' paragraphs
//! for the text, with its first picture.
use super::media;
use super::pptx::{CODE_FONT, SLIDE_HEIGHT_EMU, SLIDE_WIDTH_EMU};
use super::slides::{Chart, Deck, Para, Series, Shape, Slide, Stat, Theme, LAYOUTS, PLAIN_ACCENT, PLAIN_BACKGROUND, PLAIN_FONT, PLAIN_TEXT};
use super::view::{numbered, unescape, Zip};
use super::word::{Align, Run};
use std::collections::BTreeMap;

/// One tag or the text between tags; a tag that closes itself is an Open and a Close.
enum Ev<'a> {
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(&'a str),
}

fn events(xml: &str) -> Vec<Ev<'_>> {
    let mut out = vec![];
    let mut rest = xml;
    while !rest.is_empty() {
        if let Some(tag) = rest.strip_prefix('<') {
            let Some(end) = tag.find('>') else { break };
            let inner = &tag[..end];
            rest = &tag[end + 1..];
            if inner.starts_with('?') || inner.starts_with('!') {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                out.push(Ev::Close(name.trim()));
                continue;
            }
            let closed = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            out.push(Ev::Open(name, attrs));
            if closed {
                out.push(Ev::Close(name));
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            out.push(Ev::Text(&rest[..end]));
            rest = &rest[end..];
        }
    }
    out
}

/// An attribute's value, by its whole name.
fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let mut from = 0;
    while let Some(i) = attrs[from..].find(&key) {
        let at = from + i;
        if at == 0 || attrs.as_bytes()[at - 1].is_ascii_whitespace() {
            return attrs[at + key.len()..].split('"').next();
        }
        from = at + key.len();
    }
    None
}

/// A part's relationships: id to target and whether it is outside the file.
fn rels(zip: &Zip, part: &str) -> BTreeMap<String, (String, bool)> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let Some(x) = zip.text(&format!("{dir}/_rels/{file}.rels")) else { return BTreeMap::new() };
    events(&x)
        .into_iter()
        .filter_map(|e| match e {
            Ev::Open("Relationship", a) => Some((attr(a, "Id")?.to_string(), (unescape(attr(a, "Target")?), attr(a, "TargetMode") == Some("External")))),
            _ => None,
        })
        .collect()
}

/// A target relative to a part, as a path in the file.
fn resolved(part: &str, target: &str) -> String {
    let mut dir: Vec<&str> = part.rsplit_once('/').map_or(vec![], |(d, _)| d.split('/').collect());
    for seg in target.split('/') {
        match seg {
            ".." => {
                dir.pop();
            }
            "." | "" => {}
            s => dir.push(s),
        }
    }
    dir.join("/")
}

/// One thing on a slide, as read.
#[derive(Default)]
struct Item {
    name: String,
    descr: String,
    frame: Option<(u64, u64, u64, u64)>,
    geom: String,
    fill: Option<String>,
    line: Option<String>,
    paras: Vec<Para>,
    embed: String,
    rows: Vec<Vec<String>>,
    chart: String,
}

impl Item {
    fn text(&self) -> String {
        self.paras.iter().map(Para::plain).collect::<Vec<_>>().join("\n")
    }
    /// Its paragraphs, an empty box as none.
    fn body(self) -> Vec<Para> {
        if self.paras.len() == 1 && self.paras[0] == Para::default() {
            vec![]
        } else {
            self.paras
        }
    }
}

/// A slide's XML as its layout name, background and the things on it.
fn things(xml: &str, links: &BTreeMap<String, (String, bool)>) -> (String, Option<String>, Vec<Item>) {
    let (mut layout, mut background, mut items) = (String::new(), None, Vec::<Item>::new());
    let mut stack: Vec<&str> = vec![];
    let (mut para, mut run, mut cell, mut row): (Option<Para>, Option<Run>, Option<Vec<String>>, Vec<String>) = (None, None, None, vec![]);
    let inside = |stack: &[&str], name: &str| stack.contains(&name);
    for e in events(xml) {
        match e {
            Ev::Open(name, a) => {
                match name {
                    "p:cSld" => layout = attr(a, "name").map(unescape).unwrap_or_default(),
                    "p:sp" | "p:pic" | "p:graphicFrame" if !inside(&stack, "p:sp") => items.push(Item::default()),
                    "p:cNvPr" => {
                        if let Some(it) = items.last_mut().filter(|it| it.name.is_empty()) {
                            it.name = attr(a, "name").map(unescape).unwrap_or_default();
                            it.descr = attr(a, "descr").map(unescape).unwrap_or_default();
                        }
                    }
                    "a:off" | "a:ext" if inside(&stack, "a:xfrm") || inside(&stack, "p:xfrm") => {
                        if let Some(it) = items.last_mut() {
                            let n = |k: &str| attr(a, k).and_then(|v| v.parse::<u64>().ok());
                            let f = it.frame.get_or_insert((0, 0, 0, 0));
                            if name == "a:off" {
                                (f.0, f.1) = (n("x").unwrap_or(f.0), n("y").unwrap_or(f.1));
                            } else {
                                (f.2, f.3) = (n("cx").unwrap_or(f.2), n("cy").unwrap_or(f.3));
                            }
                        }
                    }
                    "a:prstGeom" if inside(&stack, "p:spPr") => {
                        if let Some(it) = items.last_mut() {
                            it.geom = attr(a, "prst").unwrap_or_default().to_string();
                        }
                    }
                    "a:srgbClr" => {
                        let c = attr(a, "val").and_then(media::hex).map(|c| format!("#{c}"));
                        if inside(&stack, "a:rPr") {
                            if let Some(r) = run.as_mut() {
                                if inside(&stack, "a:highlight") {
                                    r.highlight = c;
                                } else if inside(&stack, "a:solidFill") {
                                    r.color = c;
                                }
                            }
                        } else if inside(&stack, "p:bg") {
                            background = c;
                        } else if inside(&stack, "p:spPr") && inside(&stack, "a:solidFill") && !inside(&stack, "a:lstStyle") {
                            if let Some(it) = items.last_mut() {
                                if inside(&stack, "a:ln") {
                                    it.line = c;
                                } else {
                                    it.fill = c;
                                }
                            }
                        }
                    }
                    "a:p" if !inside(&stack, "a:lstStyle") => para = Some(Para::default()),
                    "a:pPr" => {
                        if let Some(p) = para.as_mut() {
                            p.level = attr(a, "lvl").and_then(|v| v.parse().ok()).unwrap_or(0);
                            p.align = match attr(a, "algn") {
                                Some("ctr") => Some(Align::Center),
                                Some("r") => Some(Align::Right),
                                Some("just") => Some(Align::Justify),
                                Some("l") => Some(Align::Left),
                                _ => None,
                            };
                        }
                    }
                    "a:buChar" | "a:buAutoNum" => {
                        if let Some(p) = para.as_mut() {
                            p.bullet = true;
                        }
                    }
                    "a:r" => run = Some(Run::default()),
                    "a:rPr" => {
                        if let Some(r) = run.as_mut() {
                            r.size = attr(a, "sz").and_then(|v| v.parse::<f32>().ok()).map(|v| v / 100.0);
                            r.bold = attr(a, "b") == Some("1");
                            r.italic = attr(a, "i") == Some("1");
                            r.underline = attr(a, "u").is_some_and(|u| u != "none");
                            r.strike = attr(a, "strike").is_some_and(|u| u != "noStrike");
                        }
                    }
                    "a:latin" if inside(&stack, "a:rPr") => {
                        if let Some(r) = run.as_mut() {
                            match attr(a, "typeface").map(unescape) {
                                Some(f) if f == CODE_FONT => r.code = true,
                                Some(f) if !f.is_empty() => r.font = Some(f),
                                _ => {}
                            }
                        }
                    }
                    "a:hlinkClick" if inside(&stack, "a:rPr") => {
                        if let (Some(r), Some(id)) = (run.as_mut(), attr(a, "r:id")) {
                            r.link = links.get(id).map(|(to, _)| to.clone());
                        }
                    }
                    "a:tc" => cell = Some(vec![]),
                    "a:tr" => row = vec![],
                    "a:blip" => {
                        if let Some(it) = items.last_mut() {
                            it.embed = attr(a, "r:embed").unwrap_or_default().to_string();
                        }
                    }
                    "c:chart" => {
                        if let Some(it) = items.last_mut() {
                            it.chart = attr(a, "r:id").unwrap_or_default().to_string();
                        }
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Ev::Text(t) if stack.last() == Some(&"a:t") => {
                if let Some(r) = run.as_mut() {
                    r.text.push_str(&unescape(t));
                }
            }
            Ev::Text(_) => {}
            Ev::Close(name) => {
                if let Some(at) = stack.iter().rposition(|n| *n == name) {
                    stack.truncate(at);
                }
                match name {
                    "a:r" => {
                        if let (Some(r), Some(p)) = (run.take(), para.as_mut()) {
                            p.runs.push(r);
                        }
                    }
                    "a:p" => {
                        if let Some(p) = para.take() {
                            match cell.as_mut() {
                                Some(c) => c.push(p.plain()),
                                None => {
                                    if let Some(it) = items.last_mut() {
                                        it.paras.push(p);
                                    }
                                }
                            }
                        }
                    }
                    "a:tc" => row.push(cell.take().unwrap_or_default().join("\n")),
                    "a:tr" => {
                        if let Some(it) = items.last_mut() {
                            it.rows.push(std::mem::take(&mut row));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    (layout, background, items)
}

/// A chart part back as the chart it draws.
fn chart_of(xml: &str) -> Option<Chart> {
    let (mut c, mut stack, mut series) = (Chart::default(), Vec::<&str>::new(), Vec::<Series>::new());
    c.kind = if xml.contains("<c:lineChart>") { "line" } else { "bar" }.into();
    let mut labels = vec![];
    for e in events(xml) {
        match e {
            Ev::Open(name, _) => {
                if name == "c:ser" {
                    series.push(Series::default());
                    labels.clear();
                }
                stack.push(name);
            }
            Ev::Close(name) => {
                if let Some(at) = stack.iter().rposition(|n| *n == name) {
                    stack.truncate(at);
                }
                if name == "c:ser" && c.labels.is_empty() {
                    c.labels = std::mem::take(&mut labels);
                }
            }
            Ev::Text(t) => {
                let t = unescape(t);
                if stack.last() == Some(&"a:t") && stack.contains(&"c:title") {
                    c.title.push_str(&t);
                } else if stack.last() == Some(&"c:v") {
                    if let Some(s) = series.last_mut() {
                        if stack.contains(&"c:tx") {
                            s.name = t;
                        } else if stack.contains(&"c:cat") {
                            labels.push(t);
                        } else if stack.contains(&"c:val") {
                            s.values.push(t.trim().parse().unwrap_or(0.0));
                        }
                    }
                }
            }
        }
    }
    c.series = series;
    (!c.series.is_empty()).then_some(c)
}

/// A paragraph that starts with a typed bullet as a bulleted point.
fn bulleted(mut p: Para) -> Para {
    if let Some(first) = p.runs.first_mut() {
        if let Some(rest) = first.text.strip_prefix('\u{2022}') {
            first.text = rest.trim_start().to_string();
            p.bullet = true;
        }
    }
    p
}

/// A place's size in percent of the slide, to a hundredth.
fn percent(v: u64, of: u64) -> f32 {
    ((v as f64 / of as f64 * 100.0) * 100.0).round() as f32 / 100.0
}

/// One slide's part back as the slide.
fn slide_of(zip: &Zip, part: &str, theme: &Theme) -> Option<Slide> {
    let xml = zip.text(part)?;
    let links = rels(zip, part);
    let picture = |embed: &str| links.get(embed).and_then(|(to, _)| zip.bytes(&resolved(part, to))).and_then(|b| media::data_url(&b)).unwrap_or_default();
    let (layout, background, items) = things(&xml, &links);
    let mut s = Slide::default();
    let notes = links.values().find(|(to, _)| to.contains("notesSlide")).and_then(|(to, _)| zip.text(&resolved(part, to)));
    if let Some(n) = notes {
        let (_, _, boxes) = things(&n, &BTreeMap::new());
        s.notes = boxes.into_iter().filter(|b| b.name == "Notes").map(|b| b.text()).collect::<Vec<_>>().join("\n");
    }
    // Magnus's earlier files named their boxes "Text N"; those and files
    // from elsewhere read by their boxes' order.
    if !LAYOUTS.contains(&layout.as_str()) || items.iter().any(|it| it.name.starts_with("Text ")) {
        // The first box's words its title, the rest its text.
        let mut words = items.iter().filter(|it| !it.paras.is_empty());
        s.title = words.next().map(Item::text).unwrap_or_default();
        s.body = words.flat_map(|it| it.paras.clone()).filter(|p| !p.plain().trim().is_empty()).map(bulleted).collect();
        s.picture = items.iter().find(|it| !it.embed.is_empty()).map(|it| picture(&it.embed)).unwrap_or_default();
        return Some(s.laid_out());
    }
    s.layout = layout;
    for it in items {
        match it.name.as_str() {
            "Title" => s.title = it.text(),
            "Subtitle" => s.subtitle = it.text(),
            "Body" => s.body = it.body(),
            "Right" => s.right = it.body(),
            "Picture" => s.picture = picture(&it.embed),
            "Table" => s.table = it.rows,
            "Chart" => s.chart = links.get(&it.chart).and_then(|(to, _)| zip.text(&resolved(part, to))).and_then(|x| chart_of(&x)),
            n if n.starts_with("Stat ") => {
                let mut ps = it.paras.iter().map(Para::plain);
                s.stats.push(Stat { value: ps.next().unwrap_or_default(), label: ps.next().unwrap_or_default() });
            }
            n if n.starts_with("Shape ") => {
                let (x, y, w, h) = it.frame.unwrap_or_default();
                let kind = if it.descr.is_empty() { "rect".to_string() } else { it.descr.clone() };
                let src = if it.embed.is_empty() { String::new() } else { picture(&it.embed) };
                s.shapes.push(Shape {
                    kind,
                    x: percent(x, SLIDE_WIDTH_EMU),
                    y: percent(y, SLIDE_HEIGHT_EMU),
                    w: percent(w, SLIDE_WIDTH_EMU),
                    h: percent(h, SLIDE_HEIGHT_EMU),
                    fill: it.fill.clone(),
                    line: it.line.clone(),
                    src,
                    body: it.body(),
                });
            }
            _ => {}
        }
    }
    // A section slide is the accent unless it says otherwise.
    let accent = format!("#{}", theme.accent());
    s.background = background.filter(|b| s.layout != "section" || *b != accent);
    Some(s)
}

/// The theme part's colours and typefaces.
fn theme_of(xml: &str) -> Theme {
    let (mut found, mut stack) = (BTreeMap::<&str, String>::new(), Vec::<&str>::new());
    for e in events(xml) {
        match e {
            Ev::Open(name, a) => {
                let slot = ["a:dk1", "a:lt1", "a:accent1"].into_iter().find(|s| stack.contains(s));
                match (name, slot) {
                    ("a:srgbClr", Some(slot)) => {
                        found.entry(slot).or_insert_with(|| attr(a, "val").and_then(media::hex).unwrap_or_default());
                    }
                    ("a:sysClr", Some(slot)) => {
                        found.entry(slot).or_insert_with(|| attr(a, "lastClr").and_then(media::hex).unwrap_or_default());
                    }
                    ("a:latin", _) if stack.contains(&"a:majorFont") || stack.contains(&"a:minorFont") => {
                        let key = if stack.contains(&"a:majorFont") { "major" } else { "minor" };
                        found.entry(key).or_insert_with(|| attr(a, "typeface").map(unescape).unwrap_or_default());
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Ev::Close(name) => {
                if let Some(at) = stack.iter().rposition(|n| *n == name) {
                    stack.truncate(at);
                }
            }
            Ev::Text(_) => {}
        }
    }
    let get = |k: &str, plain: &str| found.get(k).filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| plain.to_string());
    Theme::kept(get("a:lt1", PLAIN_BACKGROUND), get("a:dk1", PLAIN_TEXT), get("a:accent1", PLAIN_ACCENT), get("major", PLAIN_FONT), get("minor", PLAIN_FONT))
}

/// The presentation in a .pptx file's bytes, if it is one.
pub fn read(bytes: &[u8]) -> Option<Deck> {
    let zip = Zip::open(bytes)?;
    zip.text("ppt/presentation.xml")?;
    let theme = zip.text("ppt/theme/theme1.xml").map(|x| theme_of(&x)).unwrap_or_default();
    let slides = numbered(&zip, "ppt/slides/", "slide").into_iter().filter_map(|part| slide_of(&zip, part, &theme)).collect();
    Some(Deck { theme, slides })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attribute_is_found_by_its_whole_name() {
        assert_eq!(attr(r#"cx="5" x="7""#, "x"), Some("7"));
        assert_eq!(attr(r#"r:id="rId4""#, "r:id"), Some("rId4"));
        assert_eq!(attr(r#"cx="5""#, "x"), None);
    }

    #[test]
    fn a_target_resolves_from_its_part() {
        assert_eq!(resolved("ppt/slides/slide1.xml", "../media/image1.png"), "ppt/media/image1.png");
    }
}
