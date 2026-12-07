use super::*;

const TALK: &str = "# Logistics pilot\n## Two weeks with Jillian\n\n---\n\n# Steps\n- Book trucks\n- Call the depot\n\n---\n\n# Why now\nFuel costs rose.\nDrivers are free in March.\n\n---\n\n> Start small.\n## Jillian\n\n---\n\n# Costs\n| Item | Cost |\n|---|---|\n| Trucks | 1200 |\n";

/// Magnus writes a presentation as slides apart by `---`; each slide's
/// layout follows from what it holds.
#[test]
fn a_presentation_is_written_as_slides() {
    let d = of_markup(TALK);
    let layouts: Vec<&str> = d.slides.iter().map(|s| s.layout.as_str()).collect();
    assert_eq!(layouts, ["title", "bullets", "text", "quote", "table"]);
    assert_eq!(d.slides[0].subtitle, "Two weeks with Jillian");
    assert_eq!(d.slides[1].items, ["Book trucks", "Call the depot"]);
    assert_eq!(d.slides[2].text, "Fuel costs rose.\nDrivers are free in March.");
    assert_eq!((d.slides[3].text.as_str(), d.slides[3].subtitle.as_str()), ("Start small.", "Jillian"));
    assert_eq!((d.slides[4].columns.clone(), d.slides[4].rows.clone()), (vec!["Item".to_string(), "Cost".into()], vec![vec!["Trucks".to_string(), "1200".into()]]));
}

/// The .pptx written from slides reads back as the same slides, each
/// named by its layout in the file; so does its markup.
#[test]
fn a_presentation_reads_back_from_its_file() {
    let d = of_markup(TALK);
    let file = pptx(&d);
    let parts = crate::artifact::ooxml::tests::unzip(&file);
    assert!(parts["ppt/slides/slide2.xml"].contains(r#"<p:cSld name="bullets">"#), "{}", parts["ppt/slides/slide2.xml"]);
    assert_eq!(read(&file), Some(d.clone()));
    assert_eq!(of_markup(&markup_of(&d)), d, "{}", markup_of(&d));
    assert_eq!(of_units(units(&d).iter().map(String::as_str)), Some(d));
    assert_eq!(read(b"not a zip"), None);
}
