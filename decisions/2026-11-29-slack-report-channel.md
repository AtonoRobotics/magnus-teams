# The Slack report channel

The owner asked for the report channel left open in
`2026-11-28-slack-channel.md`: one channel in the company's Slack where
people's routines post their reports for everyone there.

## The choice

- **An admin picks one channel per workspace.** Admin → Connectors →
  Magnus in Slack gives each workspace a Report channel select, filled from
  the channels Magnus is in (`GET /v1/slack/workspaces/{id}/channels`,
  Slack's `users.conversations`, public and private, not archived, at most
  `CHANNELS_MAX_PAGES` pages of `CHANNELS_PAGE_MAX`). Choosing calls
  `PUT /v1/slack/workspaces/{id}/report` with `{"channel": "<id>" | null}`,
  an admin change like the others (stepped up, audited as
  `slack_report_channel_set`). A channel Magnus is not in is refused: the
  bot can only post where it was invited. It is recorded as a new channels
  event kind, `report_channel`; taking Magnus out of the workspace clears
  it.
- **Posting is a tool, `slack_report`, inside the routine's own run.** It
  is offered to a person only while Magnus is reachable in Slack, the person
  linked their Slack account, and their workspace has a report channel. Its
  description names the channel and says everyone in it reads the post. It
  posts with the workspace's bot token, split as Slack takes it.
- **Why a tool and not a post after the run.** Invariant 4: a run may
  combine at most two of untrusted input, private data and an external
  action. Every catalogue connector labels its results `private+untrusted`,
  so a report built from connector data and posted to a shared channel is
  the third. As a tool call it passes the boundary as any send does: such a
  run's post becomes an approval (the Rule of Two's ask), which reaches the
  person in the app, on Telegram, and as Approve and Reject in their Slack
  DM. A run without that taint goes to Auto Review, which runs the outgoing
  classifier, as a connector's post does. Nothing here bypasses the taint or
  approval rules.
- **The scrubber at the last step.** The boundary does not run the
  scrubber on a tool's text (it runs on web queries and on answers that
  leave by themselves, `team::post_check`), so `slack_report` runs it
  before posting and refuses a report that would carry a credential, as an
  @mention's answer is held for one.
- **Routines opt in with one sentence.** The routine install shows "Post the
  report to #name" when the person has a report channel. Ticking it adds
  "When it is done, post the report to the company's Slack report channel
  with slack_report." to the routine's instructions; the routine is
  otherwise unchanged. The person's Slack row in `GET /v1/channels` names
  the channel (`report: "#name"`) for this.
- The tool's app is `report_channel`, not `slack`: `slack` is the
  person-level connector's name, and a built-in may not take a connector's.

## The owner's step

1. At api.slack.com/apps, in Magnus's Slack app (and in a company's own app
   made from the manifest), add the bot scopes **`channels:read`** and
   **`groups:read`** (OAuth & Permissions → Bot Token Scopes). The manifest
   Admin copies has them already.
2. **Reinstall** the app to the workspace (Add to Slack again, or reinstall
   from the app's settings and paste the new bot token) so the token carries
   them. Without them Admin says the app needs the two scopes.
3. In Slack, **invite @Magnus** to the channel (`/invite @Magnus`).
4. In Magnus, Admin → Connectors → Magnus in Slack → Report channel: pick it.
