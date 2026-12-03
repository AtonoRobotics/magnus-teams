# Canva connects from the desktop app

## Choice
A catalog manifest can say `loopback_only = true`: its provider sends a sign-in back only to a loopback address. Such an app takes no named return address on the web (`connectors::web::takes_a_named_return`), so its card says `web_sign_in: false`, a browser is told to connect it from the Magnus desktop app, and the server refuses a browser's return address before asking the provider. Canva is the first.

## Reason
Connecting Canva from a browser showed Canva's "Invalid redirect URI." page. Canva's `/register` accepts any redirect, but its `/authorize` sends a sign-in back only to loopback (`127.0.0.1`, `localhost`, any port) and to hosts on its own list (`claude.ai` passes). `https://teams.pyrallon.ai/connected` is refused as a registered client, and so is `/v1/connections/callback` as a client ID metadata document (checked on 2026-12-02). The desktop app's loopback sign-in works. Until Canva lists this server, the desktop app is the only way in, and the person should hear that from Magnus rather than from Canva's error page.
