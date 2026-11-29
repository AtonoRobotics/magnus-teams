# Team-run spend limits and channel limits are removed

Team-agent runs ended (`2026-11-28-team-run-code-removed`), but the money
rules still had a branch for them: the allowance stopped a team run partway
when its workspace's or channel's limit was spent, a call's hold and the
ledger's line carried a team channel, alerts watched each channel's limit,
and both the owner's `/v1/workspaces/{ws}/limit` route and Admin › Spend
could set a channel's limit. A channel's limit only ever bounded the team
agent working there, so nothing it guards exists now. Under "replaced means
removed" it goes.

## Choice

- **Deleted:** `team::spend::stop_partway`, the team branch of
  `scope_of_run` (a run's calls count against its run tree, grant, person
  and the server; never a workspace), the `channel` limit of `Left`, `Hold`
  and `HeldFor`, `Line.channel`, `Spent.channels_usd` (`spent_this_month` is
  now the workspace's total), the channel alerts, the `channel` scope of
  `POST /v1/admin/spend/limit`, `channel_limits_usd`, the owner's
  `/v1/workspaces/{ws}/limit` route (no screen called it; the desktop's
  `workspaces.setLimit` went with it) and its scratch suite, and the channels
  of the workspace home's `spend`.
- **The workspace limit stays.** Work a shared project pays for itself (its
  computers' calls, `Owner::Workspace`) counts against it, and Admin › Spend
  sets it (`set_workspace_limit`, formerly `set_team_limit`). Its alert reads
  "The shared project W's limit".
- **The record stays.** `Chat::SpendLimit` still folds; one naming a channel
  reads as nothing. The ledger still files an older release's team run under
  its workspace, so that month's spend is not re-attributed on replay, and
  `team:<ws>` stays its agent in the breakdown. An `alerted` event with a
  `channel:` key stays in the record of alerts sent.
