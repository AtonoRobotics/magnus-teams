//! Where each layout places what a slide holds, and how its words look by
//! default: the same places and looks the app draws (desktop/ui/slide-doc.js
//! `PLACES` and `look`), so a slide looks the same in the app and in
//! PowerPoint. Places are in percent of the slide's width and height; sizes in
//! points on a 960 by 540 point slide.
use super::media;
use super::slides::{mix, Slide, Theme};

/// Where something sits, in percent of the slide from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

const fn at(x: f32, y: f32, w: f32, h: f32) -> Frame {
    Frame { x, y, w, h }
}

/// What a place on a slide holds. `Bar`, `Shade` and `Mark` are the layout's
/// own decoration: an accent rule, a cover's shading, a quote's mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Title,
    Subtitle,
    Body,
    Right,
    Picture,
    Table,
    Chart,
    Stat(usize),
    Bar,
    Shade,
    Mark,
}

impl Role {
    /// Its name in the file, by which it is read back.
    pub fn name(self) -> String {
        match self {
            Role::Title => "Title".into(),
            Role::Subtitle => "Subtitle".into(),
            Role::Body => "Body".into(),
            Role::Right => "Right".into(),
            Role::Picture => "Picture".into(),
            Role::Table => "Table".into(),
            Role::Chart => "Chart".into(),
            Role::Stat(i) => format!("Stat {}", i + 1),
            Role::Bar => "Bar".into(),
            Role::Shade => "Shade".into(),
            Role::Mark => "Mark".into(),
        }
    }
}

/// The places of a content slide's heading: title, subtitle and accent rule.
const HEAD: [(Role, Frame); 3] = [(Role::Title, at(6.0, 5.0, 88.0, 13.0)), (Role::Subtitle, at(6.0, 18.5, 88.0, 6.0)), (Role::Bar, at(6.0, 25.5, 4.0, 0.6))];
/// Where a content slide's body starts and how tall it is.
const BODY_TOP: f32 = 29.0;
const BODY_HEIGHT: f32 = 63.0;
/// The gap between big numbers, in percent of the slide's width.
const STAT_GAP: f32 = 3.0;

/// Each place the slide's layout has, in drawing order.
pub fn placed(s: &Slide) -> Vec<(Role, Frame)> {
    let body = |x: f32, w: f32| at(x, BODY_TOP, w, BODY_HEIGHT);
    match s.layout.as_str() {
        "title" => vec![(Role::Title, at(8.0, 28.0, 84.0, 24.0)), (Role::Bar, at(8.0, 54.0, 7.0, 0.9)), (Role::Subtitle, at(8.0, 57.0, 84.0, 14.0))],
        "section" => vec![(Role::Title, at(8.0, 34.0, 84.0, 20.0)), (Role::Bar, at(8.0, 56.0, 7.0, 0.9)), (Role::Subtitle, at(8.0, 59.0, 84.0, 12.0))],
        "cover" => vec![
            (Role::Picture, at(0.0, 0.0, 100.0, 100.0)),
            (Role::Shade, at(0.0, 55.0, 100.0, 45.0)),
            (Role::Title, at(6.0, 60.0, 88.0, 19.0)),
            (Role::Subtitle, at(6.0, 80.0, 88.0, 10.0)),
        ],
        "picture" => vec![
            (Role::Picture, at(0.0, 0.0, 46.0, 100.0)),
            (Role::Title, at(51.0, 8.0, 43.0, 15.0)),
            (Role::Subtitle, at(51.0, 23.5, 43.0, 6.0)),
            (Role::Bar, at(51.0, 30.5, 4.0, 0.6)),
            (Role::Body, at(51.0, 34.0, 43.0, 58.0)),
        ],
        "quote" => vec![(Role::Mark, at(8.0, 6.0, 12.0, 24.0)), (Role::Body, at(12.0, 26.0, 76.0, 42.0)), (Role::Subtitle, at(12.0, 70.0, 76.0, 8.0))],
        "blank" => vec![],
        layout => {
            let mut v = HEAD.to_vec();
            match layout {
                "two_column" => v.extend([(Role::Body, body(6.0, 42.5)), (Role::Right, body(51.5, 42.5))]),
                "table" => v.push((Role::Table, body(6.0, 88.0))),
                "chart" if s.body.is_empty() => v.push((Role::Chart, body(6.0, 88.0))),
                "chart" => v.extend([(Role::Chart, body(6.0, 58.0)), (Role::Body, body(67.0, 27.0))]),
                "stats" => {
                    let n = s.stats.len().max(1);
                    let w = (88.0 - STAT_GAP * (n - 1) as f32) / n as f32;
                    v.extend((0..n).map(|i| (Role::Stat(i), at(6.0 + i as f32 * (w + STAT_GAP), 34.0, w, 34.0))));
                    v.push((Role::Body, at(6.0, 74.0, 88.0, 18.0)));
                }
                _ => v.push((Role::Body, body(6.0, 88.0))),
            }
            v
        }
    }
}

/// How a place's words look unless a run says otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    /// RRGGBB.
    pub color: String,
    pub font: String,
    /// `l` or `ctr`.
    pub align: &'static str,
    /// Where the words sit in their box: `t`, `ctr` or `b`.
    pub anchor: &'static str,
}

/// The colour behind a slide, RRGGBB.
pub fn backdrop(s: &Slide, t: &Theme) -> String {
    s.background.as_deref().and_then(media::hex).unwrap_or_else(|| if s.layout == "section" { t.accent() } else { t.background() })
}

/// The colour words are on a slide: white on a dark one or a cover.
pub fn ink(s: &Slide, t: &Theme) -> String {
    if s.layout == "cover" || media::dark(&backdrop(s, t)) {
        "FFFFFF".into()
    } else {
        t.text()
    }
}

/// The accent rule's and bullets' colour: the theme's accent, or the words'
/// colour where the slide is the accent.
pub fn accent(s: &Slide, t: &Theme) -> String {
    if backdrop(s, t) == t.accent() {
        ink(s, t)
    } else {
        t.accent()
    }
}

/// How a role's words look on the slide.
pub fn look(role: Role, s: &Slide, t: &Theme) -> Look {
    let ink = ink(s, t);
    let back = if s.layout == "cover" { "000000".to_string() } else { backdrop(s, t) };
    let muted = mix(&ink, &back, 0.3);
    let heading = |size: f32| Look { size, bold: true, italic: false, color: ink.clone(), font: t.heading_font(), align: "l", anchor: "b" };
    let text = |size: f32, color: &str| Look { size, bold: false, italic: false, color: color.to_string(), font: t.body_font(), align: "l", anchor: "t" };
    match (role, s.layout.as_str()) {
        (Role::Title, "title") => heading(44.0),
        (Role::Title, "section" | "cover") => heading(40.0),
        (Role::Title, "picture") => heading(28.0),
        (Role::Title, _) => heading(30.0),
        (Role::Subtitle, "title") => text(22.0, &muted),
        (Role::Subtitle, "section" | "cover") => text(20.0, &muted),
        (Role::Subtitle, "quote") => text(18.0, &accent(s, t)),
        (Role::Subtitle, _) => text(16.0, &muted),
        (Role::Body | Role::Right, "quote") => Look { italic: true, font: t.heading_font(), ..text(30.0, &ink) },
        (Role::Body | Role::Right, "two_column" | "picture") => text(18.0, &ink),
        (Role::Body, "chart") => text(16.0, &ink),
        (Role::Body, "stats") => Look { align: "ctr", ..text(16.0, &muted) },
        (Role::Stat(_), _) => Look { align: "ctr", anchor: "ctr", ..heading(54.0) },
        (Role::Mark, _) => Look { color: accent(s, t), ..heading(120.0) },
        _ => text(20.0, &ink),
    }
}

/// How a shape's words look: centred in a filled shape, white on a dark one.
pub fn shape_look(kind: &str, fill: Option<&str>, s: &Slide, t: &Theme) -> Look {
    let color = match fill.and_then(media::hex) {
        Some(f) if media::dark(&f) => "FFFFFF".into(),
        Some(_) => t.text(),
        None => ink(s, t),
    };
    let boxed = kind != "text";
    Look { size: 18.0, bold: false, italic: false, color, font: t.body_font(), align: if boxed { "ctr" } else { "l" }, anchor: if boxed { "ctr" } else { "t" } }
}
