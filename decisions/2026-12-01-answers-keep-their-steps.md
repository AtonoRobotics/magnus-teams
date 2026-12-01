# Answers keep their steps; the Nova reasoning pill is removed

## Choice

The per-answer "reasoning pill" Nova drew (`nova-reasoning.js`, styles
`.nova-reason*` in `nova-widgets.css`) is removed. Every chat answer and
running turn now carries its durable `steps` from the server (plain words and
a state), and the chat draws them inline, in every style.

What is left of the module is the line above the composer, now
`desktop/ui/nova-say.js` (`NovaSay`): it says the conversation's state, says
what a toast would (`tell`), and grows the composer smoothly. It reads the
state from the thread as the chat draws it: a turn with a slot for its words
is at work (Thinking until it has steps, Working with a step running), a turn
without one waits on the person. NovaCore's page fallback reads the same turns
for the avatar, and the store keeps planning. `UIStore.isTaskFresh`, which
only spared the pill a duplicate poll, went with it.

## Reason

The pill lived only in the page's memory. It polled `GET /v1/tasks/{turn}`
every 1.5 s while an answer was written, so after a reload a past answer had
no steps, and a finished answer folded its steps away to "Completed N steps ·
12s". The owner, 2026-12-01: "The steps are hidden. There is no longer a step
by step in the chat." Steps stored with the answer survive a reload and stay
in view, and one way of drawing them serves every style, so the Nova-only
pill is replaced and, as replaced means removed, deleted (retired name
`reasoning_pill` in `ci/retired.txt`).
