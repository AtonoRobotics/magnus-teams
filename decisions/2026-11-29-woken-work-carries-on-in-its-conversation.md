# Woken work carries on in its conversation

Open work that came from a conversation, and is woken by its reply or its
time, carries on as a turn in that conversation, not as a review. The person
asked for the work there ("ask Dana; if she does not answer, Jazlyn"), so
that is where its result belongs. A review's result reached them only as a
notice or an observation, away from what they asked.

How it works:

- The turn is a chat turn the server starts, as a task's outcome returns
  (`outcomes`). Its text names the item and what woke it. It is the
  server's: the conversation never shows it as the person's message, and
  later turns never read it as their words.
- It is Magnus's own initiative, exactly as the review it replaces: the
  loop policy governs it, it counts against the same wake budget, its asks
  expire unanswered, and it starts with the taint of the item and of what
  the conversation shows. It starts no task: a task would not be governed
  as the turn is. It does the work itself, as a chat turn does.
- One turn per wake (a derived id from the item and its wake count), in
  the same write as the item's `turn_started`, so it is a work turn from
  its first step.
- What it says shows in the conversation when it leaves the work done,
  handed back or needing the person; a turn that leaves the work waiting
  again shows nothing (the owner, 2026-11-16: post only when something
  needs attention or the work is done). What it asks the person always
  shows.
- Work from a task or a review, or whose conversation the person deleted,
  wakes a review as before.

`RunKind::WorkTurn`, `open_work/turn.rs`.
