// Artifacts: the files Magnus makes and keeps for the person. The list,
// one artifact drawn as the page it prints as (ArtifactRender), the same in
// the panel beside a chat, and the cards an answer shows for the artifacts
// its run made or changed, which open it there. A document is open to edit
// where it is shown, as soon as it is shown, and Magnus can redo any one
// element of it in place; edits are made on the version opened, one made on an older
// version merges on the server, and one that conflicts is not saved. An
// Office file is drawn from its file's parts and saved as a new file of its
// kind: a Word document (WordDoc), a spreadsheet (SheetDoc), a presentation
// (SlideDoc), a PDF Magnus wrote by its document (WordDoc). A Markdown file
// is its text. A web page, drawing, CSV table, image, or a PDF the person
// added, is shown as it is, and Magnus changes it
// (decisions/2026-12-06-magnus-writes-its-files.md).
"use strict";

/** @typedef {{ id: string, title: string, kind: string, format: "docx"|"xlsx"|"pptx"|"pdf"|"html"|"svg"|"png"|"jpg"|"csv"|"md", version: number, made: string, changed: string, shared?: boolean, owner?: string }} Artifact */
/** @typedef {{ word?: Word, sheet?: Workbook, slides?: Deck, text?: string, file?: string, media_type?: string, look?: WordLook }} ArtifactVersion a version as the server draws it: an Office file's parts, a text file's text, or a PDF's or image's file in base64 */
/** @typedef {{ id: string, title: string, version: number }} ArtifactCard */

const Artifacts = (() => {
  /** Each kind of Office file, by the key the server sends its parts under. */
  const OFFICE = /** @type {Record<"word"|"sheet"|"slides"|"pdf", { page: (p: any, title: string, look?: any) => string, read: (body: HTMLElement, before: any) => any, plain: (p: any) => string, act?: (doc: Document, key: string, value?: string) => boolean, prepare?: (doc: Document) => void, element?: (doc: Document, at: Node|null) => any }>} */ ({ word: WordDoc, sheet: SheetDoc, slides: SlideDoc, pdf: WordDoc });
  /** Which Office kind a version is, if one. @param {ArtifactVersion} v @returns {"word"|"sheet"|"slides"|"pdf"|undefined} */
  const kindOf = v => /** @type {const} */ (["word", "sheet", "slides", "pdf"]).find(k => v[k]);
  /** The kind an artifact's format is, for its bar. @param {Artifact} a */
  const barOf = a => /** @type {const} */ ({ docx: "word", xlsx: "sheet", pptx: "slides", pdf: "word", md: "md" })[a.format] || "word";
  /** What each format downloads as. */
  const FILE_NAMES = { docx: "the Word document", xlsx: "the spreadsheet", pptx: "the presentation", pdf: "the PDF", html: "the web page", svg: "the drawing", png: "the image", jpg: "the image", csv: "the CSV table", md: "the Markdown file" };
  /** The formats shown as they are, not edited in the app: Magnus changes them. */
  const SHOWN = new Set(["pdf", "html", "svg", "png", "jpg", "csv"]);
  /**
   * Whether the app edits it: a file Magnus wrote from parts (a PDF Magnus
   * wrote keeps its document), a Markdown file; not a page, drawing, table,
   * image or a PDF the person added.
   * @param {Artifact} a @param {ArtifactVersion} v
   */
  const editable = (a, v) => !!kindOf(v) || !SHOWN.has(a.format);

  /** One line that opens an artifact; `beside` opens it in the panel by the chat. @param {string} id @param {string} title @param {string} meta @param {boolean} [beside] */
  const line = (id, title, meta, beside) => `<div class="answer-work-line" data-work-state="done"><a class="answer-work-main" href="#/artifact/${enc(id)}"${beside ? ` data-open="artifact:${esc(id)}"` : ""}><span class="step-mark">▤</span><span class="answer-work-summary">${esc(title)}</span><span class="answer-work-meta">${esc(meta)}</span></a></div>`;

  /** The cards for an answer's or a result's artifacts. @param {ArtifactCard[]|undefined} list */
  const cards = list => (list || []).map(a => line(a.id, a.title, `Version ${a.version} · Open`, true)).join("");

  /** @param {HTMLElement} main */
  async function showList(main) {
    main.innerHTML = `<div class="libpage"><header class="lhead"><div><h1>Artifacts</h1><p>Files Magnus made for you, and those shared with you. Open one to read, edit, print or download it.</p></div></header><div data-artifact-list><p class="small faint">Loading…</p></div></div>`;
    const list = /** @type {HTMLElement} */ (main.querySelector("[data-artifact-list]"));
    try {
      /** @type {{ artifacts: Artifact[] }} */
      const { artifacts } = await Server.artifacts.list();
      list.innerHTML = artifacts.length ? artifacts.map(a => line(a.id, a.title, `${a.owner ? `Shared by ${a.owner} · ` : a.shared ? "Shared · " : ""}Version ${a.version} · ${new Date(a.changed).toLocaleDateString()}`)).join("")
        : `<p class="small faint">None yet. Ask Magnus for a document, a report or a plan, and it is kept here.</p>`;
    } catch (e) { list.innerHTML = `<p class="small bad">${esc(e.message)}</p>`; }
  }

  /**
   * The page, in a frame whose scripts are off: an Office file as its
   * program shows it, a Markdown file as Compose draws it.
   * @param {ArtifactVersion} v @param {string} title @param {boolean} [printing]
   */
  const pageOf = (v, title, printing, format = "md") => { const k = kindOf(v); return k ? OFFICE[k].page(v[k], title, v.look) : SHOWN.has(format) ? pageAsItIs(v, title, format) : pageOfText(v, printing); };
  /** A CSV table's rows, quotes and all. @param {string} text */
  const csvRows = text => {
    /** @type {string[][]} */
    const rows = [[]]; let cell = "", quoted = false;
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quoted) { if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; } else if (c === '"') quoted = false; else cell += c; }
      else if (c === '"') quoted = true;
      else if (c === ",") { rows[rows.length - 1].push(cell); cell = ""; }
      else if (c === "\n") { rows[rows.length - 1].push(cell.replace(/\r$/, "")); cell = ""; rows.push([]); }
      else cell += c;
    }
    rows[rows.length - 1].push(cell);
    return rows.filter(r => r.some(c => c !== ""));
  };
  const INERT_CSP = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";
  const SAFE_IMG_MIME = /^image\/(png|jpeg|gif|webp)$/i;
  function withInertCsp(rawHtml) {
    const meta = `<meta http-equiv="Content-Security-Policy" content="${INERT_CSP}">`;
    const s = String(rawHtml || "").replace(/^\uFEFF/, "");
    const doctype = s.match(/^\s*<!doctype\b[^>]*>/i);
    const rest = doctype ? s.slice(doctype[0].length) : s;
    return `<!doctype html>${meta}${rest}`;
  }
  /**
   * A file shown as it is, in a frame whose scripts are off: a web page as
   * written, a drawing or image on its own, a CSV table as a grid.
   * @param {ArtifactVersion} v @param {string} title @param {string} format
   */
  const pageAsItIs = (v, title, format) => {
    if (format === "html") return withInertCsp(String(v.text || ""));
    if (format === "csv") return SheetDoc.page({ sheets: [{ name: title, rows: csvRows(String(v.text || "")) }] }, title);
    const mime = SAFE_IMG_MIME.test(v.media_type || "") ? v.media_type : "image/png";
    const cleanB64 = String(v.file || "").replace(/[^A-Za-z0-9+/=]/g, "");
    const body = format === "svg" ? `<div class="shown">${String(v.text || "")}</div>`
      : `<div class="shown"><img alt="${esc(title)}" src="data:${esc(mime)};base64,${cleanB64}"></div>`;
    return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${INERT_CSP}"><title>${esc(title)}</title><style>body{margin:0;padding:16px;background:#fff}.shown svg,.shown img{max-width:100%;height:auto;display:block;margin:0 auto}</style></head><body>${body}</body></html>`;
  };
  /** @param {ArtifactVersion} v @param {boolean} [printing] */
  const pageOfText = (v, printing) => printing ? ArtifactRender.documentOf(String(v.text || ""), fontCss(), undefined, "light") : ArtifactRender.documentOf(String(v.text || ""), fontCss(), ...look());

  /** Prints the drawn page: the system's dialog saves it as a PDF too. @param {ArtifactVersion} v @param {string} title @param {string} format */
  function print(v, title, format) {
    const f = document.createElement("iframe");
    f.setAttribute("sandbox", "allow-same-origin allow-modals");
    f.style.cssText = "position:fixed;width:0;height:0;border:0";
    f.srcdoc = pageOf(v, title, true, format);
    f.onload = () => { f.contentWindow?.print(); setTimeout(() => f.remove(), 60000); };
    document.body.append(f);
  }

  /** Its words, for the clipboard. @param {ArtifactVersion} v */
  const wordsOf = v => { const k = kindOf(v); return k ? OFFICE[k].plain(v[k]) : v.file ? "" : String(v.text || ""); };
  /** Whether it has words to copy: not an image or a PDF the person added. @param {ArtifactVersion} v */
  const hasWords = v => !v.file;

  /** Who made it and when, in one line. @param {Artifact} a */
  const metaOf = a => `${a.owner ? `Shared by ${esc(a.owner)} · ` : a.shared ? "Shared · " : ""}Changed ${esc(new Date(a.changed).toLocaleString())}`;

  /** A Markdown file with charts or tables of data, whose blocks only its text can change. @param {ArtifactVersion} v */
  const hasBlocks = v => !kindOf(v) && !v.file && typeof UiSpec !== "undefined" && UiSpec.split(String(v.text || "")).some((/** @type {{kind: string}} */ p) => p.kind === "ui");

  /**
   * The one bar over it, the same on the page and in the panel, kept to a
   * single compact row (owner, 2026-12-07): the formatting tools of a file
   * the app edits, Save and Discard once it has changed, its versions, and
   * the rest in one menu.
   * @param {Artifact} a @param {string} extra @param {ArtifactVersion} v
   */
  const actions = (a, extra, v) => {
    const tools = editable(a, v) && !hasBlocks(v);
    const menu = [...(hasWords(v) ? [["copy", "Copy text"]] : []), ["ask", "Ask Magnus about it"], ...(v.file && a.format === "pdf" ? [] : [["print", "Print"]]), ["download", `Download ${FILE_NAMES[a.format] || FILE_NAMES.docx}`], ...(v.slides || v.word ? [["pdf", "Download PDF"]] : []), ...(a.owner ? [] : [["delete", "Delete"]])]
      .map(([k, l]) => `<button type="button" class="art-item" data-art="${k}">${l}</button>`).join("");
    return `<div class="art-bar">${tools ? ArtifactFormat.html(barOf(a)) : ""}<span class="art-gap"></span>`
      + `${hasBlocks(v) ? `<button type="button" class="small" data-art="source">Edit text</button>` : ""}`
      + `${v.slides ? `<button type="button" class="small" data-art="present" data-tooltip="Present full screen">▶ Present</button>` : ""}`
      + `<button type="button" class="primary small" data-art="save" hidden>Save</button><button type="button" class="small" data-art="discard" hidden>Discard</button><button type="button" class="small" data-art="restore" hidden>Restore</button>`
      + `<span class="art-versions"><button type="button" class="link small" data-art="older" aria-label="Older version" data-tooltip="Older version">‹</button><span data-art-shown data-tooltip="Version ${esc(a.version)} of ${esc(a.version)}">v${esc(a.version)}</span><button type="button" class="link small" data-art="newer" aria-label="Newer version" data-tooltip="Newer version" disabled>›</button></span>`
      + `<details class="art-more"><summary aria-label="More" data-tooltip="More">⋯</summary><div class="art-menu"><p class="small muted">${metaOf(a)}</p>${menu}${extra}</div></details></div>`;
  };

  /**
   * The page itself, in a frame whose scripts are off, with the box that
   * marks the element the caret is in and the control that has Magnus redo
   * it; the source box is for a Markdown file with blocks.
   * @param {Artifact} a
   */
  const frameOf = a => `<div class="art-page"><iframe class="composed" sandbox="allow-same-origin" title="${esc(a.title)}" data-sized=""></iframe><textarea class="art-source" aria-label="${esc(a.title)}: its text" hidden></textarea>`
    + `<div class="art-focus" hidden></div><div class="art-redo" hidden><button type="button" class="small" data-redo="open">✦ Redo</button><button type="button" class="small" data-redo="back" hidden>↶ Put back</button>`
    + `<form class="art-redo-ask" hidden><input type="text" placeholder="What should change? (optional)" aria-label="What should Magnus change?"><button type="submit" class="primary small">Redo</button></form></div></div>`;

  /** A Markdown file's edited page back as its text, without the controls drawn on it. @param {Document} doc */
  function markdownOf(doc) {
    const body = /** @type {HTMLElement} */ (doc.body.cloneNode(true));
    for (const x of body.querySelectorAll('button, script, style, select, textarea, input:not([type="checkbox"]), [aria-hidden="true"]')) x.remove();
    return String(RichText.htmlToMarkdown(body.innerHTML) ?? body.textContent ?? "").trim();
  }

  /**
   * Draws the page into its frame and wires the bar. A file the app edits
   * is open to edit as soon as it is shown, where it is shown, in the panel
   * or on the page (owner, 2026-12-07: "Each element should be editable
   * when opened"); Save and Discard come up once it changes. An Office file
   * is read back into its parts and saved as a new file of its kind. The
   * element the caret is in can be redone by Magnus on its own, in place
   * and unsaved, until the person saves or puts it back.
   * @param {HTMLElement} root @param {string} id @param {Artifact} a @param {ArtifactVersion} current
   * @param {{ reopen: () => void, gone: () => void }} after what follows a save and a delete
   */
  function wire(root, id, a, current, after) {
    const frame = /** @type {HTMLIFrameElement} */ (root.querySelector("iframe.composed"));
    const source = /** @type {HTMLTextAreaElement} */ (root.querySelector("textarea.art-source"));
    const kind = kindOf(current);
    const blocks = hasBlocks(current);
    const canEdit = editable(a, current) && !blocks;
    const btn = (/** @type {string} */ k) => /** @type {HTMLButtonElement} */ (root.querySelector(`[data-art="${k}"]`));
    const act = (/** @type {string} */ k, /** @type {() => void} */ f) => btn(k)?.addEventListener("click", f);
    const slug = (a.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "artifact");
    const text = String(current.text || "");
    // Each save is made on the version the one before it left, so a
    // person's own saves never conflict.
    let base = a.version, at = a.version, dirty = false, before = "";
    /** Whether the page shown is open to edit: the newest version of a file the app edits. */
    const live = () => canEdit && at === a.version;
    /** What the page holds now, in the form it is saved in. @returns {ArtifactVersion} */
    const edited = () => {
      if (blocks) return { text: source.value };
      const body = /** @type {Document} */ (frame.contentDocument).body;
      return kind ? { [kind]: OFFICE[kind].read(body, current[kind]) } : { text: markdownOf(/** @type {Document} */ (frame.contentDocument)) };
    };
    const versions = /** @type {HTMLElement|null} */ (root.querySelector(".art-versions"));
    const state = () => {
      btn("save").hidden = !dirty; btn("discard").hidden = !dirty;
      // The stepper shows once there is an older version to step to.
      if (versions) versions.hidden = dirty || a.version <= 1;
    };
    state();

    // Magnus redoes the element the caret is in (owner, 2026-12-07).
    const redoBox = /** @type {HTMLElement} */ (root.querySelector(".art-redo"));
    const focusBox = /** @type {HTMLElement} */ (root.querySelector(".art-focus"));
    const askForm = /** @type {HTMLFormElement} */ (root.querySelector(".art-redo-ask"));
    const askInput = /** @type {HTMLInputElement} */ (askForm.querySelector("input"));
    const go = /** @type {HTMLButtonElement} */ (root.querySelector('[data-redo="open"]'));
    const back = /** @type {HTMLButtonElement} */ (root.querySelector('[data-redo="back"]'));
    const elementOf = kind && OFFICE[kind].element;
    /** @type {{ el: HTMLElement, parts: any, name: string, where?: string, put: (p: any) => HTMLElement[] }|null} */
    let picked = null;
    /** @type {(() => void)|null} */
    let putBack = null;
    let busy = false;
    const unpick = () => { picked = null; redoBox.hidden = true; focusBox.hidden = true; askForm.hidden = true; };
    /**
     * Marks `el` and puts the control above its right end; a spreadsheet's
     * cell has its own mark, and the control sits at the end of its formula
     * bar, off the grid.
     * @param {HTMLElement} el
     */
    const place = el => {
      if (kind === "sheet") {
        redoBox.hidden = false;
        redoBox.style.top = `${frame.offsetTop + 2}px`;
        redoBox.style.left = `${Math.max(0, frame.offsetLeft + frame.offsetWidth - redoBox.offsetWidth - 4)}px`;
        return;
      }
      const r = el.getBoundingClientRect();
      const top = frame.offsetTop + r.top, left = frame.offsetLeft + r.left;
      Object.assign(focusBox.style, { top: `${top - 2}px`, left: `${left - 4}px`, width: `${r.width + 8}px`, height: `${r.height + 4}px` });
      focusBox.hidden = false; redoBox.hidden = false;
      redoBox.style.top = `${Math.max(0, top - redoBox.offsetHeight - 4)}px`;
      redoBox.style.left = `${Math.max(0, frame.offsetLeft + r.right - redoBox.offsetWidth)}px`;
    };
    const pick = () => {
      const doc = frame.contentDocument;
      if (!elementOf || !doc || !live() || busy) return;
      const p = elementOf(doc, doc.getSelection()?.anchorNode || null);
      if (!p) { unpick(); return; }
      if (p.el !== picked?.el) { askForm.hidden = true; back.hidden = true; putBack = null; }
      picked = p;
      go.setAttribute("data-tooltip", `Have Magnus redo this ${p.name}`);
      go.setAttribute("aria-label", `Have Magnus redo this ${p.name}`);
      place(p.el);
    };
    const changed = () => { dirty = true; state(); if (picked?.el.isConnected) place(picked.el); };
    const redo = async () => {
      const doc = frame.contentDocument;
      if (!picked || !doc || !kind || busy) return;
      const p = picked;
      busy = true; go.disabled = true; go.textContent = "✦ Redoing…";
      const around = [OFFICE[kind].plain(OFFICE[kind].read(doc.body, current[kind])), p.where || ""].filter(Boolean).join("\n\n");
      try {
        const r = await Server.artifacts.redo(id, { element: p.parts, around, ask: askInput.value.trim() });
        const was = /** @type {HTMLElement} */ (p.el.cloneNode(true));
        const nodes = p.put(r.element);
        putBack = () => { nodes[0].replaceWith(was); nodes.slice(1).forEach(n => n.remove()); changed(); };
        askForm.hidden = true; askInput.value = ""; back.hidden = false;
        busy = false;
        picked = elementOf(doc, nodes[0]);
        changed();
        if (picked) place(picked.el);
        toast(`Magnus redid the ${p.name}. Save to keep it.`);
      } catch (e) { toast(e.message); }
      finally { busy = false; go.disabled = false; go.textContent = "✦ Redo"; }
    };
    redoBox.addEventListener("mousedown", e => { if (!(/** @type {HTMLElement} */ (e.target)).closest("input")) e.preventDefault(); });
    go.addEventListener("click", () => { askForm.hidden = !askForm.hidden; if (!askForm.hidden) askInput.focus(); });
    back.addEventListener("click", () => { putBack?.(); putBack = null; back.hidden = true; unpick(); });
    askForm.addEventListener("submit", e => { e.preventDefault(); redo(); });
    askInput.addEventListener("keydown", e => { if (e.key === "Escape") askForm.hidden = true; });

    const save = async () => {
      if (!dirty) return;
      const next = edited();
      if (blocks ? next.text === text : JSON.stringify(next) === before) { dirty = false; state(); return; }
      let r;
      try { r = await Server.artifacts.write(id, { base, ...next }); }
      catch (e) {
        toast(e.status === 409 ? "Someone changed the same parts since you opened it, so this save did not land. Your changes stay here: copy what you need, then Discard to see the latest version." : e.message);
        return;
      }
      base = r.version; current = next; dirty = false;
      toast(r.merged ? `Merged with changes made since, as version ${r.version}.` : "Saved.");
      after.reopen();
    };
    const onKey = (/** @type {KeyboardEvent} */ e) => { if (dirty && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); save(); } };

    /** Draws a version: a PDF the person added in the viewer the app's files use, anything else in the frame. @param {ArtifactVersion} v */
    const draw = v => {
      unpick();
      root.querySelector(".pdf-view")?.remove();
      const viewer = a.format === "pdf" && !!v.file;
      frame.hidden = viewer;
      if (viewer) frame.after(pdfView(`${a.title}.pdf`, `data:application/pdf;base64,${v.file || ""}`));
      else frame.srcdoc = pageOf(v, a.title, false, a.format);
    };
    // Shown, the newest version of a file the app edits is open to edit at once.
    frame.onload = () => {
      sizeComposedFrame(frame);
      const doc = frame.contentDocument;
      if (!doc?.body) return;
      doc.addEventListener("keydown", onKey);
      if (!live()) return;
      doc.designMode = "on";
      if (kind) OFFICE[kind].prepare?.(doc);
      before = JSON.stringify(edited());
      doc.addEventListener("input", changed);
      for (const ev of ["selectionchange", "mouseup", "keyup"]) doc.addEventListener(ev, pick);
    };
    if (canEdit) ArtifactFormat.wire(root, frame, kind && OFFICE[kind].act);
    draw(current);
    // A Markdown file with blocks is changed as its text, in the same place.
    act("source", () => { source.value = text; source.hidden = false; frame.hidden = true; btn("source").hidden = true; source.focus?.(); });
    source.addEventListener("input", changed);
    root.addEventListener("keydown", onKey);

    // Its versions, as Claude steps through an artifact's: an earlier one is
    // shown as it was, not open to edit, and Restore makes it the newest.
    /** @type {ArtifactVersion} */
    let older = {};
    const showVersion = async (/** @type {number} */ n) => {
      if (n < 1 || n > a.version) return;
      if (n === a.version) older = {};
      else {
        try { older = versionOf(await Server.artifacts.version(id, n)); }
        catch (e) { toast(e.status === 410 ? `Version ${n} is no longer kept.` : e.message); return; }
      }
      at = n;
      draw(n === a.version ? current : older);
      const label = root.querySelector("[data-art-shown]");
      if (label) { label.textContent = `v${n}`; label.setAttribute("data-tooltip", `Version ${n} of ${a.version}`); }
      btn("older").disabled = n <= 1; btn("newer").disabled = n >= a.version;
      btn("restore").hidden = n === a.version;
      ArtifactFormat.show(root, live());
    };
    if (btn("older")) btn("older").disabled = a.version <= 1;
    act("older", () => showVersion(at - 1));
    act("newer", () => showVersion(at + 1));
    const shownVersion = () => at === a.version ? current : older;
    act("restore", async () => {
      try { const r = await Server.artifacts.write(id, { base, ...older }); toast(`Version ${at} restored, as version ${r.version}.`); after.reopen(); }
      catch (e) { toast(e.status === 409 ? "It changed since you opened it: open it again to restore from the latest." : e.message); }
    });
    act("save", save);
    act("discard", () => {
      dirty = false; state();
      if (blocks) { source.hidden = true; frame.hidden = false; btn("source").hidden = false; }
      draw(current);
    });
    // The menu's items close it as they act.
    root.querySelector(".art-menu")?.addEventListener("click", () => root.querySelector("details.art-more")?.removeAttribute("open"));
    act("copy", async () => { await copyText(wordsOf(shownVersion())); toast("Copied."); });
    // Beside a chat, Ask Magnus writes in that chat's box; elsewhere it starts
    // one. The document is named by its title, as the person knows it; Magnus
    // finds it in their documents by that (owner, 2026-12-06).
    act("ask", () => {
      const fill = () => { const box = $("#msg"); if (box) { box.value = `About the document “${a.title}”: `; box.dispatchEvent(new Event("input", { bubbles: true })); box.focus(); } };
      if ($("#msg") && /^#\/chat\//.test(location.hash)) fill(); else { location.hash = "#/chat/new"; setTimeout(fill, 0); }
    });
    act("print", () => print(shownVersion(), a.title, a.format));
    // The file itself, as it is kept: the .docx, .xlsx, .pptx, .pdf or other file it is.
    act("download", async () => { try { toast(`Saved ${await Magnus.download(`/v1/artifacts/${enc(id)}/file`, `${slug}.${a.format || "docx"}`)}`); } catch (e) { toast(e.message); } });
    // A PDF Magnus draws itself: a presentation a page per slide, each the
    // slide's own size; a document as its pages.
    act("pdf", async () => { try { toast(`Saved ${await Magnus.download(`/v1/artifacts/${enc(id)}/as/pdf`, `${slug}.pdf`)}`); } catch (e) { toast(e.message); } });
    // The deck as it is in the editor, unsaved edits included.
    act("present", () => { const doc = frame.contentDocument; if (doc) SlideShow.present(`<!doctype html>${doc.documentElement.outerHTML}`, a.title); });
    act("delete", async () => {
      if (!await ask(a.shared ? `Delete “${a.title}” and all its versions, for everyone it is shared with?` : `Delete “${a.title}” and all its versions?`, "Delete", true)) return;
      try { await Server.artifacts.remove(id); toast("Deleted."); after.gone(); } catch (e) { toast(e.message); }
    });
  }
  /** A version as the server sent it. @param {ArtifactVersion} got @returns {ArtifactVersion} */
  const versionOf = got => { const k = kindOf(got); return k ? { [k]: got[k] } : got.file ? { file: got.file, media_type: got.media_type } : { text: String(got.text || "") }; };

  /** The Artifacts page's own view of one, as a whole page. @param {HTMLElement} main @param {string} id */
  async function show(main, id) {
    let got;
    try { got = await Server.artifacts.get(id); }
    catch (e) { main.innerHTML = `<div class="libpage"><p class="small bad">${esc(e.message)}</p><a href="#/artifacts">All artifacts</a></div>`; return; }
    /** @type {Artifact} */
    const a = got.artifact;
    main.innerHTML = `<div class="libpage"><header class="lhead"><div><h1>${esc(a.title)}</h1></div></header>
      ${actions(a, `<a class="art-item" href="#/artifacts">All artifacts</a>`, versionOf(got))}${frameOf(a)}</div>`;
    wire(main, id, a, versionOf(got), { reopen: () => show(main, id), gone: () => { location.hash = "#/artifacts"; } });
  }

  /**
   * One opened from a chat: in the panel beside it, as Claude and ChatGPT
   * show theirs, so the conversation stays in view (owner, 2026-12-06).
   * @param {string} id
   */
  async function view(id) {
    const got = await Server.artifacts.get(id);
    /** @type {Artifact} */
    const a = got.artifact;
    return {
      head: `<h2>${esc(a.title)}</h2>`,
      body: `${actions(a, "", versionOf(got))}${frameOf(a)}`,
      after: (/** @type {HTMLElement} */ el) => wire(el, id, a, versionOf(got), {
        reopen: () => { if (Panel.what === `artifact:${id}`) drawPanel(); },
        gone: () => { if (Panel.what === `artifact:${id}`) closePanel(true); },
      }),
    };
  }

  /** A Word, Excel, PowerPoint or PDF file's parts, as the page that draws them. @param {any} parts @param {string} title */
  const page = (parts, title) => pageOf(parts, title, false);

  return { showList, show, view, cards, page };
})();

route(/^#\/artifacts$/, main => Artifacts.showList(main));
route(/^#\/artifact\/([^/]+)$/, (main, id) => Artifacts.show(main, decodeURIComponent(id)));
