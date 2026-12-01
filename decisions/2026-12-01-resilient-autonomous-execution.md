# Resilient Autonomous Execution: Auto-Resume, Deeper Lost Recovery, and Denial Pivot Hints

## Choice
1. **Bounded auto-resume on transient provider/rate-limit suspensions**: When `agent_loop` exhausts immediate retries on `ErrorClass::Unavailable` or `ErrorClass::UsageLimit`, it emits `Ev::Wait` with exponential backoff (`MIN_PROVIDER_RESUME_WAIT_SECS = 60` up to `MAX_PROVIDER_RESUME_WAIT_SECS = 15 * 60`, max `MAX_AUTO_RESUMES_PER_RUN = 5`). `Kernel::sweep` now auto-resumes `Suspended` runs whose `reason` is `"timer"`, `"provider"`, or `"usage_limit"` once `wait_until <= now`, keeping the pinned model (Inv 5).
2. **Stronger `when_lost` recovery ladder**: Raised context resets to `MAX_CONTEXT_RESETS = 2` before suspending, and removed the defeatist `"or call task_fail"` nudge from the first reset note so the agent switches tools/strategies first.
3. **Actionable pivot hints on boundary denials**: `boundary/record.rs` appends concrete pivot hints (e.g., use `research_web`, `add_computer_destination`, or connected app tools) while preserving the Inv 5 retry contract.
4. **Higher default outcome retries**: Raised `DEFAULT_MAX_RETRY_COUNT` from `2` to `4` in `outcomes.rs`.

## Reason
Autonomous tasks previously stayed frozen forever on transient model outages or rate limits (`retry_after_s > 32s`), suspended on the second stuck trigger when no `escalate_to` model was set, and gave up quickly after dead-end denial strings.
