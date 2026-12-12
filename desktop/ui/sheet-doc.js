// A spreadsheet in the app (decisions/2026-12-11-spreadsheets-are-spreadsheets.md):
// drawn as Excel shows it, from its file's sheets as the server's spreadsheet
// engine reads them (`ooxml::sheet::Workbook`): a formula bar, a grid with
// column letters and row numbers that stay in view, each cell's look, the
// columns' widths, merged cells and frozen rows, and a tab for each sheet.
// A cell shows what the engine worked out and keeps what was typed in it,
// so a formula is edited as the formula (sheet-edit.js). The page draws
// with its own scripts off: its tabs are plain HTML and CSS.
"use strict";

/** @typedef {{ top?: string, bottom?: string, left?: string, right?: string, color?: string }} CellBorder */
/** @typedef {{ bold?: boolean, italic?: boolean, underline?: boolean, strike?: boolean, color?: string, fill?: string, size?: number, font?: string, align?: "left"|"center"|"right", valign?: "top"|"middle"|"bottom", wrap?: boolean, format?: string, border?: CellBorder }} CellStyle */
/** @typedef {CellStyle & { v: string, shown?: string, kind?: "number"|"logical"|"error" }} CellObject */
/** @typedef {string | CellObject} SheetCell */
/** @typedef {{ name: string, rows: SheetCell[][], columns?: (number|null|{ width?: number })[], freeze?: string, merge?: string[] }} WorkSheet */
/** @typedef {{ sheets: WorkSheet[] }} Workbook */

const SheetDoc = (() => {
  const esc = (/** @type {unknown} */ s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c);

  /** A column's width in pixels for its width in characters, as Excel draws Calibri 11. */
  const PX_PER_CHAR = 7, PX_PADDING = 5;
  /** A column's width when none is set, in characters (the server's DEFAULT_WIDTH_CHARS). */
  const DEFAULT_WIDTH_CHARS = 10;
  /** A row's height, in pixels, before its words wrap. */
  const ROW_PX = 21;
  /** The column letters' row, in pixels. */
  const HEAD_PX = 22;
  /** The empty rows and columns drawn past the last filled one, to type into. */
  const SPARE_ROWS = 20, SPARE_COLUMNS = 4, MIN_ROWS = 40, MIN_COLUMNS = 12;
  /** The page's height until the editor fits it to the window. */
  const PAGE_PX = 620;
  /** The style fields a cell carries. */
  const STYLE_KEYS = ["bold", "italic", "underline", "strike", "color", "fill", "size", "font", "align", "valign", "wrap", "format", "border"];
  /** What a border line draws as: its width and dashes. */
  const LINES = /** @type {Record<string, [number, string]>} */ ({ thin: [1, "solid"], medium: [2, "solid"], thick: [3, "solid"], double: [3, "double"], dotted: [1, "dotted"], dashed: [1, "dashed"] });

  const STYLE = `
    html, body { margin: 0; height: 100%; }
    body { height: ${PAGE_PX}px; display: flex; flex-direction: column; background: #fff; color: #000; font: 11pt Calibri, Carlito, "Segoe UI", Arial, sans-serif; }
    .s-bar { display: flex; align-items: stretch; border-bottom: 1px solid #d4d4d4; background: #fff; flex: none; height: 28px; }
    .s-ref { width: 88px; border: 0; border-right: 1px solid #d4d4d4; font: 10pt "Segoe UI", Arial, sans-serif; padding: 0 8px; color: #222; background: #fff; }
    .s-fx { display: flex; align-items: center; padding: 0 10px; color: #6b7280; font: italic 600 10pt Georgia, serif; border-right: 1px solid #d4d4d4; }
    .s-in { flex: 1; border: 0; padding: 0 8px; font: 11pt Calibri, Carlito, "Segoe UI", Arial, sans-serif; outline: none; background: #fff; }
    .s-in:focus { box-shadow: inset 0 -2px 0 #217346; }
    .s-sheets { flex: 1; min-height: 0; position: relative; }
    .s-sheet { display: none; position: absolute; inset: 0; overflow: auto; background: #fff; }
    table.grid { border-collapse: collapse; table-layout: fixed; width: max-content; }
    .grid th, .grid td { border: 1px solid #e1e1e1; height: ${ROW_PX - 1}px; padding: 0 4px; overflow: hidden; white-space: nowrap; text-overflow: clip; vertical-align: bottom; line-height: 1.25; box-sizing: border-box; }
    .grid thead th { position: sticky; top: 0; z-index: 3; height: ${HEAD_PX}px; background: #f3f3f3; color: #444; font: 10pt "Segoe UI", Arial, sans-serif; text-align: center; vertical-align: middle; border-color: #d4d4d4; user-select: none; }
    .grid th.rn { position: sticky; left: 0; z-index: 2; background: #f3f3f3; color: #444; font: 10pt "Segoe UI", Arial, sans-serif; text-align: center; vertical-align: middle; border-color: #d4d4d4; user-select: none; }
    .grid thead th.corner { left: 0; z-index: 5; }
    .grid th.hl { background: #d3e3d7; color: #0e5c2f; font-weight: 600; }
    .grid td.n { text-align: right; }
    .grid td.b, .grid td.e { text-align: center; }
    .grid td.e { color: #b91c1c; }
    .grid td.w { white-space: pre-wrap; overflow-wrap: anywhere; }
    .grid td.spill { overflow: visible; }
    .grid td.fz { position: sticky; z-index: 1; background-color: #fff; }
    .grid td.sel { background-image: linear-gradient(rgba(33,115,70,.13), rgba(33,115,70,.13)); }
    .grid td.cur { outline: 2px solid #217346; outline-offset: -2px; }
    .grid td.editing { outline: 2px solid #217346; outline-offset: -2px; background-color: #fff; white-space: pre-wrap; overflow: visible; cursor: text; z-index: 4; position: relative; }
    .grid td.pick { outline: 2px dashed #2563eb; outline-offset: -2px; }
    .s-tabs { flex: none; display: flex; gap: 2px; padding: 0 8px; border-top: 1px solid #d4d4d4; background: #f3f3f3; height: 30px; align-items: stretch; overflow-x: auto; }
    .s-tabs label { display: flex; align-items: center; padding: 0 14px; font: 10pt "Segoe UI", Arial, sans-serif; color: #444; cursor: pointer; border-bottom: 3px solid transparent; white-space: nowrap; }
    .s-tabs label.add { color: #217346; font-weight: 700; }
    input.s-tab { display: none; }
    @media print {
      body { height: auto; display: block; }
      .s-bar, .s-tabs, .grid thead, .grid th.rn { display: none; }
      .s-sheets, .s-sheet { position: static; display: block; overflow: visible; }
      .s-sheet + .s-sheet { break-before: page; }
      .grid td.sel { background-image: none; } .grid td.cur { outline: none; }
    }`;

  /** Which sheet's tab shows which sheet, in CSS: the page's scripts are off. @param {number} n */
  const tabCss = n => Array.from({ length: n }, (_, i) => `#s-tab-${i}:checked ~ .s-sheets > .s-sheet:nth-child(${i + 1}) { display: block; } #s-tab-${i}:checked ~ .s-tabs label:nth-of-type(${i + 1}) { background: #fff; color: #217346; font-weight: 600; border-bottom-color: #217346; }`).join("\n");

  /** A column's letters: 0 is A, 26 is AA. @param {number} n */
  function letters(n) {
    let s = "";
    for (n += 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
    return s;
  }

  /** A cell reference's [row, column], 0-based: B3 is [2, 1]. @param {string} ref */
  function at(ref) {
    const m = /^\$?([A-Z]{1,3})\$?(\d+)$/.exec(String(ref).trim().toUpperCase());
    if (!m || m[2] === "0") return null;
    const col = [...m[1]].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;
    return /** @type {[number, number]} */ ([Number(m[2]) - 1, col]);
  }

  /** A cell's name: (0, 0) is A1. @param {number} r @param {number} c */
  const nameOf = (r, c) => `${letters(c)}${r + 1}`;

  /** A range's [top, left, bottom, right], 0-based. @param {string} range */
  function area(range) {
    const [a, b = a] = String(range).split(":");
    const p = at(a), q = at(b);
    if (!p || !q) return null;
    return [Math.min(p[0], q[0]), Math.min(p[1], q[1]), Math.max(p[0], q[0]), Math.max(p[1], q[1])];
  }

  /** Any cell as its parts. @param {SheetCell|undefined|null} x @returns {{ v: string, shown: string, kind: string, style: CellStyle }} */
  function cellOf(x) {
    if (x == null) return { v: "", shown: "", kind: "", style: {} };
    if (typeof x !== "object") return { v: String(x), shown: "", kind: "", style: {} };
    /** @type {Record<string, any>} */
    const style = {};
    for (const k of STYLE_KEYS) if (/** @type {any} */ (x)[k] != null && /** @type {any} */ (x)[k] !== false) style[k] = /** @type {any} */ (x)[k];
    return { v: String(x.v ?? ""), shown: String(x.shown ?? ""), kind: String(x.kind ?? ""), style };
  }

  /** A cell back as the server takes it: a string when it is only its text. @param {string} v @param {CellStyle} style */
  const cellFrom = (v, style) => Object.keys(style).length ? { v, ...style } : v;

  /** A colour the page may draw: #RRGGBB only. @param {unknown} c */
  const colour = c => /^#[0-9a-f]{6}$/i.test(String(c || "")) ? String(c) : "";

  /** A border as inset shadows: they never move the grid, and they draw on any side. @param {CellBorder|undefined} b @param {string} fill */
  function shadows(b, fill) {
    if (!b) return "";
    const c = colour(b.color) || "#000000", out = [];
    /** @type {Record<string, [number, number]>} */
    const dir = { top: [0, 1], bottom: [0, -1], left: [1, 0], right: [-1, 0] };
    for (const side of ["top", "bottom", "left", "right"]) {
      const kind = /** @type {any} */ (b)[side];
      if (!kind || !LINES[kind]) continue;
      const [w, style] = LINES[kind], [x, y] = dir[side];
      if (style === "double") out.push(`inset ${x}px ${y}px 0 ${c}`, `inset ${2 * x}px ${2 * y}px 0 ${fill || "#fff"}`, `inset ${3 * x}px ${3 * y}px 0 ${c}`);
      else out.push(`inset ${x * w}px ${y * w}px 0 ${c}`);
    }
    return out.length ? `box-shadow:${out.join(",")};` : "";
  }

  /** A cell's look as CSS. @param {CellStyle} s */
  function css(s) {
    const deco = [s.underline && "underline", s.strike && "line-through"].filter(Boolean).join(" ");
    const fill = colour(s.fill);
    const font = String(s.font || "").replace(/[^\w \-]/g, "");
    return [
      s.bold ? "font-weight:700;" : "", s.italic ? "font-style:italic;" : "", deco ? `text-decoration:${deco};` : "",
      colour(s.color) ? `color:${colour(s.color)};` : "", fill ? `background-color:${fill};` : "",
      Number(s.size) > 0 ? `font-size:${Math.min(96, Number(s.size))}pt;` : "", font ? `font-family:"${font}",Calibri,Carlito,sans-serif;` : "",
      s.align ? `text-align:${s.align === "center" ? "center" : s.align === "right" ? "right" : "left"};` : "",
      s.valign ? `vertical-align:${s.valign === "middle" ? "middle" : s.valign === "top" ? "top" : "bottom"};` : "",
      shadows(s.border, fill),
    ].join("");
  }

  /** A column's width in pixels. @param {number|null|undefined|{ width?: number }} col */
  const widthPx = col => {
    const w = typeof col === "number" ? col : col && typeof col === "object" ? Number(col.width) : NaN;
    return Math.round((Number.isFinite(w) && w > 0 ? w : DEFAULT_WIDTH_CHARS) * PX_PER_CHAR + PX_PADDING);
  };

  /**
   * The cell drawn: its place, what was typed and its look as attributes,
   * and what it shows. `o` is how it sits: its span, where it sticks when
   * frozen, and whether its words run over the empty cells to its right.
   * @param {SheetCell|undefined} x @param {number} r @param {number} c
   * @param {{ rows?: number, cols?: number, pos?: string, spill?: boolean }} [o]
   */
  function td(x, r, c, o = {}) {
    const { v, shown, kind, style } = cellOf(x);
    const cls = [kind === "number" ? "n" : kind === "logical" ? "b" : kind === "error" ? "e" : "", style.wrap ? "w" : "", o.spill ? "spill" : "", o.pos ? "fz" : ""].filter(Boolean);
    const attrs = [`data-r="${r}"`, `data-c="${c}"`];
    if (v) attrs.push(`data-v="${esc(v)}"`);
    if (Object.keys(style).length) attrs.push(`data-st="${esc(JSON.stringify(style))}"`);
    if (cls.length) attrs.push(`class="${cls.join(" ")}"`);
    if ((o.rows || 1) > 1) attrs.push(`rowspan="${o.rows}"`);
    if ((o.cols || 1) > 1) attrs.push(`colspan="${o.cols}"`);
    if (o.pos) attrs.push(`data-pos="${esc(o.pos)}"`);
    // A formula not yet worked out shows nothing, never its own words.
    return `<td ${attrs.join(" ")} style="${esc((o.pos || "") + css(style))}">${esc(shown || (v.startsWith("=") ? "" : v))}</td>`;
  }

  /**
   * One sheet's grid, drawn at least `min` rows and columns.
   * @param {WorkSheet} s @param {number} i @param {{ rows?: number, cols?: number }} [min]
   */
  function grid(s, i, min = {}) {
    const rows = Array.isArray(s.rows) ? s.rows : [];
    const width = Math.max(MIN_COLUMNS, min.cols || 0, (s.columns?.length || 0), ...rows.map(r => (r?.length || 0) + SPARE_COLUMNS));
    const height = Math.max(MIN_ROWS, min.rows || 0, rows.length + SPARE_ROWS);
    /** @type {Map<string, [number, number]>} */
    const spans = new Map();
    const covered = new Set();
    for (const m of s.merge || []) {
      const a = area(m);
      if (!a) continue;
      spans.set(`${a[0]},${a[1]}`, [a[2] - a[0] + 1, a[3] - a[1] + 1]);
      for (let r = a[0]; r <= a[2]; r++) for (let c = a[1]; c <= a[3]; c++) if (r !== a[0] || c !== a[1]) covered.add(`${r},${c}`);
    }
    const freeze = s.freeze ? at(s.freeze) : null;
    const [fr, fc] = freeze || [0, 0];
    const cols = s.columns || [];
    const px = Array.from({ length: width }, (_, c) => widthPx(cols[c]));
    const left = (/** @type {number} */ c) => 40 + px.slice(0, c).reduce((a, b) => a + b, 0);
    const colgroup = `<colgroup><col style="width:40px">${px.map((w, c) => `<col style="width:${w}px"${cols[c] != null ? ` data-w="${esc(typeof cols[c] === "object" ? /** @type {any} */ (cols[c])?.width ?? "" : cols[c])}"` : ""}>`).join("")}</colgroup>`;
    const head = `<thead><tr><th class="corner rn"></th>${px.map((_, c) => `<th>${letters(c)}</th>`).join("")}</tr></thead>`;
    const body = Array.from({ length: height }, (_, r) => {
      const row = rows[r] || [];
      const cells = [];
      for (let c = 0; c < width; c++) {
        if (covered.has(`${r},${c}`)) continue;
        const span = spans.get(`${r},${c}`);
        const pos = (r < fr ? `top:${HEAD_PX + r * ROW_PX}px;` : "") + (c < fc ? `left:${left(c)}px;` : "");
        const x = row[c];
        // Words with nothing to their right run over the empty cells, as in Excel.
        const { v, kind, style } = cellOf(x);
        const spill = !!v && !kind && !style.wrap && !span && cellOf(row[c + 1]).v === "" && !covered.has(`${r},${c + 1}`);
        cells.push(td(x, r, c, { rows: span?.[0], cols: span?.[1], pos, spill }));
      }
      const rowPos = r < fr ? ` style="position:sticky;top:${HEAD_PX + r * ROW_PX}px;z-index:3"` : "";
      return `<tr><th class="rn"${rowPos}>${r + 1}</th>${cells.join("")}</tr>`;
    }).join("");
    const merges = s.merge?.length ? ` data-merge="${esc(JSON.stringify(s.merge))}"` : "";
    return `<section class="s-sheet" data-i="${i}" data-name="${esc(s.name)}"${s.freeze ? ` data-freeze="${esc(s.freeze)}"` : ""}${merges}><table class="grid">${colgroup}${head}<tbody>${body}</tbody></table></section>`;
  }

  /**
   * The body's HTML: the formula bar, every sheet, and their tabs; each
   * sheet drawn at least `min` rows and columns.
   * @param {Workbook} wb @param {{ rows?: number, cols?: number }} [min]
   */
  function html(wb, min = {}) {
    const sheets = wb.sheets?.length ? wb.sheets : [{ name: "Sheet1", rows: [] }];
    const radios = sheets.map((_, i) => `<input type="radio" class="s-tab" name="s-tab" id="s-tab-${i}"${i ? "" : " checked"}>`).join("");
    const tabs = sheets.map((s, i) => `<label for="s-tab-${i}" data-i="${i}">${esc(s.name)}</label>`).join("");
    return `<div class="s-bar"><input class="s-ref" value="A1" aria-label="Cell" readonly><span class="s-fx" aria-hidden="true">fx</span><input class="s-in" aria-label="What the cell holds" readonly></div>`
      + `${radios}<div class="s-sheets">${sheets.map((s, i) => grid(s, i, min)).join("")}</div><nav class="s-tabs">${tabs}</nav><style>${tabCss(sheets.length)}</style>`;
  }

  /** The whole page for a frame. @param {Workbook} wb @param {string} [title] */
  const page = (wb, title = "") => `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>${esc(title)}</title><style>${STYLE}</style></head><body>${html(wb)}</body></html>`;

  /** A sheet section's cells, by position. @param {Element} sec */
  const cellsIn = sec => /** @type {HTMLTableCellElement[]} */ ([...sec.querySelectorAll("td[data-r]")]);

  /** A cell's typed value and look, from its drawn cell. @param {Element} el */
  function cellAt(el) {
    let style = {};
    try { style = JSON.parse(el.getAttribute("data-st") || "{}"); } catch { style = {}; }
    return { v: el.getAttribute("data-v") || "", style };
  }

  /**
   * The page back as the spreadsheet's sheets: what was typed in each cell
   * and its look, the columns' widths, frozen rows and merges.
   * @param {HTMLElement} body @returns {Workbook}
   */
  function read(body) {
    const secs = [...body.querySelectorAll("section.s-sheet")];
    return {
      sheets: secs.map((sec, i) => {
        /** @type {SheetCell[][]} */
        const rows = [];
        for (const el of cellsIn(sec)) {
          const { v, style } = cellAt(el);
          if (!v && !Object.keys(style).length) continue;
          const r = Number(el.getAttribute("data-r")), c = Number(el.getAttribute("data-c"));
          while (rows.length <= r) rows.push([]);
          while (rows[r].length < c) rows[r].push("");
          rows[r][c] = cellFrom(v, style);
        }
        const cols = [...sec.querySelectorAll("colgroup col")].slice(1).map(col => { const w = Number(col.getAttribute("data-w")); return w > 0 ? w : null; });
        while (cols.length && cols[cols.length - 1] == null) cols.pop();
        let merge = [];
        try { merge = JSON.parse(sec.getAttribute("data-merge") || "[]"); } catch { merge = []; }
        /** @type {WorkSheet} */
        const s = { name: sec.getAttribute("data-name") || `Sheet${i + 1}`, rows };
        if (cols.length) s.columns = cols;
        const freeze = sec.getAttribute("data-freeze");
        if (freeze) s.freeze = freeze;
        if (merge.length) s.merge = merge;
        return s;
      }),
    };
  }

  /** Its cells as tab-separated lines, as a spreadsheet pastes them. @param {Workbook} wb */
  const plain = wb => (wb.sheets || []).map(s => (s.rows || []).map(r => (r || []).map(x => { const c = cellOf(x); return c.shown || c.v; }).join("\t")).join("\n")).join("\n\n");

  return { page, html, read, plain, letters, at, nameOf, area, cellOf, cellFrom, cellAt, css, td, STYLE_KEYS, PAGE_PX, HEAD_PX, ROW_PX };
})();
if (typeof module !== "undefined") module.exports = SheetDoc;
