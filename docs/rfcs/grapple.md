# Grapple v2

Status: built on the grapple worktree. Replaces the controls of the first chain grapple
(`mobility.md`, lot 4) and of the light tether. The decisions D1 to D7 below are the study's
recommendations.

Code: `shared/src/players/grapple.rs` (module doc), the `GRAPPLE_*` constants of
`shared/src/players/constants.rs`; the HUD in `client/src/ui/hud/grapple_mark.rs`.

## What was wrong

Measured on the first version:

- From flat ground the swing never lifted: the chain, as long as the throw, hung the player
  against the ground and the arc dragged on it.
- Reeling to a cliff left the feet 3.4 blocks under the lip, while the mantle reaches 1.6: the
  player hung under the edge and had to jump.
- A hook caught while falling at 45 degrees kept 73 % of the speed and 53 % of the energy: the
  catch ate the fall.
- A held strafe only leaned the pendulum to 23 degrees; a rhythmic one reached 45.
- One hand had to hold V the whole swing, and a miss, a near-miss at a branch's edge or a far
  target looked the same on screen (four corners around the reticle).

## The verbs

One key, V by default (`NetworkAction::UseAccessory`). The length of the press chooses the verb,
never where the hook caught.

| Verb | Rule | Numbers |
|---|---|---|
| Throw | a press (tap) throws along the look; the hook holds on its own | reach 18 blocks (tether 28) |
| Pull | the key held longer than `GRAPPLE_HOLD_MS` pulls the player in; release stops it and the chain holds | 10 to 24 blocks/s over 350 ms (`GRAPPLE_PULL_*`) |
| Let go | Jump, with a hop up; opens no wings and spends no air jump (the next press does) | +5.5 blocks/s (`GRAPPLE_HOP`) |
| Swing | forward, left, right push along the arc toward where they lead, only while moving that way; held, they grow the swing | 11 blocks/s per second (`GRAPPLE_PUMP`) |
| Calm | back | 2.5 per second of the speed along the arc (`GRAPPLE_STEADY`) |
| Let out | sneak, in the air, up to the reach | 6 blocks/s (`GRAPPLE_LET_OUT`) |
| Re-hook | another press while on the chain hooks elsewhere if it catches; if nothing catches, the chain stays | |

The chain is shortened on its own (`swing_length`): a chain caught longer than its swing allows
takes itself in at 14 blocks/s (`GRAPPLE_LIFT`) until the arc passes 1 block over the ground
(`GRAPPLE_CLEARANCE`) around its bottom (elsewhere, the player's box only needs to fit), never
under 2.5 blocks (`GRAPPLE_MIN_SWING`). A hook thrown from flat ground lifts the player into a
swing; one thrown jumping off a ledge, over the void, swings at once. A hook caught in a fall or
a flight turns the whole speed going away from it along the chain. A hook caught in the air
first turns the walk the keys held into speed (`carry_the_walk`): the walk is not part of the
velocity, so without it a runner jumping off a ledge would swing from a standstill.

A pull that brings the player to a hook on the top of a block, or on its side within 2.5 blocks
under the top (`GRAPPLE_LEDGE_LIP`), sets the player down on it, as the mantle does (`vault`,
within `GRAPPLE_VAULT_REACH`, exit speed `GRAPPLE_VAULT_EXIT`). A tap never does: it swings.

The Light Tether follows the same rules with a reach of 28 (`TETHER_REACH`). It no longer reels
faster than the chain.

## Readability

- **Cone assist.** When the centre ray catches nothing, the nearest point within a cone of 4.5
  degrees around the look catches (`aim_hook`). Aiming near the edge of a branch is enough.
- **Mark.** A diamond on the exact point the hook would catch, with the distance in blocks; a
  gold bar over it when a pull would set the player down on that ledge; dim and red, with the
  distance, when what the player looks at is beyond the reach. The four corners are gone.
- **Arc.** Before a throw a dashed line shows the arc the swing would take. On the chain a dashed
  gold line shows where a jump would let go along.
- **Setting.** Settings, Interface, "Grapple path" (`interface.grapple_preview`), on by
  default, turns the arcs off.
- The field of view widens a little with the speed of the swing.

## Determinism

The rope is part of the movement (`Footwork::rope`): the client predicts it and the server
replays the same inputs, so both must agree to the bit. The simulation lives in `shared` and
uses arithmetic and square roots only, no trigonometry or other functions whose results differ
between platforms. The rays of the cone are literal tables of directions, not computed from the
angle.

## Gravity crystals

The hook is thrown in the world (`update_grapple` runs before the player is turned into its
frame): the ray follows the look as ever, and `Rope::anchor` and `block` stay points of the
world. The chain swings in the frame of the player's gravity (`Turned::enter`): the anchor is
turned into it with the position and the velocity, so a player on a wall or a ceiling swings
under its hook along its own down. The ledge, the swing length and the pull are worked out in
that frame (`settle`), and a test runs the same swing under the six gravities.

## Decisions

- **D1.** A tap hooks, Space lets go, holding V pulls. The hook no longer needs a held key, so a
  hand is free for the whole swing. The press length, not the target, chooses the verb.
- **D2.** The safe length applies everywhere, with a margin of one block over the ground: no
  special case for flat ground, and a swing never drags.
- **D3.** The cone of 4.5 degrees applies only when the centre ray misses: a ray that catches
  always wins, so a precise throw is never bent.
- **D4.** The pull goes from 10 to 24 blocks/s over 0.35 s, as a winch gathering speed, the same
  for the tether, which keeps its reach of 28. One speed for both tiers keeps the tier a matter
  of reach.
- **D5.** The ledge sets the player down only on a pull. A tap always swings, so a player never
  lands where it did not ask to.
- **D6.** The arc is shown before the throw for everyone. The release trajectory is a setting,
  on by default: the client cannot tell that it is in the École (the training course), so no
  mode switches it.
- **D7.** The release hop is +5.5 blocks/s upward only, about a third of a jump: it only
  adds speed upward, so a release keeps the speed of the swing.

## Not done

The Skyway course content is to be revisited separately: its anchors are all reached by a swing,
which v2 still allows.
