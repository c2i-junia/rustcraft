# Prediction and reconciliation

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

The player simulation in `shared/src/players` runs on both sides, and both must get the same
result from the same input.

1. Each rendered frame, the client gathers the inputs of the frame in a `PlayerFrameInput`,
   applies it to its own copy of the player and of the blocks, and records the movement state
   it predicts.
2. Each frame, once simulated, the client uploads its new inputs on an unreliable channel,
   with the last ones the server has not acknowledged (`INPUT_REDUNDANCY`): a lost packet is
   made up by the next ones.
3. The server applies each input once, by its number (`PlayerFrameInput::seq`), to its own
   state, which is the truth, and sends the client at each tick a `PlayerSnapshot` holding the
   state reached and the number of the last input it processed; the inventory comes only when
   it changes (`OwnInventory`).
4. The client compares that state with what it predicted for that input. If they differ, it
   takes the server's state and replays the inputs the server has not processed yet
   (`client/src/player/update.rs`).

What this asks of code added to the simulation (`simulate_player_movement` and what it calls):

- **The same numbers on both sides.** Only arithmetic and `sqrt`: no `exp`, `powf`, `sin`,
  `cos`, `atan2` or any other function whose last bits may differ between machines, or the
  client is rolled back for nothing. A drag is linear (`swim`), an angle comes from the look
  vector's components (the elytra's glide), and a curve is tabulated or polynomial.
- **Everything it carries over is in `MovementState`** (`shared/src/players/data.rs`), which
  the server sends with each acknowledgement. A new field there is part of the protocol
  (`PROTOCOL_ID`), and the client resumes its prediction from it.
- **A decision of the server that the simulation must know** (a world rule, a mod's ban, the
  game mode) is copied by the server into the `Player` and carried in `MovementState`, never
  read from the server's resources by the simulation: `WorldRules::gliding` becomes
  `Player::gliding_forbidden` in `server/src/world/simulation.rs`, and the client predicts it
  from the last acknowledgement.
- **A press, not a held key**, starts a one-shot move (a jump that opens the elytra): the inputs
  carry the keys held, so the client sends an action of its own on the frame the key goes down
  (`NetworkAction::Glide`).
- Its tests sit beside it in `movement.rs`, at several frame lengths (8 to 100 ms), since the
  client and the server do not step by the same `delta`.

Blocks follow the same idea: the client applies its own clicks at once, and the server sends
`BlockUpdates` for every block that changed, at every real-time tick. The input whose prediction changed a block names
its cell (`PlayerFrameInput::predicted_block`), and the server restates that cell once it
simulated the input, whatever it did there, so that a refused edit is corrected. The updates
carry the last input of the player the server simulated (`BlockUpdates::ack_input_seq`): the
client's `BlockPredictionLedger` (`client/src/world/prediction.rs`) holds an update of a cell
it predicted an edit in until the updates acknowledge that edit, then applies the server's
word, so that no block of its own flickers back and no ghost block outlives a round trip. A
settled cell that touches the player replays its movement. Until the server acknowledges an
input, the client also replays on each inventory of the server what that input's prediction
used up (`shared/src/players/consumption.rs`), and its wait between two placements follows the
server's (`OwnMotion::place_wait_ms`). The cracks of the blocks being mined are not part of the
blocks but an overlay of the chunks (`shared/src/world/mining.rs`), sent on their own
(`BlockCracks`, tagged with the miner) and mended by the server (`server/src/world/cracks.rs`):
a hit changes no block, and a client draws its own player's cracks as it predicts them. The
flow of the liquids is not predicted: the client only receives the cells it changes. The
lag compensation of the blows, the arrows and the fireballs is in `server/src/mob/rewind.rs`
(`WorldHistory`); the whole netcode is summed up in `docs/rfcs/netcode-v2.md`
("Final architecture").

The portals are placed with the portal gun (`ItemId::PortalGun`): held in the selected slot,
it shoots its owner's blue portal on a left click and the orange one on a right click, once
per press (`Player::portal_triggers_held`), up to `PORTAL_GUN_REACH` (32) blocks, and then
neither mines nor places blocks (`shared/src/players/blocks.rs`); a right click on a
container shoots too, where it would open it. It aims as any item but the empty bucket (`aim`),
through water sources, and further: its ray goes 36 blocks (`raycast_far`), every other item's
20, and only a block that collides stops it, so that it shoots through the vines, the flora and
the torches that may stand in front of a portal. The portal goes on the face aimed at, a wall, a floor or a ceiling, its long side up on a
wall and, on a floor or a ceiling, away from the shooter along the horizontal axis the shot
goes most along (`opening_up`), on the placement of the six holding the aimed cell nearest to the
point hit that fits: its wall cells solid full blocks (a furnace or a chest is one), its
front free of anything that collides (water, a vine or a fern does not; a cocoa pod, a furnace
or a chest does), no portal of another colour or player on those cells but on their opposite face, a
pair through a wall one block thick (`fit_portal`, `shared/src/world/portal.rs`). Placing a colour again moves it. The client predicts a shot like
a block, and the server's `PortalUpdates`, every portal of the world, replace its portals: the
server sends them to everyone in the tick they changed, and to a player when it joins. A
refused shot makes the server send them again, which corrects a wrong prediction. A player's
portals go when it leaves, and a portal goes when, after the block changes of a tick, its wall
or front no longer fits (`server/src/world/portals.rs`). Portals are not saved.
Every shot, placed or refused, is a `PortalShot`: from the origin of the aim ray to where it
meets the aimed face (or `PORTAL_GUN_REACH` along it when nothing is aimed at), its colour and
whether it placed the portal; the aim stops at the wall behind a portal, so a shot never goes
through one. The server keeps those of a tick (`ServerWorldMap::portal_shots`) and sends each to
every player but its shooter, who predicted it, as `ServerToClientMessage::PortalShot`, before
the `PortalUpdates` of the same tick on the same ordered channel. Its start is the camera of
the input, which comes from the network: the server tells of a shot only if its ends are numbers
and it starts within `SHOT_START_TOLERANCE` (2 blocks) of the shooter's eyes before the input
(`is_believable`), and a client flies no bolt for a shot whose ends are not numbers, nor any for
longer than `MAX_FLIGHT_TIME`.

Players go through the open portals in the movement simulation, which both sides run, so the
server decides and the client predicts (`shared/src/players/movement.rs`). When the centre of a
player goes, over one input, from in front of an open portal to behind it, through the opening
(`Portals::crossed`), its position, velocity and camera go through `Portals::through`. The
centre comes out within the twin's opening shrunk by the box's half extents, so that a box
falling out of a floor portal into a wall portal fits it, and no deeper in front of the twin
than half a block (`MAX_EXIT_DEPTH`, a player's longest step) nor than keeps the box within the
block in front, which a portal keeps clear: the rest of a fast move is dropped, never put inside
a block; the camera keeps where it looks, set
upright (`Look::upright`: no roll, the pitch clamped to `MAX_PITCH_DEGREES`), and the simulation
reports that look (`MovementOutcome::turned`). The client sets its camera to it when it predicts
a frame, never when it replays inputs after a correction, and its next inputs carry the turned
camera. A player keeps a horizontal velocity in the air, which only a portal gives it (falling
into a floor portal shoots it out of a wall as fast), blocked per axis by blocks, dropped when
it lands, flies or swims. Players, mobs and items fall no faster than `TERMINAL_VELOCITY` (73.5
blocks/s, what an item's drag tends to), so a fall between a floor and a ceiling portal settles
at that speed rather than growing for ever. While the centre of a player is in front of an open portal's opening,
shrunk by half its width, that portal's wall cells do not collide with it
(`Portals::passable_cells`, `check_player_collision`), so that it walks into the wall up to the
plane, or falls into a floor portal it stands on; the vertical step that takes its centre into
such a portal is made whatever lies behind the wall cells, and ends the input's fall. In front means at most a millimetre behind the plane (`PORTAL_SLACK`), so that no
rounding leaves a player that came out of a portal behind it, in its wall. A player left inside
blocks, as in the wall of a portal that closed or moved, may make the moves that reach no new
block and go no deeper into those it is in, so that it walks back out.

Mobs and dropped items go through the portals by the same rule, on the server, which simulates
them: `Portals` holds it for any entity, with its own box (`passable_cells`, `goes_into`, the
move into a portal made whatever lies behind its wall, and `pass`, the transform and the exit
point), and players, items (`step_dropped_item`) and mobs (`server/src/mob/behavior.rs`) call
it. An item's half-width is half its size, a mob's half the larger of its width and depth. An
entity that passes comes out with its velocity turned; a mob's body faces where it faced,
turned upright as a camera's look, and the spot it walks to goes through too, so it walks on
(through a floor and a wall it stops walking instead). A mob going faster than it goes by
itself, which only a portal does, flies by its velocity until it lands.
Out of a floor portal, gravity brings an entity back to it: one that comes out too slowly to
rise `REST_CLEARANCE` (half a block) clear of the portal rests on it (`Passage::resting`, which
players keep in `MovementState::portal_rest`, mobs and items in their own `portal_rest`, never
saved). That portal does not take it back, and its cells collide with it once its box is out
of them, so that it lands on it; one too slow to lift its box out of them is given just the
speed to. The portal takes it again once it has left its front or risen above the clearance,
as by a jump, or once it or its twin was shot again or went, as it may now lead elsewhere: the
rest keeps both portals as they were (`PortalRest`, `Portals::still_resting`). So an entity
resting on a floor portal whose twin is a floor too goes through once and stands on the twin,
rather than back and forth for ever; one that falls in from higher bounces from one to the
other as before. The rule holds for every pair whose exit is a floor: a player walking into a
wall portal whose twin is a floor comes up and stands on it. An item, whose gravity comes before
its move and its drag after, rises a little less high than it is lifted for: the cells of the
portal it rests on collide with it once it no longer rises, and it goes up out of them onto it.
Each counts the portals it went through (`DroppedItem::passes`, `ServerMob::passes`, sent with
it): a client that sees the count change puts the entity where it is told at once, instead of
easing it across the gap. Items are sent by the chunks a client has, those around the twins
included, and mobs within their view or in those chunks (`MobView`): what walks or falls to a far
twin stays known to a client that sees it there.

The contents of a chest live in the `ChunkMap`, at its position (`shared/src/world/container.rs`):
the server holds those of every chest, a client only those of the chest its player has open,
which the server sends with each `PlayerUpdate`. While a chest is open, its 27 stacks are lent
to the inventory as slots 45 to 71 for the length of one `InventoryAction`, so that a click on
them is a click on any slot (`shared/src/players/inventory.rs`). The item browser's actions are
inventory actions too: `TakeFromCatalog` and `DestroyFloating`, which `apply_inventory_action`
refuses unless its `creative` argument says the player is in Creative
(`simulate_inventory_actions` reads it from `Player::game_mode`, which the client's player follows
from the server, so that the prediction refuses what the server refuses), and
`FillCraftingGrid`, in both modes, which puts the grid back into the inventory and moves the
ingredients of a recipe into it, all or nothing. The client inserts the contents
the server sent before replaying its unacknowledged actions on them, as it does for the
inventory. A broken chest drops what it held on the ground with itself.

`simulate_inventory_actions` returns an `InventoryActionOutcome` for each action it applied: the
action, the floating stack before and after it, its result (`Ok` or the `InventoryRefusal`),
the stack it threw and the item it crafted. The server and the client's replays ignore it; only
the client's live prediction reports it, once, as `InventoryActionPredicted`, from which the
audio plays the pick, place and craft sounds and the item browser fills its Recent row. A
refusal goes through one door, the `ActionRefused` message of `ui/widgets/slot.rs`, whatever
made the action (`report_refused_actions` for a predicted one, the item browser for a refused
Ctrl+click): the audio plays the refused thud, and its slot shakes (`RefusalShake`). A refusal
of a slot already shaking shows nothing more, so that a burst of refusals shakes and thuds once.

What a player throws out of its inventory (Q, a click outside the panel with a held stack, or a
stack picked up from a cell and released outside the panel) comes back to the server in
`ActionsOutcome::thrown`, beside `dropped`, what it had no room for: `throw_from_player`
throws it faster, out of the player's reach, and it cannot be picked up for 40 ticks
(`THROWN_PICKUP_DELAY_TICKS`, 2 s, as in Minecraft) where an overflow waits 10. The delay is
not saved: a loaded item takes the shorter one.

The items fly to the players before they touch them (`DroppedItems::attract_items`): any within 3
blocks (`ITEM_REACH`) to the nearest player, and those of a broken block to the player who broke it
from as far as it breaks blocks (`MINED_REACH`), a fifth of a second after they pop out, before they
fall off an edge. Only a living player with room for the item and nothing in between draws it. What
it threw itself, what lies on a conveyor or a funnel and what a mod dropped (`ItemOrigin`) stay
where they are.

The recipes, the smelting, the fuels and the families of items are content: written in
`assets/content/rustcraft/` (`crafting.ron`, `palette.ron`, `palette_dyes.ron`, `recipes.ron`, tried
in the order of the files), read into `Content::crafting` (`shared/src/content/recipes.rs`)
and reloaded with the rest of the content, so a recipe edited there applies after `/reload`.
The palette of the builder (the woods, the rocks, the colours) is written as families, once for
each member of a list (`shared/src/content/families.rs`): a new wood is a word in the list of
the woods, and its textures (nothing else: the recipe of its planks is the family's, and a recipe a
file writes out the same, as the five older woods in `crafting.ron`, keeps its place); a block the
families make otherwise is written out, as the oak door `door`, whose aliases (`oak_door`) the
family meets.
A recipe cell is an `Ingredient` (`shared/src/world/crafting.rs`): an item, or a family,
`ItemTag` (`#planks` in the files), whose members any one of fills it (`ItemTag::Planks`: every
planks item), so that a recipe of planks is written once and its species mix in the grid. Every fill of the grid has a
single entry point, `plan_grid_fill` (`shared/src/players/inventory.rs`): on a copy of the
inventory, it puts the grid back and plans the rounds and the item of each cell, a single
species of a family whenever one is enough, and which cells one round leaves without their
ingredient. `FillCraftingGrid` applies it, and the client's Ctrl+click on the item browser and
the ghost of a recipe over the grid (`ui/hud/inventory/ghost.rs`) call it too, so that they
agree with the server.

A furnace (`shared/src/world/furnace.rs`) holds an input, a fuel and an output stack, and how
long its fuel still burns and its input has cooked; `Furnace::tick` applies Minecraft's rules
to it, from the content's tables `smelting_result` and `fuel_ticks`, which the dialog and the item
browser read too. The `ChunkMap` keeps the chests' contents and the furnaces in one generic
store, `Held<T>`, by position, with the positions whose value changed. An open furnace
works as an open chest: its three stacks are lent to the inventory as slots 72 to 74 for the
length of an action, and the server sends what it holds with each `PlayerUpdateEvent`
(`open_furnace`), to its player only, 20 times a second, which the dialog draws its flame and
its arrow from. Only the server ticks the furnaces; the client predicts the clicks on their
slots, never the smelting. A lit furnace is a block of its own, `LitFurnace`, which the server
swaps with `Furnace` as it lights and goes out, so that the clients learn it from the block
updates and light it from `light_emission`.

A bucket is predicted like a placed block (`fill_bucket` and `pour_liquid` in
`shared/src/players/blocks.rs`). An empty bucket aims with `raycast_to_source`, which also
stops at the sources of water and lava, every other item through them (`aim`, which the client
outlines the aimed block with). Filled, it takes the source away; a water or lava bucket pours a
source against the aimed face, which the flow of the server then spreads. A full bucket filled
from a stack with no room left in the inventory is returned to the server in
`ActionsOutcome::dropped`, and dropped ahead of its player. A lava bucket burnt in a furnace
leaves its bucket in the fuel slot (`fuel_remains`).

A tool (`ItemId::tool`, `shared/src/world/items.rs`) stacks to one, and its stack carries its
wear in its `ItemType::Tool`, so that the wear follows it into the cursor, a chest or the
ground. Held in the selected hotbar slot, a tool made for the aimed block
(`BlockId::is_mined_faster_by`) counts each mining hit as its speed, and each block it breaks
wears it, until it breaks itself (`shared/src/players/blocks.rs`). The tier of a tool
(`ToolTier`: wood, stone, iron, diamond, gold) gives its speed, its durability and its mining
level. A block that needs a tool (`BlockId::get_required_tool`: a kind and a mining level),
like iron ore and a stone pickaxe, still breaks without it or with a lower tier, but its
`BrokenBlock` is not `harvested` (`BlockId::is_harvested_by`), and the server drops none of its
items. The client predicts
the wear like any change of the inventory.

The stance of a player is part of the `MovementState` both sides carry over
(`shared/src/players/movement.rs`): sprinting starts with `NetworkAction::Sprint` while moving
forward and lasts until the player stops going forward or sneaks, sneaking is the sneak key on
foot, and a sprint in a liquid is a swim, which goes where the camera looks. A sneaking player on
the ground refuses a step after which nothing would be under its box. The vertical move is cut
into steps of at most half a block, and a player that runs into a block is put against it: on
top when it falls, which lands it, right under when it rises, which does not. The blocks fallen
since the player last stood, swam or flew are carried over too, and `simulate_player_movement`
returns them when it lands.

The game mode (`shared/src/players/game_mode.rs`), the health and the cause of a death are the
server's: they are saved with the player, sent in every `PlayerUpdate`, and the client takes
them as they come, before it checks its prediction. The simulation reads the mode, which keeps
a survival player from flying, but changes neither: the server hurts a player that landed
(`fall_damage`, one point per block beyond 3) or fell below `fall_limit` of the floor of its
world (`ChunkMap::floor`), in survival only, and
runs each player's metabolism every `REGENERATION_TICKS` (`metabolism_system`). Every hurt
goes through `Player::hurt(amount, DamageSource)`, which ignores a hit within
`INVULNERABILITY_TICKS` of the last one (the void and starvation pierce it) and turns the source
into the `DeathCause`, a deadly fall within `THROWN_OFF_TICKS` of a mob's hit being that mob's.
`Player::knock_back` sets a horizontal velocity, which the movement simulation carries and brakes:
being part of the `MovementState`, it reaches the client through the reconciliation. The client
sees its health drop and answers with a red vignette, a camera tilt, the hurt sound and blinking
hearts (`player/hurt.rs`). The air (`players/air.rs`) is the server's too, sent in every
`PlayerUpdate` but not saved: `breathe_system` takes a tick of it each tick the eyes
(`Player::eye_position`, where the client's camera is) are under the surface of a liquid
(`eye_in_liquid`, which the underwater fog reads as well), and with none left the player drowns,
2 damage every 20 ticks. The client draws it as bubbles over the right of the hotbar
(`ui/hud/air.rs`) while it is not full. Fire (`players/fire.rs`) works alike: `burn_system`
sets a player whose body touches a fire block burning for 80 ticks (`burning_ticks`, not saved),
1 damage every 20 ticks, until water around the body or rain on the head under the open sky puts
it out; the client draws flames over the bottom of the screen meanwhile (`ui/hud/burning.rs`).
Lava first (`bathe_in_lava`): a body in it burns for 300 ticks, which nothing puts out while it
stays there, and takes 4 damage every 10 ticks; it moves at 0.3 of its speed, and its eyes in
lava see an orange fog two blocks deep (`eye_liquid`).
Hunger (`players/hunger.rs`): `food` (0 to 20), `saturation` and `exhaustion` are saved with the
player, and only the food is sent. The efforts add to the exhaustion on the server only: the
movement simulation measures a sprint, a swim and a jump in `MovementOutcome.exhaustion`,
`simulate_player_actions` adds the broken blocks, and the server's input loop hands the sum to
`Player::exhaust`, as the blows (`mob/combat.rs`), the hits taken (`Player::hurt`) and the
health regenerated do; the client's prediction drops it. Every 4 of exhaustion take a point of
saturation, or of food once the saturation is gone. The metabolism (`Player::metabolise`) gives a
point of health back from 18 food, and starves a player with none. `Player::may_sprint` (more
than 6 food, or creative) is read by the movement simulation on both sides, the client with the
food of the last update. Eating (`players/blocks.rs`, `ItemId::food_value`) gives food and
saturation, refused at full food. The client draws drumsticks over the right of the hotbar
(`ui/hud/food.rs`), the bubbles above them.
A dead
player is not simulated: the server acknowledges its inputs without applying them, and the client
neither predicts nor sends any, and shows the death screen (`ui/menus/death.rs`) until the
server, asked by `Respawn`, brings the player back. Players spawn and respawn at
`ServerWorldMap::spawn`, computed once from the seed and the world type (`world/generation.rs`,
`spawn_position`): on the column nearest x = 0, z = 0, among one every 4 blocks, that stands deep
inside a biome that is not cold, wet or high, in a clearing where nothing grows. `/gamemode`
changes the mode of its author. `/locate biome <biome>` searches the nearest column of a biome
on the generation pool, and answers once it is found (`world/locate.rs`); `/locate village` the
nearest village, and `/locate ruin|crypt|sanctuary|temple|fortress|sunken_city` the nearest
dungeon or great structure (within 4096 blocks), the same way. A place
the game does not know goes to the mod that registered it (`Mods::locate`), which answers at
once, worded as the game (`commands::mod_place_answer`).
