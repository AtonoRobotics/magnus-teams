use crate::artifact::ooxml::slides::{pptx, read, Shape, SlideSize};
use crate::artifact::ooxml::{media, word::Align, zip};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn rels(items: &[(&str, &str, &str)]) -> String {
    let all: String = items
        .iter()
        .map(|(id, kind, to)| {
            let ext = if to.starts_with("http") { r#" TargetMode="External""# } else { "" };
            format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{to}"{ext}/>"#)
        })
        .collect();
    format!(r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{all}</Relationships>"#)
}

fn sp(id: u32, ph: &str, xfrm: &str, body: &str) -> String {
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Box {id}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{xfrm}</p:spPr>{body}</p:sp>"#)
}

fn at(x: u64, y: u64, w: u64, h: u64) -> String {
    format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#)
}

fn words(paras: &str) -> String {
    format!(r#"<p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody>"#)
}

/// A 4:3 deck as PowerPoint saves one: a theme, a master with its styles,
/// background and a bar of its own, a layout, and two slides.
fn from_powerpoint() -> Vec<u8> {
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2><a:accent1><a:srgbClr val="4F81BD"/></a:accent1></a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Cambria"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;
    let bar = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Bar"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#,
        at(0, 6_400_800, 9_144_000, 457_200)
    );
    let master = format!(
        r#"<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg2"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}{bar}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1"/><p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:buChar char="•"/><a:defRPr sz="3200"/></a:lvl1pPr><a:lvl2pPr><a:buChar char="–"/><a:defRPr sz="2800"/></a:lvl2pPr></p:bodyStyle></p:txStyles></p:sldMaster>"#,
        sp(2, r#"<p:ph type="title"/>"#, &at(457_200, 274_638, 8_229_600, 1_143_000), r#"<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p/></p:txBody>"#),
        sp(3, r#"<p:ph type="body" idx="1"/>"#, &at(457_200, 1_600_200, 8_229_600, 4_525_963), &words("<a:p/>")),
    );
    let layout = format!(
        r#"<p:sldLayout {NS}><p:cSld name="Title and Content"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:spTree></p:cSld></p:sldLayout>"#,
        sp(2, r#"<p:ph type="title"/>"#, "", &words("<a:p/>")),
        sp(3, r#"<p:ph idx="1"/>"#, &at(457_200, 1_600_200, 4_000_000, 4_525_963), &words("<a:p/>")),
    );
    let note = sp(4, r#"<p:ph type="body" idx="1"/>"#, &at(1_000_000, 1_000_000, 1_000_000, 1_000_000), &words("<a:p><a:r><a:t>Note</a:t></a:r></a:p>"))
        .replace("<p:spPr>", r#"<p:spPr><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#)
        .replace(r#"<p:ph type="body" idx="1"/>"#, "")
        .replace("</p:spPr>", r#"</p:spPr><p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#);
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="5" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4572000" cy="3429000"/><a:chOff x="0" y="0"/><a:chExt cx="9144000" cy="6858000"/></a:xfrm></p:grpSpPr><p:pic><p:nvPicPr><p:cNvPr id="6" name="Photo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId3"/></p:blipFill><p:spPr>{}</p:spPr></p:pic></p:grpSp>"#,
        at(4_572_000, 3_429_000, 1_828_800, 1_371_600)
    );
    let table = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="457200" y="5000000"/><a:ext cx="4000000" cy="800000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tr h="1"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Item</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Cost</a:t></a:r></a:p></a:txBody></a:tc></a:tr><a:tr h="1"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Lodge</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>1200</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#;
    let slide1 = format!(
        r#"<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}{note}{group}{table}</p:spTree></p:cSld></p:sld>"#,
        sp(2, r#"<p:ph type="title"/>"#, "", &words(r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Quarterly review</a:t></a:r></a:p>"#)),
        sp(
            3,
            r#"<p:ph idx="1"/>"#,
            "",
            &words(
                r#"<a:p><a:r><a:t>Revenue up, </a:t></a:r><a:r><a:rPr><a:hlinkClick r:id="rId4"/></a:rPr><a:t>see the report</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:rPr b="1"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></a:rPr><a:t>Costs flat</a:t></a:r></a:p>"#
            )
        ),
    );
    let slide2 = format!(
        r#"<p:sld {NS} showMasterSp="0"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="112233"/></a:solidFill></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld></p:sld>"#,
        sp(
            2,
            "",
            &at(914_400, 914_400, 3_000_000, 1_000_000),
            &words(r#"<a:p><a:r><a:rPr sz="2400"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>Thanks</a:t></a:r></a:p>"#)
        )
        .replace("<p:cNvSpPr/>", r#"<p:cNvSpPr txBox="1"/>"#)
    );
    let notes = format!(
        r#"<p:notes {NS}><p:cSld><p:spTree>{}</p:spTree></p:cSld></p:notes>"#,
        sp(2, r#"<p:ph type="body" idx="1"/>"#, "", &words("<a:p><a:r><a:t>Speak slowly</a:t></a:r></a:p>"))
    );
    let presentation = format!(
        r#"<p:presentation {NS}><p:sldSz cx="9144000" cy="6858000"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#
    );
    let photo = media::tests::png(64, 32);
    let parts: Vec<(String, Vec<u8>)> = vec![
        ("ppt/presentation.xml".into(), presentation.into_bytes()),
        ("ppt/theme/theme1.xml".into(), theme.as_bytes().to_vec()),
        ("ppt/slideMasters/slideMaster1.xml".into(), master.into_bytes()),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels(&[("rId1", "theme", "../theme/theme1.xml")]).into_bytes()),
        ("ppt/slideLayouts/slideLayout1.xml".into(), layout.into_bytes()),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]).into_bytes()),
        ("ppt/slides/slide1.xml".into(), slide1.into_bytes()),
        (
            "ppt/slides/_rels/slide1.xml.rels".into(),
            rels(&[
                ("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                ("rId2", "notesSlide", "../notesSlides/notesSlide1.xml"),
                ("rId3", "image", "../media/image1.png"),
                ("rId4", "hyperlink", "https://example.com/report"),
            ])
            .into_bytes(),
        ),
        ("ppt/slides/slide2.xml".into(), slide2.into_bytes()),
        ("ppt/slides/_rels/slide2.xml.rels".into(), rels(&[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml")]).into_bytes()),
        ("ppt/notesSlides/notesSlide1.xml".into(), notes.into_bytes()),
        ("ppt/media/image1.png".into(), photo),
    ];
    zip(&parts)
}

fn texts(s: &Shape) -> String {
    s.body.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("|")
}

/// A deck from PowerPoint reads as it looks: each shape where it is, its
/// words in the sizes, colours and typefaces its master gives them, the
/// master's background and bar, a group's picture where the group puts it,
/// its table, link and notes; and it writes back and reads back the same.
#[test]
fn a_deck_from_powerpoint_reads_as_it_looks() {
    let d = read(&from_powerpoint()).expect("a presentation");
    assert_eq!(d.size, Some(SlideSize { width: 10.0, height: 7.5 }), "a 4:3 deck keeps its size");
    let one = &d.slides[0];
    assert_eq!((one.layout.as_str(), one.background.as_deref()), ("blank", Some("#EEECE1")), "the master's background, its bg2 the theme's lt2");
    assert_eq!(one.notes, "Speak slowly");
    let bar = &one.shapes[0];
    assert_eq!((bar.kind.as_str(), bar.fill.as_deref(), bar.y, bar.h), ("rect", Some("#4F81BD"), 93.33, 6.67), "the master's own bar is on the slide: {bar:?}");
    let title = one.shapes.iter().find(|s| texts(s) == "Quarterly review").expect("the title");
    assert_eq!((title.x, title.y, title.w), (5.0, 4.0, 90.0), "a placeholder with no place of its own takes its master's: {title:?}");
    assert_eq!((title.kind.as_str(), title.anchor.as_deref()), ("text", Some("middle")));
    let r = &title.body[0].runs[0];
    assert_eq!((r.size, r.font.as_deref(), r.color.as_deref(), title.body[0].align), (Some(44.0), Some("Cambria"), Some("#000000"), Some(Align::Center)), "the title style's look");
    let body = one.shapes.iter().find(|s| texts(s).starts_with("Revenue")).expect("the body");
    assert_eq!((body.x, body.w), (5.0, 43.74), "the layout's place for it");
    let (first, second) = (&body.body[0], &body.body[1]);
    assert!(first.bullet && first.runs[0].size == Some(32.0) && first.runs[0].font.as_deref() == Some("Calibri"), "{first:?}");
    assert_eq!(first.runs[1].link.as_deref(), Some("https://example.com/report"));
    assert_eq!((second.level, second.runs[0].size, second.runs[0].bold, second.runs[0].color.as_deref()), (1, Some(28.0), true, Some("#376092")), "{second:?}");
    let note = one.shapes.iter().find(|s| texts(s) == "Note").expect("the rounded box");
    assert_eq!(
        (note.kind.as_str(), note.fill.as_deref(), note.body[0].runs[0].color.as_deref()),
        ("rounded", Some("#4F81BD"), Some("#FFFFFF")),
        "its style's fill and font colour"
    );
    let photo = one.shapes.iter().find(|s| s.kind == "picture").expect("the picture");
    assert_eq!((photo.x, photo.y, photo.w, photo.h), (25.0, 25.0, 10.0, 10.0), "placed where its group puts it");
    let table = one.shapes.iter().find(|s| s.kind == "table").expect("the table");
    assert_eq!(table.rows, vec![vec!["Item".to_string(), "Cost".into()], vec!["Lodge".into(), "1200".into()]]);
    let two = &d.slides[1];
    assert_eq!(two.background.as_deref(), Some("#112233"));
    assert!(two.shapes.iter().all(|s| s.fill.as_deref() != Some("#4F81BD")), "a slide that hides its master's shapes has no bar");
    assert_eq!((two.shapes[0].kind.as_str(), two.shapes[0].body[0].runs[0].size), ("text", Some(24.0)));
    assert_eq!(d.problem(), None, "it can be saved as it is");
    assert_eq!(read(&pptx(&d)), Some(d), "written by Magnus, it reads back the same");
}
