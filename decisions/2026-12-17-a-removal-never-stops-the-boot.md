# A removal never stops the server from starting

Production was down from 2026-12-14 17:29 to 2026-12-17 (every request a 502). A task removed on 12-13 deleted the content of its events. The running server was unaffected, but after an OOM kill each start replayed the log and stopped on event 12963, a `notice` whose `text` was gone ("missing field `text`"). It restarted over 25,000 times. The fix on main (a default for the notice's text) never shipped because every release since 12-12 stopped on stale brokered image pins.

Choice: a record whose content was deleted, and that no longer reads without it, is skipped with a warning (`log::parse_stored`) at load, in the run trace and in the backup check. Any other record that does not read still stops the boot, as before. The work such a record belonged to was removed, so skipping it loses nothing that is still kept. One person's removal must never take the server down for everyone.

Checked against production: all 5,245 records whose content is gone read on main, so nothing is skipped today; this is the guard for the next kind that misses a default.
