# Sharing a chat from the chat, with its documents, and Word export

2026-12-06. The owner asked Magnus "Create a shared word document with
jillian". Jillian has an account on this server. Magnus looked in Gmail
contacts, said it could not look up her Magnus account, and offered a
non-Word document in a shared project. The owner: "The entire concept of
magnus team is worthless if it runs its own stand alone system that must be
built separately. Any chat should be shareable."

## Choice

- **Magnus finds people by name.** `find_people` lists the people on this
  server, matched by full name, first name or part of a name, ignoring case.
  It is what the app's share dialog already lists (`/v1/directory`), so it
  reveals nothing new.

- **Magnus puts up a card; the person shares.** `share_chat` takes the names
  as the person gave them. It shares nothing. It puts a card in the
  conversation that opens the existing share review
  (`2026-11-28-share-a-chat.md`) with those people picked. The review is
  where the owner sees what goes, and where answers that used their private
  data are left out by default. A model call never bypasses it, and there is
  no second sharing path. A name that matches no one, or several people, is
  refused with what it matched.

- **A chat's documents go with it.** The artifacts any turn of the chat
  wrote are listed in the review. Each one goes with the chat into its shared
  space, under the same rule as answers: one that used the owner's private
  data is listed with the apps it came from and left out unless they choose
  to share it, and the `may_use_app` check covers it too. A message in the
  shared chat lists the documents and links to them.

- **One store.** An artifact stays in the artifact ledger, owned by the
  person who made it. A new change kind, `artifact` `shared`, adds a shared
  space to it. Its members open it, list it and edit it as co-edits: the same
  versions, base versions and paragraph merge an owner's edits use. Nothing
  is copied. An artifact made by a run in a shared chat is shared into that
  space as it is made. Only its owner deletes it, for everyone.

- **What co-editing carries.** A run that reads an artifact someone else
  wrote part of is tainted as untrusted, as reading a co-edited project file
  is. A run that has read the person's private data (anything but the shared
  space's own) may not write into a shared artifact, since that data would
  reach everyone it is shared with without the person's say. The person makes
  that edit in the app themselves. This is the safer reading. The rule a
  co-edited project file follows (an agent's edit waits for its answer's
  outbound check) needs a shared-chat answer to wait on, and an artifact edit
  has none.

- **Word export.** `artifact_export` makes `docx` as well as `pdf` and `md`,
  and the Artifacts page has "Download Word". The file is written on the
  server by the one OOXML writer, `artifact/ooxml/`, whose zip core `ui/deck`
  now uses too (docs/proposals/2026-12-05-artifacts-and-apps.md). Headings,
  lists, quotes, code, tables, rules and links become Word's own styles,
  numbering, tables and hyperlinks. A magnus-ui block becomes what it shows:
  rows as a table, words as lines. No LibreOffice, python-docx or Google is
  involved.

## Events

`artifact` with `change: shared` (`id`, `workspace`, `person`, `at`) is new.
`edited` already carried its writer as `person`. Nothing existing was edited.

## Token budget

`find_people` and `share_chat` are chat tools, offered on every chat turn,
so the always-offered tool specs grow by 747 bytes (38198 to 38945,
`ci/token-budget-baseline`). Sharing has to be there when the person asks
for it in plain words; a tool found through `find_tools` first would leave
the request that started this ("a shared word document with jillian")
answered the way it was before.
