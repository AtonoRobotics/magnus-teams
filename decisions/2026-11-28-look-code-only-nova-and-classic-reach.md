# The look code keeps only what Nova and Classic reach

Nova is the default look and Classic the other one
(2026-11-27-theme-consolidation-nova-and-classic). The code still carried
what the retired looks needed, and under "Replaced means removed"
(2026-11-28-replaced-means-removed) it goes.

## Choice

- **No ambient wash.** aurora.js drew a wash every frame into a canvas that
  nova.css hid. The drawing, the canvas and the hiding rule are gone. The
  motion background (Particles, Ribbons, Constellation or Off) stays, and
  the frame clock runs for it only while one is drawn. The Off hint says
  that nothing moves.
- **No Obsidian Aurora.** Its palette and every branch on its name are
  removed. Theme.apply writes the resolved style, so those branches never ran.
- **AuroraCore is assumed.** index.html loads aurora-core.js before every
  module of the stage look, so the `typeof AuroraCore` guards and the code
  behind them go: the modules' own animation loops, the avatar's own state
  reader and the stage's own MutationObserver.
- **Old look names are read in one place.** Theme.scope moves every record
  older than look 2 to Nova, and since look 3 nothing stores a retired
  style. So only a look-2 record can hold one, and only the six names that
  were looks at look 2 (obsidian, obsidian-2, prism, studio to Classic;
  aurora, obsidian-aurora to Nova). The table sits inside that migration.
  Anywhere else, a name that is not a look gets the default look.
- **Flags only Nova reads go.** `pageCloseButton` was read by nothing.
  `docksSidebar` held exactly when the look is the stage. `signedByline`,
  `companionFooterInStage` and `railActiveOnlyBadge` were read only where
  the stage look is already on. The rail's badge counts running tasks.
- **Markup no look shows goes:** the hidden starter chips in the hello hero,
  and the hidden file-type tag inside an inline filename.

Classic, the hello-hero parts that Classic still shows, and the aurora file
names are left until the owner decides on them.
