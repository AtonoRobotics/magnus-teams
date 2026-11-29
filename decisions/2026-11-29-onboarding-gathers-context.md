# The onboarding gathers the context Town gathers, evidence first

The owner, 2026-11-29: "The town has an enormous amount of context from
google login alone." Then: "use the Google profile and contacts too. This
only works for a google connector. It should be used with MSN if possible
and other connectors." And: "use Asana and Shopify connectors for the
company context too. Connectors need to have this permission granted by
default."

So the onboarding is evidence first. Magnus reads the person's connected
apps while they go through the screens. Each screen shows what it found
as proposals with Keep, Edit and Wrong. The fields under the proposals
take whatever was not found. Typing is the fallback, not the way in.

## Screens, in order

1. **Connect your work.** Mail and calendar first, then the work apps the
   server offers: Asana, Shopify, Slack, GitHub, Linear, Notion, Google
   Drive and OneDrive.
2. **About you.** Role, what you look after, up to three priorities, who
   you deal with most, and how Magnus should work with you.
3. **Your company.** Shown only to an owner or admin, and only while the
   company context is empty.
4. **Reach Magnus anywhere.**
5. **How you work.** This was "Your hours".
6. **Let Magnus get to work.**

Each context screen has one line saying where its answers go and who sees
them. Every field is optional, and every screen can be skipped. While
discovery runs, a screen says "Magnus is reading your connected apps.
What it finds appears here." and polls for new proposals.

## Where each answer is stored, and how it reaches runs

- **About you.**
  - The role, what the person looks after, their priorities and who they
    deal with are memory facts in their own voice ("My role: …"). Each is
    filed under its topic, so every personal run carries them, as memory
    always has.
  - The topic marks the field. Saving the field again sends its old facts
    to the trash, as Forget does. It never adds a duplicate.
  - "How to work with me" is one relationship note. Relationship notes are
    in every run of the person's by code.
- **How you work.**
  - The time zone and working hours are the preferences they already were.
  - A typed `scheduling` preference is new, superseding proposal P4
    ("working hours and time zone, and nothing else"): meetings consolidated or spread
    out, lunch and focus windows (prefer, avoid or never), a no-meeting day,
    a buffer, a daily cap and the video tool.
  - `PUT /v1/preferences` checks it and refuses a wrong shape with its
    reason.
  - Every personal run gets one line: "How {who} works: working hours …".
    Before this, working hours never reached a run.
- **Your company.**
  - It is one bundle document, `/conventions/company/profile.md`. It holds
    the name, what the company does and sells, its website, main customers,
    main suppliers and partners, who handles what, active projects and how
    they are going, and how sales are going.
  - It is a convention because that is the bundle's kind for how this
    organisation works. Everyone may read it. The root index takes links
    only, and the people kind is an area people ask about, not a profile.
  - It is written through the bundle's own checks, as an admin change:
    `PUT /v1/onboarding/company` needs step-up and is audited, and a member
    gets 403.
  - It enters every personal run in the organisation by code, as it stood
    when the run started. It sits outside the person's own context, so it
    does not make a run personal.

## Discovery

- **When it starts.** Discovery starts at the first sign-in or connection
  that finds an app it can read, while the person is new or has a welcome.
  - An app it can read is any app with a tool that reads. It does not have
    to be mail or calendar, so connecting Asana alone starts it.
  - That app is either their mail or calendar, or an app they connected
    themselves. An app the organisation set up for everyone is not a
    reading of the person.
  - Someone already at work here is not read through at their next
    sign-in.
- **No opt-in, as the owner asked.** No app needs a toggle, a consent step
  or an allow-list before discovery reads it. Discovery is offered every
  connected app's tools, as any run is. An app connected while discovery
  runs is offered at its next step.
- **An app's own reading.** An app connected for the first time within
  `FOLLOW_UP_WINDOW_DAYS` (7) of the first discovery gets a reading of its
  own, once.
  - It is skipped when an earlier reading already called that app's tools.
  - One reading runs at a time. An app connected while a reading ran is
    read after it, unless that reading used the app.
  - Whether an app is due is decided from the folded state alone: the seq
    of each person's first connection of each app is kept
    (`Ledger::first_connected`) and compared with the discovery's task.
    The choice is made under the lock that starts readings, at every
    connection and at every reading's end, so whichever comes last starts
    it, exactly once. A first version read the log for the connections
    since the reading started, which lost a second app connected during
    the first and depended on timing (fast tier, 2026-11-29).
  - The welcome still opens only for mail and calendar. Other apps still
    leave their ideas in Explore.
- **Sources.** Discovery reads profiles, contacts, the directory, mail,
  calendar, documents and work-app items, by app, using the real tool
  names. A tool that is missing, or that answers it needs more access, is
  skipped. A source is one of two things:
  - **An item it read**, named by its id and quoted. Anything inferred
    needs two different ones.
  - **A stated field**, which is enough on its own. It is a field of a
    profile, settings or directory read, or an app's own figures and
    statuses: Gmail's and Outlook's `get_profile`, `list_directory`,
    `list_people`, `list_contacts`, `get_me`, Slack's `lookup_user`,
    Shopify's `get-shop-info` and `run-analytics-query`, and Asana's
    `get_status_overview`. Some reads state only their typed values
    (`STATED_FIELDS`): a Linear project's `state` and `progress`
    (`list_projects`, `get_project`) and a Linear group's `name`
    (`list_teams`, `get_team`). Free text, a Notion page's included, is
    never a stated field. The kernel checks the quoted value against that
    field in the tool's result.
- **A typed schedule proposal (`notice_schedule`).** It proposes the time
  zone, working hours and scheduling, for example from Outlook's
  `working_hours` and `time_zone`, or from two calendar events. It is
  shown as "Magnus noticed from your calendar: …". Keep writes the
  preferences, as proposed or as edited, checked as the settings route
  checks them.
- **The company, for owners and admins only.**
  - The `company_*` kinds are proposed to owners and admins alone. A
    member's proposal of one is refused.
  - Keep or Edit saves into the company document, never into memory.
  - Asana gives the workspace, its groups and people, its projects,
    portfolios and status. Shopify gives the store's name, domain and
    country, its products and collections, and sales over recent weeks as
    totals and trends.
  - Linear gives its groups and what each owns, the projects with their
    state and progress, the current cycle, and who works on what. The
    owner, 2026-11-29: "add Notion and Linear to company context too".
  - Notion gives the company's own pages that describe it (about, company,
    handbook, wiki, onboarding, people, customers, roadmap), found with
    `search` and read with `fetch` or `get_page`. A page is the company's
    own writing, quoted by its id as a mail is, so a pattern still needs
    two of them.
  - The company document never names a shop's customers, an order or
    anyone's details.
  - The person's own priorities still come from Asana's `get_my_tasks` and
    the Linear issues assigned to them (`list_issues`), for anyone.
- **Up to 24 proposals per reading** (`MAX_NOTICED_PER_RUN`, raised from
  12). Twelve covered six kinds about the person. A reading now also
  proposes from profiles, contacts, documents and work apps, plus a
  schedule, plus eight company fields for an admin.
- **The website cannot be a source.** Only reads through the person's
  connected apps verify as sources. A page fetched from the web is
  anyone's to write, and the kernel cannot hold it against a connector
  result. The company's website is proposed from signatures, the mail
  domain or the store's domain.

## Smaller choices

- `NoticedKept.memory` names where a proposal was kept: a memory id,
  "preferences", "about_you" or the company document's path. The event's
  shape is unchanged.
- The video tool's value for Microsoft's meetings is `microsoft_teams`. The
  retired word's pattern in `ci/retired.txt` skips "Microsoft Teams",
  which is the product's name.
- The welcome's line for someone with nothing connected names work apps in
  general, and its closing line says "I'm still reading your apps."

## For the owner to look at

- The company document is server-wide. With several shared projects on
  one server, everyone sees one company.
- Sales figures an admin keeps reach every member's runs. The admin sees
  each proposal before keeping it.
