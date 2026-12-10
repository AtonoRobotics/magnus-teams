// A Word document in the app (decisions/2026-12-06-a-document-is-its-file.md):
// drawn from its parts as a page that looks as Word prints it, edited where
// it is shown, and read back into its parts to be saved as a new .docx
// version. The parts are the server's `ooxml::word::Word`.
"use strict";

/** @typedef {{ text: string, bold?: boolean, italic?: boolean, underline?: boolean, strike?: boolean, code?: boolean, link?: string }} WordRun */
/** @typedef {{ type: string, level?: number, ordered?: boolean, runs?: WordRun[], lines?: string[], rows?: WordRun[][][], part?: string }} WordBlock */
/** @typedef {{ blocks: WordBlock[] }} Word */

const WordDoc = (() => {
  const esc = (/** @type {string} */ s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c);
  const SAFE_LINK = /^(https?:\/\/|mailto:)/i;

  /** The page's look: Word's default styles as the server writes them (`docx::styles`). */
  const STYLE = `
    html { background: #e5e7eb; }
    body { margin: 0 auto; max-width: 8.5in; min-height: 100vh; box-sizing: border-box; padding: 0.75in 0.8in; background: #fff; color: #111827; font: 11pt/1.15 Calibri, Carlito, "Segoe UI", Arial, sans-serif; outline: none; }
    p, li { margin: 0 0 8pt; }
    h1, h2, h3, h4, h5, h6 { color: #1F2937; font-weight: 700; margin: 12pt 0 4pt; }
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
    @media print { html { background: #fff; } body { padding: 0; max-width: none; } }`;

  /** @param {WordRun[]|undefined} runs */
  function inline(runs) {
    return (runs || []).map(r => {
      let h = esc(r.text).replace(/\n/g, "<br>").replace(/\t/g, "&emsp;");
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
        case "heading": {
          const lv = Math.min(6, Math.max(1, Math.floor(Number(b.level)) || 1));
          out.push(`<h${lv}>${inline(b.runs)}</h${lv}>`);
          break;
        }
        case "para": out.push(`<p>${inline(b.runs)}</p>`); break;
        case "quote": out.push(`<blockquote>${inline(b.runs)}</blockquote>`); break;
        case "code": out.push(`<pre>${esc((b.lines || []).join("\n"))}</pre>`); break;
        case "rule": out.push("<hr>"); break;
        case "chart": out.push(`<figure class="w-chart" contenteditable="false" data-chart="${i}">${chart(b.part || "")}</figure>`); break;
        case "table": out.push(`<table><tbody>${(b.rows || []).map((r, n) => `<tr>${r.map(c => n === 0 ? `<th>${inline(c)}</th>` : `<td>${inline(c)}</td>`).join("")}</tr>`).join("")}</tbody></table>`); break;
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
  const page = (word, title = "") => `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>${esc(title)}</title><style>${STYLE}</style></head><body>${html(word)}</body></html>`;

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
      if (/^h[1-6]$/.test(tag)) para("heading", el, { level: Number(tag[1]) });
      else if (tag === "blockquote") para("quote", el);
      else if (tag === "pre") blocks.push({ type: "code", lines: (el.textContent || "").replace(/\n$/, "").split("\n") });
      else if (tag === "ul" || tag === "ol") items(el, 0);
      else if (tag === "hr") blocks.push({ type: "rule" });
      else if (tag === "figure") { const was = before.blocks[Number(el.dataset.chart)]; if (was?.type === "chart") blocks.push(was); }
      else if (tag === "table") {
        const rows = [...el.querySelectorAll("tr")].map(tr => [...tr.children].filter(c => /^t[hd]$/i.test(c.tagName)).map(c => joined(runsOf(c)).map(r => ({ ...r, text: r.text.replace(/\n/g, " ") }))));
        if (rows.length) blocks.push({ type: "table", rows });
      } else if ([...el.children].some(c => BLOCK.test(c.tagName.toLowerCase()))) el.childNodes.forEach(walk);
      else para("para", el);
    };
    body.childNodes.forEach(walk);
    flush();
    return { blocks };
  }

  /** The document's words, for the clipboard. @param {Word} word */
  const plain = word => (word.blocks || []).map(b => b.lines ? b.lines.join("\n") : b.rows ? b.rows.map(r => r.map(c => c.map(x => x.text).join("")).join("\t")).join("\n") : (b.runs || []).map(r => r.text).join("")).filter(Boolean).join("\n\n");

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

  return { page, html, read, plain, element };
})();
if (typeof module !== "undefined") module.exports = WordDoc;
