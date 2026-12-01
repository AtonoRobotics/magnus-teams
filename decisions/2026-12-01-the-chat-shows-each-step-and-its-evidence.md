# The chat shows each step and what it rests on

## What was wrong

The owner, 2026-12-01: "tasks are difficult to impossible to understand.
The evidence is hidden. The steps are hidden. There is no longer a step by
step in the chat. … A non technical user will have no idea what is
happening and not trust it."

- A chat answer carried no steps and no evidence. While a turn worked, the
  server sent only its status and streamed text. Nova's reasoning pill
  caught steps by polling the turn every 1.5 s, kept them only in memory,
  and folded them to "Completed N steps"; after a reload an answer showed
  none.
- `69fd9e85` (2026-11-23) had the chat hand most work to tasks, so the
  steps were in a task the person had to open (fixed in
  `2026-12-01-the-model-is-never-told-what-to-say.md`).
- Nova closed every result's details and hid its Stop link.
- Evidence spoke in tool names ("mail__send"), "Export JSON", "Magnus
  Verification Proof", "Read back: it matches".

## Choice

- **An answer keeps its steps.** A chat answer that took any action carries
  `steps` (`evidence::steps`): every action, oldest first, in the plain
  words `doing_words` gives, with done, didn't work, working or stopped.
  It also carries `evidence` (what was done, checked afterwards, where it
  came from, not done) when there is any. A running turn carries its steps
  so far. They come from the log, so they are the same after a reload.
- **The chat draws them, open.** Under the answer, "What Magnus did · N
  steps" lists each step with ✓ or ✗, then what was done and where it came
  from. It is open until the person closes it. A working turn fills a
  fixed slot in place, so a new step does not redraw the conversation.
  This replaces Nova's per-answer pill.
- **App names read as names.** A connector's step says "Move message in
  Microsoft Outlook", not "in microsoft-outlook".
- **Nova keeps results open** with their evidence, and keeps Stop.
- **Evidence in plain words.** No tool names; "Checked afterwards: done",
  "Not checked afterwards", "Where this came from", "Copy", "Download the
  record". A check's reason is said in plain words ("This app has no way set
  up to check it"); the server's read-back note is written for the model and
  names tools, so the page does not show it.
- **The Tasks page is titled Tasks** in the top bar, not "Conversation".

Steps still carry only a tool's words, never what a call carried, as
`2026-11-25-routine-runs-are-quiet-and-work-shows-its-steps.md` set.

## Verification

- `chat_thread::golden_tests`: the pinned thread JSON has the answer's and
  the live turn's steps.
- `desktop/tests/evidence-check.mjs`: the step list, its escaping, the
  open block, and the live slot filled only when its steps change.
