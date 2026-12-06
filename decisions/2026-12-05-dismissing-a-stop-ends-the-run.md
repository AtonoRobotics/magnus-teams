# Dismissing the notice a run stopped on ends the run

2026-12-05. Found deleting a test chat in the installed app (test.562).

A run stopped by an error waits on its notice, which offers Continue and
Dismiss. Dismiss only put the notice away. The run stayed paused on no card,
the chat kept "Needs your decision", and the trash refused the chat for good
("the task is still running; cancel it first"), with no Cancel in the chat
to reach.

## The choice

Dismissing the kernel notice a run is stopped on cancels the run, with its
sub-agents, in the same write (`Kernel::respond`, `cancel_tree`). Dismiss on
that card means the person does not want the work to go on. Kill switch and
schedule notices are excluded, since they stand for no stop of this kind. A
notice the run no longer waits on (it was resumed since) ends nothing.

Runs already left paused this way are cancelled from their task's page.

A paused answer in the chat also shows Stop under it. The composer gives no
Stop for paused work, so before this a chat whose answer was already stuck
could not be ended or deleted from the chat at all.
