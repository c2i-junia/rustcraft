# Baseline: protocol 149

Everything the network protocol became before each change got a file of its own in this folder.
The number in the name of this file is the `PROTOCOL_ID` of the game the day the folder was
created: the folder counts on from it, one per file added. Never rename or remove this file.

The numbers below are those `PROTOCOL_ID` took by hand, with what each one changed. A number
that is missing was taken by a change that left no note.

- **67**: The mods of the server tell their places of `/locate` with their commands.
- **68**: A mob that leaves the view of a client is taken back by `MobOutOfView`, not `MobRemoved`.
- **69**: The mobs come in batches, their states in `MobStates` and their motions in `MobMotions` on an unreliable channel of their own.
- **70**: The blocks and items of the signal join those of the engine.
- **71**: The rails and the minecarts.
- **72**: The villagers of the later professions, their levels in a trade, and `/orders`.
- **73**: Six new hostiles, the Frost Shard they throw, and `MobAction::Lurk`.
- **74**: Ten more enchantments, four of them taught by scrolls, two levels more of them on a stack (`Enchantments`), and the refusals of a table short of bookshelves or of a scroll.
- **76**: The Mother's Ember and the emberforged gear (`ItemId`), the work `ForgeWork::Temper` and the achievement `Emberforged`.
- **77**: The guardians of the dungeons, three new `MobKind` variants before `Pack`.
- **78**: The logistics, the funnel, the conveyor and the harvester (`BlockId`, `ItemId`), and `InventoryAction::Sort`.
- **79**: The great structures, their three guardians (`MobKind` variants before `Pack`), their `PlaceKind`s, and the regions of a world kept from them (`WorldGenSettings::great_structures`).
- **80**: `ServerToClientMessage::Transfer`.
- **81**: The adventure mode (`GameMode::Adventure`), the void world (`WorldPreset::Void`) and the day that stands still (`ServerToClientMessage::DayFrozen`).
- **82**: The side panel and the action bar of the mods (`ServerToClientMessage::ModSidebar`, `ModActionBar`).
- **83**: The connect token of a `ServerToClientMessage::Transfer`, for the authenticated transport of the official network.
- **84**: The veil of a sky well (`SkyWell::veil`).
- **85**: The death by another player's blow (`DeathCause::Slain`).
- **86**: The `cushion` and `climb` flags of a block (`BlockFlags`).
- **87**: The waiting room of the mini-games (`ServerToClientMessage::WaitingRoom`).
- **88**: The hardness of a block (`BlockProps::hardness`) instead of its hits by hand, and its `breaking_progress` a part of `BREAK_PROGRESS_FULL`.
- **89**: A player who left (`ServerToClientMessage::PlayerLeft`).
- **90**: The view from the front of the player (`ViewMode::ThirdPersonFront`).
- **91**: The eating of a player (`PlayerUpdateEvent::eat_ms`).
- **92**: The second batch of the mod API: a sound for one player, the look of a teleport, the selected slot, the build zones, the cooldowns of the items of the mods, the texts of the language files with parameters (`ServerToClientMessage::ModSoundHere` to `ModLangChat`), the items whose clicks go to the mods (`ModNames::used_items`) and the jump boost (`EffectKind::JumpBoost`, `MovementState::jump_boost`).
- **93**: The intro card, the bar at the top and the results of a round (`RoundIntro`, `RoundHud`, `RoundResults`).
- **94**: The panel of the group of the official network (`ServerToClientMessage::Party`).
- **96**: The Game Night of a group and its crown (`ServerToClientMessage::GameNight`, `PartyPanelMember::crown`).
- **97**: The ghosts of the races (`GhostStart`, `GhostFrames`, `GhostStop`).
- **98**: The off hand (`PlayerUpdateEvent::off_hand`, `InventoryAction::SwapHands`).
- **100**: The progression of the official network: the levels of the players (`ServerToClientMessage::PlayerLevels`, `PartyPanelMember::level`), the experience of a round on its results (`RoundResultsView::progress`) and the profile (`ServerToClientMessage::Profile`).
- **102**: The bar of a boss of a mod (`ServerToClientMessage::ModBossBar`).
- **107**: The offers of a merchant of a mod (`TradeView::own`).
- **108**: The Workshop, the Hall of Records and the rivals of the official network: what the players wear (`ServerToClientMessage::PlayerLooks`), the Workshop's screen (`Workshop`), the statues of the Hall (`Figures`) and the cosmetics and rivals of the profile (`ProfileView`).
- **110**: Season 1, its track on the profile (`ProfileView::season`) and its tier on the results of a round (`RoundProgressView::season`).
- **111**: The camera of a player who watches a round (`ServerToClientMessage::Spectating`), and the shots of the camera of a mod (`ServerToClientMessage::CameraShot`).
- **112**: The uses of each hand of a player (`PlayerUpdateEvent::hand_uses`), so that the others see the hand used swing.
- **113**: The death of a mob (`ServerToClientMessage::MobSlain`), which the clients draw falling.
- **114**: The chests open near a player (`ServerToClientMessage::ChestLids`), whose lids the clients draw open.
- **115**: The bed a player sleeps in (`MovementState::sleeping`), which the others see it lying in.
- **116**: The server's tick of the update of a player (`PlayerUpdateEvent::tick`), which the others interpolate it by.
- **117**: The text of the signs, sent with the furniture (`Decorations::signs`), which the clients draw on them.
- **118**: The lines of the server in the chat (`ServerToClientMessage::SystemChat`): arrivals, departures and what the operators did.
- **119**: The elytra: the glide (`MovementState::is_gliding`, `gliding_forbidden`), the press that opens it (`NetworkAction::Glide`) and the death of a crash (`DeathCause::Crash`).
- **120**: The scenery of the mods (`ServerToClientMessage::Scenery`): floating labels, portal films and the marks on what a right click uses.
- **121**: The options of the rules of a waiting room (`WaitingRoomView::options`), and the series of rounds of a mini-game (`ServerToClientMessage::RoundSeries`).
- **122**: The replays of the mini-games drawn as whole players (`GhostView::style`), with what each does and holds in each frame (`GhostFrame::acts`, `GhostFrame::gear`).
- **123**: The shop of a mod (`ServerToClientMessage::Shop`), a screen of tabs of offers.
- **124**: The middle click of Creative, a full stack into a hotbar slot (`InventoryAction::PickFromCatalog`).
- **125**: The gravity of a player (`MovementState::gravity`), turned by the gravity crystals, whose block and item take new ids.
- **126**: The timing windows and the states of a walker's moves in its movement state (`MovementState::footwork`): coyote time, jump buffer, roll, slide, mantle, wall-kicks, the flaps, thermal and dive of the Ember Wings, and the chain of the grapple, whose item takes a new id.
- **129**: The accessories, six slots after the off hand (`players::accessories`), the harness buckles of the inventory (`Inventory::buckles`) and the accessory of an item in the content; the passives and the wings the others see (`PlayerUpdateEvent::passives`, `wings`), the wings of a ghost (`GhostGear::wings`), and the accessories a game lent, which lock the slots (`Inventory::loan`).
- **130**: The chunks a client keeps of a server's world: its key (`AuthRegisterResponse:: world_cache`), the chunks the client holds (`CachedChunks`, `AuthRegisterRequest:: chunk_cache`), those unchanged sent as positions (`ChunksUnchanged`) and asked again (`ResendChunks`).
- **131**: The TNT and the blasts (`ServerToClientMessage::Blast`, `PrimedTnts`), the death of a blast (`DeathCause::BlownUp`), the blast resistance of the blocks in the content (`BlockProps::blast_resistance`) and the new engine block `Tnt`, after which the content's blocks take new ids.
- **132**: The rift pearls: the pearl in flight (`MobKind::ThrownPearl`), the wait between two (`MovementState::pearl_wait_ms`, `pearl_cooldown_ms`) and the rule that forbids them (`ForbiddenMoves::rift_pearls`).
- **133**: The slide and the roll on a key of their own (`NetworkAction::SlideOrRoll`), whose press a walker's movement state keeps (`Footwork::slide_key_held`): sneak only sneaks.
- **134**: Mod commands carry their usage to the client (`ModNames::usages`), from which the chat completes their arguments.
- **135**: Where a mob hatched from a spawn egg was put (`ServerMob::hatched`).
- **136**: The shop's offers say whether their goods are enchanted (`ShopOfferView::enchanted`).
- **137**: The spells: a cast carried by the input (`PlayerFrameInput::cast`), the trace (`NetworkAction::Trace`), the spellbook in the movement state, the updraft's height (`EtherColumn::height`), the spells seen and their impacts, the glyphs learned, the death by a spell, and the hexes of the mobs (`ServerMob::hex`).
- **138**: The air accessories: the moves `AccessoryMove::AirJump`, `Rocket`, `SlowFall`, `ChargedJump`, `Slam`, `Gust` and `Dash`, their state in the `Footwork` (`air_jumps`, `air_jumped`, `opening_held`, `rocket_spent_ms`, `rocketing`, `caped`, `spring_ms`, `sprung`, `slamming`, `slams`, `accessory_key_held`, `gust_spent_ms`, `gusts`, `bracer_ms`, `bracer_heading`, `bracer_cooldown_ms`, `air_dashed`, `bracer_dashes`), their rules (`ForbiddenMoves::air_jumping`, `rocketing`, `slow_falling`, `charged_jumping`, `slamming`, `gusting`, `dashing`) and the cape on the back (`PlayerUpdateEvent::cape`).
- **139**: A line of `ModSidebar` may be a text of the language files (`\u{1F}key\u{1F}args…`), translated and cut to 40 characters by the client, and the answer of a mod's command may be such a line, translated by the client in the chat.
- **140**: Zones declared by a worldgen (`Zone`), with their gravity, reach and look.
- **141**: The rule of the fights in the movement state (`MovementState::combat`), the tick a client drew the others at in each input (`PlayerFrameInput::remote_tick`) and the blows of the players on each other (`ServerToClientMessage::PlayerStruck`).
- **142**: A zone's gravity may pull away from its axis (`ZoneGravity::Outward`).
- **143**: Netcode v2 (`docs/design/netcode-v2.md`): the number of each input (`PlayerFrameInput::seq`) and the last one acknowledged (`OwnMotion::last_ack_seq`), the teleports counted in the movement state (`MovementState::teleport_epoch`), and the blows dodged or shielded (`StruckKind::Dodged`, `Shielded`); the channels of `shared::channels`, the inputs and the snapshots unreliable, and a first byte of each message telling whether it is compressed; the state of the players split into `PlayerSnapshot`, `PlayerState`, `OwnInventory` and `OwnVitals` (`PlayerUpdate` retired), and the copy of its chunk each block update applies to (`WorldUpdate::generation`, `BlockUpdate::generation`).
- **144**: The grapple v2 in the movement state: the face, the swing and the ledge of the chain (`Rope`), how long the key of the accessory is held and the pull (`Footwork`).
- **145**: The orb of ether (`MobKind::EtherOrb`), the ball of The Orb.
- **146**: The ender chest (`BlockId::EnderChest`, `InventoryAction::OpenPack(ENDER_CHEST_PACK)`).
- **147**: The modules and the packs a world has on and its rules in the answer to a join (`AuthRegisterResponse::active_features`, `rules`), and where each block, item, mob and recipe comes from with the packs' manifests in the content (`Content::block_origins`, `pack_manifests`); the extensible envelope of the feature modules' messages, in both directions (`ClientToServerMessage::Feature`, `ServerToClientMessage::Feature`, `FeatureMessage`): new features send their messages in it, and the core message enums stop growing for them.
- **148**: The rule `keep_inventory` (`WorldRules::keep_inventory`), in the answer to a join.
- **149**: The chunks of a `WorldUpdate` written as they hold their cells, a palette and a byte per position (`codec::wire_chunks`), rather than as runs.
