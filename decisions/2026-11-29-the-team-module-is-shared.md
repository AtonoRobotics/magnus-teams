# 2026-11-29 — The server's `team` module is `shared`

## Choice
`crates/magnus/src/team/` is `crates/magnus/src/shared/`, and every
`crate::team::` path is `crate::shared::`, following the app's rename the same
day (2026-11-29-the-app-says-shared-not-team). The notices route is
`/v1/shared/notices`; the app is served by the same server, so both move at
once.

What keeps the word, and why:
- the event kind `team` and its variant `Ev::Team`, and `team_mission`: event
  kinds are never edited;
- the folder on the server's disk that holds shared projects' files
  (`state_dir/team`): renaming it would move people's files;
- the agent's tools `team_read_knowledge`, `team_read_file`,
  `team_propose_edit`, `team_create_file`, and their family `team`: the
  invariant tests (the owner's) name them;
- the Team Admin role (`team-admin`, `team_admin`, `is_team_admin`), the
  Terms of Use and Privacy wording, and the spend label "Team agent · …":
  whether the role stays and what the legal text says are the owner's to
  decide, and were asked.

## Reason
Replaced means removed: shared projects replaced teams, so the code that
serves them is named for them. A module path changes nothing stored or
promised, so it moves now; what is stored, pinned by the owner's tests, or
promised to people waits for its own reason.

## Then: the state's ledger and the words
`State.team` (the shared projects' ledger, never stored) is `State.shared`.
What a person or the agent reads says shared project: an ask names "the
shared project", a shared project's computer is "<name>'s computer", a file
clash says "in this shared project", a whisper is "in a shared thread". The
kernel's comments and log lines say the same. Count 1053 -> 720.

## Then: the event variant and the types
`Ev::Team` is `Ev::Shared`, serialized as `team` as before
(`#[serde(rename = "team")]`), so every stored event reads the same. The
types `TeamItem`, `TeamWork`, `TeamOp`, `TeamCopies` and the
`team_tools` module and functions say shared; the tools they declare keep
their names. The mission reader's payload is `MissionEvent`; its variant
stays `TeamMission`, whose name is its kind. Count 720 -> 539.

## Then: the methods behind the shared tools, and the retired agent's labels
The kernel methods that carry out `team_read_file`, `team_create_file`,
`team_propose_edit` and `team_read_knowledge` are `read_shared_file`,
`create_shared_file`, `propose_shared_edit` and `read_shared_knowledge`.
The tools keep their names: the model is told them, runs record them, and
inv8 pins the family. Spend shows a retired team agent's past spend as
"Shared project agent · <name>", and a shared project's audit names its runs
"shared project agent" and "shared project sub-agent". Comments that name
the retired team agent as history keep its name. Count 488 -> 470.

## Then: what is offered where, and the comments left
`Offer::Team`, the tools offered in a shared project, is `Offer::Shared`.
The local computer's ceilings, the conversation module, the owner and
copies modules and the content-owner rule say shared project and shared
where they said team. Count 470 -> 452.

## Then: the tool family, and more comments
`Family::Team`, the shared project's tool family, is `Family::Shared`; the
family keeps the tools it holds. The shared module's heading, the boundary,
the spend book, the may rules and a person's removal say shared project; the
removal's response names what moved as `shared`, a key nothing read. Count
452 -> 430.

## Then: what the tests say
The kernel tests' messages and comments about shared files, answers, events
and tools say shared project. Ordinary English (a team offsite, the team's
pay), stored kinds, and the retired team agent's history keep their words.
Count 430 -> 413.

## Then: what Magnus is, in the comments and test names
Comments that spoke of the team agent as if it still answered say what does:
the asker's own Magnus answers in a channel, a notice says their own Magnus
finished, a sender stands for the person whose own agent posted, and the
Admin agents list and a person's banner no longer offer the team agent.
Records of what older releases stored say the retired team agent. Test and
function names that said team say shared (`end_shared_tasks`,
`posting_in_a_shared_project_asks_no_one`, and the rest); names that are
the stored kind or the `team` folder keep it. Count 412 -> 391.

## Then: the last comments and test values
A person's removal passes on their shared project work, a routine's answer
posts to its shared project's channel, a reviewer call is held to the shared
project's limits, and a run's catalogue holds the shared tools. A chat turn is
the one run with no contract. Test workspaces are named Ops, test client IDs
say magnus, and the injection suite's planted post is a shared project post.
What stays: the stored kind and app `team`, the `team` folder, the
`team-draft:` keys the app clears from devices, the Team Admin role and the
legal text (the owner's), spec and owner quotes, and ordinary English (a
team offsite, team@example.com). Count 391 -> 367.
