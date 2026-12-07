// A spreadsheet in the app (decisions/2026-12-06-every-artifact-is-its-file.md):
// drawn from its file's sheets as grids with Excel's row numbers and column
// letters, edited where it is shown, and read back into its sheets to be
// saved as a new .xlsx version. A cell starting with = is a formula, kept
// as written; Excel works it out when the file is opened. The parts are the
// server's `ooxml::sheet::Workbook`.
"use strict";

/** @typedef {{ name: string, rows: string[][] }} WorkSheet */
/** @typedef {{ sheets: WorkSheet[] }} Workbook */

const SheetDoc = (() => {
  const esc = (/** @type {string} */ s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c);

  const STYLE = `
    html { background: #f3f4f6; }
    body { margin: 0; padding: 12px; color: #111827; font: 11pt/1.3 Calibri, Carlito, "Segoe UI", Arial, sans-serif; outline: none; }
    section.s-sheet { margin: 0 0 18px; }
    h2.s-name { font-size: 12pt; margin: 0 0 6px; padding: 3px 10px; display: inline-block; background: #fff; border: 1px solid #d1d5db; border-bottom: 2px solid #217346; }
    table { border-collapse: collapse; background: #fff; }
    th, td { border: 1px solid #d1d5db; padding: 2px 6px; min-width: 64px; height: 20px; text-align: left; vertical-align: top; white-space: pre-wrap; }
    thead th, th.rn { background: #f3f4f6; color: #6b7280; font-weight: 400; text-align: center; min-width: 32px; user-select: none; }
    tbody tr:first-child td { font-weight: 700; }
    td.f { color: #1d4ed8; }
    @media print { html, body { background: #fff; } thead, th.rn { display: none; } }`;

  /** A column's letters: 0 is A, 26 is AA. @param {number} n */
  function letters(n) {
    let s = "";
    for (n += 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
    return s;
  }

  /** One sheet's grid. @param {WorkSheet} s */
  function grid(s) {
    const width = Math.max(1, ...s.rows.map(r => r.length));
    const rows = s.rows.length ? s.rows : [[]];
    const head = `<thead contenteditable="false"><tr><th></th>${Array.from({ length: width }, (_, i) => `<th>${letters(i)}</th>`).join("")}</tr></thead>`;
    const body = rows.map((r, n) => `<tr><th class="rn" contenteditable="false">${n + 1}</th>${Array.from({ length: width }, (_, i) => { const v = r[i] ?? ""; return `<td${v.startsWith("=") ? ' class="f"' : ""}>${esc(v)}</td>`; }).join("")}</tr>`).join("");
    return `<table>${head}<tbody>${body}</tbody></table>`;
  }

  /** The body's HTML: each sheet under its name. @param {Workbook} wb */
  const html = wb => (wb.sheets?.length ? wb.sheets : [{ name: "Sheet1", rows: [] }]).map(s => `<section class="s-sheet"><h2 class="s-name">${esc(s.name)}</h2>${grid(s)}</section>`).join("");

  /** The whole page for a frame. @param {Workbook} wb @param {string} [title] */
  const page = (wb, title = "") => `<!doctype html><html><head><meta charset="utf-8"><title>${esc(title)}</title><style>${STYLE}</style></head><body>${html(wb)}</body></html>`;

  const tag = (/** @type {Element} */ el) => el.tagName.toLowerCase();
  const kids = (/** @type {Element|undefined} */ el, /** @type {string} */ name) => el ? [...el.children].filter(c => tag(c) === name) : [];
  const text = (/** @type {Element|undefined} */ el) => (el?.textContent || "").replace(/ /g, " ").replace(/\n$/, "");

  /** A sheet's rows without the empty cells and rows that trail them. @param {string[][]} rows */
  function trimmed(rows) {
    const out = rows.map(r => { const c = [...r]; while (c.length && c[c.length - 1] === "") c.pop(); return c; });
    while (out.length && !out[out.length - 1].length) out.pop();
    return out;
  }

  /**
   * The edited page back as the spreadsheet's sheets.
   * @param {HTMLElement} body @returns {Workbook}
   */
  function read(body) {
    return {
      sheets: kids(body, "section").map((sec, i) => {
        const tbody = kids(kids(sec, "table")[0], "tbody")[0];
        const rows = kids(tbody, "tr").map(tr => kids(tr, "td").map(td => text(td).trim()));
        return { name: text(kids(sec, "h2")[0]).trim() || `Sheet${i + 1}`, rows: trimmed(rows) };
      }),
    };
  }

  /** Its cells as tab-separated lines, as a spreadsheet pastes them. @param {Workbook} wb */
  const plain = wb => (wb.sheets || []).map(s => s.rows.map(r => r.join("\t")).join("\n")).join("\n\n");

  /** The bar's tools: [key, label, full name]. */
  const tools = [["row", "+ Row", "Add a row below"], ["col", "+ Column", "Add a column to the right"], ["delrow", "− Row", "Delete this row"], ["delcol", "− Column", "Delete this column"], ["sheet", "+ Sheet", "Add a sheet"], ["undo", "Undo", "Undo (Ctrl+Z)"], ["redo", "Redo", "Redo (Ctrl+Y)"]];

  /** Row numbers and column letters, after rows or columns change. @param {Element} table */
  function renumber(table) {
    kids(kids(table, "tbody")[0], "tr").forEach((tr, n) => { const th = kids(tr, "th")[0]; if (th) th.textContent = String(n + 1); });
    const head = kids(kids(table, "thead")[0], "tr")[0];
    if (head) kids(head, "th").forEach((th, i) => { if (i) th.textContent = letters(i - 1); });
  }

  /**
   * A bar tool acting on the page: on the cell the caret is in.
   * @param {Document} doc @param {string} key @returns {boolean} whether it was one of these
   */
  function act(doc, key) {
    if (!["row", "col", "delrow", "delcol", "sheet"].includes(key)) return false;
    let at = /** @type {Node|null} */ (doc.getSelection()?.anchorNode || null);
    while (at && !(at.nodeType === 1 && tag(/** @type {Element} */ (at)) === "td")) at = at.parentNode;
    const td = /** @type {HTMLTableCellElement|null} */ (at);
    if (key === "sheet") {
      const n = doc.body.querySelectorAll("section.s-sheet").length + 1;
      doc.body.insertAdjacentHTML("beforeend", `<section class="s-sheet"><h2 class="s-name">Sheet${n}</h2>${grid({ name: "", rows: [["", "", ""], ["", "", ""]] })}</section>`);
      return true;
    }
    if (!td) return true;
    const tr = /** @type {HTMLTableRowElement} */ (td.parentElement);
    const table = /** @type {HTMLTableElement} */ (tr.closest("table"));
    const col = [...tr.children].indexOf(td);
    const rows = [...table.querySelectorAll("tr")];
    if (key === "row") { const next = /** @type {HTMLElement} */ (tr.cloneNode(true)); next.querySelectorAll("td").forEach(c => { c.textContent = ""; c.className = ""; }); tr.after(next); }
    else if (key === "delrow" && table.querySelectorAll("tbody tr").length > 1) tr.remove();
    else if (key === "col") rows.forEach(r => { const c = r.children[col]; const add = doc.createElement(tag(c)); if (tag(c) === "th") add.setAttribute("contenteditable", "false"); c.after(add); });
    else if (key === "delcol" && tr.children.length > 2) rows.forEach(r => r.children[col]?.remove());
    renumber(table);
    return true;
  }

  return { page, html, read, plain, tools, act, letters };
})();
if (typeof module !== "undefined") module.exports = SheetDoc;
