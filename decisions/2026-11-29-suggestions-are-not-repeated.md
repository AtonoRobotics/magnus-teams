# A suggestion is made once

The owner, 2026-11-29: "redundant suggestions should not be created. Almost
all of the suggestions are repeats of the same few things. Declining them
and giving a reason does not do anything."

Production bore it out. Of 93 suggestions in For you (2026-11-12 to
2026-11-29), the owner declined 70; about 60 were one idea reworded
("inspect the failed magnus-teams CI run"), five even under the same title.
Two causes, both in the kernel:

- The suggestions in For you (from reviews, tasks and the welcome) were in
  no ledger. Only cards in conversations were, so a review never read that
  the person had declined the same idea before.
- The only check compared titles exactly, and let a declined one back with
  `again` and `changed`. A new CI email was always something that changed.

## The choice

- Every suggestion the person has, cards and For you alike, is compared
  with a new one before it is made (`suggestions/repeats.rs`). Two are the
  same when most of the shorter one's words are in the other: title and
  goal, lowercased, without short words, common words or anything with a
  digit (run numbers and commits differ every time). At the share chosen,
  every one of production's suggestions it would have held back repeated an
  earlier one, 65 of the 93, and none was new work.
- A repeat is refused when the earlier one is still waiting, was declined
  (at any time, with or without a reason), was put off within 14 days, or
  was accepted within 30. The refusal names the earlier one and what
  became of it, never its words.
- Two ideas about the same thing that differ in one verb ("rebuild the
  backup index", "defragment the backup index") count as one: most of
  their words are the same, and one card about it is enough.
- `again` and `changed` are removed from `suggest`: a declined suggestion
  does not come back. If things really change, the person asks.
- The ledger every run reads lists the For you suggestions with their
  answers and reasons too, and says never to suggest any of it again.
- The app's button on a suggestion says Decline, and declining one says
  "Magnus won't suggest this again."

The comparison is the kernel's own, so it also finds a suggestion whose
words the model may not see (one from a run that read mail).
