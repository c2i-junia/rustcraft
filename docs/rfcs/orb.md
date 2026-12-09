# The Orb ("L'Orbe")

**Status:** lots 1 to 4 built on `feat/orb` (worktree `../orb`), 2026-12-09; not merged. As built: below.

A team game of the official network made to show every spell of the wizards
(`docs/rfcs/` has none for the spells; see `data/codex/guides/spells.en.md` and
`shared/src/players/spells/`). Two teams, Braise and Givre, each wizard with a staff and every
glyph, push an orb of ether into the other team's goal. Nothing touches the orb but spells and
bodies: every spell has a job on the pitch.

## The brainstorm

The owner asked (2026-12-09, asleep, everything delegated): a multiplayer mini-game that uses and
shows all the spells in the most fun way; brainstorm, take the best, plan, implement on a new
worktree. The ideas weighed:

| Idea | For | Against |
|---|---|---|
| **The Orb**: spell football, two teams, one orb | Every spell has its own job (shot, keeper, catch, lob, dash, heal); a goal anyone reads at once; team play from 1 v 1; spectacular and new | A ball the engine does not have: a mob with its own physics |
| Mage royale: last wizard standing, tablets on altars | Easy; uses the tablets | Only the damage spells matter; The Cage already is a fight |
| Domination of rune circles by rituals | Uses the rituals | Four rituals, two of them the sky's: thin, slow |
| Spell race (Blink, Lift, Wall bridges, Frost on water) | Shows the moving spells | Fire, Storm, Bloom have no part; The Skyway is a race |
| Siege of a crystal, bulwarks and meteors | Destruction is fun | Long, needs many players, The Hearths is a siege |
| Wave defence against mobs | Spells are tuned against mobs | The Descent is co-op; PvE shows little to a friend |
| Spell tag, hot potato | Short | One or two spells matter |

The Orb wins: it is the one where **each** of the eight glyphs, the spark and the grand spells
change what a player does, and it plays at 2 (the owner's rule for every mode).

## What each spell does there

| Spell | In The Orb |
|---|---|
| Spark (left button) | The dribble: a light tap on the orb, the cheapest touch |
| Gust | The shot: a cone that throws the orb (and the players) away |
| Gale (grand gust) | The cannon shot from afar |
| Firebolt | The hard shot: the bolt stops at the orb and bursts, and sets the grass alight |
| Meteor (grand fire) | The smash: 3.4 s of warning, then the strongest push of all and a crater |
| Lightning (storm) | A strike on a spot after 0.75 s: a push from above, aimed where the orb will be |
| Tempest (grand storm) | Seven bolts: chaos in a goalmouth |
| Rime (frost) | The catch: a frozen orb hangs where it is, in the air too; the players hit are slowed |
| Deep Rime | A wide freeze, ice spikes as obstacles |
| Bulwark (wall) | The keeper: a wall of stone across the goal, or across a shot |
| Great Bulwark | Thirteen columns: a goal shut for a while |
| Updraft (lift) | The lob: the orb rises in the column, over a wall; under one's feet, a header |
| Great Updraft | 18 blocks: a high lob, or a wizard climbing to a high orb |
| Shadow step (blink) | Placing oneself: in front of a shot, behind the orb |
| Shadow wave (grand blink) | A blast where one lands: a volley of the orb |
| Bloom | Heals the team mates around; greens the pitch |
| Great Bloom | Heals more and grows trees on the grass: obstacles for a while |
| Rituals | The centre circle is a ring of rune stones: Updraft's beacon lifts the orb high, Shadow step's takes the caster home to its goal, Storm's calls the storm, Bloom's the day |

The spells hurt the other team (the combat between players, teams spare their own). A wizard
knocked out comes back at once at its goal: knocking out the keeper opens the goal.

## Decisions

- **The orb is a mob of the engine**, `MobKind::EtherOrb` (after `TrainingDummy`: the variants
  are the wire format; a protocol bump). It has no AI. Its physics are its own
  (`server/src/mob/orb.rs`): a ball of 0.9 blocks, light gravity, bounces off the blocks,
  rolls with a little friction, a top speed.
  - A spell does not hurt it: its push is added to the orb's speed, a little stronger than on a
    mob (the orb is light). Every spell's blow already reaches the mobs (`spells::bodies`).
  - A rime freezes it in place, in the air too (the hexes of the mobs); an updraft lifts it
    (`lift_mobs`).
  - A player running into it pushes it (the dribble by body).
  - It remembers who last touched it (a spell or a body), for the goals and the assists; the
    mod API reads it.
  - It never dies, despawns or drops anything; a mod removes it.
- **The mod API grows**, without changing its version (as every addition while nothing is
  released): `players.set-glyphs` (the glyphs a player knows, beside the novice ones) and
  `players.set-ether`, `mobs.touched-by` (who last touched a mob and how many ticks ago). The
  kit's `Host` gets them as methods that do nothing on a host without them.
- **The pack `orb`**, `data/network/orb/`, a game of the kit:
  - The pitch: 61 × 35 of grass, walls of stone and glass 10 high, a goal 9 wide and 5 high in
    each end wall, a box behind it; the centre circle is a ring of rune stones in the floor.
    The worldgen lays it; the gameplay puts it back after each goal (`Host::fill`, the cells of
    the pitch only). The walls and the goals are shielded from blasts.
  - Teams Braise (west goal) and Givre (east goal), dealt by the kit. At an odd count the
    smaller team gets the Ember Sceptre (150 ether, 1.5× regeneration) instead of the staff.
  - Each player gets a staff and knows every glyph, 100 ether, for the round; the results take
    them back (glyphs cleared).
  - A kick-off: the players in their half, the orb at the centre after a 3-2-1. After a goal the
    pitch is put back, then a kick-off.
  - A goal: the orb's centre past the goal line inside the goal's box. The last toucher scores;
    if it is of the team that concedes, it is an own goal (for the other team). An assist is the
    last other toucher of the scorer's team within 10 s.
  - Out: the orb leaving the stadium's box comes back at the centre, dropped from above.
  - The end: first to the goals of the option Goals (3, 5 or 7, 5 by default), or after the
    time (6 min): the team ahead wins; a tie plays a golden goal for 2 min more, then a draw.
  - Rules: PvP on, no hunger, no fall damage, no mobs, no drops, no move items (the moves of
    the body stay); blasts break the pitch (put back after each goal).
- **What a player sees**: the bar at the top has the two scores and the clock; the side panel
  the score, the time, and each player's goals, assists and knock-outs; a goal is a title for
  all (scorer, assist), a flash at the goal and a sound; the results rank the winners, then by
  goals.
- **Bots**: none in the first version (casting is not an order of the bots).
- **Hub**: a catalogue entry (`orb`, 2 to 8 players), its migration, its portal in the lobby,
  the Codex guide, the wiki page if the others have one.

## Lots

1. **The engine's orb**: `MobKind::EtherOrb`, its content (`mobs.ron`, a model made by
   `tools/assetgen/generate_ether_orb.py`), its physics and the spells on it, its tests; protocol bump.
2. **The mod API**: `players.set-glyphs`, `players.set-ether`, `mobs.touched-by`; the kit's
   `Host`; `docs/MODS.md`.
3. **The pack**: common (the pitch, goals, the rules of a match, tested natively), worldgen,
   gameplay; the hub's catalogue; lang (en, fr); `server/tests/orb_pack.rs`.
4. **Show and tell**: the Codex guide, `docs/MINIGAMES.md`, CHANGELOG, the lobby's portal, the
   wiki; in-game pictures; tuning of the physics from headless runs.

## As built

- Lots 1 to 3 as planned. The pitch is 61 by 35 (cells `-30..=30` by `-17..=17`, mirrored across
  `x = 0.5`), the walls of `polished_basalt` (glass over the 3 lower courses), the end walls in the
  side's concrete; the restore is about 75 000 cells, cut in boxes of at most 32 768 (a bigger
  `world::fill` fills nothing), under the 131 072 of a tick.
- The match: `common` (tested natively), `gameplay` as `MiniGame<Match>`; the clock counts the
  ticks of play only. An orb resting over a side wall's cells is out (no spell reaches it there).
- Lot 4: the Codex guide (`data/codex/guides/orb.*.md`), `docs/MINIGAMES.md`, the changelog, the
  wiki's nav, pictures (`client/src/e2e/minigame_shots.rs`, `snapshot_the_orb`).
- **Not done, for the owner:** the islet in the lobby (the ring has nine at 40 degrees: a tenth
  moves every islet, the Hall's plinths and the lobby's pictures), so the lobby queues it by
  `/play orb` only (`common::OFF_RING`) and the bench opens it; bots (casting is no order of the bots); the tuning of the orb's
  physics from real matches.
