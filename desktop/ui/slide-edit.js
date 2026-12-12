// Editing a presentation where it is shown (slide-doc.js draws it): the
// bar's slide tools (a slide added, copied, removed or laid out again; a
// point bulleted or indented; a picture, text box or shape added; a table
// grown; a slide's or the theme's colour), shapes moved and resized by their
// handles, Tab to indent, and one slide picked for Magnus to redo.
"use strict";

const SlideEdit = (() => {
  /** Where a new shape goes, in percent of the slide. */
  const NEW_SHAPE = { x: 35, y: 38, w: 30, h: 22 };
  const NEW_PICTURE = { x: 30, y: 25, w: 40, h: 50 };
  /** The smallest a shape is resized to, in percent. */
  const MIN_SIZE = 3;
  const MAX_LEVEL = 4;
  const SHAPES = new Set(["textbox", "rect", "rounded", "ellipse", "arrow"]);

  const changed = (/** @type {Document} */ doc) => doc.body.dispatchEvent(new Event("input", { bubbles: true }));
  /** The element a node is in. @param {Node|null} n */
  const elementOf = n => /** @type {HTMLElement|null} */ (n && n.nodeType !== 1 ? n.parentElement : n);
  /** The slide the caret is in, or the last one. @param {Document} doc */
  const current = doc => /** @type {HTMLElement|null} */ (elementOf(doc.getSelection()?.anchorNode || null)?.closest("section.slide") || doc.querySelector(".shape.on")?.closest("section.slide") || doc.querySelector("section.slide:last-of-type"));
  /** The shape the caret is in, or the one picked. @param {Document} doc */
  const shapeAt = doc => /** @type {HTMLElement|null} */ (elementOf(doc.getSelection()?.anchorNode || null)?.closest(".shape") || doc.querySelector(".shape.on"));
  /** The paragraphs the selection touches. @param {Document} doc */
  const parasAt = doc => {
    const sel = doc.getSelection();
    if (!sel?.rangeCount) return [];
    const range = sel.getRangeAt(0);
    const start = elementOf(range.startContainer)?.closest("p.pt");
    const all = [...doc.querySelectorAll("p.pt")].filter(p => range.intersectsNode(p));
    return all.length ? all : start ? [start] : [];
  };
  const renumber = (/** @type {Document} */ doc) => doc.querySelectorAll("section.slide .n").forEach((n, i) => { n.textContent = String(i + 1); });
  /** Slide sections drawn from slides, with their notes. @param {Document} doc @param {Slide[]} slides */
  const drawn = (doc, slides) => {
    const t = doc.createElement("template");
    t.innerHTML = SlideDoc.html({ theme: SlideDoc.themeIn(doc.body), slides });
    return /** @type {HTMLElement[]} */ ([...t.content.children]);
  };
  /** A slide drawn again from what it holds, changed by `f`. @param {Document} doc @param {HTMLElement} sec @param {(s: Slide) => void} f */
  const redraw = (doc, sec, f) => {
    const s = SlideDoc.slideOf(sec);
    f(s);
    const notes = sec.nextElementSibling?.tagName === "ASIDE" ? sec.nextElementSibling : null;
    const nodes = drawn(doc, [s]);
    sec.replaceWith(...nodes);
    notes?.remove();
    renumber(doc);
    return nodes[0];
  };
  /** The caret into a place of a slide. @param {Document} doc @param {Element|null} el */
  const caretIn = (doc, el) => {
    const p = el?.querySelector("p") || el;
    const sel = doc.getSelection();
    if (!p || !sel) return;
    const r = doc.createRange();
    r.selectNodeContents(p);
    r.collapse(false);
    sel.removeAllRanges();
    sel.addRange(r);
  };
  /** Adds a shape to the slide, drawn as the rest are. @param {Document} doc @param {HTMLElement} sec @param {SlideShape} sh */
  const addShape = (doc, sec, sh) => {
    const back = redraw(doc, sec, s => { (s.shapes ||= []).push(sh); });
    const added = /** @type {HTMLElement|null} */ (back.querySelector(".shape:last-of-type"));
    doc.querySelectorAll(".shape.on").forEach(x => x.classList.remove("on"));
    added?.classList.add("on");
    if (sh.kind !== "picture") caretIn(doc, added);
    return back;
  };

  /**
   * A bar tool acting on the slide, shape or points the caret is in.
   * @param {Document} doc @param {string} key @param {string} [value] @returns {boolean} whether it was one of these
   */
  function act(doc, key, value = "") {
    const sec = current(doc);
    if (!sec) return false;
    const th = SlideDoc.themeOf(SlideDoc.themeIn(doc.body));
    if (key === "slide" || key === "dupslide") {
      const s = key === "slide" ? { layout: "bullets" } : SlideDoc.slideOf(sec);
      const nodes = drawn(doc, [s]);
      (sec.nextElementSibling?.tagName === "ASIDE" ? sec.nextElementSibling : sec).after(...nodes);
      renumber(doc);
      caretIn(doc, nodes[0].querySelector('[data-role="title"]'));
    } else if (key === "delslide") {
      if (doc.querySelectorAll("section.slide").length < 2) return true;
      if (sec.nextElementSibling?.tagName === "ASIDE") sec.nextElementSibling.remove();
      sec.remove();
      renumber(doc);
    } else if (key === "layout") {
      if (!SlideDoc.LAYOUTS.some(([k]) => k === value)) return true;
      caretIn(doc, redraw(doc, sec, s => {
        s.layout = value;
        if (value === "stats" && !s.stats?.length) s.stats = [{ value: "", label: "" }, { value: "", label: "" }, { value: "", label: "" }];
        if (value === "chart" && !s.chart) s.chart = { kind: "bar", labels: ["A", "B", "C"], series: [{ name: "Series", values: [3, 5, 4] }] };
        if (value === "table" && !s.table?.length) s.table = [["Column", "Column", "Column"], ["", "", ""], ["", "", ""]];
      }).querySelector('[data-role="title"]'));
    } else if (key === "bullet" || key === "indent" || key === "outdent") {
      const ps = parasAt(doc);
      if (!ps.length) return true;
      const on = key === "bullet" && !ps.every(p => p.hasAttribute("data-bullet"));
      for (const p of ps) {
        if (key === "bullet") p.toggleAttribute("data-bullet", on);
        else {
          const level = Math.max(0, Math.min(MAX_LEVEL, Number(p.getAttribute("data-level") || 0) + (key === "indent" ? 1 : -1)));
          if (level) p.setAttribute("data-level", String(level)); else p.removeAttribute("data-level");
        }
      }
    } else if (key === "picture") {
      if (!SlideDoc.SAFE(value)) return true;
      const empty = sec.querySelector('[data-role="picture"]:not(:has(img))');
      if (empty) redraw(doc, sec, s => { s.picture = value; });
      else addShape(doc, sec, { kind: "picture", ...NEW_PICTURE, src: value });
    } else if (SHAPES.has(key)) {
      const kind = key === "textbox" ? "text" : key;
      addShape(doc, sec, { kind, ...NEW_SHAPE, ...(kind === "text" ? {} : { fill: th.accent }) });
    } else if (key === "delshape") {
      const sh = shapeAt(doc);
      if (!sh) return true;
      sh.remove();
    } else if (key === "row" || key === "col") {
      const table = /** @type {HTMLTableElement|null} */ (elementOf(doc.getSelection()?.anchorNode || null)?.closest("table") || sec.querySelector("table"));
      if (!table) return true;
      redraw(doc, sec, s => {
        const rows = s.table?.length ? s.table : [[""]];
        if (key === "row") rows.push(rows[0].map(() => ""));
        else rows.forEach((r, i) => r.push(i === 0 ? "Column" : ""));
        s.table = rows;
      });
    } else if (key === "slideBg") {
      const c = SlideDoc.hex(value);
      if (c) redraw(doc, sec, s => { s.background = c; });
    } else if (key === "shapeFill") {
      const sh = shapeAt(doc), c = SlideDoc.hex(value);
      if (!sh || !c) return true;
      const n = [...sec.querySelectorAll(".shape")].indexOf(sh);
      redraw(doc, sec, s => { const x = s.shapes?.[n]; if (x && x.kind !== "picture") x.fill = c; });
    } else if (key === "accent") {
      const c = SlideDoc.hex(value);
      if (!c) return true;
      const deck = SlideDoc.read(doc.body);
      deck.theme = { ...(deck.theme || {}), accent: c };
      doc.body.setAttribute("data-theme", JSON.stringify(deck.theme));
      doc.body.innerHTML = SlideDoc.html(deck);
    } else return false;
    changed(doc);
    return true;
  }

  /**
   * Shapes moved by their top-left handle, or a picture by itself, and
   * resized by their bottom-right one; Tab indents a point, Shift+Tab
   * outdents it. Set up on a page open to edit.
   * @param {Document} doc
   */
  function prepare(doc) {
    /** @type {{ el: HTMLElement, sec: DOMRect, x: number, y: number, start: number[], resize: boolean, id: number }|null} */
    let drag = null;
    const pct = (/** @type {HTMLElement} */ el, /** @type {string} */ k) => parseFloat(el.style.getPropertyValue(k)) || 0;
    doc.addEventListener("pointerdown", e => {
      const t = /** @type {HTMLElement} */ (e.target);
      const sh = /** @type {HTMLElement|null} */ (t.closest?.(".shape"));
      doc.querySelectorAll(".shape.on").forEach(x => { if (x !== sh) x.classList.remove("on"); });
      if (!sh) return;
      sh.classList.add("on");
      const handle = t.classList.contains("move") || t.classList.contains("grip") || (sh.dataset.kind === "picture" && t.tagName === "IMG") || t === sh && sh.dataset.kind === "picture";
      if (!handle) return;
      e.preventDefault();
      const sec = /** @type {HTMLElement} */ (sh.closest("section.slide")).getBoundingClientRect();
      drag = { el: sh, sec, x: e.clientX, y: e.clientY, start: ["left", "top", "width", "height"].map(k => pct(sh, k)), resize: t.classList.contains("grip"), id: e.pointerId };
      t.setPointerCapture?.(e.pointerId);
    });
    doc.addEventListener("pointermove", e => {
      if (!drag || e.pointerId !== drag.id) return;
      const dx = (e.clientX - drag.x) / drag.sec.width * 100, dy = (e.clientY - drag.y) / drag.sec.height * 100;
      const [x, y, w, h] = drag.start, r = (/** @type {number} */ n) => `${Math.round(n * 100) / 100}%`;
      if (drag.resize) {
        drag.el.style.width = r(Math.max(MIN_SIZE, Math.min(100 - x, w + dx)));
        drag.el.style.height = r(Math.max(MIN_SIZE, Math.min(100 - y, h + dy)));
      } else {
        drag.el.style.left = r(Math.max(0, Math.min(100 - w, x + dx)));
        drag.el.style.top = r(Math.max(0, Math.min(100 - h, y + dy)));
      }
    });
    const end = () => { if (drag) { drag = null; changed(doc); } };
    doc.addEventListener("pointerup", end);
    doc.addEventListener("pointercancel", end);
    doc.addEventListener("keydown", e => {
      if (e.key !== "Tab" || !parasAt(doc).length) return;
      e.preventDefault();
      act(doc, e.shiftKey ? "outdent" : "indent");
    });
  }

  /**
   * The slide `at` is in, for Magnus to redo on its own; `put` replaces it
   * with the slide Magnus gave back.
   * @param {Document} doc @param {Node|null} at
   * @returns {{ el: HTMLElement, parts: Deck, name: string, put: (d: Deck) => HTMLElement[] }|null}
   */
  function element(doc, at) {
    const sec = /** @type {HTMLElement|null} */ (elementOf(at)?.closest("section.slide") || null);
    if (!sec) return null;
    const theme = SlideDoc.themeIn(doc.body);
    return {
      el: sec, name: "slide",
      parts: Object.keys(theme).length ? { theme, slides: [SlideDoc.slideOf(sec)] } : { slides: [SlideDoc.slideOf(sec)] },
      // The slide is redone; its speaker notes stay the person's.
      put: d => {
        const [fresh] = drawn(doc, (d.slides || []).slice(0, 1));
        sec.replaceWith(fresh);
        renumber(doc);
        return [fresh];
      },
    };
  }

  return { act, prepare, element };
})();
Object.assign(SlideDoc, SlideEdit);
if (typeof module !== "undefined") module.exports = SlideEdit;
