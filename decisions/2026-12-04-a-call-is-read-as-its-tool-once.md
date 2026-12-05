# A call is read as its tool in one place: `tool_registry::Call`

2026-12-04. From an architecture review of the kernel (owner approved):
`tool_registry` is the only reader of a call's name.

## What was wrong

A model's call of `use_tool` is the call of the tool it names, and a call of
a tool of several actions (`browser`, `their_computer`, ...) is the call of
its action's own tool. `tool_registry::called` read it so, but code still
took `Block::ToolCall` apart itself, and some of it read the name the model
said.

- The developer log redacted by that name. In the run inspector and the raw
  log a reply's call was judged by `name`, and a result by the first name
  filed for its call: the reply comes before the intent in the log, so it was
  filed under `use_tool`. `use_tool {name: "relationship_note", input: ...}`
  ran a person-only tool, and another developer reading the run saw its words
  and its result, while the product timeline hid them.
- A merged tool's call with a missing or unknown action did not resolve, and
  went on to admission and the boundary as the merged tool, with a stand-in
  class (`their_computer` was a chat read, `browser` a page read). In a task
  `their_computer` was refused as a chat tool ("their_computer is for chat;
  in a task, do the work, or suggest it"), and in a tainted run a `browser`
  call was refused as a page step to a made-up address, instead of being
  told what the tool takes.
- `find_tools` grouped built-ins by what the server must have. The signed-in
  identity's browser actions need the computer, so they loaded with the
  computer's group: a search for "browser" found the browser without its
  identity actions, and one for "computer" a browser of identity actions
  alone.

## The choice

`tool_registry/call.rs`: `Call::of(block)` is the one reader of a call. It
gives the call's id and what it is (`Called`): a tool and that tool's own
input, or `Unresolved`, a call that names no tool (a `use_tool` without a
usable name, an action its tool does not take), with what the model called
and what it is told. `Reply::calls`, the run loop, the timeline, a shared
thread's view, the developer view, the memory pass and the side models'
answers all read calls through it. A test fails if other code takes a
`Block::ToolCall` apart for its name.

An unresolved call is answered with what its tool takes before the monitor,
admission and the boundary see the reply's calls; it is no tool's call. The
merged tools and `use_tool` are declared as tools that name another
(`Exec::Names`): no class, no executor.

The groups `find_tools` loads come from the merged tools: an action's tool
loads with the tool it is an action of (`browser`, `computer`), so a merged
tool's definition is always found whole. The computer's other tools load
with `computer`.

Removed: `tool_registry::called`, `actions::resolve` and `actions::takes`
as free functions (now `Merged`'s own), `Op::UseTool` and `Op::Actions`
with their executors, the merged tools' and `use_tool`'s classes, and the
name-keyed redaction in `dev.rs`.

## Tests

- `dev::tests`: a person-only tool called through `use_tool` is redacted in
  the inspector and in every event of the raw log; its person still sees it.
- `run::unresolved_calls_tests`: in a tainted task, `their_computer` and
  `browser` with actions they do not take, and `use_tool` naming `browser`
  with none, are told what the tool takes, and no stage judges them.
- `run::finding`: every search finds a merged tool whole or not at all; a
  "browser" search finds the browser with its identity actions.
- `tool_registry::call`: `use_tool` reading, unresolved calls, person-only
  through `use_tool`, and no other reader of a call's name.
