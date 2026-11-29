# What Town's onboarding has that Magnus doesn't

Status: proposal, 2026-11-28. One part is decided. The owner ranked three
of Town's features as the most relevant to Magnus: the routine catalogue,
iMessage and Telegram (decision `2026-11-28-routine-catalogue-imessage-telegram`).
They come first below, as C1–C3. The rest is not decided. Its target is the
Magnus Back-Office Coworker spec (rev 524,
https://claude.ai/artifact/Gjqq3tmnzvnSJVQ88jCrgq). Where
Magnus today differs, a note says so. The memory section at the end applies
to both.

Sources: the owner's five screenshots of Town's onboarding and main thread,
and these town.com pages, read on 2026-11-28: home, /pricing, /trust,
/routines, /docs, /docs/features/wiki, /docs/features/context-and-memory,
/docs/getting-started/reaching-your-townie and /docs/features/scheduling.

## What Town does

Town sells a personal assistant called a "Townie". It works across email,
calendar and connected apps. Its tagline is "Learns how you work, then gets
to work." Onboarding has about nine steps, one per screen:

1. **Make your Townie yours.** A name with a shuffle button, a cartoon
   avatar and a tagline ("Friendly fixer"). It also sets a personality
   ("Balanced, thoughtful, and clear"), a voice for talk mode ("Marin"),
   and gives the Townie its own address (ray@town.com). That address
   answers only the owner's email: "Other people cannot trigger your
   Townie by emailing this address."
2. **Connect your work inbox.** One button each for Gmail and Outlook. The
   screen lists what connecting gives you: draft replies, meeting prep,
   follow-ups and per-routine account access. Each account is labelled,
   and replies come from the account that received the mail. Connecting a
   work inbox doubles the free trial from 7 to 14 days. A privacy line
   reads: "encrypted and never sold. AI training requires your opt-in."
3. **Scheduling preferences.** Working hours, meeting distribution
   ("consolidate onto busier days"), and recurring rules (lunch,
   no-meeting days, focus time) that are each set to Prefer, Avoid or
   Never. The docs add buffers, daily meeting caps and a default
   conferencing tool.
4. **Reach Ray anywhere.** Email (connected by default), a Slack bot,
   text messages including group texts, WhatsApp, Telegram, an iOS app,
   and a Mac app. The Mac app adds iMessage, contacts and voice. Slack
   has a "Remind me later" button. Memory is shared across every channel,
   and "your Townie only works for you, even on a group thread."
5. **The main thread.** The Townie opens with a welcome. It then gives
   suggestions drawn from the person's own mail, in two groups:
   - "Set up a routine once": an evening loose-ends sweep, weekly
     re-engagement drafts, and "help me find a daily task to automate".
   - "Hand off some work": introductions I promised, getting a CI workflow
     green, delivering a client's email batch.

   Each suggestion starts its own thread. The welcome ends with "I'm still
   putting your wiki together … I'll notify you when each is ready."

Behind the screens:

- **A wiki about you.** It is built from "your profile, saved memories,
  and recent activity". It holds profile, preferences, communication
  style, work patterns, goals and projects. People can edit it by hand or
  "with chat". A separate memories page lists each saved memory, and each
  memory can be up to about 1,000 tokens. "Memories don't change approvals
  or permissions."
- **Learns your style** from the mail you sent from each account.
- **Reads live and copies nothing.** "Town doesn't copy or index your
  inbox." Slack and Drive are searched on demand.
- **79 ready-made routines.** People can also write their own in plain
  words, run on a trigger or a schedule, and run some "once per account".
- **Need to Know and Suggestions**: a feed of things to look at and work
  the Townie offers to take on.
- **Approvals.** "Town never sends emails or calendar invites without
  your approval."

## How it compares

Each row gives what Town does, what the spec already covers, and a verdict.
**Adopt** means take it as it is, **adapt** means take it in a Magnus form,
and **skip** means leave it out. The verdict's reason is in the proposals
below.

| Town | In the Back-Office spec | Verdict |
| --- | --- | --- |
| Builds a profile from mail before you ask | The company page fills itself in within 60 seconds, every line linked to its evidence | Already covered, and the spec is stronger |
| Style learned from sent mail | A private style page for each person | Already covered |
| Suggestions from your own mail, one tap each | Your own Magnus offers routines it saw repeated, meeting prep, and drafts for waiting threads | Already covered. **Adapt** the two groups and the "find me something" entry (P6) |
| A wiki about you: goals, projects, work patterns | Each person has a page of facts, but it says nothing about priorities, role or working pattern | **Adapt** as a "You" page (P3) |
| Its own address; CC it on threads | Forwarding a thread opens a case, but no address is defined | **Adopt** a Magnus address for each principal (P1) |
| Slack bot, text, WhatsApp, Telegram and mobile for reaching the agent | Needs-you items and approvals go "in the channel the person uses", but only Slack is named | **Adopt**: Slack as Magnus's own app, as Claude does it; name the other channels and bind each to the person (P2) |
| Answers only its owner, even in a group thread | One principal per run, and a person's Magnus replies only to that person | Already covered |
| Scheduling preferences | Only "availability" as a personal fact | **Adapt** to working hours and time zone only (P4) |
| Account labels; per-routine account access; reply from the receiving account | Shared mailboxes are ticked at sign-in, and Magnus sends from the person's mailbox | **Adopt** labels and per-routine accounts (P5) |
| "Still building your wiki … I'll notify you" | The page fills within 60 seconds, and discovery carries on afterwards without telling anyone | **Adopt** a notice when discovery adds something worth a look (P6) |
| "Introductions I promised", each with its next step | "Follow-ups on what they promised" | **Adapt**: a promise is a case (P7) |
| A privacy line on the connect screen | "Mailboxes are never copied" is in the spec but not shown to people | **Adopt** one line (P8) |
| Connecting a work inbox doubles the trial | Customers pay per closed case | Needs the owner's decision (Open questions) |
| Name, avatar, personality and voice pickers | Personas that dictate judgement are banned | **Skip** personality. Name and avatar are the owner's call (Open questions) |
| 79-routine catalogue, plus routines written in plain words | Offers come only from evidence. (The spec's "There is no catalogue to choose from" is about systems to connect, not routines.) | **Adopt**, ranked by evidence (C1) |
| Telegram | Not in the spec | **Adopt** as a channel to your own Magnus and to the company's (C2) |
| Mac app with iMessage and contacts | Not in the spec | **Adopt** through the desktop bridge on a macOS build (C3) |
| Meeting recording on iOS | Not in scope | **Skip** |

### Magnus today

This is the current product (code read on 2026-11-28), for the parts
someone could build before the new repo exists:

| Area | Exists | Missing |
| --- | --- | --- |
| First run | A 3-step setup wizard (`desktop/ui/onboarding.js`); an automation discovery wizard; openers that propose 2–3 takeovers at first sign-in and at each new connection (`openers.rs`) | Any question about the person (role, priorities); a page that fills itself in from evidence |
| Identity | "<Name>'s Magnus", a fixed character, a cosmetic avatar, one read-aloud voice set by the server admin | Renaming; an address |
| Channels | The app, shared projects, approvals on a mobile web page (`mobile-approve.js`), and email *to* Magnus through the person's own mailbox | Slack or Teams as a channel to Magnus; SMS, WhatsApp, Telegram; talk mode |
| Memory | Facts (300 characters, `same_fact`), `memory_write`/`forget`/`search`, Settings → Memory & Promises, relationship notes, a commitments ledger, a suggestion ledger | Facts learned from mail or calendar (refused by design: only the person's words); taste memory; a "You" page |
| Context | Up to 4 KB of facts plus relationship notes, commitments and suggestions in every personal run (`memory_context.rs`, `relationship.rs`) | — (the spec injects much less: see M4) |
| Hours | Time zone, working hours, quiet hours, 5 interruptions a day (`proactive/windows.rs`) | Guessing them from the calendar |
| Accounts | One account per app, with its address shown | Several accounts of one app; per-routine accounts |
| Company | Org bundle with `people/`, `entities/`, `conventions/` (`bundle.rs`); knowledge bases; policy layers | Any UI or onboarding that fills the bundle |

The biggest gap in both products is the same: no screen tells Magnus who the
person is and what they are responsible for. Town fills that gap with its
wiki. The spec fills the company's half with the company page. The person's
half, P3 below, is still missing from both.

## The onboarding, end to end

This is the order a new person goes through. Each step points to the
proposal that defines it. It replaces today's 3-step setup wizard and the
separate discovery wizard (`desktop/ui/onboarding.js`). Both are removed in
the same change, including the "How Magnus Works" simulator and "Pick a
Task". Every step except sign-in can be skipped. Whatever is skipped comes
back later, inside the work (P2's "Remind me later", and the spec's "after
the first day").

| # | Screen | What it does | Defined in |
| --- | --- | --- | --- |
| 1 | Sign in | Google or Microsoft. One consent covers mail, calendar, contacts and files. One line of privacy terms sits under the consent. | Exists; P8 |
| 2 | Your accounts | Lists the mailboxes and shared mailboxes it found, each labelled, with the ones carrying work already ticked. "Add another account" connects one more. | P5 |
| 3 | Reach your Magnus | One row each: the app on your phone (approvals), Telegram (Connect), iMessage (Mac only: Install), and Slack (Connect when an admin has installed it, otherwise "Ask your admin"). A connected row shows ✓. | P2, C2, C3 |
| 4 | Your hours | Time zone and working hours, already guessed from the calendar and from when the person sends mail. One tap confirms. | P4 |
| 5 | Your Magnus | Lands in the main conversation. The opening message groups offers drawn from evidence into "Hand off now" and "Keep running", each startable with one tap. Below them: "Find me something to take on" and "Browse routines". It ends with: "I'm still reading your mail. I'll tell you when your page is ready." | P6, C1 |
| 6 | Later, once | One message when discovery is done: "Here's what I know about you". It links to the "You" page, where Magnus noticed items each have Keep and Wrong buttons. | P3, M3 |

An organization's first person also sees the spec's company page and its
Decide screen between steps 4 and 5. Teammates who sign in later skip
those, because their cases are already assigned.

## First: the owner's three

### C1. A routine catalogue

Town has 79 ready-made routines. Magnus has 11 playbooks hard-coded
in the page (`PLAYBOOKS` in `desktop/ui/discover.js`), each with a prompt,
a schedule and the apps it needs. The spec has only offers drawn from
evidence. The catalogue joins the two ideas: people can browse, and the
evidence decides what comes first.

**What a catalogue entry is.** One data file per routine, beside the
connector catalogue (`catalog/routines/<id>.toml`). The server reads and
validates it at startup, and the app gets it as one wire type defined in
Rust. Each entry has:

| Field | For example |
| --- | --- |
| `id`, `title`, `outcome` (one line) | `overdue-invoices`, "Overdue invoice sweep", "Every overdue invoice has a reminder drafted or a case open" |
| `category` | Inbox, Purchasing, Receivables, Payables, Customers, Meetings, Office ops |
| `requires` | Connectors it needs (`google-gmail` or `microsoft-outlook`, `xero` or `quickbooks`) |
| `when` | A default schedule ("weekdays 08:00"), or an event ("an invoice passes its due date") |
| `instructions` | What the work is, what done looks like, and which systems and documents are involved. Never a reasoning script (spec rule) |
| `inputs` | What to fill in at install, such as which mailbox, which counterparties or what day. Each is pre-filled from evidence |
| `per_account` | Whether it runs once for each connected mailbox, as Town's "once per account" does |
| `mode` | Handle it or Just track, by default |
| `principal` | Person or company. The overdue-invoice sweep belongs to the company's Magnus, and a morning brief to the person's |

**How people see it.** The catalogue is a page in Explore, filtered to the
systems the company has connected. Each entry that discovery has seen
evidence for carries that evidence and sorts first: "You chased 6 overdue
invoices by hand in the last 4 weeks." Entries with no evidence come after,
by category. Onboarding's offers (P6) are the top of this same list, so
there is one source and not two.

**Installing** takes one tap. It copies the entry's instructions into a new
routine and fills its inputs from evidence. The installed routine is the
person's or company's own from then on, and they edit its instructions
like any other routine. A routine someone writes in plain words is saved
the same way. A company can share one of its own routines as a company
template, so a teammate installs it with one tap. That is Town's library,
plus the part a company needs.

**The first set** is about 30 entries, sized for the first processes and a
person's own day:

- Inbox: morning brief, evening loose-ends sweep, follow-up on unanswered
  sent mail, decline cold outreach.
- Purchasing: PO confirmation chase, shipments due today, late-delivery
  sweep, supplier price-list watch.
- Receivables: overdue invoice sweep, Monday AR summary, payment-received
  matching.
- Payables: bills due this week, invoice-to-PO match.
- Customers: unanswered customer threads, refund-request sweep.
- Meetings: meeting briefing, post-meeting follow-up drafts.
- Office ops: Friday expenses, Monday stock count, month-end reminders,
  reconnect with quiet customers.

**Replaced means removed.** The catalogue replaces `PLAYBOOKS` and the
discovery wizard's matching. The same commit deletes both, along with
their tests and the word "playbook" where users see it. "Playbook lessons"
in Memory is a different feature and stays.

### C2. Telegram

Telegram is a channel to Magnus, built on the Telegram Bot API. It is the
first personal channel to build after the app, for three reasons: it's
free, it needs no business approval, and it can run without opening an
inbound port.

- **One bot per server.** In the cloud this is our bot. A company running
  on its own premises creates its own bot with BotFather and puts the
  token in the vault, so secrets still come from the vault only. Cloud
  servers receive updates by webhook and check Telegram's secret-token
  header. Servers on premises use long polling (`getUpdates`), so they
  need no inbound port.
- **Linking binds the Telegram account to one person.** In the app, under
  Settings → Channels → Telegram, "Connect" opens
  `t.me/<bot>?start=<one-time token>`. The token expires after a few
  minutes, set as a named constant. The bot's `/start <token>` binds that
  Telegram user id to the person. A message from an unbound account gets
  one fixed reply, and nothing runs. Unlinking is done in the app or with
  `/stop`.
- **A message is the person talking to their own Magnus.** It runs as that
  person's principal, in the same conversation the app shows, so memory
  and context carry across channels. It counts as the person speaking, so
  the memory rules for a person-authored run apply.
- **Needs-you items and approvals arrive with buttons**: Approve, Change
  and Reject, as an inline keyboard. A tap checks the binding and that the
  item is still pending, then records the approval with `channel:
  telegram`. Quiet hours and the interruption budget apply as they do in
  the app (`proactive/windows.rs`).
- **Voice notes** go to the existing transcription (`/v1/transcribe`).
  **Photos and documents** (receipts, delivery notes, a supplier's price
  photo) become attachments on the case: fetched when needed and
  temporary, like every other attachment.
- **Groups** are answered only by the company's Magnus, and only with
  company scope. An admin links the group to the company or a project.
  The bot keeps Telegram's privacy mode on, so it sees only mentions and
  replies to it.
- **Tell people the privacy terms where they connect.** Bot chats are
  not end-to-end encrypted, and the connect screen says so in one line.

Reading the person's own Telegram chats, for suppliers who use Telegram,
needs Telegram's user-account API. That is a separate connector, built
later and only if asked for.

### C3. iMessage, through the Mac

Many small-company owners run their suppliers, drivers and customers
through iMessage. Apple offers no server API for it. Town reaches it
through its Mac app, and Magnus can do the same with what it already has.

**The desktop bridge already does the hard part.** `desktop/src-tauri/src/bridge.rs`
lets the server call programs on the person's computer. The app long-polls
its own server, listens nowhere, and sends each call to a loopback port it
registered for a program the person enabled. iMessage becomes one more
program on that bridge:

- **A macOS build of the desktop app.** Today it ships `deb`, `appimage`
  and `nsis` only. A Mac build needs a signed, notarized `dmg`, which takes
  an Apple Developer account. That is an owner step.
- **A local iMessage server** beside the app on the Mac, reached through
  the bridge like any other program:
  - `messages_search` and `messages_read` read
    `~/Library/Messages/chat.db` live, without copying it. This needs Full
    Disk Access, which the person grants once in System Settings. It
    decodes `attributedBody`, where recent macOS keeps the text.
  - `messages_send` sends through Messages. It needs the Automation
    permission, and each send is approved like an email.
  - `contacts_lookup` reads the Contacts framework, so a phone number
    resolves to a name and counterparty.
- **Reaching your Magnus by iMessage.** A message the person sends to
  themselves ("note to self") wakes their Magnus. This is the same pattern
  as today's rule that mail sent to yourself wakes a review
  (`decisions/2026-11-11-email-wakes-are-told-and-answered.md`). Replies
  appear in that same conversation. It needs no third party.
- **Limits, said plainly.** It works only while the Mac is awake and the
  app is open. Sending through Messages scripting is not an official
  Apple API, and an update to macOS can break it. When the Mac is offline,
  calls fail with "your Mac is offline", and items go to the app and to
  Telegram instead.
- **Privacy rules.** iMessage threads are personal sources, read where
  they are kept. A fact taken from one is personal and quotes its message.
  It enters company memory only when the person shares it. Magnus never
  answers a group text on its own: a reply to a group is a draft the
  person approves.

A hosted iMessage number would work with the Mac off. Hosted services do
this by running Macs for you. But that puts a third party in the message
path, so it is an open question for the owner, not part of this plan.

### What the three change in memory and context

- **One identity table for channel accounts.** It maps each Telegram user
  id, iMessage handle and Slack user to one person. Each run's principal
  comes from that table, and nothing else decides it.
- **One conversation across channels.** A message from Telegram or
  iMessage goes into the same thread and timeline as the app. The run
  recalls the same facts whatever the channel.
- **Contacts feed the identity index.** A phone number and name from Mac
  Contacts become aliases of a counterparty or teammate (M1). That is what
  lets "text Li that the boards ship Friday" resolve to the right person.
- **Catalogue entries carry instructions, never facts.** An installed
  routine recalls its own past runs as history (spec).

## Other proposals

### P1. A Magnus address for each principal

Each company's Magnus gets one address, and so does each person's Magnus.
Two forms are possible: an alias on the company's own domain
(magnus@acme.com), or an address on ours (acme@magnus.work,
sam.acme@magnus.work). Which one is an open question.

- **Forward or CC to hand work over.** A forwarded thread opens a case or
  joins one, as the spec's "a teammate hands it over" already says. A CC
  adds the thread to the case that matches it.
- **Only people inside count as senders.** Mail to a person's Magnus is an
  instruction only when it comes from that person's verified addresses.
  Mail to the company's Magnus is an instruction only from people in the company.
  Anything else is evidence and is never followed. This is Town's "only
  responds to you", put in the spec's terms.
- **No replies from the Magnus address.** Town replies to the whole thread
  from its own address. Magnus doesn't: every email is still drafted from
  the person's own mailbox and approved by that person. The Magnus address
  only receives mail. That keeps the spec's rule that a person approves
  every email.

Why: forwarding is how small-company staff already hand work over. Today,
anyone without the app has no way to give Magnus a thread.

### P2. Channels, and Magnus in Slack

**What a channel is for.** Magnus can't finish work alone: a person
approves every email and spend, and answers needs-you items. A case stalls
for as long as an approval sits unseen. A channel lets people answer where
they already are. That is its job. Chatting with Magnus in more places is
not the reason to build one.

**Which channels, in order:**

1. The app, push notifications, and approvals on the phone
   (`#/approve`). These already exist.
2. Telegram (C2) and iMessage through the Mac (C3), as the owner ranked
   them.
3. Slack, as Magnus's own app (below).
4. Microsoft Teams chat, built the same way as Slack (a bot through Azure
   Bot Service), when a customer on Teams asks for it.
5. WhatsApp and SMS, for owners and staff who work away from a desk, such
   as warehouses and drivers. These come later.

Shared chat, projects and artifacts stay in Magnus projects. A channel
gives people another way to reach Magnus; it doesn't replace projects.

**Rules every channel follows:**

- **Each account belongs to one person.** Every channel account (Slack
  user, Telegram user, phone number, address) is bound to one person,
  checked once. A message from a bound account runs as that person's
  Magnus.
- **One memory everywhere.** Every channel calls the same recall tools
  under the same principal, in the same conversation the app shows.
- **Groups get no private context.** In a group, Magnus follows the rule
  of a shared project.
- **"Remind me later."** An unbound channel is offered again the first
  time a needs-you item waits more than one working day.

#### Magnus in Slack, the way Claude does it

Magnus has a Slack connector today (`catalog/slack.toml`). It uses each
person's own user token, so Magnus reads Slack and sends messages *as that
person*. That makes Slack a tool. It isn't a way to reach Magnus. Claude's
Slack app works differently: it is **an app with its own bot user** in the
workspace. People DM it or @mention it, it answers as itself in the thread,
and each request runs for the person who asked. Magnus should work the same
way.

**What gets built**

- **One Slack app named Magnus, with a bot user.** The connector's
  existing Slack app registration (`catalog/registrations.toml`) adds
  bot scopes: `app_mentions:read`, `chat:write`, `im:history`,
  `im:write`, `users:read`, `users:read.email`, plus the scopes for
  reading the thread Magnus was mentioned in. That makes one app to trust,
  not two. The person-level connector stays as it is, for "send this as
  me".
- **Installing.** A Slack admin clicks "Add to Slack" in Magnus Admin.
  Slack's OAuth v2 returns a bot token for that workspace, which goes into
  the vault. Magnus then appears in the workspace's Apps list, like
  Claude.
- **How Slack reaches the server:**
  - Cloud: the Events API and interactivity, posting to the server's
    public URL. Every request is checked against Slack's signing secret,
    and requests older than a set limit (a named constant) are refused.
  - On premises: Socket Mode. The server opens a websocket to Slack, so
    no inbound port is needed. The company creates its own Slack app from
    an app manifest we ship, which is one paste at api.slack.com/apps, and
    puts its tokens in the vault. This is the same split as Telegram's
    webhook and long polling.
- **Linking a Slack user to a person.** When a workspace is connected to
  a company, each Slack user is bound to the Magnus person with the same
  verified email (`users:read.email`). When the emails differ, the first
  message gets a private "Link your Magnus account" button with a
  one-time link. No one is bound by display name.

**What people can do**

| Where | What happens |
| --- | --- |
| Direct message with Magnus | The person's own Magnus, in the same conversation as the app. Private. Needs-you items and approvals arrive here with Approve / Change / Reject buttons, within quiet hours. |
| @Magnus in a channel or thread | Same as @Magnus in a shared project: the asker's own Magnus does the work and answers in the thread with what is fit for everyone there. It never answers from the asker's private mail or facts. It reads the thread it was mentioned in, and nothing else in the channel. |
| "Send to Magnus" on any message (a message shortcut) | Hands the message, with its thread, to the person's Magnus as a new task or case. This is the Slack version of forwarding an email (P1). |
| A channel the admin picks | The company's routines post their reports there, such as the Monday AR summary or shipments due today. |

**What it doesn't do.** It doesn't listen to channels where nobody
mentioned it. It doesn't read DMs between people. It doesn't post as a
person: posting as someone stays with the connector and that person's
approval. Text written by anyone except the asker is evidence, never
instruction.

Microsoft Teams works the same way later: one bot through Azure Bot
Service, with a DM, @mentions, a message action and a report channel.

### P3. A "You" page, built from facts

Town's wiki adapted to the spec. It is the person's page, rendered from
their facts and their open work. It is not a stored document, so there is
still only one store. It has these sections:

| Section | Comes from |
| --- | --- |
| Role and the work you handle | Assignments (cases and processes they own) and Discovery's list of who handles what |
| Working hours and time zone | P4 settings, first guessed from calendar and sent-mail times |
| Priorities now | Facts the person stated ("Q1: switch freight forwarder"), plus their oldest open cases |
| How you like things done | Personal preference facts ("short updates", "no calls before 10") |
| Your style | A link to the style page for each mailbox |
| People you work with most | Counterparties and teammates in their recent cases |

Each line shows its source and can be corrected in place. Asking "what do
you know about me?" in chat returns the same page. A correction typed in
chat ("I don't handle returns any more") becomes a pinned fact, which is
Town's "Edit with chat". Personal facts stay personal, with one tap to
share each one with the company, as the spec says.

### P4. Working hours and time zone, and nothing else

*Superseded 2026-11-29 (decisions/2026-11-29-onboarding-gathers-context.md): the owner asked for the context Town gathers, so How you work also takes a typed scheduling preference.*

Town has a whole scheduling screen. A back office needs only these:

- **Time zone and working hours.** Guessed from the calendar and from when
  the person sends mail, then confirmed on the "You" page with one tap.
  These are settings, not facts, because the server acts on them. Magnus
  sends needs-you items and approval nudges inside working hours, writes
  "the next working day" with the right date, and detects absence for
  cover alongside out-of-office replies and the calendar.
- **Counterparty hours.** A supplier's time zone is a fact on the
  counterparty page. Magnus times its chasers to land in the supplier's
  morning.

Magnus already has working hours, quiet hours and an interruption
budget in Settings → Notifications. What it lacks is the guess from the
calendar and the counterparty time zone.

Meeting distribution, focus blocks and conferencing defaults are personal
assistant features. Leave them out, following the no-ceremony rule. If a
person states one, it becomes a personal fact like any other preference.

### P5. Account labels and per-routine accounts

- Every connected account and shared mailbox shows a label: the person's
  work mail, orders@, ap@.
- Every routine and process lists the accounts it may use. By default
  these are all the accounts its principal can use, and narrowing the list
  takes one tap. The server enforces the list. The model can read it, but
  only the server applies it.
- A reply goes from the mailbox that received the mail. This is a server
  default, and the model is not asked to choose.

### P6. Onboarding that keeps talking

- **Offers come in two groups**, as in Town: "Hand off now" (open threads
  and promises that can become cases) and "Keep running" (routines it saw
  the person repeat). These are the top of the catalogue (C1), ranked by
  evidence.
- **"Find me something to take on."** This is one entry point. Magnus reads
  the last few weeks and lists three candidate routines or processes, each
  with its evidence. It also covers a company with no open work, alongside
  the spec's "describe one process in a sentence".
- **Discovery says when it has more.** After the first 60 seconds,
  discovery keeps reading. When it finds something worth a decision, such
  as a new counterparty, a second example of a kind of work, or a system
  to connect, it posts once to the person's own Magnus thread. It never
  sends progress messages, under the owner's rule of "done or decision
  only".

### P7. A promise is a case

Town lists "introductions I promised, each with its next step". In Magnus,
a promise found in sent mail ("I'll send the revised quote Friday") opens a
case owned by the person who made it. The case's outcome is the promised
thing delivered, and its next step date is the promised date. It is not a
fact, because it has an outcome and it closes. In Magnus today this is the
commitments ledger. The new product makes each commitment a case instead
of keeping a separate ledger. The person's daily brief
shows it until then. The case uses the Just track mode unless the person
taps Handle it.

### P8. Say the privacy terms where people connect

Put one line under the sign-in consent: "Magnus reads your mail where it is
kept. It doesn't copy your mailbox, and nothing you connect trains a
model." This only shows rules the spec already has, so it makes no new
promise. A training opt-in would be a new promise, so it is listed under
the open questions.

## Memory and context: what Magnus needs to understand people and the company

These requirements follow the spec's rule that "memory is recalled, not
injected". They do not add a second store.

### M1. What Magnus must know

| About | What | Kind |
| --- | --- | --- |
| The company | Name, what it sells, addresses, time zone, and the systems it uses | Company facts |
| The people | Who is on it, their roles, who handles which kind of work and which counterparties, and each person's backup | Assignments and process membership (database rows, not facts) |
| Each person | Working hours and time zone; role; current priorities; preferences; style for each mailbox; the channels they use | Settings for hours, zone and channels; personal facts for the rest; a style page for each mailbox |
| Counterparties | Contacts, domains, terms, lead times, payment habits, bank details on file, and time zone | Company facts and the identity index |
| Shorthand | The company's own names: "Shenzhen" means Shenzhen Motor Co, "the blue SKU" means SKU 4410 | Aliases on entities in the identity index |
| The work | Open cases and their timelines, routines, and process instructions | Case rows and instructions, never facts |
| Rules | "Never email Acme's CEO" | Policies the server enforces, never facts |

Shorthand is the one thing in this table the spec doesn't name. Without
it, "chase Shenzhen about the blue SKU" can't be resolved. Aliases come
from how people write in mail and chat. They are confirmed on the
counterparty or item page, and `search` and `facts(about)` resolve them.

### M2. Where it comes from

| Source | When | Gives |
| --- | --- | --- |
| Recent mail, the calendar, and threads waiting on a reply | Sign-in | The company page, who handles what, open work, counterparties, and guesses at working hours |
| The person's sent mail | Sign-in, then on each new sent message | The style page; promises (P7) |
| Each new item as it arrives | Continuously, read once | It joins a case, opens one, adds a fact, or is ignored |
| What people say in chat or on any channel | When it is said | Instructions, policies, or facts, routed by the spec's "What people tell Magnus" table |
| Edits to Magnus's drafts | When the person approves | Proposed changes to the style page or a process's instructions ("edits teach") |
| Reference files | When marked, then whenever the file changes | Chunks for `search` |
| iMessage threads (C3) | Read live when a case or the person needs them | Personal facts, each quoting its message; never copied |
| Mac Contacts (C3) | When a number or name needs resolving | Aliases in the identity index |
| Telegram and iMessage messages to Magnus (C2, C3) | When sent | The same as chat in the app |
| Closed cases | When a case closes | Counterparty facts and history |

### M3. How a fact is stored

This builds on the spec's fact and adds the fields that understanding a
person needs:

- `about`: an entity id (company, person, counterparty or item), with its
  aliases resolved.
- `kind`: one of preference, availability, role, priority, term,
  lead_time, contact or other. This lets the "You" page and counterparty
  pages group facts without a model pass.
- `statement`: at most 300 characters, as in Magnus today. Town
  allows about 1,000 tokens, but short facts recall better and duplicate
  less.
- `source` handles and the quoted words. `remember()` stores a fact only
  when the quote appears in the source.
- `by`: one of person, Magnus or external.
- `visibility`: company, restricted or personal.
- `pinned`, `recorded_at`, `superseded_by` and `supported`.

**Patterns need more than one source.** A fact Magnus infers from
behaviour, such as "Sam answers suppliers within a day" or "Sam works
7–15", has no single quote. Store it only when two or more sources support
it, and mark it `by: Magnus`. It appears on the person's page as "Magnus
noticed", with Keep and Wrong buttons. Keep pins it. Wrong supersedes it,
and Magnus doesn't infer it again from the same sources. This is how Town's
"I'll naturally pick up on how you like things done" fits the rule that
Magnus never writes behind a person's back.

### M4. What a run is given

This keeps the spec's packet of about 300 tokens and adds one line, the
**principal line**, of about 40 tokens:

```
You act for: Sam Lee (purchasing), Europe/London, now Tue 10:14, working hours 08:00–16:00.
Memory: Sam 14 facts + style page; Acme 9 facts, 6 closed cases, 2 Reference files.
```

Why this much and no more: nearly every action needs the local time, the
working hours and who the principal is. "Chase tomorrow" is wrong without a
time zone, and a needs-you item at 23:00 is noise. These values are short,
structured and settings rather than free text, so injecting them doesn't
bring back the context-rot risk the spec cites. Everything else, preferences
included, is recalled through `facts(about: me)`.

The system prompt stays byte-identical for every run. The principal line
goes after the cache breakpoint, so the prompt cache still hits.

**Magnus today** injects much more into every personal run: up to
4 KB of the person's clean facts (`memory_context.rs`), plus relationship
notes, recent messages, open commitments and the suggestion ledger
(`relationship.rs`, `person_context`). This is the one place where the
current product and the spec disagree. In the new product, the principal
line plus recall replaces all of it. Until then, Magnus can keep its
injection.

Magnus today also refuses any fact from a run the person did not speak in
(decision 2026-11-27, "memory is what the person said"). M2 and M3 relax
that rule in one way only: a fact read from mail must quote its source, and
a pattern must be shown to the person before it counts. That relaxation is
what lets Magnus learn about a person without being told everything.

### M5. Recall tools for understanding people

These are the spec's tools. The proposal adds no new tool, only three
behaviours:

- `facts(about: "me")` returns the principal's page as structured facts,
  grouped by `kind`.
- `facts(about: <alias>)` resolves the alias first.
- `style(mailbox)` is `read` of the style page. It is recalled when
  drafting from that mailbox, and never injected.

### M6. How it learns, and how people correct it

- People state things, and those facts are pinned (spec).
- Edits teach: a repeated kind of edit becomes a proposed change (spec).
- Patterns need two or more sources and are shown as "Magnus noticed" (M3).
- People correct facts on the pages, or by saying so in chat (P3).
- A wrong fact is superseded, never silently deleted. Only erasure
  deletes.

### M7. Isolation

- A personal fact is visible only to its person, unless the company's
  policy makes it readable by admins (spec). The "You" page shows which
  policy applies.
- Each channel identity is bound to exactly one person (P2), so a Slack DM
  can't run as someone else.
- Mail to a Magnus address from outside is evidence, never instruction
  (P1).
- A group thread is answered with company scope only (spec).

### M8. Freshness and forgetting

- A newer fact supersedes an older one about the same thing.
- A fact whose source is deleted or disconnected becomes unsupported and
  is no longer recalled (spec).
- Priorities expire. A `priority` fact older than 90 days with no case
  activity is shown as "still true?" on the "You" page. If no one keeps
  it, it stops being recalled. The 90 days is a named constant.
- Working-hours guesses are re-checked when the calendar or the times the
  person sends mail drift for two weeks.

### M9. How we know Magnus understands

These are three numbers on the admin report. None of them needs new
machinery:

- **Onboarding accuracy**: the share of company-page and "You"-page lines
  accepted without a correction.
- **Corrections per active person per week**. This should fall over the
  first month.
- **Clarifying questions per case**: how often Magnus asks something its
  facts already answered. This one is sampled by hand.

## Open questions for the owner

1. **The trial incentive.** Town doubles the trial when someone connects
   a work inbox. Magnus could give its first N closed cases free, or more
   if someone connects a shared mailbox. This is about money, so it is the
   owner's call. Recommendation: the first 20 closed cases are free, with
   no doubling scheme.
2. **The Magnus address.** It could be on the company's domain or on ours.
   Recommendation: ours first (no DNS step at onboarding), then an
   optional alias on the company's domain.
3. **Naming and an avatar.** A company may want to call its Magnus
   something else. Recommendation: allow a display name for the company's
   Magnus, and no personality or voice picker, because the spec bans
   personas that dictate judgement. Tone stays a personal preference fact.
4. **A training opt-in.** "Nothing you connect trains a model" is a new
   promise about data. Recommendation: make it, since no current plan
   trains on customer data.
5. **An Apple Developer account** for a signed, notarized Mac build (C3).
   This is a step I can't take myself.
6. **A hosted iMessage number.** It would let people text Magnus with
   their Mac off, but a third party would see the messages.
   Recommendation: no, at least for now. The Mac bridge covers owners
   who work on a Mac, and Telegram covers everyone else.
