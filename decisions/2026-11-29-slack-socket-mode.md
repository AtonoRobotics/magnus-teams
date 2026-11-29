# Slack Socket Mode: Magnus in Slack without a public address

The owner asked for Socket Mode next to the Events API
(`2026-11-28-slack-channel.md`). The proposal
(`docs/proposals/2026-11-28-learn-from-town-onboarding.md`) put it this way:
on premises, the server opens a websocket to Slack, so no inbound port is
needed, and the company makes its own Slack app from a manifest Magnus
ships.

## The choice

- **One switch.** `[slack_bot] socket_mode = true` brings Slack's events and
  presses over a WebSocket that Magnus opens (`channels/slack/socket.rs`).
  Then the public paths (`/slack/events`, `/slack/interactivity`) answer
  404. There is one way in at a time, so a post nobody expects is never
  taken.
- **The app-level token** (`xapp-…`, scope `connections:write`) sits in the
  vault as `slack_app_token`. It asks Slack for an address
  (`apps.connections.open`). Only that token opens the connection, so
  nothing on it is signed and the signing secret is not needed. The address
  must be `wss://`.
- **The same handling.** Every envelope is acknowledged by its id the moment
  it arrives, then handed to `inbound` as the Events API's posts are. An
  event Slack sends again runs once, by its `event_id`, as over HTTP.
  Binding, DMs, mentions, the shortcut and buttons are unchanged.
- **Staying connected.**
  - Slack's `disconnect` opens a new connection at once.
  - Magnus pings every 30 s, and a connection silent for 90 s is taken as
    gone.
  - After a failure, the wait doubles from 1 s up to 60 s.
  - These are named constants in `socket.rs`.
- **Adding a workspace without a public address.** Add to Slack's OAuth
  sends the browser back to the server, which a server with no public
  address cannot take. So in Socket Mode the admin installs the app from
  Slack's own settings and pastes its Bot User OAuth Token in Admin
  (`POST /v1/slack/workspaces`). Slack says which workspace and bot it is
  for (`auth.test`, then `bots.info` for the app id). The token goes into
  the vault like an OAuth install. The route is an admin change: stepped up
  and audited, and its body is never recorded. An `xapp-` token or a token
  Slack refuses is turned down without being said back.
- **The manifest.** Admin → Connectors → Magnus in Slack → Copy the app
  manifest (`GET /v1/slack/manifest`). It is built from the constants the
  code answers to (`BOT_SCOPES`, `BOT_EVENTS`, `SHORTCUT_CALLBACK`) with
  Socket Mode on, so the app and the code cannot drift apart.
- **Library.** `tokio-tungstenite` 0.29 was already in the build through
  axum's `ws`. It is used here with rustls, ring and the webpki roots, as
  the egress proxy's client is. No new TLS stack.

## Owner steps (a company on Socket Mode)

1. In Magnus, Admin → Connectors → Magnus in Slack → **Copy the app
   manifest**. At api.slack.com/apps, choose Create New App → From a
   manifest, pick the workspace, and paste it.
2. In that app, under **Basic Information → App-Level Tokens**, generate a
   token with the scope `connections:write`. Put it in the vault: as the
   owner, `PUT /v1/secrets/slack_app_token` with `{"value": "xapp-…"}`.
3. Add to the server's config and restart:
   ```toml
   [slack_bot]
   enabled = true
   socket_mode = true
   ```
4. In the app, under **Install App**, install it to the workspace. Copy the
   **Bot User OAuth Token** (`xoxb-…`), and paste it in Admin → Magnus in
   Slack → Add workspace.

No public address, signing secret, redirect URL or request URLs are needed.
