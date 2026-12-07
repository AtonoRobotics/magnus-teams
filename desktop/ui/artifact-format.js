// The formatting bar over a document being edited where it is shown
// (artifacts.js): headings, bold, italic, underline, strikethrough, lists,
// quotes, code, links, tables and dividers, as a word processor has them
// (owner, 2026-12-06: "artifacts need to have formatting and full features
// like claude"). It acts on the page in the document's frame, whose own
// scripts are off. A Word document keeps all of it in its .docx; a Markdown
// file has no underline, so its bar has none. A spreadsheet's and a
// presentation's bars are their own (SheetDoc, SlideDoc): rows, columns and
// sheets; slides and lists.
"use strict";

const ArtifactFormat = (() => {
  /** [key, label, full name]: what each button does to the page. */
  const TOOLS = [
    ["p", "¶", "Normal text"], ["h1", "H1", "Heading 1"], ["h2", "H2", "Heading 2"], ["h3", "H3", "Heading 3"],
    ["bold", "B", "Bold (Ctrl+B)"], ["italic", "I", "Italic (Ctrl+I)"], ["underline", "U", "Underline (Ctrl+U)"],
    ["ul", "•", "Bulleted list"], ["ol", "1.", "Numbered list"],
    ["undo", "↶", "Undo (Ctrl+Z)"], ["redo", "↷", "Redo (Ctrl+Y)"],
  ];
  /** What the bar's + menu inserts or sets, by name, to keep the bar one row. */
  const INSERTS = [["strikeThrough", "Strikethrough", "Strikethrough"], ["blockquote", "Quote", "Quote"], ["pre", "Code block", "Code block"], ["link", "Link", "Link the selected words"], ["table", "Table", "Insert a table"], ["hr", "Divider", "Insert a divider"]];

  /** A three-column table with a heading row, to fill in. */
  const TABLE = "<table><thead><tr><th>Column</th><th>Column</th><th>Column</th></tr></thead><tbody><tr><td>&nbsp;</td><td>&nbsp;</td><td>&nbsp;</td></tr><tr><td>&nbsp;</td><td>&nbsp;</td><td>&nbsp;</td></tr></tbody></table><p><br></p>";

  /**
   * The bar for a kind of file, shown while the file is open to edit.
   * @param {"word"|"md"|"sheet"|"slides"} [kind]
   */
  const toolsOf = kind => kind === "sheet" ? SheetDoc.tools : kind === "slides" ? SlideDoc.tools : TOOLS.filter(([k]) => kind !== "md" || k !== "underline");
  const button = (/** @type {string[]} */ [k, l, full]) => `<button type="button" class="small" data-fmt="${k}" aria-label="${full}" data-tooltip="${full}">${l}</button>`;
  /** @param {"word"|"md"|"sheet"|"slides"} [kind] */
  const html = (kind = "word") => {
    const word = kind === "word" || kind === "md";
    // The undo and redo stay last, after a document's + menu.
    const tools = toolsOf(kind), ends = word ? tools.slice(-2) : [], main = word ? tools.slice(0, -2) : tools;
    const more = word ? `<details class="art-insert"><summary aria-label="Insert" data-tooltip="More formatting and insert">+</summary><div class="art-menu">${INSERTS.map(button).join("")}</div></details>` : "";
    return `<div class="art-format" role="toolbar" aria-label="Formatting">${main.map(button).join("")}${more}${ends.map(button).join("")}<span class="art-link" hidden><input type="url" placeholder="https://…" aria-label="Link address"><button type="button" class="small primary" data-fmt-link="add">Add link</button></span></div>`;
  };

  /**
   * Wires the bar in `root` to the page in `frame`; `act` handles a tool of
   * the file's own (a row, a slide) and says whether it did.
   * @param {HTMLElement} root @param {HTMLIFrameElement} frame
   * @param {(doc: Document, key: string) => boolean} [act]
   */
  function wire(root, frame, act) {
    const bar = /** @type {HTMLElement} */ (root.querySelector(".art-format"));
    if (!bar) return;
    const linkBox = /** @type {HTMLElement} */ (bar.querySelector(".art-link"));
    const url = /** @type {HTMLInputElement} */ (bar.querySelector(".art-link input"));
    /** @type {Range|null} */
    let kept = null;
    const doc = () => /** @type {Document} */ (frame.contentDocument);
    const run = (/** @type {string} */ cmd, /** @type {string} */ value = "") => { frame.contentWindow?.focus(); doc().execCommand(cmd, false, value); };
    const restore = () => { const sel = doc().getSelection(); if (kept && sel) { sel.removeAllRanges(); sel.addRange(kept); } };
    const addLink = () => {
      const href = url.value.trim();
      linkBox.hidden = true;
      if (!/^https?:\/\/\S+$/i.test(href)) { if (href) toast("A link starts with https://"); return; }
      frame.contentWindow?.focus(); restore();
      if (kept && !kept.collapsed) run("createLink", href);
      else run("insertHTML", `<a href="${esc(href)}">${esc(href)}</a>`);
      url.value = "";
    };
    // A press on the bar keeps the page's selection, so it acts on what is selected.
    bar.addEventListener("mousedown", e => { if (!(/** @type {HTMLElement} */ (e.target)).closest("input")) e.preventDefault(); });
    bar.addEventListener("click", e => {
      const b = /** @type {HTMLElement} */ (e.target).closest("[data-fmt], [data-fmt-link]");
      if (!b) return;
      if (b.hasAttribute("data-fmt-link")) { addLink(); return; }
      const k = /** @type {string} */ (b.getAttribute("data-fmt"));
      bar.querySelector("details.art-insert")?.removeAttribute("open");
      if (act) { frame.contentWindow?.focus(); if (act(doc(), k)) return; }
      if (["p", "h1", "h2", "h3", "blockquote", "pre"].includes(k)) run("formatBlock", k);
      else if (k === "ul") run("insertUnorderedList");
      else if (k === "ol") run("insertOrderedList");
      else if (k === "hr") run("insertHorizontalRule");
      else if (k === "table") run("insertHTML", TABLE);
      else if (k === "link") { const sel = doc().getSelection(); kept = sel?.rangeCount ? sel.getRangeAt(0).cloneRange() : null; linkBox.hidden = false; url.focus(); }
      else run(k);
    });
    url.addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); addLink(); } if (e.key === "Escape") linkBox.hidden = true; });
  }

  /** Shows or hides the bar. @param {HTMLElement} root @param {boolean} on */
  const show = (root, on) => { const bar = /** @type {HTMLElement|null} */ (root.querySelector(".art-format")); if (bar) bar.hidden = !on; };

  return { html, wire, show };
})();
