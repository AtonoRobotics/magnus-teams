# The picture model is the server's choice

**Choice.** A person's model rule (Admin → Models: which models they may
use) no longer covers the model that makes pictures. `[images]` names that
model whether an adapter or the images endpoint makes it, so it is the
server's choice, like the models the server uses for its own checks.

The person's spend limit still prices and bounds every picture, and an
admin can still turn the provider off.

**Reason.**
- On 2026-11-16 the owner limited Jillian and Amber to the chat model
  `codex/gpt-6.1-terra`. Pictures moved to the codex adapter
  (`gpt-image-2`) later, and the same rule then refused every picture for
  them: "You may not use codex/gpt-image-2".
- On 2026-11-30 Jillian asked twice for a logo and got none.
- The picture model is not on the chat-model list a person can pick from,
  so the rule could never have been meant to cover it. It was already
  exempt when the images endpoint made pictures.
