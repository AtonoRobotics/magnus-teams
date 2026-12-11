# A connector's view draws under its own policy, and reads its own app

## Choice
A connector's view (MCP Apps) is drawn in the chat as Claude draws one: in
a sandboxed frame, under a content security policy made for that view, and
it can call its own app's tools through the chat. Canva's view, its web app
from static.canva.com, now draws in the chat. This overrides the part of
`2026-12-02-what-an-app-makes-shows-in-chat.md` that left out any view
loading from elsewhere. The pictures put in the chat after an action stay
as they are.

- **What it may load.** A view names, in its resource's `_meta.ui.csp`, the
  addresses it loads from (`resourceDomains`), connects to
  (`connectDomains`) and frames (`frameDomains`). Its frame allows each
  only if the connector's catalog manifest lists it, or a `*.domain` above
  it, in `[view]` (`ui::view_policy`). The app's word widens nothing the
  release did not review. A connector outside the catalog, or one with no
  `[view]`, loads nothing from elsewhere, as before. What a view asks for and
  is refused is logged. Canva's `[view]` allows `https://*.canva.com` for
  resources and connections, and no frames.
- **The policy.** It is computed by the server and kept with the view.
  It allows scripts and styles written in the page, and from the allowed
  addresses only. There is no `eval`, `object`, `base` or form target, and
  `connect-src` and `frame-src` are `'none'` unless allowed. A keyword or
  directive in what the app sends cannot reach it: only hosts that parse as
  hosts are written. A browser gets the page from
  `POST /v1/ui/apps/{id}/frame`, served once under that policy and
  `sandbox allow-scripts`. The desktop app serves the same page and policy
  itself. The client never chooses the policy.
- **Its origin.** The frame is sandboxed without `allow-same-origin`. Its
  origin is opaque: it reaches no cookie, storage or page of Magnus, and
  never sees the app's credential, which stays on the server. The chat
  answers only messages from that frame's own window. If the frame
  navigates away from its page, the chat closes it, since what it sends
  would reach that other page.
- **What it may call.** `tools/call` from a view for a tool of the view's
  own app whose class is `read` goes through the boundary as the server's
  own read (`Issuer::ReadBack`): every check a read has, as the person
  whose view it is. The answer goes back to the view. It is recorded with
  the view's run as a check, never given to the model, and it taints
  nothing. Because the person uses a view after its run has ended, such a
  read goes then too, unless the task was cancelled (`boundary::call`,
  `is_view_read`), as a staged send's read-back does. A view reads at most
  60 times a minute. Anything else a view asks, a write or another app's
  tool, starts a new untrusted request as before: never an approval.
- **The rest of the host.** Magnus answers `ui/initialize` with its
  context (theme, inline display, locale, platform) and tells the view when
  the theme changes. It sizes the frame from `ui/notifications/size-changed`,
  within the inline limit. It opens `ui/open-link` only for an https
  address, outside Magnus as any link is. It answers `ui/message`,
  `ui/update-model-context`, display modes and `resources/read` with "Not
  available here."

## Reason
The person asked for Canva to show in the Magnus chat as it does in Claude.
Claude draws an MCP Apps view in a sandbox on an origin of its own, under a
policy built from the view's declared domains, and proxies the view's tool
calls through the host. The same shape, held by Magnus's own rules: the
release reviews which outside addresses a view may use, a view reads the
person's app only through the boundary, and it changes nothing without a
request the person makes.

Claude's sandbox is a real origin of its own (a separate domain), so a view
there keeps storage. Magnus's is opaque, which needs no new host or
certificate but gives a view no storage of its own. If Canva's view needs
storage, a separate frame domain is the next step. That needs a host and a
certificate on the production server, so it is the owner's to set up.

What Canva's view asks for in `_meta.ui.csp` could not be read from here.
The first time it is shown, the server log names any address it asks for
outside canva.com: add it to `catalog/canva.toml`'s `[view]` only if it is
Canva's.
