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

- **Compaction** (`run/compaction.rs`). Once a run's results together pass
  48 KB, results older than its newest 4 replies keep their first 1.5 KB and
  a line saying how many bytes left and that the call can be made again. The
  call itself stays in the context. The line moves in blocks of 4 replies, so
  between moves the context still only grows at its end and the cache keeps
  reading it. A short run is never compacted, and a compacted result is only
  out of the context, never out of the log.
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

C1 ("the context only grows at its end") now holds between compaction and
window steps rather than always. Those steps happen once every few replies
or turns, and each one saves far more than the one cache miss it causes.

## Still on every call

The 55 tools still offered by default are about 41 KB: 19 KB of
descriptions, 4.5 KB of parameter descriptions and 17 KB of schema
structure (`task_complete`'s and `show`'s components are most of it).
Inside a run they are read from cache after the first call.

The 20 longest descriptions were rewritten shorter (owner, same day:
"shorten the long tool descriptions too"), 14.1 KB to 12.0 KB. Each kept
every field, value, limit and refusal rule: a rule the description drops
is learned from a refused call instead, which costs more than its words.
