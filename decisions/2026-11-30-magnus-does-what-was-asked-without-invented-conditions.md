# Magnus does what was asked without invented conditions, and a sub-agent gets the tools its parent named

**Choice.**
- The opening paragraph that chat and tasks share now says: Magnus does what it is asked the way the person would do it themselves, adding no conditions, checks or exceptions they did not ask for; when one way is refused, it takes the next way to the same result, and says what stopped it only when none is left. A task's instructions add that a connected app's tool it does not see yet is found with `find_tools` before it says it cannot.
- A sub-agent limited to app tools its parent named is offered those tools from its first step (`Kernel::found_tools` counts them as found). Before, past `LOAD_ALL` app tools a run was offered only what its own `find_tools` calls found, and a limited sub-agent was never given `find_tools`, so it was offered none of the tools it was started for.

**Reason.** On 2026-11-30 the owner asked Magnus to "delete and unsubscribe from marketing emails" in Outlook, then "Every email has an unsubscribe link", then wrote "You are really incompetent all of a sudden." The record shows:
- The chat turned the request into "unsubscribe from *verified* sales-only lists", and the tasks then skipped vendors because a link's "tracking destination" could not be "independently verified" or a policy did not say a link affected "only Shop promotions". No one asked for either check.
- A sub-agent started with `microsoft-outlook__search_messages`, `get_message` and `list_messages` answered "this run has no Outlook search or message-read tool available" and failed at its first step: it had been offered none of them.

The gate and connector gaps found in the same conversations (unsubscribe links refused, Outlook unable to move mail, named recipients staged) are recorded in their own decisions of this date.
