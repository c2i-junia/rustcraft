# Skyblock

**Status:** built, 2026-12-09 (lots 1 to 3). The owner gave carte blanche ("clean, deep,
creative") and is away: the decisions below are taken without a review, and each one says why.
What the built game does differently is in "As built" at the end; the rules as played are in
`docs/MINIGAMES.md` (Skyblock).

A game of the official network (`data/network/skyblock/`, game id `skyblock`, "Skyblock" in both
languages). Every player, or every pair, starts on the same tiny island over the void, with a
tree and a stone generator. The round is a race to grow the richest island: mine the generator,
farm, smelt, trade with the island's merchant, take on challenges and the sky's orders. The
highest island level wins.

## Why a round, not a world kept for good

Skyblock is usually a world of its own, kept for weeks. The network runs short instances that
the hub starts and stops, and saves nothing of a game's world. A kept island would need a store
of worlds per account on the hub: weeks of work for a single game. A round of 15 minutes keeps
what makes Skyblock fun (the empty start, the generator, the climb of tiers, the island growing
under you) and adds what a network game needs: other players to beat, a clock, a podium.

## The round

| Setting | Value | Why |
|---|---|---|
| Players | 1 to 8 (hub catalogue) | 8 islands on the ring; a player alone plays for its score, or against bots |
| Teams | option `team_size`: `solo` (default, an island each) or `duo` (two per island) | Skyblock is personal first; duo for friends |
| Length | option `length`: `short` 10 min, `normal` 15 min (default), `long` 20 min | the timeline scales with it |
| Match | none (`has_series` false) | a round is long |
| Bots | yes (`has_bots`), filling the empty islands | a player alone still has rivals |
| Rules | no PvP, no hunger, no mob spawning, no fall damage, item drops on, fixed time of day (a warm morning), no weather | nothing to do with the islands of the others: the race is economic |
| Mode | Survival in the island's build zone | the whole of Survival: craft, furnace, crops |

**Falling.** Below 16 blocks under the islands the winds bring the player back to its island's
spawn (`skyblock.fell`), with its inventory: no death, no lost items, only the time lost (it
waits 2 s, slowed). A fall in the void is the most common accident of Skyblock and punishing it
twice (time and items) makes new players quit.

## The map

A void world. The middle island, **Le Comptoir** (the waiting room and the spectators' place),
and eight home islands on a ring of radius 52 around it, each turned to face the middle, laid
from a saved map built in code (`common`), as Bed Wars does, and put back by `Arena::lay` before
each round. The islands nobody holds are taken away for the round.

**A home island** (the same eight times, turned): the classic L of grass over two layers of
dirt, an oak tree grown, the **generator** (a stone basin where a lava flow meets water: the
cell between them fills with cobblestone again and again), and the **merchant's stall**, where
a farmer stands pinned (`pin_mob`): a right click opens the shop. Signs of the team colour
(wool or concrete) mark the island's edge.

The generator's basin (its water, its lava, its frame) is protected: every block of it a player
breaks or empties with a bucket is put back at once (polled each tick, as buckets fire no hook).

**The build zone.** Each team builds in a box about its island (`set_build_zones`): radius 11
around its centre, from 14 under the island to 24 over it. The upgrade Expansion takes it to 14,
then 17 (the islands are 40 blocks apart: never two zones touching).

## The forge: an ore generator

The generator's cell turns to cobblestone by the engine's fluids. The mod watches it: each time
cobblestone forms there, it rolls the generator's tier and may turn it into an ore at once.

| Tier | Cobblestone | Coal | Copper | Iron | Tin | Gold | Diamond |
|---|---|---|---|---|---|---|---|
| 0 (start) | 100 % | – | – | – | – | – | – |
| I | 84 | 8 | 5 | 3 | – | – | – |
| II | 72 | 9 | 6 | 7 | 3 | 3 | – |
| III | 61 | 9 | 6 | 10 | 4 | 7 | 3 |
| IV | 50 | 10 | 6 | 12 | 5 | 10 | 7 |

(The numbers are a first tuning; the native tests check each row sums to 100.)

## The economy

**Sky coins** (`sky_coin`, "Pièce céleste"): an item of the game, the currency of the merchant.
Bed Wars pays in iron and gold because its forge drops them; here the ores are things to make,
so a currency of its own keeps the two apart.

**The merchant's shop** (`client::set_shop`, the shop of Bed Wars), five tabs:

1. **Challenges** (below).
2. **Sell**: cobblestone ×32, logs ×8, planks ×32, rye ×8, carrots ×8, potatoes ×8, berries ×8,
   cactus ×8, coal ×4, copper and tin ingots, iron ingots, gold ingots, diamonds, each for coins.
3. **Buy**: the saplings the ring has not (spruce, acacia, jungle, willow, apple), rye seeds,
   carrots, potatoes, berry bush, cactus, compost ×4, dirt ×8, sand ×8, a water bucket, a lava
   bucket, torches, and the animals (a cow, a chicken, a sheep: the mob is called on the island).
4. **Upgrades**, for the island: Forge I to IV, Expansion I and II, Fertile winds I and II (the
   crops and saplings of the island grow faster: the mod advances them itself every few
   seconds).
5. **Showcase**: blocks bought to be placed for the island level (iron, gold and diamond blocks,
   bought for coins): the late game's sink.

A sale takes the goods and gives the coins; a purchase the other way, with `/skyblock buy <id>`
run within reach of a merchant, as Bed Wars' `/buy`.

## The island level

The score of a team, shown as its **level** (points / 100, with the progress to the next):

- **What is built.** Each block a player of the team places in its zone adds its value; each it
  breaks there takes it back (the hooks `on_block_placed` and `on_block_broken`). Cobblestone 1,
  dirt 1, planks 1, stone and bricks 3, glass 3, a furnace 5, a crafting table 5, iron block 60,
  gold block 120, diamond block 400... The map's own blocks are worth nothing, so that breaking
  them never loses points.
- **Challenges.** Delivered or reached, each once per team.
- **The sky's orders.** First delivered, or second.

## Challenges

The Challenges tab of the shop lists them in four tiers, Novice, Artisan, Explorer and Master; a
tier opens once four of the one before are done. A **delivery** challenge is an offer: its cost
the items asked, its goods the reward, its line the points ("+30 level"). A **milestone** is
reached by itself (a furnace placed, an island level, a tier of the forge) and shows done or to
do. About 24 in all, for example:

| Tier | Challenge | Asks | Reward |
|---|---|---|---|
| Novice | Stonecutter | 64 cobblestone | 4 coins |
| Novice | Lumberjack | 16 logs | a spruce sapling, a willow sapling |
| Novice | First fire | a furnace placed | 8 torches |
| Novice | Farmer | 16 rye | carrots and potatoes |
| Artisan | Smith | 8 iron ingots | a bucket of water |
| Artisan | Baker | 8 rye bread | compost ×8 |
| Artisan | Herder | two animals on the island | a sheep |
| Explorer | Goldsmith | 8 gold ingots | 16 coins |
| Master | Diamond island | a diamond block placed | a title in the chat |

## The sky's orders

Every three minutes (by the round's length) **Le Comptoir** posts an order to every island at
once: "16 rye bread", "12 iron ingots", "a crafting table, a furnace and a chest placed"... The
first team to deliver it (at its own merchant) takes a big bonus and a rare reward, the second
half the bonus; the order closes after the second or after 2 minutes. Each order is shown in the
bar at the top as its objective, with its seconds left, and told in the chat when taken.

## The timeline (15 min; scaled to the length)

| Time | Event |
|---|---|
| 0:00 | start: a wooden pickaxe, three rye seeds, an oak sapling, compost ×2 |
| 2:00 | order 1 |
| 4:00 | **Starfall**: for 30 s, stars fall on every island (dropped items: ores, seeds, coins) |
| 5:00 | order 2 |
| 7:30 | **The travelling merchant**: for 90 s, a sixth tab of rare wares (a diamond pickaxe, spawn eggs, a Forge tier at half price) |
| 8:00 | order 3 |
| 10:00 | **Fertile winds** for everyone, 60 s |
| 11:00 | order 4 |
| 13:00 | **The last order**, worth double |
| 15:00 | the round ends: the highest level first |

## What shows

- A label over each island (`scenery::set_label`): its team and its level, seen from afar.
- The bar at the top: the clock, each island's level in its colour (6 at most: with more, the
  first five and the viewer's), the current order as the objective.
- The side panel: the viewer's level and progress, its forge tier, its coins, its next three
  challenges, the order and who took it, the ranking of the islands.
- The intro: a camera turn over the ring; the end: a turn about the winners' island.
- The results: each one's level, challenges and orders (`result_line`), and `Game::stats`:
  `level`, `challenges`, `orders`, `ores`.

## Bots

A bot plays a simple, believable island: it mines the generator with its pickaxe, places
cobblestone to widen its island inside its zone, sells at its merchant, buys the Forge tiers,
delivers the challenges it has the items for, plants its saplings. No crafting (bots have no
crafting order): the mod gives a bot what its "crafting" would give, slowly, so that a bot's
level grows like a beginner's.

## The network

- The hub: the catalogue entry (1 to 8 players, participation 2, win 10), its migration (as
  `0031_skyway.sql`), three trophies (bronze: a challenge tier, silver: level 15 in a round, gold:
  10 wins), a daily challenge (challenges done), the realms' count of games.
- The lobby: a tenth islet on the ring of Le Brasier, with its signature (a small floating island
  with its tree and its generator) and its host (a farmer).
- The Codex: the games' table of the multiplayer guide.

## Lots

1. **The core** (`agent-7`): the pack, the map, the generator and the forge, the zones, falls,
   the merchant and the shop (sell, buy, upgrades, showcase), the level, the side panel, the bar,
   labels, results and stats, the content (`sky_coin`, cobblestone dropping itself), the texts,
   native tests and `server/tests/skyblock_pack.rs`.
2. **The network** (`agent-6`): the hub (catalogue, migration, trophies, seasons, realms, tests)
   and the lobby's tenth islet.
3. **The life of the round** (`agent-6`, after 1, done): challenges, the sky's orders, the events
   of the timeline, the bots, `docs/MINIGAMES.md`, the CHANGELOG.

## As built

What lot 3 changed from the design above:

- **Shop.** Deliveries go through the shop's command, `/buy <id>`, like every offer (no
  `/skyblock buy`). The Challenges tab is the first: the open order on top (enchanted), then the
  24 challenges (ids 101 to 124), each noted done, locked, a delivery or a milestone.
- **Challenges** (`common/src/challenges.rs`): 24, six per tier, worth 50, 100, 150 and 250 level
  points by tier; a tier opens at 4 done in the one before. Milestones are checked once a second
  (animals: within 16 blocks of the island's middle). The side panel shows the next two, not
  three, to keep to 15 lines.
- **Orders** (`common/src/timeline.rs`): 5 a round, drawn from 14 in four stages (stage 0 the
  first, stage 3 from the fourth), never one twice. Worth 100, 150, 200, 300 and the last 600;
  the second team takes half the points and no reward. The HUD's objective takes no arguments,
  so the order's seconds left replace the clock while the viewer's island has not delivered it
  (as Bed Wars does).
- **Timeline**: as the table, scaled to the length; an order lasts 2 min at most and never past
  the next order. Starfall drops a star every 1.5 s, 12 blocks over a random cell of each
  island's L. The traveller sells a diamond pickaxe (24 coins), an iron pickaxe (10), a cow egg
  (6), two chicken eggs (6) and the next Forge tier at half price.
- **The generator's yield goes to the hand.** The engine's drop sank into the water under the
  generator's cell, out of reach (a lot-1 bug, seen through the bots): the mod now gives the
  miner what the block yields to its held pickaxe. The sunk drop stays: a player who drops into
  the 1 by 1 hole can fish it, a small duplication.
- **Bots** (`gameplay/src/bots.rs`): mine from a fixed stand, sell by batches of 16 cobblestone,
  build outward from the middle, buy the Forge tiers then Expansion, deliver what they hold,
  plant saplings by the L, lay one furnace. Their "crafting" runs every 12 s: a stone pickaxe,
  a furnace, an iron pickaxe from Forge II, smelting once the furnace stands. A cell they cannot
  reach in 6 s is skipped for the round. They report no stats.
- **The end**: `winners_secs` 5, the winners sent home before the turn about their island.
