use super::*;
use crate::artifact::ooxml::media;

fn run(text: &str) -> Run {
    Run { text: text.into(), ..Run::default() }
}

fn point(text: &str) -> Para {
    Para { runs: vec![run(text)], bullet: true, ..Para::default() }
}

/// A presentation with everything a deck has: a theme, every layout, rich
/// words, pictures, a table, a chart, big numbers, shapes, a background of
/// its own and speaker notes.
pub(crate) fn polished() -> Deck {
    let photo = media::data_url(&media::tests::png(64, 32)).unwrap();
    let s = |layout: &str| Slide { layout: layout.into(), ..Slide::default() };
    Deck {
        theme: Theme {
            background: Some("#FAFAF7".into()),
            text: Some("#111827".into()),
            accent: Some("#C2410C".into()),
            heading_font: Some("Georgia".into()),
            body_font: Some("Inter".into()),
        },
        size: None,
        slides: vec![
            Slide { title: "Spring retreat".into(), subtitle: "Three days by the lake".into(), notes: "Welcome everyone.\nKeep it short.".into(), ..s("title") },
            Slide { title: "Plan".into(), subtitle: "Part one".into(), ..s("section") },
            Slide {
                title: "What we will do".into(),
                subtitle: "Friday to Sunday".into(),
                body: vec![
                    Para {
                        runs: vec![run("Book the "), Run { text: "lodge".into(), bold: true, color: Some("#C2410C".into()), ..run("") }, run(" by Friday")],
                        bullet: true,
                        ..Para::default()
                    },
                    Para { runs: vec![Run { text: "Deposit paid".into(), italic: true, highlight: Some("#FDE68A".into()), ..run("") }], bullet: true, level: 1, ..Para::default() },
                    Para {
                        runs: vec![Run { text: "the booking page".into(), underline: true, link: Some("https://example.com/book".into()), ..run("") }],
                        align: Some(Align::Right),
                        ..Para::default()
                    },
                    Para {
                        runs: vec![
                            Run { text: "make book".into(), code: true, ..run("") },
                            Run { text: " big".into(), size: Some(28.0), font: Some("Arial".into()), strike: true, ..run("") },
                        ],
                        ..Para::default()
                    },
                ],
                ..s("bullets")
            },
            Slide { title: "Before and after".into(), body: vec![point("Paper forms")], right: vec![point("One shared sheet")], ..s("two_column") },
            Slide { title: "The lodge".into(), picture: photo.clone(), body: vec![point("Twelve rooms"), point("A dock")], ..s("picture") },
            Slide { title: "See you there".into(), subtitle: "June 6 to 8".into(), picture: photo.clone(), ..s("cover") },
            Slide { body: vec![Para { runs: vec![run("Start small, then grow.")], align: Some(Align::Center), ..Para::default() }], subtitle: "Jillian".into(), ..s("quote") },
            Slide { title: "Costs".into(), table: vec![vec!["Item".into(), "Cost".into()], vec!["Lodge".into(), "1200".into()], vec!["Food".into(), "400".into()]], ..s("table") },
            Slide {
                title: "Sign-ups".into(),
                chart: Some(Chart {
                    kind: "bar".into(),
                    title: "By week".into(),
                    labels: vec!["W1".into(), "W2".into()],
                    series: vec![Series { name: "People".into(), values: vec![10.0, 20.5] }],
                }),
                body: vec![point("Doubled in a week")],
                ..s("chart")
            },
            Slide {
                title: "In numbers".into(),
                stats: vec![
                    Stat { value: "42".into(), label: "people".into() },
                    Stat { value: "3".into(), label: "days".into() },
                    Stat { value: "$1.6k".into(), label: "budget".into() },
                ],
                ..s("stats")
            },
            Slide {
                background: Some("#0F172A".into()),
                shapes: vec![
                    Shape {
                        kind: "rounded".into(),
                        x: 10.0,
                        y: 20.0,
                        w: 40.0,
                        h: 25.0,
                        fill: Some("#FDE68A".into()),
                        line: Some("#C2410C".into()),
                        body: vec![Para { runs: vec![run("Day one")], ..Para::default() }],
                        ..Shape::default()
                    },
                    Shape { kind: "arrow".into(), x: 52.5, y: 27.5, w: 8.0, h: 10.0, fill: Some("#C2410C".into()), ..Shape::default() },
                    Shape { kind: "text".into(), x: 62.5, y: 20.0, w: 30.0, h: 25.0, body: vec![Para { runs: vec![run("Day two")], ..Para::default() }], ..Shape::default() },
                    Shape { kind: "picture".into(), x: 10.0, y: 55.0, w: 30.0, h: 30.0, src: photo, ..Shape::default() },
                    Shape {
                        kind: "table".into(),
                        x: 45.0,
                        y: 55.0,
                        w: 25.0,
                        h: 20.0,
                        rows: vec![vec!["Day".into(), "Who".into()], vec!["Fri".into(), "All".into()]],
                        ..Shape::default()
                    },
                    Shape {
                        kind: "chart".into(),
                        x: 72.0,
                        y: 55.0,
                        w: 25.0,
                        h: 35.0,
                        chart: Some(Chart {
                            kind: "line".into(),
                            labels: vec!["a".into(), "b".into()],
                            series: vec![Series { name: "n".into(), values: vec![1.0, 2.0] }],
                            ..Chart::default()
                        }),
                        ..Shape::default()
                    },
                    Shape {
                        kind: "text".into(),
                        x: 45.0,
                        y: 80.0,
                        w: 25.0,
                        h: 10.0,
                        anchor: Some("bottom".into()),
                        body: vec![Para { runs: vec![run("Low")], ..Para::default() }],
                        ..Shape::default()
                    },
                ],
                ..s("blank")
            },
        ],
    }
}

/// Every part of a polished presentation is in its .pptx as PowerPoint
/// keeps it, and the file reads back as the presentation it was written from.
#[test]
fn a_polished_presentation_reads_back_from_its_file() {
    let d = polished();
    assert_eq!(d.problem(), None);
    let file = pptx(&d);
    let parts = crate::artifact::ooxml::tests::unzip(&file);
    let theme = &parts["ppt/theme/theme1.xml"];
    assert!(theme.contains(r#"<a:accent1><a:srgbClr val="C2410C"/></a:accent1>"#) && theme.contains(r#"<a:majorFont><a:latin typeface="Georgia"/>"#), "{theme}");
    let bullets = &parts["ppt/slides/slide3.xml"];
    assert!(bullets.contains(r#"<p:cSld name="bullets">"#) && bullets.contains(r#"<a:buChar char="&#8226;"/>"#), "{bullets}");
    assert!(bullets.contains(r#"<a:rPr lang="en-US" b="1" dirty="0"><a:solidFill><a:srgbClr val="C2410C"/></a:solidFill></a:rPr><a:t>lodge</a:t>"#), "{bullets}");
    assert!(parts["ppt/slides/_rels/slide3.xml.rels"].contains(r#"Target="https://example.com/book" TargetMode="External""#));
    assert!(parts["ppt/slides/slide5.xml"].contains("<p:pic>") && parts.contains_key("ppt/media/image1.png"), "a picture is a picture");
    assert!(parts["ppt/slides/slide8.xml"].contains("<a:tbl>"), "a table is a native table");
    assert!(parts["ppt/charts/chart1.xml"].contains("<c:barChart>"), "a chart is a native chart");
    assert!(parts["ppt/slides/slide11.xml"].contains(r#"<a:prstGeom prst="roundRect">"#), "a shape is a shape");
    assert!(parts.contains_key("ppt/notesSlides/notesSlide1.xml"), "speaker notes are notes");
    assert!(parts["[Content_Types].xml"].contains("/ppt/charts/chart1.xml"));
    assert_eq!(read(&file), Some(d.clone()));
    assert!(markup_of(&d).starts_with("# Spring retreat\n## Three days by the lake\nNotes: Welcome everyone."), "{}", markup_of(&d));
    assert_eq!(of_units(units(&d).iter().map(String::as_str)), Some(d));
}

/// A slide from elsewhere with no layout reads as its boxes, each where it
/// is, its typed bullet kept as words.
#[test]
fn a_slide_from_elsewhere_reads_as_its_boxes() {
    let box_at = |id: u32, y: u64, text: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="609600" y="{y}"/><a:ext cx="6096000" cy="685800"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
        )
    };
    let slide = format!(r#"<p:sld><p:cSld name="bullets"><p:spTree>{}{}</p:spTree></p:cSld></p:sld>"#, box_at(2, 342900, "Plan"), box_at(3, 1371600, "&#8226; Book trucks"));
    let file = crate::artifact::ooxml::zip(&[("ppt/presentation.xml".to_string(), "<p:presentation/>".to_string()), ("ppt/slides/slide1.xml".to_string(), slide)]);
    let d = read(&file).expect("a presentation");
    let s = &d.slides[0];
    assert_eq!(s.layout, "blank");
    let got: Vec<(f32, f32, String)> = s.shapes.iter().map(|sh| (sh.x, sh.y, sh.body[0].runs[0].text.clone())).collect();
    assert_eq!(got, vec![(5.0, 5.0, "Plan".to_string()), (5.0, 20.0, "\u{2022} Book trucks".to_string())]);
    assert_eq!(read(b"not a zip"), None);
}

/// Magnus is told what is wrong, slide by slide.
#[test]
fn a_bad_slide_is_named() {
    let bad = |f: &dyn Fn(&mut Deck)| {
        let mut d = polished();
        f(&mut d);
        d.problem().unwrap_or_default()
    };
    assert!(bad(&|d| d.slides[4].picture = "https://example.com/a.png".into()).starts_with("slide 5: an image's src is a data URL"));
    assert!(bad(&|d| d.slides[0].layout = "grid".into()).contains("layout \"grid\" is not one of"));
    assert!(bad(&|d| d.theme.accent = Some("orange".into())).contains("theme accent"));
    assert!(bad(&|d| d.slides[10].shapes[0].x = 90.0).contains("stays on it"));
    assert!(bad(&|d| d.slides[7].table.clear()).contains("a table slide has a table"));
}

/// A slide with no layout named takes the one its content asks for.
#[test]
fn a_slides_layout_follows_from_what_it_holds() {
    let laid = |s: Slide| s.laid_out().layout;
    assert_eq!(laid(Slide { title: "Hi".into(), ..Slide::default() }), "title");
    assert_eq!(laid(Slide { body: vec![point("a")], ..Slide::default() }), "bullets");
    assert_eq!(laid(Slide { picture: "x".into(), ..Slide::default() }), "cover");
    assert_eq!(laid(Slide { picture: "x".into(), body: vec![point("a")], ..Slide::default() }), "picture");
    assert_eq!(laid(Slide { right: vec![point("b")], body: vec![point("a")], ..Slide::default() }), "two_column");
}
