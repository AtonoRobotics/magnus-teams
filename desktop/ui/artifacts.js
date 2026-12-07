// Artifacts: the documents Magnus makes and keeps for the person. The list,
// one artifact drawn as the page it prints as (ArtifactRender), the same in
// the panel beside a chat, and the cards an answer shows for the artifacts
// its run made or changed, which open it there. A document is edited where
// it is shown; edits are made on the version opened, one made on an older
// version merges on the server, and one that conflicts is not saved.
"use strict";

/** @typedef {{ id: string, title: string, kind: string, version: number, made: string, changed: string, shared?: boolean, owner?: string }} Artifact */
/** @typedef {{ id: string, title: string, version: number }} ArtifactCard */

const Artifacts = (() => {
  /** One line that opens an artifact; `beside` opens it in the panel by the chat. @param {string} id @param {string} title @param {string} meta @param {boolean} [beside] */
  const line = (id, title, meta, beside) => `<div class="answer-work-line" data-work-state="done"><a class="answer-work-main" href="#/artifact/${enc(id)}"${beside ? ` data-open="artifact:${esc(id)}"` : ""}><span class="step-mark">▤</span><span class="answer-work-summary">${esc(title)}</span><span class="answer-work-meta">${esc(meta)}</span></a></div>`;

  /** The cards for an answer's or a result's artifacts. @param {ArtifactCard[]|undefined} list */
  const cards = list => (list || []).map(a => line(a.id, a.title, `Version ${a.version} · Open`, true)).join("");

  /** @param {HTMLElement} main */
  async function showList(main) {
    main.innerHTML = `<div class="libpage"><header class="lhead"><div><h1>Artifacts</h1><p>Documents Magnus made for you, and those shared with you. Open one to read, edit, print or download it.</p></div></header><div data-artifact-list><p class="small faint">Loading…</p></div></div>`;
    const list = /** @type {HTMLElement} */ (main.querySelector("[data-artifact-list]"));
    try {
      /** @type {{ artifacts: Artifact[] }} */
      const { artifacts } = await Server.artifacts.list();
      list.innerHTML = artifacts.length ? artifacts.map(a => line(a.id, a.title, `${a.owner ? `Shared by ${a.owner} · ` : a.shared ? "Shared · " : ""}Version ${a.version} · ${new Date(a.changed).toLocaleDateString()}`)).join("")
        : `<p class="small faint">None yet. Ask Magnus for a document, a report or a plan, and it is kept here.</p>`;
    } catch (e) { list.innerHTML = `<p class="small bad">${esc(e.message)}</p>`; }
  }

  /** The page as Compose draws it, in a frame whose scripts are off. @param {string} text */
  const pageOf = text => ArtifactRender.documentOf(text, fontCss(), ...look());

  /** Prints the drawn page: the system's dialog saves it as a PDF too. @param {string} text */
  function print(text) {
    const f = document.createElement("iframe");
    f.style.cssText = "position:fixed;width:0;height:0;border:0";
    f.srcdoc = ArtifactRender.documentOf(text, fontCss(), undefined, "light");
    f.onload = () => { f.contentWindow?.print(); setTimeout(() => f.remove(), 60000); };
    document.body.append(f);
  }

  /** @param {string} name @param {string} text */
  function download(name, text) {
    const url = URL.createObjectURL(new Blob([text], { type: "text/markdown;charset=utf-8" }));
    const a = Object.assign(document.createElement("a"), { href: url, download: name });
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  /** Who made it and which version, in one line. @param {Artifact} a */
  const metaOf = a => `${a.owner ? `Shared by ${esc(a.owner)} · ` : a.shared ? "Shared · " : ""}Changed ${esc(new Date(a.changed).toLocaleString())}`;

  /**
   * What a person can do with it, the same on the page and in the panel:
   * Edit, then the rest as short text links, so the document has the room;
   * its versions to step through, and the formatting bar for editing.
   * @param {Artifact} a @param {string} extra
   */
  const actions = (a, extra) => {
    const more = [["copy", "Copy", "Copy its text"], ["ask", "Ask Magnus", "Ask Magnus about it"], ["print", "Print", "Print or save as PDF"], ["docx", "Word", "Download Word"], ["md", "Markdown", "Download Markdown"], ...(a.owner ? [] : [["delete", "Delete", "Delete"]])]
      .map(([k, l, full]) => `<button type="button" class="link small" data-art="${k}" aria-label="${full}" data-tooltip="${full}">${l}</button>`).join("");
    return `<div class="row small art-actions"><button type="button" class="primary small" data-art="edit">Edit</button><button type="button" class="primary small" data-art="save" hidden>Save</button><button type="button" class="small" data-art="cancel" hidden>Cancel</button><button type="button" class="small" data-art="restore" hidden>Restore this version</button>${more}${extra}<span class="art-versions"><button type="button" class="link small" data-art="older" aria-label="Older version" data-tooltip="Older version">‹</button><span data-art-shown>Version ${a.version} of ${a.version}</span><button type="button" class="link small" data-art="newer" aria-label="Newer version" data-tooltip="Newer version" disabled>›</button></span></div>${ArtifactFormat.html()}`;
  };

  /** The page itself, in a frame whose scripts are off; the source box is for a document with charts or tables of data, whose blocks only its text can change. @param {Artifact} a */
  const frameOf = a => `<iframe class="composed" sandbox="allow-same-origin" title="${esc(a.title)}" data-sized=""></iframe><textarea class="art-source" aria-label="${esc(a.title)}: its text" hidden></textarea>`;

  /** The edited page back as Markdown, without the controls drawn on it. @param {Document} doc */
  function markdownOf(doc) {
    const body = /** @type {HTMLElement} */ (doc.body.cloneNode(true));
    for (const x of body.querySelectorAll('button, script, style, select, textarea, input:not([type="checkbox"]), [aria-hidden="true"]')) x.remove();
    return String(RichText.htmlToMarkdown(body.innerHTML) ?? body.textContent ?? "").trim();
  }

  /**
   * Draws the page into its frame and wires the actions. Edit makes the page
   * itself editable where it is, in the panel or on the page, not in a
   * window of its own (owner, 2026-12-06); a document with magnus-ui blocks
   * is edited as its text, in the same place.
   * @param {HTMLElement} root @param {string} id @param {Artifact} a @param {string} text
   * @param {{ reopen: () => void, gone: () => void }} after what follows a save and a delete
   */
  function wire(root, id, a, text, after) {
    const frame = /** @type {HTMLIFrameElement} */ (root.querySelector("iframe.composed"));
    const source = /** @type {HTMLTextAreaElement} */ (root.querySelector("textarea.art-source"));
    frame.onload = () => sizeComposedFrame(frame);
    frame.srcdoc = pageOf(text);
    const slug = (a.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "artifact");
    const btn = (/** @type {string} */ k) => /** @type {HTMLButtonElement} */ (root.querySelector(`[data-art="${k}"]`));
    const act = (/** @type {string} */ k, /** @type {() => void} */ f) => btn(k)?.addEventListener("click", f);
    const blocks = typeof UiSpec !== "undefined" && UiSpec.split(text).some((/** @type {{kind: string}} */ p) => p.kind === "ui");
    // Each save is made on the version the one before it left, so a
    // person's own saves never conflict.
    let base = a.version, editing = false, before = "", shown = a.version;
    ArtifactFormat.wire(root, frame);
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
      before = markdownOf(doc);
      doc.designMode = "on";
      mode(true);
      doc.body.focus?.();
    };
    const stop = () => { const doc = frame.contentDocument; if (doc) doc.designMode = "off"; mode(false); };
    const save = async () => {
      if (!editing) return;
      const next = blocks ? source.value : markdownOf(/** @type {Document} */ (frame.contentDocument));
      if (next === (blocks ? text : before)) { stop(); return; }
      let r;
      try { r = await Server.artifacts.write(id, { base, text: next }); }
      catch (e) {
        toast(e.status === 409 ? "Someone changed the same parts since you started, so this save did not land. Your changes stay here: copy what you need, then Cancel to see the latest version." : e.message);
        return;
      }
      base = r.version; text = next;
      stop();
      toast(r.merged ? `Merged with changes made since, as version ${r.version}.` : "Saved.");
      after.reopen();
    };
    // Its versions, as Claude steps through an artifact's: an earlier one is
    // shown as it was, and Restore makes it the newest.
    /** @type {string} */
    let older = "";
    const showVersion = async (/** @type {number} */ n) => {
      if (n < 1 || n > a.version) return;
      if (n === a.version) older = "";
      else {
        try { older = String((await Server.artifacts.version(id, n)).text || ""); }
        catch (e) { toast(e.status === 410 ? `Version ${n} is no longer kept.` : e.message); return; }
      }
      shown = n;
      frame.srcdoc = pageOf(n === a.version ? text : older);
      const label = root.querySelector("[data-art-shown]");
      if (label) label.textContent = `Version ${n} of ${a.version}`;
      btn("older").disabled = n <= 1; btn("newer").disabled = n >= a.version;
      btn("restore").hidden = n === a.version; btn("edit").hidden = n !== a.version;
    };
    if (btn("older")) btn("older").disabled = a.version <= 1;
    act("older", () => showVersion(shown - 1));
    act("newer", () => showVersion(shown + 1));
    act("restore", async () => {
      try { const r = await Server.artifacts.write(id, { base, text: older }); toast(`Version ${shown} restored, as version ${r.version}.`); after.reopen(); }
      catch (e) { toast(e.status === 409 ? "It changed since you opened it: open it again to restore from the latest." : e.message); }
    });
    act("copy", async () => { await copyText(shown === a.version ? text : older); toast("Copied."); });
    act("edit", start);
    act("save", save);
    act("cancel", () => { stop(); frame.srcdoc = pageOf(text); });
    root.addEventListener("keydown", (/** @type {KeyboardEvent} */ e) => { if (editing && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); save(); } });
    // Beside a chat, Ask Magnus writes in that chat's box; elsewhere it starts
    // one. The document is named by its title, as the person knows it; Magnus
    // finds it in their documents by that (owner, 2026-12-06).
    act("ask", () => {
      const fill = () => { const box = $("#msg"); if (box) { box.value = `About the document “${a.title}”: `; box.dispatchEvent(new Event("input", { bubbles: true })); box.focus(); } };
      if ($("#msg") && /^#\/chat\//.test(location.hash)) fill(); else { location.hash = "#/chat/new"; setTimeout(fill, 0); }
    });
    act("print", () => print(text));
    act("md", () => download(`${slug}.md`, text));
    act("docx", async () => { try { toast(`Saved ${await Magnus.download(`/v1/artifacts/${enc(id)}/docx`, `${slug}.docx`)}`); } catch (e) { toast(e.message); } });
    act("delete", async () => {
      if (!await ask(a.shared ? `Delete “${a.title}” and all its versions, for everyone it is shared with?` : `Delete “${a.title}” and all its versions?`, "Delete", true)) return;
      try { await Server.artifacts.remove(id); toast("Deleted."); after.gone(); } catch (e) { toast(e.message); }
    });
  }

  /** The Artifacts page's own view of one, as a whole page. @param {HTMLElement} main @param {string} id */
  async function show(main, id) {
    let got;
    try { got = await Server.artifacts.get(id); }
    catch (e) { main.innerHTML = `<div class="libpage"><p class="small bad">${esc(e.message)}</p><a href="#/artifacts">All artifacts</a></div>`; return; }
    /** @type {Artifact} */
    const a = got.artifact;
    main.innerHTML = `<div class="libpage"><header class="lhead"><div><h1>${esc(a.title)}</h1><p>${metaOf(a)}</p></div>
      ${actions(a, `<a class="small" href="#/artifacts">All artifacts</a>`)}</header>
      ${frameOf(a)}</div>`;
    wire(main, id, a, String(got.text || ""), { reopen: () => show(main, id), gone: () => { location.hash = "#/artifacts"; } });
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
      body: `<p class="small muted">${metaOf(a)}</p>${actions(a, "")}${frameOf(a)}`,
      after: (/** @type {HTMLElement} */ el) => wire(el, id, a, String(got.text || ""), {
        reopen: () => { if (Panel.what === `artifact:${id}`) drawPanel(); },
        gone: () => { if (Panel.what === `artifact:${id}`) closePanel(true); },
      }),
    };
  }

  return { showList, show, view, cards };
})();

route(/^#\/artifacts$/, main => Artifacts.showList(main));
route(/^#\/artifact\/([^/]+)$/, (main, id) => Artifacts.show(main, decodeURIComponent(id)));
