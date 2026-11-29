# The shared browser suites follow the app as it is

chat_looks_alike and shared_own_view had failed since before the shared
rename. Each failure was the suite, not the app:

- A newcomer is shown the onboarding window once (2026-11-28-onboarding-in-magnus).
  It is modal, so everything typed and clicked behind it went nowhere. The
  suites close it as a person would, as screens.mjs does.
- In Nova a message to someone is a box on the stage, not a corner pop-up
  (the stage decision of 2026-11-20). The suite opens that box.
- The shared project's rail, its channel archive and the add-person picker
  are gone. The people page adds from its suggestions or by name, and a
  deleted conversation is marked `deleted` in the person's home. The suite
  uses those and drops the steps for what is gone.
- A run asked from a shared conversation ends with `task_complete`, and a chat
  turn answers in plain text. The fake model gives the same answer each way.

Other browser suites that sign in a person with no work yet will meet the
same onboarding window.
