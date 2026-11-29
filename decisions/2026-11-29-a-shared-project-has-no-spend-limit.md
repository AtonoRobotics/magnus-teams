# 2026-11-29 — A shared project has no spend limit

## Choice
The shared project's monthly limit is removed: Admin › Spend's Shared
projects section and its `workspace` scope of `POST /v1/admin/spend/limit`,
`set_workspace_limit`, its alert, the allowance's workspace branch, the
`workspace` a call's hold and a ledger line carried, the spend payer
`Owner::Workspace`, the shared project home's `spend`, and the
`shared::spend` module.

What stays: `Chat::SpendLimit` still folds, to nothing, so every stored event
reads; a cost older releases charged to `workspace:<id>` still lands on that
project's agent in the breakdown ("Shared project agent · <name>").

## Reason
2026-11-28-team-run-spend-removed kept the limit for one thing: the work a
shared project paid for itself, its own computer's calls. That computer is
gone (2026-11-29-a-shared-project-gets-no-computer) and team-agent runs
ended before it, so the limit bounded nothing, while Admin › Spend still
offered to set it. A member's work in a shared project is their own agent's
and counts against their own limit and the server's. Replaced means removed.
