// The formatting bar over a document being edited where it is shown
// (artifacts.js), kept to one short row (owner, 2026-12-10: the top bar was
// "oversized and crowding the document with useless pills"): the paragraph
// style, bold, italic, text colour, alignment and lists, with underline,
// strikethrough, highlight, shaded boxes, pictures, tables, links, dividers
// and undo in its + menu. It acts on the page in the document's frame, whose
// own scripts are off. A Word document keeps all of it in its .docx; a
// Markdown file has no colours, pictures or underline, so its bar has none.
// A presentation's bar has its layouts, points, pictures, shapes and
// colours (SlideEdit); a spreadsheet's is its own (SheetDoc).
"use strict";

/** The largest picture a document takes (`media::MAX_IMAGE_BYTES`). */
const MAX_PICTURE_BYTES = 10 * 1024 * 1024;

const ArtifactFormat = (() => {
  /** [key, label, full name]: the few tools a document's bar shows. */
  const TOOLS = [["bold", "B", "Bold (Ctrl+B)"], ["italic", "I", "Italic (Ctrl+I)"]];
  const LISTS = [["insertUnorderedList", "•", "Bulleted list"], ["insertOrderedList", "1.", "Numbered list"]];
  /** What a paragraph is, in the style menu: [formatBlock value, name]. */
  const STYLES = [["p", "Normal"], ["h1", "Title"], ["h2", "Heading"], ["h3", "Subheading"], ["blockquote", "Quote"], ["pre", "Code"]];
  const ALIGNS = [["justifyLeft", "Align left"], ["justifyCenter", "Centre"], ["justifyRight", "Align right"], ["justifyFull", "Justify"]];
  /** The + menu: the rest of the formatting, the inserts and undo, so the bar stays one short row. */
  const MORE = [
    ["underline", "Underline", "Underline (Ctrl+U)"], ["strikeThrough", "Strikethrough", "Strikethrough"], ["fill", "Shaded box", "Shade the paragraph, as a callout"],
    ["image", "Picture…", "Insert a picture"], ["table", "Table", "Insert a table"], ["link", "Link", "Link the selected words"], ["hr", "Divider", "Insert a divider"],
    ["callout", "Callout", "Insert a callout box"], ["stats", "Figures", "Insert a row of big figures"], ["toc", "Contents", "Insert the contents, listed from the headings"], ["pagebreak", "Page break", "Start a new page here"],
    ["removeFormat", "Clear formatting", "Clear the selected words' formatting"], ["undo", "Undo", "Undo (Ctrl+Z)"], ["redo", "Redo", "Redo (Ctrl+Y)"],
  ];
  /** What a Markdown file has no room for: colours, pictures, shading, underline. */
  const NOT_IN_MARKDOWN = new Set(["underline", "fill", "image", "foreColor", "hiliteColor", "callout", "stats", "toc", "pagebreak"]);
  /** A document's designs (`word_theme::Design`). */
  const DESIGNS = [["modern", "Modern"], ["classic", "Classic"], ["minimal", "Minimal"], ["bold", "Bold"]];
  /** A presentation's + menu: its slides, what can be added to one, and the rest of the formatting. */
  const SLIDE_MORE = [
    ["slide", "New slide", "Add a slide after this one"], ["dupslide", "Duplicate slide", "Copy this slide"], ["delslide", "Delete slide", "Delete this slide"],
    ["image", "Picture…", "Add a picture"], ["textbox", "Text box", "Add a text box"], ["rect", "Box", "Add a box"], ["rounded", "Rounded box", "Add a rounded box"],
    ["ellipse", "Circle", "Add a circle"], ["arrow", "Arrow", "Add an arrow"], ["delshape", "Delete shape", "Delete the picked shape"],
    ["row", "Table row", "Add a row to the table"], ["col", "Table column", "Add a column to the table"],
    ["indent", "Indent", "Indent the point (Tab)"], ["outdent", "Outdent", "Outdent the point (Shift+Tab)"],
    ["underline", "Underline", "Underline (Ctrl+U)"], ["strikeThrough", "Strikethrough", "Strikethrough"],
    ["removeFormat", "Clear formatting", "Clear the selected words' formatting"], ["undo", "Undo", "Undo (Ctrl+Z)"], ["redo", "Redo", "Redo (Ctrl+Y)"],
  ];
  /** A spreadsheet's bar: how numbers show, and the + menu of rows, columns, sheets and the rest. */
  const SHEET_FORMATS = [["general", "General"], ["number", "Number"], ["integer", "Whole number"], ["currency", "Currency"], ["accounting", "Accounting"], ["percent", "Percent"], ["percent1", "Percent 0.0"], ["date", "Date"], ["short_date", "Short date"], ["time", "Time"], ["text", "Text"]];
  const SHEET_BORDERS = [["all", "All borders"], ["outline", "Outside border"], ["bottom", "Bottom border"], ["top", "Top border"], ["total", "Total (line above, double below)"], ["none", "No border"]];
  const SHEET_ALIGNS = [["left", "Align left"], ["center", "Centre"], ["right", "Align right"]];
  const SHEET_MORE = [
    ["rowabove", "Insert row above", "Insert rows above the picked ones"], ["rowbelow", "Insert row below", "Insert rows below the picked ones"],
    ["colleft", "Insert column left", "Insert columns left of the picked ones"], ["colright", "Insert column right", "Insert columns right of the picked ones"],
    ["delrow", "Delete rows", "Delete the picked rows"], ["delcol", "Delete columns", "Delete the picked columns"],
    ["filldown", "Fill down", "Copy the top cell down the range (Ctrl+D)"], ["freeze", "Freeze panes", "Keep the rows above and the columns left of this cell in view"],
    ["sheet", "New sheet", "Add a sheet"], ["delsheet", "Delete sheet", "Delete this sheet"],
    ["underline", "Underline", "Underline (Ctrl+U)"], ["strikeThrough", "Strikethrough", "Strikethrough"],
    ["removeFormat", "Clear formatting", "Clear the picked cells' formatting"], ["undo", "Undo", "Undo (Ctrl+Z)"], ["redo", "Redo", "Redo (Ctrl+Y)"],
  ];
  /** A shaded box's colour, a pale blue. */
  const FILL = "#EAF2FB";

  /** A three-column table with a heading row, to fill in. */
  const TABLE = "<table><thead><tr><th>Column</th><th>Column</th><th>Column</th></tr></thead><tbody><tr><td>&nbsp;</td><td>&nbsp;</td><td>&nbsp;</td></tr><tr><td>&nbsp;</td><td>&nbsp;</td><td>&nbsp;</td></tr></tbody></table><p><br></p>";

  const button = (/** @type {string[]} */ [k, l, full], cls = "small") => `<button type="button" class="${cls}" data-fmt="${k}" aria-label="${full}" data-tooltip="${full}">${l}</button>`;
  const item = (/** @type {string[]} */ [k, l, full]) => button([k, l, full], "art-item");
  const swatch = (/** @type {string} */ cmd, /** @type {string} */ label, /** @type {string} */ full, /** @type {string} */ value) => `<label class="art-swatch" data-tooltip="${full}"><span aria-hidden="true">${label}</span><input type="color" value="${value}" data-fmt-color="${cmd}" aria-label="${full}"></label>`;

  /**
   * The bar for a kind of file, shown while the file is open to edit: for a
   * document, its paragraph style, bold, italic, text colour, alignment and
   * lists, the rest in the + menu; a spreadsheet's and a presentation's are
   * their own (SheetDoc, SlideDoc).
   * @param {"word"|"md"|"sheet"|"slides"} [kind]
   */
  const html = (kind = "word") => {
    if (kind === "sheet") {
      const formats = `<select class="art-style" data-fmt-own="format" aria-label="Number format" data-tooltip="How the picked cells show numbers"><option value="">Format</option>${SHEET_FORMATS.map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select>`;
      const aligns = `<details class="art-align"><summary aria-label="Alignment" data-tooltip="Alignment">≡</summary><div class="art-menu">${SHEET_ALIGNS.map(([k, l]) => item([k, l, l])).join("")}</div></details>`;
      const borders = `<details class="art-align"><summary aria-label="Borders" data-tooltip="Borders">▦</summary><div class="art-menu">${SHEET_BORDERS.map(([v, l]) => `<button type="button" class="art-item" data-fmt="border" data-fmt-value="${v}" aria-label="${l}">${l}</button>`).join("")}</div></details>`;
      return `<div class="art-format" role="toolbar" aria-label="Formatting">${formats}${TOOLS.map(t => button(t)).join("")}${swatch("foreColor", "A", "Text colour", "#C00000")}${swatch("fill", "▧", "Fill colour", "#FFF2CC")}${aligns}${borders}`
        + `${button(["wrap", "↵", "Wrap text"])}${button(["merge", "⊞", "Merge or unmerge the picked cells"])}${button(["sum", "Σ", "Sum the numbers above or to the left (Alt+=)"])}`
        + `<details class="art-insert"><summary aria-label="Rows, columns, sheets and more" data-tooltip="Rows, columns, sheets and more">+</summary><div class="art-menu">${SHEET_MORE.map(item).join("")}</div></details></div>`;
    }
    const align = `<details class="art-align"><summary aria-label="Alignment" data-tooltip="Alignment">≡</summary><div class="art-menu">${ALIGNS.map(([k, l]) => item([k, l, l])).join("")}</div></details>`;
    if (kind === "slides") {
      const layout = `<select class="art-style" data-fmt-layout aria-label="Slide layout" data-tooltip="Slide layout"><option value="">Layout</option>${SlideDoc.LAYOUTS.map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select>`;
      const menuSwatch = (/** @type {string} */ cmd, /** @type {string} */ label, /** @type {string} */ full, /** @type {string} */ value) => swatch(cmd, label, full, value).replace('class="art-swatch"', 'class="art-swatch art-item"');
      const more = SLIDE_MORE.map(item).join("") + menuSwatch("hiliteColor", "Highlight", "Highlight the selected words", "#FFF2CC")
        + menuSwatch("shapeFill", "Shape colour", "Colour the picked shape", "#FDE68A") + menuSwatch("slideBg", "Slide colour", "Colour this slide's background", "#0F172A")
        + menuSwatch("accent", "Theme colour", "The presentation's accent colour", "#2563EB");
      return `<div class="art-format" role="toolbar" aria-label="Formatting">${layout}${TOOLS.map(t => button(t)).join("")}${swatch("foreColor", "A", "Text colour", "#C00000")}${align}${button(["bullet", "•", "Bulleted point"])}`
        + `<details class="art-insert"><summary aria-label="Slides, pictures, shapes and more" data-tooltip="Slides, pictures, shapes and more">+</summary><div class="art-menu">${more}</div></details>`
        + `<input type="file" accept="image/png,image/jpeg" data-fmt-picture hidden></div>`;
    }
    const md = kind === "md";
    const style = `<select class="art-style" data-fmt-style aria-label="Paragraph style" data-tooltip="Paragraph style">${STYLES.map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select>`;
    const colour = md ? "" : swatch("foreColor", "A", "Text colour", "#C00000");
    const design = md ? "" : `<select class="art-style" data-fmt-own="design" aria-label="Design" data-tooltip="The document's design"><option value="">Design</option>${DESIGNS.map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select>`;
    const more = MORE.filter(([k]) => !md || !NOT_IN_MARKDOWN.has(k)).map(item).join("")
      + (md ? "" : swatch("hiliteColor", "Highlight", "Highlight the selected words", "#FFF2CC").replace('class="art-swatch"', 'class="art-swatch art-item"')
        + swatch("accent", "Accent colour", "The document's accent colour", "#1F4E79").replace('class="art-swatch"', 'class="art-swatch art-item"') + design.replace('class="art-style"', 'class="art-style art-item"'));
    return `<div class="art-format" role="toolbar" aria-label="Formatting">${style}${TOOLS.map(t => button(t)).join("")}${colour}${md ? "" : align}${LISTS.map(t => button(t)).join("")}`
      + `<details class="art-insert"><summary aria-label="More formatting and insert" data-tooltip="More formatting and insert">+</summary><div class="art-menu">${more}</div></details>`
      + `<input type="file" accept="image/png,image/jpeg" data-fmt-picture hidden>`
      + `<span class="art-link" hidden><input type="url" placeholder="https://…" aria-label="Link address"><button type="button" class="small primary" data-fmt-link="add">Add link</button></span></div>`;
  };

  /**
   * Wires the bar in `root` to the page in `frame`; `act` handles a tool of
   * the file's own (a row, a slide, a slide's colour or picture) and says
   * whether it did.
   * @param {HTMLElement} root @param {HTMLIFrameElement} frame
   * @param {(doc: Document, key: string, value?: string) => boolean} [act]
   */
  function wire(root, frame, act) {
    const bar = /** @type {HTMLElement} */ (root.querySelector(".art-format"));
    if (!bar) return;
    // A spreadsheet's and a presentation's bars have no link box.
    const linkBox = /** @type {HTMLElement} */ (bar.querySelector(".art-link"));
    const url = /** @type {HTMLInputElement} */ (bar.querySelector(".art-link input"));
    const picture = /** @type {HTMLInputElement|null} */ (bar.querySelector("[data-fmt-picture]"));
    const styleMenu = /** @type {HTMLSelectElement|null} */ (bar.querySelector("[data-fmt-style]"));
    const layoutMenu = /** @type {HTMLSelectElement|null} */ (bar.querySelector("[data-fmt-layout]"));
    /** The page's selection when the bar was last pressed, put back before acting. @type {Range|null} */
    let kept = null;
    const doc = () => /** @type {Document} */ (frame.contentDocument);
    const keep = () => { const sel = doc().getSelection(); if (sel?.rangeCount && doc().body.contains(sel.anchorNode)) kept = sel.getRangeAt(0).cloneRange(); };
    const restore = () => { const sel = doc().getSelection(); if (kept && sel) { sel.removeAllRanges(); sel.addRange(kept); } };
    const run = (/** @type {string} */ cmd, /** @type {string} */ value = "") => {
      frame.contentWindow?.focus(); restore();
      // Colours as a page's style, so the document reads them back as colours.
      doc().execCommand("styleWithCSS", false, ["foreColor", "hiliteColor", "justifyLeft", "justifyCenter", "justifyRight", "justifyFull"].includes(cmd) ? "true" : "false");
      doc().execCommand(cmd, false, value);
    };
    const closeMenus = () => [...(bar.querySelectorAll?.("details[open]") || [])].forEach(d => d.removeAttribute("open"));
    /** The paragraph the caret is in, if it is one. */
    const paragraph = () => { restore(); let n = doc().getSelection()?.anchorNode || null; let el = n && n.nodeType !== 1 ? n.parentElement : /** @type {HTMLElement|null} */ (n); while (el && el.parentElement && el.parentElement !== doc().body) el = el.parentElement; return el && el.tagName === "P" ? el : null; };
    const changed = () => doc().body.dispatchEvent(new Event("input", { bubbles: true }));
    /** The file's own tool, on what was selected. @param {string} key @param {string} [value] */
    const own = (key, value) => { if (!act) return false; frame.contentWindow?.focus(); restore(); return act(doc(), key, value); };
    const addLink = () => {
      const href = url.value.trim();
      linkBox.hidden = true;
      if (!/^https?:\/\/\S+$/i.test(href)) { if (href) toast("A link starts with https://"); return; }
      if (kept && !kept.collapsed) run("createLink", href);
      else run("insertHTML", `<a href="${esc(href)}">${esc(href)}</a>`);
      url.value = "";
    };
    // A press on the bar keeps the page's selection, so it acts on what is selected.
    bar.addEventListener("pointerdown", keep, true);
    // A colour picker or the style menu takes focus from the page: what was selected is kept first.
    bar.addEventListener("focusin", keep, true);
    bar.addEventListener("mousedown", e => { if (!(/** @type {HTMLElement} */ (e.target)).closest("input, select, label")) e.preventDefault(); });
    bar.addEventListener("click", e => {
      const b = /** @type {HTMLElement} */ (e.target).closest("[data-fmt], [data-fmt-link]");
      if (!b) return;
      if (b.hasAttribute("data-fmt-link")) { addLink(); return; }
      const k = /** @type {string} */ (b.getAttribute("data-fmt"));
      closeMenus();
      if (own(k, b.getAttribute("data-fmt-value") || undefined)) return;
      if (k === "hr") run("insertHorizontalRule");
      else if (k === "table") run("insertHTML", TABLE);
      else if (k === "image") picture?.click();
      else if (k === "fill") {
        const p = paragraph();
        if (!p) { toast("Put the caret in a paragraph to shade it"); return; }
        const on = !p.classList.contains("w-fill");
        p.classList.toggle("w-fill", on);
        if (on) { p.dataset.fill = FILL; p.style.background = FILL; } else { delete p.dataset.fill; p.style.background = ""; }
        changed();
      }
      else if (k === "link") { linkBox.hidden = false; url.focus(); }
      else run(k);
    });
    styleMenu?.addEventListener("change", () => { run("formatBlock", styleMenu.value); styleMenu.value = "p"; });
    layoutMenu?.addEventListener("change", () => { if (layoutMenu.value) own("layout", layoutMenu.value); layoutMenu.value = ""; });
    [...(bar.querySelectorAll?.("select[data-fmt-own]") || [])].forEach(m => m.addEventListener("change", () => {
      const menu = /** @type {HTMLSelectElement} */ (m);
      if (menu.value) own(/** @type {string} */ (menu.dataset.fmtOwn), menu.value);
      menu.value = "";
    }));
    [...(bar.querySelectorAll?.("[data-fmt-color]") || [])].forEach(i => i.addEventListener("change", () => {
      const input = /** @type {HTMLInputElement} */ (i);
      closeMenus();
      const cmd = /** @type {string} */ (input.dataset.fmtColor);
      if (!own(cmd, input.value)) run(cmd, input.value);
    }));
    picture?.addEventListener("change", () => {
      const file = picture.files?.[0];
      picture.value = "";
      if (!file) return;
      if (!/^image\/(png|jpeg)$/.test(file.type)) { toast("A picture is a PNG or a JPEG"); return; }
      if (file.size > MAX_PICTURE_BYTES) { toast("A picture is 10 MB at most"); return; }
      const reader = new FileReader();
      reader.onload = () => {
        const src = String(reader.result || "");
        if (!WordDoc.SAFE_PICTURE.test(src)) { toast("That picture cannot be read"); return; }
        if (own("picture", src)) return;
        run("insertHTML", WordDoc.html({ blocks: [{ type: "image", src, align: "center" }] }) + "<p><br></p>");
      };
      reader.readAsDataURL(file);
    });
    url?.addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); addLink(); } if (e.key === "Escape") linkBox.hidden = true; });
  }

  /** Shows or hides the bar. @param {HTMLElement} root @param {boolean} on */
  const show = (root, on) => { const bar = /** @type {HTMLElement|null} */ (root.querySelector(".art-format")); if (bar) bar.hidden = !on; };

  return { html, wire, show };
})();
