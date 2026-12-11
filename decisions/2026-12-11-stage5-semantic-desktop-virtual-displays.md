# Stage 5: Semantic Desktop Control (`AT-SPI2` + Loopback CDP) & Virtual Xvfb Display Pool

Date: 2026-12-11

## Context

Prior to Stage 5, all desktop automation ran pixel-first on `:0` (`xdotool` mouse coordinates + full root screenshots) with the AT-SPI2 accessibility bridge disabled (`NO_AT_BRIDGE=1`) and Chrome DevTools Protocol unconfigured. Meanwhile, interactive chat/tasks and background/scheduled tasks shared `:0`, causing background work to either collide with user desktop sessions or pause whenever the user held `:0` via takeover.

## Choices

1. **Typed Guest Wire Extensions (`crates/computerd-proto/`):**
   - Added `DisplayAlloc { run_id }`, `DisplayRelease { display }`, `DisplayList`, `SemanticTree { display, max_nodes }`, and `SemanticAct { display, action, node_ref, text, keys }` to `GuestRequest` with lockstep coverage in `guest_lines.jsonl` and wire roundtrip tests.

2. **Guest-Side Semantic UI Bridge & Virtual Display Pool (`sandbox/guest/`, `sandbox/desktop/`):**
   - Enabled AT-SPI2 (`NO_AT_BRIDGE=0`, `GTK_MODULES=gail:atk-bridge`, `QT_ACCESSIBILITY=1`, `ACCESSIBILITY_ENABLED=1`) in `magnus-desktop` and added `virtual-start`, `virtual-stop`, and `cdp-port` subcommands managing up to 16 isolated virtual Xvfb + D-Bus sessions (`:10..:25`) while refusing pool operations on foreground `:0`.
   - Updated `magnus-browser` to bind Chromium CDP strictly to `127.0.0.1` (`--remote-debugging-address=127.0.0.1 --remote-debugging-port` mapped deterministically as `9222 + display_num`) with isolated `--user-data-dir` profiles for `:10..:25`.
   - Added `sandbox/desktop/semantic.py` (invoked with `python3 -I` and stdin JSON payload, never exposing input text in process `argv` or invoking `shell=True`) combining AT-SPI2 accessibility nodes and a pure-stdlib loopback-only RFC 6455 CDP WebSocket client (handling pipelined bytes and continuation frames).
   - Added `sandbox/guest/src/display_pool.rs` and `sandbox/guest/src/semantic.rs` (with bounded non-deadlocking stdout/stderr readers) enforcing guest-side redaction of password inputs (`password-text`, `input_type="password"`), 2FA/OTP codes, JWTs, Bearer headers, API keys, PEM private keys, and credential assignments, plus strict `display`, `node_ref`, `keys`, and node/text caps. Left `sandbox/guest/src/browser.rs` unchanged.

3. **Host Defense-in-Depth, Takeover Isolation & Tool Registry (`crates/magnus/`):**
   - Added `crates/magnus/src/computer/virtual_display.rs` and `crates/magnus/src/computer/semantic_redact.rs` tracking run-scoped virtual display leases (`VirtualDisplayPool` on `Kernel`), enforcing independent host-side secret redaction and validation on all untrusted guest semantic responses, and releasing leased virtual displays cleanly in `Kernel::after_end` (`run/memory.rs`).
   - Parameterized desktop shell command generation (`boundary/call.rs`: `computer_command_on`, `screenshot_path_for`) and screenshot capture (`computer/wake.rs`: `act_and_capture_on`) so background virtual displays `:10..:25` use `/tmp/magnus-shot-{N}.png` and never overwrite foreground `:0`'s `keep_screen` preview.
   - Updated `computer/takeover.rs` so unattended background runs (`RunKind::is_background()` / `under_schedule()`) lease `:10..:25`, report `computer_held == false`, are excluded from `start_takeover`'s foreground sweep, and continue running without blocking when a person holds `:0`, while foreground interactive runs on `:0` remain strictly paused during user takeover.
   - Added `computer_ui_tree` and `computer_ui_act` (`Offer::Run(Need::Screen)`, `ON_COMPUTER` untrusted+private label) merged into the `computer` tool (`ui_tree`, `ui_act`) and updated `tool_specs.snapshot.json` while keeping `always_tools_bytes` at baseline `38945`.

## Consequences & Verification

- `python3 -I sandbox/desktop/test_desktop.py`: 11 tests passed.
- `cargo fmt --all --check` & `cargo fetch --locked --offline`: passed.
- `cargo test --locked -p magnus-computerd-proto`: 10 passed, 0 failed.
- `cargo test --locked -p magnus-guest`: 26 passed, 0 failed, 0 warnings.
- `cargo test --locked -p magnus --lib -- computer:: tool_registry:: tool_specs_pin`: 165 passed, 0 failed, 1 ignored.
- `cargo test --locked -p magnus --lib -- computer::stage5_tests`: 5 passed, 0 failed (post-final cleanup).
- `cargo test --locked -p magnus --lib`: 1,634 passed alongside isolated `many_records_merge_in_linear_time` passing cleanly.
- `cargo test --locked -j 1 --workspace --exclude magnus --lib --bins`: all crates passed.
- `cargo check --locked --tests --workspace`: passed with 0 errors and 0 warnings.
- `sh ci/ratchet.sh clippy`: 2 warnings (at `ci/clippy-baseline` = 2).
- `sh ci/ratchet.sh size`, `retired`, `tokens` (`always_tools_bytes: 38945 == 38945`, `chat_prompt_bytes: 5946 <= 6008`), `ci/no-scripts.sh`, `ci/*-check.sh`, and `desktop/tests/*-check.mjs`: all passed.
- Protected paths (`tests/invariants`, `.claude`, `Cargo.lock`, `sandbox/guest/src/browser.rs`): untouched.
