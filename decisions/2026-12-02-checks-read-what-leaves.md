# The outgoing checks read what leaves, and an answer written as text counts

2026-12-02. Samuel asked Magnus to "unsubscribe all marketing and spam emails". Over three runs it unsubscribed from five lists and asked him to approve one unsubscribe after another. The chat handed the rest to a background task, which stopped at its first unsubscribe to ask him too. A Canva reading the same morning made the same failing call 291 times. The model was not the cause. The checks were.

## What went wrong

- **The checks were shown the wrong content.** `unsubscribe` is named by a message id. The kernel reads that message's own List-Unsubscribe header and POSTs only RFC 8058's fixed body to the sender's address. The outgoing classifier and Auto Review were shown the tool's input, `{app, message_id}`, next to the list's host. They reasoned that the private message id was sent there ("this action would send a private Outlook message ID to unsubscribe.mailerlite.io") and asked the person.
- **An answer written as text was read as no answer.** Twice the reviewer model wrote its verdict as a JSON object in text instead of calling `review`. One of those verdicts was an allow. The kernel found no tool call and asked the person "Auto Review could not be reached".
- **Blank optional fields went to the app.** Codex fills every field of a schema and sends the ones it does not use as "" (`compose.rs`, 2026-10-29). Canva refuses `"continuation": ""`. The Canva reading's sub-agent repeated the call until its 500-action budget ran out.

## The choice

- `Shown::sent` holds what leaves when that is not the action's input. `unsubscribe` sets it from its plan: the one-click POST (address and fixed body), or for a page or a mail address, nothing sent and the address returned. Auto Review and the outgoing classifier read it as the content. Where it is unset, the input is what leaves, as before.
- A check's answer is its one tool's input, or the same JSON object written as the reply's text (`safety::tool_input`). Auto Review, the classifier, the monitor and the definition screen all read it this way. A written decision still needs a decision and a reason.
- An app call does not send a top-level "" for a field the tool's pinned schema does not require. A required field is sent as given.

No gate was loosened. Every unsubscribe still goes to Auto Review, and now Auto Review is told what the action actually does.
