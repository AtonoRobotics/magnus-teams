// A formula's cell references moved as Excel moves them
// (decisions/2026-12-11-spreadsheets-are-spreadsheets.md): copied, pasted or
// filled to another cell, its relative references move with it and its $
// ones stay; a row or column inserted or deleted moves every reference past
// it, on that sheet and from others, and a reference to a deleted cell
// becomes #REF!. Words in quotes are never read as references.
"use strict";

const SheetRefs = (() => {
  /** A reference: an optional sheet, a cell, and an optional second cell making a range. */
  const REF = /(?<![\w.$'])((?:'(?:[^']|'')+'|[A-Za-z_][\w.]*)!)?(\$?)([A-Za-z]{1,3})(\$?)(\d+)(?::(\$?)([A-Za-z]{1,3})(\$?)(\d+))?(?![\w(!])/g;
  /** Words in quotes, left as they are. */
  const QUOTED = /("(?:[^"]|"")*")/;

  /** A column's number from its letters: A is 0. @param {string} l */
  const colOf = l => [...l.toUpperCase()].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;
  /** @param {number} n */
  const lettersOf = n => { let s = ""; for (n += 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s; return s; };

  /** @typedef {{ row: number, col: number, absRow: boolean, absCol: boolean }} End */
  /** @typedef {{ sheet: string, a: End, b: End|null }} Ref */

  /** A sheet's name as a reference's prefix holds it, unquoted. @param {string} p */
  const sheetOf = p => !p ? "" : p.startsWith("'") ? p.slice(1, -2).replace(/''/g, "'") : p.slice(0, -1);

  /** A reference written back. @param {string} prefix @param {End} e */
  const endText = e => `${e.absCol ? "$" : ""}${lettersOf(e.col)}${e.absRow ? "$" : ""}${e.row + 1}`;

  /**
   * The formula with each reference outside quotes given to `fn`, which
   * returns the reference moved, or null for #REF!.
   * @param {string} formula @param {(r: Ref) => Ref|null} fn
   */
  function map(formula, fn) {
    if (!formula.startsWith("=")) return formula;
    return formula.split(QUOTED).map((part, i) => i % 2 ? part : part.replace(REF, (whole, prefix = "", ac, cl, ar, rw, bc, cl2, br, rw2) => {
      /** @type {Ref} */
      const ref = { sheet: sheetOf(prefix), a: { col: colOf(cl), row: Number(rw) - 1, absCol: !!ac, absRow: !!ar }, b: cl2 ? { col: colOf(cl2), row: Number(rw2) - 1, absCol: !!bc, absRow: !!br } : null };
      const out = fn(ref);
      if (!out) return `${prefix}#REF!`;
      if (out.a.row < 0 || out.a.col < 0 || (out.b && (out.b.row < 0 || out.b.col < 0))) return `${prefix}#REF!`;
      return `${prefix}${endText(out.a)}${out.b ? `:${endText(out.b)}` : ""}`;
    })).join("");
  }

  /**
   * A formula copied `rows` down and `cols` across: its relative references
   * move with it, its $ ones stay.
   * @param {string} formula @param {number} rows @param {number} cols
   */
  function moved(formula, rows, cols) {
    const move = (/** @type {End} */ e) => ({ ...e, row: e.absRow ? e.row : e.row + rows, col: e.absCol ? e.col : e.col + cols });
    return map(formula, r => ({ ...r, a: move(r.a), b: r.b && move(r.b) }));
  }

  /**
   * A formula after `n` rows or columns were inserted at `at` on sheet
   * `name` (n below 0: deleted). `here` says whether the formula is on that
   * sheet, where references with no sheet point.
   * @param {string} formula @param {{ name: string, here: boolean, axis: "row"|"col", at: number, n: number }} change
   */
  function shifted(formula, { name, here, axis, at, n }) {
    const key = axis === "row" ? "row" : "col";
    return map(formula, r => {
      const on = r.sheet ? r.sheet.toLowerCase() === name.toLowerCase() : here;
      if (!on) return r;
      const shift = (/** @type {End} */ e) => ({ ...e, [key]: e[key] >= at ? e[key] + n : e[key] });
      if (n >= 0) return { ...r, a: shift(r.a), b: r.b && shift(r.b) };
      // Deleted: [at, at - n). A cell in it is gone; a range loses what was in it.
      const gone = (/** @type {number} */ x) => x >= at && x < at - n;
      if (!r.b) return gone(r.a[key]) ? null : { ...r, a: shift(r.a) };
      const lo = Math.min(r.a[key], r.b[key]), hi = Math.max(r.a[key], r.b[key]);
      if (gone(lo) && gone(hi)) return null;
      const newLo = gone(lo) ? at : lo >= at ? lo + n : lo;
      const newHi = gone(hi) ? at - 1 : hi >= at ? hi + n : hi;
      const first = r.a[key] <= r.b[key];
      return { ...r, a: { ...r.a, [key]: first ? newLo : newHi }, b: { ...r.b, [key]: first ? newHi : newLo } };
    });
  }

  /**
   * A formula after the sheet `from` was renamed `to`.
   * @param {string} formula @param {string} from @param {string} to
   */
  function renamed(formula, from, to) {
    const prefix = /^[A-Za-z_][\w.]*$/.test(to) ? `${to}!` : `'${to.replace(/'/g, "''")}'!`;
    if (!formula.startsWith("=")) return formula;
    return formula.split(QUOTED).map((part, i) => i % 2 ? part : part.replace(/((?:'(?:[^']|'')+'|[A-Za-z_][\w.]*)!)/g, p => sheetOf(p).toLowerCase() === from.toLowerCase() ? prefix : p)).join("");
  }

  return { moved, shifted, renamed, map };
})();
if (typeof module !== "undefined") module.exports = SheetRefs;
