# What an app makes shows in the chat

## Choice
A connector can say, per tool, what the server finishes after the model's action (`[after.<tool>]`, `app_jobs`):

- `follow`: the action started a job. The server asks the app's own read tool how it is going, as often as each answer says (2 to 30 seconds), for up to 180 seconds, and the action's answer is the finished one.
- `show`: the answer names something the app made. The server reads its pictures with another read tool of the app and puts them in the person's chat as images. The answer says, as a fact, what was shown or why it was not. A run in a project's channel shows nothing, since what the person's own app made is theirs.

Both reads go through the boundary as the server's own (`Issuer::ReadBack`): reads only, never waiting for approval. Canva's `create-design` is followed through `get-create-design-async-job` and shown through `get-design-pages`. The same show follows `get-create-design-async-job` and `create-design-from-candidate`.

A connector's view is offered to the model only when its frame can draw it: written whole in its page, since the frame's policy runs no script or stylesheet loaded from elsewhere.

Canva's catalog entry now lists exactly the 46 tools Canva documents (https://www.canva.dev/docs/apps/mcp/tools/). Sixteen of its names were not Canva's, and eleven of Canva's were missing, `get-create-design-async-job` among them.

## Reason
On 2026-12-03 Magnus made a Canva design, said its preview would appear, and nothing did. The person had to ask, and was then sent to Canva for it. The tools were at fault, not the model:

- `create-design` answers with a job. Its description says the widget polls the job when it is shown, and otherwise the client polls. Magnus told the model the tool had a view, so it showed the view and did not poll.
- The view is Canva's web app, loaded from static.canva.com, which the frame's policy does not run, so it drew nothing.
- The job's tool was not in the catalog, so no one could have polled it.

The fix is in what the tools do and what the server says, not in telling the model what to do. The server finishes the job the action started and puts what was made where the person asked for it. It no longer offers a view that cannot be drawn.
