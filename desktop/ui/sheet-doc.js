// A spreadsheet in the app (decisions/2026-12-06-every-artifact-is-its-file.md):
// drawn from its file's sheets as grids with Excel's row numbers and column
// letters, edited where it is shown, and read back into its sheets to be
// saved as a new .xlsx version. A cell starting with = is a formula: the
// page shows its result, worked out here for sums and arithmetic, and the
// file keeps the formula, which Excel works out again when it opens it. The parts are the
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

  /** A cell reference's [row, column], 0-based: B3 is [2, 1]. @param {string} ref */
  function at(ref) {
    const m = /^\$?([A-Z]+)\$?(\d+)$/.exec(ref.toUpperCase());
    if (!m) return null;
    const col = [...m[1]].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;
    return [Number(m[2]) - 1, col];
  }

  /** The most formulas one cell's result may pass through, so a loop ends. */
  const MAX_FORMULA_DEPTH = 50;

  /** The most cells a formula range may span, preventing UI hangs. */
  const MAX_RANGE_CELLS = 10_000;

  /**
   * A formula's result on its own sheet, as Excel would show it: numbers,
   * + - * / and brackets, cell references, and SUM, AVERAGE, MIN, MAX and
   * COUNT over ranges. Anything else is null, and the cell shows its formula.
   * @param {string[][]} rows @param {string} formula @param {number} [depth]
   * @returns {number|null}
   */
  function value(rows, formula, depth = 0) {
    if (depth > MAX_FORMULA_DEPTH) return null;
    /** @param {number} r @param {number} c */
    const cell = (r, c) => {
      const v = String(rows[r]?.[c] ?? "").trim();
      if (v.startsWith("=")) return value(rows, v.slice(1), depth + 1);
      return v === "" ? 0 : Number.isFinite(Number(v)) ? Number(v) : null;
    };
    /** @param {string} a @param {string} b */
    const range = (a, b) => {
      const [p, q] = [at(a), at(b)];
      if (!p || !q) return null;
      const rMin = Math.max(0, Math.min(p[0], q[0])), rMax = Math.max(p[0], q[0]);
      const cMin = Math.max(0, Math.min(p[1], q[1])), cMax = Math.max(p[1], q[1]);
      if ((rMax - rMin + 1) * (cMax - cMin + 1) > MAX_RANGE_CELLS) return null;
      const r1 = Math.min(rows.length - 1, rMax);
      let maxWidth = 0;
      for (let r = rMin; r <= r1; r++) maxWidth = Math.max(maxWidth, rows[r]?.length || 0);
      const c1 = Math.min(maxWidth - 1, cMax);
      const out = [];
      if (r1 >= rMin && c1 >= cMin) {
        for (let r = rMin; r <= r1; r++) for (let c = cMin; c <= c1; c++) {
          const v = String(rows[r]?.[c] ?? "").trim();
          if (v === "") continue;
          const n = cell(r, c);
          if (n === null) { if (v.startsWith("=")) return null; continue; }
          out.push(n);
        }
      }
      return out;
    };
    const FN = { SUM: (/** @type {number[]} */ l) => l.reduce((a, b) => a + b, 0), AVERAGE: (/** @type {number[]} */ l) => l.length ? l.reduce((a, b) => a + b, 0) / l.length : null, MIN: (/** @type {number[]} */ l) => l.length ? Math.min(...l) : 0, MAX: (/** @type {number[]} */ l) => l.length ? Math.max(...l) : 0, COUNT: (/** @type {number[]} */ l) => l.length };
    let failed = false;
    // Functions over ranges and references first, then the arithmetic that is left.
    let expr = formula.replace(/\b(SUM|AVERAGE|MIN|MAX|COUNT)\(([^()]*)\)/gi, (_, fn, args) => {
      const nums = [];
      for (const part of String(args).split(",")) {
        const [a, b] = part.trim().split(":");
        const got = b ? range(a, b) : (() => { const p = at(a); return p ? [cell(...p)] : Number.isFinite(Number(a)) ? [Number(a)] : null; })();
        if (!got || got.some(x => x === null)) { failed = true; return "0"; }
        nums.push(.../** @type {number[]} */ (got));
      }
      const r = FN[/** @type {keyof typeof FN} */ (fn.toUpperCase())](nums);
      if (r === null) failed = true;
      return `(${r ?? 0})`;
    });
    expr = expr.replace(/\$?[A-Z]+\$?\d+/gi, ref => { const p = at(ref); const n = p ? cell(...p) : null; if (n === null) failed = true; return `(${n ?? 0})`; });
    if (failed || !/^[\d+\-*/().\s]*$/.test(expr) || !expr.trim()) return null;
    return arithmetic(expr);
  }

  /** + - * / and brackets over numbers, read without eval. @param {string} expr @returns {number|null} */
  function arithmetic(expr) {
    const t = expr.match(/\d+(?:\.\d+)?|[-+*/()]/g) || [];
    let i = 0;
    /** @returns {number} */
    const atom = () => {
      const x = t[i++];
      if (x === "(") { const v = sum(); i++; return v; }
      if (x === "-") return -atom();
      if (x === "+") return atom();
      return Number(x);
    };
    const product = () => { let v = atom(); while (t[i] === "*" || t[i] === "/") v = t[i++] === "*" ? v * atom() : v / atom(); return v; };
    /** @returns {number} */
    function sum() { let v = product(); while (t[i] === "+" || t[i] === "-") v = t[i++] === "+" ? v + product() : v - product(); return v; }
    const v = sum();
    return i === t.length && Number.isFinite(v) ? v : null;
  }

  /** A number as a sheet shows it: no float noise. @param {number} n */
  const shown = n => String(Math.round(n * 1e10) / 1e10);

  /** One sheet's grid; a formula's cell shows its result and keeps the formula. @param {WorkSheet} s */
  function grid(s) {
    const width = Math.max(1, ...s.rows.map(r => r.length));
    const rows = s.rows.length ? s.rows : [[]];
    const head = `<thead contenteditable="false"><tr><th></th>${Array.from({ length: width }, (_, i) => `<th>${letters(i)}</th>`).join("")}</tr></thead>`;
    const td = (/** @type {string} */ v) => {
      if (!v.startsWith("=")) return `<td>${esc(v)}</td>`;
      const n = value(rows, v.slice(1));
      return n === null ? `<td class="f">${esc(v)}</td>` : `<td class="f" data-f="${esc(v)}" data-v="${esc(shown(n))}" title="${esc(v)}">${esc(shown(n))}</td>`;
    };
    const body = rows.map((r, n) => `<tr><th class="rn" contenteditable="false">${n + 1}</th>${Array.from({ length: width }, (_, i) => td(r[i] ?? "")).join("")}</tr>`).join("");
    return `<table>${head}<tbody>${body}</tbody></table>`;
  }

  /** The body's HTML: each sheet under its name. @param {Workbook} wb */
  const html = wb => (wb.sheets?.length ? wb.sheets : [{ name: "Sheet1", rows: [] }]).map(s => `<section class="s-sheet"><h2 class="s-name">${esc(s.name)}</h2>${grid(s)}</section>`).join("");

  /** The whole page for a frame. @param {Workbook} wb @param {string} [title] */
  const page = (wb, title = "") => `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>${esc(title)}</title><style>${STYLE}</style></head><body>${html(wb)}</body></html>`;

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
        // A formula's cell shows its result; left as shown, it is still the formula.
        const cellOf = (/** @type {Element} */ td) => { const t = text(td).trim(), f = td.getAttribute("data-f"); return f && t === td.getAttribute("data-v") ? f : t; };
        const rows = kids(tbody, "tr").map(tr => kids(tr, "td").map(cellOf));
        return { name: text(kids(sec, "h2")[0]).trim() || `Sheet${i + 1}`, rows: trimmed(rows) };
      }),
    };
  }

  /** Its cells as tab-separated lines, as a spreadsheet pastes them. @param {Workbook} wb */
  const plain = wb => (wb.sheets || []).map(s => s.rows.map(r => r.join("\t")).join("\n")).join("\n\n");

  /** The bar's tools: [key, label, full name]. */
  const tools = [["row", "+ Row", "Add a row below"], ["col", "+ Col", "Add a column to the right"], ["delrow", "− Row", "Delete this row"], ["delcol", "− Col", "Delete this column"], ["sheet", "+ Sheet", "Add a sheet"], ["undo", "↶", "Undo (Ctrl+Z)"], ["redo", "↷", "Redo (Ctrl+Y)"]];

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

  /**
   * The cell `at` is in, for Magnus to redo on its own, with where it is:
   * its column's first cell and its row's, as the sheet labels them. `put`
   * sets the cell Magnus gave back.
   * @param {Document} doc @param {Node|null} at
   * @returns {{ el: HTMLElement, parts: { cell: string }, name: string, where: string, put: (c: { cell: string }) => HTMLElement[] }|null}
   */
  function element(doc, at) {
    const td = /** @type {HTMLTableCellElement|null} */ ((at && at.nodeType !== 1 ? at.parentElement : /** @type {HTMLElement|null} */ (at))?.closest("td") || null);
    if (!td) return null;
    const tr = /** @type {HTMLTableRowElement} */ (td.parentElement);
    const col = [...tr.children].indexOf(td);
    const first = tr.closest("tbody")?.querySelector("tr");
    const f = td.getAttribute("data-f"), t = text(td).trim();
    const cellText = f && t === td.getAttribute("data-v") ? f : t;
    const label = (/** @type {Element|null|undefined} */ c) => text(c || undefined).trim();
    const where = `cell ${letters(col - 1)}${(tr.querySelector("th")?.textContent || "").trim()}, column "${label(first?.children[col])}", row "${label(tr.children[1])}"`;
    return {
      el: td, parts: { cell: cellText }, name: "cell", where,
      put: c => {
        const v = String(c.cell ?? "");
        td.removeAttribute("data-f"); td.removeAttribute("data-v"); td.removeAttribute("title");
        td.className = v.startsWith("=") ? "f" : "";
        td.textContent = v;
        return [td];
      },
    };
  }

  return { page, html, read, plain, tools, act, letters, value, element };
})();
if (typeof module !== "undefined") module.exports = SheetDoc;
