# A wedged server is restarted by systemd's watchdog

2026-12-01. Production (0.2.6-test.524) stopped answering at 20:34 PST, just
after an update, and stayed down for 25 minutes. Cloudflare's 502 for
teams.pyrallon.ai was only the origin's silence: the tunnel was up.

## Cause

`follow_up_due` decided a follow-up reading inside a state read and, inside it,
asked `boundary::facts` for each called tool's app. That reads the state again
(`Kernel::connector` → `all_connectors`). std's `RwLock` queues new readers
behind a waiting writer, so when a commit waited between the two reads, the
reader waited for the writer and the writer for the reader. Every runtime
worker then blocked on the lock, the listeners stopped accepting, and the
process stayed up, so `Restart=always` never fired and `magnus-health`
(host checks only) reported `ok` throughout.

## Choices

- The tools a reading called are gathered under the lock and their apps
  looked up after it is let go. A test-only counter in `Kernel::read`
  (`kernel/read_nesting.rs`) counts a read taken inside another on the same
  thread; the regression test asserts none in `follow_up_due`.
- The server feeds systemd's watchdog (`crate::watchdog`): a thread of its own
  sends `WATCHDOG=1` only after it has read the state lock and the async
  runtime has run a trivial task. The unit sets `WatchdogSec=180`, so a server
  unresponsive for three minutes is aborted (leaving a core dump of the stuck
  threads) and restarted.
- Booting is never a restart: until the kernel has booted, here or after an
  update has replaced the process, the watchdog is fed unchecked. 180 seconds
  is far above any lock hold a healthy server has, so a slow commit is not a
  restart either.
- Every restart is visible: systemd logs `Watchdog timeout` in the journal, and
  `magnus-health` reports whether the server answers on 127.0.0.1:7801, its
  restart count and the last watchdog timeout.
