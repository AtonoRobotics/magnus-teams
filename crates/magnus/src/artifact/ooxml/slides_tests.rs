use super::*;

fn talk() -> Deck {
    let s = |layout: &str| Slide { layout: layout.into(), ..Slide::default() };
    Deck {
        slides: vec![
            Slide { title: "Logistics pilot".into(), subtitle: "Two weeks with Jillian".into(), ..s("title") },
            Slide { title: "Steps".into(), items: vec!["Book trucks".into(), "Call the depot".into()], ..s("bullets") },
            Slide { title: "Why now".into(), text: "Fuel costs rose.\nDrivers are free in March.".into(), ..s("text") },
            Slide { text: "Start small.".into(), subtitle: "Jillian".into(), ..s("quote") },
            Slide { title: "Costs".into(), columns: vec!["Item".into(), "Cost".into()], rows: vec![vec!["Trucks".into(), "1200".into()]], ..s("table") },
        ],
    }
}

/// A slide python-pptx or PowerPoint wrote names no layout: its first box is
/// its title and the rest its text.
#[test]
fn a_slide_from_elsewhere_reads_as_its_title_and_text() {
    let xml = r#"<p:sld><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Plan</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:txBody><a:p><a:r><a:t>Book trucks</a:t></a:r></a:p><a:p><a:r><a:t>Call the depot</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
    let s = slide_of(xml);
    assert_eq!((s.layout.as_str(), s.title.as_str(), s.text.as_str()), ("text", "Plan", "Book trucks\nCall the depot"));
}

/// The .pptx written from slides reads back as the same slides, each
/// named by its layout in the file.
#[test]
fn a_presentation_reads_back_from_its_file() {
    let d = talk();
    let file = pptx(&d);
    let parts = crate::artifact::ooxml::tests::unzip(&file);
    assert!(parts["ppt/slides/slide2.xml"].contains(r#"<p:cSld name="bullets">"#), "{}", parts["ppt/slides/slide2.xml"]);
    assert_eq!(read(&file), Some(d.clone()));
    assert!(markup_of(&d).starts_with("# Logistics pilot\n## Two weeks with Jillian\n\n---\n\n# Steps\n- Book trucks"), "it reads as text: {}", markup_of(&d));
    assert_eq!(of_units(units(&d).iter().map(String::as_str)), Some(d));
    assert_eq!(read(b"not a zip"), None);
}
