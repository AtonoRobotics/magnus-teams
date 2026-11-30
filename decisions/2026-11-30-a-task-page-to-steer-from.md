# A task with no conversation has a page to steer it from

## What was wrong

The owner, 2026-11-30: "There needs to be a place to view a task that is
started without a chat. The tasks tab is evidence only. It does not provide
a way to view, steer, change a task." Then: "build a proper task page I can
steer from. It should allow full inspection and editing of the tasks plan
and steps if applicable."

Work makes no thread (`2026-11-16-work-makes-no-thread.md`), so a task
started from Explore, a schedule or the Tasks list has no conversation. Its
`#/task/{id}` opened as the panel beside the person's latest conversation,
which was another one. On a phone that panel is a narrow drawer. Its Steer
box had no handler, so nothing was sent. Its plan could only be read.

## Choice

- **A page of its own.** `#/task/{id}` for a task with no conversation is a
  page (`task-page.js`). Opening such a task from anywhere (Tasks, a box,
  Start on an idea) goes there, not beside another conversation. A task
  with a conversation still opens beside it.
- **Where it stands.** The page shows:
  - the task's title and status, and what it waits on;
  - Pause, Resume, Stop, or Delete once it has ended, and its project;
  - the decisions it waits on, as the same cards as everywhere;
  - its live text while it writes.
- **Steer.** A box under where it stands sends an instruction that Magnus
  reads before its next step. If the task is paused, it is "Steer and
  continue". If it waits on the person's answer, the instruction waits with
  it and nothing resumes it past the question. Once the task has ended, the
  box holds its request to change and starts a new task from it: an ended
  run is not reopened.
- **The plan, edited.** While the task is at work, the person can edit any
  step's goal, its "done when" and its status, and can add, move or remove
  steps. Save sends the plan with the version it was made from
  (`POST /v1/tasks/{id}/plan`). The server takes it only from the task's
  owner, only while the task has not ended, and only if the plan has not
  changed since that version. It keeps the id, goal, status and
  "done when" of each step, and the same shape rules as `task_plan`
  (`run::validate_plan`) apply. Their plan becomes the task's plan as its
  next version, the same `Plan` event the agent writes, with the person as
  its actor. The agent is told it in a notice, as a steer is, with every
  step listed, and is woken if it is running. It follows that plan from its
  next step and keeps it current with `task_plan`.
- **Every step.** "Show every step" lists the run's steps, each tool call
  with its input, result and gate decisions, and the notices it was given,
  the person's steers and plans among them.
- **Its result** leads once it has ended: what it delivered, its files, how
  it was checked and the person's verdict.
- The panel's Steer box beside a conversation now sends, through the same
  call.

## Verification

- `crates/magnus/src/api/task_plan_tests.rs`:
  - the person's plan becomes the task's, as the next version, keeping only
    the fields a person may set, and the agent is told every step;
  - an edit is refused for someone else's task, for an empty plan or a step
    with no goal, for an older version, and once the task has ended. A
    refused edit changes nothing.
- `desktop/tests/task-page-check.mjs` (fast tier):
  - the page shows where a task stands, with the right controls;
  - a plan edited in place (changed, added, moved, removed) is sent as
    edited, with its version;
  - steering a running task sends it, a paused one is steered and resumed,
    and one waiting on an answer is never resumed past it;
  - an ended task says so, has a read-only plan, and starts a new task from
    the changed request;
  - `#/task` draws the page, opening a task elsewhere goes there, the
    panel's Steer box sends, and the server serves the script.
- `desktop/tests/server-check.mjs` covers the two new client calls.

Neither passes on the code before this change. A run of the real server
with a scripted model, in a phone-sized and a desktop browser, went from a
Tasks row to the page, edited and saved a plan, steered the task, paused it
and steered it again, and started a finished task again.
