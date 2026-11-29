# The welcome and "Magnus noticed", on the server

This builds the server side of two bullets of
`2026-11-28-onboarding-in-magnus.md`: "A welcome in the main conversation"
and "Magnus learns about the person from their mail". It supersedes
`2026-11-21-ideas-go-to-explore.md` for the first sign-in only (an app's
first connection still leaves its ideas in Explore and opens no
conversation), and the part of `2026-11-27-memory-is-what-the-person-said.md`
that said nothing from mail becomes a fact: a fact Magnus noticed in mail
becomes memory when the person keeps it, and then it is theirs.

Choice:

- **The welcome is a chat turn.** At the cold start (first sign-in, nothing
  here yet) the opener opens one conversation, the thread
  `derived("thread", "opener:{person}")`, with a chat turn of Magnus's own
  (`instructions/welcome.md`). A new event `welcome_opened` marks it, in the
  same write as the turn. The existing `Opener` struct in the chat origin is
  not given a new field: an event kind is never edited, and the opener ids
  are shared with openers from before 2026-11-21.
- **Its offers are the For you items.** In the welcome, `suggest` makes a
  `suggestion` item, as a review's does, not a card of its own. The welcome
  thread shows each item as a card after Magnus's message, and the card's
  answer is the item's: Start accepts it, Not now puts it off
  (`card_deferred`, so it stays in For you), Decline dismisses it. One item,
  one state, in both places. Cards are answered through the existing
  `POST /v1/chat/cards/{item_id}` (decision `accept`, `later` or `decline`).
- **Each card carries `group`**: `"keep_running"` when the offer has a
  schedule (`every_minutes` or `daily_at`), `"hand_off"` when it is one task.
  The brief said the UI groups by `data.schedule`, but `schedule` on a card
  already means the id of the schedule a card made, so the grouping is its
  own field.
- **The message ends with "I'm still reading your mail. I'll tell you when
  your page is ready."** The server appends it if the model left it out,
  because it is a promise the next step keeps.
- **No ideas notice for the welcome.** The person is in the conversation;
  the "ideas in Explore" notice stays for background runs.
- **Discovery is its own background run.** When the welcome turn ends,
  Magnus starts discovery, once ever (`instructions/discovery.md`): a review
  run with derived ids `discovery:{person}` that reads recent sent mail and
  the calendar under the usual wake and spend limits. Being separate is what
  makes "I'm still reading your mail" true. If the server restarted between
  the two, the next sign-in starts it.
- **`notice_fact` is the only way to propose a fact**, and only discovery
  may call it. Input: `kind` (role, working_pattern, priority, preference,
  style, other), `statement` (one sentence, at most 300 characters) and 2 to
  6 `sources`, each `{handle, quote}`. A source is a mail or event this run
  read through one of the person's apps (a read tool of a connector),
  found by its own id (`id`, `messageId`, `event_id`, `uid`, not a reference
  such as `inReplyToId`), and its quote must be in it verbatim but for case
  and spacing, 8 to 300 characters. One source, the same source twice, or a
  quote that is not in its source is refused with an error the model can act
  on. A run proposes at most 12.
- **A proposal is not memory.** It is the event `fact_noticed`. It is never
  in a run's context and `memory_search` does not find it. Its statement and
  sources are content fields (erasable with the person). The person answers
  it on the You page:
  - Keep (`noticed_kept`) writes a normal memory fact as the person's own
    (`by: "person"`, principal label, the kind as its topic unless `other`).
    If they already have the same fact (`same_fact`), Keep is that fact and
    writes no second one.
  - Wrong (`noticed_wrong`) closes it. The same statement from the same
    sources (or a subset of them) is never proposed again; new sources may
    show it again. An open proposal is not proposed twice, and a kept one or
    one already remembered is refused as "already remembered".
- **One notice when discovery ends having noticed something**: "Here's what
  I know about you", linking `#/you`, through the existing notice path with
  reason `discovery` and `notify_at` from quiet hours, as an interruption
  waits. Sent once ever; none when nothing was noticed.
- **SSE**: a new invalidation domain `onboarding` (with `chat` for
  `welcome_opened`).

## The API

Each answer is the signed-in person's own. The wire types are in
`crates/magnus/src/onboarding/wire.rs` and `routes.rs`.

- `GET /v1/onboarding` → `{ "welcome_thread": string | null, "discovery": "running" | "done" | "none" }`.
  `none` means Magnus opened no welcome for them; `running` from the welcome
  until discovery's run ends; `done` after.
- `GET /v1/memory/noticed` → `{ "noticed": [{ "id", "kind", "statement", "sources": [{ "handle", "label", "quote" }], "at" }] }`,
  the open ones only, newest first. `label` is the app and the mail's
  subject or the event's title, such as "Mail: Freight quotes".
- `POST /v1/memory/noticed/{id}/keep` → `{ "fact": <memory fact as /v1/memory returns it> }`
  (`{ id, fact, topic, label, run, by, at }`). 404 when it is not theirs,
  409 when it was already answered.
- `POST /v1/memory/noticed/{id}/wrong` → `{}`. Same 404 and 409.

## Known gaps

- The cold start fires at sign-in. In the onboarding flow the person may
  connect mail after that, in which case the welcome reads what was there at
  sign-in, and the mail's first connection still leaves its own ideas in
  Explore. Moving the welcome to the end of the onboarding flow is a later
  change, made with the UI.
- The welcome thread keeps the opener's title, "What I could take over".
