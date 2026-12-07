# Documents are edited where they are shown, under one slim row

The owner, 2026-12-06, on the document opened beside the chat: "it can't be
edited. That is a separate window which is not very efficient. The pill
navigation above the document is large and obtrusive. A more simple
navigation would be better."

Choices:
- Edit makes the drawn page itself editable, in the panel or on the
  Artifacts page, with Save and Cancel beside it. Save turns the page back
  into Markdown (`RichText.htmlToMarkdown`, the converter pasting already
  uses) and writes it on the version opened, as before. An unchanged page
  writes nothing; a conflict keeps the person's changes on the page. A
  document holding magnus-ui blocks (charts, data tables) is edited as its
  text in the same place, since those blocks have no page form to type into.
  The document editor window is no longer used for documents.
- Edit stays as the one button; Ask Magnus, Print, Word, Markdown and
  Delete follow it as short text links (their full names as tooltips). A
  "More" menu was tried first: in the side canvas it opened out of view. Ask Magnus beside a chat
  writes in that chat's box instead of leaving for a new chat.
- An opened item in the side panel (a document, a task, a file) shows one
  row: "← Files" (the list it came from, by name), its title, Close. The
  tabs row stays on the lists, where it moves between them.
