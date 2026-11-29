# 2026-11-29 — A shared project's apps are set in the app

## Choice
Project Settings has an Apps card again (`desktop/ui/shared-apps.js`,
between the people and the Danger Zone):

- an admin of the project picks who each app on the server is open to
  there: not here, everyone but guests, or admins only. They connect the
  project's own sign-in to an app that signs in, and disconnect it, asked
  first;
- everyone else sees the apps open to them and whether the project is
  connected to each, and changes nothing;
- nothing is drawn when no app is open and the viewer is not an admin.

It calls the routes that were already there:
`POST /v1/workspaces/{ws}/connectors` and the `connectors/{name}/sign-in`,
`sign-in/complete` and `connection` routes. In a browser the sign-in comes
back through `connect-web.js`, as a person's own does. That page now says
"connected for the shared project", not "for the workspace".

## Why
The spec says "An admin grants a team connector, such as a shared mailbox
or CRM, to the workspace with rules per role", and
`2026-11-28-projects-without-hoops` (4) made it work for people: someone
who asks their own Magnus in a shared chat, with no sign-in of their own to
an app, acts through the project's. But the app's card for it went with the
team agent on 2026-11-23 (18f7bb7b), so the server half could be reached
only through the API. `server.js` still listed `grantApp`, `appSignIn` and
`appDisconnect`, and nothing called them.

The roles and the admin check are the server's (`Member<at::Admin>`). This
changes no one's access: it only lets an admin do in the app what the API
already let them do. Whether the admin role stays, and under what name, is
still the owner's question.

## Check
`desktop/tests/shared-apps-check.mjs`. It fails without the card: it draws
the card for an admin and for a member, places it, and drives the grant,
connect and disconnect calls.
