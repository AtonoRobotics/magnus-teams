# Proactive Prepare-and-Stage Reviews and Broader Watch Triage

## Choice
1. **Broader ambient watch triage**: Increased `ambient_watch::triage_watched_diff` inspection window from 1,200 to `TRIAGE_PREVIEW_CHARS = 8_000`, removed `notifications@github.com` from blanket noise suppression, and checked a broader set of actionable hints (`mention`, `comment`, `reply`, `question`, `request`, `approve`, `pull request`, `action required`, `review requested`, `assigned`) before suppressing single-item `noreply`/newsletter diffs.
2. **Prepare-and-stage review instructions**: Updated `instructions/review.md` so reviews actively gather context, advance `open_work`, and stage ready-to-approve drafts/cards instead of defaulting to silence ("Most reviews end with nothing to say"), while still avoiding noisy interruptions for routine status.

## Reason
Previously, `ambient_watch` silently dropped GitHub notifications and signals appearing past byte 1,200, and `review.md` explicitly instructed the model that most reviews should do nothing. Combined with Stage 2's zero-stall staging on unattended runs, reviews can now do real prep work and surface ready-to-approve actions cleanly.
