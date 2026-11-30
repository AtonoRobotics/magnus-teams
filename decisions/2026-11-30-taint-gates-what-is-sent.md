# Taint gates what an action sends, not what the work may do

**Choice.** A run that has read private data and untrusted content is no
longer barred from whole kinds of work. Each action is judged by what it
would send out:
- **Acts on a public page.** A click, or a choice among a list's own options,
  on a page this run opened, passes. It sends only which of the page's own
  elements was chosen.
  - Typed text passes when it is the person's own: words they wrote in this
    work or its last 40 thread messages, as a whole phrase, or their own
    account email.
  - Other typed text is refused, telling the model to ask the person in the
    chat. Their answer is then theirs to type.
  - Before, every click and keystroke on a public page was refused in such a
    run ("public web browsing does not run inside a private conversation").
- **Links in the person's apps.** An address that appears exactly in what
  the person's apps returned to the work (a link in a mail, a document)
  opens, as one from the person's words, a search or a page already did.
  - The exception is an address Magnus itself wrote in any state-changing
    call of the person's work. A draft or note read back does not launder an
    address the model made.
- **A bound.** Such a run opens or acts on at most 40 pages
  (`MAX_PAGE_STEPS_PER_TAINTED_RUN`). Longer browsing goes to `research_web`,
  which holds nothing private.
- **The `unsubscribe` tool** now tells the model to finish a page-only
  unsubscribe itself (open, click confirm), not to hand the link back.

Unchanged:
- Private data sent to a destination the person did not name is staged for
  them, not sent (the envelope, with names resolved from their own data).
- A search query passes the query gate.
- An address the model made up is never opened.
- Auto Review judges every boundary action, and payments, hard denials and
  the person's rules stand.
- The invariant tests are untouched and still hold.

**Reason.**
- **The owner's direction.** On 2026-11-30 the owner asked Magnus to
  unsubscribe from marketing mail. Pages that need a confirm click could not
  be finished, because the run had read the inbox. The owner wrote:
  "Security that prevents the job from being done isn't viable security."
- **No shipping agent blocks a whole run.** Research the same day found none
  that blocks a run because it read untrusted content. They judge each action
  by where it goes and what it carries:
  - Anthropic's web fetch opens only URLs already in context.
  - OpenAI's link safety opens only URLs a public crawler has seen.
  - Chrome's agentic browsing has per-task origin sets and a User Alignment
    Critic.
  - Claude in Chrome reviews each action and confirms sensitive input.

  They keep confirmations for sends, purchases, credentials and deletions,
  never for an ordinary click on the page the task is about. Meta's Rule of
  Two itself uses "URLs exclusively returned from trusted sources" and a
  sandboxed browser without session data. Run-level taint (CaMeL, FIDES)
  remains research, with measured utility costs.
- **The spec's own rule is about payload.** It says "a run that has read
  private data and untrusted text asks before sending to a new destination".
  A click on a throwaway, signed-out browser sends no private data.
- **The remaining channel is which element or link is chosen.** That is a few
  bits a step: the channel used against Claude's web fetch in July 2026,
  which chained many fetched pages. The 40-step bound and Auto Review's
  per-action judgement keep it small. Typing is the wide channel, so typing
  is held to the person's own words.
