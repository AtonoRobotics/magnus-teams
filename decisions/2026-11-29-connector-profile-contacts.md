# Gmail and Outlook read the person's profile, contacts and directory

Onboarding discovery reads the person's connected apps and proposes what
Magnus should know about them: their role, how they work, their priorities
and their company. It read only mail and calendar. The owner, 2026-11-29:
"use the Google profile and contacts too … It should be used with MSN if
possible and other connectors."

## The choice

The brokered Gmail and Outlook servers each get three read tools, named as
the discovery side was told:

| Connector | Tool | Input | What it reads |
| --- | --- | --- | --- |
| Gmail | `get_profile` | none | People `people/me` (names, photos, organizations, phoneNumbers, locales, emailAddresses) and Gmail `settings.sendAs.list` (the primary address, its display name and signature, as plain text); Gmail's `settings.getLanguage` when the profile names no locale |
| Gmail | `list_contacts` | `query`, `max` (default 100, at most `CONTACTS_MAX` 500) | `people/me/connections`, then `otherContacts`, paged; with a query `people:searchContacts` and `otherContacts:search`, each after the empty warm-up search Google asks for |
| Gmail | `list_directory` | `query`, `max` (default 100, at most `DIRECTORY_MAX` 500) | `people:listDirectoryPeople` (or `searchDirectoryPeople`), source `DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE` |
| Outlook | `get_profile` | none | Graph `/me`, `/me/manager`, `/me/directReports`, `/me/mailboxSettings` |
| Outlook | `list_people` | `query` (`$search`), `max` (default 25, at most `PEOPLE_MAX` 100) | Graph `/me/people`, as Graph ranks them |
| Outlook | `list_contacts` | `query`, `max` (default 100, at most `CONTACTS_MAX` 500) | Graph `/me/contacts` |

All six are class `read`. The connectors keep `label = "private+untrusted"`:
what comes back is other people's details, which they or their
organisation wrote. Read tools have no `[reach]`, so nothing else in the
manifests changes. Gmail's `hosts` adds `people.googleapis.com`, since the
egress proxy admits only the hosts a manifest names.

- **A personal Google account's directory is an empty list with a note.**
  Google refuses `listDirectoryPeople` to an account outside Google
  Workspace as `400 FAILED_PRECONDITION` ("Must be a G Suite domain user").
  The tool answers `{"people": [], "note": "This is a personal Google
  account, so it has no company directory."}`.
- **Outlook's manager.** Graph answers 404 when the person has no manager
  (List manager: "If the user isn't assigned a manager, this method returns
  a 404 Not Found error code"). Then `manager` is null. When Graph refuses
  the manager or the direct reports for another reason (a personal
  Microsoft account has neither), the profile still answers and `notes`
  says what Graph would not give. Only `/me` and `/me/mailboxSettings`
  failing fail the tool.
- **Outlook's contact query is matched in the server.** Graph's `List
  contacts` takes `$filter` on an exact address only and no `$search`, so
  with a query the tool reads up to `CONTACTS_SCANNED_MAX` (1000) contacts a
  page at a time and keeps those whose name, address or company holds it.

## Scopes, and why each

Each method's authorization scopes were read in its reference (Google's
REST reference and discovery documents, Microsoft Graph's API pages and
permissions reference), 2026-11-29.

Google (`catalog/google-gmail.toml`):

- `gmail.modify`, kept: it is among `settings.sendAs.list`'s and
  `settings.getLanguage`'s scopes, so the signature and language need
  nothing more.
- `userinfo.profile`: `people.get` on `people/me` for names and photos.
- `user.organization.read` ("See your education, work history and org
  info"): the profile's organizations, its job title and department.
  `userinfo.profile` alone does not cover them.
- `user.phonenumbers.read` ("See and download your personal phone
  numbers"): the profile's phone numbers.
- `contacts.readonly`: `people.connections.list` and
  `people.searchContacts` (their least scope; `contacts` also writes).
- `contacts.other.readonly`: `otherContacts.list` and
  `otherContacts.search` (their only scope).
- `directory.readonly`: `people.listDirectoryPeople` and
  `people.searchDirectoryPeople` (their only scope).

No scope is asked for locales or email addresses: the address is the
primary send-as address (`gmail.modify`), and the language falls back to
Gmail's own setting. `userinfo.email` and `user.emails.read` are not asked.

Microsoft (`catalog/microsoft-outlook.toml`):

- `User.Read`: `GET /me`, least privileged. Graph's note on it: it "allows
  the app to read the profile, and discover relationships such as the group
  membership, reports, and manager of the signed-in user only".
- `User.ReadBasic.All`: `List directReports` lists "User.Read and
  User.ReadBasic.All" as least privileged. Without it a report or manager
  comes back as an id only ("Limited information returned for
  inaccessible member objects"). Its delegated form needs no admin consent.
- `MailboxSettings.Read`: `Get mailboxSettings`.
- `People.Read`: `List people`. Personal accounts are supported.
- `Contacts.Read`: `List contacts`.
- **Not `User.Read.All`.** `List manager` names `User.Read.All` as its least
  privileged permission, and that one needs an admin's consent in every
  work tenant. Asking for it would stop people in most organisations from
  connecting Outlook at all until an admin approves. Magnus asks
  `User.Read` and `User.ReadBasic.All` and reads `/me/manager` with them,
  as the `User.Read` note says it may. If a tenant still refuses, the
  profile notes it and has no manager. Choosing an admin-consent scope
  would be a trade against people being able to connect that no rule
  settles, so the safer reading wins.

## A sign-in from before these scopes

A connection made before this change holds a token without the new
scopes. Google and Graph then refuse with 403. The server already has the
mechanism for this: a brokered tool's `needs_scope` outcome names the
scopes it wants (`brokered/kit`, `Failure::NeedsScope`). The kernel keeps
those of them the catalog entry asks for on the stored sign-in
(`want_scopes`). The connector's card then says `more_access` ("Needs more
access", "Approve more access" in Apps), and the next sign-in asks for
them along with the catalog's scopes. The new tools use that mechanism.
Every refusal for want of access becomes `NeedsScope` with one plain
sentence, "Reconnect Gmail in Apps to let Magnus read your profile and
contacts." (or Outlook), and the tool's own scopes, never the provider's
403. The sentence says Apps, not Settings, because that is where a person's
connectors are in the app. The tests check that each scope a tool asks for
is in its catalog entry, so the kernel keeps it and does not drop it.

## Owner steps

1. **Google Cloud** (the project of Alpha Vector's Google clients,
   `catalog/registrations.toml`):
   - Enable the **People API** in the project's API library. Until then the
     tools say "The Google People API is not turned on for this Google
     Cloud project".
   - Add the new scopes to the **OAuth consent screen** (Data access):
     `userinfo.profile`, `user.organization.read`, `user.phonenumbers.read`,
     `contacts.readonly`, `contacts.other.readonly`, `directory.readonly`.
     The contacts, directory, organization and phone-number scopes are
     **sensitive**, and a published app that asks for them needs Google's
     verification. Until it is verified, people see the unverified-app
     screen, and a Testing app works only for its test users.
2. **Microsoft Entra** (the app registration `60d920e7-…`): under API
   permissions, add the delegated Microsoft Graph permissions `User.Read`
   (usually there already), `User.ReadBasic.All`, `MailboxSettings.Read`,
   `People.Read` and `Contacts.Read`. **None needs admin consent**
   (permissions reference: AdminConsentRequired "No" for each delegated
   one). A tenant whose policy blocks user consent to any app still needs
   its admin to approve Magnus, as it does today. `User.Read.All`, which
   would give the manager in every tenant, is deliberately not added.
3. **Existing users reconnect once.** Their first use of a new tool shows
   Gmail or Outlook as needing more access in Apps. Approving it signs them
   in again with the new scopes.

## Not verified here

The tools are tested against stand-ins built from the reference pages, not
against live accounts. The exact refusal Google gives a personal account
for the directory comes from a public report, not Google's documentation.
Whether `/me/manager` is given with `User.Read` and `User.ReadBasic.All`
in every tenant is not verified either. The contract tests
(`tests/scratch/tests/gmail_contract.rs`) do not cover the new tools yet.
They need the owner's test accounts reconnected with the new scopes.
