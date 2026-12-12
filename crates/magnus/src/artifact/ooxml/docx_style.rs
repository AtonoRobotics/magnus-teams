//! A Word document's styles, header and footer, written from its design
//! (`word_theme::Look`), so its headings, title, callouts, stats, contents
//! and tables are Word's own styles and change together in Word's Styles
//! pane (decisions/2026-12-11-designed-documents.md).

use super::docx::W;
use super::word::THEME_PROPERTY;
use super::word_theme::{Look, Theme, Tone};
use super::{xml, HEAD};

/// Half-points, as Word sizes type.
fn half(pt: f32) -> u32 {
    (pt * 2.0).round() as u32
}

/// Twips, as Word spaces paragraphs.
fn twips(pt: f32) -> u32 {
    (pt * 20.0).round() as u32
}

fn fonts(f: &str) -> String {
    format!(r#"<w:rFonts w:ascii="{0}" w:hAnsi="{0}" w:eastAsia="{0}" w:cs="{0}"/>"#, xml(f))
}

/// A paragraph style.
fn para_style(id: &str, name: &str, based: &str, ppr: &str, rpr: &str) -> String {
    format!(
        r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="{based}"/><w:next w:val="Normal"/><w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>"#
    )
}

/// A box drawn around a paragraph: a line of `left` on its left, its other sides the ground's colour.
fn boxed(left: &str, ground: &str, left_eighths: u32) -> String {
    format!(
        r#"<w:pBdr><w:top w:val="single" w:sz="4" w:space="6" w:color="{ground}"/><w:left w:val="single" w:sz="{left_eighths}" w:space="10" w:color="{left}"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="{ground}"/><w:right w:val="single" w:sz="4" w:space="10" w:color="{ground}"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{ground}"/>"#
    )
}

/// A table style: its borders and its cells' room.
fn table_style(id: &str, name: &str, borders: &str, pad_twips: u32) -> String {
    format!(
        r#"<w:style w:type="table" w:styleId="{id}"><w:name w:val="{name}"/><w:tblPr><w:tblBorders>{borders}</w:tblBorders><w:tblCellMar><w:top w:w="{pad_twips}" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:bottom w:w="{pad_twips}" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>"#
    )
}

/// styles.xml for a document of this design.
pub fn styles(look: &Look) -> String {
    let (accent, muted, line, text) = (&look.accent, &look.muted, &look.line, &look.text);
    let heading_fonts = fonts(&look.heading_font);
    let headings: String = look
        .headings
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let n = i + 1;
            let mut ppr = format!(r#"<w:keepNext/><w:keepLines/><w:spacing w:before="{}" w:after="{}"/>"#, twips(h.before_pt), twips(h.after_pt));
            if h.band {
                ppr.push_str(&format!(
                    r#"<w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="{accent}"/><w:left w:val="single" w:sz="4" w:space="6" w:color="{accent}"/><w:bottom w:val="single" w:sz="4" w:space="4" w:color="{accent}"/><w:right w:val="single" w:sz="4" w:space="6" w:color="{accent}"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{accent}"/>"#
                ));
            } else if h.rule {
                ppr.push_str(&format!(r#"<w:pBdr><w:bottom w:val="single" w:sz="8" w:space="4" w:color="{accent}"/></w:pBdr>"#));
            }
            ppr.push_str(&format!(r#"<w:outlineLvl w:val="{i}"/>"#));
            format!(
                r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{heading_fonts}<w:b/><w:color w:val="{}"/><w:sz w:val="{s}"/><w:szCs w:val="{s}"/></w:rPr></w:style>"#,
                h.colour,
                s = half(h.size_pt)
            )
        })
        .collect();
    let bold_title = look.headings[0].band;
    let title_ppr = if bold_title {
        format!(
            r#"<w:pBdr><w:top w:val="single" w:sz="4" w:space="12" w:color="{accent}"/><w:left w:val="single" w:sz="4" w:space="12" w:color="{accent}"/><w:bottom w:val="single" w:sz="4" w:space="12" w:color="{accent}"/><w:right w:val="single" w:sz="4" w:space="12" w:color="{accent}"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{accent}"/><w:spacing w:after="240"/>"#
        )
    } else {
        r#"<w:spacing w:after="80"/><w:contextualSpacing/>"#.to_string()
    };
    let title_colour = if bold_title { "FFFFFF" } else { "111827" };
    let callouts: String = Tone::ALL
        .iter()
        .map(|t| {
            let (edge, ground) = t.colours(accent);
            let name = t.name();
            let ppr = format!(r#"{}<w:ind w:left="240" w:right="240"/>"#, boxed(&edge, &ground, 24));
            para_style(&format!("Callout{name}"), &format!("Callout {name}"), "Normal", &format!(r#"{ppr}<w:spacing w:after="240"/>"#), &format!(r#"<w:color w:val="{text}"/>"#))
                + &para_style(
                    &format!("Callout{name}Title"),
                    &format!("Callout {name} Title"),
                    &format!("Callout{name}"),
                    r#"<w:keepNext/><w:spacing w:after="40"/>"#,
                    &format!(r#"{heading_fonts}<w:b/><w:color w:val="{edge}"/>"#),
                )
        })
        .collect();
    let toc_tab = look.text_width_twips();
    let toc = |n: u32, ind: u32, b: &str| {
        para_style(
            &format!("TOC{n}"),
            &format!("toc {n}"),
            "Normal",
            &format!(r#"<w:tabs><w:tab w:val="right" w:leader="dot" w:pos="{toc_tab}"/></w:tabs><w:spacing w:after="60"/><w:ind w:left="{ind}"/>"#),
            b,
        )
    };
    let side = |s: &str, sz: u32, c: &str| format!(r#"<w:{s} w:val="single" w:sz="{sz}" w:space="0" w:color="{c}"/>"#);
    let none = |s: &str| format!(r#"<w:{s} w:val="nil"/>"#);
    let tables = table_style(
        "MagnusTable",
        "Magnus Table",
        &(side("top", 4, line) + &none("left") + &side("bottom", 8, accent) + &none("right") + &side("insideH", 4, line) + &none("insideV")),
        70,
    ) + &table_style("MagnusGrid", "Magnus Grid", &["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|s| side(s, 4, line)).collect::<String>(), 70)
        + &table_style(
            "MagnusPlain",
            "Magnus Plain",
            &(none("top") + &none("left") + &side("bottom", 4, line) + &none("right") + &side("insideH", 4, line) + &none("insideV")),
            60,
        )
        + &table_style("MagnusStats", "Magnus Stats", &(none("top") + &none("left") + &none("bottom") + &none("right") + &none("insideH") + &side("insideV", 36, "FFFFFF")), 160);
    format!(
        r#"{HEAD}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr>{body_fonts}<w:color w:val="{text}"/><w:sz w:val="{b}"/><w:szCs w:val="{b}"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="288" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{headings}{title}{subtitle}{meta}{rule}<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="24" w:space="12" w:color="{accent}"/></w:pBdr><w:spacing w:before="120" w:after="240"/><w:ind w:left="480" w:right="480"/></w:pPr><w:rPr>{heading_fonts}<w:i/><w:color w:val="374151"/><w:sz w:val="{q}"/><w:szCs w:val="{q}"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F3F4F6"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/><w:ind w:left="120" w:right="120"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:color w:val="111827"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:i/><w:color w:val="{muted}"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="80"/><w:contextualSpacing/></w:pPr></w:style>{callouts}{stat_value}{stat_label}{toc_heading}{toc1}{toc2}{toc3}{header}{footer}<w:style w:type="character" w:styleId="CodeChar"><w:name w:val="Code Char"/><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:shd w:val="clear" w:color="auto" w:fill="F3F4F6"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="{accent}"/><w:u w:val="single"/></w:rPr></w:style>{tables}</w:styles>"#,
        body_fonts = fonts(&look.body_font),
        b = half(look.body_pt),
        q = half(look.body_pt + 1.0),
        title = para_style(
            "Title",
            "Title",
            "Normal",
            &title_ppr,
            &format!(r#"{heading_fonts}<w:b/><w:color w:val="{title_colour}"/><w:sz w:val="{t}"/><w:szCs w:val="{t}"/>"#, t = half(look.title_pt))
        ),
        subtitle = para_style(
            "Subtitle",
            "Subtitle",
            "Normal",
            r#"<w:spacing w:after="80"/><w:contextualSpacing/>"#,
            &format!(r#"{heading_fonts}<w:color w:val="4B5563"/><w:sz w:val="28"/><w:szCs w:val="28"/>"#)
        ),
        meta = para_style(
            "DocMeta",
            "Document Meta",
            "Normal",
            r#"<w:spacing w:after="80"/>"#,
            &format!(r#"<w:caps/><w:color w:val="{muted}"/><w:spacing w:val="10"/><w:sz w:val="18"/><w:szCs w:val="18"/>"#)
        ),
        rule = para_style(
            "TitleRule",
            "Title Rule",
            "Normal",
            &format!(
                r#"<w:pBdr><w:bottom w:val="single" w:sz="24" w:space="1" w:color="{accent}"/></w:pBdr><w:spacing w:after="360" w:line="120" w:lineRule="exact"/><w:ind w:right="{}"/>"#,
                toc_tab * 3 / 4
            ),
            r#"<w:sz w:val="8"/>"#
        ),
        stat_value = para_style(
            "StatValue",
            "Stat Value",
            "Normal",
            r#"<w:jc w:val="center"/><w:spacing w:after="20"/>"#,
            &format!(r#"{heading_fonts}<w:b/><w:color w:val="{accent}"/><w:sz w:val="48"/><w:szCs w:val="48"/>"#)
        ),
        stat_label = para_style(
            "StatLabel",
            "Stat Label",
            "Normal",
            r#"<w:jc w:val="center"/><w:spacing w:after="0"/>"#,
            &format!(r#"<w:caps/><w:color w:val="{muted}"/><w:sz w:val="17"/><w:szCs w:val="17"/>"#)
        ),
        toc_heading = para_style(
            "TOCHeading",
            "TOC Heading",
            "Normal",
            r#"<w:keepNext/><w:spacing w:before="240" w:after="120"/>"#,
            &format!(r#"{heading_fonts}<w:b/><w:color w:val="{accent}"/><w:sz w:val="28"/><w:szCs w:val="28"/>"#)
        ),
        toc1 = toc(1, 0, "<w:b/>"),
        toc2 = toc(2, 240, ""),
        toc3 = toc(3, 480, &format!(r#"<w:color w:val="{muted}"/>"#)),
        header = para_style(
            "Header",
            "header",
            "Normal",
            &format!(r#"<w:pBdr><w:bottom w:val="single" w:sz="4" w:space="4" w:color="{line}"/></w:pBdr><w:jc w:val="right"/><w:spacing w:after="0"/>"#),
            &format!(r#"<w:color w:val="{muted}"/><w:sz w:val="17"/><w:szCs w:val="17"/>"#)
        ),
        footer = para_style(
            "Footer",
            "footer",
            "Normal",
            &format!(r#"<w:tabs><w:tab w:val="right" w:pos="{toc_tab}"/></w:tabs><w:spacing w:after="0"/>"#),
            &format!(r#"<w:color w:val="{muted}"/><w:sz w:val="17"/><w:szCs w:val="17"/>"#)
        ),
    )
}

/// The line at the top of every page, if the design has one.
pub fn header(look: &Look) -> Option<String> {
    let words = look.header.as_deref()?;
    Some(format!(r#"{HEAD}<w:hdr xmlns:w="{W}"><w:p><w:pPr><w:pStyle w:val="Header"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:hdr>"#, xml(words)))
}

/// The foot of every page: its words on the left, "Page 2 of 5" on the right.
pub fn footer(look: &Look) -> Option<String> {
    if look.footer.is_none() && !look.numbers {
        return None;
    }
    let t = |s: &str| format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, xml(s));
    let field = |code: &str| format!(r#"<w:fldSimple w:instr=" {code} "><w:r><w:t>1</w:t></w:r></w:fldSimple>"#);
    let mut runs = look.footer.as_deref().map(t).unwrap_or_default();
    if look.numbers {
        runs.push_str("<w:r><w:tab/></w:r>");
        runs.push_str(&(t("Page ") + &field("PAGE") + &t(" of ") + &field("NUMPAGES")));
    }
    Some(format!(r#"{HEAD}<w:ftr xmlns:w="{W}"><w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr>{runs}</w:p></w:ftr>"#))
}

/// docProps/custom.xml keeping the design as it was set, so it reads back.
pub fn custom(theme: &Theme) -> Option<String> {
    let json = serde_json::to_string(theme).ok()?;
    Some(format!(
        r#"{HEAD}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}" pid="2" name="{THEME_PROPERTY}"><vt:lpwstr>{}</vt:lpwstr></property></Properties>"#,
        xml(&json)
    ))
}
