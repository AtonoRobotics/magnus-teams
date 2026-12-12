// A spreadsheet edited where it is shown (artifacts.js), as Excel edits one
// (decisions/2026-12-11-spreadsheets-are-spreadsheets.md): a cell is picked
// with a click, the arrows or Tab, a range by dragging or with Shift; typing
// replaces a cell, F2 or a double click edits what it holds, and the formula
// bar shows the formula behind a result. While a formula is typed, a click
// on a cell writes its reference. Copy, cut, paste and fill move formulas'
// references as Excel does (sheet-refs.js); rows and columns inserted or
// deleted move every reference past them. Every change is worked out by the
// spreadsheet engine the file is written with (`/v1/artifacts/calc`), so
// what the page shows is what Excel shows. The page's own scripts are off:
// this acts on it from the app.
"use strict";

const SheetEdit = (() => {
  /** How long after the last change the sheet is worked out again. */
  const CALC_DELAY_MS = 150;
  /** The most steps Undo goes back. */
  const MAX_UNDO_STEPS = 100;
  /** The rows Page Up and Page Down move. */
  const PAGE_ROWS = 20;
  /** The shortest a sheet's page is fitted to the window, in pixels. */
  const MIN_PAGE_PX = 420;
  /** The room kept under the page in the window, in pixels. */
  const PAGE_MARGIN_PX = 32;
  /** Characters after which a click while typing a formula writes a reference. */
  const POINTING_AFTER = /[=+\-*/^(,:<>&;]\s*$/;
  /** A sheet name Excel refuses. */
  const BAD_NAME = /[[\]:*?/\\]/;

  /**
   * @typedef {{ doc: Document, cur: [number, number], anchor: [number, number], editing: HTMLTableCellElement|null,
   *   before: string, entering: boolean, undo: string[], redo: string[], seq: number, timer: number, drag: boolean,
   *   point: { at: number, len: number, from: [number, number] }|null, clip: { tsv: string, cells: { v: string, style: any }[][], r: number, c: number, cut: boolean, sheet: number }|null }} State
   */
  /** @type {WeakMap<Document, State>} */
  const states = new WeakMap();

  const tag = (/** @type {Element|null} */ el) => el?.tagName?.toLowerCase() || "";
  /** The sheet whose tab is chosen. @param {Document} doc */
  const index = doc => Math.max(0, [...doc.querySelectorAll("input.s-tab")].findIndex(i => /** @type {HTMLInputElement} */ (i).checked));
  const secOf = (/** @type {Document} */ doc) => /** @type {HTMLElement|null} */ (doc.querySelectorAll("section.s-sheet")[index(doc)] || null);
  const changed = (/** @type {Document} */ doc) => doc.body.dispatchEvent(new Event("input", { bubbles: true }));
  const bar = (/** @type {Document} */ doc) => /** @type {HTMLInputElement|null} */ (doc.querySelector(".s-in"));
  const refBox = (/** @type {Document} */ doc) => /** @type {HTMLInputElement|null} */ (doc.querySelector(".s-ref"));

  /** The merged ranges of a sheet. @param {HTMLElement} sec @returns {number[][]} */
  const merges = sec => { try { return JSON.parse(sec.getAttribute("data-merge") || "[]").map(SheetDoc.area).filter(Boolean); } catch { return []; } };
  /** The cell drawn at (r, c): a merged range's first cell for any cell in it. @param {HTMLElement} sec @param {number} r @param {number} c */
  function cellEl(sec, r, c) {
    const m = merges(sec).find(a => r >= a[0] && r <= a[2] && c >= a[1] && c <= a[3]);
    if (m) [r, c] = [m[0], m[1]];
    return /** @type {HTMLTableCellElement|null} */ (sec.querySelector(`td[data-r="${r}"][data-c="${c}"]`));
  }
  /** The sheet's drawn size, [rows, columns]. @param {HTMLElement} sec */
  const sizeOf = sec => [sec.querySelectorAll("tbody tr").length, sec.querySelectorAll("colgroup col").length - 1];
  const posOf = (/** @type {Element} */ td) => /** @type {[number, number]} */ ([Number(td.getAttribute("data-r")), Number(td.getAttribute("data-c"))]);

  /** The picked range, [top, left, bottom, right]. @param {State} st */
  const range = st => [Math.min(st.cur[0], st.anchor[0]), Math.min(st.cur[1], st.anchor[1]), Math.max(st.cur[0], st.anchor[0]), Math.max(st.cur[1], st.anchor[1])];
  /** Every drawn cell in the picked range. @param {State} st */
  function rangeCells(st) {
    const sec = secOf(st.doc);
    if (!sec) return [];
    const [t, l, b, r] = range(st);
    return /** @type {HTMLTableCellElement[]} */ ([...sec.querySelectorAll("td[data-r]")].filter(td => { const [y, x] = posOf(td); return y >= t && y <= b && x >= l && x <= r; }));
  }

  /** Draws the picked range and puts the active cell in the bars. @param {State} st */
  function paint(st) {
    const sec = secOf(st.doc);
    if (!sec) return;
    sec.querySelectorAll(".sel, .cur").forEach(el => el.classList.remove("sel", "cur"));
    sec.querySelectorAll("th.hl").forEach(el => el.classList.remove("hl"));
    const [t, l, b, r] = range(st);
    const many = t !== b || l !== r;
    if (many) rangeCells(st).forEach(td => td.classList.add("sel"));
    const td = cellEl(sec, st.cur[0], st.cur[1]);
    td?.classList.add("cur");
    const heads = sec.querySelectorAll("thead th");
    for (let c = l; c <= r; c++) heads[c + 1]?.classList.add("hl");
    const rows = sec.querySelectorAll("tbody tr");
    for (let y = t; y <= b; y++) rows[y]?.querySelector("th")?.classList.add("hl");
    const name = SheetDoc.nameOf(st.cur[0], st.cur[1]);
    const box = refBox(st.doc);
    if (box && st.doc.activeElement !== box) box.value = many ? `${SheetDoc.nameOf(t, l)}:${SheetDoc.nameOf(b, r)}` : name;
    const fx = bar(st.doc);
    if (fx && !st.editing) fx.value = td?.getAttribute("data-v") || "";
    if (td && !st.editing) {
      td.scrollIntoView?.({ block: "nearest", inline: "nearest" });
      // The page's selection sits in the active cell, for Magnus's Redo.
      const sel = st.doc.getSelection(), rg = st.doc.createRange();
      rg.selectNodeContents(td); rg.collapse(true);
      sel?.removeAllRanges(); sel?.addRange(rg);
    }
  }

  /** Picks a cell, or stretches the range to it. @param {State} st @param {number} r @param {number} c @param {boolean} [extend] */
  function pick(st, r, c, extend = false) {
    const sec = secOf(st.doc);
    if (!sec) return;
    grow(st, r + 1, c + 1);
    const [rows, cols] = sizeOf(sec);
    st.cur = [Math.max(0, Math.min(rows - 1, r)), Math.max(0, Math.min(cols - 1, c))];
    if (!extend) st.anchor = [...st.cur];
    paint(st);
  }

  /** The sheet drawn at least `rows` by `cols`, so a move or paste past its edge has cells. @param {State} st @param {number} rows @param {number} cols */
  function grow(st, rows, cols) {
    const sec = secOf(st.doc);
    if (!sec) return;
    const [have, wide] = sizeOf(sec);
    if (rows <= have && cols <= wide) return;
    const wb = SheetDoc.read(st.doc.body);
    redraw(st, wb, Math.max(rows, have), Math.max(cols, wide));
  }

  /**
   * The page drawn again from a workbook, on the same tab, at least
   * `rows` by `cols`, then worked out.
   * @param {State} st @param {Workbook} wb @param {number} [rows] @param {number} [cols]
   */
  function redraw(st, wb, rows = 0, cols = 0) {
    const i = Math.min(index(st.doc), wb.sheets.length - 1);
    const fx = bar(st.doc), ref = refBox(st.doc);
    const keep = { fx: fx?.value, ref: ref?.value };
    // What each formula came to, kept until the engine works the sheet out again.
    const was = new Map([...st.doc.querySelectorAll("section.s-sheet")].flatMap((sec, j) => [...sec.querySelectorAll("td[data-v^='=']")].map(td => [`${j}|${td.getAttribute("data-r")}|${td.getAttribute("data-c")}|${td.getAttribute("data-v")}`, [td.textContent, td.className]])));
    st.doc.body.innerHTML = SheetDoc.html(wb, { rows, cols });
    st.doc.querySelectorAll("section.s-sheet").forEach((sec, j) => sec.querySelectorAll("td[data-v^='=']").forEach(td => {
      const got = was.get(`${j}|${td.getAttribute("data-r")}|${td.getAttribute("data-c")}|${td.getAttribute("data-v")}`);
      if (got) { td.textContent = got[0]; for (const k of ["n", "b", "e"]) td.classList.toggle(k, got[1].split(" ").includes(k)); }
    }));
    const radio = /** @type {HTMLInputElement|null} */ (st.doc.getElementById(`s-tab-${i}`));
    if (radio) radio.checked = true;
    wireBars(st);
    if (bar(st.doc) && keep.fx != null) /** @type {HTMLInputElement} */ (bar(st.doc)).value = keep.fx;
    if (refBox(st.doc) && keep.ref != null) /** @type {HTMLInputElement} */ (refBox(st.doc)).value = keep.ref;
    frozen(st.doc);
    paint(st);
    calc(st);
  }

  /** Frozen rows placed by their drawn heights, which words that wrap make taller. @param {Document} doc */
  function frozen(doc) {
    for (const sec of doc.querySelectorAll("section.s-sheet")) {
      const head = /** @type {HTMLElement|null} */ (sec.querySelector("thead tr"));
      let top = head?.offsetHeight || SheetDoc.HEAD_PX;
      for (const tr of /** @type {NodeListOf<HTMLTableRowElement>} */ (sec.querySelectorAll("tbody tr"))) {
        const cells = /** @type {NodeListOf<HTMLElement>} */ (tr.querySelectorAll("td.fz[data-pos*='top:']"));
        if (!cells.length) break;
        const th = /** @type {HTMLElement|null} */ (tr.querySelector("th"));
        if (th) th.style.top = `${top}px`;
        cells.forEach(td => { td.style.top = `${top}px`; });
        top += tr.offsetHeight;
      }
    }
  }

  /** The state undone to: the workbook as it was, saved before a change. @param {State} st */
  function snapshot(st) {
    st.undo.push(JSON.stringify(SheetDoc.read(st.doc.body)));
    if (st.undo.length > MAX_UNDO_STEPS) st.undo.shift();
    st.redo = [];
  }

  /** Works the sheet out again a moment after the last change. @param {State} st */
  function calc(st) {
    clearTimeout(st.timer);
    st.timer = Number(setTimeout(() => worked(st), CALC_DELAY_MS));
  }

  /** Sends the workbook to the engine and shows what each cell comes to. @param {State} st */
  async function worked(st) {
    const seq = ++st.seq;
    const wb = SheetDoc.read(st.doc.body);
    let got;
    try { got = (await Server.artifacts.calc(wb)).sheet; }
    catch (e) { if (seq === st.seq) toast(`The sheet could not be worked out: ${/** @type {Error} */ (e).message}`); return; }
    if (seq !== st.seq) return;
    const secs = st.doc.querySelectorAll("section.s-sheet");
    got.sheets.forEach((s, i) => {
      const sec = secs[i];
      if (!sec) return;
      for (const td of /** @type {NodeListOf<HTMLTableCellElement>} */ (sec.querySelectorAll("td[data-r]"))) {
        if (td === st.editing) continue;
        const [r, c] = posOf(td);
        const { v, shown, kind } = SheetDoc.cellOf(s.rows[r]?.[c]);
        td.textContent = shown || v;
        td.classList.toggle("n", kind === "number");
        td.classList.toggle("b", kind === "logical");
        td.classList.toggle("e", kind === "error");
      }
      sec.querySelectorAll("tbody tr").forEach(tr => spill(/** @type {HTMLTableRowElement} */ (tr)));
    });
  }

  /** Words run over the empty cells to their right, as in Excel. @param {HTMLTableRowElement} tr */
  function spill(tr) {
    const tds = /** @type {HTMLTableCellElement[]} */ ([...tr.querySelectorAll("td")]);
    tds.forEach((td, i) => {
      const next = tds[i + 1];
      const words = !!td.textContent && !td.classList.contains("n") && !td.classList.contains("w") && td.colSpan === 1;
      td.classList.toggle("spill", words && !!next && !next.textContent);
    });
  }

  /** A cell's look and value written to it. @param {HTMLTableCellElement} td @param {string} v @param {any} style */
  function put(td, v, style) {
    if (v) td.setAttribute("data-v", v); else td.removeAttribute("data-v");
    const keys = Object.keys(style).filter(k => style[k] != null && style[k] !== false && style[k] !== "");
    const clean = Object.fromEntries(keys.map(k => [k, style[k]]));
    if (keys.length) td.setAttribute("data-st", JSON.stringify(clean)); else td.removeAttribute("data-st");
    td.setAttribute("style", (td.getAttribute("data-pos") || "") + SheetDoc.css(clean));
    td.classList.toggle("w", !!clean.wrap);
    // A formula shows what it comes to once the engine has worked it out.
    if (td !== /** @type {any} */ (td.ownerDocument).__editing && !v.startsWith("=")) td.textContent = v;
  }

  /** Typed values set, a change recorded and worked out. @param {State} st @param {[HTMLTableCellElement, string][]} sets */
  function setValues(st, sets) {
    if (!sets.length) return;
    snapshot(st);
    for (const [td, v] of sets) put(td, v, SheetDoc.cellAt(td).style);
    changed(st.doc);
    calc(st);
  }

  /** Each picked cell's look changed by `fn`, recorded and worked out. @param {State} st @param {(style: any, td: HTMLTableCellElement) => void} fn */
  function restyle(st, fn) {
    const cells = rangeCells(st);
    if (!cells.length) return;
    snapshot(st);
    for (const td of cells) {
      const { v, style } = SheetDoc.cellAt(td);
      fn(style, td);
      put(td, v, style);
    }
    changed(st.doc);
    calc(st);
  }

  /** Starts editing the active cell, with `text` typed or what it holds. @param {State} st @param {string|null} text */
  function edit(st, text) {
    const sec = secOf(st.doc);
    const td = sec && cellEl(sec, st.cur[0], st.cur[1]);
    if (!td) return;
    st.anchor = [...st.cur];
    paint(st);
    st.editing = td;
    /** @type {any} */ (st.doc).__editing = td;
    st.before = td.getAttribute("data-v") || "";
    st.entering = text !== null;
    td.classList.add("editing");
    td.contentEditable = "true";
    td.textContent = text ?? st.before;
    td.focus();
    caretEnd(st.doc, td);
    const fx = bar(st.doc);
    if (fx) fx.value = td.textContent || "";
  }

  const caretEnd = (/** @type {Document} */ doc, /** @type {HTMLElement} */ el) => {
    const sel = doc.getSelection(), rg = doc.createRange();
    rg.selectNodeContents(el); rg.collapse(false);
    sel?.removeAllRanges(); sel?.addRange(rg);
  };

  /** Ends editing: what was typed kept, or put back. @param {State} st @param {boolean} keep @param {string} [value] */
  function finish(st, keep, value) {
    const td = st.editing;
    if (!td) return;
    const typed = value ?? (td.textContent || "").replace(/\n$/, "");
    td.contentEditable = "false";
    td.classList.remove("editing");
    st.editing = null;
    /** @type {any} */ (st.doc).__editing = null;
    st.point = null;
    st.doc.querySelectorAll("td.pick").forEach(el => el.classList.remove("pick"));
    if (keep && typed !== st.before) setValues(st, [[td, typed]]);
    else { td.textContent = st.before; calc(st); }
    st.doc.body.focus?.();
  }

  /** The words being typed: in the cell, or in the formula bar. @param {State} st */
  const typing = st => st.doc.activeElement === bar(st.doc) ? /** @type {HTMLInputElement} */ (bar(st.doc)).value : st.editing?.textContent || "";

  /** While a formula is typed, a click on a cell writes its reference. @param {State} st @param {number} r @param {number} c @param {boolean} stretch */
  function point(st, r, c, stretch) {
    const fx = bar(st.doc), inBar = st.doc.activeElement === fx;
    const text = typing(st);
    if (!st.point) {
      if (!text.startsWith("=") || !POINTING_AFTER.test(text)) return false;
      st.point = { at: text.length, len: 0, from: [r, c] };
    }
    const from = stretch ? st.point.from : (st.point.from = [r, c]);
    const ref = from[0] === r && from[1] === c ? SheetDoc.nameOf(r, c) : `${SheetDoc.nameOf(Math.min(from[0], r), Math.min(from[1], c))}:${SheetDoc.nameOf(Math.max(from[0], r), Math.max(from[1], c))}`;
    const next = text.slice(0, st.point.at) + ref + text.slice(st.point.at + st.point.len);
    st.point.len = ref.length;
    st.doc.querySelectorAll("td.pick").forEach(el => el.classList.remove("pick"));
    const sec = secOf(st.doc);
    sec && cellEl(sec, r, c)?.classList.add("pick");
    if (inBar && fx) { fx.value = next; if (st.editing) st.editing.textContent = next; }
    else if (st.editing) { st.editing.textContent = next; caretEnd(st.doc, st.editing); if (fx) fx.value = next; }
    return true;
  }

  /** The edge of the data from the active cell, as Ctrl and an arrow go. @param {State} st @param {number} dr @param {number} dc */
  function edge(st, dr, dc) {
    const sec = secOf(st.doc);
    if (!sec) return st.cur;
    const [rows, cols] = sizeOf(sec);
    const full = (/** @type {number} */ r, /** @type {number} */ c) => !!cellEl(sec, r, c)?.getAttribute("data-v");
    let [r, c] = st.cur;
    const inside = (/** @type {number} */ y, /** @type {number} */ x) => y >= 0 && x >= 0 && y < rows && x < cols;
    const startFull = full(r, c) && inside(r + dr, c + dc) && full(r + dr, c + dc);
    if (startFull) { while (inside(r + dr, c + dc) && full(r + dr, c + dc)) { r += dr; c += dc; } }
    else { do { r += dr; c += dc; } while (inside(r, c) && !full(r, c)); if (!inside(r, c)) { r -= dr; c -= dc; } }
    return /** @type {[number, number]} */ ([r, c]);
  }

  /** The cells picked, as their typed values and looks. @param {State} st */
  function copied(st) {
    const sec = secOf(st.doc);
    const [t, l, b, r] = range(st);
    /** @type {{ v: string, style: any }[][]} */
    const cells = [];
    const shown = [];
    for (let y = t; y <= b; y++) {
      const row = [], words = [];
      for (let x = l; x <= r; x++) {
        const td = sec && cellEl(sec, y, x);
        row.push(td ? SheetDoc.cellAt(td) : { v: "", style: {} });
        words.push(td?.textContent || "");
      }
      cells.push(row); shown.push(words.join("\t"));
    }
    return { tsv: shown.join("\n"), cells, r: t, c: l };
  }

  /** Cells pasted at the active cell: from this sheet with their formulas moved, or text as typed. @param {State} st @param {string} text */
  function paste(st, text) {
    const sec = secOf(st.doc);
    if (!sec) return;
    const [r0, c0] = st.cur;
    const clip = st.clip && st.clip.tsv.replace(/\r/g, "") === text.replace(/\r/g, "").replace(/\n$/, "") ? st.clip : null;
    const grid = clip ? clip.cells : text.replace(/\r/g, "").replace(/\n$/, "").split("\n").map(line => line.split("\t").map(v => ({ v, style: null })));
    grow(st, r0 + grid.length, c0 + Math.max(...grid.map(g => g.length)));
    const s2 = secOf(st.doc);
    if (!s2) return;
    snapshot(st);
    if (clip?.cut && clip.sheet === index(st.doc)) {
      for (let y = 0; y < clip.cells.length; y++) for (let x = 0; x < clip.cells[y].length; x++) { const td = cellEl(s2, clip.r + y, clip.c + x); if (td) put(td, "", {}); }
    }
    grid.forEach((row, y) => row.forEach((cell, x) => {
      const td = cellEl(s2, r0 + y, c0 + x);
      if (!td) return;
      const v = clip && !clip.cut && cell.v.startsWith("=") ? SheetRefs.moved(cell.v, r0 - clip.r, c0 - clip.c) : cell.v;
      put(td, v, cell.style || SheetDoc.cellAt(td).style);
    }));
    if (clip?.cut) st.clip = null;
    st.anchor = [r0, c0];
    st.cur = [r0 + grid.length - 1, c0 + Math.max(...grid.map(g => g.length)) - 1];
    paint(st);
    changed(st.doc);
    calc(st);
  }

  /** The first row (or column) of the range copied over the rest, formulas moved. @param {State} st @param {"down"|"right"} way */
  function fill(st, way) {
    const sec = secOf(st.doc);
    if (!sec) return;
    let [t, l, b, r] = range(st);
    if (way === "down" && t === b && t > 0) t -= 1;
    if (way === "right" && l === r && l > 0) l -= 1;
    /** @type {[HTMLTableCellElement, string][]} */
    const sets = [];
    for (let y = t; y <= b; y++) for (let x = l; x <= r; x++) {
      if ((way === "down" && y === t) || (way === "right" && x === l)) continue;
      const src = way === "down" ? cellEl(sec, t, x) : cellEl(sec, y, l);
      const td = cellEl(sec, y, x);
      if (!src || !td) continue;
      const v = src.getAttribute("data-v") || "";
      sets.push([td, v.startsWith("=") ? SheetRefs.moved(v, way === "down" ? y - t : 0, way === "right" ? x - l : 0) : v]);
    }
    setValues(st, sets);
  }

  /** Σ: a sum of the numbers above the active cell, or to its left. @param {State} st */
  function autosum(st) {
    const sec = secOf(st.doc);
    if (!sec) return;
    const [r, c] = st.cur;
    const num = (/** @type {number} */ y, /** @type {number} */ x) => cellEl(sec, y, x)?.classList.contains("n");
    let top = r;
    while (top > 0 && num(top - 1, c)) top--;
    let left = c;
    while (left > 0 && num(r, left - 1)) left--;
    const f = top < r ? `=SUM(${SheetDoc.nameOf(top, c)}:${SheetDoc.nameOf(r - 1, c)})` : left < c ? `=SUM(${SheetDoc.nameOf(r, left)}:${SheetDoc.nameOf(r, c - 1)})` : "=SUM()";
    const td = cellEl(sec, r, c);
    if (td) setValues(st, [[td, f]]);
  }

  /** Rows or columns inserted (n > 0) or deleted at `at`: every formula's references moved. @param {State} st @param {"row"|"col"} axis @param {number} at @param {number} n */
  function reshape(st, axis, at, n) {
    snapshot(st);
    const wb = SheetDoc.read(st.doc.body);
    const i = index(st.doc), s = wb.sheets[i];
    if (axis === "row") {
      if (n > 0) s.rows.splice(at, 0, ...Array.from({ length: n }, () => []));
      else s.rows.splice(at, -n);
    } else {
      for (const row of s.rows) {
        while (row.length < at) row.push("");
        if (n > 0) row.splice(at, 0, ...Array(n).fill("")); else row.splice(at, -n);
      }
      if (s.columns) { if (n > 0) s.columns.splice(at, 0, ...Array(n).fill(null)); else s.columns.splice(at, -n); }
    }
    const change = { name: s.name, axis, at, n };
    wb.sheets.forEach((sheet, j) => sheet.rows.forEach(row => row.forEach((x, k) => {
      const cell = SheetDoc.cellOf(x);
      if (cell.v.startsWith("=")) row[k] = SheetDoc.cellFrom(SheetRefs.shifted(cell.v, { ...change, here: i === j }), cell.style);
    })));
    const shift = (/** @type {string} */ m) => SheetRefs.shifted(`=${m}`, { ...change, here: true }).slice(1);
    s.merge = (s.merge || []).map(shift).filter(m => !m.includes("#REF!"));
    if (s.freeze) s.freeze = shift(s.freeze).includes("#REF!") ? undefined : shift(s.freeze);
    redraw(st, wb);
    changed(st.doc);
  }

  /** A sheet added after the others, and shown. @param {State} st */
  function addSheet(st) {
    snapshot(st);
    const wb = SheetDoc.read(st.doc.body);
    const names = new Set(wb.sheets.map(s => s.name.toLowerCase()));
    let n = wb.sheets.length + 1;
    while (names.has(`sheet${n}`)) n++;
    wb.sheets.push({ name: `Sheet${n}`, rows: [] });
    st.doc.body.innerHTML = SheetDoc.html(wb);
    const radio = /** @type {HTMLInputElement|null} */ (st.doc.getElementById(`s-tab-${wb.sheets.length - 1}`));
    if (radio) radio.checked = true;
    wireBars(st);
    pick(st, 0, 0);
    changed(st.doc);
  }

  /** A sheet renamed, and every formula that names it. @param {State} st @param {number} i @param {string} name */
  function rename(st, i, name) {
    const wb = SheetDoc.read(st.doc.body);
    const from = wb.sheets[i]?.name;
    name = name.trim();
    if (!from || name === from) return;
    if (!name || name.length > 31 || BAD_NAME.test(name) || wb.sheets.some((s, j) => j !== i && s.name.toLowerCase() === name.toLowerCase())) {
      toast("A sheet's name is 1-31 characters, not another sheet's, without [ ] : * ? / \\");
      redraw(st, wb);
      return;
    }
    snapshot(st);
    wb.sheets[i].name = name;
    wb.sheets.forEach(s => s.rows.forEach(row => row.forEach((x, k) => {
      const cell = SheetDoc.cellOf(x);
      if (cell.v.startsWith("=")) row[k] = SheetDoc.cellFrom(SheetRefs.renamed(cell.v, from, name), cell.style);
    })));
    redraw(st, wb);
    changed(st.doc);
  }

  /** The formula bar and the cell box wired to the sheet; a tab renamed by a double click. @param {State} st */
  function wireBars(st) {
    const fx = bar(st.doc), box = refBox(st.doc);
    if (fx) {
      fx.readOnly = false;
      fx.addEventListener("focus", () => { if (!st.editing) { const sec = secOf(st.doc); const td = sec && cellEl(sec, st.cur[0], st.cur[1]); if (td) { st.editing = td; st.before = td.getAttribute("data-v") || ""; td.classList.add("editing"); } } });
      fx.addEventListener("input", () => { st.point = null; if (st.editing) st.editing.textContent = fx.value; });
      fx.addEventListener("keydown", e => {
        if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); finish(st, true, fx.value); move(st, e.key === "Tab" ? 0 : e.shiftKey ? -1 : 1, e.key === "Tab" ? (e.shiftKey ? -1 : 1) : 0); }
        else if (e.key === "Escape") { e.preventDefault(); finish(st, false); fx.value = st.before; st.doc.body.focus?.(); }
      });
    }
    if (box) {
      box.readOnly = false;
      box.addEventListener("keydown", e => {
        if (e.key !== "Enter") return;
        e.preventDefault();
        const a = SheetDoc.area(box.value);
        if (!a) { toast("Name a cell, as B4, or a range, as A1:C3"); return; }
        st.anchor = [a[0], a[1]];
        pick(st, a[2], a[3], true);
        st.doc.body.focus?.();
      });
    }
    st.doc.querySelectorAll(".s-tabs label").forEach(label => {
      const l = /** @type {HTMLElement} */ (label);
      l.addEventListener("dblclick", () => {
        l.contentEditable = "true"; l.focus(); caretEnd(st.doc, l);
        const done = () => { l.contentEditable = "false"; rename(st, Number(l.dataset.i), l.textContent || ""); };
        l.addEventListener("blur", done, { once: true });
        l.addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); l.blur(); } if (e.key === "Escape") { l.textContent = l.closest(".s-tabs") ? /** @type {HTMLElement} */ (st.doc.querySelectorAll("section.s-sheet")[Number(l.dataset.i)])?.dataset.name || "" : ""; l.blur(); } });
      });
    });
    st.doc.querySelectorAll("input.s-tab").forEach(radio => radio.addEventListener("change", () => { st.cur = [0, 0]; st.anchor = [0, 0]; paint(st); }));
  }

  /** The active cell moved, an edit ended first. @param {State} st @param {number} dr @param {number} dc @param {boolean} [extend] */
  function move(st, dr, dc, extend = false) {
    if (st.editing) finish(st, true);
    pick(st, st.cur[0] + dr, st.cur[1] + dc, extend);
  }

  /**
   * A bar tool acting on the picked cells. Says whether it was one of these.
   * @param {Document} doc @param {string} key @param {string} [value]
   */
  function act(doc, key, value) {
    const st = states.get(doc);
    if (!st) return false;
    if (st.editing) finish(st, true);
    const [t, l, b, r] = range(st);
    const toggle = (/** @type {string} */ k) => { const on = !SheetDoc.cellAt(cellEl(/** @type {HTMLElement} */ (secOf(doc)), st.cur[0], st.cur[1]) || doc.body).style[k]; restyle(st, s => { s[k] = on; }); };
    /** @type {Record<string, () => void>} */
    const tools = {
      bold: () => toggle("bold"), italic: () => toggle("italic"), underline: () => toggle("underline"), strikeThrough: () => toggle("strike"), wrap: () => toggle("wrap"),
      fill: () => restyle(st, s => { s.fill = value; }), foreColor: () => restyle(st, s => { s.color = value; }),
      left: () => restyle(st, s => { s.align = "left"; }), center: () => restyle(st, s => { s.align = "center"; }), right: () => restyle(st, s => { s.align = "right"; }),
      format: () => restyle(st, s => { s.format = value === "general" ? undefined : value; }),
      size: () => restyle(st, s => { s.size = Number(value) || undefined; }),
      removeFormat: () => restyle(st, s => { for (const k of Object.keys(s)) delete s[k]; }),
      border: () => restyle(st, (s, td) => {
        const [y, x] = posOf(td);
        const thin = "thin";
        if (value === "none") delete s.border;
        else if (value === "all") s.border = { top: thin, bottom: thin, left: thin, right: thin };
        else if (value === "outline") s.border = { ...(s.border || {}), ...(y === t ? { top: thin } : {}), ...(y === b ? { bottom: thin } : {}), ...(x === l ? { left: thin } : {}), ...(x === r ? { right: thin } : {}) };
        else if (value === "total") s.border = { ...(s.border || {}), top: thin, bottom: "double" };
        else if (value === "top" || value === "bottom") s.border = { ...(s.border || {}), [value]: thin };
      }),
      merge: () => {
        const sec = secOf(doc);
        if (!sec) return;
        snapshot(st);
        const wb = SheetDoc.read(doc.body), s = wb.sheets[index(doc)];
        const name = `${SheetDoc.nameOf(t, l)}:${SheetDoc.nameOf(b, r)}`;
        const has = (s.merge || []).some(m => { const a = SheetDoc.area(m); return !!a && a[0] <= b && a[2] >= t && a[1] <= r && a[3] >= l; });
        if (has) s.merge = (s.merge || []).filter(m => { const a = SheetDoc.area(m); return !(a && a[0] <= b && a[2] >= t && a[1] <= r && a[3] >= l); });
        else if (t !== b || l !== r) {
          // Excel keeps the first cell's value; the rest are emptied.
          s.merge = [...(s.merge || []), name];
          for (let y = t; y <= b; y++) for (let x = l; x <= r; x++) if (y !== t || x !== l) { const row = s.rows[y]; if (row && row[x] != null) row[x] = SheetDoc.cellFrom("", SheetDoc.cellOf(row[x]).style); }
        }
        st.cur = [t, l]; st.anchor = [t, l];
        redraw(st, wb);
        changed(doc);
      },
      freeze: () => {
        snapshot(st);
        const wb = SheetDoc.read(doc.body), s = wb.sheets[index(doc)];
        s.freeze = s.freeze || st.cur[0] + st.cur[1] === 0 ? undefined : SheetDoc.nameOf(st.cur[0], st.cur[1]);
        if (!s.freeze) delete s.freeze;
        redraw(st, wb);
        changed(doc);
      },
      sum: () => autosum(st),
      filldown: () => fill(st, "down"),
      rowabove: () => reshape(st, "row", t, b - t + 1), rowbelow: () => reshape(st, "row", b + 1, b - t + 1),
      colleft: () => reshape(st, "col", l, r - l + 1), colright: () => reshape(st, "col", r + 1, r - l + 1),
      delrow: () => reshape(st, "row", t, -(b - t + 1)), delcol: () => reshape(st, "col", l, -(r - l + 1)),
      sheet: () => addSheet(st),
      delsheet: () => {
        const wb = SheetDoc.read(doc.body);
        if (wb.sheets.length < 2) { toast("A spreadsheet keeps at least one sheet"); return; }
        snapshot(st);
        wb.sheets.splice(index(doc), 1);
        const radio = /** @type {HTMLInputElement|null} */ (doc.getElementById("s-tab-0"));
        if (radio) radio.checked = true;
        redraw(st, wb);
        changed(doc);
      },
      undo: () => step(st, st.undo, st.redo), redo: () => step(st, st.redo, st.undo),
    };
    const tool = tools[key];
    if (!tool) return false;
    tool();
    doc.body.focus?.();
    return true;
  }

  /** Undo or Redo: the workbook as it was, the present kept to come back to. @param {State} st @param {string[]} from @param {string[]} to */
  function step(st, from, to) {
    const was = from.pop();
    if (!was) return;
    to.push(JSON.stringify(SheetDoc.read(st.doc.body)));
    redraw(st, JSON.parse(was));
    changed(st.doc);
  }

  /** The page fitted to the window under where it sits, so the grid scrolls in place. @param {Document} doc */
  function fit(doc) {
    const frame = /** @type {HTMLElement|null} */ (doc.defaultView?.frameElement || null);
    const view = frame?.ownerDocument?.defaultView;
    if (!frame || !view) return;
    const top = frame.getBoundingClientRect().top + view.scrollY;
    doc.body.style.height = `${Math.max(MIN_PAGE_PX, view.innerHeight - Math.max(0, top - view.scrollY) - PAGE_MARGIN_PX)}px`;
  }

  /** Keys as Excel takes them. @param {State} st @param {KeyboardEvent} e */
  function onKey(st, e) {
    const doc = st.doc, mod = e.ctrlKey || e.metaKey;
    const t = /** @type {HTMLElement} */ (e.target);
    if (t.closest?.(".s-bar, .s-tabs")) return;
    if (st.editing) {
      if (e.key === "Enter" && !e.altKey) { e.preventDefault(); move(st, e.shiftKey ? -1 : 1, 0); }
      else if (e.key === "Enter" && e.altKey) { e.preventDefault(); doc.execCommand("insertText", false, "\n"); }
      else if (e.key === "Tab") { e.preventDefault(); move(st, 0, e.shiftKey ? -1 : 1); }
      else if (e.key === "Escape") { e.preventDefault(); finish(st, false); paint(st); }
      else if (st.entering && !st.point && e.key.startsWith("Arrow")) { e.preventDefault(); move(st, e.key === "ArrowUp" ? -1 : e.key === "ArrowDown" ? 1 : 0, e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0); }
      else queueMicrotask(() => { st.point = null; const fx = bar(doc); if (fx && st.editing) fx.value = st.editing.textContent || ""; });
      return;
    }
    const arrows = /** @type {Record<string, [number, number]>} */ ({ ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] });
    if (arrows[e.key]) {
      e.preventDefault();
      const [dr, dc] = arrows[e.key];
      if (mod) { const [r, c] = edge(st, dr, dc); pick(st, r, c, e.shiftKey); } else pick(st, st.cur[0] + dr, st.cur[1] + dc, e.shiftKey);
      return;
    }
    const k = e.key.toLowerCase();
    if (mod && ["b", "i", "u"].includes(k)) { e.preventDefault(); act(doc, k === "b" ? "bold" : k === "i" ? "italic" : "underline"); return; }
    if (mod && k === "z") { e.preventDefault(); act(doc, e.shiftKey ? "redo" : "undo"); return; }
    if (mod && k === "y") { e.preventDefault(); act(doc, "redo"); return; }
    if (mod && k === "d") { e.preventDefault(); fill(st, "down"); return; }
    if (mod && k === "r") { e.preventDefault(); fill(st, "right"); return; }
    if (mod && k === "a") { e.preventDefault(); const sec = secOf(doc); if (sec) { st.anchor = [0, 0]; const [rows, cols] = sizeOf(sec); pick(st, rows - 1, cols - 1, true); } return; }
    if (mod && k === "home") { e.preventDefault(); pick(st, 0, 0); return; }
    if (e.altKey && e.key === "=") { e.preventDefault(); autosum(st); return; }
    if (mod) return;
    if (e.key === "Tab") { e.preventDefault(); pick(st, st.cur[0], st.cur[1] + (e.shiftKey ? -1 : 1)); return; }
    if (e.key === "Enter") { e.preventDefault(); pick(st, st.cur[0] + (e.shiftKey ? -1 : 1), st.cur[1]); return; }
    if (e.key === "Home") { e.preventDefault(); pick(st, st.cur[0], 0, e.shiftKey); return; }
    if (e.key === "PageDown" || e.key === "PageUp") { e.preventDefault(); pick(st, st.cur[0] + (e.key === "PageDown" ? PAGE_ROWS : -PAGE_ROWS), st.cur[1], e.shiftKey); return; }
    if (e.key === "F2") { e.preventDefault(); edit(st, null); return; }
    if (e.key === "Delete" || e.key === "Backspace") { e.preventDefault(); setValues(st, rangeCells(st).filter(td => td.getAttribute("data-v")).map(td => [td, ""])); return; }
    if (e.key.length === 1 && !e.altKey) { e.preventDefault(); edit(st, e.key); }
  }

  /**
   * The editor set up on a page open to edit: its design mode off, the
   * grid's keys, mouse, clipboard and bars on.
   * @param {Document} doc
   */
  function prepare(doc) {
    doc.designMode = "off";
    /** @type {State} */
    const st = { doc, cur: [0, 0], anchor: [0, 0], editing: null, before: "", entering: false, undo: [], redo: [], seq: 0, timer: 0, drag: false, point: null, clip: null };
    states.set(doc, st);
    doc.body.tabIndex = -1;
    wireBars(st);
    fit(doc);
    frozen(doc);
    doc.defaultView?.frameElement?.ownerDocument?.defaultView?.addEventListener("resize", () => fit(doc));
    doc.addEventListener("mousedown", e => {
      const target = /** @type {HTMLElement} */ (e.target);
      if (target.closest(".s-bar, .s-tabs")) return;
      const td = /** @type {HTMLTableCellElement|null} */ (target.closest("td[data-r]"));
      const th = /** @type {HTMLTableCellElement|null} */ (target.closest("th"));
      if (td) {
        const [r, c] = posOf(td);
        if (td === st.editing) return;
        if ((st.editing || doc.activeElement === bar(doc)) && point(st, r, c, e.shiftKey)) { e.preventDefault(); st.drag = true; return; }
        e.preventDefault();
        if (st.editing) finish(st, true);
        pick(st, r, c, e.shiftKey);
        st.drag = true;
        doc.body.focus?.();
        return;
      }
      if (th && tag(th) === "th") {
        e.preventDefault();
        const sec = secOf(doc);
        if (!sec) return;
        const [rows, cols] = sizeOf(sec);
        if (st.editing) finish(st, true);
        if (th.classList.contains("corner")) { st.anchor = [0, 0]; pick(st, rows - 1, cols - 1, true); }
        else if (th.closest("thead")) { const c = [...th.parentElement?.children || []].indexOf(th) - 1; if (!e.shiftKey) st.anchor = [0, c]; pick(st, rows - 1, c, true); }
        else { const r = [...(th.closest("tbody")?.children || [])].indexOf(/** @type {Element} */ (th.parentElement)); if (!e.shiftKey) st.anchor = [r, 0]; pick(st, r, cols - 1, true); }
        doc.body.focus?.();
      }
    });
    doc.addEventListener("mousemove", e => {
      if (!st.drag || !(e.buttons & 1)) { st.drag = false; return; }
      const td = /** @type {HTMLElement|null} */ (/** @type {HTMLElement} */ (e.target).closest?.("td[data-r]"));
      if (!td || td === st.editing) return;
      const [r, c] = posOf(td);
      if (st.point) point(st, r, c, true);
      else if (r !== st.cur[0] || c !== st.cur[1]) pick(st, r, c, true);
    });
    doc.addEventListener("mouseup", () => { st.drag = false; });
    doc.addEventListener("dblclick", e => {
      const td = /** @type {HTMLElement|null} */ (/** @type {HTMLElement} */ (e.target).closest?.("td[data-r]"));
      if (td && td !== st.editing) { e.preventDefault(); edit(st, null); }
    });
    doc.addEventListener("keydown", e => onKey(st, e));
    doc.addEventListener("input", e => { if (st.editing && e.target === st.editing) { const fx = bar(doc); if (fx) fx.value = st.editing.textContent || ""; } });
    doc.addEventListener("copy", e => { if (st.editing || doc.activeElement?.closest?.(".s-bar")) return; e.preventDefault(); const c = copied(st); st.clip = { ...c, cut: false, sheet: index(doc) }; e.clipboardData?.setData("text/plain", c.tsv); });
    doc.addEventListener("cut", e => { if (st.editing || doc.activeElement?.closest?.(".s-bar")) return; e.preventDefault(); const c = copied(st); st.clip = { ...c, cut: true, sheet: index(doc) }; e.clipboardData?.setData("text/plain", c.tsv); });
    doc.addEventListener("paste", e => { if (st.editing || doc.activeElement?.closest?.(".s-bar")) return; e.preventDefault(); paste(st, e.clipboardData?.getData("text/plain") || ""); });
    pick(st, 0, 0);
    doc.body.focus?.();
  }

  /**
   * The active cell, for Magnus to redo on its own, with where it is: its
   * column's first cell and its row's, as the sheet labels them. `put` sets
   * the cell Magnus gave back.
   * @param {Document} doc @param {Node|null} _at
   * @returns {{ el: HTMLElement, parts: { cell: string }, name: string, where: string, put: (c: { cell: string }) => HTMLElement[] }|null}
   */
  function element(doc, _at) {
    const st = states.get(doc), sec = secOf(doc);
    if (!st || !sec || st.editing) return null;
    const [r, c] = st.cur;
    const td = cellEl(sec, r, c);
    if (!td) return null;
    const label = (/** @type {number} */ y, /** @type {number} */ x) => (cellEl(sec, y, x)?.textContent || "").trim();
    const where = `cell ${SheetDoc.nameOf(r, c)} on sheet "${sec.dataset.name || ""}", column "${label(0, c)}", row "${label(r, 0)}"`;
    return {
      el: td, parts: { cell: td.getAttribute("data-v") || "" }, name: "cell", where,
      put: x => { setValues(st, [[td, String(x.cell ?? "")]]); return [td]; },
    };
  }

  return { act, prepare, element };
})();
Object.assign(SheetDoc, SheetEdit);
