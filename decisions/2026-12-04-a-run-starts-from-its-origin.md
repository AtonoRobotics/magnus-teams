# A run starts from its origin: `start`

2026-12-04. From an architecture review of the kernel: about 25 places started
a run, and each filled in `NewRun`'s 15 fields by hand.

## What was wrong

- The thread a turn sits in was worked out by hand five times (its
  conversation, its taint, its project, the `ChatOrigin`). The schedule's run
  was built twice, almost word for word (`fire_schedule`, `fire_schedule_now`).
- The inbox's accepted suggestion did not go through `admit_new`. It made its
  own switch check, `admit_run`, `RunConfig` and `TaskCreated`, so any rule
  added to `admit_new` would have skipped it.
- Seven starters wrote what they record with the run in a separate write from
  it. A crash between the two writes left a run without its record. Examples:
  a sub-agent's limits, a whisper, a review's wake, a schedule's firing.
  `SubAgent` and `Compartment` were written before admission, so a refused
  child left them behind. A whisper and a shared-chat ask were woken before
  their `Whisper` event existed, so their first step could run without
  `whisper_context`.
- Undo started its run with `create_run`, which wakes it, and then spawned
  `drive` itself as well. That made two drivers on one run, and `step` holds
  no lock against that.
- Who starts a run in the log (`person:`, `review`, `poll`, `schedule:`,
  `outcome:`, `chat:`, `run:`, `kernel`) is read back by the state and the
  outcome ledger, but each starter spelled it out itself.
- `task_budget`'s four functions all returned the server's per-task budget.

## The choice

`start.rs`: a starter says where the run comes from (`Origin`) and what it
chose for it (`Given`). `Kernel::admit(Start)` refuses before anything is
written (a switch or a pause, the person's model access, the month's spend)
and returns a `Ready`. `Ready::before` and `Ready::after` add what is recorded
with the run, and `Kernel::go` writes it all in one write and wakes the run
once. `Kernel::start` is `admit` then `go`.

The origin decides:

- who starts the run in the log;
- the conversation it sits in, and for a turn the thread's transcript and
  taint (`Message`, `Outcome`, `Work`) or the transcript and taint of the
  thread as it will show (`Again`);
- the project, the thread's when it has one;
- ids fixed by a key (`Outcome`, `Work`);
- its instructions: review, chat or task;
- a schedule's modules (verifier, outcome return), label and quarantine.

`Given` holds only what the starter itself chose: a model, files, a title,
taint on top of the origin's, a lower budget, a grant or scope, fixed ids, an
experiment. A budget is never a figure the model put on a card or a schedule.
With no budget given, the run takes the server's per-task budget.

Two starters write the start's events inside a bigger write of their own:
the inbox's decision, and a message sent again (with the hiding and the
cancelled runs). They take `Ready::events()` and wake the run themselves.

Replaced and removed: `NewRun`, `Admitted`, `Kernel::create_run`,
`Kernel::admit_new`, `Kernel::create_task`, and `task_budget.rs`. Fixed on the
way: the inbox's own start, the separate writes, the undo's second driver,
the extra `wake` calls after a start, and the shared-chat ask's early
duplicate `refuse_new` and `admit_run`.

## Kept as it was

- No event changes. A run's kind is still read from the log as it was
  (`run/kind.rs`, 2026-11-13-run-kind), from who started it. The origin is
  now what decides that, in one place.
- The two chat stores (2026-11-13-one-chat-store-not-yet).
- `run::admission` decides what a run may use once it runs
  (2026-11-14-one-admission). `admit` here decides whether it starts.

## Tests

`start_tests.rs`, through the interface:

- what each origin names and places;
- a schedule's run carries what the schedule sets;
- a start and what it records are one write, in order;
- a refused start writes nothing.

The callers' own tests now start their runs through `start`.
