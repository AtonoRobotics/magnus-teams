# Stage 2 Hardening: Invites, TOTP Transport, A2A Validation, Egress Unification, and Slack URLs

Stage 2 hardens the HTTP authentication, invitation, A2A, fixed-endpoint egress, and Slack surface:

1. **Invitation & join HTML pages (`crates/magnus/src/admin_app/invite_page.rs`, `crates/magnus/src/account_links.rs`).**
   - `invite_page::shell` now HTML-escapes `<title>` and emits `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, and `Content-Security-Policy: frame-ancestors 'none'`, matching `api::sign_in::reset_shell`. `invite_page::signed_in` also adds `Cache-Control: no-store` and `Referrer-Policy: no-referrer` on the redirect carrying `Set-Cookie`.
   - `POST /invite` (email-token path in `invite_page::accept`) now enforces IP-based lockout via `accounts.guesses_locked` and `accounts.guessed_wrong` so bearer invitation tokens cannot be brute-forced without throttling.
   - `account_links::create` now rolls back the newly created account (`accounts.remove_person`) if emitting `Ev::AccountLink(Change::Used)` fails, preventing an orphaned account alongside an unspent invite link.

2. **Transport & local-account checks on TOTP routes and `over_tls` (`crates/magnus/src/api/sign_in.rs`, `crates/magnus/src/passwords.rs`).**
   - `api::sign_in::over_tls` now normalizes `peer.ip().to_canonical()` before checking `is_loopback()`, matching dual-stack socket handling in `devices::is_tunnel` and `api::is_direct_local_plain`.
   - `passwords::{totp_begin, totp_confirm, totp_remove}` now enforce `over_tls` so TOTP secrets and enrollment/removal passwords cannot traverse plain remote HTTP, and `totp_confirm` / `totp_remove` enforce `kept_here` alongside `totp_begin` and `change` so identity-provider-managed accounts cannot mutate local TOTP state.

3. **A2A security hardening (`crates/magnus/src/a2a/card.rs`, `crates/magnus/src/a2a/client.rs`, `crates/magnus/src/a2a/inbound.rs`).**
   - `a2a::card::valid_api_key_header` validates HTTP header token syntax and blocks transport/framing/protocol headers (`Host`, `Content-Length`, `Transfer-Encoding`, `Connection`, `Authorization`, `Cookie`, `A2A-Version`, `Content-Type`, `Accept`, etc.) at both card parsing and `outside_rpc` execution.
   - `a2a::card::scheme` validates `oauth2SecurityScheme` `tokenUrl` values with `checked_url(token_url, allow_http)` at card verification time.
   - `a2a::client::outside_rpc` re-validates `agent.endpoint` with `checked_url(..., self.cfg.web.allow_private_networks)` before attaching stored credentials or client certificates.
   - `a2a::inbound::authenticated` compares key digests in constant time via `ring::hmac::verify`.

4. **Centralized fixed-endpoint HTTP clients (`crates/magnus/src/egress_client.rs`, `ci/egress-check.sh`, and 8 `crates/magnus` callers).**
   - Added `egress_client::configured_connect` alongside `egress_client::configured`, enforcing explicit connect timeouts and `reqwest::redirect::Policy::none()` so bearer tokens and API credentials cannot be replayed across redirects.
   - Migrated `voice.rs`, `ui/images.rs`, `knowledge.rs`, `push_subs/mod.rs` (removing the unconfigured `http_or_default` fallback), `devices.rs`, `payments/link.rs`, `channels/slack/api.rs`, and `channels/telegram/api.rs` onto `egress_client::{configured, configured_connect}` and removed those stale allowlist entries from `ci/egress-check.sh`.
   - Tightened `ci/egress-check.sh`'s pattern to also catch function-pointer references without `(` (such as `OnceLock::get_or_init(reqwest::Client::new)`).

5. **Slack file download URL and OAuth callback hardening (`crates/magnus/src/channels/slack/api.rs`, `crates/magnus/src/channels/slack/install.rs`).**
   - `Web::is_slacks` now rejects URLs containing userinfo (`username`/`password`), compares hosts case-insensitively, and requires `port_or_known_default()` to match `api_url` even over HTTPS.
   - `slack::install::page` adds `X-Frame-Options: DENY` and `Content-Security-Policy: frame-ancestors 'none'`.
