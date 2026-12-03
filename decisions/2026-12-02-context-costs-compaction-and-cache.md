# A model call carries what it needs, and the cache can read it

2026-12-02. The owner: an hour of unsubscribing from mail spent 5% of a week's
ChatGPT plan, and earlier one research request spent 2%. "This should have
proper context engineering, compaction, and be highly efficient without
sacrificing autonomous tasks."

Every model call resends the whole run. Three things made that expensive:

1. **Old results stayed whole.** Each tool result (a mail, a page, a list) is
   up to 16 KB, and every later step resent all of them. A run's input grew
   with the square of its steps.
2. **A chat thread was sent whole.** A turn's first message was the whole
   thread, every answer and task result included, with no limit. Every task
   started from chat carried the same copy.
3. **No turn could read the last one's cache.** The cache key was a hash of
   the system context and the first message. The system context held the
   run's start time and the first message held the growing thread, so every
   turn and every run had a key and a prefix of its own. Only the steps
   inside one run shared the cache (about 60% hit).

## The choice

- **Compaction** (`run/compaction.rs`). Once the results a run reads whole
  pass 128 KB, results older than its newest 4 replies keep their first
  1.5 KB and a line saying how many bytes left and that the call can be made
  again. The call itself stays in the context. The line moves only when that
  much has built up past it again, and then to the newest 4 replies, so it
  moves rarely and far. Between moves the context only grows at its end, and
  the cache keeps reading it. A short run is never compacted, and a
  compacted result is only out of the context, never out of the log.
  (First released moving every 4 replies past 48 KB. Production showed each
  move made the provider read everything after it again, 40-60k uncached
  tokens a time, more than the move saved.)
- **A window on the thread** (`run/transcript.rs`). A turn, and a task from
  chat, reads the thread's newest entries within 24 KB, after a line saying
  how many earlier ones are left out. The window's start moves 8 entries at a
  time, so turn after turn the transcript mostly only grows at its end. The
  newest entry is always kept whole.
- **One cache key per conversation.** The kernel names each call's
  conversation (`CompleteParams.conversation`): a chat turn's thread, so all
  its turns share a cache route, or else the run. The Responses adapter keys
  by it, and keys by the prompt as before when none is named.
- **The time moves to the first message.** "Current local time … when this
  run started" was in the system context. It is now in the run's first
  message, after the person's words. A person's system context is then the
  same from one run to the next until something in it changes, and a thread's
  turns share their prefix through the earlier transcript.
- **The browser's and the computer's tools are found on demand**
  (`run/finding.rs`; owner, same day: "do the tool loading on demand too").
  Every call offered every built-in: 82 tools in production's set-up, about
  14k tokens. The 27 that drive a browser or the computer (its desktop, its
  sandbox, its own browser), about 10.6 KB, are now offered once
  `find_tools` finds them, a whole group at once, so one search for "browser" brings every
  browser tool. `deliver_file`, `open_attachment` and `import_attachment`
  need the sandbox but serve ordinary work, so they stay offered. The
  harness says where the tools come from. What a sub-agent may be given and
  what the verifier may call is still every tool, so a parent can hand a
  sub-agent browser tools it has not found itself.

- **A run starts with the tools its person's runs found** (`run/finding.rs`).
  A tool found mid-run changes the tool list, which comes first in the
  prompt, so the provider read the whole prompt again uncached: over three
  days that was 30% of all uncached input, 200 of one person's 320 runs
  found tools, and most finds were the same mail, calendar, chat and
  repository tools. A run is now offered from its first call the tools its
  person's runs found in the 7 days before it started, the 40 most found,
  and finds mid-run only what is new. A sub-agent still has only what its
  parent named. (Replaced the same day: it did not help, see
  `2026-12-02-found-tools-never-change-the-tool-list.md`.)

C1 ("the context only grows at its end") now holds between compaction and
window steps rather than always. A compaction step happens once a run has
read about 90 KB more, and a window step once every 8 entries of a thread.

## What the cache cannot fix here

Over 14 days of production, each call left uncached a constant part of the
previous call's prompt, and its size depends on the model alone: about 8k
tokens on gpt-6.2-sol, 3k on gpt-6.1-sol, under 1k on gpt-6-luna and 180 on
gpt-6.1-terra. It is the same for chats, reviews and tasks, for every tool
set and at every run length. The context is not the cause; the provider
caches the larger models that way. On gpt-6.2-sol that is about 8k
uncached tokens a call, whatever Magnus sends.

## Still on every call

The 55 tools still offered by default are about 41 KB: 19 KB of
descriptions, 4.5 KB of parameter descriptions and 17 KB of schema
structure (`task_complete`'s and `show`'s components are most of it).
Inside a run they are read from cache after the first call.

The 20 longest descriptions were rewritten shorter (owner, same day:
"shorten the long tool descriptions too"), 14.1 KB to 12.0 KB. Each kept
every field, value, limit and refusal rule: a rule the description drops
is learned from a refused call instead, which costs more than its words.
