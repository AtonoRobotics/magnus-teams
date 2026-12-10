# Stage 3: Sandbox, Local Agent, Browser Sidecar, Voice, Computerd, and Egress Hardening

## Choices made
1. **Windows `local_exec` fails closed (`crates/local`):**
   Deleted the unverified PowerShell + post-spawn Job Object wrapper (`crates/local/src/confine/windows.rs`) and enforced `confine::ensure_exec_supported(std::env::consts::OS)` in `exec()`, so `local_exec` returns an explicit refusal on Windows and unsupported platforms until kernel-enforced confinement (AppContainer) is implemented and runtime-tested. Replaced means removed.
2. **Local agent client, path, file read, and pipe-drain hardening (`crates/local`):**
   Added `CONNECT_TIMEOUT_SECS` and `redirect::Policy::none()` to `serve()` so `bearer_auth` is never forwarded on redirects; rejected control characters in `Folders::new` and escaped `\n`/`\r` in macOS Seatbelt quoting; enforced `is_file()` plus `Read::take(limit + 1)` in `read()` and `download()`; and moved `run_bounded()` to drain stdout and stderr concurrently with `MAX_CONTROL_OUTPUT_BYTES` caps to prevent >64 KiB pipe deadlocks.
3. **Browser sidecar & egress proxy isolation (`browser/`, `crates/magnus/src/browser.rs`):**
   Moved the `filled` secret set in `browser/sidecar.js` from process-global scope into each run entry (`runs.get(run)`) and cleared it on `close` and `close_all`, removing cross-run secret inference. Replaced string-concatenation socket parsing with `Buffer`-based framing bounded by `MAX_REQ_BYTES`, applied owner-only `0o600` permissions on the Unix socket, validated TCP ports `1..=65535` in `browser/destinations.js`, and bounded `read_reply` in `crates/magnus/src/browser.rs` with `MAX_BROWSER_REPLY_BYTES`.
4. **Voice service hardening (`voice/server.py`):**
   Added `SOCKET_TIMEOUT_SECS = 60` on `Voice`, unwrapped IPv4-mapped IPv6 addresses in `allowed_here()`, and required `speak()` JSON bodies to be objects (`400` otherwise).
5. **Computerd confinement, timeouts, and updater checks (`crates/computerd`):**
   Added `HANDSHAKE_TIMEOUT_SECS` / `MAX_ACK_BYTES` to `relay::handshake_guest`, `API_CALL_TIMEOUT_SECS` / `MAX_API_STATUS_BYTES` to `relay::api_call`, set `PR_SET_NO_NEW_PRIVS` after privilege drop in `relay` and `forward`, verified `root_only` on `images_dir` and `staging.parent()`, and rejected symlinks at `p.staging`.
6. **Computer egress proxy and display ticket authentication (`crates/magnus/src/computer/`):**
   Tightened `egress/http.rs` request-line and header token validation, strict authority/port parsing (responding `400` on invalid `CONNECT` targets before leaf-certificate generation), and `MAX_PAGE_ASSETS_PER_PAGE`; fixed case-insensitive wildcard `*.suffix` matching in `egress/policy.rs` and `egress/surrogate.rs`; rejected header-unsafe credentials in `swapped()`; and enforced `credential(&h)` checks on `/v1/computers/{id}/display` for cookie-authenticated callers as well as `Authorization` headers.

## Reason
All fixes enforce fail-closed boundaries (unverified Windows execution, non-regular file hangs, oversized IPC/handshake frames, cross-run secret state, HTTP smuggling, and cross-user display cookies) without altering external protocol contracts for valid callers.
