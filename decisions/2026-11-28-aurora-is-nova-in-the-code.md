# "Aurora" is "Nova" in the code

Nova replaced the Aurora look (theme.js reads a stored "aurora" as nova),
but the code Nova runs on kept the old name: `aurora-*.js`, `Aurora*`
objects, `aurora-*` classes and custom properties, and the tests and
progress notes that name them. Under "replaced means removed" they say nova.

## Choice

- Every file, object, class, custom property, keyframe and word is renamed
  aurora to nova: `nova-stage.js`, `NovaStage`, `.nova-reason`,
  `--nova-glass`, `desktop/tests/nova-*.mjs`, `tests/scratch/tests/nova_phone.rs`.
  No name collided with one Nova already had.
- The browser tests that still built their pages from the Aurora sheets
  deleted in 516aa1ec (`aurora.css`, `aurora-widgets.css`, `aurora-stage.css`)
  now load the Nova sheets of the same names and draw `data-style="nova"`.
- What keeps the word, each a reader of stored data or a citation:
  - theme.js's map from a stored look to today's (`aurora`, `obsidian-aurora`)
    and its test;
  - the avatar presets a profile names: their ids are now `indigo`,
    `emerald` and so on, and a stored `aurora-` id is read without it
    (nothing writes a preset now);
  - the names of decision files cited in comments.
- The two checks that `aurora-pages.js` stays deleted are removed: renamed
  they named a live file, and the ratchet holds the word down.
