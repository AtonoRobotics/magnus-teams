// A presentation in the app (decisions/2026-12-06-every-artifact-is-its-file.md):
// drawn from its file's slides as 16:9 slides, edited where they are shown,
// and read back into its slides to be saved as a new .pptx version. Each
// slide's layout follows from what it holds, as on the server: a table, a
// bulleted list, a quote, text, or only a title. The parts are the server's
// `ooxml::slides::Deck`.
"use strict";

/** @typedef {{ layout: string, title?: string, subtitle?: string, items?: string[], text?: string, columns?: string[], rows?: string[][] }} Slide */
/** @typedef {{ slides: Slide[] }} Deck */

const SlideDoc = (() => {
  const esc = (/** @type {string} */ s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c);

  const STYLE = `
    html { background: #e5e7eb; }
    body { margin: 0; padding: 16px; font-family: Calibri, Carlito, "Segoe UI", Arial, sans-serif; color: #1c1c1e; outline: none; }
    section.slide { container-type: inline-size; position: relative; box-sizing: border-box; width: 100%; max-width: 960px; aspect-ratio: 16 / 9; margin: 0 auto 16px; padding: 5% 6%; background: #fff; box-shadow: 0 1px 3px rgba(0,0,0,.15); overflow: hidden; }
    section.slide h1 { font-size: 5cqw; margin: 0 0 3cqw; font-weight: 700; }
    section.slide[data-layout="title"] { display: flex; flex-direction: column; justify-content: center; }
    section.slide[data-layout="title"] h1 { font-size: 6.4cqw; margin-bottom: 1.5cqw; }
    p.sub { font-size: 2.8cqw; color: #3f3f44; margin: 0; }
    ul, ol { font-size: 2.6cqw; margin: 0; padding-left: 4cqw; } li { margin: 0 0 1cqw; }
    div.text p { font-size: 2.6cqw; margin: 0 0 1cqw; }
    blockquote { font-size: 4cqw; font-style: italic; margin: 6cqw 0 2cqw; }
    table { border-collapse: collapse; font-size: 2.2cqw; width: 100%; }
    th, td { border: 1px solid #cbd5e1; padding: .6cqw 1cqw; text-align: left; } th { font-weight: 700; background: #f6f6f3; }
    .n { position: absolute; right: 2cqw; bottom: 1.4cqw; font-size: 1.6cqw; color: #9ca3af; user-select: none; }
    @media print { @page { size: landscape; margin: 0; } html, body { background: #fff; padding: 0; } section.slide { box-shadow: none; margin: 0; max-width: none; break-after: page; } .n { display: none; } }`;

  const lines = (/** @type {string[]|undefined} */ l) => (l || []).map(x => `<li>${esc(x)}</li>`).join("") || "<li><br></li>";

  /** One slide's inside, by its layout. @param {Slide} s */
  function inside(s) {
    const title = `<h1>${esc(s.title || "") || "<br>"}</h1>`;
    const sub = s.subtitle ? `<p class="sub">${esc(s.subtitle)}</p>` : "";
    switch (s.layout) {
      case "title": return `${title}<p class="sub">${esc(s.subtitle || "") || "<br>"}</p>`;
      case "bullets": return `${title}${sub}<ul>${lines(s.items)}</ul>`;
      case "quote": return `${s.title ? title : ""}<blockquote>${esc(s.text || "")}</blockquote>${sub}`;
      case "table": {
        const row = (/** @type {string[]} */ r, /** @type {string} */ t) => `<tr>${r.map(c => `<${t}>${esc(c)}</${t}>`).join("")}</tr>`;
        return `${title}${sub}<table><tbody>${row(s.columns || [], "th")}${(s.rows || []).map(r => row(r, "td")).join("")}</tbody></table>`;
      }
      default: return `${title}${sub}<div class="text">${(s.text || "").split("\n").map(l => `<p>${esc(l) || "<br>"}</p>`).join("")}</div>`;
    }
  }

  /** The body's HTML: each slide numbered. @param {Deck} d */
  const html = d => (d.slides?.length ? d.slides : [{ layout: "title" }]).map((s, i) => `<section class="slide" data-layout="${esc(s.layout || "text")}">${inside(s)}<span class="n" contenteditable="false">${i + 1}</span></section>`).join("");

  /** The whole page for a frame. @param {Deck} d @param {string} [title] */
  const page = (d, title = "") => `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>${esc(title)}</title><style>${STYLE}</style></head><body>${html(d)}</body></html>`;

  const tag = (/** @type {Element} */ el) => el.tagName.toLowerCase();
  const kids = (/** @type {Element|undefined} */ el, /** @type {string} */ name) => el ? [...el.children].filter(c => tag(c) === name) : [];
  const text = (/** @type {Element|undefined} */ el) => (el?.textContent || "").replace(/ /g, " ").trim();

  /**
   * One slide's section back as the slide; its layout follows from what it holds.
   * @param {Element} sec @returns {Slide}
   */
  function slideOf(sec) {
    const all = [...sec.children];
    const title = text(all.find(c => tag(c) === "h1"));
    const sub = all.find(c => tag(c) === "p" && c.getAttribute("class") === "sub");
    const items = all.filter(c => /^(ul|ol)$/.test(tag(c))).flatMap(l => kids(l, "li").map(text)).filter(Boolean);
    const quote = text(all.find(c => tag(c) === "blockquote"));
    const words = all.filter(c => tag(c) === "div" || (tag(c) === "p" && c !== sub)).flatMap(c => tag(c) === "div" ? (kids(c, "p").length ? kids(c, "p").map(text) : [text(c)]) : [text(c)]);
    const table = all.find(c => tag(c) === "table");
    const rows = table ? kids(kids(table, "tbody")[0] || table, "tr").map(tr => [...tr.children].map(text)) : [];
    /** @type {Slide} */
    const s = { layout: "title" };
    if (title) s.title = title;
    if (text(sub)) s.subtitle = text(sub);
    if (items.length) s.items = items;
    const body = quote || words.join("\n").replace(/^\n+|\n+$/g, "");
    if (body) s.text = body;
    if (rows.length) { s.columns = rows[0]; if (rows.length > 1) s.rows = rows.slice(1); }
    s.layout = rows.length ? "table" : items.length ? "bullets" : quote ? "quote" : body ? "text" : "title";
    return s;
  }

  /** The edited page back as the presentation's slides. @param {HTMLElement} body @returns {Deck} */
  const read = body => ({ slides: kids(body, "section").map(slideOf) });

  /** Its words, slide by slide. @param {Deck} d */
  const plain = d => (d.slides || []).map(s => [s.title, s.subtitle, ...(s.items || []).map(i => `• ${i}`), s.text, ...[s.columns || [], ...(s.rows || [])].filter(r => r.length).map(r => r.join("\t"))].filter(Boolean).join("\n")).join("\n\n");

  /** The bar's tools: [key, label, full name]. */
  const tools = [["slide", "+ Slide", "Add a slide after this one"], ["delslide", "− Slide", "Delete this slide"], ["ul", "•", "Bulleted list"], ["undo", "↶", "Undo (Ctrl+Z)"], ["redo", "↷", "Redo (Ctrl+Y)"]];

  /** Slide numbers, after slides change. @param {Document} doc */
  const renumber = doc => doc.body.querySelectorAll("section.slide .n").forEach((n, i) => { n.textContent = String(i + 1); });

  /**
   * A bar tool acting on the slide the caret is in.
   * @param {Document} doc @param {string} key @returns {boolean} whether it was one of these
   */
  function act(doc, key) {
    if (key !== "slide" && key !== "delslide") return false;
    let at = /** @type {Node|null} */ (doc.getSelection()?.anchorNode || null);
    while (at && !(at.nodeType === 1 && tag(/** @type {Element} */ (at)) === "section")) at = at.parentNode;
    const sec = /** @type {HTMLElement|null} */ (at) || /** @type {HTMLElement|null} */ (doc.body.querySelector("section.slide:last-of-type"));
    if (key === "slide") {
      const next = doc.createElement("section");
      next.className = "slide"; next.dataset.layout = "bullets";
      next.innerHTML = inside({ layout: "bullets", title: "" }) + '<span class="n" contenteditable="false"></span>';
      if (sec) sec.after(next); else doc.body.append(next);
      const h = next.querySelector("h1"); const sel = doc.getSelection();
      if (h && sel) { sel.removeAllRanges(); const r = doc.createRange(); r.selectNodeContents(h); r.collapse(true); sel.addRange(r); }
    } else if (sec && doc.body.querySelectorAll("section.slide").length > 1) sec.remove();
    renumber(doc);
    return true;
  }

  /**
   * The slide `at` is in, for Magnus to redo on its own; `put` replaces it
   * with the slide Magnus gave back.
   * @param {Document} doc @param {Node|null} at
   * @returns {{ el: HTMLElement, parts: Deck, name: string, put: (d: Deck) => HTMLElement[] }|null}
   */
  function element(doc, at) {
    const sec = /** @type {HTMLElement|null} */ ((at && at.nodeType !== 1 ? at.parentElement : /** @type {HTMLElement|null} */ (at))?.closest("section.slide") || null);
    if (!sec) return null;
    return {
      el: sec, parts: { slides: [slideOf(sec)] }, name: "slide",
      put: d => {
        const t = doc.createElement("template");
        t.innerHTML = html({ slides: (d.slides || []).slice(0, 1) });
        const nodes = /** @type {HTMLElement[]} */ ([...t.content.children]);
        sec.replaceWith(...nodes);
        renumber(doc);
        return nodes;
      },
    };
  }

  return { page, html, read, plain, tools, act, element };
})();
if (typeof module !== "undefined") module.exports = SlideDoc;
