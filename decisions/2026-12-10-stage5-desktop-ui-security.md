# Stage 5: Desktop App and UI Security Hardening

## Choices
1. **Prevent prototype pollution and card-type spoofing in UI specs (`uispec.js`, `crates/magnus/src/ui/spec.rs`)**:
   - Reject `__proto__`, `constructor`, and `prototype` keys during spec compilation in both JS and Rust.
   - Reject `type=` attributes on top-level cards (`allowType = false`) while preserving `type` for nested fields (`allowType = true`), and re-assert the card element name after `fill()`.

2. **Confine interactive `office` documents and CSS/media rendering (`compose.js`, `artifacts.js`, `word-doc.js`, `sheet-doc.js`, `slide-doc.js`)**:
   - Restrict `office` widget rendering inside `Compose` strictly to explicit file panels (`allowFileOffice`), ignoring `office` in `renderNative()` and top-level `view`.
   - Validate image/gallery URLs and `data:image/*` payloads (excluding SVG from inline data-image sinks unless wrapped with inert CSP), sanitize CSS custom property values in `vars()`, and clamp Word heading levels (`1..=6`) and Sheet formula range expansions (`MAX_RANGE_CELLS = 10_000`).
   - Add an inert `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:">` header inside generated HTML/SVG/Word/Sheet/Slide preview documents and enforce `sandbox="allow-same-origin allow-modals"` on `artifacts.js` print iframes.

3. **Harden URL sinks, bridge calls, and postMessage origin checks (`bridge.js`, `composed-frames.js`, `html-frame.js`, `payments.js`, `admin-security.js`, `password.js`, `connect-web.js`)**:
   - Validate `http:`/`https:` URLs via `Compose.safeUrl` before rendering clickable links or calling `openExternal`, restrict TOTP QR links to `otpauth://totp/`, restrict `connect-web.js` back links to `#` fragments, and require `e.source === window.parent` for `magnus:theme` messages in `html-frame.js`.
   - Enforce `/v1/` path checks and `"x-magnus-client": "web"` headers in `webBridge`, cap in-browser app view calls (`MAX_VIEW_CALLS = 10` + single-flight guard), and escape dynamic attributes such as `title` and artifact `version`.

4. **Harden server UI endpoints (`crates/magnus/src/ui/{frames.rs,assets.rs,apps.rs}`)**:
   - Tighten frame CSP (`frame-ancestors 'self'; form-action 'none'; base-uri 'none'`), add `x-content-type-options: nosniff` and `referrer-policy: no-referrer`, and bound `requested()` per-view tracking with `MAX_REQUESTS_PER_VIEW` (10), `MAX_TRACKED_VIEWS` (1024), and `VIEW_COUNT_TTL_SECS` (3600s).

5. **Harden Tauri desktop runtime (`desktop/src-tauri/src/**`)**:
   - Refuse HTTPS non-public connections without a certificate pin in `App::trust()`, disable HTTP redirects (`Policy::none()`) on pinned and public clients, and validate same-origin + `/v1/updates/desktop/` on `update.download_url` before downloading updates in `update.rs`.
   - Replace caller-supplied frame CSPs with fixed `HTML_CSP` + `sandbox allow-scripts`, bound pending frames (`MAX_PENDING_FRAMES = 64`, `MAX_FRAME_BYTES = 2 MiB`, `FRAME_LIFETIME_SECS = 60s`), bound MCP/API/gzip decompression (`MAX_MCP_RESPONSE_BYTES`, `MAX_API_BODY_BYTES`), and replace UTF-8-splitting SSE parsers with bounded `SseFrames` (`4 MiB`).
   - Clear displays and frames on `sign_out()`, `restore()` 401/403, and `Session::end_here()` (stopping SSE and voice streams), enforce private directory/file modes (`0o700` / `0o600` atomic temp writes), use collision-bounded `create_new` file saves (`save_unique`), bound display queues/windows (`MAX_DISPLAY_QUEUE = 256`, `MAX_DISPLAYS = 16`), timeout stalled loopback callback sockets (`CALLBACK_READ_TIMEOUT_SECS = 5s`), canonicalize `loopback_open` URLs and reject userinfo/query/fragment in `sign_in_listen`, clamp `provider_sign_in` waits (`MAX_SIGN_IN_WAIT_SECS = 3600`), reject ASCII control chars in `allowed()`, reject root/control chars in `local.rs`, cap speech length (`MAX_SPEECH_BYTES = 32 KiB`), and reject quote/newline chars in Windows startup registration.

## Reason
Prevent XSS, UI-spec prototype/type confusion, arbitrary script execution inside document/artifact previews or print frames, redirect/MITM downgrades on pinned desktop clients, unbounded memory growth from gzip bombs/SSE streams/unbounded channels, symlink/race overwrite hazards in downloads/config files, and stalled or confused-deputy loopback OAuth flows.
