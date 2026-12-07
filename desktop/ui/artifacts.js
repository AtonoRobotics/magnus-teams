// Artifacts: the files Magnus makes and keeps for the person. The list,
// one artifact drawn as the page it prints as (ArtifactRender), the same in
// the panel beside a chat, and the cards an answer shows for the artifacts
// its run made or changed, which open it there. A document is edited where
// it is shown; edits are made on the version opened, one made on an older
// version merges on the server, and one that conflicts is not saved. An
// Office file is drawn from its file's parts and saved as a new file of its
// kind: a Word document (WordDoc), a spreadsheet (SheetDoc), a presentation
// (SlideDoc), a PDF Magnus wrote by its document (WordDoc). A Markdown file
// is its text. A web page, drawing, CSV table, image, or a PDF the person
// added, is shown as it is, and Magnus changes it
// (decisions/2026-12-06-magnus-writes-its-files.md).
"use strict";

/** @typedef {{ id: string, title: string, kind: string, format: "docx"|"xlsx"|"pptx"|"pdf"|"html"|"svg"|"png"|"jpg"|"csv"|"md", version: number, made: string, changed: string, shared?: boolean, owner?: string }} Artifact */
/** @typedef {{ word?: Word, sheet?: Workbook, slides?: Deck, text?: string, file?: string, media_type?: string }} ArtifactVersion a version as the server draws it: an Office file's parts, a text file's text, or a PDF's or image's file in base64 */
/** @typedef {{ id: string, title: string, version: number }} ArtifactCard */

const Artifacts = (() => {
  /** Each kind of Office file, by the key the server sends its parts under. */
  const OFFICE = /** @type {Record<"word"|"sheet"|"slides"|"pdf", { page: (p: any, title: string) => string, read: (body: HTMLElement, before: any) => any, plain: (p: any) => string, act?: (doc: Document, key: string) => boolean }>} */ ({ word: WordDoc, sheet: SheetDoc, slides: SlideDoc, pdf: WordDoc });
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
  const pageOf = (v, title, printing, format = "md") => { const k = kindOf(v); return k ? OFFICE[k].page(v[k], title) : SHOWN.has(format) ? pageAsItIs(v, title, format) : pageOfText(v, printing); };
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
  /**
   * A file shown as it is, in a frame whose scripts are off: a web page as
   * written, a drawing or image on its own, a CSV table as a grid.
   * @param {ArtifactVersion} v @param {string} title @param {string} format
   */
  const pageAsItIs = (v, title, format) => {
    if (format === "html") return String(v.text || "");
    if (format === "csv") return SheetDoc.page({ sheets: [{ name: title, rows: csvRows(String(v.text || "")) }] }, title);
    const body = format === "svg" ? `<div class="shown">${String(v.text || "")}</div>`
      : `<div class="shown"><img alt="${esc(title)}" src="data:${esc(v.media_type || "image/png")};base64,${esc(v.file || "")}"></div>`;
    return `<!doctype html><html><head><meta charset="utf-8"><title>${esc(title)}</title><style>body{margin:0;padding:16px;background:#fff}.shown svg,.shown img{max-width:100%;height:auto;display:block;margin:0 auto}</style></head><body>${body}</body></html>`;
  };
  /** @param {ArtifactVersion} v @param {boolean} [printing] */
  const pageOfText = (v, printing) => printing ? ArtifactRender.documentOf(String(v.text || ""), fontCss(), undefined, "light") : ArtifactRender.documentOf(String(v.text || ""), fontCss(), ...look());

  /** Prints the drawn page: the system's dialog saves it as a PDF too. @param {ArtifactVersion} v @param {string} title @param {string} format */
  function print(v, title, format) {
    const f = document.createElement("iframe");
    f.style.cssText = "position:fixed;width:0;height:0;border:0";
    f.srcdoc = pageOf(v, title, true, format);
    f.onload = () => { f.contentWindow?.print(); setTimeout(() => f.remove(), 60000); };
    document.body.append(f);
  }

  /** Its words, for the clipboard. @param {ArtifactVersion} v */
  const wordsOf = v => { const k = kindOf(v); return k ? OFFICE[k].plain(v[k]) : v.file ? "" : String(v.text || ""); };
  /** Whether it has words to copy: not an image or a PDF the person added. @param {ArtifactVersion} v */
  const hasWords = v => !v.file;

  /** Who made it and which version, in one line. @param {Artifact} a */
  const metaOf = a => `${a.owner ? `Shared by ${esc(a.owner)} · ` : a.shared ? "Shared · " : ""}Changed ${esc(new Date(a.changed).toLocaleString())}`;

  /**
   * What a person can do with it, the same on the page and in the panel:
   * Edit, then the rest as short text links, so the document has the room;
   * its versions to step through, and the formatting bar for editing.
   * @param {Artifact} a @param {string} extra @param {ArtifactVersion} v
   */
  const actions = (a, extra, v) => {
    const shown = !editable(a, v);
    const more = [...(hasWords(v) ? [["copy", "Copy", "Copy its text"]] : []), ["ask", "Ask Magnus", "Ask Magnus about it"], ...(v.file && a.format === "pdf" ? [] : [["print", "Print", "Print or save as PDF"]]), ["download", "Download", `Download ${FILE_NAMES[a.format] || FILE_NAMES.docx}`], ...(a.owner ? [] : [["delete", "Delete", "Delete"]])]
      .map(([k, l, full]) => `<button type="button" class="link small" data-art="${k}" aria-label="${full}" data-tooltip="${full}">${l}</button>`).join("");
    return `<div class="row small art-actions"><button type="button" class="primary small" data-art="edit"${shown ? " hidden" : ""}>Edit</button><button type="button" class="primary small" data-art="save" hidden>Save</button><button type="button" class="small" data-art="cancel" hidden>Cancel</button><button type="button" class="small" data-art="restore" hidden>Restore this version</button>${more}${extra}<span class="art-versions"><button type="button" class="link small" data-art="older" aria-label="Older version" data-tooltip="Older version">‹</button><span data-art-shown>Version ${a.version} of ${a.version}</span><button type="button" class="link small" data-art="newer" aria-label="Newer version" data-tooltip="Newer version" disabled>›</button></span></div>${shown ? "" : ArtifactFormat.html(barOf(a))}`;
  };

  /** The page itself, in a frame whose scripts are off; the source box is for a Markdown file with charts or tables of data, whose blocks only its text can change. @param {Artifact} a */
  const frameOf = a => `<iframe class="composed" sandbox="allow-same-origin" title="${esc(a.title)}" data-sized=""></iframe><textarea class="art-source" aria-label="${esc(a.title)}: its text" hidden></textarea>`;

  /** A Markdown file's edited page back as its text, without the controls drawn on it. @param {Document} doc */
  function markdownOf(doc) {
    const body = /** @type {HTMLElement} */ (doc.body.cloneNode(true));
    for (const x of body.querySelectorAll('button, script, style, select, textarea, input:not([type="checkbox"]), [aria-hidden="true"]')) x.remove();
    return String(RichText.htmlToMarkdown(body.innerHTML) ?? body.textContent ?? "").trim();
  }

  /**
   * Draws the page into its frame and wires the actions. Edit makes the page
   * itself editable where it is, in the panel or on the page, not in a
   * window of its own (owner, 2026-12-06). An Office file is read back
   * into its parts and saved as a new file of its kind; a Markdown file with magnus-ui
   * blocks is edited as its text, in the same place.
   * @param {HTMLElement} root @param {string} id @param {Artifact} a @param {ArtifactVersion} current
   * @param {{ reopen: () => void, gone: () => void }} after what follows a save and a delete
   */
  function wire(root, id, a, current, after) {
    const frame = /** @type {HTMLIFrameElement} */ (root.querySelector("iframe.composed"));
    const source = /** @type {HTMLTextAreaElement} */ (root.querySelector("textarea.art-source"));
    frame.onload = () => sizeComposedFrame(frame);
    const shown = !editable(a, current);
    /** Draws a version: a PDF the person added in the viewer the app's files use, anything else in the frame. @param {ArtifactVersion} v */
    const draw = v => {
      root.querySelector(".pdf-view")?.remove();
      const viewer = a.format === "pdf" && !!v.file;
      frame.hidden = viewer;
      if (viewer) frame.after(pdfView(`${a.title}.pdf`, `data:application/pdf;base64,${v.file || ""}`));
      else frame.srcdoc = pageOf(v, a.title, false, a.format);
    };
    draw(current);
    const slug = (a.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "artifact");
    const btn = (/** @type {string} */ k) => /** @type {HTMLButtonElement} */ (root.querySelector(`[data-art="${k}"]`));
    const act = (/** @type {string} */ k, /** @type {() => void} */ f) => btn(k)?.addEventListener("click", f);
    const text = String(current.text || "");
    const kind = kindOf(current);
    const blocks = !kind && typeof UiSpec !== "undefined" && UiSpec.split(text).some((/** @type {{kind: string}} */ p) => p.kind === "ui");
    /** What the page holds now, in the form it is saved in. @returns {ArtifactVersion} */
    const edited = () => {
      if (blocks) return { text: source.value };
      const body = /** @type {Document} */ (frame.contentDocument).body;
      return kind ? { [kind]: OFFICE[kind].read(body, current[kind]) } : { text: markdownOf(/** @type {Document} */ (frame.contentDocument)) };
    };
    // Each save is made on the version the one before it left, so a
    // person's own saves never conflict.
    let base = a.version, editing = false, before = "", at = a.version;
    if (!shown) ArtifactFormat.wire(root, frame, kind && OFFICE[kind].act);
    const versions = /** @type {HTMLElement|null} */ (root.querySelector(".art-versions"));
    const mode = (/** @type {boolean} */ on) => {
      editing = on;
      btn("edit").hidden = on; btn("save").hidden = !on; btn("cancel").hidden = !on;
      if (versions) versions.hidden = on;
      ArtifactFormat.show(root, on && !blocks);
      frame.classList?.toggle("editing", on && !blocks);
      if (blocks) { source.hidden = !on; frame.hidden = on; }
    };
    const start = () => {
      if (blocks) { source.value = text; mode(true); source.focus?.(); return; }
      const doc = frame.contentDocument;
      if (!doc?.body) return;
      before = JSON.stringify(edited());
      doc.designMode = "on";
      mode(true);
      doc.body.focus?.();
    };
    const stop = () => { const doc = frame.contentDocument; if (doc) doc.designMode = "off"; mode(false); };
    const save = async () => {
      if (!editing) return;
      const next = edited();
      if (blocks ? next.text === text : JSON.stringify(next) === before) { stop(); return; }
      let r;
      try { r = await Server.artifacts.write(id, { base, ...next }); }
      catch (e) {
        toast(e.status === 409 ? "Someone changed the same parts since you started, so this save did not land. Your changes stay here: copy what you need, then Cancel to see the latest version." : e.message);
        return;
      }
      base = r.version; current = next;
      stop();
      toast(r.merged ? `Merged with changes made since, as version ${r.version}.` : "Saved.");
      after.reopen();
    };
    // Its versions, as Claude steps through an artifact's: an earlier one is
    // shown as it was, and Restore makes it the newest.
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
      if (label) label.textContent = `Version ${n} of ${a.version}`;
      btn("older").disabled = n <= 1; btn("newer").disabled = n >= a.version;
      btn("restore").hidden = n === a.version; btn("edit").hidden = shown || n !== a.version;
    };
    if (btn("older")) btn("older").disabled = a.version <= 1;
    act("older", () => showVersion(at - 1));
    act("newer", () => showVersion(at + 1));
    const shownVersion = () => at === a.version ? current : older;
    act("restore", async () => {
      try { const r = await Server.artifacts.write(id, { base, ...older }); toast(`Version ${at} restored, as version ${r.version}.`); after.reopen(); }
      catch (e) { toast(e.status === 409 ? "It changed since you opened it: open it again to restore from the latest." : e.message); }
    });
    act("copy", async () => { await copyText(wordsOf(shownVersion())); toast("Copied."); });
    act("edit", start);
    act("save", save);
    act("cancel", () => { stop(); draw(current); });
    root.addEventListener("keydown", (/** @type {KeyboardEvent} */ e) => { if (editing && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); save(); } });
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
    main.innerHTML = `<div class="libpage"><header class="lhead"><div><h1>${esc(a.title)}</h1><p>${metaOf(a)}</p></div>
      ${actions(a, `<a class="small" href="#/artifacts">All artifacts</a>`, versionOf(got))}</header>
      ${frameOf(a)}</div>`;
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
      body: `<p class="small muted">${metaOf(a)}</p>${actions(a, "", versionOf(got))}${frameOf(a)}`,
      after: (/** @type {HTMLElement} */ el) => wire(el, id, a, versionOf(got), {
        reopen: () => { if (Panel.what === `artifact:${id}`) drawPanel(); },
        gone: () => { if (Panel.what === `artifact:${id}`) closePanel(true); },
      }),
    };
  }

  return { showList, show, view, cards };
})();

route(/^#\/artifacts$/, main => Artifacts.showList(main));
route(/^#\/artifact\/([^/]+)$/, (main, id) => Artifacts.show(main, decodeURIComponent(id)));
