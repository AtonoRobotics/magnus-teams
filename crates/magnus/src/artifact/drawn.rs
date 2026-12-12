//! A presentation drawn by Magnus itself (decisions/2026-12-10-presentations-render-in-magnus.md):
//! the app's own slide renderer (`desktop/ui/slide-doc.js`, with the runs it
//! shares with Word documents) run in Magnus's offline browser, so the PDF,
//! the picture and what the app shows are one drawing. It is printed a page
//! per slide on paper the slide's own size, or photographed: every slide, or
//! the few Magnus looks at to check its work. No other program is involved.
use super::ooxml::slides::Deck;
use super::ooxml::Parts;
use super::Body;
use crate::kernel::{new_id, Kernel};
use anyhow::{Context, Result};
use base64::Engine;
use serde_json::json;

const WORD: &str = include_str!("../../../../desktop/ui/word-doc.js");
const SLIDES: &str = include_str!("../../../../desktop/ui/slide-doc.js");

/// How wide slides are photographed, in pixels.
pub(super) const PHOTO_WIDTH_PX: u32 = 1600;
/// The most slides Magnus is shown in one picture.
pub const MAX_SLIDES_SEEN: usize = 6;

/// The page: the renderer's scripts, then one that writes the presentation
/// drawn in their place. Nothing in it loads from anywhere.
pub fn html(deck: &Deck, title: &str, grid: bool) -> String {
    // Every `<` is escaped (as `page::html` does), so nothing in the deck can
    // end the script it is written into.
    let data = json!({ "deck": deck, "title": title, "how": { "still": true, "grid": grid } }).to_string().replace('<', "\\u003c");
    let csp = crate::ui::docs::HTML_CSP;
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\"></head><body>\
         <script>{WORD}</script><script>{SLIDES}</script>\
         <script>const d = {data}; const page = SlideDoc.page(d.deck, d.title, d.how); document.open(); document.write(page); document.close();</script>\
         </body></html>"
    )
}

/// The slides `from` (1 on) to show, at most `MAX_SLIDES_SEEN`, as a deck of
/// their own, and which they are.
pub fn seen(deck: &Deck, from: usize) -> (Deck, usize, usize) {
    let first = from.clamp(1, deck.slides.len().max(1));
    let last = (first + MAX_SLIDES_SEEN - 1).min(deck.slides.len());
    let slides = deck.slides.get(first - 1..last).map(<[_]>::to_vec).unwrap_or_default();
    (Deck { slides, ..deck.clone() }, first, last)
}

impl Kernel {
    /// The presentation drawn in a throwaway offline browser: printed a page
    /// per slide, or photographed.
    pub(crate) async fn draw_slides(&self, person: &str, deck: &Deck, title: &str, pdf: bool) -> Result<Vec<u8>> {
        let key = new_id("drawn");
        let how = if pdf { json!({ "own_paper": true }) } else { json!({ "full_page": true, "width": PHOTO_WIDTH_PX }) };
        let page = html(deck, title, !pdf && deck.slides.len() > 1);
        let drawn = self.render_page_as(&key, person, &page, pdf, how).await;
        self.release_run(&key).await;
        let drawn = drawn?;
        let b64 = drawn[if pdf { "pdf_b64" } else { "image_b64" }].as_str().context("the browser drew nothing")?;
        base64::engine::general_purpose::STANDARD.decode(b64).context("the browser's file")
    }

    /// An artifact as another file Magnus makes from it: a presentation or
    /// document as a PDF, a presentation as a picture of its slides. `None`
    /// when it is not made into that.
    pub(crate) async fn artifact_as(&self, person: &str, title: &str, body: &Body, ext: &str) -> Result<Option<(Vec<u8>, &'static str)>> {
        Ok(match (body.parts(), ext) {
            (Some(Parts::Slides(d)), "pdf") => Some((self.draw_slides(person, &d, title, true).await?, "application/pdf")),
            (Some(Parts::Slides(d)), "png") => Some((self.draw_slides(person, &d, title, false).await?, "image/png")),
            (Some(Parts::Word(w)), "pdf") => Some((super::pdf::write(title, &w), "application/pdf")),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact::ooxml::slides::tests::polished;

    #[test]
    fn no_deck_can_close_the_script_it_is_written_into() {
        let mut d = polished();
        d.slides[0].title = "</script><script>alert(1)</script>".into();
        let page = html(&d, "Talk", false);
        assert_eq!(page.matches("</script>").count(), 3, "only the page's own three scripts close");
        assert!(page.contains("SlideDoc.page(d.deck, d.title, d.how)"));
    }

    #[test]
    fn magnus_sees_a_few_slides_at_a_time() {
        let d = polished();
        let (some, first, last) = seen(&d, 9);
        assert_eq!((first, last, some.slides.len()), (9, 11, 3));
        assert_eq!(some.theme, d.theme, "drawn in the deck's theme");
        assert_eq!(seen(&d, 0).1, 1);
        assert_eq!(seen(&d, 99).1, 11);
    }
}
