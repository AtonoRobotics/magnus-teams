# The model is never told what to say

## The rule

The owner's rule since the first build: prescribed thinking is forbidden.
Nothing the kernel sends the model (its instructions, tool descriptions,
tool results, refusals and wake texts) tells it what to tell, say, ask or
report to the person, or scripts its next step. Text states facts: what
happened, what exists, what is possible. The model decides on its own and
acts.

## Why it is written down now

The repo never recorded the rule, so nothing checked code against it.
Scripted text came in with the first commit (14 phrases such as "Tell the
person…" and "say so" on 2026-11-08) and grew to 38 by 2026-12-01, the
newest being the "Pivot: …" suffixes on boundary refusals. The model
obeyed them: production runs handed work back ("Tell the person; they can
use the link themselves") where the next way to the result was open, and
the owner found it hedging and insecure.

## Choice

- **Instructions** (`agent.md`, `chat.md`, `review.md`, `welcome.md`,
  openers, discovery) state who Magnus is, what its tools and the server
  do, and the protocol the kernel enforces. Their opening behaviour scripts
  (report how it turned out, give one recommendation, flag uncertainty, say
  what is left undone) are gone, as are "tell the person what you started",
  "say when it runs", "say it awaits them" and "say what had already been
  done". `character.md` keeps the voice and loses its example lines.
- **Tool descriptions** describe what a tool does and what its fields hold.
  "Use only when…", "reply briefly that…", "tell the person those
  plainly", "do not argue it again" and the like are gone. The pinned spec
  snapshot moves with them.
- **Tool results and refusals** say what happened and whether a retry can
  help. They name no hand-back and prescribe no next tool.
- **The welcome** is told whether apps are being read; the server appends
  the still-reading line itself, as it already did.
- **`ci/no-scripts.sh`** in the fast tier fails a push whose model-facing
  text carries a scripted phrase. Pages and mail written to people are out
  of its scope.

## Also: the chat does the work again

`69fd9e85` (2026-11-23) changed `chat.md` to start a task "whenever work is
multi-step", against `2026-11-09-chat-does-the-work.md` and the
`create_task` description, which still said "only for long-running or
unattended work". From then on most requests left the chat for a task,
and those tasks chained into follow-up tasks (214 tasks for one person in
two days), so the person lost the step-by-step. `chat.md` says again that
work it can do now, multi-step included, is done in the chat, and a task
is for work that outlasts the conversation, waits on a time, or the person
asks to have as a task.

## Reason

A model told what to say says it, in place of doing the work. Facts leave
the decision with the model, which is what a digital worker is for.
