# Backups give their memory back

The server ran out of memory on 2026-12-14 at 17:29 PST, 28 seconds after its daily backup started. The system's memory history (sar) shows memory flat all day and stepping up at each backup: +9.6 GB on 12-11, +1.3 GB on 12-12 (peak +5.5 GB), +5.6 GB on 12-13, reaching 22.4 GB of 28 GB before the fourth backup. A backup built the whole log as JSON several times over (a second copy from `json!`, the plaintext, the sealed bytes, then a parse and replay to check it). glibc's allocator kept what it freed, so the server never returned it.

Choice: the backup moves each part into its document instead of copying it, and drops each stage once the next exists. After the backup, and after the startup load, the server gives its freed memory back (`memory::give_back`, glibc `malloc_trim`). A test shows 599 MB staying resident without it.

The backup still builds the whole log in memory once. Streaming it, so a backup holds only a chunk at a time, is the next change.
