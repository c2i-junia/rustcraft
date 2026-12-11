# Space, wave 3: Living

Status: built (tracks S, R and lot 5), 2026-12-11, on feat/space-living; not merged.

The third wave of the space extension studied in "Franchir la Voûte" (French artifact:
https://claude.ai/artifact/YbJtJqqEpBXv3RQgZ1MBxG), after wave 1, Floating
(`docs/rfcs/space-floating.md`), and wave 2, Rising (`docs/rfcs/space-rising.md`), both merged.
The owner's decisions D1–D8 of the study still hold. Those this wave rests on:

- D3, flight: momentum and dampeners, bodies that do not move, a speed cap of 60 blocks/s.
- D4, survival: air, a suit and sealed rooms, and a world rule `vacuum` that turns all of it
  off. No power, temperature nor radiation.
- D7, gravity aboard: in the Void a ship has no gravity of its own (a crystal under its floor
  gives some, in a later wave).

Wave 2 made space a place one can go to and see, in Creative. This wave makes it a place one
can **live in, in survival**: build a first rocket on the ground, fly it up through the Voûte,
land on the Pâle, and set up a first base there.

1. **The air** thins with height. Above y 1 005 nobody breathes the open air: the air bar runs
   out, then the player suffocates.
2. **The suit** (four armour pieces) carries a bottle of five minutes of air, refilled wherever
   the air can be breathed.
3. **Sealed rooms**: a room closed on every side, up to 4 096 cells, holds air. An **air
   generator** burning ice fills it. A breach empties it with a hiss. A **pump** driven by the
   signal moves air from one room to another: with two doors, that makes an **airlock**.
4. Living up there: crops grow only in air (the **greenhouse**: farmland under glass and a
   lantern), a bed works only in air, and a **respawn beacon** keeps one's respawn point.
5. **Ships** are vehicles that leave the ground. A vehicle feels the vault and the bodies, the
   air under it carries its wings, propellers, balloons and air thrusters, and nothing does in
   the Void. New parts: the **rocket nozzle** burning **ergol** (distilled at the **still**)
   from **ergol tanks**, the sealed **cockpit**, the **magnetic landing gear** and the
   **parachute**. The Codex gives the plan of a first rocket that flies, **the Sparrow**
   (fr « le Moineau »).

Rich asteroids, the drill, stations, docking, derelicts, the comet and Rouille are wave 4.

## Goals, non-goals, anti-goals

Goals: in a survival world with Space, a player can craft a suit and the parts of a rocket from
what the ground gives; build the Sparrow from its plan, fill it with ergol, and fly it up; feel
the air thin and the wings stop carrying; float with momentum and dampeners through the Void;
reach the Pâle, land on one of its faces and stay there, held by the landing gear; walk out in
the suit with the bottle running down; build a room of regolith and glass, light a generator,
take off the helmet; grow wheat in it; set the beacon; come back down under the parachute.

Non-goals: wave 4 (rich asteroids, the drill, the hold, stations, docking connectors,
derelicts, the comet, Rouille, the ether thruster); gravity aboard a ship; meteorites and
shooting stars; mobs of space; power, temperature, radiation; players pushed by a breach;
pressure and air shown cell by cell; a crystal's gravity on a grid.

Anti-goals:

- anything changing under y 1 005 for a player who never goes up (every vehicle flies as
  today under y 400, air or not);
- a player killed by the air without warning (the bar shows, the suit's gauge shows, a sound
  warns);
- a client and a server that disagree on a vehicle's or a player's motion (rubber-banding);
- a room check that costs the server a frame (rooms are found on change, never every tick);
- a rocket that cannot be built in survival before one has been to space (every recipe from
  the ground);
- tests frozen on today's numbers.

## 1. The air

The air thins with the weight: its density at the height `y` is `Vault::air_at(y)`, the share
of the weight there (`docs/rfcs/space-rising.md`, 1), and below `BREATHABLE_AIR` (0.55) it
cannot be breathed. With the vault of Space that is above y 1 005. Without a vault (every world
without Space, every game of the network) the air is whole everywhere. `ChunkMap::air_at(y)`
and `ChunkMap::breathable_air_at(y)` give it (shared, done with this design). A body's field
gives no air: the Pâle is in the Void, so it has none. The islets of wave 1, low in the sky,
have the world's.

A player breathes when its eyes are not in a liquid and either the rule `vacuum` is off, or
the open air at the eyes can be breathed, or the eyes are in a pressurised room (3), or it sits
in a sealed cockpit (5). Else it does not breathe: the air bar (`players::air`, 15 s) runs out,
and then it takes the drowning damage, with its own death cause, "suffocated in the void". A
Creative player never runs out, as today under water. The server computes it, as it computes
`eyes_in_liquid` today (`simulation::breathe_system`); the client only draws the bar.

The rule `vacuum` (a world rule, on by default) belongs to a new module of the core pack,
`rustcraft:space_living` ("Living in space"), which also holds the blocks and items of this
wave (`space_living.ron`). Off, the air is breathed everywhere, the generator still fills, and
the bed works anywhere: for Creative builders and for the network's games.

## 2. The suit

Four armour pieces, worn in the armour slots: the **space helmet**, the **space suit**, the
**space trousers** and the **space boots** (fr casque, combinaison, pantalon et bottes
spatiales). Each is weaker than iron as armour. The four worn together make a suit, as the
emberforged suit (`Inventory::wears_emberforged_suit`): the suit carries a **bottle** of air.

- `Player::bottle`, in ticks, at most `MAX_BOTTLE` (5 minutes). Saved with the player, sent to
  its own client.
- A suited player who cannot breathe draws on the bottle, a tick of it each tick, and keeps its
  air bar full while the bottle lasts. Empty, the air bar runs out as without a suit.
- Where it can breathe, the bottle fills back quickly (a full bottle in about 10 s).
- Taking a piece off keeps the bottle as it is, a piece back on gives it back.
- The HUD shows the bottle as a gauge beside the air bar when a suit is worn and the bottle is
  not full (as the jetpack's fuel gauge, `client/src/ui/hud/jetpack_fuel.rs`). Under a quarter
  it turns warning, and a soft alarm sounds once.

The recipes take iron, glass, leather or wool and copper: what the ground gives. The textures
are drawn (no suit in Pixel Perfection) with the generators of `tools/assetgen/`, white and
orange as a suit of the Anciens, and the pieces show on the player model as the other armour
does.

## 3. Sealed rooms

A **room** is the space a flood fill reaches from a cell of air, through cells that let air
through, without ever going out: it is sealed when the fill ends before `MAX_ROOM` (4 096)
cells and never meets a cell open to the outside. Every cell it reaches is in the room.

- A block **seals** when it is a full cube by its collision (`Collision::Full` or its
  equivalent), or a closed door, trapdoor or fence gate. Glass and leaves of glass seal; slabs,
  stairs, torches, ladders, flowers and every partial block let air through (simple, and what a
  player sees as holes).
- A fill that reaches `MAX_ROOM` cells, or an unloaded chunk, is not sealed.
- Rooms are found by the server only: `server::world::rooms` (new). It keeps the rooms it
  knows: those of the air generators and pumps, and the one around each player who stands where
  the open air cannot be breathed (that is all the rooms that matter). A change of a block in a
  room, or next to one, marks it stale; a stale room is filled again at most once a tick, and a
  fill is cheap (4 096 cells, a few hundred microseconds); a budget per tick bounds the fills
  (`MAX_FILLS_PER_TICK`), the rest wait.
- A room holds **air**, a number of cells' worth. Its **pressure** is its air over its cells.
  It is **pressurised** at a pressure of 1 or more (the air capped there), and a player whose
  eyes are in a pressurised room breathes (1). Below the open air's height of breathing, a room
  is pressurised on its own (rooms only matter up there).
- When a room is found again after a change: if it is still the same room or a part of it, it
  keeps its air (shared by cells when it was cut in two by a door); when two rooms join (a door
  opens between them), their air adds up over their cells; when it is no longer sealed, it
  **leaks**.
- A leak: the room's air goes out over about a second; the server plays a hiss at the breach
  and pushes the dropped items in the room toward it (not the players: anti-goal). Then the
  cells are open to the void and hold no air.

The **air generator** (fr « générateur d'air ») is a usable block with one slot, as the
combustion generator of electricity is (`docs/rfcs/electricity.md`): it burns ice, packed ice,
blue ice or snow blocks as a furnace burns coal, and while it burns, it adds air to the room it
stands in, about 40 cells' worth a second (a room of 4 096 fills in under two minutes; an ice
block burns for 20 s). Lit, it shows and lights as a lit furnace. In a room that is not sealed
it burns for nothing; its screen says so (the room's cells, its pressure, "not sealed").

The **air pump** (fr « pompe à air ») is a block with a front: while the signal powers it, it
moves air from the room behind it to the room in front, about 40 cells' worth a second. An
**airlock** is a small room between two doors with a pump in its wall: close the inner door,
pump the airlock's air into the base, open the outer door (nothing leaks: the airlock is
empty), come in, close it, open the inner door (the airlock takes a little of the base's air).
The doors and the pump can be chained by the signal (a button, a repeater); the Codex shows a
circuit.

## 4. Living up there

- **The greenhouse.** A crop, a sapling or grass grows only where the air can be breathed: the
  open air, or a pressurised room. Under a lantern in a sealed room of glass on farmland, the
  crops of the game grow as on the ground (the implementer checks that block light alone lets
  them grow, and makes it so if not).
- **The bed** works only where the air can be breathed: elsewhere it says why and does not set
  the respawn point.
- **The respawn beacon** (fr « balise de réapparition »): a usable block. Used, it sets its
  user's respawn point next to it, as a bed does, at any hour and anywhere. Broken, it drops
  itself and its owners respawn at the world's spawn. A player who respawns at a beacon in a
  room without air still has its suit's bottle (it is saved), and the beacon shows "no air
  here" on use.

## 5. Ships

A ship is a vehicle (`docs/rfcs/vehicles.md`) that leaves the ground. Four things change for
every vehicle, and new parts make rockets.

### 5.1 What every vehicle feels

- **Gravity.** `vehicles::gravity_at` takes the map: the world's pull at that height (the
  vault) and the bodies' fields. A body pulls a vehicle toward the nearest point of its rounded
  cube, in a free direction (the gradient of its superellipsoid, `Bodies::free_pull`), not
  toward its dominant face as a player: a ship flying over an edge of the Pâle turns smoothly.
  Crystals and zones do not pull vehicles (as today).
- **Air.** Every force the air makes scales with `ChunkMap::air_at` at the part: the lift of
  wings and flaps, the thrust of propellers, the lift of balloons, the drag of the faces, and
  the thrust of the **thruster**, which is an air-breathing jet. In the Void they do nothing:
  only rocket nozzles push there. Under y 400 nothing changes.
- **Speed.** A vehicle goes at most `MAX_VEHICLE_SPEED` (60 blocks/s): the physics clamps the
  linear velocity, so that the terrain loads in time and f32 holds.
- **Parts face the way they are placed.** A part placed against a block faces away from it (as
  the RFC of the vehicles says and the hand placement did not do: every part got
  `BlockDirection::Front`). A six-way part (propeller, thruster, nozzle, wing, flap, wheel,
  parachute, landing gear) takes the six ways: placed against a floor it faces up, against a
  ceiling down, by its `FACING_UP`/`FACING_DOWN` bits. The helm and the cockpit face the way the
  player looks, as a furnace does. Blueprints and prefabs are unchanged.

Players aboard keep their own pull: seated, they ride; standing in a ship in the Void they
drift inside it (the magnetic boots hold them to its floor). Gravity aboard is a later wave.

### 5.2 New parts

All are engine blocks of the module `rustcraft:space_living`, parts of `vehicles::parts`, with
recipes from the ground (iron, copper, gold, glass, redstone-like signal parts, the existing
vehicle parts).

- **Rocket nozzle** (`rocket_nozzle`, fr « tuyère »): pushes away from its nozzle as the
  thruster does, read from the same channels, but about twice as hard, burns ergol from the
  ship's tanks (not furnace fuel), and works in any air, in the Void too. Its plume and roar are
  the thruster's, bigger.
- **Ergol tank** (`ergol_tank`, fr « réservoir d'ergol »): each adds `TANK_ERGOL` to the ship's
  ergol capacity. Ergol is poured into a tank by a right click with **ergol** in the hand, as
  fuel is poured into an engine. The ergol aboard weighs: each tank's mass is its dry mass plus
  its share of the ergol, so a full rocket is heavier than an empty one.
- **Cockpit** (`vehicle_cockpit`, fr « cockpit »): a helm that is sealed. Its pilot breathes
  whatever the air outside, and its suit's bottle fills. Its screen adds the flight display:
  altitude, vertical speed, the weight felt (in g), speed, ergol and fuel.
- **Magnetic landing gear** (`landing_gear`, fr « train magnétique »): when a gear touches a
  block of the world (or of an asteroid, or of the Pâle) at under 4 blocks/s, with no throttle,
  the ship anchors itself there after half a second, and a clank sounds; any throttle lifts the
  anchor. Without gear, a ship on the Pâle at 0.4 g slides and tips as physics wants.
- **Parachute** (`vehicle_parachute`): while its ship falls faster than 8 blocks/s along its
  gravity in air (density over 0.2), it opens and drags hard along the velocity, scaled by the
  air. Useless in the Void, it folds back once the ship stands. The client draws the canopy
  over the block while it is open.
- **Ergol** (an item) is distilled at the **still** (`still`, fr « alambic »), a furnace-like
  block (input, fuel, output) whose recipes are a list of its own in the content
  (`distilling`): coal, charcoal or four kelp give ergol. It burns furnace fuel.

The numbers (thrust, burn, tank capacity, masses) are tuned so that the **Sparrow** flies: a
capsule with the cockpit, four ergol tanks, four nozzles under it, landing gear and a parachute,
about thirty blocks, reaches the Void from the ground with ergol to spare and lands on the Pâle.
A test flies it. Its plan is a prefab (`assets/vehicles/sparrow.ron`, spawnable in Creative with
`/vehicle spawn sparrow`) and a page of the Codex.

## Protocol and saves

- The player's `bottle` (saved with the player, sent to its own client) and the death cause
  "suffocated" change the protocol: a file in `crates/protocol/changes/`.
- Rooms are not saved: they are found again when their chunks load. Their air is: the
  generators and pumps save the air of their room in their block state's entity data (or a
  small `rooms.bin`, the implementer's call), so that a base is not empty after a restart.
- The vehicles' ergol (per vehicle) and the parachute's and gear's states are saved with the
  vehicle (`vehicles.bin`, versioned).
- The flight display needs the vehicle's ergol and fuel on the client (already sent for fuel).

## Tests (behaviour, not numbers)

- The air: a player stays alive at the spawn, runs out of air above the height where it cannot
  breathe, breathes again under it; never in Creative; never with `vacuum` off.
- The suit: a suited player keeps its air while the bottle lasts and runs out after; the
  bottle fills back where it breathes; three pieces are not a suit.
- Rooms: a closed box of stone in the Void is sealed; a hole makes it open; a closed door
  seals, an open one does not; a room over `MAX_ROOM` is open; a generator burning ice fills its
  room and a player in it breathes; breaking a wall empties it; two rooms joined by a door share
  their air; a pump moves air from behind it to in front.
- Living: wheat grows in a pressurised greenhouse up high and not in the void beside it; a bed
  up there in vacuum does not set the respawn point; a beacon does.
- Ships: a vehicle under y 400 flies as before (the existing tests stay green); a winged plane
  loses its lift up in the vault; a thruster does nothing in the Void, a nozzle pushes; the
  speed never passes the cap; a part placed against a floor faces up; the Sparrow, full of
  ergol, climbs from the ground into the Void, and an overloaded Sparrow (twice the tanks of
  stone ballast) does not leave its pad; the landing gear holds a ship on a face of the Pâle;
  the parachute slows a fall in air and not in the Void.
- Every new block and item has a recipe reachable from the ground (walk the recipes).

## Lots

Two tracks, run side by side.

- **Track S (survival), lots S1 and S2.**
  - S1, air and suit: the rule and the module, breathing in vacuum, the death cause, the suit
    and its bottle, the HUD gauge, the bed refused. Tests.
  - S2, rooms: `server::world::rooms`, the generator, the pump, leaks, the greenhouse rule,
    the beacon. Tests.
- **Track R (rockets), lots R1 and R2.**
  - R1, ships in the sky: gravity from the map, free body pull, air on every force, the speed
    cap, part placement by face. Tests.
  - R2, rocket parts: nozzle, tanks and ergol, the still, the cockpit and its display, the
    landing gear, the parachute, the Sparrow. Tests.
- **Lot 5, together:** the cockpit refills the bottle (needs S1), the Codex guide "Living in
  space" with the Sparrow's plan and the airlock's circuit, the changelog, pictures of the
  places (a room on the Pâle, the Sparrow on its pad and over the globe), and this RFC as built.

## As built — track S (lots S1, S2)

### What was built

- **The module and the rule.** `rustcraft:space_living` (`assets/content/rustcraft/pack.toml`,
  `space_living.ron`), on by default, its world rule `vacuum` on by default and turned off with
  the module (`shared::features::GATES`). Old worlds adopt it with the core
  (`ADOPTED_MODULES`), so their vault's void cannot be breathed either.
- **Breathing** (`shared/src/players/air.rs`, `server::world::simulation::breathe_system`): a
  player whose eyes are above the height where the open air can be breathed
  (`ChunkMap::breathable_air_at`), out of a pressurised room, breathes nothing (`Breath::Vacuum`):
  it loses its air as under water and then suffocates (`DamageSource::Suffocation`,
  `DeathCause::Suffocated`). Never in Creative, never with `vacuum` off.
- **The suit.** Four engine items (`SpaceHelmet`, `SpaceSuit`, `SpaceTrousers`, `SpaceBoots`),
  armour material `ArmourMaterial::Space` (9 points against iron's 15, repaired with leather),
  drawn on the player model (`assets/graphics/armour/Space.png`), crafted from copper, iron,
  glass, wool and leather. Worn together, they draw on `Player::bottle` (`MAX_BOTTLE`, five
  minutes) in the vacuum; the bottle fills back wherever the air is breathed with the suit on.
  It is saved with the player and sent to its own client (`OwnVitals::bottle`).
- **The gauge** (`client/src/ui/hud/bottle.rs`): the helmet's icon and a bar over the hotbar,
  shown while the suit draws on its bottle, in the danger colour under a quarter, where a soft
  two-note alarm sounds once (`Sound::BottleAlarm`); a HUD setting of its own.
- **The bed** sets no respawn point where the air cannot be breathed, and says why.
- **Rooms** (`shared::world::rooms`, `server::world::rooms`): the fill, what seals, `MAX_ROOM`,
  `MAX_FILLS_PER_TICK` (8), the rooms kept (generators', pumps', and those around the players
  whose eyes are above the breathable height), stale marking, split and join by cells, leaks
  with a hiss (`player/air_hiss`, heard within 32 blocks) and the dropped items pushed to the
  breach for a second. A server module `space_living` gates them (`FeatureSet::Rooms`).
- **The air generator** (`AirGenerator`, `LitAirGenerator`): one fuel slot, ice and snow
  (blocks and balls), 40 cells' worth a second while it burns; it lights only when its room
  wants air (open, or sealed and not full, above the breathable height). Funnels feed it at its
  side. Its screen is the furnace section with its flame and fuel slot, and a line on its room
  (cells and pressure, "not sealed", walled in, or in the open air), which the client fills
  again itself every 15 frames.
- **The air pump** (`AirPump`): while `signal::power_at` powers it, 40 cells' worth a second
  from the room behind it to the room in front; into an open room the air is lost.
- **The greenhouse**: crops, berry bushes and saplings get their random ticks only where the air
  can be breathed (`server::world::ticks`). Crops grow by block light alone (the growth tick has
  no light check), so nothing was changed there.
- **The respawn beacon** (`RespawnBeacon`): used at any hour and anywhere, it sets the respawn
  point on top of it (no sleep), says "No air here" where the air cannot be breathed, and is
  forgotten once broken (the player comes back at the spawn).
- **Assets**: `tools/assetgen/generate_space_living.py` draws the suit's icons and layer, the
  faces of the four blocks and the two sounds (target `space_living`).

### Deviations

- The bottle is filled again at a respawn: a player who comes back at a beacon in a room
  without air has five minutes, not what was left (the RFC kept the bottle as saved).
- The bottle is not drawn under water: the suit is for the void; drowning is unchanged.
- Packed ice and blue ice do not exist in the game: the generator burns ice and snow blocks
  (20 s each) and snowballs (5 s).
- Panes of glass seal ("leaves of glass").
- A room's air is saved in its generators' furnace, in `Furnace::cook` (unused by a generator):
  no new file. A room found anew takes the most its generators hold. A room whose only machines
  are pumps (an airlock) is empty after a restart.
- A leak empties the room at once (its air no longer counts); the items are pushed for a second.
- A room is filled again only when a block changes whether it seals (a crop growing, a generator
  lighting do not), and the rooms run at the end of the world tick: the players breathe the
  rooms of the tick before.
- The notices ("No air here", "You cannot sleep here...") are plain server text, as the other
  notices of the beds, not translated by the client.

### Known limits

- The block changes made after the rooms in a tick (the weather, the cracks, the ether's slabs)
  are not seen by them.
- A player moving through the open void has its room (up to `MAX_ROOM` cells) filled again each
  time its eyes leave it: a few fills a second at a run.
- A sealed room holding air is kept until a chunk of it unloads, even with nothing in it.
- The gauge shares its row over the hotbar with the stamina of the ice axes.
- Not done here (lot 5): the cockpit refilling the bottle, the Codex guide and the airlock's
  circuit, the changelog, the pictures of the places; the lit generator has no particles or
  sound of its own.

### Tests run

Targeted only (the full suite did not run): `cargo test -p shared --lib` on `rooms`, `air`,
`armour`, `inventory`, `logistics`, `furnace`, `players::blocks`, `crafting`, `items`;
`cargo test -p server --lib` on `rooms`, `ticks`, `home`, `simulation`, `furnaces`,
`load_from_file`, `player_states`, `dispatcher`, `modules`, `rules`, `commands`;
`cargo test -p client --lib` on `bottle`, `settings`, `i18n`, `audio`, `armour`, `hud`,
`furnace`, `interactions`, `e2e::survival`; `just check-content`; clippy on `shared`, `server`
and `client` with `-D warnings`; `cargo fmt`; `just prepush`. Four tests of `shared` failed
before this track and still do (`every_recipe_with_planks_is_made_by_each_species`,
`what_smelts_into_an_item_is_listed_in_the_order_of_the_items`,
`every_tool_is_an_unworn_tool_of_its_tier_that_stacks_to_one`,
`items_fall_in_the_categories_of_the_browser`): content of other modules, not this track's.

## As built — track R (lots R1, R2)

Commits `46f510b06` (R1) and `0809d4dd0` (R2), on `feat/space-rockets`.

### Built

- **R1, ships in the sky.** `vehicles::gravity_at(world, at)` reads the map: a body's free pull
  (`Bodies::free_pull`, toward the face of its dominant axis) where one reaches, else the
  world's down weighted by the vault (`ChunkMap::world_pull`). Every air force (face drag,
  plates, propellers, thrusters, balloons) is scaled by `ChunkMap::air_at`; the thruster
  breathes air and burns as thick as it is. Bodies are clamped to `MAX_VEHICLE_SPEED` (60) after
  each step. A six-way part placed against a floor or a ceiling faces away from it
  (`parts::placed`).
- **R2, rocket parts**, in the module `rustcraft:space_ships` (`space_ships.ron`), engine blocks
  at the end of `engine_blocks!` and the engine item `Ergol`:
  - rocket nozzle (`PartKind::Nozzle`): twice a thruster's thrust, the thruster's channels,
    burns `NOZZLE_BURN` ergol a second at full throttle, the same in the Void (`forces.rs`);
  - ergol tank (`vehicles::ergol`): `TANK_ERGOL` each, poured by a right click with ergol;
    the ergol is shared over the tanks in the mass report, and the body's mass follows it
    (`Vehicle::mass_revision`);
  - still (`Station::Still`): the furnace machinery with the content list `distilling`
    (`(input, count, out)`, tags allowed): coal, charcoal, four kelp give ergol; funnels and
    shift-clicks feed it;
  - cockpit: a helm (`PartKind::Helm`) that is sealed; track S reads
    `shared::vehicles::aboard::in_sealed_cockpit(player: &Player, world: &ChunkMap) -> bool`;
  - magnetic landing gear (`physics::land_on_gear`): a gear touching a block with a hitbox, at
    under 4 blocks/s, controls idle, for 0.5 s anchors the ship (`Vehicle::gear_held`); any
    throttle frees it; told as "landed"/"lifted" with the anchor's sounds;
  - parachute (`physics::open_chutes`): opens falling over 8 blocks/s along the gravity with air
    over 0.2 at a chute, folds under 1 block/s; drag `CHUTE_DRAG × air × |v| v` at the part; the
    client spreads a canopy (`moving::Canopy`);
  - the Sparrow (`assets/vehicles/sparrow.ron`, 27 blocks, `/vehicle spawn sparrow` fills its
    ergol); the HUD line of a cockpit's pilot adds the climb, the weight in g and the ergol.
- Protocol: `crates/protocol/changes/space-ships.md`. `vehicles.bin` starts with a version
  number and carries the ergol, the gear and the parachutes; a file of before is still read.

### Deviations

- The module is `rustcraft:space_ships`, not `rustcraft:space_living`, so that the two tracks
  never edit the same file; worlds that have engineering on adopt it (`ADOPTED_MODULES`).
- The flight display is in the driver's line over the hotbar (`ui/hud/mount.rs`), not a panel
  of its own; altitude and speed were already there.
- The still is « Distillateur » in French: « Alambic » is the alchemy's alembic. It has no lit
  variant.
- The gear's clank is the anchor's sound (`vehicle/anchor_drop`, `anchor_lift`).
- "Twice the tanks of stone ballast" is read as stone weighing twice the four full tanks.
  `TANK_FULL_MASS` is 20 so that this keeps the overloaded Sparrow on its pad while a full one
  climbs (a full Sparrow is about 145 blocks of water: thrust over weight 1.7).
- Body pull replaces the world's down where a body reaches, as for players: the sky islets now
  pull the vehicles in their fields (the only change under y 400). The impacts keep the ground
  gravity as their unit.

### Known limits

- The item browser does not list what the still makes: ergol reads as "gathered".
- A ship unanchored by hand on its gear, at rest, is held again after half a second.
- The client does not predict the vehicles: the nozzle plume and roar follow the server's
  controls and ergol.
- The French weight showed a decimal point (`0.4 g`): fixed in lot 5.

### Tests run

Targeted only; the full suite (`just check`, `just test-fast`) did not run.
`cargo test -p server --lib vehicles` (43 tests, the Sparrow's flight, the overload, the gear
on a body's face, the parachute in air and in the Void, the saves old and new); `-p shared
--lib` on vehicles, ergol, furnace, content, features, experiences, inventory, logistics
(green but `world::furnace::tests::what_smelts_into_an_item_is_listed_in_the_order_of_the_items`,
red before this track: the disasters' `charred_log`); `-p client --lib` on vehicles, furnace,
mount, interactions, i18n, materials (green but two item browser tests red before this track:
`charred_log` and the count of cobblestone's uses). `just check-content`, `cargo fmt`, clippy
on shared, server and client with `-D warnings`, `just prepush`, and the `play` build.

## As built — lot 5

### Built

- The sealed cockpit: a pilot seated in a `VehicleCockpit` breathes `Breath::Air` wherever the
  ship is (`shared::vehicles::aboard::in_sealed_cockpit`, read by the server's simulation before
  the rooms), so its bottle fills there as in a room.
- The Codex guide "Living in space" (`assets/codex/guides/living-in-space.{en,fr}.md`, module
  `space`): the air, the suit, sealed rooms, the airlock with its pump and lever, crops and the
  beacon, rocket parts, the Sparrow from the bottom up. Registered after "space" in the guides and
  the wiki's menu; the "space" guide now points to it.
- The changelog fragment `changelog.d/2026-12-11-space-living.md`.
- The French flight display writes `0,4 g`.
- Review pictures: `client/src/e2e/space_living.rs`, three ignored scenes (a suited player and
  the Sparrow in the Void, the Sparrow on the ground and under its parachutes, a room on the Pâle
  with its generator), with `places::enter_as` to enter a place in a given mode. Run them with
  `UI_SNAPSHOTS=1 cargo test --release -p client --lib -- --ignored e2e::space_living`.

### Known limits

- A block holding a furnace (furnace, air generator, still...) placed by `/fill` or `/setblock`
  gets no storage and never lights; placed by hand it does. Older than this wave.
- The parachute is a flat striped canopy, with no cords.
- The pictures showed a lit generator going out before its 20 s once; not reproduced.

### Tests run

Targeted only; the full suite (`just check`, `just test-fast`) did not run. `-p server --lib`
on vehicles, rooms, furnaces, simulation, ticks, home, modules, dispatcher, rules, commands,
load_from_file, player_states (237); `-p server --test it` space_pack, weightless_pack,
mods_worldgen; `-p shared --lib` whole (green but four tests red on origin/main d2ce18129 too);
`-p codex`; `-p client --lib` on furnace, interactions, vehicles, bottle, armour, settings,
audio, hud::air, survival, mount, codex, i18n (green but
`e2e::codex::the_journal_opens_on_the_codex_whose_links_lead_from_page_to_page`, red on
origin/main too). `just check-content`, `just xtask changelog`, `cargo fmt`, clippy on shared,
server, client and codex with `-D warnings`, `just build-mods`, `just prepush`, the `play` build.
