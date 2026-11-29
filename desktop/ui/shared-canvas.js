// Unified Shared Canvas adapter: surfaces Files, Project Settings, Tasks,
// Routines, and Knowledge natively in the single Canvas (#detail) when viewing
// a shared conversation.
"use strict";

const SharedCanvas = (() => {
  /**
   * Native Bento tiles for an active shared conversation.
   * Missions are retired; shared conversations stay quiet like private chat.
   */
  function boxes() {
    return [];
  }

  /** Context-aware Views popover entries when inside a shared conversation. */
  function dockItems(ws) {
    const base = `#/team/${enc(ws)}`;
    return [
      ["shared:files", `${base}/files`, "file", "Files"],
      ["shared:settings", `${base}/people`, "gear", "Project settings"],
    ];
  }

  /**
   * Renders a shared project view (`files`, `settings`, `tasks`, `routines`,
   * `knowledge`, `activity`, `search:<q>`) inside the unified Canvas.
   * @param {string} [subId]
   */
  async function view(subId = "files") {
    const sh = (typeof App !== "undefined" && App.shared) || (typeof Team !== "undefined" && Team.ws ? { ws: Team.ws, channel: TeamChat.s?.channel || null, project: null, home: Team.home } : null);
    if (!sh || !sh.ws) return { body: `<p class="empty">Open a shared conversation to view its workspace.</p>` };
    const ws = sh.ws, home = sh.home || Team.home || await loadHome(ws);
    const channel = sh.channel || firstChannel(home);
    const project = sh.project || home.channels.find(c => c.id === channel)?.project || null;
    const colon = subId.indexOf(":");
    const rawKind = colon < 0 ? (subId || "files") : subId.slice(0, colon);
    const kind = rawKind === "missions" ? "files" : rawKind;
    const arg = colon < 0 ? "" : subId.slice(colon + 1);
    const titles = { files: "Files", tasks: "Tasks", routines: "Routines", knowledge: "Knowledge", settings: "Project settings", activity: "Activity", search: arg ? `Search: ${arg}` : "Search" };
    const head = `<h2>${esc(titles[kind] || "Shared project")}</h2><p class="small muted">${esc(home.name)}</p>`;
    const nameOf = id => teamName(home, id);
    const where = id => { const c = home.channels.find(x => x.id === id); return c ? esc(channelTitle(home, c)) : ""; };
    const edit = home.role !== "guest";
    const redraw = () => { if (typeof drawPanel === "function") drawPanel(); if (typeof AuroraStage !== "undefined") AuroraStage.refresh(); };

    if (kind === "tasks") {
      const d = await TeamPanel.load(ws, project);
      const body = `${d.progress ? `<div class="team-side-progress">${progressBar(d.progress)}</div>` : ""}${boardHtml(d.tasks || [], ws, nameOf, edit)}`;
      return {
        head, body,
        after: el => {
          el.onchange = async e => {
            if (!e.target.matches("[data-task-status]")) return;
            const id = e.target.closest("[data-task]")?.dataset.task;
            if (!id) return;
            try { await Server.workspaces.updateTask(ws, id, { status: e.target.value }); redraw(); } catch (err) { toast(err.message); }
          };
          el.onsubmit = async e => {
            const f = e.target.closest("[data-new-task]");
            if (!f) return;
            e.preventDefault();
            const title = $("input", f)?.value.trim();
            if (!title) return;
            try { await Server.workspaces.addTask(ws, { title, project: project || undefined, status: f.dataset.newTask }); redraw(); } catch (err) { toast(err.message); }
          };
          el.onclick = async e => {
            const rm = e.target.closest("[data-task-remove]");
            if (!rm) return;
            const id = rm.closest("[data-task]")?.dataset.task;
            if (!id) return;
            try { await Server.workspaces.removeTask(ws, id); redraw(); } catch (err) { toast(err.message); }
          };
        },
      };
    }

    if (kind === "files") {
      const d = await TeamPanel.load(ws, project);
      const files = d.files || [];
      const body = `${files.length ? `<ul class="team-files">${files.map(f => `<li data-team-file="${esc(f.name)}"><span>${esc(f.name)}</span><span class="small faint">${esc(f.coedit ? "the project's" : f.by_name)} · ${esc(kb(f.size))}</span>${Coedit.badge(f, home.me, edit)}<button class="link" data-file-save>Download</button>${edit ? `<button class="link" data-file-delete>Delete</button>` : ""}</li>`).join("")}</ul>` : `<p class="empty">No files yet. Drop one into the conversation or add one below.</p>`}
        ${edit ? `<label class="team-drop" data-drop-files>Add files to ${esc(home.name)}: <input type="file" multiple data-project-files aria-label="Add files"> ${Coedit.choice()}</label>` : ""}`;
      return {
        head, body,
        after: el => {
          el.onchange = async e => {
            if (!e.target.matches("[data-project-files]")) return;
            for (const f of e.target.files) {
              await Coedit.upload(ws, f, project, $("[data-share-as]", el)?.value || "copy", files);
            }
            e.target.value = "";
            redraw();
          };
          el.onclick = async e => {
            const name = e.target.closest("[data-team-file]")?.dataset.teamFile;
            if (!name || await Coedit.click(e, ws, edit, redraw)) return;
            const at = `/v1/workspaces/${enc(ws)}/files/${enc(name)}`;
            try {
              if (e.target.closest("[data-file-save]")) await Magnus.download(at, name);
              if (e.target.closest("[data-file-delete]") && await ask(`Delete ${name}?`, "Delete")) { await Server.workspaces.removeFile(ws, name); redraw(); }
            } catch (err) { toast(err.message); }
          };
        },
      };
    }

    if (kind === "routines") {
      const d = await TeamPanel.load(ws, project);
      const body = routinesHtml(d, home, channel, where) || `<p class="empty">No scheduled routines yet.</p>`;
      return {
        head, body,
        after: el => {
          el.onsubmit = async e => {
            const f = e.target.closest("[data-routine-new]");
            if (!f) return;
            e.preventDefault();
            const text = f.querySelector('[name="text"]')?.value.trim();
            const every_hours = Number(f.querySelector('[name="every_hours"]')?.value) || 24;
            const ch = f.querySelector('[name="channel"]')?.value || channel;
            if (!text || !ch) return;
            try { await Server.workspaces.addRoutine(ws, { channel: ch, text, every_hours }); redraw(); } catch (err) { toast(err.message); }
          };
          el.onclick = async e => {
            const restart = e.target.closest("[data-routine-restart]"), remove = e.target.closest("[data-routine-remove]");
            try {
              if (restart) { await Server.workspaces.updateRoutine(ws, restart.dataset.routineRestart, {}); redraw(); }
              if (remove) { await Server.workspaces.removeRoutine(ws, remove.dataset.routineRemove); redraw(); }
            } catch (err) { toast(err.message); }
          };
        },
      };
    }

    if (kind === "knowledge") {
      const entries = await Server.workspaces.knowledge(ws, project || "").catch(() => []);
      const proj = home.projects.find(p => p.id === project);
      const curator = isTeamAdmin(home) || (proj && (proj.owner === home.me || (proj.curators || []).includes(home.me)));
      const types = [...new Set([...TEAM_KB_TYPES, ...entries.map(k => k.kind)])];
      const body = `<div class="row"><span class="grow small faint">Durable facts the group and ${esc(home.agent.name)} rely on.</span><button class="link" data-kb-export>Export</button></div>
        ${entries.length ? `<ul class="team-kb">${entries.map(k => kbEntryHtml(k, entries, nameOf, curator)).join("")}</ul>` : `<p class="empty">Nothing recorded yet. ${esc(home.agent.name)} adds what it learns here, and you can too.</p>`}
        ${edit ? `<form data-new-entry class="team-kb-new"><select aria-label="Type">${types.map(t => `<option>${esc(t)}</option>`).join("")}</select><textarea rows="2" placeholder="Something the group should know" aria-label="Statement"></textarea><div class="row"><button class="primary">Add</button></div></form>` : ""}`;
      return {
        head, body,
        after: el => {
          el.onsubmit = async e => {
            const f = e.target;
            if (f.matches("[data-new-entry]")) {
              e.preventDefault();
              const statement = $("textarea", f)?.value.trim();
              if (!statement) return;
              try { await Server.workspaces.addKnowledge(ws, { statement, kind: $("select", f)?.value || undefined, project: project || undefined }); redraw(); } catch (err) { toast(err.message); }
            }
            if (f.matches("[data-entry-fix]")) {
              e.preventDefault();
              const statement = $("input", f)?.value.trim(), id = f.closest("[data-entry]")?.dataset.entry;
              if (!statement || !id) return;
              try { await Server.workspaces.correctKnowledge(ws, id, statement); toast("Corrected."); redraw(); } catch (err) { toast(err.message); }
            }
          };
          el.onclick = async e => {
            const id = e.target.closest("[data-entry]")?.dataset.entry;
            try {
              if (e.target.closest("[data-kb-export]")) await Magnus.download(`/v1/workspaces/${enc(ws)}/knowledge/export`, "knowledge.json");
              if (e.target.closest("[data-entry-flag]") && id) { const why = await askText("What is wrong with it?", "Describe what should be corrected", "Flag"); if (why) { await Server.workspaces.flagKnowledge(ws, id, why); toast("Flagged."); redraw(); } }
              if (e.target.closest("[data-entry-correct]") && id) {
                const li = e.target.closest("[data-entry]"), was = entries.find(x => x.id === id)?.statement || "";
                paint($(".team-kb-head .grow", li), `<form data-entry-fix class="row"><input aria-label="Corrected statement" value="${esc(was)}"><button class="primary">Save</button></form>`);
                $("[data-entry-fix] input", li)?.focus();
              }
              if (e.target.closest("[data-entry-retire]") && id && await ask("Retire this entry?", "Retire")) { await Server.workspaces.retireKnowledge(ws, id); redraw(); }
            } catch (err) { toast(err.message); }
          };
        },
      };
    }

    if (kind === "settings") {
      const peer = canCollaborate(home);
      const [candidates, caps] = await Promise.all([
        peer ? Server.workspaces.people(ws).catch(() => []) : Promise.resolve([]),
        Server.workspaces.capabilities ? Server.workspaces.capabilities(ws).catch(() => []) : Promise.resolve([]),
      ]);
      const body = teamPeopleHtml(home, candidates, caps);
      return {
        head, body,
        after: el => {
          const again = async () => { await loadHome(ws); redraw(); };
          wirePeopleSettings(el, ws, home, candidates, again);
        },
      };
    }

    if (kind === "search") {
      const found = arg.trim() ? await Server.workspaces.search(ws, arg).catch(() => ({})) : {};
      const items = typeof foundItems === "function" ? foundItems(found, home) : [];
      const body = `<form class="team-search-form" data-shared-search><input value="${esc(arg)}" aria-label="Search shared project" placeholder="Search messages, files, tasks and knowledge"><button class="primary">Search</button></form>
        ${items.length ? `<ul class="team-activity-list">${items.map((it, i) => `<li><button class="link" data-found="${i}"><strong>${esc(it.label)}</strong></button> <span class="small faint">${esc(it.hint || "")}</span></li>`).join("")}</ul>` : `<p class="empty">${arg ? "Nothing found." : "Type what to look for."}</p>`}`;
      return {
        head, body,
        after: el => {
          el.onsubmit = e => { if (e.target.matches("[data-shared-search]")) { e.preventDefault(); openPanel(`shared:search:${$("input", e.target).value.trim()}`); } };
          el.onclick = e => { const b = e.target.closest("[data-found]"); if (b && typeof TeamCommand !== "undefined") TeamCommand.run(items[Number(b.dataset.found)].run); };
        },
      };
    }

    const a = await Server.workspaces.activity(ws).catch(() => ({ mentions: [], replies: [], asks: [] }));
    const row = i => `<li><a href="${teamHref(ws, { kind: "channel", id: i.channel, thread: i.thread || undefined })}"><strong>${esc(nameOf(i.sender))}</strong> in ${esc(i.channel_name || "direct")} <span class="small faint">${esc(when(i.at))}</span><div class="small">${Compose.maskedText(firstLine(i.text))}</div></a></li>`;
    const section = (title, list, empty) => `<h3>${title}</h3>${list.length ? `<ul class="team-activity-list">${list.map(row).join("")}</ul>` : `<p class="small faint">${empty}</p>`}`;
    return {
      head,
      body: `${a.asks?.length ? `<h3>Waiting on you</h3><ul class="team-activity-list">${a.asks.map(x => `<li><a href="#/inbox" data-open="needs">Magnus needs your answer${x.reason ? `: ${esc(x.reason)}` : ""}</a></li>`).join("")}</ul>` : ""}${section("Mentions", a.mentions || [], "No one has mentioned you.")}${section("Replies", a.replies || [], "No replies yet.")}`,
    };
  }

  return { boxes, dockItems, view };
})();

if (typeof PANEL_TITLES !== "undefined") PANEL_TITLES.shared = "Shared project";
if (typeof PANELS !== "undefined") PANELS.shared = id => SharedCanvas.view(id);

