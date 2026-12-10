// A Word document in the app (decisions/2026-12-06-a-document-is-its-file.md):
// drawn from its parts as a page that looks as Word prints it, edited where
// it is shown, and read back into its parts to be saved as a new .docx
// version. The parts are the server's `ooxml::word::Word`.
"use strict";

/** @typedef {{ text: string, bold?: boolean, italic?: boolean, underline?: boolean, strike?: boolean, code?: boolean, link?: string, color?: string, highlight?: string, size?: number, font?: string }} WordRun */
/** @typedef {"left"|"center"|"right"|"justify"} WordAlign */
/** @typedef {{ type: string, level?: number, ordered?: boolean, runs?: WordRun[], lines?: string[], rows?: WordRun[][][], part?: string, align?: WordAlign, fill?: string, header?: string, src?: string, width?: number, caption?: string }} WordBlock */
/** @typedef {{ blocks: WordBlock[] }} Word */

const WordDoc = (() => {
  const esc = (/** @type {string} */ s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c);
  const SAFE_LINK = /^(https?:\/\/|mailto:)/i;
  const SAFE_PICTURE = /^data:image\/(png|jpeg);base64,[A-Za-z0-9+/=\s]+$/;
  const ALIGNS = ["left", "center", "right", "justify"];

  /** A colour as the document keeps it, #RRGGBB, from what a page's style says; none for none. @param {string|null|undefined} c */
  function hex(c) {
    const t = String(c || "").trim();
    let m = t.match(/^#?([0-9a-f]{6})$/i);
    if (m) return `#${m[1].toUpperCase()}`;
    m = t.match(/^#([0-9a-f])([0-9a-f])([0-9a-f])$/i);
    if (m) return `#${m[1]}${m[1]}${m[2]}${m[2]}${m[3]}${m[3]}`.toUpperCase();
    m = t.match(/^rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)(?:[,\s/]+([\d.]+))?\s*\)$/i);
    if (!m || (m[4] !== undefined && Number(m[4]) === 0)) return undefined;
    return "#" + [m[1], m[2], m[3]].map(v => Math.min(255, Number(v)).toString(16).padStart(2, "0")).join("").toUpperCase();
  }
  /** Whether white words read better on a colour than black ones (`media::dark`). @param {string} c */
  const dark = c => { const h = hex(c); if (!h) return false; const [r, g, b] = [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255); return 0.299 * r + 0.587 * g + 0.114 * b < 0.55; };
  /** A paragraph's own placing and shading, as a page's style. @param {WordBlock} b */
  const blockStyle = b => [b.align && ALIGNS.includes(b.align) ? `text-align:${b.align}` : "", hex(b.fill) ? `background:${hex(b.fill)}` : ""].filter(Boolean).join(";");
  const styleAttr = (/** @type {string} */ st) => st ? ` style="${esc(st)}"` : "";

  /** The page's look: Word's default styles as the server writes them (`docx::styles`). */
  const STYLE = `
    html { background: #e5e7eb; padding: 12px 0; }
    body { margin: 0 auto; max-width: 8.5in; min-height: calc(100vh - 24px); box-sizing: border-box; padding: clamp(24px, 7vw, 1in); background: #fff; color: #111827; font: 11pt/1.15 Calibri, Carlito, "Segoe UI", Arial, sans-serif; outline: none; box-shadow: 0 1px 3px rgba(0,0,0,.12), 0 4px 16px rgba(0,0,0,.06); }
    p.w-fill { padding: 6pt 8pt; border-radius: 2px; }
    figure.w-image { margin: 0 0 8pt; user-select: none; }
    figure.w-image img { max-width: 100%; height: auto; display: inline-block; }
    figure.w-image figcaption { font-style: italic; font-size: 9pt; color: #4B5563; margin-top: 4pt; user-select: text; }
    p, li { margin: 0 0 8pt; }
    h1, h2, h3, h4, h5, h6 { color: #1F3864; font-weight: 700; margin: 12pt 0 4pt; }
    h1 { font-size: 18pt; } h2 { font-size: 15pt; } h3 { font-size: 13pt; } h4 { font-size: 12pt; } h5, h6 { font-size: 11pt; }
    blockquote { margin: 0 0 8pt 18pt; padding-left: 9pt; border-left: 3px solid #CBD5E1; color: #475569; font-style: italic; }
    pre { margin: 0 0 8pt; padding: 6pt 8pt; background: #F1F5F9; font: 9.5pt/1.3 Consolas, "Courier New", monospace; white-space: pre-wrap; }
    code { font-family: Consolas, "Courier New", monospace; background: #F1F5F9; }
    a { color: #0563C1; text-decoration: underline; }
    ul, ol { margin: 0 0 8pt; padding-left: 24pt; }
    table { border-collapse: collapse; margin: 0 0 8pt; width: 100%; }
    th, td { border: 1px solid #CBD5E1; padding: 3pt 5.4pt; text-align: left; vertical-align: top; }
    th { font-weight: 700; }
    hr { border: 0; border-bottom: 1px solid #111827; margin: 6pt 0 10pt; }
    figure.w-chart { margin: 0 0 8pt; padding: 8pt; border: 1px solid #E5E7EB; user-select: none; }
    figure.w-chart figcaption { font-weight: 700; margin-bottom: 6pt; }
    figure.w-chart svg { width: 100%; height: auto; display: block; }
    @media print { html { background: #fff; padding: 0; } body { padding: 0; max-width: none; box-shadow: none; } }`;

  /** @param {WordRun[]|undefined} runs */
  function inline(runs) {
    return (runs || []).map(r => {
      let h = esc(r.text).replace(/\n/g, "<br>").replace(/\t/g, "&emsp;");
      const look = [hex(r.color) ? `color:${hex(r.color)}` : "", hex(r.highlight) ? `background-color:${hex(r.highlight)}` : "", r.size ? `font-size:${Number(r.size)}pt` : "", r.font ? `font-family:'${String(r.font).replace(/['"\\;]/g, "")}'` : ""].filter(Boolean).join(";");
      if (look) h = `<span style="${esc(look)}">${h}</span>`;
      if (r.code) h = `<code>${h}</code>`;
      if (r.bold) h = `<strong>${h}</strong>`;
      if (r.italic) h = `<em>${h}</em>`;
      if (r.underline) h = `<u>${h}</u>`;
      if (r.strike) h = `<s>${h}</s>`;
      if (r.link && SAFE_LINK.test(r.link)) h = `<a href="${esc(r.link)}">${h}</a>`;
      return h;
    }).join("") || "<br>";
  }

  /** A native chart drawn from its part: its title and its first series as bars. @param {string} part */
  function chart(part) {
    const doc = new DOMParser().parseFromString(part, "application/xml");
    const all = (/** @type {string} */ name) => [...doc.getElementsByTagName(name)];
    const title = all("a:t").map(t => t.textContent).join("") || "Chart";
    const ser = all("c:ser")[0];
    const values = (/** @type {string} */ tag) => ser ? [...ser.getElementsByTagName(tag)].flatMap(x => [...x.getElementsByTagName("c:v")].map(v => v.textContent || "")) : [];
    const labels = values("c:cat"), nums = values("c:val").map(Number).filter(n => Number.isFinite(n));
    const max = Math.max(1, ...nums), w = 400, h = 160, bw = nums.length ? w / nums.length : w;
    const bars = nums.map((n, i) => `<rect x="${i * bw + 6}" y="${h - (n / max) * (h - 20)}" width="${Math.max(2, bw - 12)}" height="${(n / max) * (h - 20)}" fill="#4F81BD"/><text x="${i * bw + bw / 2}" y="${h + 14}" font-size="11" text-anchor="middle">${esc(labels[i] || "")}</text>`).join("");
    return `<figcaption>${esc(title)}</figcaption><svg viewBox="0 0 ${w} ${h + 20}" role="img" aria-label="${esc(title)}">${bars}</svg>`;
  }

  /** The body's HTML. @param {Word} word */
  function html(word) {
    const out = [];
    let list = /** @type {Array<"ul"|"ol">} */ ([]);
    const closeTo = (/** @type {number} */ depth) => { while (list.length > depth) out.push(`</${list.pop()}>`); };
    (word.blocks || []).forEach((b, i) => {
      if (b.type !== "item") closeTo(0);
      switch (b.type) {
        case "heading": out.push(`<h${b.level}${styleAttr(blockStyle(b))}>${inline(b.runs)}</h${b.level}>`); break;
        case "para": out.push(`<p${hex(b.fill) ? ` class="w-fill" data-fill="${hex(b.fill)}"` : ""}${styleAttr(blockStyle(b))}>${inline(b.runs)}</p>`); break;
        case "image": {
          if (!SAFE_PICTURE.test(b.src || "")) break;
          const w = Number(b.width) > 0 ? `width:${Number(b.width)}in;` : "";
          out.push(`<figure class="w-image" contenteditable="false"${b.width ? ` data-width="${Number(b.width)}"` : ""}${styleAttr(b.align && ALIGNS.includes(b.align) ? `text-align:${b.align}` : "")}><img src="${esc(b.src)}" alt="${esc(b.caption || "")}" style="${w}"><figcaption contenteditable="true">${esc(b.caption || "")}</figcaption></figure>`);
          break;
        }
        case "quote": out.push(`<blockquote>${inline(b.runs)}</blockquote>`); break;
        case "code": out.push(`<pre>${esc((b.lines || []).join("\n"))}</pre>`); break;
        case "rule": out.push("<hr>"); break;
        case "chart": out.push(`<figure class="w-chart" contenteditable="false" data-chart="${i}">${chart(b.part || "")}</figure>`); break;
        case "table": {
          const head = hex(b.header), th = head ? styleAttr(`background:${head}${dark(head) ? ";color:#FFFFFF" : ""}`) : "";
          out.push(`<table${head ? ` data-header="${head}"` : ""}><tbody>${(b.rows || []).map((r, n) => `<tr>${r.map(c => n === 0 ? `<th${th}>${inline(c)}</th>` : `<td>${inline(c)}</td>`).join("")}</tr>`).join("")}</tbody></table>`);
          break;
        }
        case "item": {
          const depth = (b.level || 0) + 1, tag = b.ordered ? "ol" : "ul";
          closeTo(depth);
          if (list.length === depth && list[depth - 1] !== tag) closeTo(depth - 1);
          while (list.length < depth) { list.push(tag); out.push(`<${tag}>`); }
          out.push(`<li>${inline(b.runs)}</li>`);
          break;
        }
      }
    });
    closeTo(0);
    return out.join("") || "<p><br></p>";
  }

  /** The whole page for a frame. @param {Word} word @param {string} [title] */
  const page = (word, title = "") => `<!doctype html><html><head><meta charset="utf-8"><title>${esc(title)}</title><style>${STYLE}</style></head><body>${html(word)}</body></html>`;

  /**
   * The runs of an element's words, with how each looks.
   * @param {Node} node @param {Omit<WordRun, "text">} look @param {WordRun[]} out
   */
  function runsOf(node, look = {}, out = []) {
    if (node.nodeType === 3) {
      const text = (node.textContent || "").replace(/ /g, " ").replace(/ /g, "\t");
      if (text) out.push({ ...look, text });
      return out;
    }
    if (node.nodeType !== 1) return out;
    const el = /** @type {HTMLElement} */ (node);
    const tag = el.tagName.toLowerCase();
    if (tag === "br") { out.push({ ...look, text: "\n" }); return out; }
    if (["ul", "ol", "script", "style"].includes(tag)) return out;
    const st = el.getAttribute("style") || "";
    const next = { ...look };
    // A word's own colour, shading, size and face: set on the words, not on the paragraph or cell around them.
    if (/^(span|font|b|strong|i|em|u|s|strike|del|a|code|mark|sub|sup)$/.test(tag)) {
      const color = hex(el.style.color) || (tag === "font" ? hex(el.getAttribute("color")) : undefined);
      if (color) next.color = color;
      const back = hex(el.style.backgroundColor) || (tag === "mark" ? "#FFFF00" : undefined);
      if (back && tag !== "code") next.highlight = back;
      const size = el.style.fontSize;
      const pt = /pt$/.test(size) ? parseFloat(size) : /px$/.test(size) ? parseFloat(size) * 0.75 : NaN;
      if (Number.isFinite(pt) && pt >= 4 && pt <= 96) next.size = Math.round(pt * 2) / 2;
      const face = (el.style.fontFamily || (tag === "font" ? el.getAttribute("face") || "" : "")).split(",")[0].replace(/["']/g, "").trim();
      if (face) next.font = face;
    }
    if (["b", "strong"].includes(tag) || /font-weight\s*:\s*(bold|[6-9]00)/i.test(st)) next.bold = true;
    if (["i", "em"].includes(tag) || /font-style\s*:\s*italic/i.test(st)) next.italic = true;
    if (tag === "u" || /text-decoration[^;]*underline/i.test(st)) next.underline = true;
    if (["s", "strike", "del"].includes(tag) || /text-decoration[^;]*line-through/i.test(st)) next.strike = true;
    if (tag === "code") next.code = true;
    if (tag === "a" && SAFE_LINK.test(el.getAttribute("href") || "")) next.link = el.getAttribute("href") || undefined;
    el.childNodes.forEach(c => runsOf(c, next, out));
    return out;
  }

  /** Runs that look the same, side by side, as one; no empty ones. @param {WordRun[]} runs */
  function joined(runs) {
    /** @type {WordRun[]} */
    const out = [];
    const key = (/** @type {WordRun} */ r) => JSON.stringify({ ...r, text: "" });
    for (const r of runs) {
      if (!r.text) continue;
      const clean = /** @type {WordRun} */ (Object.fromEntries(Object.entries(r).filter(([, v]) => v !== false && v !== undefined)));
      const last = out[out.length - 1];
      if (last && key(last) === key(clean)) last.text += clean.text; else out.push(clean);
    }
    // A line break that ends a paragraph is the paragraph's end.
    const last = out[out.length - 1];
    if (last && last.text.endsWith("\n")) { last.text = last.text.replace(/\n+$/, ""); if (!last.text) out.pop(); }
    return out;
  }

  const BLOCK = /^(p|div|h[1-6]|blockquote|pre|ul|ol|table|hr|figure|section|article)$/;

  /**
   * The edited page back as the document's parts; a chart comes back as it
   * was in `before`, untouched.
   * @param {HTMLElement} body @param {Word} before
   * @returns {Word}
   */
  function read(body, before) {
    /** @type {WordBlock[]} */
    const blocks = [];
    /** @type {WordRun[]} */
    let loose = [];
    const flush = () => { const runs = joined(loose); loose = []; if (runs.length) blocks.push({ type: "para", runs }); };
    const para = (/** @type {string} */ type, /** @type {Node} */ el, /** @type {object} */ extra = {}) => { const runs = joined(runsOf(el)); if (runs.length) blocks.push({ type, ...extra, runs }); };
    /** A paragraph's own placing and shading. @param {HTMLElement} el */
    const placing = (el, shaded = false) => {
      /** @type {{ align?: WordAlign, fill?: string }} */
      const out = {};
      const a = el.style.textAlign === "start" ? "left" : el.style.textAlign === "end" ? "right" : el.style.textAlign || el.getAttribute("align") || "";
      if (ALIGNS.includes(a)) out.align = /** @type {WordAlign} */ (a);
      const fill = shaded ? hex(el.dataset.fill) || hex(el.style.backgroundColor) : undefined;
      if (fill) out.fill = fill;
      return out;
    };
    /** @param {HTMLElement} list @param {number} level */
    const items = (list, level) => {
      for (const li of list.children) {
        // A list inside a list, as the page draws one level deeper and the browser indents.
        if (/^(ul|ol)$/i.test(li.tagName)) { items(/** @type {HTMLElement} */ (li), level + 1); continue; }
        if (li.tagName.toLowerCase() !== "li") continue;
        const runs = joined(runsOf(li));
        if (runs.length) blocks.push({ type: "item", ordered: list.tagName.toLowerCase() === "ol", level: Math.min(level, 8), runs });
        for (const sub of li.children) if (/^(ul|ol)$/i.test(sub.tagName)) items(/** @type {HTMLElement} */ (sub), level + 1);
      }
    };
    /** @param {Node} node */
    const walk = node => {
      if (node.nodeType !== 1) { runsOf(node, {}, loose); return; }
      const el = /** @type {HTMLElement} */ (node);
      const tag = el.tagName.toLowerCase();
      if (!BLOCK.test(tag)) { runsOf(el, {}, loose); return; }
      flush();
      if (/^h[1-6]$/.test(tag)) para("heading", el, { level: Number(tag[1]), ...placing(el) });
      else if (tag === "blockquote") para("quote", el);
      else if (tag === "pre") blocks.push({ type: "code", lines: (el.textContent || "").replace(/\n$/, "").split("\n") });
      else if (tag === "ul" || tag === "ol") items(el, 0);
      else if (tag === "hr") blocks.push({ type: "rule" });
      else if (tag === "figure" && el.classList.contains("w-image")) {
        const img = el.querySelector("img"), src = img?.getAttribute("src") || "";
        if (SAFE_PICTURE.test(src)) {
          /** @type {WordBlock} */
          const pic = { type: "image", src };
          const width = Number(el.dataset.width);
          if (width > 0) pic.width = width;
          const align = placing(el).align;
          if (align) pic.align = align;
          const caption = (el.querySelector("figcaption")?.textContent || "").trim();
          if (caption) pic.caption = caption;
          blocks.push(pic);
        }
      }
      else if (tag === "figure") { const was = before.blocks[Number(el.dataset.chart)]; if (was?.type === "chart") blocks.push(was); }
      else if (tag === "table") {
        const header = hex(el.dataset.header) || hex(/** @type {HTMLElement|null} */ (el.querySelector("th"))?.style.backgroundColor);
        const white = !!header && dark(header);
        const rows = [...el.querySelectorAll("tr")].map((tr, n) => [...tr.children].filter(c => /^t[hd]$/i.test(c.tagName)).map(c => joined(runsOf(c)).map(r => {
          const out = { ...r, text: r.text.replace(/\n/g, " ") };
          // White words are what a dark heading row gives them (`word::read`).
          if (n === 0 && white && out.color === "#FFFFFF") delete out.color;
          return out;
        })));
        if (rows.length) blocks.push(header ? { type: "table", rows, header } : { type: "table", rows });
      } else if ([...el.children].some(c => BLOCK.test(c.tagName.toLowerCase()))) el.childNodes.forEach(walk);
      else para("para", el, placing(el, true));
    };
    body.childNodes.forEach(walk);
    flush();
    return { blocks };
  }

  /** The document's words, for the clipboard. @param {Word} word */
  const plain = word => (word.blocks || []).map(b => b.type === "image" ? b.caption || "" : b.lines ? b.lines.join("\n") : b.rows ? b.rows.map(r => r.map(c => c.map(x => x.text).join("")).join("\t")).join("\n") : (b.runs || []).map(r => r.text).join("")).filter(Boolean).join("\n\n");

  /** What each block is called, for the person. */
  const NAMES = { heading: "heading", para: "paragraph", item: "list item", quote: "quote", code: "code block", table: "table" };
  /**
   * The element `at` is in, for Magnus to redo on its own: a list item, or
   * one block of the page (not a chart or a divider). `put` replaces it
   * with the blocks Magnus gave back.
   * @param {Document} doc @param {Node|null} at
   * @returns {{ el: HTMLElement, parts: Word, name: string, put: (w: Word) => HTMLElement[] }|null}
   */
  function element(doc, at) {
    let el = /** @type {HTMLElement|null} */ (at && at.nodeType !== 1 ? at.parentElement : /** @type {HTMLElement|null} */ (at));
    const li = el?.closest("li") || null;
    if (li) el = li;
    else while (el && el.parentElement && el.parentElement !== doc.body) el = el.parentElement;
    if (!el || el === doc.body || (!li && el.parentElement !== doc.body) || /^(hr|figure)$/i.test(el.tagName)) return null;
    const box = doc.createElement("div");
    if (li) { const list = doc.createElement(/** @type {HTMLElement} */ (li.parentElement).tagName); list.append(li.cloneNode(true)); box.append(list); }
    else box.append(el.cloneNode(true));
    const parts = read(box, { blocks: [] });
    if (!parts.blocks.length) return null;
    const target = el;
    return {
      el: target, parts, name: NAMES[/** @type {keyof typeof NAMES} */ (parts.blocks[0].type)] || "paragraph",
      put: w => {
        const t = doc.createElement("template");
        t.innerHTML = html(w);
        // A list item's place holds list items: the new blocks' items, or their words as one.
        const nodes = /** @type {HTMLElement[]} */ (li ? [...t.content.querySelectorAll(":scope > ul > li, :scope > ol > li")] : [...t.content.children]);
        if (li && !nodes.length) { const one = doc.createElement("li"); one.textContent = plain(w); nodes.push(one); }
        target.replaceWith(...nodes);
        return nodes;
      },
    };
  }

  return { page, html, read, plain, element, hex, SAFE_PICTURE, inline, runsOf, joined };
})();
if (typeof module !== "undefined") module.exports = WordDoc;
