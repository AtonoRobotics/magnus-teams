# Unsubscribing uses the sender's own header, read by the kernel

## What was wrong

Production, 2026-11-30. The person asked Magnus to unsubscribe from
marketing mail ("Every email has an unsubscribe link"). Magnus read the
messages through the person's Outlook sign-in, then tried `web_fetch` and
`browser_navigate` on the footer links. The kernel refused every one:
"web URL denied: query contains a high-entropy opaque token" and "cannot
open a constructed URL directly from a private conversation with untrusted
content". Nothing got unsubscribed.

The refusals were the rule working as written
(`2026-11-12-web-reads-by-provenance.md`). After a run has read private
data and untrusted content, an address may be opened only if it appears
exactly in the person's own words or in what the public web returned. A
link in a mail body is neither. A browser click in such a run is refused
outright.

## Choice

A core tool, `unsubscribe`, with input `{ "app": "google-gmail" |
"microsoft-outlook", "message_id": "…" }`. The model names a message and
never gives a link. Its description says so: "Unsubscribe the person from
the mailing list a message came from, using the sender's own unsubscribe
header. Give the app and the message id; never a link."

The kernel reads that message itself, through the person's own sign-in
(`authorised_read`, `get_message`). The read is judged and audited as any
server-side read is, and only where the run may make the read itself
(`run::admission`). The kernel then takes the List-Unsubscribe data the
connector returns as `unsubscribe`: `{"https": [urls], "mailto":
[mailto URIs], "one_click": bool}`. The connector branch
(`fix/outlook-move-unsubscribe`) sends at most 4 https addresses of up to
2048 characters each, and whole `mailto:` URIs with any `?subject=`. The
field is `null` when the message has no header, and the tool takes `null`
as no header.

- **One-click (RFC 8058).** The kernel POSTs `List-Unsubscribe=One-Click`
  (`application/x-www-form-urlencoded`) to the header's web address,
  through the web tools' egress (`Web::post_form`). The address is checked
  and pinned, and no redirect is followed. Success is a 2xx. The result
  names the sender, the list's host and the outcome. An https address is
  preferred over an http one.
- **A page only.** Nothing is fetched. The result says the page has to be
  opened, and its `page` becomes a source for the provenance rule
  (`web_reads::returned`). A following `web_fetch` or `browser_navigate`
  of exactly that address passes. Any other address still does not.
- **A mail address only.** The result gives the address and the subject the
  list asks for, both parsed from the `mailto:` URI. Sending to it is an
  ordinary send, through the ordinary gates. The tool does not send it.
- **No header.** The result says so.

The person's own drafts and sent mail are never read for a header (Gmail's
`DRAFT`/`SENT` labels, Outlook's `draft`). The model could have written
them.

At the gate, the tool is a reversible write on app `web` whose
destination is the list's host. That host is read from the header there
(`gate_reads::destinations`), not taken from the model, so the person's
own rules naming that site apply. The card names the sender, and an
approval binds the exact address. The organisation's policy, the kill
switches and holds, the loop deny, the person's rules and Auto Review all
apply as they do to any boundary action. Exactly one thing is exempt
(`boundary::policy_stage`, declared on the tool as `sender_header`): the
request envelope does not stage the action or ask about it as a new
destination. Its only payload is the fixed one-click body, sent to an
address the sender chose. The constructed-URL refusal never applies,
because the model gives no URL.

The tool is offered wherever one of the person's mail apps offers
`get_message`: chat, tasks, and sub-agents that are given it. An OpenWeb
worker refuses it, as it refuses everything outside its list.

## Why the general rule stays

An address read from a mail body is not a source and does not become one.
The model can write mail itself (a draft, or a sent message) and read it
back, so a body address could be a constructed URL carrying private data,
laundered through the mailbox. A List-Unsubscribe header is different. The
sending list's server writes it, and the person's own mail is excluded, so
it carries nothing the model added. The model chooses only which message
to name.

## What it does not do

If a page-only list's page needs a button pressed, the click is still
refused in a tainted run (`2026-11-22-no-webpage-approval-cards.md`). The
result tells the model to give the person the link. The kernel reads the
message twice, once at the gate and once when it acts. A received
message's headers do not change between the two reads.
