# A started idea opens its task, and a delivered PDF opens

## What was wrong

The owner, 2026-11-30, from the phone: "Autonomous tasks from explore
don't create a new chat or provide an easy way to find the task.
Artifact does not open. Only downloads."

- Start on an idea in Explore's For you started a task with no
  conversation, as `2026-11-16-work-makes-no-thread.md` and
  `2026-11-21-ideas-go-to-explore.md` say it should. But the app only said
  "Accepted." and stayed on Explore. Nothing linked to the task. When it
  finished, "Since you were away · 1 finished · See what happened" opened
  the general Activity list, not the task.
- A delivered PDF in the file view said "cannot be shown here; download it
  from Files": Download was the only thing that worked. The file view
  showed only images and text (HTML runs live, as before).

## Choice

Work still makes no thread: the owner's two rulings stand. The task is
made easy to find instead:

- **Start opens the task.** When accepting an idea starts a task, the
  inbox answer names it (`Answer::Started`, `{ "ok": true, "task": … }`
  from `POST /v1/inbox/{id}` and the batch). The app says "Started. Here it
  is." and opens `#/task/{id}`. That page is the task's panel, live while
  it runs, with its result, files and steps. Scheduling an idea says
  "Scheduled." with Open Schedules.
- **One finished task while away opens it.** When the only thing since
  the last session is one finished (or stopped) task, the "Since you were
  away" box is titled by that task and opens it. With more than one, it
  opens Activity as before.
- **A PDF opens.** The file view (`#/file/{id}`, and a result's file
  rows) shows a PDF in a frame. The frame is built from the file's bytes
  in memory and typed `application/pdf` whatever the bytes hold, so
  nothing else can run as the app. In a browser an Open link above it
  hands the PDF to the device's own viewer. On a phone, an embedded PDF
  may show only its first page, so this matters there. The desktop app
  has no new tab to open, so it shows only the frame. One PDF is held at a
  time, and the one before is released. Each content policy (`index.html`,
  `ui/assets.rs`, `tauri.conf.json`) adds `blob:` to `frame-src`. Only this
  code makes blobs that it frames. The server still sends every file as an
  attachment (`library::attachment`).

## Verification

- `crates/magnus/src/inbox_admit_tests.rs`,
  `an_accepted_suggestion_names_the_task_it_started`: accepting an idea
  answers with the task it started. The task is the person's and has no
  conversation.
- `desktop/tests/find-started-work-check.mjs` (fast tier):
  - Start opens the task the server named, and Schedule points to
    Schedules.
  - The away box opens the one finished task.
  - The file view opens a PDF. A browser gets Open and the desktop app
    does not. Bytes that are HTML are still typed as a PDF. The PDF before
    is released.
  - Every policy frames `blob:`.

Neither passes on the code before this change.
