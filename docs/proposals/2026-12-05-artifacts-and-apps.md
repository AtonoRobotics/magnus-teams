# Artifacts and apps: Magnus Docs, Slides, Designs, and the tools people build

Proposal, 2026-12-05, revised the same day after the owner's direction. It is not built yet.

## The owner's requirements

- **Magnus makes the artifact.** People may have no Office, LibreOffice or Google account. Magnus writes the document, deck or design, shows it in the Magnus app, and hands over finished files (PDF, PNG, DOCX, PPTX) made on the server. Nothing depends on software the person has installed.
- **As few tokens as possible.** The model writes the content once, in the most compact form it already knows. It changes a few words instead of rewriting a whole page. It reads an outline instead of the whole artifact, and it never writes styling.
- **One clean pipeline.** There is one source format, one compiler, one renderer, one way to edit, one way to merge and one exporter. They are shared by chat answers, Docs, Slides, Designs and Apps. Wherever two pieces of code do the same job today, the plan deletes one of them.

## 1. Most of what is needed already exists, in separate places

Chat answers are already Markdown with `magnus-ui` blocks, a line-based format of about 40 tokens a block. The model is told about it on every run (`tools_ui.rs` `CATALOG`) and writes it fluently. What exists:

| Piece | Where | Job |
|---|---|---|
| Format and compiler | `ui/spec.rs` (Rust), with a streaming twin in the client. Both are held to `desktop/tests/fixtures/ui-spec.json`. | Turns text into components. |
| Elements | `ui/catalog.rs`: 21 elements (heading, table, charts, stat, timeline, image, form, deck…) | The vocabulary. |
| Renderer | The client's component drawing, the Nova theme, and `html-frame.js` | Components become a page. |
| Edit | `ui_edit`: search and replace on a named block | Changes a few words cheaply. |
| Merge and versions | `shared/coedit`: `Format::Text` merges by paragraph, keeps history, and makes agent edits proposals | Several editors. |
| Headless render | `html_screenshot` in the browser VM, network off | Gives Magnus eyes, and can produce PDF and PNG. |
| PPTX writer | `ui/deck.rs`: OOXML written by hand, with no dependencies | A real Office file with no Office. |

What is duplicated or missing:

- `deck.rs` also writes PDF by hand (`pdf_text`, `page_stream`). That is a second PDF path beside the browser, and a worse one.
- `doc-editor.js` is a third way to edit text, a textarea with no link to blocks.
- Delivered files made in the sandbox with python-docx or LibreOffice are a fourth way to make a document. They cost the model hundreds of tokens of script for each file, and the model cannot reopen the result.
- None of it has a name or an owner, so a deck lives inside one chat answer and is lost after it.

The plan is to give these pieces a name and an owner, and to delete the duplicates.

## 2. The design

### An artifact is Markdown with `magnus-ui` blocks, plus a type

```
artifact { id, title, type: doc | slides | design | app, owner: person | project, theme?, origin }
source   = Markdown + magnus-ui    (the same text a chat answer is)
versions = coedit version chain   (Format::Text, paragraph merge)
```

There is no new format and no JSON schema. A **doc** is an answer that is kept. A **deck** is the same text with one slide per section:

```
---
slide layout=title
# Q3 review
Northwind Ltd · October
---
slide layout=chart
## Revenue by month
line_chart labels=Jul,Aug,Sep
  series Revenue values=41,44,52
---
slide layout=bullets
## What changed
- Two new retail accounts
- Churn down to 3%
```

That deck is about 70 tokens. Today's sandbox route costs about 600 tokens of python-pptx script for the same deck, and the deck cannot be changed afterwards.

A **design** is the same again, with a canvas size and a layout:

```
design size=1080x1350 layout=hero-image
image file=f_9 role=background
# Summer sale
text "Up to 40% off, this weekend only"
```

Layouts come from the theme. The model chooses a layout and fills its slots. It never writes coordinates or CSS. People move things by hand in the editor, and the editor writes the change back as a layout override on that one design.

### One pipeline

```
source (Markdown + magnus-ui)
   │ ui/spec.rs   (the one compiler)
   ▼
components ── theme (design system: colours, fonts, logo, layouts)
   │
   ├─► client renderer ─► Magnus app (chat card, Artifacts page, editor)
   ├─► same renderer in the browser VM ─► PDF, PNG, thumbnails, checks
   └─► ooxml writer ─► DOCX, PPTX
```

There is one renderer. The page the person sees is the page the browser VM prints to PDF and photographs for PNG. What the person sees is what they download, and there is nothing to keep in step.

There is one OOXML writer. `ui/deck.rs` becomes `artifact/ooxml/`, a shared zip and XML core with `pptx.rs` and `docx.rs` on top. Both are written from components with no dependencies. Charts become native Office charts, so they stay editable in PowerPoint or Word.

Nothing on the export path calls LibreOffice, python-docx or Google. Those stay in the sandbox for the work they already do, such as reading files people attach.

### One tool, few actions

`artifact`, one tool for this kind of work (`decisions/2026-12-03-one-tool-per-kind-of-work.md`):

| Action | Input | What the model gets back |
|---|---|---|
| `create` | type, title, source | id, version, and the check findings (below) |
| `edit` | id, base, `find` and `replace` | The new version and the findings. This is `ui_edit` moved here, the same mechanism for answers and artifacts. |
| `read` | id, optionally a section | By default, an outline: headings or slide titles, with sizes. A full section only on request. |
| `export` | id, format | A file in the library, and a one-line result |
| `list` | optional filter | Ids and titles |

The tool description says what the actions do and points to the format the run already has. That costs about 120 extra tokens a run, read from cache after the first call.

### Checks as facts, not screenshots

After `create` and `edit`, the server lays the artifact out in the browser VM and returns only what is wrong, as text. For example: "slide 4: the body overflows by 3 lines", "design: the headline is cut off at 1080 px", "image f_9 not found". Then the next small edit fixes it.

A screenshot is about 1,500 tokens. The finding is about 15, and when nothing is wrong it costs nothing. `html_screenshot` stays for the rare case where Magnus needs to see the page.

### Themes are design systems, not CSS

A theme is a short Magnus-UI block, so it is source too:

```
theme name=Northwind colours=#0B3D91,#F2A900,#F7F7F7 fonts=Inter,Inter logo=f_12
```

The renderer turns it into CSS variables. The OOXML writer turns it into an Office theme and slide masters. A project's theme applies to every artifact made in the project. Magnus can derive one from a website or an uploaded deck, and it costs one line to store.

### People edit in the Magnus app

The Artifacts page shows the rendered artifact, with an editor on top of the same components. The editor offers:

- text typed in place
- slides reordered by drag
- tables edited as cells
- design layers dragged

Every change is written back as an edit to the source, so a person and Magnus edit the same text and coedit merges them. "Ask Magnus" on a selection sends only the ids of the selected sections, not the whole artifact.

## 3. Apps people build that Magnus runs

An app uses the same artifact and source, plus a store of records and a short manifest. A tracker is:

```
app records=client(name, stage:lead|signed|onboarding|live, owner:person, due:date, next)
table records=client view=board group=stage
form records=client fields=name,stage,owner,due,next
```

That is three lines. The `table` and `form` elements exist already and gain a `records=` binding to the app's store. Most business apps (trackers, logs, simple CRMs, checklists, request forms) never need script.

Where an app needs something the elements cannot do, it adds a `magnus-html` block, and that block talks only through `window.magnus` (records, connector reads as the viewer, ask Magnus, and the app's declared actions). The frame has no network, as `magnus-html` has today.

**How Magnus automates it.** Magnus works on apps through one `apps` tool: list apps, read and write records, run declared actions. Record changes are kernel events, so a routine can trigger on "a client's `due` passed" with no polling.

The rules that hold for apps:

- **Access.** Every bridge call runs as the viewer, through the boundary, with the viewer's own access. An app never holds a token.
- **Asking Magnus.** `ask` starts a normal Magnus request, labelled as outside data and never an approval.
- **Declared actions.** These carry connector tool classes. Irreversible and financial actions ask the person.
- **Shared apps.** A project's app keeps its store in the project, and each member uses it with their own access.
- **Templates.** A template is an app without records, plus routines that already work against it. Templates go in the company catalogue.

## 4. What is removed

Under the rule that replaced means removed, each item goes in the same commit as its replacement:

| Removed | Replaced by |
|---|---|
| The `deck` catalog element, its compiler entries and its Present mode | A `slides` artifact. Present mode moves to the Artifacts page. |
| The hand-written PDF in `ui/deck.rs` (`pdf_text`, `page_stream`, `wrapped`) | PDF from the browser render, one path for every type |
| `ui/deck.rs` as a module | `artifact/ooxml/pptx.rs` on a shared OOXML core |
| `ui_edit` as its own tool | `artifact.edit`. Answers' named blocks are edited through the same action. |
| `doc-editor.js` (the textarea) | The artifact editor. Plain text and code files open in a small read-only code view. |
| The `CATALOG` text describing `deck` | One line on the `artifact` tool instead |

`deck` and `ui_edit` go into `ci/retired.txt`.

What stays, and why:

- **`magnus-html` and delivered HTML files.** The bespoke page and widget cases.
- **The sandbox office tools.** They read attachments. They do not make artifacts.
- **The streaming client compiler.** It is the one twin that already exists, held to the shared fixture.

## 5. Module layout

```
crates/magnus/src/artifact/
  mod.rs       Artifact, Type, Owner; routes
  store.rs     on the coedit version chain (no new storage)
  tool.rs      the `artifact` tool and its actions
  outline.rs   source → outline for `read`
  check.rs     browser-VM layout → findings
  theme.rs     theme line → CSS variables and Office theme
  ooxml/       zip.rs, pptx.rs, docx.rs
desktop/ui/
  artifact-view.js    the Artifacts page, card and thumbnail
  artifact-edit.js    the editor over components
```

`ui/spec.rs`, `ui/catalog.rs` and the client renderer are used as they are, with the slide, design and app layouts added. Each file stays well under the 800-line limit.

## 6. Build order

1. **Artifact store, tool and Docs.** `artifact/` with create, edit, read, list. Answers' blocks are edited through `artifact.edit` (remove `ui_edit`). The Artifacts page. PDF export through the browser. The tests:
   - two edits on different bases merge
   - PDF export matches the screen render
2. **Slides.** Slide layouts in the renderer, the OOXML core, PPTX with native charts, and checks. Remove `deck` and the hand-written PDF.
3. **Themes.** The theme line, project themes, and DOCX export on the shared core.
4. **Designs.** Canvas sizes, layouts, PNG export, and drag overrides in the editor.
5. **Apps.** The records store, `records=` on `table` and `form`, `window.magnus`, and the `apps` tool.
6. **App automation.** Record-change triggers for routines, and company templates.

## 7. Decisions for the owner

Each is about data, privacy or spend, so it is not mine to decide.

1. **Public links.** Can an artifact be opened by someone outside the company? I recommend read-only links for docs, slides and designs later, and never for apps.
2. **Unattended app writes.** I recommend the same rule as connectors: changes that can be undone may run unattended, and irreversible or financial changes always ask.
3. **`ask` from a shared app.** I recommend billing it to the viewer, with the app's name on the spend line.
