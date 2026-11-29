# 2026-11-29 — Agents read the product as it is

## Choice
`AGENTS.md` opens with what Magnus is today: each person's own Magnus, and
shared projects as that chat with more people in it, where whoever asks is
answered by their own Magnus. It says the code is the product, and that
`decisions/` and `docs/proposals/` also keep retired designs, which are history.
The decisions that described missions, lanes and the Release Airlock as current
(2026-11-22 and 2026-11-23), and the 2026-11-09 team mockups, now begin with a
note saying they were retired and pointing to the decision that retired them.
The body of each record is unchanged.

The main checkout at `~/magnus-teams` was 169 commits behind `main` and still
held the `team` module and its missions. It was fast-forwarded.

## Reason
An outside agent asked to review the product listed team missions and the
Release Airlock as its leading features. It had read the stale checkout and the
old decisions, and nothing it read said those had been retired. A record keeps
what was decided, and a one-line note at its head keeps a reader from taking
it as the current product.
