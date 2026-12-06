// Artifacts: the documents Magnus makes and keeps for the person. The list,
// one artifact drawn as the page it prints as (ArtifactRender), the same in
// the panel beside a chat, and the cards an answer shows for the artifacts
// its run made or changed, which open it there. Edits are
// made on the version opened; one made on an older version merges on the
// server, and one that conflicts is reopened on what is there now.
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
  const metaOf = a => `${a.owner ? `Shared by ${esc(a.owner)} · ` : a.shared ? "Shared · " : ""}Version ${a.version} · changed ${esc(new Date(a.changed).toLocaleString())}`;

  /** What a person can do with it, the same on the page and in the panel. @param {Artifact} a @param {string} extra */
  const actions = (a, extra) => `<div class="row small"><button type="button" class="primary small" data-art="edit">Edit</button><button type="button" class="small" data-art="ask">Ask Magnus</button><button type="button" class="small" data-art="print">Print or save as PDF</button><button type="button" class="small" data-art="docx">Download Word</button><button type="button" class="small" data-art="md">Download Markdown</button>${a.owner ? "" : `<button type="button" class="link small" data-art="delete">Delete</button>`}${extra}</div>`;

  /** The page itself, in a frame whose scripts are off. @param {Artifact} a */
  const frameOf = a => `<iframe class="composed" sandbox="allow-same-origin" title="${esc(a.title)}" data-sized=""></iframe>`;

  /**
   * Draws the page into its frame and wires the actions.
   * @param {HTMLElement} root @param {string} id @param {Artifact} a @param {string} text
   * @param {{ reopen: () => void, gone: () => void }} after what follows a save and a delete
   */
  function wire(root, id, a, text, after) {
    const frame = /** @type {HTMLIFrameElement} */ (root.querySelector("iframe.composed"));
    frame.onload = () => sizeComposedFrame(frame);
    frame.srcdoc = pageOf(text);
    const slug = (a.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "artifact");
    const act = (/** @type {string} */ k, /** @type {() => void} */ f) => root.querySelector(`[data-art="${k}"]`)?.addEventListener("click", f);
    // The version the editor's text was made on: each save lands on the one
    // before it, so a person's own saves never conflict. A merged save puts
    // the merged text in the editor, made on the version it became.
    let base = a.version;
    act("edit", () => DocEditor.open({
      title: a.title,
      content: text,
      onSave: async next => {
        let r;
        try { r = await Server.artifacts.write(id, { base, text: next }); }
        catch (e) {
          if (e.status !== 409) throw e;
          throw new Error("Someone changed the same parts since you opened it, so this save did not land. Your text stays here: copy what you need, then close and edit the latest version.");
        }
        base = r.version;
        after.reopen();
        if (!r.merged) return undefined;
        toast(`Merged with changes made since, as version ${r.version}.`);
        return String((await Server.artifacts.get(id)).text || "");
      },
      onAsk: prompt => { location.hash = "#/chat/new"; setTimeout(() => { const box = $("#msg"); if (box) { box.value = `About artifact ${id}: ${prompt}`; box.dispatchEvent(new Event("input", { bubbles: true })); } }, 0); },
    }));
    act("ask", () => { location.hash = "#/chat/new"; setTimeout(() => { const box = $("#msg"); if (box) { box.value = `About artifact ${id} ("${a.title}"): `; box.dispatchEvent(new Event("input", { bubbles: true })); box.focus(); } }, 0); });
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
