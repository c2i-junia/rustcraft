# Gameplay: combat, mobs and progression

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

## Damage, death and respawn

Every hurt goes through `Player::hurt` ([prediction](prediction.md)), which only survival takes. A dead player is one
with no health. `drop_on_death_system` (`world/dropped_items.rs`, `DroppedItems::drop_on_death`)
empties the inventory of a dead survival player where it died, its slots, crafting grid and
cursor stack, each stack popping in a random direction as from a broken block, and closes its
table, chest or furnace; creative keeps everything. A dead player picks nothing up, so its
items lie there for the usual 5 minutes (`LIFETIME_TICKS`). `Respawn` (`handlers::respawn`)
brings it back at its bedroll while the bedroll stands (`home::respawn_position`), else at the
spawn (a home whose bed is gone is forgotten, and the player told), in full health and fed (food 20, saturation 5), breathing, put out and no longer
dragged (`Player::respawn`).

## Armour

`players/armour.rs` holds it: `ItemId::armour()` gives the `ArmourPiece` and `ArmourMaterial` of an
item, as `tool()` does a tool's. The pieces worn are stacks of the inventory in the slots 75 to 78
(`armour_slots`, helmet first), so they are predicted, saved, sent to their player and dropped at
death with the rest, and a save without them loads; `takes` refuses any other piece in a slot, and a
quick move puts one on when nothing is open. `Player::hurt` gives the hit to `Player::absorb`: each
point of armour absorbs 4 % (a suit is 7 points in leather, 11 in bronze, 15 in iron, 19 in diamond,
20 at most count) and each piece worn wears by one, then breaks. Health going by whole points, what
is left is counted in hundredths and the rest carried to the next hit (`armour_carry`).
`DamageSource::is_absorbed_by_armour` says which hits it stops: the mobs', embers included, the arrows, fire and
lava; not drowning, hunger, the void nor falls (armour does not soften a landing). Protection
(Enchantments, below) adds to what `absorb` takes, 90 % at most. `PlayerUpdateEvent::worn` (`Inventory::worn`) tells the
others what a player wears, and the client's `player/armour.rs` puts it on the model: boxes around
the parts of the body, children of them, cut from `graphics/armour/<material>.png`, laid out as a
skin with the leggings in the second layer. `tools/assetgen/generate_armour.py` draws every texture of the
armour. The bar (`ui/hud/armour.rs`) shows above the hearts.

## The off hand

The off hand, the left one, is a slot of the inventory as the armour, `OFFHAND_SLOT` (109, after
the second half of a large chest), so it is predicted, saved, sent to its player and dropped at
death with the rest. The key of the hands (X, `GameAction::SwapHands`; F and a double jump fly)
sends `InventoryAction::SwapHands(slot)`: in the game with the selected hotbar slot, in the open
inventory with the slot under the cursor; a shift-click puts a shield there. A right click places
from it when the selected slot holds nothing that places (`blocks::placing_slot`): a torch beside a
pickaxe. A shield there is raised first (`shield::shield_slot`). `PlayerUpdateEvent::off_hand`
(`Inventory::off_hand`) tells the others, and the client's `player/off_hand.rs` draws it in the
left hand of the model and, in first person, in the lower left of the screen.

## Combat

A left click on a mob within reach (3 blocks, 5 with the spear) is a blow
(`server/src/mob/combat.rs`, `interact`): `MobKind::blow_damage(held)` (the weapon's
`attack_damage`, 1 by hand, half again with an axe on a Stumpling), 10 ticks of invulnerability
(`ServerMob.hurt_ticks`), a knock back of 6 blocks/s away from the player, and the wear of the
weapon (1 for a sword, 2 for another tool). A hit animal flees for 5 s; a hit hostile takes the
player as its prey (`hostile::provoke`). A killed mob is removed and drops its loot
(`combat::loot`) as dropped items. The client tints a hurt mob red and plays its hurt sound when
`ServerMob::damage` rises in the state of a mob (`MobStates`).

The blows have a rhythm (`shared/src/players/melee.rs`). Each `WeaponClass` recharges in its own
time (hand 0.4 s, sword 0.5 s, pickaxe, shovel or hoe 0.65 s, spear 0.75 s, axe 1 s); a
`Recharge` counts it from the inputs alone: every press of the left button is a swing, whatever
it meets, and so is a full recharge while it stays down; changing the item held starts it again.
The server keeps one per player (`ServerWorldMap::recharges`) and is the only judge of the damage:
`melee::blow_damage` gives a fifth of the weapon's damage to a hurried blow and all of it to a
full one (0.2 + 0.8 × charge²), half as much again for a critical one (`is_critical`: full, while
falling, neither flying nor swimming). A full blow of a sword on the ground sweeps (`sweeps`,
`in_sweep`): the other mobs within 2 blocks of its target and in front of the player take a third
of its damage, but the tamed animals and the villagers. `ServerMob::struck` tells the clients what
made the last blow special; `MobHurt` carries it, for the sparks (`mob/strikes.rs`) and the sounds
(`Sound::CriticalHit`, `Sound::Sweep`). The client counts the same `Recharge` from its own inputs
for the gauge under the reticle (`ui/hud/recharge.rs`). The mace (`WeaponClass::Mace`, 1.4 s) is
the slowest and throws back 2.2 times as far (`WeaponClass::knock_back`).

A left click on another player within reach, before any mob and block, is a blow on that player
(`combat::interact` into `PlayerBlow`, landed by `combat::land` once all the inputs of the tick
are in): the same damage as on a mob (`blow_damage`, critical, weakness, sharpness), 10 ticks of
invulnerability (`Player::hurt`, `INVULNERABILITY_TICKS`, during which a blow swings for nothing),
the armour's share (`DamageSource::Player`), a raised shield that parries it (an axe knocks it
down), a knock back of 5 blocks/s for a full blow away from the striker, and the weapon's wear,
life steal and the striker's tiredness. It lands only while `ServerWorldMap::duels` lets it:
`WorldRules::pvp`, kept there by `apply_rules_system`, and the teams of the mods
(`players.set-team`), whose members never hurt each other; the arrows of the players follow the
same rule (they pass through). A player killed so dies of `DeathCause::Slain(striker)`, which the
death screen names, and its death is queued for the mods with its killer (`ModEvent::Died`). The
client takes the click out of its block prediction when the ray of the eyes meets a mob or
another player first, as the server does, and tints a player whose health drops red for 0.3 s as
it does a hurt mob (`player/hurt.rs`).

## Shields, crossbows, throwing axes

The shield (`shared/src/players/shield.rs`) is raised by holding the right button, from the
selected slot or, as in the other hand, from anywhere in the hotbar while the hand holds a melee
weapon or nothing (`shield_slot`). `raise_shield` runs with `draw_bow` in the movement: the raise
(`Player::shield_ms`, up after 250 ms) and the time a knocked-down shield stays down
(`shield_disabled_ms`, 5 s of input) are part of the `MovementState`, as the shield halves the speed
and stops the sprint. Every source of a hit asks `Player::parry` first with where the hit comes from:
a raised shield parries what comes from the front half (`shield::in_front`), wears by the damage, and
counts `Player::parries`, which the clients hear (`Sound::ShieldBlock`). The hostiles' blows
(`hostile::strike_player`), the embers, the arrows and the Ember Mother's blow go through it; the
Roller's charge and the Ember Mother knock it down. A parried arrow falls as an item. The
Stumpling parries the player's blows from its front with its bark (`MobKind::guards`,
`ServerMob::parries`, heard the same); an axe (`WeaponClass::breaks_shields`) knocks it aside for
4 s (`ServerMob::guard_down`) and lands.

`players/bow.rs` draws three weapons (`full_draw_ms`): the bow, the crossbow (1.25 s to load, it
shoots only once loaded, a bolt of 11 points that flies 1.3 times as fast and pierces two creatures:
`BowShot::pierce`, `ArrowFlight::pierce_left`; a piercing bolt goes through what it already hurt)
and the throwing axe (thrown out of its stack of 16, it falls back as an item where it ends). All
three fly as `MobKind::Arrow`; `BowShot::ammo` says what is picked up again.

## Status effects

`shared/src/players/effects.rs` is the generic system the potions use: an `EffectKind`
(poison, burn, slowness, weakness, regeneration, and those of the potions below), a level and the
ticks left (`Effect`), one at most
of each kind in `Player::effects` (`StatusEffects::give`: the higher level wins, at the same level
the longer time). The server gives them (`Player::give_effect`, never in creative) and counts them
down once a tick (`status_effects_system`, `Player::tick_effects`): poison takes a point every 25
ticks (halved by level) but never the last, burn every 20 ticks and may kill (`DamageSource::Fire`),
regeneration heals every 50; slowness sets `Player::slowness`, part of the `MovementState`
(15 % per level), and weakness takes 2 points per level from a blow (`StatusEffects::weakened`).
They are saved with the player, sent in `PlayerUpdateEvent::effects` and shown at the top left of
the HUD (`ui/hud/effects.rs`). The Drowner's grip slows, the Bramble's thorns poison, the Gnawer's
bite weakens (`hostile::inflicted_effect`), an ember burns. A bucket of milk, from a cow with a
bucket, takes them all away (`blocks::drink_milk`).

The potions add six: healing is instant (`EffectKind::is_instant`: `Player::take_effect` heals 4
points per level and keeps nothing), night vision is drawn by the client alone
(`night_vision_system` sets `ChunkShading::night_vision`, which `chunk.wgsl` reads as a floor of
light: nothing is darker than three quarters of the full light of the blocks; it fades in and out
and flickers in its last 10 s), water breathing keeps the air from running out (`Player::breathe`),
fire resistance turns away every hit of `DamageSource::Fire` and `Lava` in `Player::hurt` (the
burning, the lava, the magma, an ember's burn), swiftness sets `Player::swiftness`, part of the
`MovementState` beside the slowness (20 % per level, `StatusEffects::speed_factor_of`), and
strength adds 3 points per level to a blow (`StatusEffects::weakened`, which weakness lowers).

## Alchemy

`shared/src/world/alchemy.rs` holds the rules. The alembic (`BlockId::Alembic`) holds a `Furnace`
as a furnace does (`BlockId::holds_furnace`): placed, broken, saved in the furnace files, opened by
`InventoryAction::OpenFurnace` into the same three slots. `Furnace::tick_as(Station::Alembic)`
ticks it by the furnace's rules of fuel, but every `DISTILL_TICKS` (15 s) turns the vial in its
output slot into `alchemy::distilled(input, vial)` and spends one ingredient: water and a mushroom
make the neutral base, the base and an ingredient a potion (`alchemy::RECIPES`), and a potion
with moss (`LONGER`) or a crystal shard (`STRONGER`) is kept as `ItemType::Brewed { longer,
stronger }`, once each: twice the time, or a level more for half the time
(`PotionKind::effect`). `tick_furnaces` (server) never lights an alembic's block. While an alembic
is lent to the inventory (`OpenContents::Alembic`, `Inventory::alembic_lent`), its output takes
what goes in a vial (`ItemId::is_vial`), and a quick move sends a vial there, an ingredient to the
input and a fuel to the fuel slot. A filled vial stacks to one, so that the modifiers of a potion
never mix with another's.

A glass vial is filled at a source of water, which stays (`blocks::fill_vial`); a potion is drunk
at a right click (`blocks::drink_potion`) and leaves its vial. A splash potion is swung back and
thrown as a throwing axe (`BowShot::splash`, which carries its `ItemType` in `ammo_type`): the
server flies it as `MobKind::ThrownPotion`, whose `ServerMob::potion` the clients colour it by,
through `arrow_system`, and it bursts on the first player, mob, block or water it meets
(`arrow::burst`): every player within `SPLASH_RADIUS` (4 blocks) takes its effect for a share of
its time (`splash_share`: all of it at the burst, half at the edge), and a splash of poison hurts
the mobs around, which have no status effects, 4 points at the burst. The client shatters it in
drops of its colour (`mob/potions.rs`) as it is removed. The Gnawer drops its fang, the strength
of the potions. The recipe view lists the distillations (`BrowserCard::Distilling`).

## Hostile mobs

The numbers of every kind of mob are content: `assets/content/rustcraft/mobs.ron` gives each kind
of `MobKind` its health, size, walking speed, hunt and strike, experience, whether it is
tameable and what it eats, its drops, and its model, the clips of the model, the lift of its box
above the model and the folder of its sounds; they are read into `Content::mobs`
(`shared/src/content/mobs.rs`), which the getters of `MobKind` read, and reloaded with the rest
of the content: after `/reload` the mobs hunt, strike, walk and drop by the new numbers, and a
mob keeps the damage it took against its new health. Every 20 ticks `fit_boxes_system`
(`server/src/mob/mod.rs`) gives each mob but the projectiles the box of its kind
(`ServerMob::fit_kind_box`: `MobKind::size`, halved for a young one), on its feet, once that box
is free of blocks in loaded chunks; until then it keeps its own. So a size edited in the files,
or a mob saved with the box of an older tuning, comes to agree with what the client draws and
rides by. What a kind is and does (`is_hostile`, `is_villager`,
`inflicted_effect`, the AI of `server/src/mob/`) and the spawn rules stay Rust: a new kind of
the engine is still an enum variant. A pack defines kinds of its own in its files
(`MobKind::Pack`, [Mods](content-and-mods.md#mods)), which do what its mod tells them.

The rules are shared (`shared/src/world/hostiles.rs`): `MobKind::hunt` (sight, forget distance,
speed) and `strike` (damage, reach, cooldown, knock back), `is_prey` (a living survival player),
`line_of_sight`, `is_dark`, `spawn_kind` and `pack_size`. `hostile_spawning_system`
(`mob/spawning.rs`) removes every hostile and ember of a peaceful world (`/difficulty`, saved in
`world.ron`; `Difficulty::strike_damage` scales the blows and the embers in an easy or a hard
one); otherwise, every 40 ticks, it despawns the hostiles 96 blocks from every player
and gives each player one attempt: a spot 24 to 64 blocks away horizontally, at a random height
within 24 of its feet, scanned down for water or a floor with two free cells; if it is far
enough from every player, dark ((night and open sky) or covered, and no light emitter in the
17³ cube around it), its place picks the kind: Gnawers (packs of 2 to 4, 3 in 4) or a Roller in
the caves below y = 50, a Cinderling 1 in 3 below y = 20, Rollers above y = 100, a Gust Owl 1 in 2
at night under the sky above y = 110, Stumplings on night grass and Brambles or Stumplings in
the woods, a Drowner in water 3 deep or more (1 in 4 by day, 1 in 2 at night, no darkness
needed). Caps (more in the [deep tiers](gameplay-world.md#the-depth-tiers)): 10 hostiles per player within 64 blocks (a spawned hostile is always within
them), 40 in the world; the embers do not count. At dawn the Stumplings burrow into the ground
and go.

A hostile (`mob/hostile.rs`, `act`) keeps its prey until it is out of the forget distance,
dead or in creative, else finds the nearest prey within its sight and in sight, then acts by
kind: the Gnawer and the Stumpling walk to it along the way they find (`hostile::chase`,
`mob/path.rs`) and strike in reach (the Stumpling flees fire and lava within 6 blocks). Their
way is an A* over the cells their feet may stand in: round walls, up a step of one block, down
a drop of 3 blocks plus one per point of health left beyond the first (6 at most), never into
water, lava or fire. A search expands at most 400 nodes within 24 blocks, all of one tick 1600
(`path::Pathing`), so that those over budget keep their way, or walk straight, one tick more;
it runs again every 20 ticks, when the prey moved 2 blocks or the mob strayed 3 blocks from it.
Short of the prey it leads to the nearest cell met. The Stumpling opens the closed doors of
its way (`path::open_doors`, once all mobs stepped) and walks through open doors; the Bramble never moves and bites who comes within 2.5 blocks;
the Roller winds up 20 ticks, then rolls at 7 blocks/s until it hits the player (4 damage, a
knock back of 8) or a block (stunned 40 ticks); the Drowner swims in 3D, never leaves the water
to chase, and its grab drags the player down (`Player::drag`, part of the `MovementState`); the
Cinderling hovers 2 blocks above the ground at 6 blocks from its prey and throws embers; the
Gust Owl circles 8 blocks over its prey and dives at it, a deadly fall within 3 s being put on
it. A strike shows as `MobAction::Attack` for 10 ticks, which the client plays once
(`HOSTILE_CLIPS`); the fliers and the Drowner in water skip gravity (`behavior::floats`).

Every other mob in water floats (`mob/float.rs`): the water eases its vertical velocity toward the
one that brings it to its waterline, 60% of its height under water, and leaves it still there. It
goes at `WATER_SPEED_MULTIPLIER`, and a block on its way at most a block above the surface is
leapt on (`climb_out`). Afloat with nothing else to do, it walks to the nearest shore within 16
blocks (`swim_ashore`); an animal on land never wanders across a liquid.

## Villagers and trade

`MobKind::{Farmer, Smith, Cartographer}` (`is_villager`) are born with the animals of the
chunks of a village, as a player comes near (`mob/birth.rs`), one per house (`Piece::home`): the
villages of a world already generated get none. They are
saved with the mobs, with what they remember (`ServerMob::villager`: their home and what they
sold), never despawn, are never hurt, and the hostiles ignore them. By day they walk about their
home, at night they go into it, along routes of cells (`server/src/mob/villager.rs`,
`find_route`, A* over a bounded number of cells); no door stops them (`collides_at`). One from a
spawn egg lives where it first stood. Each trade has a voice of its own, heard now and then and as a trade opens.

The offers are a table both sides know (`shared/src/world/trade.rs`), against `Coin`s, which
players earn by selling; the stock of each offer is renewed at sunrise (`market_day`). A press
of the right button on a villager opens a trade (`combat::interact` into `Trades`). `trade_system`
checks and makes the trades asked (`Trade`), sends `TradeUpdate` with what is left when it
changes, holds the villagers trading, and ends the trade of a player farther than
`TRADE_DISTANCE`, dead or gone. The client predicts no trade: the inventory of the next
`PlayerUpdate` shows it. It draws the offers in the inventory panel
(`client/src/ui/hud/inventory/trade.rs`), and sends `EndTrade` when the panel closes. The
directions a cartographer sells are searched on the generation pool
(`Locator::start_directions`) and come in the chat, with the rumour of the nearest great
structure within 2048 blocks; a world without dungeons sells none.

## Villages that live

Eight professions (`trade::PROFESSIONS`), each a `MobKind` tied to a workstation the content
files define (`villages.ron`): the houses of a new village are built with the workstation of
their villager (`Role::Workstation`), and an order board stands by the well. A villager gains
experience with each trade (`Villager::experience`, `trade_experience`); its level
(`level_of`, 1 to 5) unlocks the offers of that level (`Offer::level`), and `TradeView` carries
it to the client. `mob::village::village_growth_system` has two villagers near each other, by
day, give birth to a grown child by a bed of their village that no villager lives by, once in
`BREED_DAYS` (`Villager::bred`); the child takes the profession of a workstation lacking a
villager. The order board is `Scripted`: `world::orders::order_board_system` takes its clicks
out of `mod_uses` before the mods get them, hands in the orders fulfilled and lists those the
board posts, drawn from the board, the day and the tier of the reputation
(`shared::world::orders::posted`), so that nothing but what the player took is kept: its
`Player::village` (`Standing`: reputation, orders, those taken today), saved with it. `/orders`
takes and drops them; `Player::beat` counts the hunts, and `order_progress_system` the places
reached. Every answer is an English line of the chat, translated by the client (`server.order_*`).

## The ember

An ember is a mob kind (`MobKind::Ember`, `is_projectile`) that the server moves itself
(`mob/cinder.rs`, `cinder_system`): exact ballistics under −16 blocks/s², stepped by at most a
quarter of a block, for at most 100 ticks. The first player box it touches takes 1 damage and
burns for at least 60 ticks; the first cell with a hitbox or a liquid ends it, and lights the air
cell it came from when that block is flammable. Embers are neither pushed, struck, counted in
the caps nor saved. A Cinderling that touches water, or sees the sky in the rain, goes out
without loot.

## The bow

`players/bow.rs` (shared) draws the bow while the right button is down: `draw_bow`, part of
`simulate_player_movement` so that a client replays it, counts `MovementState::bow_draw_ms`,
which slows the player, stops its sprint and, being sent, shows the others the draw. `shoot_bow`,
at the release, spends an arrow of the 36 slots and wears the bow (not in creative), and returns
a `BowShot`: its power, its damage (bow power adds to it) and whether the
arrow may be picked up. Only the server turns it into a mob, `MobKind::Arrow`, a projectile as the
ember, with its `ArrowFlight` (neither sent nor saved). `arrow_system` (`mob/arrow.rs`) flies it
in a curve, tested every tenth of a block: it hits the players in survival
(`DamageSource::Arrow`, absorbed by armour; the death names the shooter, `DeathCause::Shot`) and
the mobs (`combat::wound`, shared with the blows), but its shooter for its first 5 ticks. In a
block it sticks, `MobAction::Idle`, falls again if the block goes, and goes as a dropped item to
a player with room who touches it, or after 3 minutes. The pictures of the drawn bow,
`Bow_Draw1` to `Bow_Draw3`, are told by `bow::draw_stage` (`ItemHolder::draw`).

## Experience

`players/experience.rs` (shared) holds `Player::experience`, an `Experience`: a level and the points
toward the next, which costs `level_cost(level)`, 8 points and 3 more per level. Only the server
changes it; every `PlayerUpdateEvent` sends it and the save of the player keeps it. The engraving
table asks `Player::has_levels` and takes `Player::spend_levels`. An orb is a `DroppedItem` whose
`experience` is above 0 (its stack means nothing): it moves, lasts, is saved and sent as an item,
merges with any orb within 1 block, flies to the nearest living player within 6
(`DroppedItems::attract_orbs`) and gives its points on contact. Orbs come from the hostiles the
players kill (`MobKind::experience`), from the ores that drop their resource, coal and diamond, when
harvested (`BlockId::experience`; an ore that drops itself would be placed and mined again for ever)
and, at the player, from the stacks taken out of a furnace (`InventoryActionOutcome::smelted`,
`smelting_experience` in hundredths of a point). Death takes all the experience and leaves an orb of
half of it, 400 points at most (`Experience::lose_at_death`). The bar (`ui/hud/experience.rs`) sits
right over the hotbar, under the hearts and the drumsticks.

## Enchantments

`world/enchantments.rs` (shared) is their one table: what takes each `Enchantment`, its three levels,
their cost (3, 5 then 8 levels of experience) and what they do: efficiency +50 % mining speed a level,
durability +50 % durability, sharpness and bow power +1 damage, protection +1 % absorbed by the piece.
They are part of the type of the stack, `ItemType::Enchanted`, as its wear: what moves, saves, drops or
sends a stack keeps them, and older saves and chest files, which hold the other variants, load as they
are. What carries them stacks to 1, so nothing merges. Read the wear and the durability of a stack with
`ItemType::wear` and `ItemStack::durability`, not by matching `Tool`.

The engraving table (`BlockId::EngravingTable`) opens the inventory panel with a slot,
`ENGRAVING_SLOT`, kept in the inventory as the crafting grid and given back at the close.
`InventoryAction::Enchant` raises an enchantment of the item there (`players/enchanting.rs`): the
server alone applies it, free in creative, and the next `PlayerUpdate` shows it. The client lists the
enchantments in `ui/hud/inventory/engraving.rs`; an enchanted item shows a tinted icon, a gem in its
slot (`SlotGem`) and a line each in its tooltip. In the world, in a hand or on the ground, it glints
(`dropped_items/glint.rs`): a copy of its mesh over it, added to its colours in a teal that breathes
and drifts to violet, whose material is shared by every glint of a texture and coloured anew each
frame. `Inventory::in_hand` gives the item held with whether it is enchanted (`Held`), so that the
others see the glint too.

## The anvil

`world/anvil.rs` (shared) is what it does: `forge` takes the item of its first slot, which must wear,
what its second slot holds and the name asked for, and gives a `Forging` (the item made, its cost in
levels, what it takes from the second slot) or a `ForgeRefusal`. A unit of the material of the item
(`repair_material`: planks, cobble, an ingot, a diamond, leather, rope) repairs a quarter of its
durability, for a level each; another item of its kind merges with it, their durabilities added with
12 % more and their enchantments combined, two of the same level making the next, for 2 levels and
those of the enchantments it brings; a name costs a level, an empty one gives back the name of the
kind. Each repair or merge counts on the item, and adds 1, 3, 7, 15... levels to the next work; beyond
39 levels it is too dear. The count and the name are in a variant of the type of the stack,
`ItemType::Forged`, built by `ItemType::worked`, which keeps the older variants for what was never
worked; `ItemName` holds the name inline, up to 24 characters, so that a stack stays `Copy`, and saves
and sends it as a string.

The anvil also tempers: diamond gear with the Mother's Ember (`ItemId::MotherEmber`, which the Ember
Mother drops) in its second slot becomes its emberforged self (`ItemId::EMBERFORGED`,
`ForgeWork::Temper`), the same stack under another item, its wear, enchantments, repairs and name
kept, for `TEMPER_COST` levels and the repairs it carries. The emberforged items are data
(`emberforged.ron`, twice the durability of diamond); diamond to `ItemId::armour` and their tier.
Rust gives them the rest: `ItemId::is_fireproof` (they, the ember and the Ember Heart lie in lava or
fire without burning, where the other dropped items burn, `server/world/dropped_items.rs`, and float
up out of lava), `EMBER_WARD_PERCENT` (a whole emberforged suit wards off half of what fire and lava
leave, `players/armour.rs`), and the ember layer of the worn armour (`client/player/armour.rs`).

The anvil (`BlockId::Anvil`, from three blocks and four ingots of iron) opens the inventory panel
with `ANVIL_LEFT_SLOT` and `ANVIL_RIGHT_SLOT`, kept in the inventory as the crafting grid.
`InventoryAction::Forge` carries the name typed (`players/anvil.rs`): the server alone applies it,
free in creative. `ui/hud/inventory/anvil.rs` shows the name field, filled with the name of the item
put in, what the work does and costs, and the button.
