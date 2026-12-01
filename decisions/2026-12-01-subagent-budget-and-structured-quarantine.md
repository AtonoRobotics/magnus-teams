# Sub-Agent Budget Headroom and Richer Typed Quarantine Schemas

## Choice
1. **Larger sub-agent default budget slice**: Raised `DEFAULT_CHILD_SHARE` from `0.25` to `0.40` (keeping `MAX_CHILD_SHARE` capped at `0.50`) in `sub_agents.rs` so delegated autonomous work stops failing early on budget exhaustion.
2. **Richer zero-free-text quarantine schema**: Expanded `quarantine_runtime::default_typed_schema()` with typed `action_needed` (bool), `has_deadline` (bool), `category` (enum), and `sentiment` (enum) alongside `relevant`, `priority`, and `count`, keeping all free text behind CaMeL `$qN` handles (Inv 4).
3. **Preserved `run_end.rs` and Inv 7 `task_complete` semantics**: Kept tree-cancellation and read-back `not_done` reporting untouched so existing invariants remain unchanged.

## Reason
Quarantined routines previously only saw `{relevant, priority, count}`, leaving the planner blind to whether an item needed action, had a deadline, or what category it belonged to. Sub-agents previously failed immediately upon hitting a 25% slice of remaining parent budget.
