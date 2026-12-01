# Tasks are a page, and a task's page shows its steps in plain words

## What was wrong

The owner, 2026-12-01: "tasks are difficult to impossible to understand.
The evidence is hidden. The steps are hidden. ... There is no page for
tasks that is obvious. It's very convoluted even for me to understand. A
non technical user will have no idea what is happening and not trust it."

Tasks had no place in the navigation. They were a tab of the panel beside a
conversation, reached by an icon-only button or the "N running" pill, and
`#/tasks` opened that panel beside the latest chat. A task with a
conversation opened in the same panel, under tabs named Result, Progress
and Steps, where Progress held the request and the plan. Only a task with no
conversation had its own page (`2026-11-30-a-task-page-to-steer-from.md`),
and there the steps waited behind "Show every step". The steps themselves
were tool names in a code font, "issued by model", chips such as
"policy: allow", raw input under "Input and result" and "Kernel notices".
The plan showed step ids and "Version N. Statuses are the agent's own
account."

## Choice

- **Tasks is in the navigation.** A Tasks item sits with the other places,
  after Approvals, with a count of the tasks running. `#/tasks` is a page:
  every task in sections (Needs you, Running, Waiting, Done, Failed), with
  the filter, Clear ended and Stop my active work as before. Each row says
  the task's title, where it stands ("Needs you", "Working", "Paused",
  "Done", "Failed", "Cancelled"), the step it is on ("Now: …") or took last
  ("Last step: …") in the words its card uses, or what it waits on, and
  when. A row opens the task's page. The "N running" pill and the
  Briefing's counts go to this page.
- **Every task opens its page.** `#/task/{id}` is the task's page for every
  task, with or without a conversation. One with a conversation has "Open
  conversation" in its head. A task's row in a chat ("From this request"),
  in search, in a schedule's runs or in the command bar opens the page. This
  supersedes "A task with a conversation still opens beside it" in
  `2026-11-30-a-task-page-to-steer-from.md`; the rest of that decision
  (steering, the editable plan, starting again) stands.
- **Everything shows at once, in this order.** The head (title, status,
  what it waits on, Pause, Resume, Stop or Delete, Open conversation);
  the decisions, apps and sub-agents it waits on; its live line while it
  works; the Steer box; the result (the deliverable with Copy, Download,
  Full screen and Read aloud, its files, how it was checked, the verdict);
  the steps; the plan; the request, with its cost. Once the task has ended,
  the box to start it again moves to the foot.
- **Steps in plain words.** Every step is listed, with no toggle. Each is
  the plain words the server already gives a card (`doing_words`), now
  also on each call of `GET /v1/tasks/{id}/timeline` as `doing`, marked
  ✓ done, ✗ didn't work, … working on it or – stopped. A step that did not
  work says why in its result's first words. A step a check held says
  "Needed your approval"; one refused says "Refused". What Magnus said at a
  step shows above its actions. Each step's Details holds the tool's name,
  who started it, each check's stage and outcome, the input and the
  result. The notes the server gave Magnus while it worked are listed as
  "Notes Magnus was given".
- **The plan in plain words.** A numbered checklist: Done, Working on it,
  Not started, Dropped; once the task has ended, a step left in progress or
  to come says "Not done". No ids, no version note. The editor picks a
  status by those words; Edit plan works as before.
- **The panel's task view is removed.** The Inspector panel has no Tasks
  tab and no task view (its Result, Progress and Steps tabs, its Steer box
  and its live text). What only they used went with them, the styles
  included. The removed names are in `ci/retired.txt` as `task_panel`.

## Why

A person trusts work they can follow. A task is the unit of work, so it
gets a page that is obvious to find and that says, in the words the person
uses, what it did, how each step went, and what came of it. The technical
record stays one click away under each step's Details, for those who want
it, rather than being the view.
