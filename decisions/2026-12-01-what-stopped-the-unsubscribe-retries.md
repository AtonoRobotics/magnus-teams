# What stopped the unsubscribe retries

## What happened

Production, 2026-12-01 (test.513). The person asked Magnus to unsubscribe
from eight promotions in Outlook. Five lists took the one-click unsubscribe.
The other three never did, across four tasks and seven sub-agents:

- Two lists answered the one-click POST with HTTP 302. The tool called
  that "refused" and an error, and told the model to hand it back. The
  model then opened the same header address in the browser. The provenance
  rule refused that as a made-up address, because a failed result gave no
  `page`.
- A sub-agent read the two messages through Outlook and returned their
  header addresses. Its parent's `browser_navigate` of exactly those
  addresses was refused. A sub-agent's reads were not part of its parent's
  sources.
- HTML mails are longer than the 16,000 characters a result keeps in
  context. The cut took their footers, where the unsubscribe links are,
  and told the model the rest was "in the task log", which it cannot read.
- Two sub-agents were refused for naming `find_tools` beside the tool they
  needed.
- `browser_as_navigate` with an app's name in place of an identity
  answered `NotFound("identity")` with "a retry may help".

REI's address failed for an outside reason: its CDN resets HTTP/2
requests from this server and answers HTTP/1.1 with 403. That stays a
failure.

## Choice

- **A one-click that does not confirm is finished on its page.** A
  non-2xx answer (a redirect included) or no answer makes the result the
  page-only outcome: not an error, `outcome: "page"`, the header's own
  address as `page`. The model is told to open exactly that address and
  finish there. That address becomes a source as a page-only header's
  does. No redirect is followed by the POST, as before.
- **A sub-agent's reads are its parent's sources.** `web_reads::context_runs`
  takes in the sub-agents below each run in scope. An address in a mail a
  sub-agent read is the sender's. What Magnus wrote anywhere in the
  person's work still cannot be laundered, since `written` already covers
  every run of the person.
- **A long result keeps its end.** The model sees the first 12,000 and the
  last 4,000 characters (`RESULT_TAIL_BYTES`), with the cut said where it is.
  There is no task log the model can read, so it is not pointed to.
- **`find_tools` in a sub-agent's list is dropped, not refused.** A
  sub-agent is given its tools by name; finding them is the parent's work.
- **An unknown browser identity is answered with the person's own.** The
  answer names their signed-in browsers by id and site, or says they have
  none. It is a failure the model is not told to retry.

## Reason

Each one turned an unsubscribe the person had asked for into a hand-back.
None of them loosens what a tainted run may send. The page is the sender's
own address, read from its header. The sub-agent's reads are reads made
for this work. The rest change only what the model is told.
