# A routine catalogue, iMessage and Telegram come first from Town

The owner, 2026-11-28, after reading the Town comparison: "routine
catalog, Imessage, and Telegram are the features that are most relevant to
magnus."

The first draft of `docs/proposals/2026-11-28-learn-from-town-onboarding.md`
said to skip all three for 5–50 person back offices. That was wrong for
Magnus, and the proposal now puts them first.

Choice:

- **Routine catalogue.** A data file for each routine in
  `catalog/routines/`. The server validates them at startup and serves
  them as one wire type defined in Rust. The app filters them to the
  connected systems and ranks them by evidence. Installing one copies its
  instructions into a routine the person or company owns. The catalogue
  replaces the `PLAYBOOKS` list in `desktop/ui/discover.js` and the
  discovery wizard's matching, which are removed in the same change.
- **Telegram.** A bot channel to a person's own Magnus, and in linked
  groups to the company's. Each Telegram account is bound to one person
  through a one-time `/start` link. Approvals use inline buttons. Cloud
  servers take a webhook and servers on premises long-poll.
- **iMessage.** A local program on the desktop bridge (`bridge.rs`) in a
  macOS build of the app. It reads `chat.db` live, sends through Messages
  with approval, and looks people up in Contacts. A message the person
  sends to themselves wakes their Magnus.

Reason: the owner judges these three to be Magnus's real gaps. The routine
catalogue lets people find work to hand over without waiting for
evidence. Telegram and iMessage are where small-company owners already
talk to suppliers, drivers and staff.

Still open:
- the Apple Developer account a signed Mac build needs, which is the
  owner's step;
- whether to use a hosted iMessage number, which puts a third party in the
  message path. The recommendation is no.
