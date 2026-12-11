# Stage 7: Unified `ChannelDriver`, Verified Email-CC, Microsoft Teams, WhatsApp Cloud API, and Zero-PII Web Push PWA

## Context

Stages 1–6 hardened Magnus's model router and cost triage, policy boundary, personal remote MCP/OpenAPI integrations, semantic memory and entity graph, semantic desktop control (`AT-SPI2`/CDP with pooled virtual displays), and compiled hybrid workflow runtime. External user reachability remained limited to Telegram and Slack bots with duplicated identity-linking/outbound delivery helpers, no authenticated inbound Email-CC channel, no Microsoft Teams or WhatsApp transports, and no native background Web Push notifications for mobile PWA approvals.

Stage 7 unifies channel transport abstractions under `ChannelDriver`, adds fail-closed Email-CC, Microsoft Teams Bot Framework (`msteams`), and WhatsApp Cloud API (`whatsapp`) transports alongside a Zero-PII RFC 8291/8292 Web Push engine and Service Worker PWA.

## Choices

1. **Unified `ChannelDriver` Abstraction & Delivery/Brief Wiring (`crates/magnus/src/channels/driver.rs`, `deliver.rs`, `morning_brief.rs`, `routes.rs`, `telegram/mod.rs`, `slack/mod.rs`)**
   - Defined `ChannelDriver` atop `Outbound` with `ChannelDescriptor` and `ChannelCapabilities` (`interactive_approvals`, `threads`, `attachments`, `voice_notes`, `direct_link`) implemented across Telegram, Slack, Email-CC, Microsoft Teams, and WhatsApp.
   - Consolidated shared identity and security helpers in `channels/driver.rs`: fail-closed unique `by_email`, conflict-checked atomic `bind_account` and `unlink_account`, `check_https_or_local` configuration URL checks, and shared `release_gate` privacy/credential outbound filtering.
   - Preserved backwards compatibility in `GET /v1/channels` (`driver::views`), keeping `telegram` and `slack` at indices 0 and 1 and appending Stage 7 channels once configured or linked.
   - Updated `deliver::ask_of` (`decide = i.kind == "approval" || i.kind == "workflow_gate"`) so compiled Stage 6 workflow gates offer interactive approval actions across channels, and expanded `morning_brief::CHOICES` to all six options (`none`, `slack`, `telegram`, `email_cc`, `msteams`, `whatsapp`).

2. **Fail-Closed Inbound Email-CC & Threaded SMTP/Relay Replies (`crates/magnus/src/channels/email_cc/`, `crates/magnus/src/mailer.rs`)**
   - Enforced inbound mail gateway HMAC-SHA256 authentication with a 5-minute replay window (`verify_gateway`), payload size bounds, automatic loop/bounce suppression (`Auto-Submitted`, `Precedence`, `X-Autoreply`, self-loop detection), fail-closed SPF/DKIM/DMARC verification (`verify_sender_auth`), DKIM organizational domain alignment against the sender domain, and optional `allowed_domains`.
   - Placed per-kernel deduplication (`k.email_cc.taken.first`) after sender verification, account binding, and attachment decoding, keyed as `mid:{verified.from}:{message_id}` (or body SHA-256 when `Message-ID` is absent) so rejected unlinked senders (`403`) or malformed attachments (`400`) never poison future valid deliveries for legitimate users.
   - Kept direct messages on the standard personal `intake::take` chat flow, while emails copying external participants run as untrusted `Asked` tasks (`Label { untrusted: true, private: false }`) whose answers pass `driver::release_gate` and are emailed strictly to the authenticated sender alone (never reply-all to external CCs). Extended `mailer::send_reply` / `send_with_secret` to emit RFC 5322 `In-Reply-To` and `References` headers when replying on a thread.

3. **Microsoft Teams Bot Framework Channel (`crates/magnus/src/channels/msteams/`)**
   - Verified every inbound Bot Framework webhook JWT (`verify::verify_jwt`) against cached JWKS keys (`RS256` and `ES256` via `ring`), checking `iss`, `aud`, `tid`, `exp`, and `nbf`, paired with strict `serviceUrl` validation (`validate_service_url`) against HTTPS `.botframework.com` / `.trafficmanager.net` or explicit `allowed_service_urls`.
   - Checked `Msteams::now(&k)` (`503 Service Unavailable` when secrets are missing) prior to `k.msteams.taken.first` deduplication so transient unavailability never swallows Bot Framework webhook retries.
   - Cached OAuth2 client-credentials bearer tokens using an explicit `TokenCache` type alias, implemented Adaptive Card interactive `Approve`/`Reject` submissions with `PUT` card settlement (`update_activity`), and gated channel `@mention` runs through `scrub_check` and `sweep_asked` (`driver::release_gate`).

4. **WhatsApp Cloud API Channel (`crates/magnus/src/channels/whatsapp/`)**
   - Implemented Meta webhook verification (`GET` challenge check via constant-time compare against `whatsapp_verify_token`) and mandatory `X-Hub-Signature-256` HMAC-SHA256 verification on `POST` payloads using `whatsapp_app_secret`.
   - Disabled implicit display-name linking; unlinked WhatsApp senders receive a one-time claim token and must explicitly send `LINK <code>` (or claim in-app) to bind their number.
   - Wired DM message intake (`intake::take`), interactive Cloud API reply buttons (`approve:{id}` / `reject:{id}`), and `settle` status notifications.

5. **Zero-PII Web Push Backend (`crates/magnus/src/web_push/`, `events.rs`, `events_content.rs`, `state.rs`, `forget.rs`, `api.rs`, `cli.rs`, `kernel.rs`)**
   - Implemented pure-`ring` RFC 8291 + RFC 8188 `aes128gcm` payload encryption (`encrypt_aes128gcm`) and RFC 8292 VAPID ES256 JWT authorization headers (`VapidKeyPair`) backed by a vault-persisted PKCS#8 P-256 keypair (`web_push_vapid_pkcs8`).
   - Enforced a strict Zero-PII payload schema (`ZeroPiiPing`: `kind`, optional `ask_id`, `pending` count, and `url` rooted under `/#/approve`) so no prompts, message bodies, recipients, or dollar amounts ever traverse third-party browser push relays.
   - Event-sourced browser push subscriptions and delivery marks under `Ev::WebPush` (`State::web_push`), added `events_content.rs` content stripping and round-trip tests (`web_push_content_fields_have_defaults`), exposed caller-isolated routes (`/v1/push/vapid-key`, `/v1/push/subscriptions`, `/v1/push/subscriptions/{id}`, `/v1/push/test`) with `Egress` + `validate_endpoint` SSRF protections, automatically unsubscribed `410 Gone`/`404` endpoints, and wired complete `Forget` erasure.

6. **Zero-PII Service Worker & Mobile PWA Inbox (`desktop/ui/sw.js`, `crates/magnus/src/ui/assets.rs`, `desktop/ui/{mobile-approve.js,channels.js,settings-sections.js,server.js}`)**
   - Embedded `desktop/ui/sw.js` in `ui/assets.rs` with `Cache-Control: no-store` and `Service-Worker-Allowed: /`; the service worker constructs notifications exclusively from fixed safe text plus pending count and restricts `notificationclick` targets strictly to `/#/approve*`.
   - Added channel linking/unlinking metadata for `email_cc`, `msteams`, and `whatsapp` in `channels.js`, Morning Brief channel selectors and `Enable push alerts` controls in `settings-sections.js`, `Server.push` API wrappers in `server.js`, and subscription helpers in `mobile-approve.js`, exempting self-authenticated Stage 7 webhook paths in `devices::admit` and exposing push delivery metrics/status cleanly.

## Consequences & Verification

- **Positive:** Users can safely reach Magnus from verified Email-CC, Microsoft Teams, WhatsApp, and mobile PWA Web Push notifications under unified channel capability, policy, SSRF, privacy-gating, and erasure guarantees.
- **Verification observed:**
  - Targeted Stage 7 suite after final Clippy/dedup/retry fixes (`task-6420`): `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -j 1 -p magnus --lib -- channels:: web_push:: events::content_test events::replay_test forget_tests ui::assets::tests morning_brief` -> **70 passed; 0 failed; 0 warnings** (`47.32s`).
  - Full `magnus --lib` suite (`task-6364`): **1,653 passed; 1 failed (`shared::coedit::records::tests::many_records_merge_in_linear_time` at `10.213s` under 8-way CPU contention); 1 ignored** (`465.29s`); isolated `--exact` re-run of `shared::coedit::records::tests::many_records_merge_in_linear_time` -> **1 passed; 0 failed** (`4.02s`).
  - Remaining workspace crates (`task-6370`): `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -j 1 --workspace --exclude magnus --lib --bins` -> exited `0` (all crates including `magnus-guest` 26/26, `magnus-local` 33/33, `magnus-local-proto` 3/3, `magnus-microsoft-365` 2/2, `magnus-quickbooks` 1/1, `magnus-scratch` 10/10, `magnus-shopify` 13/13, `magnus-slack` 5/5, `magnus-stripe` 1/1, `magnus-xero` 1/1).
  - Workspace compilation check (`task-6391`): `cargo check --locked --tests --workspace` -> exited `0` (0 warnings).
  - Clippy ratchet (`task-6412`): `sh ci/ratchet.sh clippy` -> exited `0`, `clippy warnings: 2 (baseline 2, ci/clippy-baseline)` (0 new warnings).
  - Static, ratchet, CI, UI, and protected-path checks (`task-6416`): `cargo fmt --all --check`, `sh ci/ratchet.sh size`, `sh ci/ratchet.sh retired` (`retired teams: 261 left`, 0 regression), `sh ci/ratchet.sh tokens` (`always_tools_bytes: 38945`, `chat_prompt_bytes: 5946 <= 6008`, `agent_prompt_bytes: 4434`), `sh ci/no-scripts.sh`, all `ci/*-check.sh`, all `desktop/tests/*-check.mjs` (including `stage7-pwa-push-check.mjs`), and `git diff --name-only HEAD -- tests/invariants .claude Cargo.lock` -> all exited `0`.
