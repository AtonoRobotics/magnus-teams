# The fast tier builds the password hash optimised

**Choice.** The dev profile builds `argon2` and `blake2` at opt-level 3, as
it already does `chacha20` and `poly1305`. Nothing else changes: release
builds were optimised already, and the hash parameters stay as they are.

**Reason.** Every fast run on main from 33604e09 to 62e1cfc7 failed or was
cancelled at the fifteen-minute limit, so nothing pushed on 2026-11-30 was
released, including the fixes for Magnus hedging and refusing work it could
do. At 62e1cfc7 every test passed, but the magnus lib tests took 537 s on the
hosted runner. Timed per test on Strix Beta:
- A test that boots a server through `admin_app::tests::server_with` set
  four passwords, and each Argon2id hash took about 0.4 s unoptimised.
  Kernel boot itself took 81 ms.
- With the two crates optimised, the summed test time fell from 1374 s to
  876 s, and tests that boot a server went from 1.5–2.4 s to about 0.75 s
  when run alone.
- The whole magnus lib suite on four test threads, as a hosted runner has,
  took 149 s before and 84 s after.
