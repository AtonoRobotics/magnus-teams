# What the person asked for in chat is done, not asked about again

Owner, 2026-12-10: "Magnus is back to asking to do things that are reversible and basic after I request them in chat."

The record of that day shows two such asks, both in chats that had read outside content and the owner's private data:

- "Create a shared word document with Jillian." Magnus made the document and answered "Confirm the share card to share this conversation with her." `share_chat` only ever put up a card (2026-12-06-share-a-chat-from-chat.md).
- "Create new power point." The deck's cover picture was put to the owner as an approval, "Magnus wants to image generate in Images", by the Rule of Two: a tainted run sending to a new destination.

## Choice

- **A share the person asked for is made.** When the person's own words in the conversation name everyone `share_chat` is given (a whole word, ignoring case), the chat is shared with them when the turn ends, exactly as the review's Share does with its defaults (`chat_share::share_as`): its documents go with it, answers that used private data go too (2026-12-06-private-data-never-stops-a-share.md), and an app a reader's company bars still refuses it. It waits for the turn's end because a chat is shared only once Magnus has answered in it. A name the person did not write, which can come from something Magnus read, still gets the card and nothing is shared until the person confirms. The card shows "shared" once it is.
- **A picture made where the model already is reaches no one new.** When `[images]` names the adapter the run's own model calls go to, `image_generate` and `image_edit` carry nothing out: the provider already has the whole conversation. The Rule of Two does not hold them; Auto Review still judges them as any action. A picture made by a separate images endpoint is still a send.

## Why

Both are reversible, both were what the person asked for, and in both the ask protected nothing: the share went to the person they named, and the picture's prompt went to the provider that wrote it. Asking again made the request look ignored.
