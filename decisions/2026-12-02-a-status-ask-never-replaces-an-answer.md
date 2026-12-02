# A status ask never replaces a chat answer

2026-12-02. The owner: "Chats are now appearing then disappearing, re-running,
being replaced by tasks turns … The context disappears it seems because the
model doesn't know it's responded."

Production showed why. A chat turn answered the person's question in full.
An item was open in that thread, so the kernel asked the turn where its work
stood (`open_work_nudge`, with "The person sees only this turn's last
reply."). The turn called `work_status`, then wrote one status line, and
that line became the turn's answer. The person watched the answer stream in
and then vanish. The next turn's transcript held only the status line, so
the model did not know it had answered ("what happened to the last
response?"). Each ask also cost two more full model calls.

## The choice

- **The answer stays.** A chat turn that was asked ends with the answer the
  ask followed, and whatever it wrote after the ask is added below
  (`open_work::chat_answer`). The ask now says so: "Your answer above is what
  the person sees; text you write after this is added below it."
- **A person's chat turn is asked only when it changed something** in one of
  their apps. An item merely open in its thread is no reason. Outcome and
  work turns, which exist to move work on, are still asked when an item is
  open where they work, and tasks are asked as before.
