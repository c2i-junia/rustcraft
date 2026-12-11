# Gameplay: the world, mounts and machines

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

## Nothing is lost

What a player gets and has no room for falls at its feet (`DroppedItems::drop_from_player`) instead of
vanishing: what a block it uses gives (`ActionsOutcome::dropped`), what a close puts back from the
cursor, the crafting grid, the engraving table and the anvil (`InventoryActionOutcome::dropped`), and
what `/give` gives, a backpack of it at most. Crafting into the inventory and trades are refused
without room, and an item on the ground stays there until there is.

## Mounts

`players/riding.rs` (shared) is the ride: `Player::riding` (`Riding`: the mob, its kind, the seat,
the heading, and for a horse its speed, jump, breath and the charge of its jump) is part of the
`MovementState`, so the client predicts a ride as it predicts a walk, the server repeats it, and the
others see the rider seated. While it is set, `simulate_player_movement` hands the input to
`simulate_riding`: the sneak key gets off (`dismount`, beside the mount where there is room); the
driver moves the mount's box, steered by where it looks, and sits on it (`seat_offset`). A horse walks
at its speed, gallops `GALLOP` times faster with the sprint key while its breath lasts (winded, it
waits for a third of it back), steps up a block, and jumps when the jump key, held on the ground, is
let go, as high as it was held long (`CHARGE_MS`); a fall is cushioned by 3 blocks. A boat floats,
glides to its speed, 8 blocks/s on the water and 1 on land. The passenger of a boat (seat 1) does not
move by itself.

`server/src/mob/riding.rs` puts a player on a mount when it right-clicks it (`mount`, from
`combat::interact`): a boat on a free seat, a horse grown up, tamed and saddled by that player
(`free_seat`). After the inputs of each tick, `riding_system` puts each driven mob where its driver's
simulation says, carries each passenger with its boat, and takes off the riders whose mount is gone
or who died; `ServerMob::riders`, neither saved nor sent, is rebuilt from them. A driven mob has no
behaviour of its own and is not pushed, and a rider pushes nothing. On the client, the mount of the
local driver is drawn under its prediction (`place_ridden_mount`), and `ui/hud/mount.rs` writes the
line over the hotbar.

A horse is tamed by its food like the wolf (`MobKind::is_tameable`), but does not follow its owner
(`follows_owner`); a hurt tamed horse heals by eating. Each horse has `HorseTraits` (`world/mobs.rs`):
a `Coat` whose base gives its speed and endurance, varied at random, and a jump; `add_mob` rolls
them, and a foal inherits the mean of its parents' with a little drift. The coat picks the model,
`Horse<Coat>.glb`, of the same parts as `Horse.glb` whose clips move them; its `saddle` part shows
when the horse is saddled (`ServerMob::saddled`, which a saddle item sets). The boat is the mob
`MobKind::Boat` (`is_vehicle`: no behaviour, no voice, it floats), put down from `ItemId::Boat` as a
spawn egg aimed like a bucket, on the water, and dropping its item when broken.

## Vehicles

Player-built vehicles (design and decisions: `docs/rfcs/vehicles.md`). A vehicle
(`shared/src/vehicles/`) is a grid of ordinary blocks, a `ChunkMap` of its own in grid coordinates,
with a pose, velocities, an anchor and the driver's `Controls`; `ChunkMap::vehicles` holds them on
both sides. Mass, centre of mass and inertia come from each block's `density` (`mass.rs`); the
parts (`parts.rs`: core, helm, engine, propeller, wheel, wing, flap, balloon, thruster, gyroscope)
face six ways.

Only the server simulates them, with Rapier (`server/src/vehicles/physics.rs`, `VehiclePhysics`): a
body per vehicle (fixed while anchored) with a `Voxels` collider of its blocks but the wheels and
propellers, and fixed `Voxels` colliders of the world's chunks near awake vehicles. Rapier's
gravity is zero: each real-time tick `forces.rs` puts on each body its weight from
`vehicles::gravity_at`, the buoyancy of its blocks and of the sealed air of its hold, the drag of
its faces, and the forces of its parts read from the controls; then `step_with_events`, the poses
read back, the players aboard carried (`aboard::carry`), and the hard contacts collected
(`damage::ImpactCollector`) tear off blocks (`damage::break_cells`), dropped as items but in a
Creative world. A grid that a break cut in two is split (`Vehicle::split_off`). Engines and
thrusters burn the vehicle's `fuel`, poured from a furnace fuel (`shared/src/vehicles/fuel.rs`),
none under a Creative driver (`Vehicle::free_fuel`); `ram.rs` pushes aside, hurts and throws the
players a vehicle runs into (`DeathCause::RunOver`). `helm.rs` turns the keys of the player
seated at a helm into the controls and makes a vehicle of a Core placed in the world;
`broadcast.rs` sends the vehicles in view (spawned, blocks, motions at 20 Hz, removed) and tells the players near a Core its anchor dropped or lifted; `save.rs` keeps them in `<world>/vehicles.bin`;
`command.rs` is `/vehicle` and the prefabs of `assets/vehicles/`.

A player aboard (`aboard.rs`) is moved in the grid's frame: `Player::deck` (in the `MovementState`)
holds its place and velocity on the deck, and `move_on_decks`, at the end of each move, runs the
movement on the grid's `ChunkMap` with the camera turned into it, then finds the world position
again; it boards, leaves and bumps into vehicles there. Each input names the vehicle the client drew
(`PlayerFrameInput::deck_frame`), which the server takes within a tolerance (`checked_frame`), so
both sides move the player with the same pose. Clicks that hit a grid nearer than the world run the
world's block code on the grid (`building.rs`). On the client, `client/src/vehicles/` keeps a track
of each vehicle's motions (`track.rs`, Hermite between them), told from the loading screen on, poses and meshes it with the terrain's
mesher (`mesh.rs`), draws its propellers and wheels turning (`moving.rs`), and carries the local
player and its view with its deck (`follow_decks`); the camera chases a driven vehicle, and
`ui/hud/mount.rs` writes its speed, height and fuel. `effects.rs` throws the smoke, flames, spray,
dust and torn pieces, `overlay.rs` draws the builder's overlay (centre of mass and the forces of
the parts) while a part is held, and `client/src/audio/vehicles.rs` plays the loops of the engines,
propellers, thrusters and wind and the crashes.

## Companions and steeds

`server/src/mob/companions.rs` keeps the tamed animals beside their owners. A right click of its
owner sits a wolf or a cat, or stands it up (`toggle_sit`, `ServerMob::sitting`, saved and sent: the
client tilts the model back, `model_transform`). A follower runs to its owner along the way the
hostiles' path finder gives (`hostile::chase_to`, the budget of the tick shared), and is brought next
to it (`behavior::beside`) beyond `FOLLOW_TELEPORT` when the owner stands in loaded terrain. A wolf
hunts (`ServerMob::prey`, neither saved nor sent) what its owner struck (`rally`, from
`combat::interact`) and the hostiles that go at its owner (`guard`), never a player nor a tamed
animal (`may_hunt`); `mob_behavior_system` surveys the mobs first (`Pack`: the tamed cats, the box
of each mob), the wolves run at their prey (`hunt`) and bite in reach, and the bites land once every
mob moved (`apply_bites`): `WOLF_BITE` points, an animal flees, a hostile that strikes in reach
strikes back. A tamed wolf heals by eating meat (`breeding::feed`). The Gnawer and the Gust Owl
(`fears_cats`) keep `CAT_FEAR_DISTANCE` from a tamed cat (`hostile::shun_cats`). The steeds
(`MobKind::is_steed`: the horse, the donkey and the mule) are ridden alike (`Riding::steed`); the
blows of the hostiles at a rider fall half on its steed (`Player::mount_blows`,
`bear_mount_blows`), lessened by its horse armour (`ItemId::horse_armour`, `armoured_damage`: 4 % a
point), as are the blows of the players and the wolves (`take_blow`). The models of the steeds have
`saddle`, `armour_<material>` and `chest` parts, shown from the mob (`shows_part`).

A horse and a donkey have a mule (`breeding::young_kind`), which does not breed. A chest put on a
tamed donkey or mule (`ServerMob::pack`, a `Container`, saved and sent) is opened sneaking with a
right click (`InventoryAction::OpenPack`, `Inventory::open_pack`): `server/src/mob/pack.rs` lends it
to `ChunkMap::packs` while the server simulates the inputs of its owner within `PACK_REACH`, which
the inventory uses as an open chest, and takes it back after; the update of the player carries it
in `open_chest`, and the client keeps it in its own `ChunkMap::packs`. What it holds drops where the
mob dies.

`server/src/mob/leash.rs` handles the leads (`ServerMob::leash`, `Leash::Player` by name or
`Leash::Post` by cell, saved and sent). `combat::interact` ties an animal to the hand with a lead
and takes the lead back; `tie_to_post`, after it, ties the animals a player leads to the fence post
it right-clicks. An animal farther than `LEASH_SLACK` from what holds its lead walks back to it
(`pull`, before anything else it does), and `leash_system` drops the lead of one pulled beyond
`LEASH_BREAK`, of a player gone, or whose post was broken. The client draws the leads
(`mob/leads.rs`).

## Fishing, cooking and the farm

`world/fishing.rs` (shared) holds the rules of fishing: the waits, the bite, the line, and what a
catch is (`catch`: 84 % fish, 11 % junk, 5 % treasure; the glowfin bites at night only). The float
is the mob `MobKind::Bobber`, a projectile, which `server/src/mob/fishing.rs` flies: `use_rod`, from
`handle_player_inputs_system` after `combat::interact`, casts one at a press of the right button
with a rod in hand (the client's `simulate_player_block_interactions` leaves the rod alone) and
draws it in at the next press, `ServerWorldMap::fishing` (`Lines`) keeping the float of each
angler. `fishing_system` flies it (`MobAction::Walk`), floats it on the top of the water it falls
into (`Idle`, `Bobber::in_water`), and after `BITE_WAIT_TICKS` makes it bite (`Attack`, lowered by
`BITE_DIP`) for `BITE_TICKS`. Drawn in during a bite, the catch drops at the angler's feet with an
orb, and the rod wears by `CATCH_WEAR`; a float caught on the ground wears it by `SNAG_WEAR`. A float
whose angler left, died, went beyond `LINE_LENGTH` or put the rod away is drawn in for nothing. Its
`owner` is the angler's name: the client draws the line to that player (`mob/fishing.rs`,
`draw_lines`), plays the cast, the bite and the reel from the float's appearance, its `Attack` and
its removal (`apply_mob_updates`), and bursts bubbles at a bite (`show_bites`). Its model,
`Bobber.glb`, plunges in its Attack clip.

The dishes are foods (`ItemId::food_value`) more filling than their ingredients. `food_effect` gives
an effect as they are eaten (regeneration for the fish chowder and the grilled glowfin, which a full
player may eat), `eaten_remains` the bowl left in the hand, and `crafting_remains` what a craft
leaves in a cell of the grid (the bucket of a bucket of milk, `take_one_from_each_cell`). The
shapeless recipes take families (`ItemTag::RawFish`, `ItemTag::RoastMeat`). The furnace grills the
fish, fries the eggs and bakes the batter and the raw pies (`smelting_result`); a campfire cooks at
once what the furnace cooks into a food.

The hens lay an egg every `EGG_ODDS` ticks on average (`breeding::lay_eggs`, from
`mob_behavior_system`); a sheep shorn grows its wool back as it grazes. An apple sapling grows an oak
of `AppleLeaves`, which `block_ticks_system` makes drop an apple below them one random tick in
`APPLE_ODDS`; broken, they drop an apple one time in four, and oak leaves an apple sapling one time
in sixty (`DroppedItems::drop_block_items`). Compost, used on a crop, a berry bush or a sapling
(`use_block`), grows the crop a stage or ripens the bush at once, both predicted; for a sapling the
server grows the tree one time in two (`BlockInteractions::fertilized`, `ticks::grow_tree`).

`server/src/mob/wildlife.rs` brings the wild animals back: every `RETURN_INTERVAL_TICKS`, each player
has a chance of a herd of the biome (`WorldGenerator::wild_herds_at`, none on a village) appearing on
grass or snow under the sky in `RETURN_RING` around it, at least `AWAY_FROM_PLAYERS` from every
player and `AWAY_FROM_BEDROLLS` from every bedroll, cut so that the animals within `ZONE_RADIUS`
stay under `ZONE_CAP` (`may_return_at`).

## The depth tiers

`world/depths.rs` (shared) is their one definition: `DepthTier` is the caves (y 50 to 20), the depths
(20 to 12) and the furnace (below 12: the shores of the lava lakes, `LAVA_LEVEL` 10, and all that is
lower). `DepthTier::of` gives that of a cell, none unless ground is above it: air, liquids, leaves
and decorations are not ground, so a valley or a sea floor is in no tier. `strength` is 100, 150
and 200 %. A hostile takes the tier of where it appears (`ServerMob::tier`, saved; guards and spawn
eggs too), which multiplies its health (`max_health`), its damage before the difficulty, its
experience and the rolls of its loot, a treasure added in the two lower tiers (`combat::loot`). The
tier of a player multiplies its spawn attempts and its cap (`player_cap`), that of a guard's place
the odds and the number of the guards; the world's cap stays at 40. Nothing on the screen names a
tier as a player enters it; the Codex does.

## The lair and the Ember Mother

`world/lair.rs` (shared) draws the one lair of a world with dungeons from its seed and its terrain,
320 to 1000 blocks from the origin, under land; `generation/dungeon/lair.rs` carves it, after the
dungeons, cell by cell from the seed, whatever the order of the chunks. A world saved before the
dungeons has none. The client works out the same place for the depths compass
(`player/compass.rs`), whose needle spins over the lair and where there is none.

`mob/boss.rs` is the Ember Mother (`MobKind::is_boss`): the behaviour, the pushes, the spawns, the
despawns and the save of the mobs leave her alone. `boss_system` runs after the inputs, puts her
asleep on her island when her lair is loaded, invulnerable, and wakes her when a prey (`is_prey`)
is in the lair (`lair::holds`); 5 s without any, or a peaceful world, where she never wakes, put
her back asleep, healed. 200 points of health, 80 more per other player inside. She keeps to her
arena and melts the blocks in her way. Over half her health she keeps 9 blocks away, throws
volleys of embers, calls Cinderlings (2, one more per player, 5 at most) and rests 6 s in each 15;
under it she hunts, strikes and lights the ground (40 fires at most). Her bar is `BossBar`, sent
when it changes to the players near, and plays the boss music (`ui/hud/boss.rs`). A fatal blow
leaves her to `boss_system`, which drops her loot; gone any other way, she sleeps anew. Beaten: `boss_defeated` in `world.ron`, the lava is obsidian, and `Victory` shows
the credits (`ui/credits.rs`, read from `assets/credits.txt`; `spawn_credits` serves any screen).

## The guardians of the dungeons

`mob/guardians.rs` gives each ruin, crypt, sanctuary and great structure a guardian
(`MobKind::is_guardian`): a kind, a structure and a loot. `GUARDIANS` ties the kind to the structure's name, the plan of the
structure holds the cell it appears at (`DungeonPlan::guardian`, the `G` of the blueprints, in
the main hall, three cells high), and its kind's first drop in `mobs.ron` is the item that is its
own (`guardians.ron`). A later kind of dungeon gets one by a line in `GUARDIANS`, its sites
come with it (`sites_near`). `guardians_system` runs with `boss_system`: it adds the guardian of each site within
36 blocks of a player, unless its place (`GuardianPlace`: the structure and the feet) is in
`Guardians::defeated`, saved as `guardians_defeated` in `world.ron`, or it is alive. Unlike the
boss it is a hostile that `behavior` steps: `hostile::act` hands it to `guardians::act`, which
keeps it within 20 blocks of its place (`ServerMob::home`, going back there and healing without a
prey) and uses its power (`ServerMob::power_wait`): the Thornwarden slows and poisons who stands
within 6 blocks, the Hollow King steps behind a prey it cannot reach (`blink_spot`, a new `passes`
so that the clients put it there at once), the Obsidian Sentinel throws and burns who is within 5
blocks and hurls embers farther; the Iron Castellan parries from the front (`MobKind::guards`)
and bashes away and weakens who is within 3.5 blocks, the Tidecaller drags to it who it sees
within 12 blocks, and the Dunecaller raises Dunelurkers beside it, three at most near it, which
`guardians_system` does (`raise`) since it sees the other mobs; between, it strikes as the
Gnawer (`melee`, `chase_to`). Its
blows leave their effect (`inflicted_effect`). As the boss (`MobKind::is_unique`), a blow never
kills it, no wolf hunts it, and neither an egg, a mod nor the save makes one: `guardians_system`
ends it, drops its loot and its orb, and the players within 32 blocks beat it. Gone any other way
(despawned far from the players, a peaceful world), it comes back whole. Its bar is the boss's
`BossBar`, sent to the players within 28 blocks of a guardian that fights. Its loot: the
Thornblade gives a point of health back for each blow that lands (`combat::drinks_blood`), the
Ember Charm anywhere in the inventory keeps the fire resistance up, the Castellan's Signet the
strength, the Tide Pearl the water breathing (`simulation::CHARMS`, `wear_charm`).

## Maps and waypoints

`world/cartography.rs` (shared) holds what the maps know: `Surface`, the top block of a column as
the minimap scans it (`scan_cell`), the paper maps (`PaperMap`, a square of 128 × 128 blocks on a
grid centred on the origin, `paper_map_centre`, with a `Surface` per column seen) and the
`Waypoints` of a player, kept in its save: its last death (set by `Player::hurt`), the places it
found (`find`, one of a kind within 48 blocks) and its markers (`mark`, at most 64, names of 24
characters). Paper (three reeds), the empty map (eight paper around coal or charcoal), the compass
(four iron ingots around a copper ingot) and the frame of a map (eight sticks around leather) are
crafted (`recipes.ron`); a map drawn and an empty map make a copy, the map staying in its cell
(`copies_a_map`, `craft_result`, `take_one_from_each_cell`). A filled map is `ItemType::Map { id }`.

The simulation does not draw: a right click with an empty map, or on a frame of a map, is told
to the server (`BlockInteractions::drawn_maps`, `frames`), which `world/cartography.rs` (server)
acts upon after the signs and bedrolls: it gives the map an id, fills it around its user, and puts
a map in a frame or takes it back; a broken frame drops its map. Every 5 ticks the map in the hand
of each player fills within 40 blocks; every 20 ticks the village, dungeons and lair of the
regions of the players are looked at (`LoadedGenerator`), and those near enough are found. Every
10 ticks each player is sent the maps it carries or may see in a frame whose revision changed
(`PaperMap`), when they change its waypoints with its home (`Waypoints`), and the frames
(`FramedMaps`). The maps are kept in `maps/<id>.map` of the world (bincode and lz4), written with
the world; the frames in `places.ron` with the signs.

## The seas and the deep caves

`server/src/world/generation/ocean.rs` (`Seas`) adds the life of the seas to the generation, as
a pure function of the seed and the place. Each column of an ocean biome decides its plants and
its reef (`Seas::decorate`, after the terrain of the column): seagrass, a column of kelp whose top
stays under the surface, or, where a slow noise peaks, a reef of the three colours. A column of
chunks may hold a shoal of Glintfins (reefs, shallows) or Shoalbacks (`chunk_fish`, with the
animals). A region of 320 blocks may hold a wreck (`site`, `layout`): a hull of planks 11 long
on a sea floor 9 to 40 deep, turned, rotted, with a broken mast and a chest in its stern whose
loot holds a `TreasureMap` of `ItemType::Treasure { at }`, the chest buried under two blocks of a
column 24 to 72 blocks away, on a shore if one of a few tried is. The wrecks are cached by region
and placed, with their containers, like a structure (`StructureBlocks`), from the regions around
a chunk, since the treasure may lie in the next one. `world/treasure.rs` marks every 20 ticks the
treasure of each treasure map a player holds as a marker named "X" of its waypoints.

Kelp and seagrass grow in water (`BlockId::is_submerged`): their visibility is `Liquid`, so that
they are swum in, breathed in and lit as water, and `is_watery` stands for water in the checks of
the mobs. Placed only into water, broken they leave a water source. The client draws them as their
plant among the blocks and the faces of a cell of water among the liquids (`VoxelShape::in_water`,
`is_water_face`); a column of kelp sways as a whole.

`generation/caverns.rs` (`Caverns`) gives the deep caves of a deep world, from height -1 down to
-56, three biomes by two slow 3D noises (`biome_at`): damp caves (moss on the floors and the
roofs, clay and moss on the walls, pools in the pits, cave vines hanging from the roofs), crystal
caverns (a shell of geodestone with glowing crystal in it, clusters on the floors) and, below -18,
galleries of basalt (magma on the floors, lava in the pits). `decorate` changes the rock next to
the air of the caves (`Caves::carve`, the masks of the chunks around asked as needed) and the air
itself after the ores, so that a cell is the same whichever chunk is generated first. The
creatures: the Mossback, an animal, and the Shardling, a hostile, are born with the animals of their chunk
(`chunk_creatures`, `mob/birth.rs`); the Slagcrawler appears in the dark on basalt and magma (`spawn_kind`), as
the Shardling on geodestone; its bite burns (`inflicted_effect`), as magma does who stands on it
without sneaking (`fire::stands_on_magma`). The fish (`MobKind::is_aquatic`) live in
`server/src/mob/swim.rs`: no gravity in water, still a while, then a swim to a spot nearby or back
to the middle of their kind within 10 blocks (`school`), a dart away from a player within 4
blocks; out of the water they flop toward it. `/locate` finds the nearest wreck by region and the
nearest cell of a cave biome on a grid of 16 blocks at three heights.

The hostiles of the biomes (`server/src/mob/bestiary.rs`, handed their kinds by `hostile::act`)
appear by `spawn_kind` from the floor and the leaves around a dark spot, the biome having no
lookup of its own: the Dunelurker on sand, the Rimeback on snow, the Snatchling on grass by jungle
leaves (`Surroundings::jungle`), packs of Brinefangs in water `BRINEFANG_DEPTH` deep, and the
Gloomborer and the Hushstalker on gloomrock below 0. The Dunelurker buries itself on sand
(`MobAction::Lurk`, sunk to its back, floating, silent on the client) and springs at a prey within
3 blocks. The Snatchling keeps what it steals from the inventory in `ServerMob::pack`, dropped
where it dies (`pack::drop_pack`, without the chest of a donkey's). The Rimeback throws a
`MobKind::FrostShard`, flown by `cinder_system` as the embers, which slows and burns nothing. The
Brinefangs swim as the Drowner and share their prey within 24 blocks (`bestiary::rally`). The
Gloomborer, when the way it found does not reach its prey, bores the natural rock in its way:
the cells go to `Pathing::dug`, emptied after the step as the doors are opened. The Hushstalker
looks for its prey by ear (`bestiary::hear`): no line of sight, but a sneaking player is heard
only within 2 blocks.

## Furniture and decoration

`world/decor.rs` (shared) gives each block of the furniture a `Decor`: its kind (`DecorKind`), the
plain block it breaks, sounds and burns like (`base`) and its item, as `palette` does for the
builder's blocks; the hitboxes, the visibility, the drops and the shapes (`client/.../voxel.rs`,
`of_decor`) follow the kind. The bedroll of older worlds is the red one of sixteen
(`BlockId::is_bedroll`). A bedroll placed is a bed of two blocks (`decor::BED_HEAD`, the bit of
`level` that marks its head, one block beyond the foot away from the player, both turned toward the
foot): the simulation refuses it when the head has no room and breaks both halves together, dropping
one item; the client draws each half as Minecraft does (`VoxelShape::bed`, the look of the head
in `BlockLooks::states`): a mattress 6/16 thick on two legs 3/16 high at its end, 9/16 high in all
(`decor::BED_HEIGHT`), the pillow on the head and no face where the halves meet, its faces cut from
the bed sheets of Pixel Perfection by `tools/assetgen/generate_beds.py`. A lone bedroll, of older worlds,
is a bed of one block. `server/src/world/home.rs` keeps the beds: a click on either half makes its
foot the player's home at any time; at night or in a thunderstorm the player also lies down in it,
unless a monster is within 8 blocks (5 up or down) or another sleeps in it. Sleeping
(`players/sleeping.rs`) is a state of the movement, as sitting: `Player::sleeping`, a `Rest` (the
bed, and how long the player slept, counted by its inputs), part of the `MovementState`, so the
others see the player lying on its back in the bed (`model::lying_feet`) and its own camera is on
the pillow; the client darkens its screen as it falls asleep (`hud::sleep`, black in
`FALL_ASLEEP_MS`) and lights it again once it is up. It gets up beside the bed with the jump or the
sneak key or once the bed is broken (the simulation, predicted), when hurt or at the end of the
night or the storm (the server); a dead player is up. Once every player of the world sleeps, but the
dead and the spectators of a mini-game (`Mods::is_spectating`), and each has slept `SLEEP_MS`
(2.5 s), the time goes to the next dawn, the storm clears and all get up; each sleeper is told to
all with the count. A chair, a bedroll, a pot, a
frame and a canvas are used by a right click; a frame, a canvas and a banner hang on the side of a cell, as a vine, toward the wall they
were placed against. A canvas is a block per picture, one of four of one block or one of three of
two blocks (`SMALL_CANVASES`, `WIDE_CANVASES`): the simulation places the right half beside the left
one, breaks both together like a door, and shows the next canvas at a click, so the client predicts
it all.

Sitting (`players/sitting.rs`) is the passenger's seat of `riding` without a mob: `Player::sitting`,
part of the `MovementState`, holds the chair and the heading; the movement keeps the player on the
seat until the sneak key or the chair broken stands it up in front of it, and the model is drawn
seated as a rider.

What a frame or a pot shows and the patterns of a banner are not in the block. The simulation tells
the server of the frames and pots clicked (`BlockInteractions::displays`) and of the banners placed
with patterns (`banners`); `server/src/world/decor.rs`, after the maps, puts the held item in a frame
(only a plain one: a frame keeps no wear nor id) or turns it by an eighth, plants or takes back the
plant of a pot, drops what a broken frame or pot showed, and sends `Decorations` to every player when
any changed. They are kept in `places.ron` (`displays`, `banners`). A broken banner drops itself of
`ItemType::Banner` with its patterns, which stack to one. The patterns (`BannerPatterns`, six bytes:
pattern and colour) are dyed at the crafting grid by dyes of one colour laid in the shape of the
pattern around the banner (`dye_banner`, before the recipes); the client draws them as a picture
over the cloth (`client/src/world/decor.rs`), and the item framed or the plant potted with the look
of a dropped item.

## The signal

A machine's power is a number from 0 to 15, held by the blocks themselves: `world/signal.rs`
(shared) gives each block of the signal a `SignalBlock` (its kind, the block it breaks and sounds
like, its item) and keeps its state in `BlockData::level` (`signal::state`): the power of a wire or
of a daylight sensor, a lever on, a button or a plate pressed, a lever or a button on a wall, the
delay (1 to 4) and the output of a relay, the output of an inverter, the power (low four bits) and
the mode of a gauge, a ram out, an ejector triggered, the facing up or down of a ram, its head and
an ejector (their horizontal facing is the `direction`), and the last power a door, a trapdoor or a
fence gate received (`ON`). So the state is saved with its chunk and reaches the clients as any
block change; the client only draws it (`voxel.rs`, `of_signal`: `BlockLooks` keeps a look per
state of each block of the signal, a wire reaches out to what it is linked to, as a fence) and hears
it (`audio/blocks.rs`, `signal_sound`). A right click on a lever, a button, a sensor, a relay or a
gauge is simulated by both sides (`use_signal_block`), the ejector opens as a chest of nine slots
(`OpenContents::Ejector`). The blocks and items of the signal are engine blocks and items, named in
Rust because their behaviour is; their properties (break times, boxes, drops, light, flags) and their
recipes are in `assets/content/rustcraft/signal.ron`.

The rules: a wire carries the highest power around it, one less than a wire it is linked to (beside
it, or a block up or down where nothing blocks the way: `linked_wires`), and gives its power to the
components beside and below it; a source gives 15 (a sensor its level) to its six neighbours and
charges the whole block it is fixed on, as a relay, an inverter or a gauge charges the block it
points to; a charged block (`conducts`: whole, solid, not of the signal) passes that charge to its
neighbours, wires included, and the block a wire lies on passes the wire's power to the components
around it, not to wires. A relay gives 15 forward while it receives power from behind, after its
delay; an inverter gives 15 while it receives none; a gauge gives the power behind it (or the
fullness of the chest, barrel or ejector behind it, `fullness`) if not lower than the highest at its
sides, or the difference in subtract mode. A lamp lights while powered (`LitSignalLamp`, 15 of
light, which the light engine takes as any glowing block). A door, a trapdoor or a gate turns when
the power it receives comes on or goes off, so that a player may still open or shut it. A ram
receives from every side but its front, and pushes up to `MAX_PUSHED` (12) blocks into the first
free cell; what has no collision, a door or a block of the signal lying on another breaks, and
nothing moves past bedrock, obsidian, a block that holds something by its position (a chest, a
furnace, an ejector, a sign, a frame...) or a ram that is out. A grappling ram pulls the block in
front of its head back. An ejector throws the first stack of its nine slots: an arrow is shot, a
bucket of water or lava poured, an empty bucket filled, any other item thrown. `power_at(world,
pos)` is what any block at a position receives: what the powered rails and the logistics read.

The server simulates it (`server/src/world/signal.rs`, after the flow of the liquids): a
`SignalSim` keeps a queue of positions to evaluate and the actions to come by tick. Every block
changed in the tick (by a player, a fire, a flow) wakes the blocks the signal acts on within two
steps of it (`notify`), a chest whose contents changed the gauges beside it; a chunk loaded has all
its blocks of the signal evaluated again (`ChunkMap::take_loaded_chunks`), its pressed buttons
spring back in time and its sensors are followed, so the state of a world loaded is recomputed
deterministically. Each tick runs, in order, the plates (pressed by the feet of the players, the
mobs and the dropped items, let go 10 ticks after), the sensors every second (the daylight, 0 at
night, 15 at midday, of the cell under the open sky; inverted, 15 minus it), the actions whose tick
came (a relay's output after its delay of 2 to 8 ticks, a button let go, a ram pushing or drawing
back, an ejector throwing), then the queue: a wire changes at once and wakes its neighbours, so a
line of wires settles within the tick. The evaluations and the actions of a tick are capped at
`MAX_SIGNAL_UPDATES` (4096): the rest waits for the next tick, so that a large machine or a clock
never freezes the server. Everything runs in a fixed order (a queue, events by tick then order,
changes sorted), so a machine behaves the same each time. The server then drops the items of what
broke, throws what the ejectors threw, and lifts the players and the mobs standing where a ram
pushed a block, which makes lifts.

## The logistics

`world/logistics.rs` (shared) holds the rules of what moves the items of a base, and
`server/src/world/logistics.rs` runs them after the signal, every tick. The funnel, the conveyor
and the harvester are blocks of the signal (`SignalKind::Funnel`, `Conveyor`, `Harvester`): the
signal sets `state::LOCKED` on a funnel or a conveyor that receives power, which stops it, and has
a harvester act as an ejector does, once each time the power comes on (`Action::Harvest`). Their
state is in their block, and a funnel holds its items in a `Container` of which it uses the first
`FUNNEL_SLOTS` (5), as an ejector its first nine (`container_slots`): all of it is saved with the
world, and the client draws each block in its state (`voxel.rs`, `of_signal`).

- A funnel points down, or, placed against the side of a block, into it (`funnel_output`). Once in
  `FUNNEL_TICKS` (4) ticks, the funnels spread over them by position, each takes in the items lying
  on it (whole stacks, as they fit), passes one item of its first stack the target takes on
  (`insert`: a chest, a barrel, an ejector or a funnel in its slots, the two halves of a large chest
  one after the other; a furnace what it smelts from above and its fuel from a side; an alembic its
  ingredients from above, a fuel or an empty vial from a side), then takes one from the container
  above it (`extract_one`: the first stack of a container, what a furnace made, a potion an alembic
  is done with). The moves of a tick stop at `MAX_TRANSFERS` (512); the rest waits.
- A conveyor carries, at `CONVEYOR_SPEED` (1.5 blocks/s) toward its direction (away from who laid
  it), the items lying on it, drawn to the middle of the belt, and the mobs standing on it where
  they have room (the server); a player standing on it is carried by the movement both sides
  simulate (`conveyor_push`, in `apply_wished_direction`), so the client predicts it.
- A harvester reaps the ripe crops of the three cells in front of it (`harvest`, `growth::reaped`)
  and sets their sprout (a bush without its berries) in their place; the server rolls their drops,
  keeps a seed for the sprout, and puts the rest in the container behind it, or drops it where the
  crop stood (`signal.rs`, `gather`).
- An ejector plants a seed or a sapling it throws on the soil in front of it (`planted`), and the
  server feeds a food it throws to an animal in front of it that eats it (`breeding::feed`), which
  then wants a mate or grows up sooner; an animal not tamed is never tamed so.

The server notes where the funnels and the conveyors are (`Logistics`) from the chunks the signal
takes as loaded and the blocks changed in the tick. A chest placed beside a chest alone that faces
the same way, on its left or its right, joins it (`container::join_placed_chest`, in the placing
of a block): the `level` of each holds the side of the other (`container::joined_side`), which the
client draws as one chest two blocks wide, from the side as the chest sees it unturned
(`joined_side_unturned`, `VoxelShape::joined_chest`, then turned with the block), and a half removed or replaced leaves the other alone again
(`ChunkMap::set_block`, `remove_block`). The two are a large chest (`container::large_chest`):
they keep a container each, the player who opens either uses both, the first half in the slots
of a chest and the second in `second_half_slots` (after those of the anvil), and the server sends
the other half with the open chest (`PlayerUpdateEvent::open_chest_half`). The sort button of the panel
(`InventoryAction::Sort`) gathers the stacks of the open chest, or of the backpack, into full
stacks lined up by category and item; both sides simulate it.

The server counts the players who have each chest open, by the chest of its lid (the first half
of a large chest, `container::chest_lid`), and tells each player the lids open within 64 blocks
when they change (`world::chest_lids`, `ServerToClientMessage::ChestLids`): a player who closes
the chest, walks away from it or leaves no longer counts. The client (`world::chest_lids`) draws
such a chest as a model of its own, its body and its lid cut from its faces
(`BlockLooks::chest_meshes`), with the chunk material in the light of its cell; its cells go into
`ChunkMap::open_lids`, which the chunk meshes leave empty and see through, so its chunks are
meshed again once as it opens and once after it shut, never while its lid swings (90° in 0.25 s,
eased).

## Electricity

The official module `rustcraft:electricity` (requires `rustcraft:engineering`; a world saved
before it gets it on when engineering is, `WorldManifest::adopt_new_modules`) adds generators,
batteries, cables, overhead lines and the machines they run (`docs/rfcs/electricity.md`). Its
blocks and items are engine ones, named in Rust because their behaviour is; their properties,
recipes and numbers are in `assets/content/rustcraft/electricity.ron`, whose optional
`power: (watts, capacity, cost)` field of a block (W, kJ, kJ) the engine converts at load into
integer millijoules, per world tick for a rate (`specs.rs`: 1 W is `MJ_PER_TICK_PER_WATT`, 50 mJ a
tick), so that the balance is exact and the saving lossless.

`shared/src/world/power/` is the model, pure logic over a `ChunkMap` (the same code can run a
vehicle's grid): what each block is (`kinds.rs`: `PowerKind`, its `Role` of conductor, producer,
storage or consumer, and the bits of `BlockData::level` in `state`), its numbers (`specs.rs`),
the state a device keeps (`cell.rs`: `PowerCell { energy, work, depth, timer }`, held by the
chunk map as the furnaces are, for the batteries, generators, induction furnaces, drills, Tesla
coils, rods, air regenerators and ship plugs only), the networks (`net.rs`: `PowerSim`), the
split of a tick (`balance.rs`), what each device does with its share (`devices.rs`), the drill's
digging (`drill.rs`), what a device is doing or why it does not run (`status.rs`: `PowerStatus`, named by `power.status.*` in
the lang files), the multimeter's readings and the messages (`msg.rs`), the units players read
(`units.rs`), the world as the free producers read it (`world.rs`: `sun_factor`, `wind_factor`
and its gust, `water_score`, `rotor_blocked`, pure functions the client runs too) and the overhead
lines with the sight a line or an arc needs (`lines.rs`), the networks aboard a vehicle
(`aboard.rs`) and the air regenerator's air (`regen.rs`). The fuel of a generator and the items of
an induction furnace are a `Furnace` of the usual store, so the dialog, the funnels and the
saving of the furnaces work on them unchanged; `tick_furnaces` leaves those two to the power.

- **Networks.** A node is a loaded electrical block but an open breaker; nodes that share a face,
  or two poles joined by a line, are one network. The sim keeps an index of the nodes to their
  networks and floods again only what a change reaches: a block whose node signature changed
  (whether it is a node, its kind, whether it conducts, `notify`: a cable going live, a battery's
  bars or a generator lit rebuild nothing), a chunk loaded (`load_chunk`), a line strung or cut
  (`PowerLines::version`), a breaker the signal opened or closed. The networks holding a seed
  are dissolved and flooded again from the sorted seeds, at most `MAX_REBUILD_NODES` (65 536)
  nodes a tick; the rest wait, their nodes in no network meanwhile. There is no hook for a chunk
  unloaded: once a second `check_unloaded` floods again a network one of whose chunks is gone. A
  network over `MAX_NET_NODES` (32 768) is too big and moves nothing. Everything runs in a fixed
  order (sorted seeds, networks by id, lists by position), so a base behaves the same each time.
- **The balance**, each world tick and network (`PowerSim::step`, `devices::step_net`): each
  producer offers what it can (a panel its sun, a turbine its wind, a wheel its water, a
  generator its rated power while a fuel burns or waits in its slot), each consumer asks what it
  needs (nothing while idle), each battery may take and give up to its rate. The free producers
  give first; the generators burn only for the rest, and to charge the batteries; the batteries
  give only once every producer gives all it offers; then every consumer gets the same share of
  its want (the satisfaction), and works that much slower. The shares are integers split by the
  largest remainder, so that no millijoule is made or lost: made and discharged are delivered,
  charged and lost (the free energy nobody used). A producer or a consumer that receives the
  signal (`signal::power_at`) offers and asks nothing; a breaker that receives it opens
  (`SIGNAL_OPEN`, beside the `MANUAL_OPEN` of a right click, which only takes an opening by hand
  back while the signal holds it, `use_power_block`). What a free producer reads of the
  blocks around it (its sky, its rotor's disk, its water) is read again only every
  `SKY_REFRESH_TICKS` (5 s) or `ROTOR_CHECK_TICKS` (2 s). A strike a rod takes is outside the
  balance (`nearest_rod`, `strike`): its energy goes straight into the batteries of the rod's
  network, past their rate, up to their capacity. Each network keeps its last `READING_TICKS`
  steps and each device its rate and its status, for the multimeter.
- **The looks in the blocks.** Only coarse visual stages live in `level`, with hysteresis, so
  that a flow does not re-mesh a chunk each tick: a cable `LIVE` (at once when its network moves
  energy, out after `LIVE_OFF_TICKS` without, never sooner than `LIVE_HOLD_TICKS` after it last
  changed), a drill or an air regenerator `WORKING` and a ship plug or a shore socket `LIVE` by
  the same rule, a breaker open, a battery's 0 to 4 bars (changed past a margin of
  `BAR_MARGIN_PERMILLE`). The lit generator, the lit induction furnace and the
  hot rod are blocks of their own, for their light. A gauge with a battery behind it reads its
  fullness (`signal::fullness`, `battery_fullness`).

The server (`server/src/world/power/`) runs it in a resource `Power`, under `PowerModule`
(`FeatureSet::Power`, gated by the module). `power_system` is in the chain of
`SimulateStage::BlockChanges` after `logistics_system`, so that the funnels feed the generators
first, and before `tnt_system`. A tick of it, in order:

1. The first tick of a world: the sim made afresh, the chunks loaded so far given to it, and the
   chunk map set to keep logs of its own of the chunks loaded and the blocks changed
   (`keep_power_loaded_chunks`), since the signal drains the shared ones before the power runs.
2. The chunks loaded since (`take_power_loaded_chunks`) and the blocks changed
   (`take_power_changed_blocks`) seed the sim; once a second, `check_unloaded`. The lines of a
   pole among the blocks changed that is no pole any more are cut (`lines::cut_power_lines`), a
   spool dropped for each: from this log, which no other system drains, a pole is cut within a
   tick whatever took it away, a mod after every other system of its tick included. The lines
   tied in a chunk loaded, at the first tick each chunk, to a cell that is no pole are dropped
   (`lines::drop_loose_power_lines`): a pole gone where the change log could not tell it.
3. `rebuild`, then `step`, with a `PowerContext`: the tick, the time of day and its daylight, the
   weather, the boxes no blast breaks a block in (the TNT's shields, or the whole world while
   `blast_breaking` is off), where no drill digs either, whether drills may dig at all (the
   rule `drilling`: off, a drill asks nothing and says `ForbiddenByRule`), and the shore sockets
   a ship plug rests against (the plug links, below), each asking the room of its plug's buffer.
4. The effects: the gauges beside a battery whose fullness changed, and beside the containers a
   drill filled, are woken (`SignalSim::notify_container`); what a drill dug and no container took
   falls on top of it (`drill::deliver`), and the pipe of a drill broken is taken away, into chunks loaded later if
   need be (`drill::pull_pipe`, `Power::pulls`); each Tesla coil ready looks for the nearest
   hostile mob tamed by no one, neither boss nor guardian, within `TESLA_RANGE` (8) of its top and
   in sight, hurts it through `spells::hurt_mob` and sends the arc to the players within
   `ARC_REACH` (64), `MOST_LOOKS` (64) coils a tick at most (`tesla::zap`).
5. The blocks the power changed in its turn wake the liquids and the signal, which ran before it,
   so that a shaft dug beside water fills.
6. The multimeters' probes of the tick are answered (`answer_probes`), within the reach of the
   player's hands and a block.

The overhead lines are world state, as the ziplines: `ChunkMap::power_lines`, strung and taken
down by a wire spool on two poles in `shared/src/players/blocks.rs` (`string_line`, simulated
by both sides; `lines::may_link` holds the rules: `LINE_REACH` 32 between the ties, in sight,
`MAX_LINES_PER_POLE` 4), cut with a spool dropped each when a pole goes (by `power_system`,
step 2), and sent whole to every player
when they change and at join (`broadcast_power_lines_system`). The weather hands a strike it drew
to the rods (`strikes::rod_takes_strike`, the nearest within `ROD_REACH` 64 that sees the sky,
under no veil, receiving no signal) and plays `power/strike` there (`ModSound`).

The cable, the pole, the solar panel, the rod, the Tesla coil and the drill's pipe are
decorations to the mesher, but a flowing liquid treats them, as every electrical block, as walls
(`liquid::stands_in_liquids`): water does not wash a base away.

Saving: the cells of a chunk go to `<world>/power/<x>_<y>_<z>.bin` beside its furnaces
(`container_files.rs`, `POWER_DIR`, bincode then lz4), the lines to `WorldMeta::power_lines` in
`world.ron`. The networks are never saved: they are flooded again at load, the same each time.

The messages are `PowerMsg`, in the envelope of the features (`FeatureCodec`, feature
`rustcraft:electricity`, `POWER_FEATURE`), all four declared at once: `Probe { at, vehicle }`
(client to server, at once and every 10 ticks while a multimeter aims at an electrical block, of
the world or of the grid of the vehicle named), `Reading` (the answer: the device and its network
over the last second, and the vehicle), `Lines` (every line, at join and on change) and
`Arc { from, to }` (a Tesla coil's strike).

Aboard the vehicles (`docs/rfcs/electricity-aboard.md`): a vehicle's grid is a `ChunkMap` of its
own, and the sim is generic over one.

- **A sim per vehicle.** `Power::vehicles` holds a `PowerSim` per vehicle
  (`PowerSim::for_vehicle`), dropped with its vehicle, never saved but rebuilt from the blocks;
  a piece split off starts a fresh one. `aboard::vehicle_power_system` (in `FeatureSet::Power`
  and `FeatureSet::Vehicles`) runs right after `power_system`, in the same world tick, with the
  world's daylight and weather: for each vehicle, the shared `step_vehicle` takes in its grid's change logs,
  rebuilds and steps with an `Aboard` (the world around it, its pose, its tank, what its physics
  asked of its motors and ion thrusters since the last world tick, its plugs plugged in). A
  vehicle with any chunk of its box loaded runs whole (`touches_loaded_chunks`); one wholly over
  chunks not loaded stands still, as the world's networks there do. Nothing of the world's
  effects runs aboard: no gauge, liquid, signal, drill, strike or Tesla coil.
- **The devices aboard.** A panel sees the sky when its grid cells above it and the world's
  column above its world position are free and its chunk of the world is loaded; its sun is
  times `max(0, up · Y)` of the grid's up (`Sun`). In the Void (`world::in_the_void`, where
  `ChunkMap::air_at` is 0) a panel, aboard or not, gives `VOID_SUN_FACTOR` (2) times its noon
  power, whatever the daylight and the weather. A combustion generator aboard burns the
  vehicle's tank (`Vehicle::fuel`, in furnace ticks of `FUEL_MJ_PER_TICK`), none while it burns
  for free, and is lit by the cables' rule; a fuel used on it goes into the tank
  (`fuel::is_burner`). The kinds that need the world (`PowerKind::works_aboard`) say
  `NotOnVehicles` there and do nothing; the vehicles' own (`works_in_world`: the ship plug, the
  electric motor, the ion thruster) say `OnlyOnVehicles` in the world.
- **What a step leaves.** Its look changes are sent as changed cells (`Vehicle::touch`) without a
  new revision nor a new body. The vehicle keeps its batteries' charge (`Vehicle::charge`), what
  each motor and ion thruster got as a share of its rate (`power_fed`, sorted by cell for a
  binary search, `power_share`) and whether they got at least half of what they asked
  (`powered`). `VehicleView` and `VehicleMotion` carry `charge` and `powered`: the motion of a
  vehicle whose charge changed is sent even at rest, and every vehicle with a charge or a motor
  is told again once a second, at the world tick of the second its id falls on. A vehicle's
  device cells are saved with it (`server/src/vehicles/save.rs`, `vehicles.bin` version 3) and
  carried by `Vehicle::split_off` to the piece that keeps their block.
- **Propulsion** (`server/src/vehicles/forces.rs`, at 60 Hz). The fuel engines give the drive
  first; what they leave is asked of the electric motors together, in motors at full power
  (`Vehicle::ask_drive`, the most of the steps since the last world tick), and each ion thruster
  asks its throttle (`ask_power`). The networks aboard serve the drive in their order, the
  running motors of each sharing what those before left, so that a motor a lever holds, or one on
  a network that cannot feed it, leaves its part to the others; a drive no motor could serve
  counts as asked for `powered`. A motor adds `ENGINE_POWER` times its share got (what it got over
  its rate), an ion thruster `ION_THRUST` (a third of a thruster's) times its throttle and its
  share, with no air factor, no fuel and no ergol. A propeller with no grip at all (the Void) asks
  no drive, so that neither fuel nor power is spent there, and the handbrake asks none.
- **The shore** (`server/src/world/power/plug.rs`). Before the world's step, `plug::links` finds
  each ship plug of a vehicle at rest (anchored, or slower than `PLUG_REST_SPEED` at the plug;
  one linked stays so up to twice that) whose front, felt `PLUG_REACH` before its centre through
  the pose, is in a shore socket of the world; a socket takes one plug. Each linked socket asks
  the room of its plug's buffer, up to its rate (`plug::rooms`, `PowerContext::sockets`); what it
  is delivered goes into that buffer, the plug's `PowerCell::energy` (`plug::deliver`). In the
  vehicle's step right after, the plug offers what its buffer holds, up to its rate, after the
  free producers and before the generators burn the tank, and spends only what its networks used;
  unplugged, it still gives what is left. The two sims never join: what the shore delivered is
  what the ship took plus what waits in the buffer.
- **The air regenerator** (`regen.rs`, a consumer of the world only, beside the rooms of
  `rustcraft:space_living`). The power step delivers into its cell while its room takes air
  (`RegenRoom`, noted in the cell's `timer`); then `server/src/world/rooms.rs`, after every block
  change of the tick, turns what it was delivered into air (`REGEN_AIR_PER_TICK`, half an air
  generator's `AIR_PER_TICK`, at its full rate) for the room its vent faces (`generator_cell`),
  notes whether that room takes more for the next tick's want (`Full`, `NotSealed` otherwise),
  and keeps the room's air in its cell with the vent cell it breathed through
  (`regen::keep_air`) for a room found anew, as an air generator keeps its in its furnace. The
  rooms keep the regenerators they know: those placed are noticed, and the power cells are looked
  through once a second for those whose chunk loaded.

The client (`client/src/world/power/`) draws what the blocks hold and what the server says:

- Looks: `of_power` in `voxel.rs` (the cable's arms toward every electrical block around it, the
  pole, the breaker open or closed, the battery's bars), the live cable's texture animated
  (`PowerCableLive.anim.ron`) and glowing, as the hot rod's (`materials::glows`); the dialog of
  the generator (its fuel only) and of the induction furnace (a bolt for its satisfaction where
  the flame was) in `ui/hud/inventory/furnace.rs`.
- Rotors (`rotors.rs`): the turbines' blades and the wheels' paddles, entities for the nearest
  within `ROTOR_DISTANCE` (96), turning at the speed the client works out itself from the same
  pure functions as the server (the wind of the weather, the tick and the place; the water around
  a wheel), blurred past a speed; a turbine whose disk is blocked shows its hub only. No message
  makes one turn.
- Lines (`lines.rs`): sagging cables from tie to tie, as the ziplines', drawn again only when
  the lines change. Arcs (`arcs.rs`): a jagged violet-white bolt for each `Arc`, through the
  lightning's pass, for `ARC_SECONDS` (0.25).
- The multimeter's card (`meter.rs`): a HUD card at the top right in the F3 cards' style while a
  multimeter is held and aimed and no screen is open, with the last 30 seconds drawn from the
  readings. It aims at the grid of a vehicle as building aboard does
  (`vehicles::building::aims_at_grid`), the nearest hit winning, and names the vehicle in its
  probe.
- Aboard: the driver's line over the hotbar (`ui/hud/mount.rs`) shows the charge of the
  batteries aboard and whether the motors and ion thrusters are short of power; the ion jets glow
  cyan (`vehicles/effects.rs`); the electric motors whine and the ion thrusters hiss, loops of the
  vehicles (`audio/vehicles.rs`).
- Sounds (`sound.rs`): a hum near the lit generators, the lit induction furnaces and the drills
  at work, the whir of an air regenerator at work, the swish of the nearest turbine turning, a
  zap with each arc; the clack of a breaker and the click of a shore socket whose energy starts or
  stops flowing (`LIVE`) are sounds of the blocks (`audio/blocks.rs`, the world's only: a plug
  aboard is heard by its socket), the strike a rod takes the server's. Particles
  (`effects.rs`): smoke over the lit generators, dust and sparks at the head of a drill at work,
  sparks off a hot rod.

## The progress of a player

`players/progress.rs` (shared) is what a player achieved in a world, `Player::progress`, kept in its
save: 22 achievements, all earned through `Player::earn`, which ignores the creative mode: nothing
is earned there, though what was taken there is if held back in survival.
`world/progress.rs` (server) looks every 10 ticks at what a player holds and wears, where it is
(tiers, dungeons, lair) and the night it lives through; kills, trades, births, the bedroll and the
boss earn theirs where they happen, and so does an enchantment (`Player::enchant`). A player is told of its `Progress` alone, with what it has just earned, when it joins
and when it changes: the client shows toasts (`ui/hud/progress.rs`) and the Progress tab of the
Journal (`ui/menus/progress.rs`). `Progress::stats` counts the play time, the lowest height, the
blocks mined, the creatures beaten and the deaths, all but the time in survival only; it is sent
once a second at most, and shown on the same screen and in the credits.

`Progress::steps` holds the `FirstStep`s whose hint is over: `ui/hud/first_steps.rs` shows that of
the first one left, top left, with the keys bound, in survival, unless the Interface settings
turn the hints off, and never in a session of the official network (`SessionOrigin::network`)
nor in a game of the bench (`BenchSession`), whose mini-games may play in survival.
The server sees the wood cut and the torch placed; the client tells
(`ClientToServerMessage::FirstStep`) the others, and those left after a while. The last points to
the achievements. A player saved before they were has them all done.
