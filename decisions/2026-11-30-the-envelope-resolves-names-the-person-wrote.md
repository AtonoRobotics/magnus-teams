# The envelope resolves names the person wrote

A write envelope now does what its own doc promised since 2026-11-20:
"Contacts and the organisation directory only resolve names the user
actually wrote." A person's name they wrote themselves, in the request or
earlier in the same conversation, resolves to an address when exactly one
address answers to it in their own data. Their earlier messages in the
conversation count for the envelope, for names and addresses alike.

Why: production, 2026-11-29. The person wrote "tell me how you feel about
Jillian not visiting", then "send her an email explaining all your new
features". Magnus found Jillian Hartenfels' address in the person's own
Gmail thread with her, drafted, and called `send_draft`. The gate staged it,
"destination is outside the user's request envelope": the envelope accepted
only an address written literally in the current message, never a name, and
never the person's earlier message. The person never saw a usable approval
and gave up. The envelope stopped the one send the person plainly asked for.

How it works:

- The envelope reads the person's own words: the request, and the last 40
  of their own messages earlier in the same conversation
  (`RunWords::said_lately`). Never Magnus's lines, a task result's, a chat
  task's goal, a sub-agent's goal or anyone else's. A sub-agent shares its
  requester's envelope (same scope); a chat task carries the person's lines
  of the conversation it came from, so it reads the same names.
- The extraction model still proposes candidates. A name it proposes is
  kept only when it stands as whole words in the person's own text
  ("Jill" does not stand in "Jillian") and is shaped as a name: one to four
  words of letters, never an address, and never a pronoun. The kernel does
  not resolve "her"; the model may map "her" to "Jillian" only because the
  person wrote "Jillian".
- A name allows nothing by itself. When a write, after untrusted and
  private content, goes to an email address outside the envelope, the gate
  asks the app it writes through who each kept name is (up to 4 names):
  `list_contacts`, `list_directory`, `list_people`, whichever the app has,
  with the name as `query`. Each is the person's own read through
  `authorised_read`: holds, rights, the screened definition and policy,
  audited as a decision of its own (stage `named`).
- The name picks an address when every word of it is a word of the
  person's display name, and exactly one address answers. A saved contact
  or the organisation's directory counts as found. Someone the mail app
  keeps only from the person's mail (Gmail's "Other contacts", Outlook's
  ranked people) counts only when the app's sent search finds mail the
  person sent to that address (#210, `mailed_before`); an app with no sent
  search declared (Outlook today) gets no such match.
- A resolved address is recorded in the envelope (`envelope` change
  `resolved`), so a later write to it in the same scope reads nothing.

Cost: nothing unless a write after untrusted and private content goes to an
email address outside the envelope, the path that staged before. Then, per
name tried: one read of each people read the app has (Gmail: contacts and
directory, two reads; Outlook: contacts and people), and one sent search for
an address known only from mail. Once per scope per address.

What stays closed:

- An address that appears only in untrusted content (an email body, a
  page, a tool result): no name the person wrote resolves to it, so it is
  staged as before.
- An ambiguous name: two Jillians, or one Jillian with two addresses, is
  staged. No match is staged.
- A pronoun, or a name only the model or a tool wrote.
- Someone known only from inbound mail the person never answered.

This supersedes, for write envelopes, the 2026-11-20 line "write authority
resets per user turn": the person's own earlier messages in the same
conversation now count. Web-egress guardrails are unchanged.
