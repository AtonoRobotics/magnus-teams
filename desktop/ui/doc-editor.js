// Purpose-built document editor modal for co-edited shared project files
// (coedit.js), personal library text files (app-files.js), and assistant drafts
// (message-controls.js). Every Save writes to a real server route, and asking
// Magnus sends through the real conversation composer.
"use strict";

const DocEditor = (() => {
  const escHtml = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  /**
   * Open the document editor modal.
   * onSave may resolve to the text the document holds now (a save merged
   * with changes made since): the editor then shows that text.
   * @param {{ title?: string, content?: string, onSave?: (text: string) => Promise<any>, onAsk?: (prompt: string, text: string) => void }} [o]
   */
  function open(o = {}) {
    if (typeof document === "undefined") return null;
    const existing = document.querySelector(".doc-editor-dialog");
    if (existing) existing.remove();

    const title = String(o.title || "Document");
    let docText = String(o.content || "");
    let savedText = docText;
    let saving = false;

    const d = document.createElement("dialog");
    d.className = "doc-editor-dialog";
    d.setAttribute("aria-label", `Edit ${title}`);

    const statusLabel = () => {
      if (saving) return "Saving…";
      if (docText !== savedText) return "Unsaved changes";
      return typeof o.onSave === "function" ? "Saved" : "Draft";
    };

    const syncStatus = () => {
      const chip = d.querySelector("[data-doc-status]");
      if (chip) chip.textContent = statusLabel();
      const saveBtn = /** @type {?HTMLButtonElement} */ (d.querySelector("[data-doc-save]"));
      if (saveBtn) saveBtn.disabled = saving;
    };

    d.innerHTML = `<div class="de-shell">
      <header class="de-head">
        <div class="row"><strong class="de-title">${escHtml(title)}</strong><span class="chip" data-doc-status>${escHtml(statusLabel())}</span></div>
        <div class="row">
          <button type="button" class="small" data-doc-copy>Copy</button>
          ${typeof o.onSave === "function" ? `<button type="button" class="small primary" data-doc-save>Save</button>` : ""}
          <button type="button" class="small" data-doc-close aria-label="Close editor">Close</button>
        </div>
      </header>
      <div class="de-body">
        <textarea class="de-editor" data-doc-editor aria-label="Document content">${escHtml(docText)}</textarea>
      </div>
      ${typeof o.onAsk === "function" ? `<form class="de-ask" data-doc-ask>
        <input type="text" data-doc-prompt placeholder="Ask Magnus in chat to revise this draft…" aria-label="Ask Magnus in chat">
        <button type="submit" class="small primary">Ask in chat</button>
      </form>` : ""}
    </div>`;

    const ed = /** @type {?HTMLTextAreaElement} */ (d.querySelector("[data-doc-editor]"));
    const syncEditor = () => { if (ed) docText = ed.value; };

    const doSave = async () => {
      if (typeof o.onSave !== "function" || saving) return;
      syncEditor();
      saving = true;
      syncStatus();
      try {
        const now = await o.onSave(docText);
        if (typeof now === "string") { docText = now; if (ed) ed.value = now; }
        savedText = docText;
        if (typeof toast === "function") toast("Saved.");
      } catch (err) {
        if (typeof toast === "function") toast(/** @type {Error} */ (err).message);
      } finally {
        saving = false;
        syncStatus();
      }
    };

    d.addEventListener("input", e => {
      if (e.target === ed) { syncEditor(); syncStatus(); }
    });

    d.addEventListener("submit", e => {
      const askForm = /** @type {HTMLElement} */ (e.target).closest?.("[data-doc-ask]");
      if (!askForm || typeof o.onAsk !== "function") return;
      e.preventDefault();
      syncEditor();
      const inp = /** @type {?HTMLInputElement} */ (d.querySelector("[data-doc-prompt]"));
      const req = (inp?.value || "").trim();
      if (!req) return;
      d.close();
      o.onAsk(req, docText);
    });

    d.addEventListener("click", async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      if (t === d || t.closest?.("[data-doc-close]")) { d.close(); return; }
      if (t.closest?.("[data-doc-copy]")) {
        syncEditor();
        if (typeof copyText === "function") await copyText(docText);
        if (typeof toast === "function") toast("Copied.");
        return;
      }
      if (t.closest?.("[data-doc-save]")) await doSave();
    });

    d.addEventListener("keydown", e => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s" && typeof o.onSave === "function") {
        e.preventDefault();
        doSave();
      }
    });

    d.addEventListener("close", () => d.remove());
    document.body.append(d);
    d.showModal();
    ed?.focus?.();
    return d;
  }

  const api = { open };
  if (typeof globalThis !== "undefined") globalThis.DocEditor = api;
  return api;
})();
