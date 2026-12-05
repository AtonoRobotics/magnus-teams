//! An artifact as a page the offline browser prints. It runs the app's own
//! renderer (`desktop/ui/artifact-render.js`, with the spec compiler and
//! Compose it draws with), so there is one renderer and the PDF is the page
//! the person sees in the app.
use crate::kernel::Kernel;
use anyhow::{Context, Result};
use base64::Engine;
use serde_json::json;

const UISPEC: &str = include_str!("../../../../desktop/ui/uispec.js");
const COMPOSE: &str = include_str!("../../../../desktop/ui/compose.js");
const RENDER: &str = include_str!("../../../../desktop/ui/artifact-render.js");

/// The page: the renderer's scripts, then a script that writes the artifact
/// drawn in their place. Nothing in it loads from anywhere.
pub fn html(source: &str) -> String {
    // Every `<` is escaped, not only `</`: `<!--<script` in a document
    // would put the parser in a state where the real `</script>` no longer
    // ends the script. `<` only occurs inside JSON strings, where `\u003c`
    // reads back as it.
    let data = json!({ "catalog": crate::ui::catalog::as_json(), "source": source }).to_string().replace('<', "\\u003c");
    let csp = crate::ui::docs::HTML_CSP;
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\"></head><body>\
         <script>{UISPEC}</script><script>{COMPOSE}</script><script>{RENDER}</script>\
         <script>const d = {data}; UiSpec.setCatalog(d.catalog); const page = ArtifactRender.documentOf(d.source); document.open(); document.write(page); document.close();</script>\
         </body></html>"
    )
}

impl Kernel {
    /// `source` drawn and printed as a PDF, in the run's offline browser.
    pub(crate) async fn artifact_pdf(&self, run: &str, person: &str, source: &str) -> Result<Vec<u8>> {
        let printed = self.render_page(run, person, &html(source), true).await?;
        let b64 = printed["pdf_b64"].as_str().context("the browser returned no PDF")?;
        base64::engine::general_purpose::STANDARD.decode(b64).context("the browser's PDF")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_source_can_close_the_script_it_is_written_into() {
        let page = super::html("# Hi\n</script><script>alert(1)</script>");
        assert_eq!(page.matches("</script>").count(), 4, "only the page's own four scripts close");
    }
}
