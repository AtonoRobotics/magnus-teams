# One audience for a run: `audience`

2026-12-04. From an architecture review of the kernel, approved by the
owner.

## What was wrong

- Two tests asked whether a run answers where other people read:
  `State::in_project_channel` (true only in a conversation tied to a
  project) and `State::asked_in_shared_place` (a Slack mention). A
  conversation with no project, such as a workspace's first one, a direct
  chat or a shared chat, passed neither. @Magnus there loaded the asker's
  remembered facts, and the memory pass filed the other person's words into
  the asker's memory. `show_made` asked only the first test.
- The memory tools asked neither. `memory_write`, `memory_forget` and
  `memory_search` (always offered) worked in a room or a Slack thread. A
  clean fact `memory_search` returned is clean, so it set neither
  `Run::private` nor `read_private`, and the Slack gate posted the answer in
  the thread: "allergic to peanuts" in a team lunch thread. In a project's
  conversation the model could `memory_write` the project's words as the
  person's fact, the leak 2026-11-23-project-lanes-file-no-memory closed
  for the pass alone.
- The two release gates had their rules apart: the conversation's in
  `post_check` (private data held only after an outside read), the Slack
  thread's in `mention.rs` (any private data held). Facts loaded into the
  system context set neither, so neither gate saw them.
- Auto Review was told different readers. A conversation named every member
  who sees it. A Slack thread named only the users who had posted in it,
  none when `conversations.replies` failed: an answer to a channel of 500
  was judged as going to one person.

## The choice

`audience.rs`: one `Audience` for a run, its person alone, a shared
project's conversation (`Room`), or a thread of a chat app's channel
(`Thread`). `State::audience(run)` reads it from where the run, or the run
it is a sub-agent of, was asked. That is already written in the run's own
start write (`start.rs`, `Ready::after`): `Change::Whisper` for every ask,
whisper and follow-up in a conversation, `Change::Asked` for a Slack
mention. So no event changes, and runs in an older log read the same.

Every reader asks it:

- loading the facts (`memory_section`), the memory pass (`exchange`),
  `memory_write`, `memory_forget`, `memory_search` (and `memory_hits`
  under it): where others read, the person's memory is neither read nor
  changed. The tools answer plainly that personal memory is not used there
  (`MEMORY_NOT_HERE`).
- `show_made`: nothing an app made is shown where others read.
- the gates: `Kernel::release_answer` builds the send for both, what it is
  judged as, where it goes and who reads it, from the audience, and
  `post_check::private_hold` keeps each audience's rule for the private data
  a run holds beside the others. The rules themselves are the ones the owner
  set (2026-11-28-projects-without-hoops, 2026-11-28-slack-channel); the
  memory they could not see no longer reaches such a run.
- Auto Review's readers (`Audience::readers`): a conversation's members who
  see it; a thread's whole channel, "everyone in the Slack channel C1".

Replaced and removed: `State::in_project_channel`,
`State::asked_in_shared_place`, the Slack gate's own private check and
reader list, `reply.rs`'s own `Send`, and `within` on `post_check::Send`
(now `place`, the audience; `None` for an outside agent's reply).

## Kept as it was

- What a run in a conversation is shown of the project (`ask_knowledge`,
  `whisper_context`).
- The person's relationship notes, recent messages and commitments still
  enter such a run's context, as before. They are not memory, and the
  review did not cover them; `Audience` is where they would be closed.

## Tests

`audience_tests.rs`, through the audience: each shape (person, room,
thread) as each reader sees it (load, pass, search, write, forget,
`show_made`, readers); a direct chat's @Magnus neither loads nor files
memory; `memory_search` in a Slack mention does not reach the person's
memory; each audience's rule for private data. The project-channel test in
`ask_knowledge_tests.rs` now also holds a conversation with no project.
