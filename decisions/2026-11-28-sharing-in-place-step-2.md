# Sharing in place, step 2: the project becomes the shared one

Step 2 of `2026-11-28-sharing-in-place`.

## Choice

- **Sharing a personal project makes it the shared project.** It is linked
  (`Ev::ProjectShared { id, person, workspace }`), not copied beside it. From
  then on the person's project list shows only the shared one, and the
  personal project's address opens the shared project. Sharing it again is
  the same shared project.
- **Its files move.** They go into the shared project and out of the
  personal one. They stay in the person's Files, so nothing of theirs is
  lost.
- **Its instructions move**, unless the shared project already has some.
  The personal project keeps its own, for the chats from before.
- **Its chats from before stay the person's alone.** They are listed with
  the shared project, marked "only you", and keep the personal project's
  instructions. Member-written instructions never reach a run the person
  started privately. New chats and files go to the shared project, and the
  personal one refuses them (409).
- **The link holds while the person is in the shared project.** If they
  leave it, or it is deleted, the project is theirs alone again, with its
  chats.
- **A copy made before this is folded in by hand.** A personal project with
  the name of a shared one the person owns offers "Make it <name>"
  (`share { into }`), which links it the same way.

## Why the chat words keep two stores

`2026-11-28-sharing-in-place` said one store was needed. It is not, once
each chat's audience is fixed:

- A chat from before is the owner's alone, and its words are in the
  person's store.
- A chat in the shared project is its members', and its words are in the
  project's ledger.

Each store holds exactly one audience. Moving the words would gain nothing
and would put the person's private history in a ledger that members' runs
read. Nothing is copied, which was the owner's ask ("A shared app should not
copy. It should simply be shared."). Step 3 (sharing one old chat into the
project) moves that chat's words when its owner chooses to.
