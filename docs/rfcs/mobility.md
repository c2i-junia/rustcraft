# Mobility: "Le Grand Élan"

Design of the movement overhaul on `feat/mobility`. Study artifact (French, with 2D and 3D
playable prototypes): https://claude.ai/artifact/Vq75jcxPXrZeF3hqVn15gU. The prototypes'
sources (`playground.js`, `playground3d.js`) hold the tuning that felt right; the numbers below
are starting points, to tune by hand.

Status: all eight lots are built on `feat/mobility`, each with its "As built" note below:
momentum (1), the body's moves (2), the Ember Wings with their flaps and thermals (3), the chain
grapple (4), the bounce mushrooms and the ziplines (5), the wind rivers, the Storm and Veil
Wings and the per-kit move rules (6), the ether runes and the light tether (7), and the ice axes
and the tamed wyvern (8). What is left is tuning by hand in play.

## Why

`shared/src/players/movement.rs` moves a walker by its wished direction times its speed, with no
velocity of its own. Only portals, knock-back and the glide give a horizontal velocity, and a
landing zeroes it. Nothing a move gains is handed to the next one, so nothing chains. A 27
blocks/s glide that lands goes on at 6.5.

Three rules:

1. **Momentum is kept.** The horizontal velocity is a real quantity. The ground brakes it toward
   the walking speed instead of cutting it.
2. **Every move opens the next.** Each move enters with speed and leaves with speed. Generous
   windows (coyote time, jump buffer) make chains easy to land.
3. **The world carries.** Hot air rises, wind rivers link regions, mushrooms bounce.

## Constraints (all lots)

- Everything that moves the player lives in the shared simulation (`simulate_player_movement`),
  run by the client (prediction) and the server (authority). It must stay deterministic:
  arithmetic and square roots, no randomness, no wall-clock time. Timers count simulated ms.
- New player inputs are `NetworkAction`s, like `NetworkAction::Glide`. New per-player state
  lives in `Player`, and whatever the client predicts goes into the `MovementState` it receives.
- What a mod or a Le Brasier kit may forbid generalises `WorldRules::gliding` /
  `gliding_forbidden` (lot 6): one rule per move family.
- Creative flight, riding, sleeping, sitting, ladders and liquids keep their behaviour unless a
  lot says otherwise.
- Every lot: targeted tests in `shared` (movement maths, client/server parity), the client's
  poses/sounds/HUD, `CHANGELOG.txt`, `assets/lang/{en,fr}.ron`, the Codex/wiki pages that describe
  the moves, and `just check` green at the end.
- `PROTOCOL_ID` is bumped once per lot that changes the protocol, on top of main's value at
  merge time (see `CLAUDE.md`).

## Decisions taken

The owner said "implement all of it" (2026-12-04). Where the study left a choice open, its
recommendation is the decision:

- Lot 1 (momentum) first, on its own, tuned before the rest is stacked on it.
- Wings recover height with **3 flaps**, recharged on the ground and in thermals. No consumable
  rocket.
- **Three wing species.** The Ember Mother's elytra become the Ember Wings; Storm Wings and Veil
  Wings are new.
- The grapple is **an iron tool first** and a **light tether** later (lot 7).
- Arenas: **per-kit mobility rules**, generalising `WorldRules::gliding`.
- Passage spells: the glyph casting of the spells study is not decided yet, so lot 7 ships them as
  **ether runes**. These are items with a cooldown, whose effects are written so that a glyph can
  trigger them later.

## Lots

### 1. Momentum (`Élan`)

- Persistent horizontal velocity for walkers. On the ground, friction pulls it toward the wished
  velocity (fast when slower than the input, slow when faster, so extra speed bleeds over about
  1 s). In the air it is kept, with limited air control.
- A landing keeps the horizontal velocity (today it is zeroed). Portals, knock-back and the
  glide's exit speed feed the same velocity.
- Coyote time 100 ms, jump buffer 120 ms.
- **Roll**: sneak pressed within 150 ms of a hard landing (a fall that would hurt) turns part of
  the impact into forward speed and lowers the fall damage. It gives a short roll pose.
- The current feel stays the default at walking speeds: a player who just walks must not feel any
  drift or ice.

As built: `Player::velocity`'s horizontal part is the momentum, what moves a walker beyond its
keys. The keys add what it lacks along where they lead, up to the walking speed, never more
(no stacking). On the ground, momentum up to `walking_limit` (a sprint under the player's
effects) is dropped at once, so walking is exactly as before; above it, the excess bleeds
(`GROUND_BLEED` 2.5/s plus `GROUND_BLEED_FLOOR` 2 blocks/s², about 0.9 s from twice a sprint),
brakes toward a walk the other way when the keys pull against it (`GROUND_BRAKE`), and turns to
the keys (`GROUND_STEER`). In the air it is kept whole. The timing windows are
`movement::Footwork`, in the `MovementState`. A hard landing's fall is held back for the roll
window and reported in `MovementOutcome::fallen` at its end, at the roll, or when the player
leaves the ground. Later lots that set a speed (slide, long jump, mantle, wall-kick) write it
into this velocity.

Under the gravity crystals (`shared::gravity`, on main since protocol 125): all of it runs in
`move_in_frame`, in the frame of the player's gravity, where up is +Y, so the momentum is the
velocity across the gravity, the ground that brakes it is the face the player stands on, and the
coyote time and the jump buffer count the same. The roll goes along the look turned into that
frame (`Gravity::to_local`). A turn of the gravity keeps the velocity as it is in the world (the
crystals' rule): what was a fall may become momentum along the new floor, which the ground then
bleeds as any other. A turn clears the coyote time (`Player::set_gravity`): an edge of the old
frame is no ground in the new one. A hard landing held back for a roll hurts when the turn lifts
the player off the ground, as when it leaves it.

### 2. The body

- **Slide**: sneak while sprinting on the ground. Low box (like sneaking), low friction, speeds up
  downhill (slope read from the blocks under the feet), ends below walking speed. A jump out of a
  slide is a **long jump** (+10 % speed).
- **Auto-mantle**: running or jumping into a ledge 1–2 blocks high, with room above it, climbs it
  over about 200 ms and keeps some speed. Never into a ceiling, never through a portal.
- **Wall-kick**: jump pressed in the air against a wall kicks up and away; 2 before touching the
  ground again.
- Client poses: slide, mantle, roll, wall-kick (`client/src/player/stance.rs`, `model.rs`), with
  sounds.

As built: the three moves are in `movement.rs` with their state in `Footwork` (`sliding`,
`mantle`, `kicks`, `kick_ms`, `jump_spent`). A **slide** starts when sneak is pressed by a
player who sprinted on the ground, at its speed or `SLIDE_START_BOOST` above the walking limit,
and replaces the ground's braking with `slide_on_the_ground`: `SLIDE_FRICTION` plus a floor, and
`SLIDE_DOWNHILL` times the slope read by `ground_top` (the tops of the blocks' boxes, by
sixteenths) under the feet and `SLIDE_SLOPE_PROBE` ahead; it still rubs within a step of the
ground, so that it speeds up down stairs and slabs. The keys do not walk a slider, and a slide
goes off edges where a sneak stays. It ends below the walking speed or when sneak is let go; a
jump in an input that began sliding is a long jump (`LONG_JUMP_BOOST`, not past
`LONG_JUMP_TOP_SPEED`, so that slide-jump chains do not grow for ever). The sliding body is
`SLIDE_BODY_SCALE` high, for the eyes and the camera only: the collision box is the standing
one, as a sneak's. A **mantle** (`start_mantle`) is looked for after the move of a player in the
air, along the axis it goes most along: a ledge whose top is 0 to `MANTLE_MAX_RISE` above the
feet, not a fence, with room for the standing box above the player and on the ledge, no portal
crossed or nearby, falling slower than `MANTLE_MAX_FALL_SPEED`; a jump that clears the ledge on
its own goes on, so a jump onto one block is as before. It runs `MANTLE_MS` in `climb_ledge`,
outside the rest of the simulation, and ends standing with `MANTLE_KEPT_SPEED` of the approach.
A **wall-kick** takes the press of jump (`NetworkAction::Glide`) of a player in the air out of
the coyote time, before the wings, against a side within `WALL_REACH`; for `WALL_KICK_MS` the
keys do not pull it back to the wall. The press that opened the wings or kicked is spent: it is
not buffered while it is held.

Under the gravity crystals the three moves run in the turned frame as the rest of
`move_in_frame`: the slide's slope, the ledges and the walls are read through `Turned`
(`collides`, `get_block`, and `check_collision_box` for the probes of `ground_top`), so a player
slides along a wall it stands on, mantles a ledge of that wall and kicks off the blocks around it,
along the frame's up. `Mantle::from` and `to` are points of the world (the client puts its dust
and step there), turned into the frame by `climb_ledge`; a mantle is looked for after the move,
the player turned back into the frame for it. A turn of the gravity drops a mantle under way
(`Player::set_gravity`): its rise is along the old up. The client's dust follows the player's up.

### 3. Ember Wings, flaps and thermals

- The elytra become the **Ember Wings**. Item and id migration are up to the lot: keep saves
  loading.
  - Large feathered ember wings on the player model, replacing the shells.
  - **3 flaps**: jump while gliding gives an upward-forward impulse. Charges show on the HUD and
    recharge on the ground or in a thermal.
  - **Ember dive**: fold (look steeply down) and reopen, which gives a burst of sparks and a speed
    bonus.
- **Thermals**: rising air above lava, fire, campfires/braziers and magma. A thermal is found by
  scanning at most 32 blocks under the player, from chunk data only, so the client and the server
  find the same one. It lifts gliders and recharges flaps; walkers feel nothing. Visible ember
  particles rise above strong sources.

As built: the item keeps its id (`elytra`, `ItemId::Elytra`), so saves load as they are; its names
(`item.Elytra`), the Codex and the textures make it the Ember Wings. The model
(`client/src/player/armour.rs`) is five stepped feather boxes per wing, `FEATHER_LENGTHS` long,
fanned toward the trailing edge, with an emissive texture for the tips (`EmberWings_glow.png`);
folded, the joint is scaled by `FOLDED_SCALE` so they close over the back, and a flap seen in
`Footwork::flaps` beats them (`STROKE_SECONDS`, `STROKE_SWEEP`). Textures by
`tools/assetgen/generate_ember_wings.py` (was `generate_elytra.py`). The new state is in `Footwork`:
`flaps` (spent, 0 is full), `thermal_ms`, `dive_ms` and `burst_ms`. A **flap** is the press of jump
(`NetworkAction::Glide`) of a player already gliding (`update_glide` → `flap`): it adds `FLAP_UP`
7.5 up and `FLAP_FORWARD` 5 along the look, about the prototype's 9 blocks/s, which nets about 4
blocks of height two seconds later on a level glide; the press is spent like the one that opens the
wings. The wall-kick keeps its place: it is looked for before the wings, and never while gliding.
The ground (`on_ground`) gives the flaps back. A **thermal** (`players/thermal.rs`) is looked for
only while gliding: down the feet's column and the eight around it, at most `THERMAL_SCAN_DEPTH` 32
blocks, the first block met either gives off heat (`heat_reach`: lava 32 blocks, fire and lit
campfire 24, magma 16) or stops the air; the strongest column wins. Its strength is full up to
`THERMAL_FADE` 16 blocks under the top of its reach, then fades linearly. `rise_in_thermal` adds
`THERMAL_LIFT` 14 blocks/s² times the strength, eased off as the climb nears `THERMAL_RISE` 11 times
it (over `THERMAL_EASE` 4): about 8 blocks/s up low over lava (5.5 at 20 blocks up), against the
glide's own gravity. It counts `thermal_ms` and gives a flap back each `THERMAL_RECHARGE_MS` 800.
The **ember dive** (`ember_dive`) counts `dive_ms` while the look is below `DIVE_STEEP` (60°), holds
it between 30° and 60°, and on a pull-out above `DIVE_PULL_OUT` (30°) after `DIVE_MIN_MS` 500 adds
`DIVE_BONUS` 15 % of the speed, at most `DIVE_MAX_GAIN` 6 blocks/s, horizontally along the look, and
sets `burst_ms` (`DIVE_BURST_MS`) for the client. The client (`client/src/player/embers.rs`) throws
a gold puff on a flap, sparks on a burst and off the tips while gliding, for every player from its
state, and embers over lava around the local player, sampling 4 random columns within 24 blocks
every 0.1 s. The HUD shows the flaps left as three feathers where the air's bubbles go
(`client/src/ui/hud/wings.rs`), hidden while the bubbles show. Sounds `player/wing_flap` and
`player/ember_dive` are synthesised by `tools/assetgen/generate_feature_sounds.py`.

Under the gravity crystals the wings keep the crystals' rule: they open only under
`Gravity::Down` and fold as soon as a field turns the player (`update_glide`), so there are no
flaps, no thermal and no dive under another gravity; the flaps come back on any floor, a wall's
included. Wings along a turned gravity would need a glide, a lift and thermals along an up that is
not the world's, for a body the next field may turn again: left out. The glide, the flaps and the
dive read the look turned into the frame (`Gravity::to_local`), which under `Down` is the world's,
and the thermals are scanned in the world (`Turned::map`), up the world's columns.

### 4. Chain grapple

- Iron tool (recipe in `assets/content/rustcraft/`). Use it to throw a hook along the look: a ray to
  the first solid block within 18 blocks. The hook holds on its own; held, the chain pulls the
  player in; jump lets go (grapple v2, `grapple.md`, which replaces the first version below).
- Rope constraint in the shared simulation: pendulum swing, the movement keys push the swing,
  letting go keeps the velocity (fling). The rope breaks if the block goes.
- The client draws the rope and the hook, with sounds; the item wears per throw.

As first built (the controls below are those of the first version: held to stay hooked, forward reeled in, four corners around the reticle; grapple v2 changed them, see `grapple.md`): the item is `chain_grapple` (`ItemId::ChainGrapple`, appended), 250 uses, crafted from
three iron ingots and two ropes; its texture is drawn by `tools/assetgen/generate_grapple.py` (Pixel
Perfection has no grapple). The throw and the swing are in `shared/src/players/grapple.rs`, with
the state in `Footwork`: `rope` (`Rope { anchor, block, length }`), `grapple_spent` and `throw_ms`.
`update_grapple` reads the right button (not while drawing a bow): a press with the grapple in the
hand, not flying, mounted, seated or asleep, casts `raycast_colliding` from the eyes (the body's
centre in third person) up to `GRAPPLE_REACH` 18 blocks to the first block with a hitbox; the hook
catches at once on the hit point, the chain as long as the distance (at least `ROPE_MIN_LENGTH`
1.5), and the wings fold. A miss spends the press until the button is let go, and `throw_ms`
(`GRAPPLE_THROW_MS` 250) lets the client show the throw. The chain is a distance constraint: before
the move, `hold_rope` caps the outward speed so the player ends within the length (pulling back at
most `ROPE_MAX_PULL` 12 blocks/s); after it, `tighten_rope` projects the player back on the sphere
when that collides with nothing and moves less than half a block, and takes away what is left of
the outward speed. So the swing is a pendulum that keeps its energy and never gains, and letting
go keeps the velocity. Forward reels in at `ROPE_REEL` 8 blocks/s to 1.5; in the air the strafe
keys pump along the right of the look at `GRAPPLE_PUMP` 6 blocks/s², and the walk does nothing
else. Collisions still apply; a hooked player neither wall-kicks nor opens the wings, but opens
them as soon as it lets go. The chain is let go when the button is released, the item leaves the
hand, the block goes or loses its hitbox (an unloaded chunk counts), on death, a mount, a seat, a
bed, creative flight, a portal and a mantle. Landing hurts by the speed of the impact
(`impact_height`), as with the wings, and `fall_distance` follows the falling speed while hooked.
The server wears the grapple a point for each hook that catches (`MovementOutcome::hooked` →
`ActionsOutcome::hooked`), and `WorldRules::grappling` (a gamerule, on by default) forbids it,
through `Player::grappling_forbidden` as with gliding (lot 6 generalises it into per-kit move
rules).
Since the accessories (`accessories.md`, lot A4), the grapple is worn in the active slot and
thrown by its key (`NetworkAction::UseAccessory`, V by default), not by the right button with it
in hand: a press throws, and taking it out of the slot
lets go (in v2 the hook holds on its own, held pulls, jump lets go); `Player::may(AccessoryMove::Grapple)` gates it. Neither it nor the tether wears any
more (no durability, no `hooked` outcome).
The client (`client/src/player/grapple.rs`) draws for every player a chain of links turned a
quarter from each other from the hand to the hook, sagging by its slack (a parabola, at most 3
blocks), the hook flying out over 0.12 s and a miss going out and falling back; it raises the
right arm toward the hook (`Motion::reach`) in third person and holds the item up
(`hold_the_chain`) in first person. A mark on the point where the hook would catch, with its distance
(`client/src/ui/hud/grapple_hint.rs`), replaced the four corners of the first version. Sounds `player/grapple_throw`,
`grapple_hook`, `grapple_reel` (a click every 0.6 blocks reeled) and `grapple_release` are
synthesised by `tools/assetgen/generate_feature_sounds.py`.

Under the gravity crystals the hook is thrown and holds in the world: `update_grapple` runs
before `move_in_frame` turns the player into its frame, from the eyes along the look as ever,
and `Rope::anchor` and `block` stay points of the world. The chain works in the frame: the
anchor turns into it and back with the position and the velocity (`Turned::enter` and `leave`),
so `reel`, `pump` (the strafe keys along the right of the look turned into the frame),
`hold_rope` and `tighten_rope` (through `Turned::collides`) swing a player on a wall or a ceiling
under its hook toward its own floor, exactly as under `Down` (a test runs one swing under the six
gravities and finds the same path in each frame). The fall a chain counts is along the gravity. A
turn of the gravity keeps the chain: the re-anchored body is pulled back within it by
`hold_rope` and `tighten_rope`. The client sags the chain toward the player's gravity and
reaches the arm up it in the frame of the body.

### 5. A world that carries

- **Bounce mushroom**: a giant jungle mushroom block (worldgen in jungles, plantable). Landing on
  it launches about 14 blocks up, higher with the impact speed. Sneaking on it cancels the bounce.
- **Ziplines**: a zipline post block and a cable placed between two posts (up to about 48 blocks,
  in line of sight). Use the cable to hang with a pulley and slide along it by gravity, keeping
  momentum. The server stores the segments, like rails.

As built: the blocks are data (`assets/content/rustcraft/ziplines.ron`) with engine ids
(`BlockId::BounceMushroomCap`, `BounceMushroomStem`, `ZiplinePost`, `ItemId::ZiplineCable`),
textures from Pixel Perfection (the red mushroom block, its stem and inside, the iron chain).

The **bounce mushroom** is a block flag, `bounce` (`BlockFlags::BOUNCE`, `BlockId::bounces`),
so any block may bounce. In `move_in_frame`, a landing (`landed`) on a block that bounces
(`lands_on`, the cushion's probe of the cells under the feet) takes the fall whole, and a player
not sneaking is thrown back up (`bounce`) to `BOUNCE_HEIGHT` 14 blocks plus `BOUNCE_GAIN` 0.5 per
block fallen, at most `BOUNCE_MAX_HEIGHT` 24: the blocks fallen are the impact (a glider's is the
height of its speed, `impact_height`), so bounces in a row grow to 24 and stay. The velocity across
is kept, the ground does not brake it (the player is off it in the same input), and a glider keeps
its wings open. Sneaking lands on the cap softly: the cap is spongy, it never hurts. It runs in the
frame of the gravity, so a bounce goes along the player's up under the crystals, with nothing to
add (a test bounces under the six gravities to the same height). `Footwork::bounce_ms`
(`BOUNCE_SHOW_MS`) lets the client puff spores and play `player/bounce` for every player; there is
no squash. The worldgen grows them as a tree of the jungle (`Tree::BounceMushroom`, last on the
tree roll at 0.15 % of the columns, so no other tree grows less): a stem of 3 to 5 under a 5 × 5
cap without its corners and a 3 × 3 over it (`jungle::bounce_mushroom_blocks`); its blocks rank
under the logs and over the leaves (`precedence`). Not planted: a cap or a stem broken drops
itself, and a cap placed anywhere bounces.

The **ziplines** are cables between two posts (`world::zipline::Zipline`, its posts ordered),
which the world holds as it holds the portals, whole and whatever chunks are loaded
(`ChunkMap::ziplines`, a sorted `Ziplines`). A cable is tied `ZIPLINE_TIE_HEIGHT` up its post, a thin
oak one. A zipline cable used on a post keeps it (`Player::cable_from`, not saved), and used
on a second one strings them (`players::blocks::string_cable`) when `zipline::may_link` allows it:
both posts, 3 to `ZIPLINE_REACH` 48 blocks apart from tie to tie, not already linked, and in sight
(`in_sight`: boxes of 0.1 along the line, every one free of a block with a hitbox but the two
posts). It takes one cable. A refusal keeps the post aimed at as the first of the next cable; the
press is spent either way. The server saves them in `world.ron` (`WorldMeta::ziplines`, missing
from the older worlds, which an older game leaves out: no version bump), takes away those whose
post is no post any more after the blocks of the tick changed (`server::world::ziplines`, as the
portals: a post whose chunk is unloaded stays) and drops a cable for each, and tells every client
all of them when they changed and at the join (`ServerToClientMessage::Ziplines`); a client
predicts the cable its player strings until then.

Riding is in `players::zipline`, run by `simulate_player_movement` after the crystals and before
`move_in_frame`, which it replaces while the player hangs. No pulley item: a press of use that
no block took (`place_wait_ms`) and no grapple threw (`grapple_spent`, which it spends) catches
the cable nearest the hands within `ZIP_GRAB` 1.6, outside `ZIPLINE_END_CLEAR` 0.8 of the posts;
the body hangs `hang_depth` under it, its hands `ZIP_HANDS_ABOVE_HEAD` 0.3 over the head. The state
is `Footwork::zip` (`Zip { line, along, speed }`), so the client predicts it from the
`MovementState`. Catching takes the velocity along the cable (lot 1's momentum, a glide's or a
swing's). Each input the gravity along the cable (`-GRAVITY` times the down of the player along
it) and the hands (`ZIP_NUDGE` 3 blocks/s², forward and back the way the look goes along the
cable, up to `ZIP_HAND_SPEED` 4) speed it, and the pulley (`ZIP_ROLL` 1 blocks/s²) and the air
(`ZIP_DRAG` 4 %/s) brake it; the brake holds a rider still when it is more than the rest, so a
cable under about 2° holds a rider, and a 10° one of 48 blocks brings it to about 19 blocks/s
(`ZIP_TOP_SPEED` 30 at most). It stops at the ends and against a block. A press of jump
(`NetworkAction::Glide`, which may open the wings in the same input) or sneak lets go
(`let_go`): the velocity of the slide is kept, and the fall counts from the speed down, as off a
chain. The cable gone, creative flight, `/gamerule ziplining false` (`WorldRules::ziplining`,
through `Player::ziplining_forbidden` in the `MovementState`, as the grapple's; lot 6 folds it
into the kits' rules) let go too, and death, a seat, a bed and a mount drop it. Under the
crystals it runs in the world: the rider hangs along its own up and its gravity pulls it along the
cable; a turn of the gravity lets go (`Player::set_gravity`), as the body would land on the other
side of the cable.

The client (`client/src/player/zipline.rs`) draws every cable in thin iron pieces, sagging
`SAG_PER_BLOCK` of its span (at most `MOST_SAG` 0.7) between the posts and the hands of its
riders, through which it runs taut; it raises the right arm of a rider to the cable (`Motion::reach`,
the grapple's), and plays the loop `player/zipline_whirr` for the local rider, louder and faster
with its speed (`client/src/audio/zipline.rs`). Sounds by `tools/assetgen/generate_feature_sounds.py`.
A refused cable says nothing yet; the Codex gives the rules.

### 6. Wind rivers, Storm Wings, Veil Wings, rules

- **Wind rivers**: long tubes of moving air high in the sky, placed by the world seed and fixed,
  so they stay deterministic. Inside, gliders are pushed along the axis. They are drawn as flowing
  streaks.
- **Storm Wings**: recharge in thunderstorms (weather state). A full charge gives a **dash**, a
  fast straight burst. Obtained by surviving a lightning strike while gliding.
- **Veil Wings**: more lift and more drag, a low top speed, hover and slow spiral descent. Found in
  the Abyss.
- **Mobility rules**: `WorldRules` gains one switch per family (momentum extras, wall-kick,
  grapple, flaps, wings, blink…), sent like `gliding`. Le Brasier kits set them, and the wasm mod
  API exposes them.

As built: the wind rivers are `shared::world::wind`, a pure function of the seed: the sky is cut
into regions of `REGION` 512 blocks, each holding one or two rivers (`WindRivers::in_region`), a
chain of `SEGMENTS` 6 straight pieces of `SEGMENT_LENGTH` 40 blocks, each turned up to about 19°
(`TURN`) and climbing up to 3 blocks from the one before, between `RIVER_LOW` 176 and
`RIVER_HIGH` 216 (the clouds are at 192), `RADIUS_MIN` 5 to `RADIUS_MAX` 8 blocks across. A
river starts 64 blocks inside its region, so it reaches no region but the next ones: a lookup
(`WindRivers::draught_at`) returns at once out of the band of heights, else tests at most the
rivers of the four regions around, each by its box first, then its six capsules. The numbers come
from splitmix64 on the seed and the region, the geometry from arithmetic and square roots, as the
rest of the simulation. The seed reaches the simulation through `ChunkMap::wind_rivers`, which the
server (`init.rs`) and the client (from `AuthRegisterResponse::seed`, which it already had) set
from `WorldGenSettings::wind_rivers`: every world type but `Void`, so the maps of the official
network, made in void worlds, have none. The Abyss is no dimension but a region of the
overworld, under its surface: its sky has rivers as any other, and nothing below the surface
does; the Veil Wings are its way down. There is no other dimension. The push
(`wings::ride_wind`) is for gliders only, so walkers and fallers are not even looked up: toward
`WIND_SPEED` 18 blocks/s along the axis at `WIND_GRIP` 1.6/s, a lift of what the wings do not
bear at the horizon (`-GRAVITY * (1 - lift)`, so a level glide holds its height), and a pull of
`WIND_CENTRING` 1.2/s toward the axis across it, all by the strength of the air (1 inside, fading
over the 2 blocks inside the edge and the 12 from the ends). It runs after the glide, the
thermal and the dive, so a Veil glider, capped at 14 blocks/s by its glide each input, gains
little from a river. The client (`client/src/world/wind_rivers.rs`) draws each river within 384
blocks as two static meshes, 18 thin ribbons near and 6 broad ones far, swapped by
`VisibilityRange` at 160 blocks, each ribbon at its own place across the axis, turning slowly
about it, with a dashed texture that one shared additive material slides along at the speed of
the wind (`uv_transform`), so no vertex changes after the spawn; the rivers are looked up again
each 32 blocks the camera goes. The roar (`player/wind_river`, a loop) plays while the local
player is in one, by its strength (`client/src/audio/glide.rs`).

The species of wings are `players::wings::WingKind`, from the item worn in the back slot since
the accessories (`Inventory::wings`, [`accessories.md`](accessories.md); they were worn in the
chest slot, and wore out): `Elytra` (Ember), `StormWings` and
`VeilWings`, two engine items appended (`emberforged.ron`). Each has a `Glide`, the constants of
the glide that were `GLIDE_*` in `movement.rs`: Ember and Storm share `EMBER_GLIDE`, Minecraft's;
`VEIL_GLIDE` has `lift` 0.9 (0.75), `drag` 0.3 (0.2), `steer` 3 (2), `top_speed` 14 blocks/s
across and `max_sink` 6 blocks/s: at the horizon it sinks about 1.25 blocks/s at about 8 (a
block for 6.7 against the Ember Wings' 10 at 30), and looking straight down it falls no faster
than 6, so a glider circling with the tighter turn spirals slowly down a shaft. The Veil Wings
do not flap nor dive (`WingKind::flaps`): a press of jump while gliding on them does nothing, and
jump held, not the press that opened them (`Footwork::jump_spent`), hovers (`wings::hover`): the
sink eases to `VEIL_HOVER_SINK` 0.5 at `VEIL_HOVER_GRIP` 6/s and the speed across is braked by
`VEIL_HOVER_BRAKE` 1.5/s, for `VEIL_HOVER_MS` 3000 in all (`Footwork::hover_ms`), given back on
the ground and, as fast as it is spent, in a thermal. The Storm Wings' charge,
`Footwork::storm_charge_ms`, fills by the ms of input while worn and `Player::in_storm`, gliding
or not, full at `STORM_CHARGE_MS` 8000. `Player::in_storm` is set by the server before each
input from its weather (thunder), as the rules, and is in the `MovementState`. A press of sneak
(`Footwork::sneak_held`, as sneaking is off while gliding) by a glider on a full charge dashes
(`wings::storm_dash`): the velocity goes along the look at `STORM_DASH_SPEED` 36 blocks/s (or its
speed along the look, if more), held as it is, without gravity nor glide, for `STORM_DASH_MS` 300
(`Footwork::dash_ms`, about 11 blocks), and the charge is spent whole. A wall hit during a dash
hurts as any glider's crash.

The Storm Wings are obtained by surviving a lightning strike while gliding on the Ember Wings:
the wings transform (no drop), which keeps their enchantments and leaves nothing on the
ground to lose in mid-air. Lightning hurt no one before; now `server/src/world/weather.rs`, when
a strike is due, picks a player that `may_be_struck` (gliding on the Ember Wings with nothing
over its head) one time in four (`GLIDER_STRIKE_CHANCE`): with a strike every 3 to 15 s, about one
a minute of storm. The bolt falls at the player, burns it for `STRIKE_DAMAGE` 4 (a fire damage,
which a fire-proof suit wards off), and if it lives, `strike_glider` turns the item into
`StormWings` with its charge full; the client hears the charge's zap. The Veil Wings are found in
the Abyss: the Abyss pack has no chest, so the Old One (`abyss_matriarch`, its precipice's great
flyer) drops them one time in three (`Chance(0.35)` in `abyss.ron`); without the pack they are
in the creative catalog only. They are not repaired: no wings wear since the accessories. The
models (`armour::wing_look`) keep the feathers of the Ember Wings, with their own textures from
`generate_ember_wings.py`:
dark slate veined with cyan lightning that glows (emissive 3.5), and a pale lavender membrane of
alpha 140 to 215 drawn blended. The HUD's feathers show the hover left in thirds for the Veil
Wings, and a bolt, lit on a full charge, beside them for the Storm Wings. Sounds
`player/storm_dash`, `storm_charged`, `veil_hover` (looped while hovering) and `wind_river` are
synthesised by `generate_feature_sounds.py`.

The rules of the moves are ten `WorldRules`, one per family, each a name of `/gamerule` and of
the mods' `rules::set`: `sliding` (slide, long jump, roll), `mantling`, `wall_kicking`, `gliding`,
`flapping` (the flaps, the dash, the hover), `grappling`, `ziplining`, `bouncing`, `blinking`
(lot 7) and `climbing` (lot 8). The older names are kept. `WorldRules::forbidden_moves` turns them into
`ForbiddenMoves`, which the server sets on each player before each input
(`Player::forbidden_moves`, replacing `gliding_forbidden`, `grappling_forbidden` and
`ziplining_forbidden`) and which is in the `MovementState`, so the client's prediction forbids
the same. Off, `sliding` starts no slide (so no long jump) and a hard landing hurts at once with
no roll; `mantling` starts no mantle; `wall_kicking` gives no kick; `flapping` gives no flap,
dash nor hover (the wings still glide, and the thermals still lift); `bouncing` lands softly on a
cap, as a sneak would. The mod API has the names in `rules::MOVES` (`crates/modapi`) and in its
WIT doc. The kits of Le Brasier (`games/*/mod/gameplay`, `Game::setup`) set theirs:

| Kit | Loadout lent, locked | sliding | mantling | wall_kicking | gliding | flapping | grappling | ziplining | bouncing | blinking | climbing |
|---|---|---|---|---|---|---|---|---|---|---|---|
| The Cage (`arena`), Bed Wars | knee pads, slide greaves | on | off | off | off | off | off | off | off | off | off |
| The Pass (`pass`) | slide greaves | on | off | off | off | off | off | off | off | off | off |
| The Maze (`course`) | none | off | off | off | off | off | off | off | on | off | off |
| The Wall, Collapse (`floor`) | knee pads, slide greaves | on | off | off | off | off | off | off | on | off | off |
| The Descent, Replica, the lobby | the player's own, unlocked (the lobby's École lends its own) | on | on | on | on | on | on | on | on | on | on |

Since the accessories (`accessories.md`, lot A6) a move needs both an accessory that grants it
and a rule that allows it: each kit lends a fixed loadout, its accessory slots locked until the
player leaves (`Settings::loadout`, `docs/MINIGAMES.md`), and keeps its rules as the lock
behind it. The Skyway lends the accessories of the body with the kit of each checkpoint.

The PvP games over the void decide by knocking a player off: a ledge caught, a wall kicked,
wings or a hook would save it, and a bounce would fling it; the slide is the same for all. The
Maze's jumps are made for a plain jump: a mantle climbs its two-block walls, a long jump clears
its gaps, a kick its shafts. The Wall is beaten through its holes, which a mantle or a kick
would climb over, and Collapse's floors would be climbed back to. The Descent is made for every move
(the Veil Wings among them), and Replica and the lobby have nothing a move would spoil.

### 7. Passage spells (ether runes) and the light tether

- **Rune of the ether step**: blink 5 blocks along the look, stopping before solid blocks, keeping
  the velocity, cooldown 1.2 s, with afterimages.
- **Rune of the rising column**: a temporary thermal at the feet for a few seconds, for everyone
  in it.
- **Rune of the ether bridge**: while sprinting over the void, each step lays an ephemeral light
  slab that fades behind the player. The server places and removes them.
- **Light tether**: the grapple's later tier, with a longer reach (28), the same rules and the same pull.

As built: the runes are tools of data (`assets/content/rustcraft/runes.ron`) with engine ids
(`ItemId::EtherStepRune`, `RisingColumnRune`, `EtherBridgeRune`, `LightTether`, appended), each a
stone tablet with a glyph drawn by `tools/assetgen/generate_ether.py`. The resource is the ether shard
(`ether_shard`), two from four crystal shards (the crystal caves' glowcrystal) round a feather;
a rune is three shards over a feather (step), a campfire (column) or glass (bridge) on stone,
the tether four shards round a chain grapple. A cast wears the rune a point: 160 steps, 48
columns, 48 bridges. Each effect is its own function of `shared::players::ether` that a glyph of
the spells study can call (`blink`, `rising_column`, `open_bridge`); `cast_rune` is the item's
path to them: a press of the right button (not held: `Ether::spent`), the rune in hand, no
place wait, not flying, `ForbiddenMoves::blinking` off, not mantling. A rune rests
(`Ether::cooldown_ms`, one per rune) only when its effect happened. All of it is in
`Footwork::ether`, so the `MovementState` carries it and the client predicts it.
Since the accessories (lot A4), a rune is worn in the active slot and cast by a press of its key
(`NetworkAction::UseAccessory`), gated by `Player::may` (`Rune::granted`: Blink, RisingColumn,
EtherBridge); the place wait no longer matters, and no cast wears the rune. A rune or a grapple
used in the hand goes to its slot when it is free.

- **Ether step** (`blink`): sweeps the body's box along the look in steps of `BLINK_SWEEP_STEP`
  0.25 up to `BLINK_RANGE` 5, stopping at the last free step before a block, an unloaded chunk or
  a portal's plane (`Turned::portals`, `crossed_by`); less than `BLINK_MIN` 0.5 is no cast. The
  velocity is kept, the rope let go, a step down counts in the fall. It runs in the turned frame
  (`Turned`), so it works under any gravity. `BLINK_COOLDOWN_MS` 1200. `Ether::blink` keeps the
  path (world points) for `BLINK_SHOW_MS` 400, which the client draws as afterimages.
- **Rising column** (`rising_column`): an `EtherColumn` at the feet for `COLUMN_MS` 6000,
  `COLUMN_RADIUS` 2 across and `COLUMN_HEIGHT` 20 high, fading over its top `COLUMN_FADE` 4; rest
  `COLUMN_COOLDOWN_MS` 10 000. The columns are in the `ChunkMap` (`EtherColumns`), so the
  movement reads them like the blocks: a glider takes the strongest of a thermal and a column
  (`rise_in_thermal`, which gives flaps back as a thermal does); a walker is carried
  (`levitate`): half the gravity taken back, the vertical speed eased toward `COLUMN_RISE` 6
  times the strength, or down at `COLUMN_SINK` 2 while sneaking, at `COLUMN_GRIP` 5/s, the fall
  forgotten. The server raises the column the input cast (`ActionsOutcome::cast`), counts it down
  by its ticks (`server/src/world/ether.rs`) and sends every column when one is raised or runs
  out (`ServerToClientMessage::EtherColumns`, and at a join). The client raises its own at once
  in its prediction, counts them down by its frames, and takes the server's when they come. A
  column lifts its caster only from the input after the cast (`EtherColumn::cast_ms`), so a
  replay of the casting input is not lifted by the column it raises.
- **Ether bridge** (`open_bridge`, `lay_bridge`): opens `Ether::bridge` for `BRIDGE_MS` 5000 at
  the level under the feet; rest `BRIDGE_COOLDOWN_MS` 8000. Before each input of a player whose
  bridge is open, `lay_bridge` lays an `EtherSlab` block in every empty cell at that level under
  the columns its box stands over, when its feet are at the top of that level or have just fallen
  through it in this input (`BRIDGE_CATCH` 0.1 plus the fall of the input), or refreshes the
  slab already there. Each slab lasts `BRIDGE_SLAB_MS` 3000 after it was last stood on
  (`ChunkMap::ether_slabs`). The slab is a block of its own (`ether_slab`, the top 3/16 of a
  cell, light 10), without hardness (never mined, even in Creative), dropping nothing, its item
  placing nothing and given by no pick block; the saves strip it (`without_ether_slabs`).
  Prediction: the server lays them in `simulate_player_actions` before the move; the client lays
  them before its predicted move and before each input it replays, and takes them away by its
  own count, so it never stands on air the server has a slab in. A slab the client laid and the
  server did not (a misprediction) goes when its count runs out, or when the server's block
  update says the cell is empty. Under a turned gravity, neither the column nor the bridge is
  cast (they stand along the world's up), and the rune does not rest.
- **Light tether**: `GrappleTier` (`shared::players::grapple`) gives each grapple its reach and
  reach: the chain `GRAPPLE_REACH` 18, the tether `TETHER_REACH` 28 (the first version also gave
  them a reel, 8 and 14 blocks/s; v2 pulls at the same speed for both), 400 uses. `Rope::light` says which tier holds the rope (a grapple of
  the other tier taken in hand lets it go). The client draws a light rope as a straight emissive
  beam with a glowing tip instead of the links and the hook.

The client (`client/src/player/ether.rs`) leaves five afterimages, teal body boxes along the
path of a blink that thin away (the furthest last longest), draws each column as an open pale
cylinder, its vertices' colours fading toward its top, with motes rising in it, and puffs sparks
from a slab that fades. Sounds `player/ether_step`, `rising_column`, `ether_bridge` and
`ether_slab_fade` are synthesised by `generate_feature_sounds.py`. `/gamerule blinking false`
turns all three runes off; a column or a bridge already cast runs its course.

### 8. Ice axes and the tamed wyvern

- **Ice axes**: held in both hands, any solid wall can be climbed, at the cost of a stamina gauge
  (HUD). It is a variant of the ladder code. Made for the Abyss.
- **Tamed wyvern** (Abyss pack): the pack's wyverns can be tamed and ridden. `riding` gains a
  flying mount: endless flaps, a passenger seat, climbing. The mod exposes the taming through the
  mod API.

As built, the ice axes (`shared::players::ice_axes`): the ice axe is a tool of data
(`assets/content/rustcraft/tools.ron`, 250 uses, engine id `ItemId::IceAxe`, appended), two iron
ingots over a stick over leather (the pick and the adze on a shaft, a wrist loop), its texture
drawn by `tools/assetgen/generate_ice_axe.py` (Pixel Perfection has none). One item, needed in both
hands: the main hand and the off hand (`holds_ice_axes`). `climb_wall` runs in `move_in_frame`
after the mantle and before the wall-kick, in the frame of the gravity (`Turned`), so it works
under a crystal's pull; `Player::set_gravity` lets go. A player on foot, not flying, gliding,
in a liquid, on a rope or a ladder, not mantling, with `ForbiddenMoves::climbing` off, catches
the wall its keys press into (the horizontal axis they lead along most, touched within
`WALL_REACH`, the wall-kick's test, never a portal's cells), on the ground or in the air, when it
has stamina and did not just kick (`kick_ms` 0). The state is `Footwork::cling` (`Cling`: the
wall's axis, the slip and bite timers), `Footwork::climb_spent_ms` and `Footwork::bites`
(wrapping), all in the `MovementState`, so the client predicts the climb. On the wall: forward
`CLIMB_UP_SPEED` 2, back `CLIMB_DOWN_SPEED` 3, the strafe keys `CLIMB_SIDE_SPEED` 1.5 along it
(to the right of a player facing it), sneak or no key still; the fall is forgotten, the slide,
the coyote time and the kicks reset. Jump (`NetworkAction::Glide`, the press) kicks off with
`wall_kick` away from it, whatever the kicks spent, and the next wall, behind in a chimney, is
caught once `kick_ms` runs out. Moving up into the top of the wall starts a mantle onto it (if
`mantling` is on). Stamina: `CLIMB_STAMINA_MS` 10 000 of moving (20 blocks up), holding still
spends `1/CLIMB_HOLD_SHARE` 1/4 as much (40 s), and only the ground gives it back,
`CLIMB_REFILL` 5 times as fast (2 s). Empty, the axes slip down at `CLIMB_SLIP_SPEED` 1 for
`CLIMB_SLIP_MS` 1500, then let go, and catch nothing until the ground. Standing on the ground
without climbing lets go too. A bite is one on the catch and one every `CLIMB_BITE_MS` 500 of
moving (since the accessories the bites wear nothing: the counter only drives the client's chocks
and chips). The numbers keep
a climb shorter than the Abyss's walls (a ledge to rest on every 20 blocks, the brackets) and
slower than a ladder (3 up), and give a hang long enough to look around or wait.
Since the accessories (lot A4), the ice axes are one accessory worn in an open passive slot,
hung at the back of the belt on the model, not two items held in both hands:
`Player::may(AccessoryMove::Climb)` replaces `holds_ice_axes` and `ForbiddenMoves::climbing`,
and they never wear. Since lot A5, the axes always worn, the catch is in the air only, jump held
(`JumpOrFlyUp`): walking into a wall on the ground catches nothing, so they no longer catch one by
accident. A jump into a wall, the key kept down, catches it on the way up; a press of jump in the
air into a wall catches it and kicks off at once, as the old catch and kick did on two inputs, so
the Skyway's chimney kicks keep their pace. On the wall, nothing changed.

The client poses the climber (`model.rs`): facing the wall, leaning into it, both arms up, the
arm of the last bite higher and its knee lower (`Motion::climbing`). Each bite chocks
(`player/axe_bite`) and throws chips off the wall (`dust.rs`), for every player drawn. The
stamina gauge (`ui/hud/stamina.rs`) sits over the right of the hotbar above the wings' feathers,
amber, red under a quarter, shown while clinging and until full. `/gamerule climbing false`
lets go and catches nothing; every kit of the official network but the Descent, Replica and the
lobby turns it off.

As built, the tamed wyvern: a pack kind may be a flying mount, `mount: true` on a `Flyer`
(`MobDef::mount`, `MobProps::mount`, `MobKind::is_flying_mount`); the Abyss's `abyss_wyvern` is.
The mod API gains `mobs::tame(mob, Option<player>)` and `mobs::owner(mob)` (the owner is the
engine's `ServerMob::owner`, a name, saved with the mob and sent to the clients, which burst
hearts over a pack kind tamed as over an animal) and `players::held(player)`; adding functions
keeps the older mods loading. Untaming gets the riders off. The Abyss's gameplay
(`assets/content/abyss/mod/gameplay`) registers its wyvern with `on_use_mob`: a wild one held a
lantern fruit eats it (taken, a cry, "n/3" on the action bar), the third tames it for the feeder
(`TAME_FEEDS` 3, the pack's own fruit, from the giants' crowns). The counts are in memory only:
the mod's saved state is postcard, which a new field would break, so a restart starts them
again; the owner is the engine's and is saved. A tamed wyvern is out of the life of the
precipice: `think` tells it `Stand`, so it hovers where it was left. A right click on it calls
`mobs::ride`: its owner takes seat 0, the reins, anyone else seat 1; a wild one seats no one.

Riding (`shared::players::riding`, `Riding::flyer`, `flier`): the driver's input moves the
mount's box in the shared simulation, as a horse's (client-predicted, the server repeating it and
putting the mob where its rider's input left it, `server/src/mob/riding.rs`), so a flight feels
as a walk does, with no latency of its own; the passenger is carried by the server and sees its
seat with the usual interpolation. In the air: the heading follows the look; with forward held
the wished velocity is the look times `FLIGHT_SPEED` 12 across, and up the look's pitch times it
held to `FLIGHT_CLIMB` 4 up and `FLIGHT_DIVE` 20 down; sneak wishes `FLIGHT_DESCEND` 8 down;
otherwise it sinks at `FLIGHT_SINK` 2 and slows; the velocity eases to the wish at `FLIGHT_GRIP`
1.5/s across and 3/s up and down, a heavy beast that banks wide. Jump held beats the wings every
`WINGBEAT_MS` 400: `WINGBEAT_LIFT` 7 up added to the climb (endless: no stamina, a ride is a
journey, and the wingbeat's cooldown already keeps it from being a lift). On the ground it walks
like a horse at `FLIGHT_WALK` 4 and a beat takes off. Landing hurts neither (the mount carries).
Sneak dismounts only on the ground, or a passenger; the driver comes down first. The seats sit on
its back, the driver over the shoulders and the passenger behind. The move rule for mounts is
`flapping`: off, no wingbeat, so a wyvern glides down and walks, which keeps it out of the games
that forbid flight without a rule of its own. The client hears each beat of the local rider's
mount (`Riding::beats`, `player/mount_wingbeat`), plays the wyvern's Walk clip while ridden in
the air and Idle when it stands, and the mount line tells the driver how to fly. No saddle is
drawn: the wyvern's model has none and a mod cannot add one cheaply.
