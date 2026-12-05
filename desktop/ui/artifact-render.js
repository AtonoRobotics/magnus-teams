// An artifact drawn as one page: its Markdown and its magnus-ui blocks, by
// the same Compose an answer is drawn with. The server runs this very file
// in its offline browser to print the PDF (crates/magnus/src/artifact/page.rs),
// so what the person downloads is what they see.
"use strict";

const ArtifactRender = (() => {
  /** As much as an artifact may hold (MAX_ARTIFACT_BYTES), drawn whole. */
  const WHOLE = { chars: 600000, rows: 5000 };

  /**
   * The components an artifact's source draws as.
   * @param {string} source
   * @returns {Array<Object>}
   */
  function viewOf(source) {
    return UiSpec.split(source).flatMap(p => {
      if (p.kind === "text") return p.text.trim() ? [{ type: "markdown", text: p.text }] : [];
      return p.kind === "ui" && p.closed ? UiSpec.compile(p.body) : [];
    });
  }

  /**
   * The whole page for a frame, or for the printer.
   * @param {string} source
   * @param {string} [fontCss]
   * @param {Object} [tokens]
   * @param {string} [mode]
   * @returns {string}
   */
  function documentOf(source, fontCss, tokens, mode) {
    return Compose.documentFor(viewOf(source), {}, fontCss || "", WHOLE, tokens, mode);
  }

  return { viewOf, documentOf };
})();
if (typeof module !== "undefined") module.exports = ArtifactRender;
