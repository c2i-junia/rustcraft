# One server tick

Part of the [architecture reference](README.md); the map of the repository is
[ARCHITECTURE.md](../../../ARCHITECTURE.md).

The server runs at 20 ticks per second. Its loop turns every 4 ms (`LOOP_PERIOD`): the
transport sends and receives on every turn, so that the round trips of a connection do not
each wait for a tick, and the tick, the systems of `FixedUpdate`, runs on the turns its time
has come. A request to join brings the next tick forward to the turn it arrives on
(`take_join_requests_system`), so that the player gets its chunks at once. `ServerSet`
(`server/src/network/dispatcher.rs`) orders the systems of the tick:

1. **Receive**: connection events, then the messages of each client, one handler per kind of
   message (`network/handlers.rs`). A client that is not authenticated may only ask to be.
   A chat message that starts with `/` is a command (`network/commands.rs`): the server runs
   it and answers its author alone. Their syntax is in `shared/src/commands.rs`, which the
   client completes them from. On a dedicated server every command but `/list` is an
   operator's (`commands::refusal`), the mods' included; a solo player is always an operator.
   A line the game does not parse goes to the mod that registered its first word
   (`Mods::run_command`).
   `Permissions` (`network/permissions.rs`) holds the operators, the bans and the whitelist,
   read from `ops.ron`, `banned.ron` and `whitelist.ron` of the game folder when the server
   starts (a list it cannot read stops it, rather than forget its bans) and written atomically
   at each change; a solo world keeps them in memory only. `/op`, `/deop`, `/kick`, `/ban`,
   `/pardon` and `/whitelist` are run by `Permissions::apply`. The authentication refuses a
   banned player, and one off the whitelist while it is on (not an operator). A refused,
   kicked or banned client is sent `Dismissed` with its reason, on the authentication channel,
   and disconnected `DISMISS_DELAY` (500 ms) later (`Dismissals`), so that the message arrives
   first: the client ends its session on it, with the reason on the error card. Until then the
   server ignores what it sends. A name is taken, banned or an operator's whatever its case.
   In hub mode the lists hold `Entry`s, an account (`id`, `name`) or a name alone, and a
   player is compared by account when the entry has one; `Permissions::identify` rewrites a
   name entry with the account and the name of the player it matches when it joins. The
   account of a name given to `/op`, `/ban`, `/pardon`, `/whitelist` (`name_to_resolve`: not
   a name that a list to remove from holds) is the one of the player online, or comes from
   `GET /v1/profiles?name=` in a thread (`network/profiles.rs`, `ProfileLookups`, polled by
   `finish_lookups_system`, which runs the command and answers its author); `--op` asks it
   at start (`hub::resolve_names`). Tests replace the question with `set_profile_lookup`.
   A hosted world (`--realm`, `init_hosted`) has `Permissions::hosted`: the members of
   `GET /v1/realms/{id}/config` (`hub::watch_realm`, read at start and every minute by a thread
   that sends `RealmEvent`s) as the whitelist, its operator members and its owner as the
   operators, nothing read from or written to files, and `Permissions::refuses` answers the
   commands that change the lists. `realm_system` applies each new config, dismisses the
   players it no longer lets in and, on `Gone` (401 or 404), saves and exits.
   `ServerWorldMap::accounts` gives the files of the players their account for name.
   Joining starts with a challenge: as soon as a client connects, `send_challenges_system`
   (`network/join.rs`, in `PreUpdate`) sends it `AuthChallenge`, a nonce of its own, the
   server's key and the hub of a server in hub mode, and the client answers with its
   `AuthRegisterRequest`. A client that has not joined 5 s after connecting (`AuthTimeout`) is
   dismissed, in every mode. In hub mode (`ServerAuth::Hub`, `--auth hub`) the request carries
   a `JoinProof`: the certificate of the hub, the address the player dialed (normalized,
   `normalize_address`) and the signature of the device over the nonce, the server key
   (`server_key.ron`, hub mode only) and that address. `check_proof` verifies the certificate
   against the hub keys read at start (`hub.rs`, cached in `hub_keys.ron`) and its `hub`
   against the hub's URL, refuses those revoked (`/v1/revoked`, read every hour by a thread,
   every 5 minutes after a failure; `dismiss_revoked_players_system` dismisses the players
   online whose certificate is revoked since), a proof made for an address not among the
   server's `--public-address` (a server relaying the challenge of another), and the client
   whose announced id is not the account's (`identity::player_id`), each with its reason. The
   player then takes the name of its certificate, and only one connection per account is let
   in. In offline mode the proof is ignored; a solo world is always offline.
2. **Simulate**: the inputs are applied to the world. Chunks are loaded within the reach of
   the players (`ChunkReach`, see the broadcast: their render distance, then around the twins
   of the portals they see) before the inputs, in the background (`ChunkLoader`): a tick
   inserts the chunks made since the last one and asks for the missing ones, nearest first,
   at most `CHUNKS_IN_FLIGHT` (8192) at once, which the server's own pool, of up to 16
   threads (`world/pool.rs`), reads or generates between the ticks. A chunk next to an input
   is made at once, on the tick. The generator computes the columns of the terrain once per
   column of chunks (`ColumnsCache`) and samples the noises of the caves on a coarse grid it
   interpolates (`world/caves.rs`). While no player changes chunk and no portal changes, the
   chunks around them are not looked at again (`LoadedAround`). A chunk is read from its file in
   the world's folder the first time a player needs it, else generated: opening a world reads
   no chunk. Then every furnace of the loaded chunks ticks once (`world/furnaces.rs`), one in a
   chunk that is not loaded waiting, as in Minecraft; a burning furnace keeps its chunk to be
   saved. Then the blocks get their ticks (`world/ticks.rs`, the one system of the blocks that
   change by themselves): 4 random cells of each loaded chunk within `SIMULATION_DISTANCE`
   (4 chunks) of a player (`chunks_near_players`), but the chunks of air, get a random tick,
   what the shared rules make of them (`shared/src/world/ticks.rs`, `random_tick`): crops step
   up a stage one tick in 4, in 2 when the rain falls on them or water lies within 4 blocks of
   their tilled soil, berries ripen, the rain fills the cisterns and puts the campfires out
   (`shared/src/world/growth.rs`), and a sapling grows into the tree the server's generator
   shapes; fires get theirs on their own schedule instead, every 30 to 40 ticks, at
   most 64 a tick (`shared/src/world/fire.rs`: they age, spread to and burn what is flammable,
   and go out in the rain or without support); lava may set fire to the air by a flammable
   block near it (`shared/src/world/lava.rs`). Then the liquids flow (`world/flow.rs`): every
   5 ticks for water and 30 for lava (`Liquid::ticks_per_step`), the cells next to a block that
   changed take the level their neighbours give them, lava 2 levels down a cell so that it
   reaches 3 cells, and lava touched by water hardens into obsidian (a source) or cobblestone
   (`shared/src/world/liquid.rs`). The cells to look at are noted at the end of the tick
   (`wake_liquids_system`), so that those a blast, a drill or a mod changed after the flow ran
   count too. A generated chunk changes no cell, so the lava lakes that
   fill the caves up to y = 10 (`LAVA_LEVEL`) are not scheduled until something touches them.
   Then the weather counts down (`world/weather.rs`): a clear
   spell of 10 to 100 minutes is followed by rain (2 in 3) or a thunderstorm (1 in 3) of 5 to
   15 minutes, then by a clear spell again (`shared/src/world/weather.rs`), and `/weather`
   sets one for a spell of the same length. A change is sent to the authenticated clients
   (`WeatherSet`), and the answer to the authentication carries the weather of the moment.
   During a thunderstorm a strike falls every 3 to 15 seconds, on the top block of a column
   16 to 160 blocks from a player drawn at random, and is sent with a seed that shapes its
   bolt (`LightningStrike`) to the clients within 1,500 blocks of it (`LIGHTNING_REACH`),
   beyond which it is neither seen nor heard; a column whose top is not loaded gets none.
   Last, the portals whose wall or front changed and no longer fits go.
3. **Broadcast**: block changes, new chunks and mobs are sent to each client, and the
   shots of the portal gun to the other players, then the portals when they changed.

   Each client gets the chunks within the render distance of its own player along x and z,
   and within at most `MAX_VERTICAL_RENDER_DISTANCE` (8) of it along y, as the ground lies
   within a few chunks of height (`within_render_distance`): nearest first
   (`render_distance_offsets`) and at most 1024 per tick, not counting the chunks of one kind
   of cell, in messages of 32 chunks encoded in parallel. The mobs are sent within a view of
   their own (`MobView`), whatever the render distance: within `MOB_VIEW_DISTANCE` (12) chunks
   of the centre of the player's chunk along x and z, or the render distance when smaller, and
   above and below as far as the client's chunks reach, so that the deep shaft of a pack keeps
   its mobs below the player; and in the chunks around the twin of a portal it sees, at most
   as far from the twin. A large render distance thus costs chunks, not the thousands of
   animals they hold. A mob is sent whole when it comes within the view, and again when its
   look changes, what the client draws of it but where it is (`look_of`: its action, damage,
   wool, saddle, lead, owner, age, love, portal passes and so on); one that only moved is sent
   its motion. The states go in `MobStates`, 32 mobs to a message, on the reliable channel, at
   most `MAX_NEW_MOBS_PER_TICK` (256) mobs come into view a tick, the nearest first, so that a
   join by thousands of mobs spreads over a few ticks; the chest on a donkey's back is sent
   empty, its contents going to the player who opens it. The motions, the position in 1/256
   of a block and the rotation in 32 bits (`MobMotions`, 32 bytes a mob, 34 to a message of
   one packet), go on the unreliable channel of the motions, which renet gives the bandwidth
   of an update first: an unreliable message beyond it would be dropped, not kept. At most
   `MAX_MOTIONS_PER_TICK` (1,088, some 35 KiB) a tick, those owed longest first, then the
   nearest; the last motion of a mob that stopped is sent once more. Each message carries the
   number of the server's broadcast (not its clock, which `/time set` moves back): a client drops a motion older than what it holds of the mob, and one of a
   mob it does not hold. `MobOutOfView` takes a mob back once it is `MOB_VIEW_MARGIN` (1) chunk
   beyond the view, so that one on the border is not sent over and over, and `MobRemoved` when
   it leaves the world, which a client alone ends with its effects, a float's reel or a
   potion's burst (`sent_mobs` holds what each client was sent, and the look it was sent).
   The player chooses it, from 1 to `MAX_CHUNK_RENDER_DISTANCE_RADIUS` (64), in the Video
   tab of the settings or with the O and P keys (`RenderDistance`, saved in `video.ron`): the
   authentication request carries it and `SetRenderDistance` changes it. The answer to the
   authentication carries the server's maximum (`ServerRenderDistanceLimit`), which the Video
   tab names in game when it is below the choice; a world of Singleplayer grants 64. The server keeps it between
   `MIN_RENDER_DISTANCE` (1) and its `--max-render-distance` (`DEFAULT_MAX_RENDER_DISTANCE`,
   64), in `RenderDistances`. `sent_chunks` records what each client has. A chunk more than
   the render distance plus `UNLOAD_MARGIN` away is unloaded, after a move as after a lowered
   render distance: the server forgets it sent it and tells the client in a
   `ChunkUnloads`, which removes it and despawns its meshes. A chunk of the margin is kept but
   never sent first, so that walking to and fro across a chunk border neither unloads nor
   sends anything. The server decides, as the client's predicted position runs ahead of the
   server's: a client that unloaded on its own could drop a chunk the server believes sent,
   and never get it back. `ChunkUnloads`, `BlockUpdates` and `WorldUpdate` share one ordered
   channel and go in that order, so that no update is sent for a chunk being unloaded.

   A client also gets the chunks within `PORTAL_VIEW_RADIUS` (4) of the twin of every open
   portal within its render distance, which the portal shows, after its own: one rule in
   `shared/src/world/reach.rs` (`ChunkReach`) says what a client is sent and keeps, and the
   server unloads, loads and forgets chunks by it. The chunk of a portal is that of the cells
   it opens onto. They take at most a quarter of the 1024 chunks of a tick, the player's own
   the rest, so that neither starves, and come after the player's own on the wire. With the
   margin, they are kept while the portal is within the render distance plus the margin, and
   unloaded once it is beyond, closed or moved: the reach, portals included, is the key of
   `SentChunks::progress`. A portal the player approaches has the twin's whole render distance
   sent instead (`TwinArea`), so that after crossing the player stands in chunks it already
   holds: about 4 900 chunks at a render distance of 8, 700 KiB over 7 broadcasts. A portal is
   approached 2 s before the player can reach it (`approach_radius`, from the speed of its
   stance, or its velocity past 12 blocks a second, which a jump never reaches): within 2
   chunks on foot, 6 in a flying sprint, 8 at most. With no portal within 8 chunks the
   approach is always 2, so that it never changes the reach, which keys what is walked again.
   The areas
   approached add at most `MAX_APPROACHED_EXTRA_CHUNKS` (10 625, a render distance of 12)
   chunks together to the player's own, the nearest portal first: past a render distance of 12
   an area keeps as many shells as fit, rounded down to a multiple of 4 so that moving near a
   twin seldom changes it (`CAPPED_RADIUS_STEP`), and kept a step wider, so that a step back
   across a chunk border unloads none of it; the client's fog follows what it holds.
   The chunks of an area go by shells, nearest the
   twin first and those behind its plane after (`twin_area_offsets`), merged across the areas
   (`ChunkReach::portal_chunks`, kept by `SentChunks::portal_progress` while the portals do not
   change, so that a broadcast goes on from where the last stopped); left past the widest
   approach (8) and the margin, the area shrinks back to the view radius, so that releasing a
   sprint or landing unloads nothing. The sorted offsets are kept for the 16 (radius, facing)
   last used (`twin_area_offsets`). A reach holds only the open portals within its render
   distance plus the widest margin it is asked about (`MAX_REACH_MARGIN`), so that a pair
   opened far off leaves every reach, and what it keys, as it was. The loader lists those
   chunks once per reach too (`LoadedAround::behind_portals`), each tested only against the
   reaches near its twins: 1.1 ms for 8 players each by a portal at a render distance of 8,
   each time one comes into another chunk (`bench_portal_players`).
4. **Save**: on request or every 60 seconds, the metadata, the players and the changed chunks
   are handed to the writer thread. A generated chunk is saved too, but not one of a single
   kind of cell, which is generated again at once. Then, every 5 seconds, the chunks more than
   `KEPT_MARGIN` beyond the reach of every player (`ChunkReach::kept`) are forgotten
   (`world/unload.rs`), but those
   not saved yet, and none while the writer has saves to write: their file could be read back
   before it is written. A mob over chunks that are not loaded stays where it is.

The animals of a chunk are decided with it (`WorldGenerator::chunk_animals`): each column of
chunks may hold a herd (`world/generation/animals.rs`), decided by its position and the biome of
its centre, which belongs to the chunk holding the surface there, and the seas their shoals, the
deep caves their creatures, the villages their villagers and pens. They are born on approach
(`mob/birth.rs`), not with the chunk, which a render distance of 64 generates a kilometre away:
a generated chunk that has some is noted unborn (`ServerWorldMap::unborn`, saved in `world.ron`
as `unborn`) and saved, even when it is a single kind of cell, and its animals are born, from the
seed and its position as the generator puts them, once a player comes within
`MOB_BIRTH_DISTANCE` (13) chunks of it along x and z, or it lies in the area of a twin a player
sees through a portal (as far at most). That is the distance a client forgets a mob at
(`MOB_VIEW_DISTANCE` and its margin): they are born out of the client's view and walk into it
like the others. They are worked out at the end of `handle_player_inputs_system`, against the
columns around the players only when one moved to another chunk (or the twins changed), else
against the chunks noted since. A chunk is born once: it leaves the set, and a chunk read from
its file is never noted. A world saved before format version 9 has the animals of every chunk
it saved already. A spawn egg used on a block brings its mob there too (`place_block`).

The animals breed (`mob/breeding.rs`). A right click on an animal with its food in hand
(`MobKind::eats`: rye, carrots, potatoes, berries or meat by kind) feeds it, one item every
half second the button is held, rather than the player eating it (`combat::interact`). A fed
adult wants a mate for 30 s (`ServerMob::in_love`); `breed`, after the moves, walks two that
want one within 8 blocks to each other and, once 1.5 blocks apart, adds a young one between
them (`ServerMob::young`, half the size, `growing` for 10 minutes, then `grow_up`), and the
parents wait 5 minutes before they breed again. A young one fed grows up a tenth of its time
sooner, is not shorn and leaves no loot. A wolf or a cat fed its meat is tamed one time in
three (`TAME_CHANCE`): its `owner` is the player's name, as the ids change with each
connection. A tamed one runs to its owner farther than 6 blocks until 2.5 away, is brought to
its feet beyond 24 (`behavior::follow_owner`), and only tamed ones of the same owner breed,
their young belonging to them. The client draws a young one smaller (`MobModel`) and lets
hearts rise over one that wants a mate, and burst over one as it is tamed (`mob/hearts.rs`).

The villages (`world/generation/village/`) are built where `WorldGenSettings::villages` is set,
which a new world has and a world saved before them has not. The world is cut into regions of
512 blocks, each holding at most one village, whose centre is drawn from the seed and the
region and kept where its biome has a `VillageStyle`, deep inside it, on dry, rather flat land
(`placement.rs`). Its plan, a square around a well, streets and buildings along them, is laid
out from the seed and `TerrainNoises` alone (`layout.rs`, the buildings in `pieces.rs`), cached
by region in the `WorldGenerator`, and each chunk it touches places the blocks of the plan that
fall in it after the terrain and the plants: a village is the same whichever of its chunks is
generated first. Nothing grows on its columns (`Column::village`), and the caves stay under
them. The chests and barrels of a generated chunk come filled (`loot.rs`), and the animals of
its pens are born as a player comes near, like the herds.

The dungeons (`world/generation/dungeon/`) are built likewise where `WorldGenSettings::dungeons`
is set: a ruin with a cellar on flat land, a crypt off a cave (y 20 to 50), a sanctuary off a
cave by the lava (y 9 to 17), at most one of each per region of 256 blocks. `placement.rs` draws
a few places in the region and keeps the first that suits: a ruin reads the terrain and keeps
away from the village; the others carve one chunk (`Caves::carve`) and put their door in a
wall of the cave. `blueprints.rs` holds the layers of each, `loot.rs` its table (a new item goes
at the end). Their blocks are placed after the ores; `structure.rs` holds what they share with
the villages. The region `lair_region` holds no sanctuary, for the lair of a boss to come. Their
hostiles are not born with the chunks, which load beyond where a hostile despawns:
`dungeon_guards_system` (`mob/guards.rs`), every 40 ticks, 1 time in 4, adds one at a place of
the plan of each dungeon within 36 blocks of a player, up to 5 in it and within the caps of the
hostiles, out of the sight of the players and 8 blocks from them. A torch, lantern or lit
campfire within 3 cells of a place keeps it empty; a peaceful world has none.

The great structures (`dungeon/great.rs`) are three more kinds of dungeon (`DungeonKind::GREAT`),
rare (about one region in 30 to 50 each) and large: a temple buried in the sands of the desert, a
fortress fallen on the mountains, three floors high, and a city sunk on the sea floor round a
dome of glass that keeps its air, entered from below through a flooded passage that comes up as
a pool in its floor (water does not rise). `placement::on_its_land` samples 7 × 7 columns of the
footprint for the land of each (`suits`: sand and dry, mountain, unfrozen sea) and its flatness;
`great::Ground` fills under them (sand, cobblestone, gravel) and clears the sea over a city up to
its surface. Their plans are built by code a box at a time (`Plan`), into the layers of
characters of `blueprints.rs`, once per process. Each has its guards, its guardian, its chests
(`loot::table`) and a vault of wardstone, unbreakable, whose chests hold `GREAT_VAULT`, behind a
`vault_door` no hand opens (`structures.ron`): only the signal does. Its puzzle, all off as
generated, so that a chunk loaded evaluates the same: four levers on the wall of the temple's
hall, each over an ejector, the right one under the gold glyph, wired through the thickness of
the wall to the door (`great::lever_wall`), the others shoot arrows (`Arming`); the same in the
dome of the city, under coloured glyphs, the right colour that of the mosaic of the plaza, the
others pour water; the fortress's door beside a plate in a niche too low for a player, pressed by
an item thrown in. A lever inside each vault opens it from within. The temple's corridor has
plates beside ejectors and a pit. A region that holds a great structure has no common dungeon
(`WorldGenerator::dungeon_site`), and a world keeps them from the regions it had generated:
`WorldGenSettings::great_structures` lists those regions, measured from the names of the chunk
files (`chunk_files::saved_areas`) when a world saved before them is first opened
(`load_from_file::regions_generated`); `None` has none.

The systems of the server run one after the other on its thread: an integrated server would
otherwise share the compute pool with its client, whose frames would wait for its ticks.

The mobs and the dropped items move first, before the inputs of the tick are read. The mobs are
then pushed out of the players and of one another (`push_mobs`): only the server does it, and it
never moves a player, so the prediction of the clients is left alone.

Far mobs sleep (`mob/sleep.rs`). `wake_system`, first of the mob systems, works out once per tick
which mobs are awake (`ServerWorldMap::awake_mobs`): those within `MOB_SIMULATION_DISTANCE` (8)
chunks of a player along x and z, at any height (a set of chunk columns built from the players'
chunks), and those in the areas of the twins of the portals a player sees (`ChunkReach::areas`,
their radius capped at 8, as the mob view caps them at 12), plus the projectiles and the boss,
which their own systems fly and fight. It looks at every mob only once in 20 ticks and when a
player changes chunk or the twins seen change; in between, at the mobs awake and those changed
since (`AwakeMobs::note_changed`, from `broadcast_world_state`), a sleeping mob not moving. The mob
systems after it go through the awake mobs only:
`think_system`, `villager_day_system`, the steps, the paths, the shoals, the pack survey, the
guards, breeding and the eggs, `push_mobs`, `burrow_at_dawn`, `fit_boxes_system`. A sleeping mob
is not marked changed, so its clients are sent nothing: between 8 and 12 chunks a player sees it
stand still. A sleeping animal still ages: once every `SLEEP_TICK_INTERVAL` (20) ticks its timers
(growing up, love, the wait before breeding again) go down by 20, so a young one grows up as fast;
it looks for no mate. A world with no player has no sleep at all (every mob is awake, the loaded
terrain alone keeping one still, as before): the tests of the mobs run with none, and a server
with no one unloads its saved chunks within seconds (`unload_far_chunks`). A tamed pet whose owner went farther than
8 chunks sleeps too, and no longer comes to it (`FOLLOW_TELEPORT`) until the owner comes back.

## The systems of a tick, in order

Before **Receive**: `mob::sleep::wake_system` (which mobs are awake), `mods::think_system` (every 4 ticks the mods tell the mobs of their kinds what
to do), `villager_day_system` (night sends the villagers home), `mob_behavior_system` (the animals wander, flee, follow their owner and
breed, the hostiles hunt and strike, the mobs of the packs do what their mod told them, `push_mobs`), `cinder_system` (the embers fly), `arrow_system` (the arrows fly), `fishing_system` (the floats of the rods), `hostile_spawning_system`,
`wildlife_system` (the herds coming back), `dungeon_guards_system`, and
`dropped_items_physics_system`. In **Simulate**, chained: `tick_damage_timers_system` (the
invulnerability and the memory of the last mob hit count down), `handle_player_inputs_system`
(movement, blocks, blows, eating; a fall hurts here), `boss_system`, `breathe_system`, `burn_system` (lava
first, then fire), `tick_furnaces_system` (the alembics too), `metabolism_system` (every 80 ticks: regeneration or
starvation), `trade_system`, `drop_on_death_system`, `pickup_dropped_items_system`, `home_system` (bedrolls and
signs), `block_ticks_system` (the one random tick, above), `liquid_flow_system`, `signal_system` (the
[signal](gameplay-world.md#the-signal)), `weather_system`, `remove_unfit_portals_system`. Every source of damage of a tick, the mobs'
included, comes before `drop_on_death_system`, and the pickups after it.
