# Share a chat (step 3 of the sharing redesign)

The owner's answers to the sharing redesign: "sharing a chat is not the same
as sharing a project. A shared chat should not be allowed to be shared again
without the owners approval." Step 2 (`2026-11-28-sharing-in-place-step-2.md`)
shared a project in place. This step covers one chat.

## Choice

- **Where it goes.** A chat whose project was shared goes **into that shared
  project**, as one more conversation for its members. Any chat can also go
  **on its own** to the people its owner picks. They get a shared space made
  for that chat alone (`Workspace::chat_of`), and see that chat and nothing
  else of the project it was in. Guests cannot share a chat on its own, just
  as they cannot start a shared project.
- **It moves.** Its words are posted there in order: the owner's as the
  owner's, Magnus's answers as the owner's Magnus (`agent:<person>`, from
  step 1). The chat then leaves the owner's own list. Its old address opens
  the shared place, and nothing more is said in the personal one (409). It is
  not shared twice. While Magnus is still working in it, sharing is refused
  until it has answered. If the owner leaves the shared place, the chat comes
  back to their own list.
- **Private answers are listed first.** Before it goes, the dialog lists every
  answer whose run read the owner's private data (`Run::private_from`), each
  with the apps it came from. The owner shares them too or leaves them out,
  and leaving them out is the default (the safer reading). A left-out answer
  is replaced by a line saying what it used, so the conversation still reads
  in order.
- **Rights hold either way.** An answer that goes cannot reach a reader who
  may not use the app it came from (`policy::may_use_app`), as with the
  per-message share. The refusal names the reader and the apps.
- **Re-sharing needs the owner.** In a chat shared on its own, when anyone
  but its owner adds a person, the owner is asked in their Approvals
  (`reshare_request`, answered 202 `{asked}`). Approve adds the person, as
  long as the chat is still the owner's and the asker is still in it.
  Invitations (links and emails) there are the owner's alone. A chat shared
  into a shared project follows that project's membership rules: its
  members are the project's.
- **The old dialog is gone.** "Share to a shared project" copied a summary or
  picked messages into a new room and left the chat behind
  (`SharedCanvas.openShareDialog`, `cleanRoomPayload`). It is replaced, not
  kept beside the new one, as the owner asked ("remove deprecated code
  during update").

## Events

`Change::ChatShared { workspace, channel, person, thread, alone }` is a new
kind. Nothing existing was edited.
