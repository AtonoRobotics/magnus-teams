# A filed fact keeps its label

**Was wrong.** Filing a fact (`Kernel::file_fact`,
decisions/2026-12-04-file-a-fact.md) trashed every copy of the same fact
that was not at least as clean as the new one. That included a copy tainted
in another way: a copy from the person's mail (private) was trashed when a
run that read a web page (untrusted, not private) filed the same fact, and
the fact lived on labelled not private. An injected page could do it.

**Choice.** Only a copy strictly less clean than the new one goes to the
trash. A copy at least as clean, or tainted in another way, stands in for
the new one, which is not filed, so no copy loses a label to a later write.

Also: where others read what a run says, `memory_search` now refuses as an
error, as `memory_write` and `memory_forget` already did.

Tests: `memory_index_tests::a_copy_tainted_another_way_keeps_its_label`,
`audience_tests::memory_search_in_a_slack_mention_does_not_reach_the_thread`.
