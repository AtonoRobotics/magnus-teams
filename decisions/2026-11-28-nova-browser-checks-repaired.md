# 2026-11-28 — Nova's browser checks repaired against what Nova is now

## Choice
The Nova browser checks (`desktop/tests/nova-*.mjs`, run by
`tests/scratch/tests/appearance.rs` and `nova_phone.rs`) failed in 11 of 12
cases. They are repaired, and the faults they found are fixed.

**One kit for the pages they draw.** `desktop/tests/nova-kit.mjs` reads the
app's own `index.html`. A check gets every sheet the app loads, in its order,
and the scripts it names, in the app's order. It also gets what those scripts
draw with (`nova-boxes.js` and `nova-stage-view.js` for `nova-stage.js`) and
NovaCore. The checks had each listed sheets and scripts by hand, so every
merge or split since 11-27 broke them. They also stubbed `Theme`; they now
run the real `theme.js` set to Nova.

**Faults in the app, fixed:**
- *The panel slides again.* The four-column shell and its column transition
  lived in `aurora.css` and stopped applying when Nova took over. They are now
  in `nova-shell.css`. The split panel keeps its width while its column grows
  (`nova.css`).
- *A decision's answers sit at its foot* on the canvas (`nova-stage.css`).
- *A bento that empties folds instead of snapping shut.* Its `max-height: 0`
  clamped the fold, so the room closed before the leaving box had faded. The
  fold now moves `max-height` with `height`.
- *What a toast would say is said above the composer again.* `tell` looked for
  a line that was already showing, but since 11-26 the at-rest line is hidden
  until it has something to say. So every toast stayed a pop-up. A line now
  counts as shown if it shows once it is saying it.
- *The computer's card keeps what is in it off its edge again.* The
  card's 12px padding lived in `aurora.css`. In Nova its pill, buttons and
  screen touched the frame. It is now a matte Nova card (`nova.css`).
- The `nova-executing` mark is removed. Nothing styled it.

**Checks brought to later decisions** (the behaviour was replaced on purpose):
- panels open only on demand, with no dock (11-24 autonomous stage);
- one canvas with no frame, and matte surfaces with no blur (11-26 chat and
  panel, Nova spec);
- the bento has a side column at 820px and wider, and a bottom strip
  (11-24 side-and-bottom, 11-28 stage column);
- the computer chip is in the head's ••• menu (11-26 one top bar). New Chat
  in a wide window has no head under the top bar, so the sideways and
  desktop checks look at the person's conversation;
- the hero avatar is 84px;
- the box title is plain text, and "Full details →" opens it;
- the orb's colour is measured over the whole orb, not at its near-white core.

## Reason
A check that keeps failing stops being read. These were the only browser
proof of Nova's motion, stage and alerts, and they had hidden real
faults (five, with the computer card) behind failures that were only stale wording.
