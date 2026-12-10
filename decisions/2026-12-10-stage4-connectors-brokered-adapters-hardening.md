# Stage 4: Hardening model adapters, brokered microVMs, generated connectors, MCP, and OAuth

## Context
During the Stage 4 security and correctness review of model adapters, brokered connector microVMs, declarative generated connectors, MCP clients, and OAuth/relay sign-in flows, several boundary gaps were identified:

1. **Adapter IPC & HTTP clients (`crates/adapter-proto`, `crates/adapter-anthropic`, `crates/adapter-openai`):**
   - `adapter-proto::serve` relied on process umask for the Unix listener socket and used unbounded `read_line()` on both server requests and `Call::next()` client events.
   - Both model adapters built `reqwest::Client` without disabling HTTP redirects or setting a stream idle `read_timeout`, risking API key leakage on provider redirects and indefinitely stalled streams.
   - Both SSE decoders called `String::from_utf8_lossy(&chunk)` before framing `\n\n`, corrupting multi-byte UTF-8 split across chunks, skipping `\r\n\r\n` framing in `adapter-anthropic`, and buffering without a byte limit.
   - `adapter-openai` had unbounded `client_version` caching/responses, unvalidated `{client_version}` substitution, unvalidated Gemini model path segments in `images.rs`, unbounded `tool_calls[index]` allocation in `chat.rs`, unvalidated device verification/revocation URLs, and an integer overflow panic (`Instant::now() + Duration::from_secs(u64)`) in `auth.rs`.
2. **Brokered connectors (`brokered/kit`, `brokered/xero`, `crates/magnus/src/brokered.rs`):**
   - `brokered/kit` lacked strict CRLF/control-char checks on raw HTTP/1.1 formatting, lacked socket timeouts and response size caps, could overflow `usize` on malicious chunked lengths in `dechunk()`, and cleared `CALL_HOST` without a panic drop guard. `brokered/xero` also bypassed the shared kit formatting.
   - `crates/magnus/src/brokered.rs` did not restrict instance directory/socket permissions, leaked `busy > 0` when a `call()` future was dropped/cancelled mid-flight, read `connect()` vsock `OK` acknowledgments and proxy `CONNECT` headers without timeouts, permitted extra tokens on proxy `CONNECT` lines, and spawned unbounded proxy tasks.
3. **MCP, generated connectors, and OAuth/relay (`apps.rs`, `generated/`, `oauth.rs`, `connectors/`):**
   - `apps.rs` SSE response parsing split only on `\n\n` instead of normalizing `\r\n`.
   - `generated/exec.rs` checked `starts_with(base_path)` without a `/` segment boundary (allowing `/v2` to match `/v2-admin`), allowed dot-segment path args (`.`/`..`), and did not reject control chars in header credentials. `generated/mod.rs` accepted control characters in `set_token()`.
   - Direct and relayed OAuth sign-in returned `authorization_endpoint` without validating scheme/authority (`https`, or `http` only when `allow_private_networks`), left pending `SignIns`/`Waits` maps uncapped, read remote OAuth/discovery/relay JSON bodies unbounded, permitted query/fragment/userinfo on `oauth::loopback()`, and could panic in `relay::timely()` on extreme timestamps (`i64::MIN`).

## Decision
Harden each boundary directly in place:
- Set owner-only `0o600` socket permissions in `adapter-proto::serve`, cap IPC request/event lines at 64 MiB, and share a bounded raw-byte `adapter_proto::SseFrames` decoder across both adapters so UTF-8 decoding happens only after complete frames (`\r\n\r\n`, `\n\n`, `\n\r\n`) are buffered.
- Disable redirects (`Policy::none()`), enforce a 300s idle `read_timeout`, cap non-stream/version/auth bodies, bound `client_version` cache entries and character set, validate Gemini model path segments, bound `tool_calls` array growth, clamp device-flow poll intervals/deadlines safely, and validate provider verification and discovered revocation URLs in the adapters.
- Enforce strict HTTP/1.1 framing validation, socket read/write timeouts, 32 MiB read caps, checked chunk arithmetic, and a `HostGuard` drop guard in `brokered/kit`, and migrate `brokered/xero` onto `magnus_brokered_kit::exchange_with_headers`.
- Restrict brokered microVM directory (`0o700`) and proxy socket (`0o600`) modes, guard `busy` count with RAII `BusyGuard`, bound and time-limit vsock `CONNECT` handshakes and proxy header reads, require exact 3-token `CONNECT ... HTTP/1.{0,1}` request lines, and cap concurrent proxy tunnels via semaphore.
- Normalize `\r\n` in MCP SSE responses, enforce `/` path segment boundaries, dot-segment rejection, and control-character rejection in generated connectors, validate OAuth `authorization_endpoint` schemes/authorities, cap pending sign-in maps (evicting expired and oldest entries), tighten `oauth::loopback()`, and route all remote OAuth/discovery/relay JSON reads through bounded `egress_client` helpers.

## Consequences
- All model adapters and brokered microVM components fail closed on redirect, smuggling, overflow, slowloris, or malformed upstream responses without sacrificing normal provider compatibility.
- Regression tests covering every fix run as part of the fast test suites.
