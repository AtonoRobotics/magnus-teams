// A presentation in the app (decisions/2026-12-10-real-presentations.md):
// drawn from its file's parts as PowerPoint draws it, each slide's layout
// placing its title, words, picture, table, chart and big numbers where the
// server's `ooxml::slide_layout` places them, in the theme's colours and
// typefaces, with the slide's shapes, background and speaker notes. It is
// edited where it is shown (slide-edit.js) and read back into the server's
// `ooxml::slides::Deck` to be saved as a new .pptx version.
"use strict";

/** @typedef {{ text: string, bold?: boolean, italic?: boolean, underline?: boolean, strike?: boolean, code?: boolean, link?: string, color?: string, highlight?: string, size?: number, font?: string }} SlideRun */
/** @typedef {{ runs: SlideRun[], bullet?: boolean, level?: number, align?: string }} SlidePara */
/** @typedef {{ kind: string, title?: string, labels: string[], series: { name: string, values: number[] }[] }} SlideChart */
/** @typedef {{ kind: string, x: number, y: number, w: number, h: number, fill?: string, line?: string, body?: SlidePara[], src?: string, rows?: string[][], chart?: SlideChart, anchor?: string }} SlideShape */
/** @typedef {{ layout: string, title?: string, subtitle?: string, body?: SlidePara[], right?: SlidePara[], picture?: string, table?: string[][], chart?: SlideChart, stats?: { value: string, label: string }[], shapes?: SlideShape[], background?: string, notes?: string }} Slide */
/** @typedef {{ background?: string, text?: string, accent?: string, heading_font?: string, body_font?: string }} SlideTheme */
/** @typedef {{ width: number, height: number }} SlideSize */
/** @typedef {{ theme?: SlideTheme, size?: SlideSize, slides: Slide[] }} Deck */
/** @typedef {{ size: number, bold: boolean, italic: boolean, color: string, font: string, align: string, anchor: string }} Look */

const SlideDoc = (() => {
  /** WordDoc's runs, read and drawn the same in both. */
  const W = () => (typeof WordDoc !== "undefined" ? WordDoc : require("./word-doc.js"));
  const esc = (/** @type {unknown} */ s) => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] || c);
  const PLAIN = { background: "#FFFFFF", text: "#1F2937", accent: "#2563EB", font: "Calibri" };
  /** The layouts, by name, as the layout menu lists them. */
  const LAYOUTS = [["title", "Title"], ["section", "Section"], ["bullets", "Points"], ["two_column", "Two columns"], ["picture", "Picture and text"], ["cover", "Cover picture"], ["quote", "Quote"], ["table", "Table"], ["chart", "Chart"], ["stats", "Big numbers"], ["blank", "Blank"]];
  const ALIGNS = ["left", "center", "right", "justify"];
  /** A chart's series colours, as the server's `chart::SERIES_COLORS`. */
  const SERIES = ["#2563EB", "#F59E0B", "#10B981", "#EF4444", "#8B5CF6", "#64748B"];
  /** A level's indent and a bullet's hang, in points. */
  const LEVEL_PT = 27, HANG_PT = 22.5;
  /** A widescreen slide's width in points, the size Magnus makes. */
  const WIDE_PT = 960, POINTS_PER_INCH = 72, WIDE_IN = 13.333, HIGH_IN = 7.5;
  const ANCHORS = { top: "flex-start", middle: "center", bottom: "flex-end" };

  const hex = (/** @type {unknown} */ c) => W().hex(c);
  const rgb = (/** @type {string} */ h) => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255);
  /** `a` mixed toward `b` by `t`, as the server's `slides::mix`. @param {string} a @param {string} b @param {number} t */
  const mix = (a, b, t) => { const [x, y] = [rgb(a), rgb(b)]; return "#" + x.map((v, i) => Math.round(Math.min(1, Math.max(0, v + (y[i] - v) * t)) * 255).toString(16).padStart(2, "0")).join("").toUpperCase(); };
  const dark = (/** @type {string} */ h) => { const [r, g, b] = rgb(h); return 0.299 * r + 0.587 * g + 0.114 * b < 0.55; };
  /** @param {SlideTheme} [t] */
  const themeOf = (t = {}) => ({ background: hex(t.background) || PLAIN.background, text: hex(t.text) || PLAIN.text, accent: hex(t.accent) || PLAIN.accent, heading: String(t.heading_font || "").trim() || PLAIN.font, body: String(t.body_font || "").trim() || PLAIN.font });
  /** @typedef {ReturnType<typeof themeOf>} Th */
  const backdrop = (/** @type {Slide} */ s, /** @type {Th} */ th) => hex(s.background) || (s.layout === "section" ? th.accent : th.background);
  const ink = (/** @type {Slide} */ s, /** @type {Th} */ th) => s.layout === "cover" || dark(backdrop(s, th)) ? "#FFFFFF" : th.text;
  const accentOf = (/** @type {Slide} */ s, /** @type {Th} */ th) => backdrop(s, th) === th.accent ? ink(s, th) : th.accent;

  /** Each place a slide's layout has: [role, [x, y, w, h] in percent], as `slide_layout::placed`. @param {Slide} s @returns {[string, number[]][]} */
  function places(s) {
    const body = (/** @type {number} */ x, /** @type {number} */ w) => [x, 29, w, 63];
    switch (s.layout) {
      case "title": return [["title", [8, 28, 84, 24]], ["bar", [8, 54, 7, 0.9]], ["subtitle", [8, 57, 84, 14]]];
      case "section": return [["title", [8, 34, 84, 20]], ["bar", [8, 56, 7, 0.9]], ["subtitle", [8, 59, 84, 12]]];
      case "cover": return [["picture", [0, 0, 100, 100]], ["shade", [0, 55, 100, 45]], ["title", [6, 60, 88, 19]], ["subtitle", [6, 80, 88, 10]]];
      case "picture": return [["picture", [0, 0, 46, 100]], ["title", [51, 8, 43, 15]], ["subtitle", [51, 23.5, 43, 6]], ["bar", [51, 30.5, 4, 0.6]], ["body", [51, 34, 43, 58]]];
      case "quote": return [["mark", [8, 6, 12, 24]], ["body", [12, 26, 76, 42]], ["subtitle", [12, 70, 76, 8]]];
      case "blank": return [];
    }
    /** @type {[string, number[]][]} */
    const v = [["title", [6, 5, 88, 13]], ["subtitle", [6, 18.5, 88, 6]], ["bar", [6, 25.5, 4, 0.6]]];
    if (s.layout === "two_column") v.push(["body", body(6, 42.5)], ["right", body(51.5, 42.5)]);
    else if (s.layout === "table") v.push(["table", body(6, 88)]);
    else if (s.layout === "chart") v.push(...(s.body?.length ? /** @type {[string, number[]][]} */ ([["chart", body(6, 58)], ["body", body(67, 27)]]) : /** @type {[string, number[]][]} */ ([["chart", body(6, 88)]])));
    else if (s.layout === "stats") {
      const n = Math.max(1, s.stats?.length || 0), w = (88 - 3 * (n - 1)) / n;
      for (let i = 0; i < n; i++) v.push(["stat", [6 + i * (w + 3), 34, w, 34]]);
      v.push(["body", [6, 74, 88, 18]]);
    } else v.push(["body", body(6, 88)]);
    return v;
  }

  /** How a role's words look on the slide, as `slide_layout::look`. @param {string} role @param {Slide} s @param {Th} th @returns {Look} */
  function look(role, s, th) {
    const color = ink(s, th), back = s.layout === "cover" ? "#000000" : backdrop(s, th), muted = mix(color, back, 0.3);
    const heading = (/** @type {number} */ size) => ({ size, bold: true, italic: false, color, font: th.heading, align: "left", anchor: "end" });
    const text = (/** @type {number} */ size, /** @type {string} */ c) => ({ size, bold: false, italic: false, color: c, font: th.body, align: "left", anchor: "start" });
    const L = s.layout;
    if (role === "title") return heading(L === "title" ? 44 : L === "section" || L === "cover" ? 40 : L === "picture" ? 28 : 30);
    if (role === "subtitle") return L === "title" ? text(22, muted) : L === "section" || L === "cover" ? text(20, muted) : L === "quote" ? text(18, accentOf(s, th)) : text(16, muted);
    if (role === "stat") return { ...heading(54), color: accentOf(s, th), align: "center", anchor: "center" };
    if (role === "mark") return { ...heading(120), color: accentOf(s, th) };
    if (L === "quote") return { ...text(30, color), italic: true, font: th.heading };
    if (L === "two_column" || L === "picture") return text(18, color);
    if (L === "chart") return text(16, color);
    if (L === "stats") return { ...text(16, muted), align: "center" };
    return text(20, color);
  }

  const pt = (/** @type {number} */ n) => `calc(${Number(n)} * var(--pt))`;
  const face = (/** @type {string} */ f) => `'${String(f).replace(/['"\\;]/g, "")}', Calibri, Carlito, Arial, sans-serif`;
  const at = (/** @type {number[]} */ [x, y, w, h]) => `left:${x}%;top:${y}%;width:${w}%;height:${h}%`;
  const looks = (/** @type {Look} */ l) => `font-size:${pt(l.size)};font-weight:${l.bold ? 700 : 400};font-style:${l.italic ? "italic" : "normal"};color:${l.color};font-family:${face(l.font)};text-align:${l.align};justify-content:${({ start: "flex-start", center: "center", end: "flex-end" })[l.anchor] || "flex-start"}`;
  /** A run's own size scales with the slide: points as the slide's points. @param {SlideRun[]} runs */
  const runs = runs => W().inline(runs).replace(/font-size:([\d.]+)pt/g, (_, n) => `font-size:${pt(n)}`);
  /** @param {SlidePara} p */
  const para = p => `<p class="pt"${p.bullet ? " data-bullet" : ""}${p.level ? ` data-level="${Math.min(4, Number(p.level))}"` : ""}${p.align && ALIGNS.includes(p.align) ? ` style="text-align:${p.align}"` : ""}>${runs(p.runs)}</p>`;
  /** Paragraphs, or an empty one to type in, with its hint. @param {SlidePara[]|undefined} ps @param {string} hint @param {boolean} bullet */
  const paras = (ps, hint, bullet) => ps?.length ? ps.map(para).join("") : `<p class="pt"${bullet ? " data-bullet" : ""} data-hint="${esc(hint)}"><br></p>`;
  const line = (/** @type {string|undefined} */ t, /** @type {string} */ hint) => t ? `<p>${esc(t).replace(/\n/g, "<br>")}</p>` : `<p data-hint="${esc(hint)}"><br></p>`;
  const SAFE = (/** @type {string|undefined} */ src) => !!src && W().SAFE_PICTURE.test(src);

  /** A chart drawn as the file's native chart draws it. @param {SlideChart} c @param {string} color */
  function chart(c, color) {
    const series = (c.series || []).filter(s => s.values?.length), n = Math.max(0, ...series.map(s => s.values.length));
    if (!n) return "";
    const all = series.flatMap(s => s.values.map(Number)), hi = Math.max(0, ...all) || 1, lo = Math.min(0, ...all);
    const [L, T, R, B] = [48, c.title ? 36 : 12, 588, 290], y = (/** @type {number} */ v) => B - (v - lo) / (hi - lo) * (B - T), step = (R - L) / n;
    const grid = [0, 1, 2, 3, 4].map(i => { const v = lo + (hi - lo) * i / 4; return `<line x1="${L}" x2="${R}" y1="${y(v)}" y2="${y(v)}" stroke="#E2E8F0"/><text x="${L - 6}" y="${y(v) + 4}" text-anchor="end">${+v.toFixed(2)}</text>`; }).join("");
    const labels = Array.from({ length: n }, (_, i) => `<text x="${L + step * (i + 0.5)}" y="${B + 18}" text-anchor="middle">${esc(c.labels?.[i] ?? i + 1)}</text>`).join("");
    const marks = series.map((s, k) => {
      const col = SERIES[k % SERIES.length];
      if (c.kind === "line") return `<polyline fill="none" stroke="${col}" stroke-width="3" points="${s.values.map((v, i) => `${L + step * (i + 0.5)},${y(Number(v))}`).join(" ")}"/>`;
      const w = step * 0.6 / series.length;
      return s.values.map((v, i) => { const x = L + step * (i + 0.2) + w * k, top = Math.min(y(Number(v)), y(0)); return `<rect x="${x}" y="${top}" width="${w}" height="${Math.abs(y(Number(v)) - y(0))}" fill="${col}"/>`; }).join("");
    }).join("");
    const title = c.title ? `<text x="300" y="20" text-anchor="middle" font-weight="700" font-size="16">${esc(c.title)}</text>` : "";
    const legend = series.length > 1 ? series.map((s, k) => `<text x="${L + k * 120}" y="${B + 40}" fill="${SERIES[k % SERIES.length]}">■ ${esc(s.name)}</text>`).join("") : "";
    return `<svg viewBox="0 0 600 ${legend ? 340 : 320}" width="100%" height="100%" font-size="12" fill="${color}" font-family="Calibri, Carlito, Arial, sans-serif">${title}${grid}${marks}${labels}${legend}</svg>`;
  }

  /** A table, its heading row in the accent and its rows banded. @param {string[][]} rows @param {Slide} s @param {Th} th */
  function table(rows, s, th) {
    const back = backdrop(s, th), text = ink(s, th), head = th.accent, headInk = dark(head) ? "#FFFFFF" : th.text;
    const size = rows.length <= 6 ? 16 : rows.length <= 10 ? 14 : 12, cols = Math.max(1, ...rows.map(r => r.length));
    const body = rows.map((r, i) => {
      const [fill, color, cell] = i === 0 ? [head, headInk, "th"] : [i % 2 === 0 ? mix(back, head, 0.07) : back, text, "td"];
      return `<tr>${Array.from({ length: cols }, (_, c) => `<${cell} style="background:${fill};color:${color}">${esc(r[c] ?? "") || "<br>"}</${cell}>`).join("")}</tr>`;
    }).join("");
    return `<table style="font-size:${pt(size)};font-family:${face(th.body)};--rule:${mix(text, back, 0.8)}"><tbody>${body}</tbody></table>`;
  }

  /** A shape's own look: its fill and outline, centred words in a filled one. @param {SlideShape} sh @param {Slide} s @param {Th} th */
  function shape(sh, s, th) {
    const grips = '<span class="move" contenteditable="false" title="Drag to move"></span><span class="grip" contenteditable="false" title="Drag to resize"></span>';
    const place = at([sh.x, sh.y, sh.w, sh.h]);
    if (sh.kind === "picture") return `<div class="shape" data-kind="picture" contenteditable="false" style="${place}">${SAFE(sh.src) ? `<img src="${esc(sh.src)}" alt="">` : ""}${grips}</div>`;
    if (sh.kind === "table") return `<div class="shape" data-kind="table" style="${place};padding:0">${table(sh.rows?.length ? sh.rows : [[""]], s, th)}${grips}</div>`;
    if (sh.kind === "chart") return `<div class="shape" data-kind="chart" contenteditable="false" data-chart="${esc(JSON.stringify(sh.chart || {}))}" style="${place};padding:0">${sh.chart ? chart(sh.chart, ink(s, th)) : ""}${grips}</div>`;
    const fill = hex(sh.fill), line = hex(sh.line), boxed = sh.kind !== "text";
    const color = fill ? (dark(fill) ? "#FFFFFF" : th.text) : ink(s, th);
    const round = sh.kind === "ellipse" ? "50%" : sh.kind === "rounded" ? pt(Math.min(sh.w * 9.6, sh.h * 5.4) * 0.1667) : "0";
    const anchor = sh.anchor && ANCHORS[/** @type {keyof typeof ANCHORS} */ (sh.anchor)] ? ({ top: "start", middle: "center", bottom: "end" })[/** @type {"top"|"middle"|"bottom"} */ (sh.anchor)] : boxed ? "center" : "start";
    const l = { size: 18, bold: false, italic: false, color, font: th.body, align: boxed ? "center" : "left", anchor };
    const style = `${place};${looks(l)};background:${fill || "transparent"};border:${line ? `${pt(1.5)} solid ${line}` : "none"};border-radius:${round}`;
    return `<div class="shape" data-kind="${esc(sh.kind)}"${fill ? ` data-fill="${fill}"` : ""}${line ? ` data-line="${line}"` : ""}${sh.anchor && ANCHORS[/** @type {keyof typeof ANCHORS} */ (sh.anchor)] ? ` data-anchor="${sh.anchor}"` : ""} style="${style}">${paras(sh.body, "Text", false)}${grips}</div>`;
  }

  /** One slide's places and shapes. @param {Slide} s @param {Th} th */
  function inside(s, th) {
    const bulleted = ["bullets", "two_column", "picture", "chart"].includes(s.layout);
    let stat = 0;
    const placed = places(s).map(([role, box]) => {
      const l = look(role, s, th), style = `${at(box)};${looks(l)}`;
      switch (role) {
        case "title": return `<div class="ph" data-role="title" style="${style}">${line(s.title, "Title")}</div>`;
        case "subtitle": return `<div class="ph" data-role="subtitle" style="${style}">${line(s.subtitle, s.layout === "quote" ? "Who said it" : "Subtitle")}</div>`;
        case "body": return `<div class="ph" data-role="body" style="${style}">${paras(s.body, s.layout === "quote" ? "The quote" : "Text", bulleted)}</div>`;
        case "right": return `<div class="ph" data-role="right" style="${style}">${paras(s.right, "Text", bulleted)}</div>`;
        case "picture": return `<div class="ph pic" data-role="picture" contenteditable="false" style="${at(box)}">${SAFE(s.picture) ? `<img src="${esc(s.picture)}" alt="">` : '<span class="hint">Add a picture with + then Picture…</span>'}</div>`;
        case "table": return `<div class="ph" data-role="table" style="${at(box)}">${table(s.table?.length ? s.table : [["Column", "Column"], ["", ""]], s, th)}</div>`;
        case "chart": return s.chart ? `<div class="ph" data-role="chart" contenteditable="false" data-chart="${esc(JSON.stringify(s.chart))}" style="${at(box)}">${chart(s.chart, ink(s, th))}</div>` : "";
        case "stat": {
          const st = s.stats?.[stat++] || { value: "", label: "" };
          const muted = look("subtitle", s, th).color;
          return `<div class="ph stat" data-role="stat" style="${style}"><p class="v">${esc(st.value) || "<br>"}</p><p class="l" style="font-size:${pt(16)};font-weight:400;color:${muted};font-family:${face(th.body)}">${esc(st.label) || "<br>"}</p></div>`;
        }
        case "bar": return `<div class="deco" style="${at(box)};background:${accentOf(s, th)}"></div>`;
        case "shade": return `<div class="deco" style="${at(box)};background:rgba(0,0,0,.55)"></div>`;
        case "mark": return `<div class="deco" style="${style}">\u201c</div>`;
      }
      return "";
    }).join("");
    return placed + (s.shapes || []).map(sh => shape(sh, s, th)).join("");
  }

  /** One slide and its speaker notes. @param {Slide} s @param {number} i @param {Th} th */
  const slide = (s, i, th) => {
    const back = backdrop(s, th);
    const style = `background:${back};color:${ink(s, th)};--accent:${accentOf(s, th)};--rule:${mix(ink(s, th), back, 0.8)}`;
    const notes = (s.notes || "").split("\n").filter((l, k, all) => l || k < all.length - 1).map(l => `<p>${esc(l) || "<br>"}</p>`).join("") || '<p data-hint="Speaker notes"><br></p>';
    return `<section class="slide" data-layout="${esc(s.layout || "bullets")}"${hex(s.background) ? ` data-background="${hex(s.background)}"` : ""} style="${style}">${inside(s, th)}<span class="n" contenteditable="false">${i + 1}</span></section><aside class="notes">${notes}</aside>`;
  };

  /** The body's HTML: each slide numbered, with its notes. @param {Deck} d */
  const html = d => { const th = themeOf(d.theme); return (d.slides?.length ? d.slides : [{ layout: "title" }]).map((s, i) => slide(s, i, th)).join(""); };

  const STYLE = `
    html { background: #e5e7eb; }
    body { margin: 0; padding: 16px; font-family: Calibri, Carlito, "Segoe UI", Arial, sans-serif; outline: none; }
    section.slide { container-type: inline-size; position: relative; box-sizing: border-box; width: 100%; max-width: 960px; aspect-ratio: var(--slide-ratio, 16 / 9); margin: 0 auto 6px; overflow: hidden; box-shadow: 0 1px 3px rgba(0,0,0,.2); }
    section.slide > * { --pt: calc(100cqw / var(--slide-pt, ${WIDE_PT})); }
    .ph, .shape, .deco { position: absolute; box-sizing: border-box; display: flex; flex-direction: column; }
    .ph p, .shape p { margin: ${pt(6)} 0 0; line-height: 1.15; position: relative; overflow-wrap: anywhere; }
    .ph p:first-child, .shape p:first-of-type { margin-top: 0; }
    p.pt[data-level="1"] { margin-left: ${pt(LEVEL_PT)}; } p.pt[data-level="2"] { margin-left: ${pt(LEVEL_PT * 2)}; } p.pt[data-level="3"] { margin-left: ${pt(LEVEL_PT * 3)}; } p.pt[data-level="4"] { margin-left: ${pt(LEVEL_PT * 4)}; }
    p.pt[data-bullet] { padding-left: ${pt(HANG_PT)}; }
    p.pt[data-bullet]::before { content: "\\2022"; position: absolute; left: 0; color: var(--accent); }
    p[data-hint]:only-of-type:has(> br:only-child)::after { content: attr(data-hint); position: absolute; left: inherit; top: 0; opacity: .38; pointer-events: none; white-space: nowrap; }
    p.pt[data-bullet][data-hint]:only-of-type:has(> br:only-child)::after { left: ${pt(HANG_PT)}; }
    .stat p.v { font-size: inherit; } .stat p.l { margin-top: ${pt(4)}; }
    .pic { overflow: hidden; background: rgba(127,127,127,.12); align-items: center; justify-content: center; }
    .pic img, .shape img { width: 100%; height: 100%; object-fit: cover; display: block; }
    .pic .hint { font-size: ${pt(16)}; opacity: .55; padding: 1em; text-align: center; }
    .ph table { border-collapse: collapse; width: 100%; }
    .ph th, .ph td { padding: ${pt(3.6)} ${pt(7.2)}; text-align: left; border-bottom: 1px solid var(--rule); }
    .ph th { font-weight: 700; }
    .deco { pointer-events: none; user-select: none; line-height: 1; }
    .shape { padding: ${pt(7.2)}; }
    .shape[data-kind="table"] table { height: 100%; }
    .shape[data-kind="chart"] svg { display: block; }
    .shape[data-kind="arrow"] { clip-path: polygon(0 25%, 60% 25%, 60% 0, 100% 50%, 60% 100%, 60% 75%, 0 75%); }
    .shape:hover, .shape:focus-within, .shape.on { outline: 1px dashed #3b82f6; outline-offset: 1px; }
    .move, .grip { position: absolute; width: 12px; height: 12px; background: #3b82f6; border: 2px solid #fff; border-radius: 3px; display: none; box-sizing: border-box; z-index: 2; touch-action: none; }
    .move { left: -6px; top: -6px; cursor: move; } .grip { right: -6px; bottom: -6px; cursor: nwse-resize; }
    .shape:hover > .move, .shape:hover > .grip, .shape:focus-within > .move, .shape:focus-within > .grip, .shape.on > .move, .shape.on > .grip { display: block; }
    @media (pointer: coarse) { .move, .grip { width: 22px; height: 22px; } .move { left: -11px; top: -11px; } .grip { right: -11px; bottom: -11px; } }
    .n { position: absolute; right: 1.6cqw; bottom: 1.2cqw; font-size: 1.5cqw; color: #9ca3af; user-select: none; }
    aside.notes { position: relative; box-sizing: border-box; max-width: 960px; margin: 0 auto 20px; padding: 6px 10px; font-size: 13px; color: #374151; background: #f9fafb; border-radius: 4px; }
    aside.notes p { margin: 0; }
    aside.notes p[data-hint]:only-of-type:has(> br:only-child)::after { left: 10px; }
    html:has(body.still) { background: #fff; }
    body.still { padding: 0; }
    body.still section.slide { box-shadow: none; margin: 0 0 12px; max-width: none; }
    body.still.grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; padding: 12px; background: #e5e7eb; }
    body.still.grid section.slide { margin: 0; }
    body.still .n, body.still aside.notes, body.still .move, body.still .grip, body.still .pic .hint { display: none; }
    body.still p[data-hint]:only-of-type:has(> br:only-child)::after { content: none; }
    body.still .shape { outline: none; }
    @media print { html, body { background: #fff; padding: 0; } section.slide { box-shadow: none; margin: 0; max-width: none; break-after: page; } .n, aside.notes, .move, .grip, .pic .hint { display: none; } p[data-hint]:only-of-type:has(> br:only-child)::after { content: none; } .shape { outline: none; } }`;

  /** A slide size other than widescreen, as the page's measures. @param {SlideSize} [size] */
  const sized = size => size && size.width > 0 && size.height > 0
    ? ` data-size="${esc(JSON.stringify(size))}" style="--slide-pt:${size.width * POINTS_PER_INCH};--slide-ratio:${size.width} / ${size.height}"` : "";
  /**
   * The whole page for a frame. `still` draws the slides only, as a picture
   * or a print shows them (no notes, numbers or hints); `grid` puts them two
   * to a row, to see many at once.
   * @param {Deck} d @param {string} [title] @param {{ still?: boolean, grid?: boolean }} [how]
   */
  const page = (d, title = "", how = {}) => {
    const cls = [how.still && "still", how.grid && "grid"].filter(Boolean).join(" ");
    return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:"><title>${esc(title)}</title><style>${STYLE}@page { size: ${d.size?.width || WIDE_IN}in ${d.size?.height || HIGH_IN}in; margin: 0; }</style></head><body${cls ? ` class="${cls}"` : ""} data-theme="${esc(JSON.stringify(d.theme || {}))}"${sized(d.size)}>${html(d)}</body></html>`;
  };

  const tag = (/** @type {Element} */ el) => el.tagName.toLowerCase();
  const kids = (/** @type {Element|undefined} */ el, /** @type {string} */ name) => el ? [...el.children].filter(c => tag(c) === name) : [];
  const text = (/** @type {Element|undefined|null} */ el) => (el?.textContent || "").replace(/\u00a0/g, " ");
  /** A place's lines as one string. @param {Element} el */
  const lines = el => (kids(el, "p").length ? kids(el, "p").map(p => text(p)) : [text(el)]).join("\n").replace(/^\s+|\s+$/g, "");
  const round = (/** @type {number} */ n) => Math.round(n * 100) / 100;

  /** A paragraph back as its runs and its bullet, level and placing. @param {HTMLElement} p @returns {SlidePara} */
  function paraOf(p) {
    // A run's size as points again, for WordDoc to read.
    const copy = /** @type {HTMLElement} */ (p.cloneNode(true));
    [copy, ...copy.querySelectorAll("[style]")].forEach(el => {
      const m = /calc\(([\d.]+) \* var\(--pt\)\)/.exec((/** @type {HTMLElement} */ (el)).style?.fontSize || "");
      if (m) (/** @type {HTMLElement} */ (el)).style.fontSize = `${m[1]}pt`;
    });
    /** @type {SlidePara} */
    const out = { runs: W().joined(W().runsOf(copy)) };
    if (p.hasAttribute("data-bullet")) out.bullet = true;
    const level = Number(p.getAttribute("data-level") || 0);
    if (level > 0) out.level = Math.min(4, level);
    const a = p.style?.textAlign === "start" ? "left" : p.style?.textAlign === "end" ? "right" : p.style?.textAlign || "";
    if (ALIGNS.includes(a)) out.align = a;
    return out;
  }

  /** A place's paragraphs, an empty one as none. @param {Element} el */
  const parasOf = el => {
    const ps = kids(el, "p").map(p => paraOf(/** @type {HTMLElement} */ (p)));
    while (ps.length && !ps[ps.length - 1].runs.length) ps.pop();
    return ps;
  };

  /** A place's position back from its style, in percent. @param {HTMLElement} el */
  const box = el => ["left", "top", "width", "height"].map(k => round(parseFloat(el.style?.getPropertyValue?.(k) || "0") || 0));

  /** One slide's section back as the slide. @param {Element} sec @returns {Slide} */
  function slideOf(sec) {
    /** @type {Slide} */
    const s = { layout: sec.getAttribute("data-layout") || "bullets" };
    for (const el of /** @type {HTMLElement[]} */ ([...sec.children])) {
      const role = el.getAttribute("data-role");
      if (role === "title" && lines(el)) s.title = lines(el);
      else if (role === "subtitle" && lines(el)) s.subtitle = lines(el);
      else if (role === "body") { const b = parasOf(el); if (b.length) s.body = b; }
      else if (role === "right") { const b = parasOf(el); if (b.length) s.right = b; }
      else if (role === "picture") { const src = el.querySelector("img")?.getAttribute("src"); if (SAFE(src || "")) s.picture = src || ""; }
      else if (role === "table") {
        const rows = [...el.querySelectorAll("tr")].map(tr => [...tr.children].map(c => text(c).trim()));
        if (rows.some(r => r.some(Boolean))) s.table = rows;
      }
      else if (role === "chart") { try { s.chart = JSON.parse(el.getAttribute("data-chart") || ""); } catch { /* a chart that cannot be read is left out */ } }
      else if (role === "stat") (s.stats ||= []).push({ value: text(el.querySelector(".v")).trim(), label: text(el.querySelector(".l")).trim() });
      else if (el.classList?.contains("shape")) {
        const [x, y, w, h] = box(el), kind = el.getAttribute("data-kind") || "rect";
        /** @type {SlideShape} */
        const sh = { kind, x, y, w, h };
        if (kind === "picture") sh.src = el.querySelector("img")?.getAttribute("src") || "";
        else if (kind === "table") sh.rows = [...el.querySelectorAll("tr")].map(tr => [...tr.children].map(c => text(c).trim()));
        else if (kind === "chart") { try { sh.chart = JSON.parse(el.getAttribute("data-chart") || ""); } catch { /* a chart that cannot be read is left out */ } }
        else {
          if (el.getAttribute("data-anchor")) sh.anchor = el.getAttribute("data-anchor") || "";
          if (el.getAttribute("data-fill")) sh.fill = el.getAttribute("data-fill") || "";
          if (el.getAttribute("data-line")) sh.line = el.getAttribute("data-line") || "";
          const b = parasOf(el);
          if (b.length) sh.body = b;
        }
        (s.shapes ||= []).push(sh);
      }
    }
    if (s.stats && !s.stats.some(st => st.value || st.label)) delete s.stats;
    const bg = sec.getAttribute("data-background");
    if (bg) s.background = bg;
    const aside = sec.nextElementSibling;
    if (aside && tag(aside) === "aside") { const n = lines(aside); if (n) s.notes = n; }
    return s;
  }

  /** The theme the page was drawn in. @param {HTMLElement} body @returns {SlideTheme} */
  const themeIn = body => { try { return JSON.parse(body.getAttribute("data-theme") || "{}"); } catch { return {}; } };

  /** The edited page back as the presentation. @param {HTMLElement} body @returns {Deck} */
  const read = body => {
    const theme = themeIn(body), slides = kids(body, "section").map(slideOf);
    /** @type {Deck} */
    const d = Object.keys(theme).length ? { theme, slides } : { slides };
    try { const size = JSON.parse(body.getAttribute("data-size") || "null"); if (size) d.size = size; } catch { /* widescreen */ }
    return d;
  };

  /** Its words, slide by slide. @param {Deck} d */
  const plain = d => (d.slides || []).map(s => [
    s.title, s.subtitle,
    ...[...(s.body || []), ...(s.right || [])].map(p => `${p.bullet ? "• " : ""}${p.runs.map(r => r.text).join("")}`),
    ...(s.table || []).map(r => r.join("\t")),
    ...(s.stats || []).map(st => `${st.value} ${st.label}`),
    ...(s.shapes || []).flatMap(sh => [...(sh.body || []).map(p => p.runs.map(r => r.text).join("")), ...(sh.rows || []).map(r => r.join("\t"))]),
  ].filter(Boolean).join("\n")).join("\n\n");

  return { page, html, read, plain, slideOf, themeIn, themeOf, LAYOUTS, SAFE, mix, dark, hex };
})();
if (typeof module !== "undefined") module.exports = SlideDoc;
