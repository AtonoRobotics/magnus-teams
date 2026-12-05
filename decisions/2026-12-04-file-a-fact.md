# Filing a fact: `memory_index::file_fact`

2026-12-04. From an architecture review of the kernel, approved by the
owner.

## What was wrong

- Three writers filed a fact, each with its own copy of the rules:
  `memory_write` (the model's and the memory pass's, in `tools_core`),
  `POST /v1/memory` (`api.rs`), and About you (`onboarding/about.rs`
  `write_facts`, which a kept noticed fact also goes through).
- Each found duplicates among all of the person's facts, whatever their
  taint. A fact first filed by a run that read a web page made the
  person's own later copy "already remembered". Only clean facts are
  loaded into a run (`memory_context`), so it was never loaded, and
  `memory_search` kept marking it untrusted.
- The length rules disagreed: 300 characters for `memory_write`, 4,000
  (`compose::MAX_TEXT`) for the API, and none in `write_facts`. A fact past
  the 4,096-byte load budget is remembered and never shown.

## The choice

`Kernel::file_fact(Filing)` in `memory_index.rs` is the one write. A
filing names the person, the fact, its topic, who tells it (`Teller::Person`:
clean, by "person"; `Teller::Run`: the run's taint and private sources, by
the memory pass or the model), and whether it answers its topic (About
you: only the same words under the same topic are the same fact). It:

- refuses an empty fact or one over `MAX_MEMORY_FACT_CHARS` (300), the one
  length rule (`length_refusal`); a compile-time check holds that the
  longest fact fits `MAX_LOADED_MEMORY_BYTES`;
- keeps the fact already remembered that says the same, if it is at least
  as clean (`Filed::Known`);
- otherwise files it (`Filed::New`), and puts a less clean copy of the
  same fact in the person's trash, so their own words are what is loaded
  and searched.

`memory_write` keeps what is about its run: the audience
(2026-12-04-one-audience-for-a-run), the per-run cap and that the person
said something in it.

Replaced and removed: `fact_refusal`, and each writer's own duplicate
search, length check and `Ev::Memory`.

## Tests

`memory_index_tests.rs`: a tainted fact, then the person's own copy, is
filed clean, loaded, and the tainted copy trashed; a fact is the same only
as one at least as clean; one length rule for the API, `memory_write` and
an About you answer.
