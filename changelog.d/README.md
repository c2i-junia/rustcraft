# Changelog fragments

One file per change that players or operators can see. A branch adds its file here and touches
nothing else: two branches never edit the same line.

```
changelog.d/2026-12-09-bedwars-ender-chest.md
```

```markdown
---
kind: feature        # feature | fix | balance | mods | perf
area: bedwars
protocol: true       # optional: the change also changes the network protocol
---
Each base has a team chest and an ender chest beside the spawn. Both start empty each round.
```

- **Name**: `<date>-<a-few-words>.md`, lower case letters, digits and `-`. The date is the day
  the change was written; within an area the newest file comes first.
- **kind**: `feature` (something new), `fix` (something that was wrong), `balance` (numbers
  retuned), `mods` (the mod API and what mod authors must do), `perf` (faster, lighter).
- **area**: the part of the game, one word or a few joined by `-`. Reuse one that exists when it
  fits: a mode or a pack (`bedwars`, `skyblock`, `abyss`, `skyway`, `official-network`), or
  `ui`, `graphics`, `audio`, `movement`, `combat`, `mobs`, `world`, `content`, `network`,
  `server`, `hub`, `admin`, `mods`, `bots`, `game`.
- **protocol**: `true` when the change adds a file to `crates/protocol/changes/`; the version's
  page then says that older games cannot join.
- **Text**: Markdown, written for the players, in English, in the present tense: what they can
  do now or what no longer goes wrong, not how the code changed. Write commands, keys and file
  names in backticks (a bare `<name>` would be read as HTML).

`just xtask changelog` (or `cargo xtask changelog`) checks every fragment and prints what the next
version's page would say.

At a release, `cargo xtask release <version>` assembles the fragments into
`docs/releases/<version>.md`, grouped by kind then area, regenerates `CHANGELOG.md`, sets the
version of the crates and removes the fragments it used. It creates no commit, no tag and no pull
request. `CHANGELOG.md` and the pages of `docs/releases/` are generated or archived: a change is
never announced by editing them.
