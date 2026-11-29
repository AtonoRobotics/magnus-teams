# When the welcome opens, and discovery

The coordinator, 2026-11-28, on `2026-11-28-learn-about-you.md`: the welcome
opened at the first sign-in, possibly before the person had connected
their mail in the onboarding, so it read nothing and said it was reading.

Choice:

- **The welcome opens once ever, at the first of:**
  - (a) a sign-in at the cold start while a mail or calendar app is
    connected;
  - (b) the first connection of a mail or calendar app at the cold start.
    That connection opens the welcome in place of leaving its ideas in
    Explore. Any later first connection, of a mail app or another, keeps
    leaving its ideas in Explore;
  - (c) `POST /v1/onboarding/start`, which the onboarding's Finish setup
    calls. It opens the welcome if it is not open yet, even with nothing
    connected, and answers at once as `GET /v1/onboarding` does. The thread
    may come later, through the `onboarding` domain of the event stream.

  A sign-in at the cold start with nothing connected opens nothing.
- **Mail and calendar apps** are the catalog's `google-gmail`,
  `microsoft-outlook`, `google-calendar` and `microsoft-calendar`, the names
  their connections carry (the brief said gmail and outlook).
- **The cold start, for (a) and (b),** is the person having nothing here
  yet: no conversation, task or branch of theirs, with Magnus's own
  background work (an app's opener, a review) not counting. Without it,
  everyone already using Magnus who has Gmail connected would be welcomed
  at their next sign-in after the release, and anyone connecting Gmail for
  the first time would get a new main thread beside their own. Finish
  setup (c) is the person asking, so it needs no cold start.
- **Discovery follows the welcome once a mail or calendar app is
  connected**: when the welcome turn ends with one connected, or, if it
  ended with none, at the first connection of one (a sign-in also starts a
  discovery that is due). Superseded by
  2026-11-29-onboarding-gathers-context: discovery starts at the first
  connection of any app it can read, without waiting for the welcome, and
  an app connected in the first week gets a reading of its own.
- **What the welcome says depends on that.** With a mail or calendar app
  connected it ends with "I'm still reading your mail. I'll tell you when
  your page is ready.", which the server adds if the model leaves it out.
  With none, Magnus says that once they connect them it will read them,
  and the server adds nothing. `welcome_opened` records which (`reads`).
- **`discovery` in `GET /v1/onboarding`** keeps its three values: `running`
  while there is a welcome and something to read and discovery has not
  ended, `done` once it has, and `none` while there is no welcome or
  nothing to read yet.
- **The welcome thread is "Main thread"**, in the conversation list, its
  opening entry and the trash. A conversation an opener opened before
  2026-11-21 keeps "What I could take over".
