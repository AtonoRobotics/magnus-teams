# 2026-12-02: Token-budget CI ratchet and worker-model routing for auxiliary passes

## Context
Commits `f2871c7..e7a2eaa` landed cross-run system caching, conversation-keyed prompt caches, 128 KB compaction, on-demand browser/computer deferral, and `use_tool` so `find_tools` never mutates the offered tool list. Two structural gaps remained:
1. Lightweight auxiliary `paid_call` passes (`auto_review` credential review, `knowledge` typed extraction, and `chat_actions` spoken scripts) still ran on the primary flagship model even when `[model] worker` was configured (unlike `run/memory.rs`).
2. Nothing in `ci/fast.sh` prevented future tool additions or prompt edits from silently inflating the baseline always-offered tool/prompt byte budget back up.

## Decision
1. **Worker-model routing:** Route `auto_review::review_credential_use`, `knowledge::extract_typed`, and `chat_actions::write_spoken` to `self.cfg.model.worker_model()`, falling back to the primary/run model when `worker` is unset (mirroring `run/memory.rs`).
2. **CI token-budget ratchet:** Add `ci/ratchet.sh tokens` backed by `ci/token-budget-baseline` (tracking `always_tools_bytes`, `chat_prompt_bytes`, and `agent_prompt_bytes`) and run it in `ci/fast.sh`. Any change that grows the baseline always-offered tool catalog or base prompt prose above its baseline fails fast CI unless deliberately reviewed and updated.
