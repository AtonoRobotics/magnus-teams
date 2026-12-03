# Found tools never change the tool list

2026-12-02. The owner asked to re-measure production after test.536, which
started every run with the 40 tools its person's runs found most in the
week before.

It did not help. In the 9 hours after it, tool-list changes were still 41%
of all uncached input (54 of 270 calls, about 32k uncached tokens each),
every one right after a `find_tools`. The owner's runs had found 311
different tools in that week; of the 1,703 names the new finds returned,
1,641 were outside the 40. Raising the cap would put hundreds of definitions
in every call. The cache is the problem, not which tools come first: any
change to the tool list, which comes first in the prompt, makes the
provider read the whole prompt again.

## The choice

- **A run's tool list never changes for what it finds.** Past `LOAD_ALL`
  app tools, and for the browser's and computer's tools, a run is offered
  `find_tools` and `use_tool`. `find_tools` answers with each tool's full
  definition (description and input schema), which the transcript keeps
  after the cached prefix; at most eight app tools and 14 KB, so the answer
  is read whole. The model calls a found tool with
  `use_tool {name, input}`.
- **A `use_tool` call is the named tool's call** (`tools::called`). The
  model's reply keeps `use_tool` as it said it, so the replayed prompt stays
  byte for byte the same. Everything that reads what was called, the
  boundary first, reads the named tool and its input, so admission, approval,
  records and the timeline judge and show it as any other call. A
  `use_tool` call that names no tool is told what it takes.
- **A browser or computer group comes with a find only when one of its
  tools matches as well as the best app tool.** Before, any shared word
  ("search", "type") brought a whole group.
- Starting runs with recently found tools is removed: with the list fixed it
  only made the list differ between runs. A sub-agent still starts with the
  tools its parent named, as definitions.

The cost of a find is now the definitions it returns, read once, instead of
a whole prompt read again.
