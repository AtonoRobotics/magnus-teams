# A project's file opens and is edited in the app, and comes with the answer that made it

Checked in the installed app (0.7.1-test.439) after
`2026-11-28-shared-chat-answers-post-and-make-files`: asked in Magnus
Logistics/general to "create a test document that all members can open and
edit", Samuel's Magnus answered everyone and test-document.md was in the
project's files. Three things still fell short of "open and edit":

1. **The project's page could not edit it.** Its files list offered
   Download and Delete only; a co-edited file's controls (its version,
   history, changes waiting) showed only in the room's side panel, and no
   list could edit a text file in the app at all.
2. **The answer did not carry the file.** Members read that a file was made
   and had to go and find it.
3. **Magnus explained the plumbing.** It wrote that the file "becomes
   available when this reply posts", the tool's own words given back.

## Choice

- A co-edited file that is not binary has **Edit** wherever co-edited files
  are listed (the project's page, the room's panel, the shared canvas), for
  everyone but a guest. It opens the last version in the app's editor, and
  each Save is a change made on the version it was opened at, through the
  same upload and the same conflict dialog as before. A binary file keeps
  check-out.
- The answer that lands an agent's files ends with a 📎 line for each, so
  the file is one click from the answer.
- The tools tell Magnus the file is attached to its answer and that how or
  when it appears needs no saying.
- The editor opened for a co-edited file has no companion pane: its
  "propose" there is a local stand-in, not a request to Magnus.

## Found in the installed app (test.441)

Edit said "not a file", and so did Download on the shared project's page: the
app fetches bytes only from addresses it knows to be files
(`desktop/src-tauri/src/files.rs`), and a shared project's file
(`/v1/workspaces/{ws}/files/{name}`) was not one of them. It is now. The
badge's controls are spaced apart.
