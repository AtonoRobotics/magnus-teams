# Shared chat answers post, and Magnus makes the project's files

The owner, 2026-11-28, with a screenshot of a shared chat where two answers
to "@magnus create a test document that all members can open and edit"
stayed "only you can see this": "Magnus agent responds private in a shared
chat. It should respond to everyone. It also can't do anything useful
because it is a confused deputy."

## What was wrong

1. **An answer that posts itself lived in memory.** The watcher that posts
   a shared chat's answer when its run ends was a spawned task, and why one
   was held was a map in memory. Every server start (each release is one)
   dropped both: an answer on its way stayed private for good, with no
   reason shown.
2. **Magnus could not make or change anything in the project.** In a shared
   chat it could read the project's files, but its only write,
   `team_propose_edit`, worked in a mission lane, and missions left projects
   (2026-11-27-retire-missions-from-projects). Asked for a document every
   member can edit, it made one in its person's own Word, which no member
   can open, and whose private read then held the answer: the confused
   deputy. Its prompt also named a tool that does not exist (`team_files`).

## Choice

- That an answer posts itself is recorded (`Change::AnswerAwaited`), and so
  is why one was held (`Change::AnswerHeld`, its reason kept as content).
  At start the server watches again every answer still on its way
  (`resume_answer_watchers`). The in-memory map is gone.
- A shared chat ask is a lane of its own (`coedit::ASK_LANE`, its task the
  lane). In it Magnus makes a new file with `team_create_file` (a text file,
  co-edited, every member's to open and edit) and changes a co-edited one
  with `team_propose_edit`. Both wait with the answer, are shown to Auto
  Review with it and scrubbed with it, and land when it posts: by itself,
  or when its asker presses Share. A file changed or added since is not
  overwritten; the answer is held with that reason.
- An answer its asker shares posts as their Magnus (`agent:<person>`), as
  one that posts itself does.
- Magnus is told that the project's documents are made in the project,
  never in its person's own apps.

## What stays

The hold on private data after an outside read stays (invariant 4): an
answer built from a person's own mail or documents after reading something
from outside still waits for them. The fix is that Magnus has no reason to
reach into a person's own apps for the project's work.
