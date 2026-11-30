// Shared Knowledge on a shared project's home (#/shared/:ws): durable facts
// the project's members and their Magnuses rely on. Curators (the project's
// owner) and an entry's own author/owner may correct or retire it; any
// collaborator may add an entry or flag one that looks stale.
"use strict";

const SharedKnowledge = (() => {
  const TYPES = ["decision", "definition", "person", "system", "client", "process"];

  /**
   * Render a single shared knowledge entry.
   * @param {{ id: string, kind: string, statement: string, source: string, weight: string, author: string, owner: string, thread: ?string, reviewed_at: string, relations?: Array<{ kind: string, to: string }>, flags?: Array<{ by: string, why: string }> }} k
   * @param {Array<{ id: string, statement: string }>} all
   * @param {(id: string) => string} name
   * @param {boolean} mayEditEntry
   * @param {boolean} mayFlag
   */
  function entryHtml(k, all, name, mayEditEntry, mayFlag = true) {
    const rel = (k.relations || []).map(r => `${esc(r.kind.replaceAll("_", " "))} “${esc(all.find(e => e.id === r.to)?.statement || r.to)}”`).join("; ");
    const flags = (k.flags || []).map(f => `<div class="small bad">Flagged by ${esc(name(f.by))}: ${esc(f.why)}</div>`).join("");
    const from = k.thread ? " · from a thread" : "";
    return `<li data-entry="${esc(k.id)}"><div class="shared-kb-head"><span class="chip">${esc(k.kind)}</span><span class="grow">${esc(k.statement)}</span>${mayEditEntry ? `<button type="button" class="link" data-entry-correct>Correct</button><button type="button" class="link" data-entry-retire>Retire</button>` : ""}${mayFlag ? `<button type="button" class="link" data-entry-flag>Flag</button>` : ""}</div>
      <div class="small faint">Source: ${esc(k.source)}${k.weight === "outside" ? " (from outside the workspace: weigh it accordingly)" : ""} · added by ${esc(name(k.author))} · owner ${esc(name(k.owner))} · reviewed ${esc(when(k.reviewed_at))}${from}</div>${rel ? `<div class="small">${rel}</div>` : ""}${flags}</li>`;
  }

  /**
   * Render the Shared Knowledge section for a shared project's home page.
   * @param {SharedHome} home
   * @param {any[]} entries
   */
  function sectionHtml(home, entries = []) {
    const edit = home.role !== "guest";
    const owner = typeof isSharedOwner === "function" ? isSharedOwner(home) : home.role === "owner";
    const nameOf = id => (typeof speakerName === "function" ? speakerName(home, id) : id);
    const types = [...new Set([...TYPES, ...entries.map(k => k.kind).filter(Boolean)])];
    const agent = home.agent?.name || "Magnus";
    const mayEdit = k => owner || (edit && [k.author, k.owner, k.edited_by].filter(Boolean).every(w => w === home.me));
    return `<section class="project-sec" data-shared-knowledge>
      <div class="spread"><h2>Knowledge</h2>${entries.length ? `<button type="button" class="link small" data-kb-export>Export</button>` : ""}</div>
      ${entries.length ? `<ul class="shared-kb">${entries.map(k => entryHtml(k, entries, nameOf, mayEdit(k), edit)).join("")}</ul>` : `<p class="small muted">Nothing recorded yet. ${esc(agent)} adds what it learns here, and you can too.</p>`}
      ${edit ? `<form data-new-entry class="shared-kb-new"><div class="row small"><select aria-label="Type">${types.map(t => `<option>${esc(t)}</option>`).join("")}</select></div><textarea rows="2" placeholder="Something the project should know" aria-label="Statement"></textarea><div class="row"><button type="submit" class="primary">Add</button></div></form>` : ""}
    </section>`;
  }

  /**
   * Handle submit Events inside a Shared Knowledge section.
   * @param {SubmitEvent} e @param {string} ws @param {() => Promise<any>|any} redraw
   * @returns {Promise<boolean>}
   */
  async function onSubmit(e, ws, redraw) {
    const f = /** @type {HTMLElement} */ (e.target);
    if (f.matches?.("[data-new-entry]")) {
      e.preventDefault();
      const statement = /** @type {?HTMLTextAreaElement} */ ($("textarea", f))?.value.trim();
      if (!statement) return true;
      try {
        await Server.workspaces.addKnowledge(ws, { statement, kind: /** @type {?HTMLSelectElement} */ ($("select", f))?.value || undefined });
        await redraw();
      } catch (err) { toast(err.message); }
      return true;
    }
    if (f.matches?.("[data-entry-fix]")) {
      e.preventDefault();
      const statement = /** @type {?HTMLInputElement} */ ($("input", f))?.value.trim();
      const id = f.closest("[data-entry]")?.getAttribute("data-entry") || "";
      if (!statement || !id) return true;
      try {
        await Server.workspaces.correctKnowledge(ws, id, statement);
        toast("Corrected.");
        await redraw();
      } catch (err) { toast(err.message); }
      return true;
    }
    return false;
  }

  /**
   * Handle click Events inside a Shared Knowledge section.
   * @param {MouseEvent} e @param {string} ws @param {any[]} entries @param {() => Promise<any>|any} redraw
   * @returns {Promise<boolean>}
   */
  async function onClick(e, ws, entries, redraw) {
    const t = /** @type {HTMLElement} */ (e.target);
    if (t.closest?.("[data-kb-export]")) {
      try { await Magnus.download(`/v1/workspaces/${enc(ws)}/knowledge/export`, "knowledge.json"); } catch (err) { toast(err.message); }
      return true;
    }
    const li = /** @type {?HTMLElement} */ (t.closest?.("[data-entry]"));
    const id = li?.dataset.entry;
    if (!li || !id) return false;
    try {
      if (t.closest("[data-entry-flag]")) {
        const why = await askText("What is wrong with it?", "Describe what should be corrected", "Flag");
        if (why) { await Server.workspaces.flagKnowledge(ws, id, why); toast("Flagged."); await redraw(); }
        return true;
      }
      if (t.closest("[data-entry-correct]")) {
        const was = (entries || []).find(x => x.id === id)?.statement || "";
        paint($(".shared-kb-head .grow", li), `<form data-entry-fix class="row"><input aria-label="Corrected statement" value="${esc(was)}"><button type="submit" class="primary">Save</button></form>`);
        /** @type {?HTMLInputElement} */ ($("[data-entry-fix] input", li))?.focus();
        return true;
      }
      if (t.closest("[data-entry-retire]")) {
        if (await ask("Retire this entry?", "Retire")) { await Server.workspaces.retireKnowledge(ws, id); await redraw(); }
        return true;
      }
    } catch (err) { toast(err.message); return true; }
    return false;
  }

  return { TYPES, entryHtml, sectionHtml, onSubmit, onClick };
})();
