# Air accessories

Status: all three lots (B1 Air, B2 Body, B3 Active) are built on `feat/air-accessories`; see
As built.

Design of seven new movement accessories on `feat/air-accessories`. Proposal artifact (French,
with a jump bench): https://claude.ai/artifact/4ACJDRddS2bCAiY39T9xJZ. On 2026-12-08 the owner
said "c'est super, implémente ces 7 accessoires" and picked the seven of the bench. The
artifact's recommendations D1–D3 are decisions. The fusions (D4), trinkets (D5) and the other
accessories of the artifact are out of scope.

Everything builds on the accessory slots of [`accessories.md`](accessories.md): a move is
allowed when a worn accessory in an open slot of its kind **grants** it (`Player::may`) **and**
no rule forbids it (`ForbiddenMoves`). `AccessoryMove` is append only. All movement stays in the
shared simulation: deterministic, predicted by the client, checked by the server.

## The seven

| Accessory (fr) | Item id | Slot | Grants | Recipe (crafting table) |
|---|---|---|---|---|
| Gust Anklet (Chevillière de rafale) | `gust_anklet` | passive | `AirJump` | 1 `gust_feather`, 2 leather, 1 rope |
| Rocket Boots (Bottes-fusées) | `rocket_boots` | passive | `Rocket` | 4 iron ingots, 2 copper ingots, 2 coal or charcoal |
| Down Cape (Cape de duvet) | `down_cape` | back | `SlowFall` | 3 wool, 6 feathers |
| Spring Soles (Semelles-ressort) | `spring_soles` | passive | `ChargedJump` | 1 `bounce_mushroom_cap`, 2 iron ingots, 1 leather |
| Anvil Heels (Talons d'enclume) | `anvil_heels` | passive | `Slam` | 6 iron ingots, 1 leather |
| Gust Bellows (Soufflet de rafale) | `gust_bellows` | active (V) | `Gust` | 1 `gust_feather`, 2 leather, 2 copper ingots |
| Dash Bracer (Brassard de ruée) | `dash_bracer` | active (V) | `Dash` | 2 bronze ingots, 1 crystal shard, 1 feather |

New material: **Gust Feather** (Plume de rafale), `gust_feather`, dropped by the Gust Owl with
odds 1 in 3 (besides its feathers).

Each move gets its own `WorldRules` / `ForbiddenMoves` switch (`air_jumping`, `rocketing`,
`slow_falling`, `charged_jumping`, `slamming`, `gusting`, `dashing`), so that `/gamerule`, mods
and kits can turn it off. The Brasier kits lend locked loadouts and need no change.

## Numbers

Constants of the base body for reference: gravity −30 blocks/s², jump 8.66 blocks/s (1.25
blocks), sprint 6.5 blocks/s. A sprint jump on flat ground goes 3.7 blocks.

### Gust Anklet — air jump

- A **press** of jump in the air (`NetworkAction::Glide`, the press) with an air jump left sets
  the vertical velocity to the jump velocity (`jump_velocity(jump_boost)`), whatever it was: one
  more whole jump from where it is taken. One air jump (`AIR_JUMPS = 1`).
- It turns the horizontal velocity toward the wished direction, keeping its speed (no speed
  gained); with no key held the heading stays.
- It comes back on the ground, on a ladder, in a liquid, when the grapple hooks, on a wall-kick,
  off a bounce mushroom, on a zipline, while climbing with the ice axes.
- Not while gliding (the press flaps the wings), not in creative flight, not on the chain, not
  in a liquid, not during coyote time (that press is a ground jump).
- The air jump takes the press: the wings do not open in the same input. With wings worn and an
  air jump left, the first press in the air jumps and the next one opens the wings.
- Shown: a ring of wind at the feet, a soft "whoof"; the others see and hear it.
- Measured: a sprint jump with an air jump at its top reaches 2.5 blocks and goes 6.4 blocks.

### Rocket Boots — thrust

- While jump is **held** in the air, not gliding, and the vertical velocity is below
  `ROCKET_ENGAGE` (2 blocks/s), the boots push up by `ROCKET_THRUST` (45 blocks/s², +15 net of
  gravity), the upward velocity capped at `ROCKET_TOP` (5 blocks/s). Falling, the same thrust
  brakes the fall: well dosed, it lands softly (the fall height counts the speed at impact, as a
  glider's landing does).
- Fuel: `ROCKET_FUEL_MS` (1000 ms of thrust). It refills fully in 500 ms on the ground, and
  while gliding or falling over a thermal or in a rising column, at the rate thermals give
  flaps back.
- Independent of the air jump: holding thrusts, a press air-jumps if one is left; the two chain
  in any order.
- With the Ember or Storm Wings open: a hold of jump that is not the press that opened the wings
  pushes along the look by `ROCKET_GLIDE_THRUST` (≈ 8 blocks/s², tune it) out of the same fuel.
  On the Veil Wings the held jump hovers as today and the boots do nothing.
- Not in a liquid, not in creative flight, not on the chain, not climbing.
- Under a gravity crystal the thrust is along the turned frame's up, as every move.
- Shown: two flame jets at the heels while thrusting (others see them), a roar while thrusting,
  a cough when the fuel runs out. HUD: a small flame gauge beside the flap feathers above the
  hotbar, shown while not full or while thrusting.
- Measured on the bench: a held sprint jump reaches ≈ 4.2 blocks; with the anklet ≈ 5.4.

### Down Cape — slow fall (back slot)

- Worn in the back slot instead of wings. While falling with jump held (the press opening
  nothing else), the fall is held to `CAPE_FALL` (4 blocks/s) and the keys steer at walking
  speed. It gains no speed: it brakes, it does not glide.
- No fall damage counted while it holds (fall distance from the speed at landing).
- `Inventory::wings()` stays the wings only; the back slot also takes the cape.
- Shown: the cape on the player's back, spread while it holds.

### Spring Soles — charged jump

- On the ground, sneak held for `SPRING_CHARGE_MS` (600 ms), then jump: the jump leaves at 14.5
  blocks/s (3.5 blocks high) instead of 8.66. The horizontal velocity is the sneak's. A jump
  before the charge is full is a normal jump. The charge is lost when sneak is let go or the
  player leaves the ground.
- Off a bounce mushroom with the soles worn, the bounce goes 30 % higher.
- Shown: the player crouches lower while charging, a creak when full; a spring sound on the jump.

### Anvil Heels — slam

- A **press** of sneak in the air, not gliding, not on a zipline, with at least `SLAM_MIN_DROP`
  (3 blocks) of air below the feet: the player drops at `SLAM_SPEED` (35 blocks/s) straight
  down (its horizontal velocity dropped) until it lands.
- The landing of a slam never hurts. The server pushes back the creatures and other players
  within `SLAM_RADIUS` (3 blocks) and hurts them by `SLAM_DAMAGE` (4), the mob code's
  knockback.
- Jump pressed within the landing input or the `JUMP_BUFFER_MS` before it: a bounce at 2 blocks
  high.
- A slam onto a bounce mushroom counts as a sneaking landing (no bounce).
- Shown: a streak while falling, a thud and a ring of dust at the landing.

### Gust Bellows — recoil (active, V)

- A press of `V` blows along the look: the player is pushed by `GUST_RECOIL` (10 blocks/s)
  opposite to the look (aim down to rise, aim behind to go forward), added to its velocity.
- The server pushes the creatures, players and dropped items in a cone of 6 blocks along the
  look (60°) away, like a strong knockback; no damage.
- Three charges (`GUST_CHARGES`), one given back each second spent on the ground. HUD: the
  charges on the active slot, as the runes' rest.
- Shown: a puff of wind along the look; a bellows sound.

### Dash Bracer — dash (active, V)

- A press of `V`: a dash of 5 blocks in 0.2 s (`DASH_SPEED` 25 blocks/s, `DASH_MS` 200) toward
  the wished direction, or the look's heading when no key is held, horizontal, gravity off
  during it. After it the horizontal velocity keeps `DASH_EXIT` (9 blocks/s) in the dash's
  heading, under the usual momentum.
- One dash in the air until the player lands (or until the same events that give the air jump
  back); cooldown `DASH_COOLDOWN_MS` (1200 ms).
- A wall ends it. Not while gliding (the Storm Wings have their own dash), climbing, roped, in
  a liquid or flying.
- Shown: a short streak, a whoosh. HUD: the cooldown on the active slot.

## The jump key in the air (the "air chain")

One rule for every combination, on the jump key:

1. On the ground (or in coyote time): the jump, or the charged jump if the Spring Soles are
   charged.
2. A press in the air with an air jump left: the air jump.
3. Held in the air, rising below 2 blocks/s: the rockets, while there is fuel.
4. A new press while falling with no air jump left: the back opens (wings glide, as today).
   The cape holds a held jump while falling when no rockets thrust (rockets first, then the
   cape once the fuel is out).
5. Held while gliding on the Ember or Storm Wings: the rockets push forward.

The order of the checks in `move_in_frame`: wall-kick, then air jump, then wings opening, as
the wall-kick and the wings already are.

## Feedback, content and docs

- Items, textures (Pixel Perfection first, `docs/how-to/add-a-block.md`), recipes, `assets/lang/{en,fr}.ron`
  names and move tooltips (the existing tooltip and new-move toast name the move and its key),
  the player model's boxes for the passives and the cape.
- The Codex Accessories guide and each item's page; `CHANGELOG.txt`.
- `PROTOCOL_ID` bumped once for the branch, to main's + 1 at merge time.

## Lots

1. **B1 Air.** Gust Feather drop, Gust Anklet (air jump), Rocket Boots (thrust, fuel, glide
   boost, thermal refill), the air chain, HUD fuel gauge, rules, visuals, sounds, Codex.
2. **B2 Body.** Down Cape (back slot), Spring Soles, Anvil Heels (slam, server shockwave,
   bounce).
3. **B3 Active.** Gust Bellows, Dash Bracer; their HUD state on the active slot.

Each lot: targeted tests in `shared` for every move with and without its accessory and with its
rule off; the tests of the server for what it applies (shockwave, gust push, drop); the client
goldens the lot changes; clippy on the edited crates; `cargo fmt`. No full `just check`.

## As built

- **B1.** `shared::players::air_moves`: `air_jump` (after the wall-kick, before the wings, in
  `move_in_frame`), `thrust`, `glide_thrust` and `refuel`; `AIR_JUMPS` and the `ROCKET_*`
  constants in `players::constants`. Their state is in the `Footwork`: `air_jumps` (spent),
  `air_jumped` (a wrapping count the client shows), `opening_held` (the press that opened the
  wings, which the glide push skips), `rocket_spent_ms` and `rocketing`. The rules
  `air_jumping` and `rocketing` (`WorldRules`, `ForbiddenMoves`, the mod API's `rules::MOVES`).
  The items are content only (`tools.ron`, `materials.ron`, `crafting.ron`, the Gust Owl's
  drops in `mobs.ron`): no engine `ItemId`. The client: `player::air_moves` (the ring of wind,
  the flame jets, the burner's pop and the cough, for every player), the roar of the local
  player's boots in `audio::glide`, the gauge `ui::hud::rocket_fuel`, the boxes of the anklet
  and the boots in `player::accessories`. Textures: `tools/assetgen/generate_air_accessories.py`;
  sounds: `tools/assetgen/generate_feature_sounds.py`. Protocol 136.
- The thrust is held to `ROCKET_ENGAGE`: an input pushes by `ROCKET_THRUST` at most, but not
  past it, and burns the share of the input it pushed. Pushed whole whenever the velocity was
  under it, the 16 ms inputs overshot it by up to a frame of thrust and a held sprint jump
  climbed 4.9 blocks, more with longer inputs; held, it climbs the bench's 4.2 (5.4 with the
  anklet) on any input length, and the flames burn steadily. `ROCKET_TOP` (5 blocks/s) is never
  reached that way and is gone.
- **B2.** In `shared::players::air_moves` too: `cape` (after the thrust, in the walker's branch
  of `move_in_frame`: the rockets go first), `charge_spring` (after `update_stance`) and
  `spring_velocity` (in `apply_vertical_velocity`), `slam` (before the thrust; it blocks it and
  the cape) and `land_slam`; the `CAPE_*`, `SPRING_*` and `SLAM_*` constants. Their state in the
  `Footwork`: `caped` (this input), `spring_ms`, `sprung` (a wrapping count), `slamming` and
  `slams` (a wrapping count). The rules `slow_falling`, `charged_jumping` and `slamming`. The cape
  is an item of the back slot that grants `SlowFall` and not `Glide`: the slot took any `Back`
  accessory already (`accessory_slot_fits`, shift-click, `loadout_slots`), the chest-to-back
  migration moves wings only, and `Inventory::wings()` stays the wings; `Inventory::cape()` tells
  the others (`PlayerUpdateEvent::cape`). While the cape holds, the horizontal velocity is set to
  the keys' direction at the walking speed (or what was carried, braked to it, with no key), and
  the keys walk no more on top of it, so a sprint gains nothing. A slam takes the presses of jump
  (no wall-kick, air jump nor wings during it), ends in a liquid, in flight, on the chain, on a
  ladder, in a rising column, through a portal, on the ice axes or a zipline, and starts no
  mantle. Its landing is `MovementOutcome::slammed` (and `ActionsOutcome::slammed`): the server
  gathers the slams of the tick and applies each after the inputs (`mob::combat::slam`): every
  player but the slammer within `SLAM_RADIUS` of the feet, measured to its box, that may be
  fought (`Duels::may_hurt`) and is not invulnerable, takes `SLAM_DAMAGE` as a blow
  (`DamageSource::Player`) and the blow's knockback; every mob but the tamed, the villagers, the
  vehicles, the projectiles and those just hit is wounded with the blow's knockback, and one
  killed leaves its loot and its orb and counts for the slammer. The client: the cape on the
  model (`player::armour`, `spread_capes`), the lower crouch of a charge (`player::stance`), the
  creak, the twang, the streak, the thud and the ring of dust (`player::air_moves`), the boxes of
  the soles and the heels. Textures: `tools/assetgen/generate_air_accessories.py`; sounds:
  `tools/assetgen/generate_feature_sounds.py`. Protocol 136 still.
- **B3.** In `shared::players::air_moves` as well: `gust` and `recharge_gusts`, `start_dash`,
  `dash`, `end_dash` and `count_down_dash`; the `GUST_*` and `DASH_*` constants. Both take a
  press of the key of the accessory (`Footwork::accessory_key_held`), in `move_in_frame` after
  the slide (a slide ends in a dash) and before the walker's branch. Their state in the
  `Footwork`: `gust_spent_ms` (0 is full, `GUST_RECHARGE_MS` a charge, given back by the ms on
  the ground), `gusts` (a wrapping count), and the bracer's, named apart from the Storm Wings'
  `dash_ms`: `bracer_ms`, `bracer_heading`, `bracer_cooldown_ms`, `air_dashed` and
  `bracer_dashes` (a wrapping count). The rules `gusting` and `dashing`. The air dash comes back
  with the air jump: `give_air_jumps_back` gives both. A gust aimed up a little lifts the player
  off the ground (its coyote time over) and lowers the fall to what its speed then ends; one
  aimed across on the ground is braked as any momentum. The dash runs in place of the walker's
  branch: level, the gravity off (on the ground, only the half that keeps it there, so that it
  steps up as a walk does and goes off an edge, level), the keys, the jump and the ground's brake
  idle; the input it ends in goes the rest at `DASH_EXIT`, so it goes 5 blocks on any input
  length. A wall (any velocity lost across) or a portal ends it with what is left, no more than
  `DASH_EXIT`; a liquid, flight, the chain, the ice axes, a turned gravity, a zipline, a seat,
  death end it too, and no mantle starts during it. A dash or a slam takes the presses of jump
  (no wall-kick, air jump nor wings). The gust's look is `MovementOutcome::gusted` (and
  `ActionsOutcome::gusted`), a direction of the world: the server gathers the gusts of the tick
  and applies each after the inputs from the blower's eyes (`mob::combat::gust`). A box is in
  the cone (`GUST_RANGE` 6, `GUST_CONE_DEGREES` 60 from side to side) by its point nearest the
  axis, so that a creature low before the player is; it is thrown away from the eyes at
  `GUST_PUSH` (12 blocks/s), never down, and up by `GUST_LIFT` (4): the players that may be
  fought (`Duels::may_hurt`) and take damage (`Player::launch`), every mob but the projectiles,
  the vehicles, the bosses and the pinned, and the dropped items. No damage, no provoking. The
  HUD's active slot (`ui::hud::active_accessory`) shades the gusts spent and the bracer's
  cooldown as a rune's rest; its label counts the gusts. The client: the puff of wind from the
  eyes along the look, the dash's streak, the bellows' breath and the whoosh
  (`player::air_moves`), for every player. The active slot is not drawn on the model, so
  neither are they. Textures: `tools/assetgen/generate_air_accessories.py`; sounds:
  `tools/assetgen/generate_feature_sounds.py`. Protocol 136 still.
