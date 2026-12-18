# Backups stream (format 2)

The owner asked, after the 2026-12-14 out-of-memory crash, that the backup run without loading everything into memory. Format 1 was one sealed JSON document, so it could only be written or read whole, and a backup, its restore check, every scrub after a removal (up to 30 kept backups, each about 550 MB) and a restore each held the whole log several times over.

Choice: format 2 (`MAGNUS-BACKUP-2`, `backup_file.rs`):
- **Layout:** JSON lines (a header, one line per event, the rest, an end that counts the events), sealed in chunks of 1 MiB with the STREAM construction under the same backup key. Each chunk's "last" flag is sealed with it, so a reordered, changed or cut-off file does not open.
- **Writing:** the log streams from one repeatable-read snapshot into the file through a queue of at most 256 rows.
- **Reading:** the check, the scrub (read once to see whether anything goes, rewritten beside the file only if it does) and the restore read it one event at a time.
- **What stays whole:** only the rest (vault, accounts, devices, shared files, database dumps) is held at once.

Format 1 files still read, whole, and a scrub that changes one writes it in format 2. They age out within `keep_days`.

The CLI backup tests had not run since 2026-12-11: their simulated disaster (`DROP TABLE public.content, public.events`) failed on the foreign keys the search work added. They drop with `CASCADE` now, and pass with format 2. The person-erasure suite fails on main before any backup step: the erase call made as `admin:root` gets 403, and a fixture person id breaks the id rule. That is left for its own change.
