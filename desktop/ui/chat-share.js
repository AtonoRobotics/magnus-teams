// Share one of the person's own chats (decisions/2026-11-28-share-a-chat.md).
// It goes into the shared project its project became, for that project's
// members, or on its own to the people picked, who see that chat and nothing
// else of the project. Before it goes, the answers in it that used the
// person's private data are listed with the apps they came from, and the
// person shares them too or leaves them out. The chat then moves: it leaves
// their own list and carries on in its shared place, where only they open it
// to more people (anyone else adding someone asks them first).
"use strict";

const ChatShare = (() => {
  /** Where a shared chat lives. @param {{workspace: string, channel: string}} at */
  const href = at => typeof sharedHref === "function" ? sharedHref(at.workspace, { kind: "channel", id: at.channel }) : `#/shared/${enc(at.workspace)}`;

  /**
   * The dialog's markup.
   * @param {{id: string, name: string}[]} people
   * @param {{project?: ?{id: string, name: string}, private_answers?: {id: string, excerpt: string, apps: string[]}[]}} preview
   * @param {string} title
   */
  function dialogHtml(people, preview, title) {
    const project = preview.project;
    const privateAnswers = preview.private_answers || [];
    const where = project
      ? `<fieldset class="share-fieldset"><legend class="small">Share with</legend>
          <label class="room-pick small"><input type="radio" name="where" value="project" checked> Everyone in ${esc(project.name)}</label>
          <label class="room-pick small"><input type="radio" name="where" value="people"> Only the people I pick</label></fieldset>`
      : "";
    const picks = people.length
      ? `<div class="share-pick-list" role="group" aria-label="People on this server" data-chat-share-people${project ? " hidden" : ""}>${people.map(p => `<label class="room-pick small"><input type="checkbox" name="person" value="${esc(p.id)}"> ${esc(p.name)}</label>`).join("")}</div>`
      : project ? "" : `<p class="empty">There is no one else on this server yet.</p>`;
    const n = privateAnswers.length;
    const privacy = n
      ? `<fieldset class="share-fieldset" data-chat-share-private><legend class="small">${n === 1 ? "One answer" : `${n} answers`} used your private data</legend>
          <ul class="share-private-list small">${privateAnswers.map(a => `<li><span class="faint">${esc(a.apps.join(", "))}:</span> ${esc(a.excerpt)}</li>`).join("")}</ul>
          <label class="room-pick small"><input type="radio" name="private" value="out" checked> Leave ${n === 1 ? "it" : "them"} out</label>
          <label class="room-pick small"><input type="radio" name="private" value="all"> Share ${n === 1 ? "it" : "them"} too</label></fieldset>`
      : "";
    return `<form method="dialog" class="share-form">
      <div class="share-dialog-head"><h2>Share ${esc(title || "this chat")}</h2><button type="button" class="icon-btn" data-share-close aria-label="Close">${icon("close")}</button></div>
      ${where}${picks}${privacy}
      <p class="small muted">The chat moves there and carries on with them. Only you can add more people to it.</p>
      <div class="row share-actions"><button type="button" data-share-close>Cancel</button><button type="submit" class="primary" data-share-go${project ? "" : " disabled"}>Share</button></div>
    </form>`;
  }

  /**
   * What the form asks for.
   * @param {HTMLElement} d
   * @returns {{people: string[], into_project: boolean, leave_out: boolean}}
   */
  function choice(d) {
    const into = /** @type {?HTMLInputElement} */ (d.querySelector('input[name="where"]:checked'))?.value === "project";
    const people = into ? [] : [...d.querySelectorAll('input[name="person"]:checked')].map(el => /** @type {HTMLInputElement} */ (el).value);
    const leave = /** @type {?HTMLInputElement} */ (d.querySelector('input[name="private"]:checked'))?.value !== "all";
    return { people, into_project: into, leave_out: leave };
  }

  /** Open the dialog for one of the person's chats. @param {string} thread @param {string} title */
  async function open(thread, title) {
    const [preview, directory] = await Promise.all([
      Server.chat.sharePreview(thread),
      Server.directory().catch(() => ({ people: [] })),
    ]);
    if (preview?.shared_to) { location.hash = href(preview.shared_to); return; }
    const people = (Array.isArray(directory) ? directory : directory?.people || []).filter(p => p.id && p.id !== App.me?.id);
    const d = document.createElement("dialog");
    d.className = "share-dialog";
    d.setAttribute("aria-label", `Share ${title || "this chat"}`);
    d.innerHTML = dialogHtml(people, preview || {}, title);
    const go = /** @type {HTMLButtonElement} */ ($("[data-share-go]", d));
    const list = /** @type {?HTMLElement} */ ($("[data-chat-share-people]", d));
    const ready = () => {
      const c = choice(d);
      if (list) list.hidden = c.into_project;
      go.disabled = !c.into_project && !c.people.length;
    };
    d.addEventListener("change", ready);
    d.addEventListener("click", e => { if (e.target === d || /** @type {HTMLElement} */ (e.target).closest("[data-share-close]")) d.close(); });
    $("form", d)?.addEventListener("submit", async e => {
      e.preventDefault();
      go.disabled = true;
      try {
        const at = await Server.chat.share(thread, choice(d));
        d.close();
        if (typeof refresh === "function") await refresh().catch(() => {});
        location.hash = href(at);
      } catch (err) {
        toast(err.message);
        ready();
      }
    });
    d.addEventListener("close", () => d.remove());
    document.body.append(d);
    d.showModal();
  }

  return { open, dialogHtml, choice, href };
})();
