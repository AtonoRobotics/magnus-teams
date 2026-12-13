# The README is written for outside readers

The repository is public, and its README only pointed to `AGENTS.md`, `docs/` and `decisions/`. An outside reader, whether an evaluator, a reviewer or a future operator, could not see what Magnus guarantees or where the evidence for it is without digging through the record themselves.

The README now covers, in this order:

- what Magnus is, and its premise that the model is untrusted;
- its status;
- the architecture, as the code has it;
- the eight invariants, each linked to its tests;
- how the tests are checked, through `docs/invariant-mutations.md`, the fast tier and the ratchets;
- where the decision and progress record is;
- how to build and test;
- the layout;
- the known gaps before others can run it.

Every claim in it was checked against the code, not the proposals, because `decisions/` and `docs/proposals/` include retired designs. It names no retired concept, and `ci/ratchet.sh retired` holds for it.

The gaps are listed rather than hidden: there is no operator guide, no license (`UNLICENSED`) and no security policy. A license and a vulnerability-reporting channel are promises to outside users, so they are the owner's choice and are not made here.
