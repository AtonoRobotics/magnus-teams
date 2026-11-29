// The parts the shared project's views in the Canvas (shared-canvas.js) are
// drawn with: the task board with progress at a glance, knowledge entries
// and routines. A task made from a conversation links back to it.

/**
 * @typedef {{ id: string, project: ?string, title: string, status: "todo"|"doing"|"done", assignee: ?string, from: ?{ channel: string, message: string }, by: string }} TeamTask
 * @typedef {{ project: ?Object, channels: string[], files: Array<{ name: string, size: number, by: string, by_name: string, project: ?string }>, tasks: TeamTask[], work: Array<{ task: string, channel: string, requester: string, requester_name: string, waiting: boolean, steps: number }>, members: Array<{ id: string, name: string }>, knowledge: number, progress: ?{ done: number, total: number }, computer: ?string }} TeamPanelData
 */

const TEAM_STATUSES = [["todo", "To do"], ["doing", "Doing"], ["done", "Done"]];

/** The kinds of fact a project starts with; it adds its own by using them. */
const TEAM_KB_TYPES = ["decision", "definition", "person", "system", "client", "process"];

/**
 * One knowledge entry as the spec has it: its type and statement, source,
 * author, owner and last review, the thread it came from, its relations,
 * and any flags. Curators correct or retire it; anyone flags it.
 * @param {{ id: string, kind: string, statement: string, source: string, weight: string, author: string, owner: string, thread: ?string, reviewed_at: string, relations?: Array<{ kind: string, to: string }>, flags?: Array<{ by: string, why: string }> }} k
 * @param {Array<{ id: string, statement: string }>} all @param {(id: string) => string} name @param {boolean} curator
 */
function kbEntryHtml(k, all, name, curator) {
  const rel = (k.relations || []).map(r => `${esc(r.kind.replaceAll("_", " "))} “${esc(all.find(e => e.id === r.to)?.statement || r.to)}”`).join("; ");
  const flags = (k.flags || []).map(f => `<div class="small bad">Flagged by ${esc(name(f.by))}: ${esc(f.why)}</div>`).join("");
  const from = k.thread ? " · from a thread" : "";
  return `<li data-entry="${esc(k.id)}"><div class="team-kb-head"><span class="chip">${esc(k.kind)}</span><span class="grow">${esc(k.statement)}</span>${curator ? `<button class="link" data-entry-correct>Correct</button><button class="link" data-entry-retire>Retire</button>` : ""}<button class="link" data-entry-flag>Flag</button></div>
    <div class="small faint">Source: ${esc(k.source)}${k.weight === "outside" ? " (from outside the workspace: weigh it accordingly)" : ""} · added by ${esc(name(k.author))} · owner ${esc(name(k.owner))} · reviewed ${esc(when(k.reviewed_at))}${from}</div>${rel ? `<div class="small">${rel}</div>` : ""}${flags}</li>`;
}

/** A progress bar a reader takes in at a glance. */
function progressBar(p) {
  if (!p || !p.total) return `<span class="small faint">No tasks yet</span>`;
  const pct = Math.round(100 * p.done / p.total);
  return `<span class="team-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}" aria-label="${p.done} of ${p.total} tasks done"><span style="width:${pct}%"></span></span><span class="small faint">${p.done} of ${p.total} done</span>`;
}

/**
 * One task card: its status, who has it, and where it came from.
 * @param {TeamTask} t @param {string} ws @param {(id: string) => string} name @param {boolean} edit
 */
function teamTaskCard(t, ws, name, edit) {
  const from = t.from ? `<a class="small" href="${teamHref(ws, { kind: "channel", id: t.from.channel, thread: t.from.message })}">From the conversation</a>` : "";
  return `<li class="team-task" data-task="${esc(t.id)}" draggable="${edit}"><span>${esc(t.title)}</span>
    <div class="row small">${edit ? `<select data-task-status aria-label="Status of ${esc(t.title)}">${TEAM_STATUSES.map(([v, l]) => `<option value="${v}"${t.status === v ? " selected" : ""}>${l}</option>`).join("")}</select>` : `<span class="chip">${esc(t.status)}</span>`}
    ${t.assignee ? `<span class="faint">${esc(name(t.assignee))}</span>` : ""}${from}${edit ? `<button class="link" data-task-remove aria-label="Remove ${esc(t.title)}">Remove</button>` : ""}</div></li>`;
}

/**
 * The board: three columns, each taking a new task by typing its title.
 * @param {TeamTask[]} tasks @param {string} ws @param {(id: string) => string} name @param {boolean} edit
 */
function boardHtml(tasks, ws, name, edit) {
  return `<div class="team-board">${TEAM_STATUSES.map(([v, l]) => {
    const here = tasks.filter(t => t.status === v);
    return `<section class="team-col" data-col="${v}" aria-label="${l}"><h3>${l} <span class="small faint">${here.length}</span></h3><ul>${here.map(t => teamTaskCard(t, ws, name, edit)).join("")}</ul>
      ${edit ? `<form data-new-task="${v}"><input placeholder="Add a task" aria-label="New task in ${l}" autocomplete="off"></form>` : ""}</section>`;
  }).join("")}</div>`;
}

/**
 * Scheduled routines in this shared project: any collaborator can add their own
 * routine and restart or remove routines they created (or any routine if creator).
 * @param {TeamPanelData} d @param {TeamHome} home @param {?string} channel @param {(id: string) => string} where
 */
function routinesHtml(d, home, channel, where) {
  const routines = d.routines || [], peer = home.role !== "guest", creator = isTeamAdmin(home);
  if (!routines.length && !peer) return "";
  const targetChannel = channel || d.channels?.[0] || home.channels?.[0]?.id || "";
  const rows = routines.map(r => {
    const cadence = r.every_hours === 24 ? "Daily" : r.every_hours % 24 === 0 ? `Every ${r.every_hours / 24}d` : `Every ${r.every_hours}h`;
    const stopLine = r.stopped ? `<span class="small bad">Stopped: ${esc(r.stopped)}</span>` : `<span class="small muted">${where(r.channel)} · ${esc(cadence)}</span>`;
    const canManage = creator || (peer && r.by === home.me);
    const acts = canManage ? `<span class="row small">${r.stopped ? `<button class="link" data-routine-restart="${esc(r.id)}">Restart</button>` : ""}<button class="link" data-routine-remove="${esc(r.id)}">Remove</button></span>` : `<span class="small muted">${esc(cadence)}</span>`;
    return `<div class="gbox-row" data-routine="${esc(r.id)}"><span class="gbox-ic${r.stopped ? " warn" : ""}" aria-hidden="true">${icon("clock")}</span><span class="gbox-main"><span class="gbox-lbl">${esc(r.text)}</span>${stopLine}</span>${acts}</div>`;
  }).join("");
  const form = peer && targetChannel ? `<form class="row small" data-routine-new><input name="text" placeholder="Add a scheduled routine" aria-label="Routine instructions" autocomplete="off"><select name="every_hours" aria-label="Cadence"><option value="1">Hourly</option><option value="6">Every 6h</option><option value="24" selected>Daily</option><option value="168">Weekly</option></select><input type="hidden" name="channel" value="${esc(targetChannel)}"><button class="link" type="submit">Add</button></form>` : "";
  return `<section class="companion-sec" data-routines><div class="companion-sec-head"><span>Routines</span><span class="count">${routines.length}</span></div>${routines.length ? `<div class="gbox">${rows}</div>` : `<p class="small faint">No scheduled routines.</p>`}${form}</section>`;
}

const TeamPanel = {
  /** What a shared project's views show: its tasks, files, routines and progress. */
  async load(ws, project) {
    return Server.workspaces.panel(ws, project);
  },
};
