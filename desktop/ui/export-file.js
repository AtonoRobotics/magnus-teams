// Exporting what Magnus shows, wherever it is shown
// (decisions/2026-12-06-everything-exports.md): the app sends what it drew,
// an answer's block, a magnus-html block or a table's rows, and the server
// makes the file (Word, Excel, PDF, PNG) for the app to save.
"use strict";

const ExportFile = (() => {
  /**
   * Make the file on the server and save it where downloads go.
   * @param {{format: string, title?: string, text?: string, html?: string, rows?: string[][]}} body
   * @param {?HTMLButtonElement} [button] disabled while the file is made
   */
  async function save(body, button) {
    if (button) button.disabled = true;
    if (body.format === "pdf" || body.format === "png") toast("Making the file…");
    try {
      const { id, name } = await Server.exports.make(body);
      toast(`Saved ${await Magnus.download(`/v1/exports/${enc(id)}`, name)}`);
    } catch (e) { toast(/** @type {Error} */ (e).message); }
    finally { if (button) button.disabled = false; }
  }

  /** A table's cells, its header row first. @param {Element} table @returns {string[][]} */
  const rowsOf = table => [...table.querySelectorAll("tr")].map(tr => [...tr.querySelectorAll("th, td")].map(c => (c.textContent || "").trim()));

  /** The buttons a drawn block offers, for its source. @param {"ui"|"html"} kind */
  const buttons = kind => (kind === "html" ? ["pdf", "png"] : ["png", "pdf", "docx"])
    .map(f => `<button type="button" class="link small" data-block-export="${f}">${f === "docx" ? "Word" : f.toUpperCase()}</button>`).join("");

  /**
   * Wire a block's export buttons to its source.
   * @param {HTMLElement} block @param {"ui"|"html"} kind @param {string} body
   */
  function wireBlock(block, kind, body) {
    block.querySelectorAll("[data-block-export]").forEach(b => b.addEventListener("click", () => {
      const format = /** @type {HTMLElement} */ (b).dataset.blockExport || "png";
      const payload = kind === "html" ? { html: body } : { text: "```magnus-ui\n" + body + "\n```\n" };
      save({ format, title: "Made by Magnus", ...payload }, /** @type {HTMLButtonElement} */ (b));
    }));
  }

  return { save, rowsOf, buttons, wireBlock };
})();
if (typeof module !== "undefined") module.exports = ExportFile;
