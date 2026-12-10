# Crossing blades: melee and PvP combat

Design of the combat overhaul ("Croiser le fer"), from the study artifact of 2026-12-08
(<https://claude.ai/artifact/8xyZh1CRKaQPNz5ABhoD27>, built on main adae27ce9). The owner said
"implement it" with the study's recommendations, so every decision below is the recommended one.

Goal: close combat, PvP above all, that is fair over the network, has weight, and has a duel
language (rhythm, reads, parries, posture, knockback, momentum) deep enough that two strong
players are a show to watch. No new key: left button (tap or hold), right button (guard), and
the slide/roll key that already exists (`GameAction::SlideOrRoll`, default Z) for the dodge
while a weapon is held.

## What is wrong today (findings)

1. **Jump-crit is the only answer.** A full blow while falling is ×1.5 (`melee::is_critical`);
   a jump descends for 0.29 s and lasts 0.58 s, about the sword's 0.5 s recharge. Jumping in a
   loop makes every blow critical.
2. **0.5 s of invulnerability kills combos and teamwork.** `INVULNERABILITY_TICKS` = 10 = the
   sword's recharge; a team mate's blow in that window does nothing.
3. **The server judges a position the striker never saw.** Remote players are drawn
   `INTERPOLATION_DELAY` (100 ms) plus half the ping behind; `combat::foes` takes their
   present box. At 60 ms of ping, 1 to 2.5 blocks of error on a moving target.
4. **Any axe tap knocks a shield down for 5 s** (`shield::DISABLED_MS`), whatever its charge.
5. **Knockback overwrites momentum.** `Player::knock_back` replaces the horizontal velocity;
   sneaking halves it, unseen.
6. **A blow on a player barely shows.** Sparks and the sweep arc exist only on mobs.

What we keep: the shared recharge (`melee::Recharge::step`, counted alike by client and
server), the weapon classes (`WeaponClass`), the predicted shield raise
(`MovementState::shield_ms`), the whole mobility socket (momentum, roll, slide, wall kick,
Storm dash, grapple), and the Brasier staging (spectator camera, slow-mo, ghosts, kit).

## Decisions (D1–D8, all as recommended)

| # | Question | Decision |
|---|---|---|
| D1 | Keep the per-weapon recharge? | Yes, with cadence (C1). Only the hurried 20 % blow goes. |
| D2 | Parry for every melee weapon or the shield only? | Every melee weapon (C3). The shield guards more but its perfect parry reflects projectiles instead of staggering. |
| D3 | Does posture replace the 5 s shield knock-down? | Yes (C4). |
| D4 | Hitstop: image only, or frozen simulation? | Image only (B1). The simulation never freezes. |
| D5 | Rewind cap | 200 ms, raised to 300 ms in lot 1: at 150 ms of ping a click is judged 250 to 300 ms after what its striker saw, and 200 ms refused a third of the blows seen on screen (`server/tests/fair_hits.rs`). |
| D6 | Against mobs too? | Yes for B (feel), C3 (guard and parry against mob attacks) and D3 (wall splat). Cadence chains and posture are for players first. |
| D7 | World rule classic / crossing blades? | Yes: `WorldRules::combat`, **Crossing blades by default**, Classic for servers that want it. |
| D8 | A new weapon, the dagger? | Yes, in lot 6. |

## The rule: `WorldRules::combat`

`shared::world::WorldRules` gains `combat: CombatStyle` with `CombatStyle::{Classic, Crossed}`,
default `Crossed`, saved, sent to the clients with the other rules (the client predicts with it),
settable by `/gamerule` (or whatever sets the other rules) and by the minigame kit / mods like
the move rules. `Classic` is today's rules exactly: recharge with hurried blows, jump crits,
10 i-frame ticks, overwriting knockback, 5 s shield knock-down. Lots 1 (netcode) and 2 (feel)
apply under both rules. Lots 3 to 6 change the rules under `Crossed` only. Existing tests that
pin today's behaviour set `Classic` rather than being deleted, unless the behaviour is a bug
under both (the netcode).

## Families and numbers

The numbers are starting values, tuned in the sandbox of the study; lots may retune them, with
a reason in the commit. Times in ms; the server ticks at 20 Hz but the movement and the recharge
step per client input (`delta_ms`), so windows finer than a tick are fine.

### A. Fair hits (lot 1)

- **A1 Rewind.** Each `PlayerFrameInput` carries the server tick the client was drawing remote
  players at (`RemoteClock::render_tick`, rounded or as fixed-point). The server keeps the last
  ~10 ticks (500 ms) of each player's box and, for a blow on a player, tests the ray against the
  target's box **as the striker saw it**, interpolated at that tick, capped to 300 ms behind
  the present (older claims are clamped to now − 300 ms; 200 ms before lot 1 measured it, D5). Only the hit test rewinds; the target's
  guard, dodge and invulnerability are judged at present (no being hit behind a wall you already
  ducked behind: also require the present box to be within reach + 1 block and a clear line).
  Mobs may use the same history later; not required.
- **A2 Predicted swing, confirmed impact.** The client plays the swing, whoosh and trail at the
  click (it already knows the recharge); the impact (hitstop, impact sound, sparks) waits for a
  new server message `PlayerStruck { striker, target, kind, at }` (kind: plain, critical,
  riposte, parried, perfect parry, guard broken, momentum, splat…), sent to everyone near, like
  `mob.struck` for mobs.
- **A3 Fairness bench.** A test with simulated ping (0, 60, 150 ms) and a sliding / strafing
  target: the rate of blows "seen on screen but refused" must be < 3 % with rewind (measure it
  without, too, and report both).

### B. Weight (lot 2) — client mostly, both rules

- **B1 Hitstop**, image only: on a confirmed impact the struck and striking bodies' drawn pose
  and the local camera hold 50–130 ms (light 55, finisher 95, charged 115, perfect parry 140,
  kill 170 plus a short 0.25 slow-down for the local player only). Never the simulation.
- **B2 Impacts** per weapon and outcome: white sparks, gold for critical/riposte, blue for a
  blocked blow, cube shards on guard break; a small camera kick in the direction of the blow
  received and a directional hit marker. Reuse the mob sparks (`client/src/mob/strikes.rs`) for
  players.
- **B3 Layered sounds**: whoosh by weapon, impact by armour worn (none, leather, iron, diamond),
  guard clash, guard break crack, a clear chime for a perfect parry; spatial for the others too.
  New SFX through the existing sound generators in `tools/assetgen/` (see the better-sounds work).
- **B4 Weapon trails**: an arc in the team colour (or a neutral one) follows the blade during the
  swing, seen by everyone (remote swings need the swing to be visible to others: the existing
  arm swing animation, plus the trail); a charged blow glows while charging.

### C. The duel language (lot 3) — `Crossed` only

- **C1 Cadence.** The recharge stays. A press before the recharge is full is **buffered 150 ms**
  instead of making a hurried blow (no more 20 % blows). A blow struck within the **golden
  window** (recharge end + 250 ms) chains: light, light, **finisher**. The finisher throws back
  (knockback ×2, up 6.5) and staggers longer, but it leaves with a 120 ms wind-up that the
  opponent can read (its glow/animation shows), and its recovery is longer (the next blow waits
  +200 ms). Out of the window the chain restarts. The recharge HUD shows the golden window.
- **Jump crits go.** In `Crossed`, a falling blow is an **aerial** blow: ×1.25, and only if
  the striker has been airborne ≥ 250 ms (no hop-crit metronome); the plunge (E3) is the real
  aerial attack.
- **C2 Held blow.** Holding the left button ≥ 260 ms charges the weapon's held blow (sword:
  lunge, a step of 1.5 blocks along the ground ending in a heavy blow, base ×1.35, knockback 8,
  posture damage 45); release after ≥ 440 ms of charge (700 ms held in all) fires it, earlier
  release adds nothing to the light blow of the press. Charging slows the walk to 0.65, but a
  spear's. Raising the guard while charging cancels it: a **feint**, costing 15 posture. The
  charge glows (others see it). Weapon-specific held blows beyond the sword are lot 6.

Reworked after lot 7, from a first build of 170 + 350 ms and a lunge dashing 3 blocks:

- Timings: `fencing::HOLD_MS` 260 then `CHARGED_MS` 440. `CHARGE_SPEED` 0.65 while charging, with
  every weapon but the spear, whose charge gains from the run.
- The lunge: on the ground only (let go in the air, it is dropped), `LUNGE_MS` 85 at
  `LUNGE_SPEED` 18 b/s, about 1.5 blocks, which stops where it ends: no air dash, and no Dash
  Bracer dash starts during it. It has no streak nor whoosh of the bracer; the swing of its blow
  is heard as it strikes.
- Mining: in creative, a sword, a spear, a mace and a dagger break no block but a bed; in
  survival and in the minigames they break blocks as their tool does, or as a hand
  (`WeaponClass::breaks_blocks`). While the button breaks the block aimed at
  (`blocks::aims_at_breakable`), nothing charges: an axe held on a tree fells it, and charges
  its chop on air or where it may not build.
- Feedback: in first person the weapon coils back, up and out as the blow charges and trembles
  once charged (`hand::charge_melee`), and the guard raises it across the screen
  (`hand::guard_melee`); the gauge under the crosshair fills with the charge in amber, then
  turns gold; a click sounds as the blow is charged, where its player is.
- **C3 Guard and perfect parry.** Right button with a melee weapon (no shield available): a
  frontal guard (180° as today), up at once, walking at 0.35. A guard raised **≤ 170 ms before
  the hit** is a **perfect parry**: the striker staggers 600 ms (no attack, no guard,
  slowed) and its next hit taken within 1.1 s is a **riposte** ×1.5, and the guard loses no
  posture. A plain guard takes posture (C4) and a small push. Either way the guard of a weapon
  **halves the damage** (`fencing::GUARD_LETS_THROUGH`, rounded up) and never stuns: it stopped
  it whole until the owner's play test of 2026-12-10, where holding the guard made a sword
  invulnerable. Only a shield stops the damage. With a shield in a hand (the main one, or the off
  hand beside a melee weapon; no longer anywhere on the hotbar) the guard is the shield's (as
  today, but up at once in `Crossed` instead of `RAISE_MS`), it takes half the posture damage,
  and its perfect parry reflects arrows and spells instead of staggering. Against mobs: the
  guard halves their melee and a perfect parry staggers them (D6).
- **C4 Posture.** 100 points, shown in the HUD when below full (and to others on the duel
  bars). Each blocked blow drains it (light 18, finisher 30, held 65, plunge 40; axe ×1.6); it
  regenerates 28/s once out of guard for 900 ms. At 0 the guard **breaks**: stagger 950 ms,
  riposte window 1.3 s, posture back to 55. Replaces the 5 s shield knock-down (the axe's role
  becomes draining posture fast).
- **C5 Hitstun and scaling instead of invulnerability.** In `Crossed`, a player hit by a player
  gets no i-frames; it gets **hitstun** (light 230, finisher 520, held 480, plunge 560): no
  attack, no guard, no dodge, movement input weak; and the damage of each further hit in the
  same chain (target not yet back on the ground and recovered) scales ×0.85ⁿ. Touching the
  ground after the stun, or a tech (D2), resets the chain. Environmental / mob damage keeps
  today's i-frames.

### D. Living knockback (lot 4) — `Crossed` only (D3 against mobs too)

- **D1 Impulse and influence.** Knockback **adds** an impulse to the velocity (the movement's
  air/ground friction eats it) instead of overwriting it. The target holding a direction bends
  it ±20 % (away: farther, toward: shorter). Sneak no longer halves it.
- **D2 Tech.** Thrown, pressing the roll key within 220 ms before landing gets up in a roll at
  once, briefly untouchable (220 ms), chain reset. Reuses the roll of the movement
  (`ROLL_WINDOW_MS`).
- **D3 Wall splat.** Thrown at > 6.5 b/s horizontally into a full block: splat, 650 ms down, the
  next hit taken is a riposte. Works against mobs (players throwing mobs into walls).

As built in lot 4: the push of a player's blow adds to the velocity in the target's gravity frame,
capped at 16 b/s across (`fencing::MOST_THROW_SPEED`), with the same hop; the air keeps it and
the ground brakes it as before, so a plain sword blow still throws 1.3 blocks and a finisher 9.4.
The bend is `away + 0.2 × held` (×1.2 along, ×0.8 against, 11° across), from the keys of the
target's last input (`Player::steer`). Blows of creatures, arrows and slams keep today's knock
back. A tech needs no knee pads and rolls the way the keys lead, else along the throw; a splat
counts the speed into the wall (the part the wall stopped), not the speed along it, and its
riposte window is 1.1 s. A mob splats only while flung faster than it runs.

### E. Momentum strikes (lot 5) — `Crossed` only

- **E1 Momentum damage.** Speed toward the target adds up to +30 % damage and knockback
  (scaled from walking speed to ~16 b/s); out of a slide, Storm dash, wall kick or grapple.
  Shown as "momentum" on the impact (`PlayerStruck` kind).
- **E2 Armed dodge.** On the ground with a melee weapon held, the slide/roll key makes a 3-block
  dodge step in the held direction (backwards if none), untouchable 150 ms, cooldown 650 ms.
  Usable out of guard. Sprinting into the key keeps the slide (the slide stays the sprint's).
- **E3 Movement strikes.** Sliding into a player lifts it (a sweep); **plunge**: down (sneak) +
  attack in the air dives at 24 b/s and lands with a shockwave (radius 2.8, plunge damage, can't
  be perfect-parried, 260 ms recovery); a blow right after a wall kick is a momentum blow; the
  grapple pulls a hooked player 3 blocks (cooldown).

As built in lot 5: the momentum is the striker's pace toward the target across (the way the last
input moved it, `Player::pace`, so a walk counts as much as a velocity), +0 at 5 b/s up to +30 %
at 16 b/s and beyond (`fencing::momentum`), +15 % at least within 400 ms of a wall-kick; the
lunge gains none (its step is its own); a blow gaining 10 % or more is told `Momentum` (warm
embers and a thud over the impact; no word on screen). The dodge reuses the lunge's dash
(`Footwork::bracer_ms`, 120 ms at 25 b/s) but stops where it ends (3 to 3.3 blocks); it needs a
sword, axe, spear or mace, no accessory, `WorldRules::sliding` on, and a sprint into the key
dodges when it does not slide (no Slide Greaves). The sweep is 2 damage, lift 8 b/s, hitstun
400 ms, once a slide, by the server only. The plunge needs 1.5 blocks of air under the feet (a
jump from flat ground rises 1.25), takes the weapon's recharge, deals x1.2 (7 with an iron
sword), posture 40, hitstun 560 ms, lift 6 b/s, to players and creatures within 2.8 blocks of
the feet, and a guard stops it as a block (`Hit::Shockwave`). The grapple only catches blocks,
on both sides of the prediction: pulling a hooked player is left out.

### F. Weapons (lot 6) — `Crossed` only

| Weapon | Role | Tap | Hold | In the air | Right button | Signature |
|---|---|---|---|---|---|---|
| Sword | Tempo | Cadence light, light, finisher | Lunge: 1.5-block step | Plunging cut | Guard, perfect parry | Sweep hits players too, at a third |
| Axe | Breaks guards | Two heavy blows | Chop: drains posture | Ground smash | Hook: pulls a shield aside 1.5 s | The only weapon that breaks a full guard in two blows |
| Spear | Holds distance | Thrust at 5 blocks | Sprint charge: damage by speed | Dive | Long guard that pushes back | Keeps the foe out of sword reach |
| Mace | Punishes from above | Slow blow, knockback ×2.2 | Ground shockwave, radius 3 | Plunge: damage by height, capped | No guard | Does not stagger during its swing |
| Dagger (new) | Flanking | Quick, recharge 300 ms | Throw | Backstab ×2 | Shorter dodge | Rewards getting behind the foe |
| Shield | Holding | Shield bash: pushes, staggers 250 ms | — | — | Full guard, double posture | Perfect parry reflects arrows and spells |
| Fist | Ring out | Shove: 1 point, big knockback | — | — | — | Useful at the edge of the void, in the Cage |

The dagger is content (`assets/content/rustcraft/*.ron`: item, recipe, texture from Pixel
Perfection or drawn) plus a `WeaponClass::Dagger`; the backstab tests the striker behind the
target's look (back 120°).

As built in lot 6: each weapon's tap, held blow, plunge and right button are methods of
`WeaponClass` (`tap_blow`, `held_blow`, `air_blow`, `guards`, `hooks`, `guard_push`,
`super_armour`, `backstabs`, `dodge_ms`), the blows new variants of `fencing::Blow` (appended).
A press still strikes the tap and holding charges the held blow, which strikes at the release
once the weapon has recharged. The axe's chop is x1.25 and 35 posture (56 with the axe's x1.6):
two break a full weapon guard; to keep it the only weapon that does, the lunge's posture drops
from 65 to 45. The axe's air blow is the plunge itself (its blows already drain x1.6). The hook
is a press of the right button with an axe and no shield to raise (a shield still rises): a raised
guard or shield the hooker faces is pulled aside for 1.5 s (`Fencing::hooked`), cooldown 2.5 s
whether it caught or not; on a Stumpling it knocks its bark aside. The spear's charge gains
`speed / 13` (at most x2) instead of the momentum; its dive is x1.5 within 2 blocks; its guard
throws the striker of a blocked blow back at 6 b/s. The mace's quake is x0.8, 30 posture, lift
5 b/s, within 3 blocks of its feet, on the ground only (let go in the air, nothing); its crush
is x(1 + 0.1 per block past 1.5), at most x2; its super armour lasts from the charge (or a
finisher's wind-up) to 350 ms after each blow, and spares the stun and the throw only: a blow
still hurts, and a perfect parry still staggers it (else nothing could punish a mace). The
dagger (3 damage, iron, durability 250) strikes every 300 ms, twice as hard from within 60° of
straight behind (taps only); its throw is x1.5 and flies as the throwing axe (`arrow::arrow`,
0.6 of an arrow's speed), out of the hand and falling back as itself, worn as it was; its plunge
is the sword's, its dodge 80 ms (2 blocks). The sword's sweep on players is a third of its blow
and half its push, around a player or a creature it struck. A shield in the hand bashes (1, push
x1.6, stagger 250 ms, posture 25) and a bare hand shoves (1, push x2.6 = 13 b/s, lift 4 b/s);
neither chains into a finisher. New `StruckKind`s: `Backstab`, `Hooked` (no blow), `Shove` (a
bash too); the chop and the charge show as `Held`, the dive, the crush and the quake as
`Plunge`, the sweep's cuts as `Sweep`.

### F. For the audience (lot 7)

- **F1 Duel bars**: two players fighting alone within 8 blocks for 3 s get health and posture
  bars at the top of the screen and a chain counter, for them and for spectators.
- **F2 Duel camera**: the spectator camera frames both fighters from the side, closes in on a
  perfect parry, slows the decisive blow (the winner slow-mo exists: Brasier staging D1).
- **F3 Killcam and highlight feed**: 3 s from the winner's view through the replayed ghosts,
  and a feed of icons (parry → riposte, splat, plunge, ring out).
- **F4 Training room and Duel mode**: a dummy that shows the windows (parry, cadence) and the
  damage, chain challenges; a Duel mode, best of 3 rounds, with a ranking on the hub; the Cage's
  kits revised.

As built in lot 7, with no change of the protocol: the client already knew every player's health
and posture. The duel bars (`client::player::duel`, `ui::hud::duel_bars`): two players who
exchanged blows within 8 blocks of each other, and with no third, for 3 s; they go 4 s after the
last exchange. A blow that hurts adds to its striker's chain and ends the other's; a parried
blow ends its striker's; the counter shows from 2 hits, 1.5 s at most between two. Each player
sees its own duel, else that of the player its spectator camera follows, else the nearest within
32 blocks; under Classic the bars show no posture. The highlight feed (`ui::hud::highlights`,
four lines of 4 s on the left): a perfect parry answered by a blow of the parrier within 1.5 s, a
guard broken, a splat, a plunge (a `Plunge` blow), and a ring out (a player struck by another,
thrown, who falls 4 blocks below where it was struck within 4 s); seen by those in it, those who
follow one of them, and those within 32 blocks. The duel camera (`camera::staging`): following a
player in a shown duel, the spectator camera sits 4.5 blocks from the middle of the two fighters,
1.2 up, on the side of their line it was already on, looking at the middle; 0.8 s at 55 % of that
distance after a perfect parry; after a kill it glides at a fifth of its rate for 1.2 s, and both
bodies hold their pose for 1.2 s instead of 0.25 s (`blows::WATCHED_KILL_SLOW_MS`). The true slow
motion stays the kit's replay of the end of a round, at half speed. The killcam
(`player::killcam`) is a first-person one: the client records every player it sees each tick for
3 s (`Tape`); slain by another player under Crossed, it plays them back as replay ghosts, the
camera at the killer's eyes and the killer's body hidden, as a shot of the camera (bands, the jump
key or a click skips it), then the death screen comes. A shot of the server (the replay of a
round's end) takes its place. The training dummy (`MobKind::TrainingDummy`, a Creative egg,
`server::mob::dummy`): it never moves, is healed after each blow, and tells its striker in the
action bar the damage and, under Crossed, whether the blow chained in the golden window, how late
it was, or that a finisher ended the chain. A right click while sneaking makes it spar (a plain one raises the guard): every 2.5 s a wind-up of
0.6 s (its Attack clip), then a blow of 2 on the nearest player within 3 blocks, which tells how
the guard went (none, through the side, perfect with the ms, too early with the ms, blocked,
broken); a perfect parry staggers it. The Duel is an option of The Cage (Rules: Duel), not a game
of its own (which would need a catalogue migration and an islet of the hub): two players, the
best of 3, `combat` set to `crossed` and natural regeneration off for the game, no knock back
launch nor capture, the last standing (else more health at the time) taking a round. The hub
already counts its results as The Cage's; a Duel ladder would need the mode in the report (or a
game of its own) and a rating per account, so the mod keeps each player's duels won and shows them
in its side panel. The Cage's kits: frost holds a spear, ember a stone axe, bow a dagger beside
its bow; The Pass has one loadout, not kits, and keeps it.

## Lots

Each lot ships alone, playable, on `feat/combat` (worktree `../combat`). After each lot the
branch is rebased onto `origin/main`. `PROTOCOL_ID` is bumped once for the branch (main's + 1
when it is merged).

| Lot | Name | Content | Rule |
|---|---|---|---|
| 1 | Fair hits | A1–A3, `WorldRules::combat` added | both |
| 2 | Weight | B1–B4 | both |
| 3 | The duel | C1–C5 | `Crossed` |
| 4 | Living knockback | D1–D3 | `Crossed` (D3 mobs too) |
| 5 | Momentum strikes | E1–E3 | `Crossed` |
| 6 | Arsenal | weapons table, dagger | `Crossed` |
| 7 | For the audience | F1–F4 | both (F4 Duel sets `Crossed`) |

Each lot: shared logic with unit tests in `shared` (pure functions where possible, as `melee.rs`
does), server tests in `server/tests/` or `server/src/mob/combat.rs` tests, a `CHANGELOG.txt`
entry, Codex/wiki text if a page covers combat, and FR/EN strings in `assets/lang/`.
