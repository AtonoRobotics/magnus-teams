// A Word document in the app (decisions/2026-12-06-a-document-is-its-file.md):
// drawn from its parts as a page that looks as Word prints it, in its design
// (decisions/2026-12-11-designed-documents.md: the server works the design
// out, `word_theme::Look`, and sends it as `look`), edited where it is shown,
// and read back into its parts to be saved as a new .docx version. The parts
// are the server's `ooxml::word::Word`.
"use strict";

/** @typedef {{ text: string, bold?: boolean, italic?: boolean, underline?: boolean, strike?: boolean, code?: boolean, link?: string, color?: string, highlight?: string, size?: number, font?: string }} WordRun */
/** @typedef {"left"|"center"|"right"|"justify"} WordAlign */
/** @typedef {{ type: string, level?: number, ordered?: boolean, runs?: WordRun[], lines?: string[], rows?: WordRun[][][], part?: string, align?: WordAlign, fill?: string, header?: string, style?: "striped"|"grid"|"plain", src?: string, width?: number, caption?: string, title?: string, subtitle?: string, meta?: string, cover?: boolean, tone?: string, stats?: { value: string, label: string }[] }} WordBlock */
/** @typedef {{ design?: string, accent?: string, heading_font?: string, body_font?: string, page?: string, landscape?: boolean, header?: string, footer?: string, numbers?: boolean }} WordTheme */
/** @typedef {{ size_pt: number, colour: string, rule: boolean, band: boolean, before_pt: number, after_pt: number }} HeadingLook */
/** @typedef {{ design: string, accent: string, band: string, card: string, heading_font: string, body_font: string, text: string, muted: string, line: string, body_pt: number, title_pt: number, headings: HeadingLook[], page_twips: [number, number], tones: { tone: string, edge: string, ground: string }[] }} WordLook */
/** @typedef {{ blocks: WordBlock[], theme?: WordTheme }} Word */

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

  /** The look of a document whose design is not known yet: Modern's (`word_theme::Theme::look`). */
  const MODERN = /** @type {WordLook} */ ({
    design: "modern", accent: "1F4E79", band: "EEF2F7", card: "E9EDF2", heading_font: "Calibri", body_font: "Calibri", text: "1F2937", muted: "6B7280", line: "D1D5DB", body_pt: 11, title_pt: 30,
    headings: [[20, "1F4E79", true, false, 24, 8], [15, "1F4E79", false, false, 18, 6], [12.5, "111827", false, false, 14, 4], [11, "1F4E79", false, false, 12, 4], [11, "111827", false, false, 10, 2], [11, "6B7280", false, false, 10, 2]]
      .map(([size_pt, colour, rule, band, before_pt, after_pt]) => /** @type {HeadingLook} */ ({ size_pt: Number(size_pt), colour: String(colour), rule: !!rule, band: !!band, before_pt: Number(before_pt), after_pt: Number(after_pt) })),
    page_twips: [12240, 15840],
    tones: [["info", "1F4E79", "EEF2F7"], ["success", "15803D", "ECFDF3"], ["warning", "B45309", "FFF8E6"], ["danger", "B91C1C", "FEF2F2"], ["note", "4B5563", "F3F4F6"]].map(([tone, edge, ground]) => ({ tone, edge, ground })),
  });
  /** Twips in an inch. */
  const TWIPS_PER_INCH = 1440;
  /** A typeface name as a page's style may hold it. @param {string} f */
  const face = f => `"${String(f || "").replace(/[^\w \-]/g, "")}"`;
  /** A look's colour as a page's: RRGGBB to #RRGGBB, or the fallback. @param {string} c @param {string} or */
  const col = (c, or) => /^[0-9a-f]{6}$/i.test(String(c || "")) ? `#${c}` : or;

  /** The page's look, from the document's design: Word's styles as the server writes them (`docx_style::styles`). @param {WordLook} [look] */
  function styleOf(look = MODERN) {
    const L = { ...MODERN, ...look };
    const accent = col(L.accent, "#1F4E79"), text = col(L.text, "#1F2937"), muted = col(L.muted, "#6B7280"), line = col(L.line, "#D1D5DB");
    const hf = `${face(L.heading_font)}, Carlito, "Segoe UI", Arial, sans-serif`, bf = `${face(L.body_font)}, Carlito, "Segoe UI", Arial, sans-serif`;
    const width = (Number(L.page_twips?.[0]) || 12240) / TWIPS_PER_INCH;
    const heads = (L.headings || MODERN.headings).map((h, i) => {
      const band = h.band ? `background:${accent};padding:5pt 9pt;` : "";
      const rule = h.rule && !h.band ? `border-bottom:1pt solid ${accent};padding-bottom:4pt;` : "";
      return `h${i + 1} { font-size:${Number(h.size_pt)}pt; color:${col(h.colour, text)}; margin:${Number(h.before_pt)}pt 0 ${Number(h.after_pt)}pt; ${band}${rule} }`;
    }).join("\n");
    const tones = (L.tones || MODERN.tones).map(t => `.w-callout[data-tone="${String(t.tone).replace(/\W/g, "")}"] { border-left-color:${col(t.edge, accent)}; background:${col(t.ground, "#F3F4F6")}; } .w-callout[data-tone="${String(t.tone).replace(/\W/g, "")}"] .w-ct { color:${col(t.edge, accent)}; }`).join("\n");
    const boldTitle = !!L.headings?.[0]?.band;
    return `
    html { background: #e5e7eb; padding: 16px 0; }
    body { margin: 0 auto; max-width: ${width}in; min-height: calc(100vh - 32px); box-sizing: border-box; padding: clamp(24px, 7vw, 1in); background: #fff; color: ${text}; font: ${Number(L.body_pt) || 11}pt/1.45 ${bf}; outline: none; box-shadow: 0 1px 3px rgba(0,0,0,.12), 0 4px 16px rgba(0,0,0,.06); }
    p, li { margin: 0 0 8pt; }
    p.w-fill { padding: 6pt 8pt; border-radius: 2px; }
    h1, h2, h3, h4, h5, h6 { font-family: ${hf}; font-weight: 700; line-height: 1.2; }
    ${heads}
    body > :first-child { margin-top: 0; }
    .w-title { margin: 0 0 20pt; }
    .w-title .w-t { font: 700 ${Number(L.title_pt) || 30}pt/1.1 ${hf}; color: ${boldTitle ? "#fff" : "#111827"}; margin: 0 0 6pt; ${boldTitle ? `background:${accent};padding:14pt 16pt;` : ""} }
    .w-title .w-sub { font: 14pt/1.3 ${hf}; color: #4B5563; margin: 0 0 6pt; }
    .w-title .w-meta { font-size: 9pt; color: ${muted}; text-transform: uppercase; letter-spacing: .06em; margin: 0; }
    .w-title::after { content: ""; display: block; width: 75%; height: 3pt; background: ${accent}; margin-top: 12pt; }
    .w-title[data-cover] { padding-top: 1.5in; min-height: 6in; }
    .w-callout { margin: 0 0 12pt; padding: 8pt 12pt; border-left: 3pt solid ${accent}; border-radius: 2px; }
    .w-callout p { margin: 0; } .w-callout .w-ct { font-family: ${hf}; font-weight: 700; margin-bottom: 2pt; }
    ${tones}
    .w-stats { display: flex; gap: 6pt; margin: 0 0 14pt; }
    .w-stat { flex: 1; min-width: 0; background: ${col(L.card, "#E9EDF2")}; padding: 12pt 6pt; text-align: center; }
    .w-stat .w-sv { display: block; font: 700 24pt/1.1 ${hf}; color: ${accent}; }
    .w-stat .w-sl { display: block; font-size: 8.5pt; color: ${muted}; text-transform: uppercase; letter-spacing: .05em; margin-top: 2pt; }
    .w-toc { margin: 0 0 16pt; user-select: none; } .w-toc .w-toch { font: 700 14pt ${hf}; color: ${accent}; margin: 0 0 6pt; }
    .w-toc ol { list-style: none; margin: 0; padding: 0; } .w-toc li { margin: 0 0 3pt; } .w-toc li[data-l="1"] { font-weight: 700; } .w-toc li[data-l="2"] { padding-left: 12pt; } .w-toc li[data-l="3"] { padding-left: 24pt; color: ${muted}; }
    .w-break { margin: 18pt 0; border-top: 1px dashed #9CA3AF; text-align: center; height: 0; user-select: none; }
    .w-break::after { content: "Page break"; position: relative; top: -0.75em; padding: 0 8px; background: #fff; color: #9CA3AF; font-size: 8pt; text-transform: uppercase; letter-spacing: .06em; }
    figure.w-image { margin: 0 0 8pt; user-select: none; }
    figure.w-image img { max-width: 100%; height: auto; display: inline-block; }
    figure.w-image figcaption { font-style: italic; font-size: 9pt; color: ${muted}; margin-top: 4pt; user-select: text; }
    blockquote { margin: 6pt 24pt 12pt; padding-left: 12pt; border-left: 3pt solid ${accent}; color: #374151; font: italic ${(Number(L.body_pt) || 11) + 1}pt/1.45 ${hf}; }
    pre { margin: 0 0 8pt; padding: 6pt 8pt; background: #F3F4F6; font: 9.5pt/1.3 Consolas, "Courier New", monospace; white-space: pre-wrap; }
    code { font-family: Consolas, "Courier New", monospace; background: #F3F4F6; }
    a { color: ${accent}; text-decoration: underline; }
    ul, ol { margin: 0 0 8pt; padding-left: 24pt; }
    table { border-collapse: collapse; margin: 0 0 12pt; width: 100%; border-bottom: 1.5pt solid ${accent}; }
    th, td { border: 0; border-bottom: 1px solid ${line}; padding: 4pt 6pt; text-align: left; vertical-align: middle; }
    th { font-weight: 700; background: ${accent}; color: #fff; }
    table:not([data-style]) tr:nth-child(odd):not(:first-child) td { background: ${col(L.band, "#EEF2F7")}; }
    table[data-style="grid"] th, table[data-style="grid"] td { border: 1px solid ${line}; }
    table[data-style="plain"] { border-bottom: 0; } table[data-style="plain"] th { background: none; color: inherit; border-bottom: 1.5pt solid ${line}; }
    td.n, th.n { text-align: right; font-variant-numeric: tabular-nums; }
    hr { border: 0; border-bottom: 1px solid ${line}; margin: 6pt 0 10pt; }
    figure.w-chart { margin: 0 0 8pt; padding: 8pt; border: 1px solid #E5E7EB; user-select: none; }
    figure.w-chart figcaption { font-weight: 700; margin-bottom: 6pt; }
    figure.w-chart svg { width: 100%; height: auto; display: block; }
    @media print { html { background: #fff; padding: 0; } body { padding: 0; max-width: none; box-shadow: none; } .w-break { border: 0; break-after: page; } .w-break::after { content: none; } .w-title[data-cover] { break-after: page; } }`;
  }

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

  /** Whether a cell's words are a figure, set right: 1,200, $4.50, 12%, (300) (`docx::figure`). @param {string} t */
  const figure = t => { const x = t.trim().replace(/^[$€£+\-(]+/, "").replace(/[)%]+$/, "").replace(/,/g, ""); return x !== "" && Number.isFinite(Number(x)); };
  const words = (/** @type {WordRun[]|undefined} */ runs) => (runs || []).map(r => r.text).join("");

  /** The body's HTML. @param {Word} word */
  function html(word) {
    const out = [];
    const heads = (word.blocks || []).filter(b => b.type === "heading" && Number(b.level) <= 3);
    let list = /** @type {Array<"ul"|"ol">} */ ([]);
    const closeTo = (/** @type {number} */ depth) => { while (list.length > depth) out.push(`</${list.pop()}>`); };
    (word.blocks || []).forEach((b, i) => {
      if (b.type !== "item") closeTo(0);
      switch (b.type) {
        case "heading": {
          const lv = Math.min(6, Math.max(1, Math.floor(Number(b.level)) || 1));
          out.push(`<h${lv}${styleAttr(blockStyle(b))}>${inline(b.runs)}</h${lv}>`);
          break;
        }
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
          const head = hex(b.header), th = head ? styleAttr(`background:${head};color:${dark(head) ? "#FFFFFF" : "#111827"}`) : "";
          const style = b.style === "grid" || b.style === "plain" ? ` data-style="${b.style}"` : "";
          // A heading over a column of figures is set right with them (`word::set_right`).
          const rows = b.rows || [], cols = Math.max(0, ...rows.map(r => r.length));
          const numeric = [...Array(cols).keys()].map(c => { const below = rows.slice(1).map(r => words(r[c]).trim()).filter(Boolean); return below.length > 0 && below.every(figure); });
          out.push(`<table${head ? ` data-header="${head}"` : ""}${style}><tbody>${rows.map((r, n) => `<tr>${r.map((c, i) => n === 0 ? `<th${numeric[i] ? ' class="n"' : ""}${th}>${inline(c)}</th>` : `<td${figure(words(c)) ? ' class="n"' : ""}>${inline(c)}</td>`).join("")}</tr>`).join("")}</tbody></table>`);
          break;
        }
        case "title":
          out.push(`<header class="w-title"${b.cover ? " data-cover" : ""}><p class="w-t">${esc(b.title || "")}</p>${b.subtitle ? `<p class="w-sub">${esc(b.subtitle)}</p>` : ""}${b.meta ? `<p class="w-meta">${esc(b.meta)}</p>` : ""}</header>`);
          if (b.cover) out.push('<div class="w-break" contenteditable="false" data-cover></div>');
          break;
        case "callout": {
          const tone = ["info", "success", "warning", "danger", "note"].includes(String(b.tone)) ? String(b.tone) : "info";
          out.push(`<aside class="w-callout" data-tone="${tone}">${b.title ? `<p class="w-ct">${esc(b.title)}</p>` : ""}<p>${inline(b.runs)}</p></aside>`);
          break;
        }
        case "stats":
          out.push(`<div class="w-stats">${(b.stats || []).map(x => `<div class="w-stat"><span class="w-sv">${esc(x.value)}</span><span class="w-sl">${esc(x.label)}</span></div>`).join("")}</div>`);
          break;
        case "toc":
          out.push(`<nav class="w-toc" contenteditable="false"><p class="w-toch">Contents</p><ol>${heads.map(h => `<li data-l="${Number(h.level)}">${esc(words(h.runs))}</li>`).join("")}</ol></nav>`);
          break;
        case "page_break": out.push('<div class="w-break" contenteditable="false"></div>'); break;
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

  /**
   * The whole page for a frame, in the document's design; its design as set
   * is kept on the page, to be read back with it.
   * @param {Word} word @param {string} [title] @param {WordLook} [look]
   */
  const page = (word, title = "", look) => `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>${esc(title)}</title><style id="w-look">${styleOf(look)}</style></head><body${word.theme ? ` data-theme="${esc(JSON.stringify(word.theme))}"` : ""}>${html(word)}</body></html>`;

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

  const BLOCK = /^(p|div|h[1-6]|blockquote|pre|ul|ol|table|hr|figure|section|article|header|aside|nav)$/;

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
      const text = (/** @type {string} */ sel) => (el.querySelector(sel)?.textContent || "").replace(/\s+/g, " ").trim();
      if (tag === "header" && el.classList.contains("w-title")) {
        /** @type {WordBlock} */
        const t = { type: "title", title: text(".w-t") || (el.textContent || "").trim() };
        if (text(".w-sub")) t.subtitle = text(".w-sub");
        if (text(".w-meta")) t.meta = text(".w-meta");
        if (el.hasAttribute("data-cover")) t.cover = true;
        if (t.title) blocks.push(t);
      }
      else if (tag === "div" && el.classList.contains("w-break")) { if (!el.hasAttribute("data-cover")) blocks.push({ type: "page_break" }); }
      else if (tag === "nav" && el.classList.contains("w-toc")) blocks.push({ type: "toc" });
      else if (tag === "aside" && el.classList.contains("w-callout")) {
        const head = el.querySelector(".w-ct");
        const box = /** @type {HTMLElement} */ (el.cloneNode(true));
        box.querySelector(".w-ct")?.remove();
        /** @type {WordBlock} */
        const c = { type: "callout", tone: el.dataset.tone || "info" };
        if (head?.textContent?.trim()) c.title = head.textContent.trim();
        c.runs = joined(runsOf(box));
        blocks.push(c);
      }
      else if (tag === "div" && el.classList.contains("w-stats")) {
        const stats = [...el.querySelectorAll(".w-stat")].map(x => ({ value: (x.querySelector(".w-sv")?.textContent || "").trim(), label: (x.querySelector(".w-sl")?.textContent || "").trim() })).filter(x => x.value || x.label);
        if (stats.length) blocks.push({ type: "stats", stats });
      }
      else if (/^h[1-6]$/.test(tag)) para("heading", el, { level: Number(tag[1]), ...placing(el) });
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
        /** @type {WordBlock} */
        const t = { type: "table", rows };
        if (header) t.header = header;
        if (el.dataset.style === "grid" || el.dataset.style === "plain") t.style = el.dataset.style;
        if (rows.length) blocks.push(t);
      } else if ([...el.children].some(c => BLOCK.test(c.tagName.toLowerCase()))) el.childNodes.forEach(walk);
      else para("para", el, placing(el, true));
    };
    body.childNodes.forEach(walk);
    flush();
    // The design the page was drawn in, as it was set; a box being redone has none.
    let theme = before?.theme;
    try { if (body.dataset?.theme) theme = JSON.parse(body.dataset.theme); } catch { /* the page's own design stays */ }
    return theme ? { blocks, theme } : { blocks };
  }

  /** The document's words, for the clipboard. @param {Word} word */
  const plain = word => (word.blocks || []).map(b => b.type === "image" ? b.caption || ""
    : b.type === "title" ? [b.title, b.subtitle, b.meta].filter(Boolean).join("\n")
    : b.type === "stats" ? (b.stats || []).map(x => `${x.value} ${x.label}`).join("\t")
    : b.type === "callout" ? [b.title, words(b.runs)].filter(Boolean).join("\n")
    : b.lines ? b.lines.join("\n") : b.rows ? b.rows.map(r => r.map(c => c.map(x => x.text).join("")).join("\t")).join("\n") : words(b.runs)).filter(Boolean).join("\n\n");

  /** What each block is called, for the person. */
  const NAMES = { heading: "heading", para: "paragraph", item: "list item", quote: "quote", code: "code block", table: "table", title: "title", callout: "callout", stats: "figures" };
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
    if (!el || el === doc.body || (!li && el.parentElement !== doc.body) || /^(hr|figure|nav)$/i.test(el.tagName) || el.classList.contains("w-break")) return null;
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

  /** What the + menu inserts at the caret. */
  const INSERTS = {
    callout: '<aside class="w-callout" data-tone="info"><p class="w-ct">Note</p><p>Write here.</p></aside><p><br></p>',
    stats: '<div class="w-stats"><div class="w-stat"><span class="w-sv">0</span><span class="w-sl">Figure</span></div><div class="w-stat"><span class="w-sv">0</span><span class="w-sl">Figure</span></div><div class="w-stat"><span class="w-sv">0</span><span class="w-sl">Figure</span></div></div><p><br></p>',
    pagebreak: '<div class="w-break" contenteditable="false"></div><p><br></p>',
    toc: '<nav class="w-toc" contenteditable="false"><p class="w-toch">Contents</p><ol></ol></nav><p><br></p>',
  };

  /**
   * A tool of the document's own: its design or accent (drawn again in the
   * design the server works out), or a callout, figures, contents or a page
   * break put in at the caret. Says whether it was one of these.
   * @param {Document} doc @param {string} key @param {string} [value]
   */
  function act(doc, key, value) {
    if (key === "design" || key === "accent") {
      /** @type {WordTheme} */
      let theme = {};
      try { theme = JSON.parse(doc.body.dataset.theme || "{}"); } catch { theme = {}; }
      if (key === "design") theme.design = value; else theme.accent = hex(value);
      doc.body.dataset.theme = JSON.stringify(theme);
      Server.artifacts.look(theme, doc.title).then(r => {
        const sheet = doc.getElementById("w-look");
        if (sheet) sheet.textContent = styleOf(/** @type {WordLook} */ (r.look));
      }).catch(e => toast(`The design could not be drawn: ${e.message}`));
      doc.body.dispatchEvent(new Event("input", { bubbles: true }));
      return true;
    }
    const insert = INSERTS[/** @type {keyof typeof INSERTS} */ (key)];
    if (!insert) return false;
    doc.execCommand("insertHTML", false, insert);
    if (key === "toc") drawContents(doc);
    doc.body.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  }

  /** The contents listed again from the headings as they stand. @param {Document} doc */
  function drawContents(doc) {
    const list = [...doc.body.querySelectorAll(":scope > h1, :scope > h2, :scope > h3")].map(h => `<li data-l="${h.tagName[1]}">${esc(h.textContent || "")}</li>`).join("");
    doc.querySelectorAll(".w-toc ol").forEach(ol => { ol.innerHTML = list; });
  }

  /** A page open to edit: its contents follow its headings. @param {Document} doc */
  function prepare(doc) {
    let t = 0;
    doc.addEventListener("input", () => { clearTimeout(t); t = Number(setTimeout(() => drawContents(doc), 300)); });
  }

  return { page, html, read, plain, element, act, prepare, hex, SAFE_PICTURE, inline, runsOf, joined, styleOf };
})();
if (typeof module !== "undefined") module.exports = WordDoc;
