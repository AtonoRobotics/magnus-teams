# Artifacts and apps: Magnus Docs, Slides, Designs, and the tools people build

Proposal, 2026-12-05. Not built and not decided. It covers what Magnus has today, the plan for documents, slides and designs, and the plan for apps that people build and Magnus runs.

## The short version

Magnus already makes most of the pieces: pages in the chat, a slide deck with PPTX export, live HTML files, co-edited project files, Canva and Google Docs connectors, and an office toolchain in the sandbox. The problem is that each one lives only where it was made. A deck is a block inside one chat answer. A page is a file. A co-edited file has versions but is only a file.

The proposal adds **one new thing, an artifact**: a named piece of work with an owner, versions and a type. Doc, Slides, Design and App are types of artifact. Each type is a fixed renderer, written once by us, plus data that Magnus writes. That data is a set of JSON records keyed by id, and co-editing already merges JSON records by id and field (`shared/coedit/merge.rs`, `Format::Records`). That one choice gives every type, at no extra cost:

- version history
- three-way merge when Magnus and people edit at the same time
- agent edits that arrive as proposals in shared projects
- small edits (change one slide, one paragraph, one layer) instead of rewriting the whole file

Apps are the same artifact with three more things: a bridge (`window.magnus`) for storing records, reading connected data and asking Magnus; a manifest that lists the app's records and actions; and triggers, so a routine runs when a record changes. Magnus automates an app by reading and writing its records through one `apps` tool, inside the same boundary as everything else.

Build order: artifact store, then Docs, then Slides with design systems, then Designs, then Apps and app automation. Each step ships on its own.

## 1. What exists today

| Area | What works | Where it stops |
|---|---|---|
| Pages in chat | `magnus-ui` DSL with 21 elements and `magnus-html`, both streamed and editable by block id (`ui_edit`). Sandboxed frame with strict CSP, theming, auto-size. `html_screenshot` lets Magnus check its own page. | Pages are capped at 256 KB. They cannot call Magnus, keep state, read data or load a library. They live inside one chat answer. |
| Slides | The `deck` element has five layouts, PPTX/PDF export (`ui/deck.rs`) and a Present mode. | One plain template: no themes, charts or speaker notes. The image layout writes a placeholder. There is no slide store. |
| Documents | Library with origin tracking. A textarea editor (`doc-editor.js`). Co-editing with format-aware merge in shared projects. | Plain text only: no rich text, comments or tracked changes. Personal files have no versions (Save makes a new file). docx and pptx are check-out only. |
| Office formats | The sandbox has LibreOffice, python-docx, python-pptx, openpyxl, reportlab and matplotlib, and `deliver_file`. | Output is a one-off file. Magnus cannot reopen it as something it edits. |
| Connectors | Google Docs, Sheets and Slides (brokered). Canva (remote, 46 tools, `after.follow` and `after.show`). An MCP-Apps view host. | Microsoft 365 has no Word or PowerPoint tools. Canva's view is not drawn because it needs outside scripts. |
| Automation | Routine catalogue, schedules with budgets, app watches (polled). | There is nothing a person builds that Magnus can watch or act on. |

Neither the code nor `ci/retired.txt` has anything named app builder or mini-app, so this does not repeat a retired design.

## 2. The artifact

### What it is

| Field | Meaning |
|---|---|
| `id`, `title`, `type` | Type is `doc`, `slides`, `design`, `sheet` or `app`. |
| `owner` | A person, or a shared project. Same ownership rules as library files and project files today. |
| `data` | JSON records keyed by id: blocks, slides, layers or app rows. Kept as a `Change::Coedit` version chain. |
| `assets` | Images and fonts, stored as library files and referenced by id. |
| `theme` | Optional. A link to a design-system artifact. |
| `origin` | The chat, task or routine that made it, as library files record it now. |

A person's artifact is private. A project's artifact is edited by its members through the coedit rules that exist now: an edit on the current version lands, an edit on an older version merges, a conflict becomes a proposal, and Magnus's edits are proposals.

### How the model works with it

There is one tool, `artifact`, with actions, following `decisions/2026-12-03-one-tool-per-kind-of-work.md`:

| Action | What it does |
|---|---|
| `create` | Takes `type`, `title` and the first records. |
| `read` | Returns the records, or a range of them. A large artifact comes back as an outline plus ids, so a 40-slide deck never fills the context. |
| `edit` | Upserts and deletes records by id, against a `base` version. |
| `render` | Screenshots any record or range, like `html_screenshot`, so Magnus checks what it made by looking at it. |
| `export` | Writes docx, pptx, pdf, png or html into the library through the sandbox toolchain. |
| `list` | Lists the artifacts the run may see. |

Each action is declared separately, with its own risk and label. Writes to a project artifact go through the boundary as coedit writes do today. Tool descriptions state what each action does and nothing about what Magnus should say ([never tell the model what to say](../../decisions/2026-12-01-the-model-is-never-told-what-to-say.md)).

### How it shows

The chat shows a card linking to the artifact: a live thumbnail, the title and the version. An Artifacts pane (a new Nova page next to Files) opens it full size with the type's editor. The page renders inside the sandboxed frame we already have. The renderer for each type is a fixed, reviewed page served by the kernel, and only the data changes, so a type's page never runs code written by the model. Apps are the exception, covered in §4.

### What it replaces

Replaced means removed (AGENTS.md rules):

- The `deck` catalog element and `ui/deck.rs` are removed when Slides ships, along with deck CSS and the Present mode in `composed-frames.js`. The PPTX writer moves to the Slides export.
- `doc-editor.js` (the textarea) is removed when the Docs editor ships. Plain text and code files open in the Docs editor as a code block, or in a small code view that keeps its own name.
- `magnus-html` blocks and delivered HTML files stay. They are for a quick throwaway page. An artifact is for something kept and changed. They do different jobs, so nothing is replaced. If owners later find the two overlap, the rule says merge them then.

## 3. Docs, Slides and Designs

### Magnus Docs (`type = doc`)

**Data.** An ordered list of blocks, each a record:

```json
{"id":"b7","kind":"paragraph","after":"b6","text":[{"t":"Revenue grew "},{"t":"12%","b":true}]}
```

Block kinds are heading, paragraph, list item, quote, table, image, code, callout, divider, and an embedded chart or table that points at a sheet artifact. Order is a linked `after` field, so two people inserting in different places merge cleanly by record.

**Editor.** An in-house block editor in plain JavaScript, with no build step and no ProseMirror bundle. Each block is a `contentEditable` element. The editor works with:

- a toolbar for bold, italic, link and list
- a `/` command menu
- drag to reorder
- comments anchored to a block id

Comments are records too, so they merge. That keeps the UI rule (plain JS, JSDoc types) and is in proportion: documents for 5–50 person companies, not a Word clone.

**Magnus in the doc.** "Ask Magnus" from a selection starts a request with the block ids attached. Magnus answers with an `artifact.edit` that the person sees as a suggested change: accept or reject per block. In a shared project that is the existing proposal step, so one mechanism covers both.

**Import and export.**

- Export: docx through python-docx in the sandbox (styles mapped from the theme), PDF through LibreOffice or the browser VM's print, and Markdown.
- Import: docx, Google Docs and Markdown are converted to blocks (LibreOffice → HTML → blocks in the sandbox). An imported docx becomes editable and versioned, instead of the 8-hour check-out it gets now.
- The Google Docs connector already has create, append and read, so pushing a doc to Drive is an export target, not a new feature.

### Magnus Slides (`type = slides`)

**Data.** One record per slide:

```json
{"id":"s3","after":"s2","layout":"two-column","title":"...","body":[...blocks...],"notes":"speaker notes","chart":"sheet:42#A1:D9"}
```

Layouts belong to the theme, not to the slide. Changing the design system restyles the whole deck.

**Layouts.** Title, section, bullets, two-column, image-full, image-left, quote, big number, chart, table, timeline, comparison and closing. Each is an HTML/CSS template in the renderer, written to a 16:9 canvas.

**Charts.** Bar, line, pie and stat charts are drawn by the renderer from a sheet artifact or inline rows. The same specs export into PPTX as native charts through python-pptx, so a chart stays editable in PowerPoint.

**Images.** These come from the library, from `image_generate`, or from connectors (Canva or Drive), and are stored as artifact assets. That fixes today's placeholder.

**Export and present.**

- PPTX through python-pptx, mapping each layout to a slide master generated from the theme.
- PDF through the browser VM.
- Present mode moves here from the deck element.
- Google Slides export uses the brokered tools that exist (`slides_create_presentation` and `slides_append_slide`).

**How Magnus builds a deck.**

1. It writes the outline as slide records.
2. It renders the whole deck.
3. It looks at the thumbnails.
4. It fixes what overflows.

The `render` action exists so this loop is checked by eye, not by guesswork.

### Design systems (`type = design-system`)

A design system is an artifact holding the theme that Docs, Slides and Designs use: colours, type scale, fonts (uploaded as assets), logo, spacing, and slide masters. A company has one, and a project can have its own. A new artifact in a project picks up the project's design system. Magnus can make one from a website (the browser reads the CSS), from an uploaded brand PDF, or from an existing deck (python-pptx reads the masters).

### Magnus Designs (`type = design`)

**Data.** A fixed-size canvas (social post, story, poster, banner, A4 flyer, or a custom size) whose records are layers:

```json
{"id":"l4","kind":"text","x":120,"y":80,"w":600,"h":140,"z":3,"text":"...","style":"display"}
```

Layer kinds are text, image, shape, group and chart.

**Editor.** It lets people select, move, resize, edit text in place, use the layers list and snap to guides. Layers are positioned elements over one canvas, which plain JS handles without a canvas library.

**Size variants.** "Make an Instagram version" is one artifact with several frames that share layers by reference, not copies.

**Export.**

- PNG, JPEG and SVG through the browser VM's screenshot at 2×.
- PDF for print.
- Canva for anything that needs Canva's own editor: the existing connector's `import-design-from-url` takes the exported file.

**Images.** These come from `image_generate` and `image_edit` (both exist) and are stored as assets.

Designs comes last of the three because it is the largest editor. Canva covers people who need more in the meantime.

### Libraries the renderers need

The frame's CSP has `default-src 'none'`, so it loads no CDN. The kernel serves a small vendored set from the server under `/v1/ui/lib/`, and type renderers and apps may use those:

- a chart library
- a Markdown renderer
- a date library
- the Nova theme stylesheet

Each file is pinned by hash and allowed in the CSP by that hash or the server's own origin. Nothing else loads. This also answers the 256 KB cap: the cap stays for chat pages, and artifact renderers are served by the kernel, so they are not under it.

## 4. Apps people build that Magnus runs

### What it means

A person says "make me a tracker for client onboarding: name, stage, owner, next step, due date, and email me when something is overdue". Magnus builds two things:

1. **The app.** An HTML page with a table, a form and a board view.
2. **The automation.** A routine that runs daily, reads the app's records and emails the owner of anything overdue.

From then on the person and their team use the app, and Magnus works in it: it fills fields, moves cards, adds rows from emails, and answers "what's stuck?".

### The app artifact (`type = app`)

An app is an artifact with three parts.

**1. A page.** HTML, CSS and JS that Magnus writes, run in the sandboxed frame (opaque origin, no network). This is the one artifact type whose code the model writes, which is why it has no network and talks only through the bridge.

**2. A manifest** that says what the app is to Magnus:

```toml
[records.client]                 # a typed table in the app's store
fields = { name = "text", stage = "enum:lead,signed,onboarding,live", owner = "person", due = "date", next = "text" }

[actions.advance]                # something the page can do, Magnus can call
input = { id = "record:client" }
class = "reversible_write"       # the same classes as connector tools

[capabilities]
connectors = ["google:gmail.read"]   # granted by the person, per app, never inherited
ask = true                           # the page may ask Magnus a question
```

**3. A store.** Its records are the artifact's data, which brings back the benefits from §2: versions, merge, history and proposals.

### The bridge: `window.magnus`

The frame's message channel (today it carries only `magnus:resize` and `magnus:theme`) gains a small, typed API. The host page calls the kernel as the person viewing. JSDoc types come from the Rust wire types, as the UI rules require.

| Call | What it does | Boundary |
|---|---|---|
| `records.list/get/put/delete` | Reads and writes the app's own store. | The viewer's rights on the artifact (owner, or project member). |
| `connectors.read(tool, input)` | Reads connected data the manifest names and the person granted. | Reads only. Runs through the boundary as the viewer, with the viewer's own access. |
| `ask(prompt, {records})` | Starts a Magnus request from the app. | A new request, labelled as outside data and never an approval, exactly as `form` and `action` are today. |
| `actions.run(name, input)` | Runs one of the app's declared actions. | Classed like a connector tool. Irreversible and financial actions need the person's approval. |
| `files.pick/save` | Adds a file to the library or picks one from it. | The viewer's library. |
| `viewer()` | Returns who is looking. | Name only. |

An app never holds a token and never reaches the network. Everything it does passes through calls the kernel already knows how to judge. A shared project's app works as the project chat works today: each member who opens it acts with their own access, and the app's store belongs to the project.

### How Magnus automates an app

A new `apps` tool (one tool with actions) lets Magnus:

- find the person's apps and read their manifests
- read and write records
- run declared actions

To Magnus, an app looks like a connector whose server is our own store. That reuses the tool classes, the approval rules and the timeline.

Triggers are a new watch source: an app's record changes are events in the kernel, so `[[watch]]` on an app needs no polling. A routine can run on a cadence (exists), on "a record of type X is created or changed where …" (new, native), or when Magnus is asked (exists). The overdue email in the example is a routine with a daily cadence, the app as its required connector, and instructions with `{placeholders}`, which is the routine catalogue format that exists today.

### The app catalogue

Apps a person built can be shared to a project (the project owns the store; members use it) and published as templates in the company's catalogue. A template is the page plus the manifest, with no records. Over time this becomes the "routine catalogue" for apps: CRM-lite, onboarding tracker, inventory count, expense log, hiring pipeline, content calendar, and time off. Each template comes with routines that already work against it.

### Why not let apps call the internet or the model directly

- Network from model-written code is the obvious exfiltration path. Every read and write going through `window.magnus` means the outbound checks, the taint gates (`decisions/2026-11-30-taint-gates-what-is-sent.md`) and the audience rules see app traffic the same way they see chat traffic.
- `ask` going through a normal Magnus request (not a raw model call) keeps one principal per run, one budget and one log. It also keeps one place where spend is counted, which matters for the Admin spend page.

## 5. Build order

Each step is its own set of commits, with tests and a decision record, and ships alone.

1. **Artifact store and tool.** The artifact entity on the coedit version chain, the `artifact` tool (create, read, edit, render, list), the chat card, and the Artifacts page with a read-only renderer. The test: two edits to the same artifact from different bases merge by record.
2. **Docs.** The block editor, comments, Magnus suggestions, docx/PDF/Markdown export, and docx import. Remove `doc-editor.js`.
3. **Slides and design systems.** Themed layouts, charts, speaker notes, assets, PPTX with native charts, Present mode. Remove `deck` and `ui/deck.rs`, and add `deck` to `ci/retired.txt`.
4. **Vendored UI libraries** under `/v1/ui/lib/` with hash-pinned CSP. This is needed by 3, so it lands with it.
5. **Designs.** The layer editor, size variants, PNG/SVG/PDF export, and handoff to Canva.
6. **Apps.** The app type, manifest, `window.magnus` bridge, and per-app capability grants.
7. **App automation.** The `apps` tool, record-change watches, routines against apps, the project-owned store, and company templates.

Steps 2, 3 and 5 depend only on 1. Step 6 depends only on 1 and 4. They can run in parallel once the store lands.

Office interop that is useful on its own: add Word and PowerPoint tools to `brokered/microsoft-365` (upload, convert and read a docx or pptx in OneDrive through Graph), so export targets match what Google gets.

## 6. Decisions for the owner

These touch the rules in AGENTS.md (data, privacy, a new promise), so they are the owner's to make:

1. **Public links.** Can an artifact or app be shared with people outside the company (a client opens a deck, or a customer fills in an app's form)? *Recommendation:* not in the first version. Later, read-only public links for docs, slides and designs only, never for apps, because an app's bridge acts as a signed-in person.
2. **Unattended app actions.** Can a routine run an app's `reversible_write` actions without asking, as schedules do with reversible connector writes today? *Recommendation:* yes, the same rule as connectors. `irreversible` and `financial` always ask.
3. **Who pays for `ask` from an app.** A shared app's `ask` runs as the viewer, so it is billed to the viewer, as a chat message is. *Recommendation:* yes, with the app's name on the spend line.

Everything else here follows from the spec and the decisions already made, and can be decided while building.
