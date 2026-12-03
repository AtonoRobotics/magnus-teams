# One tool for each kind of work, with an action

2026-12-03. The owner asked why there are so many tools, and on hearing the
count, "merge them".

Production, the 14 days to 2026-12-03: 89 built-in tools, 12,384 calls.
Ten tools made 86% of the calls, and 35 were never called. Kinds of work were
split into a tool per verb, because the boundary judges a call by its tool's
name:

- the person's schedules: 7 tools (create, list, get, edit, pause, resume,
  cancel), of which only list and create were called;
- their tasks: 4 (create, list, get, cancel);
- a browser: 15, Magnus's own (7) and a signed-in identity's (7, `browser_as_*`)
  plus signing in; 5 of the identity's were never called;
- the sandbox desktop's screen: 5 (screenshot, click, type, key, scroll), none
  called.

## The choice

Each of these kinds is one tool the model is offered (`tasks`,
`schedules`, `browser`, `computer`), and the call names what to do in
`action` (`tool_registry/actions.rs`). A browser call that names `identity` acts
as that signed-in identity in its own browser.

Each action is still a tool declared on its own, with its own risk, label,
executor, card words and records. `tool_registry::called` reads a call as the
action's tool, as it reads a `use_tool` call as the found tool, so approval,
the boundary's labels, the log, the timeline and sub-agent limits see the same
tool names as before. No event kind changes. The approval rule did not have
to learn to read an input field.

What a run is offered is worked out over the actions' tools, by the one rule
of what a run may use (`run::admission`), and merged last: a run offers only
the actions it may take. A task gets `schedules` with create and list and no
`tasks`, a scheduled run gets list alone, and a server without the
person's computer offers no identity. `find_tools` finds the browser and the
computer as these tools. A sub-agent given `browser` may take its actions.

Each tool's description is a line about the kind, then one line per action
offered with the fields it needs and that action's own description, so no rule
an action's description stated is lost. Those descriptions were trimmed
where the shared line now says it (refs, snapshots, screenshots).

The old names are no longer offered. Called by name (a script, a test), each
still runs as the action it is, since it is that action's declaration.

## What it changes

With everything on, a run's built-ins and chat tools are 27 fewer (83 to 56),
and the schedules kind is no longer 7 choices for one decision. Their
definitions shrink less, 48 KB to 45 KB, since every action keeps its
description. Within a run the tool list is read from cache after its first
call, so the saving in tokens is small; the gain is fewer tools to choose
from on every call.
