use super::*;

/// A document given no design is a Modern one in the deep blue, Letter, its
/// pages numbered and headed with its title.
#[test]
fn no_theme_is_modern() {
    let look = Theme::default().look("Pilot plan");
    assert_eq!((look.design, look.accent.as_str(), look.page_twips), (Design::Modern, DEFAULT_ACCENT, (12240, 15840)));
    assert!(look.headings[0].rule && look.headings[0].colour == DEFAULT_ACCENT, "a chapter heading is the accent's, ruled");
    assert_eq!((look.header.as_deref(), look.numbers), (Some("Pilot plan"), true));
    assert_eq!(look.text_width_twips(), 9360);
}

/// Each design sets its own type and headings; what Magnus names wins.
#[test]
fn designs_and_what_is_named() {
    let classic = Theme { design: Some(Design::Classic), ..Theme::default() }.look("");
    assert_eq!((classic.heading_font.as_str(), classic.body_font.as_str()), ("Georgia", "Cambria"));
    let bold = Theme {
        design: Some(Design::Bold),
        accent: Some("#0f766e".into()),
        page: Some(PageSize::A4),
        landscape: true,
        header: Some("".into()),
        numbers: Some(false),
        footer: Some(" Acme Freight ".into()),
        heading_font: Some("Inter; }".into()),
        ..Theme::default()
    }
    .look("Plan");
    assert!(bold.headings[0].band && bold.headings[0].colour == "FFFFFF", "Bold sets chapter headings on a band");
    assert_eq!(bold.accent, "0F766E");
    assert_eq!(bold.page_twips, (16838, 11906), "A4, turned");
    assert_eq!((bold.header, bold.footer.as_deref(), bold.numbers), (None, Some("Acme Freight"), false));
    assert_eq!(bold.heading_font, "Inter", "a typeface name keeps to letters");
    assert_eq!(mix("1F4E79", 1.0), "FFFFFF");
    assert_eq!(Tone::Warning.colours("1F4E79"), ("B45309".into(), "FFF8E6".into()));
    assert_eq!(Tone::of("DANGER"), Some(Tone::Danger));
}

/// A bad accent is refused with what it was.
#[test]
fn a_bad_accent_is_named() {
    assert!(Theme { accent: Some("blue".into()), ..Theme::default() }.problem().is_some_and(|p| p.contains("blue")));
    assert_eq!(Theme { accent: Some("#123456".into()), ..Theme::default() }.problem(), None);
}
