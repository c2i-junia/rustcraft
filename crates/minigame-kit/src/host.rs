//! What the kit asks of the server, behind a trait: [`ModHost`] calls the imports of the mod
//! API, and the tests put a fake in its place.

use rustcraft_modapi::bots::{
    HabitantLook, Orders as BotOrders, Status as BotStatus, Style as BotStyle,
};
use rustcraft_modapi::client::{
    BossBar, CameraShot, Replay, RoundHud, RoundIntro, RoundResults, RoundSeries, Shop,
    WaitingOption, WaitingRoom, WatchedPlayer,
};
use rustcraft_modapi::ghosts::{GhostId, PlayOptions, PlaybackId};
use rustcraft_modapi::maps::PlacementId;
use rustcraft_modapi::mobs::{FireballFlight, MobHealth};
use rustcraft_modapi::network::{GameResult, HabitantPolicy, Phase, RoundStat};
use rustcraft_modapi::players::{Effect, Enchantment, PlacedPortal, TradeOffer, WornAccessories};
use rustcraft_modapi::world::{Blast, BlastResult};
use rustcraft_modapi::{
    BlockId, BlockPos, GameMode, ItemId, LangText, MobId, MobKind, PlayerId, Region, Vec3,
};

/// The server, as the kit and the games see it: the imports of `rustcraft_modapi` they use.
/// [`ModHost`] is the real one; a test implements it to watch what a round does.
pub trait Host {
    /// The players connected, in the order of their ids.
    fn connected(&self) -> Vec<PlayerId>;
    /// The name of `player`, if it is connected.
    fn name(&self, player: PlayerId) -> Option<String>;
    /// The account of `player` on the hub, if it has one.
    fn account(&self, player: PlayerId) -> Option<String>;
    /// The group of the network `player` is in (`players::party`), a key the same for its
    /// members here; none by default.
    fn party(&self, player: PlayerId) -> Option<String> {
        let _ = player;
        None
    }
    /// The position of `player` (the centre of its body), if it is connected.
    fn position(&self, player: PlayerId) -> Option<Vec3>;
    /// Moves `player` so that its feet are at `to`.
    fn teleport(&mut self, player: PlayerId, to: Vec3) -> bool;
    /// Sets the health of `player`, at most 20.
    fn set_health(&mut self, player: PlayerId, health: u32);
    /// Shields `player` from the blows of the others, or no more (`players::set_damage_immune`).
    /// Nothing by default.
    fn set_damage_immune(&mut self, player: PlayerId, immune: bool) {
        let _ = (player, immune);
    }
    /// Sets the food of `player`, at most 20.
    fn set_hunger(&mut self, player: PlayerId, food: u32);
    /// Empties the inventory of `player`, its armour and its off hand included, never its
    /// accessory slots (`players::clear_inventory`).
    fn clear_inventory(&mut self, player: PlayerId);
    /// Sets the game mode of `player`.
    fn set_game_mode(&mut self, player: PlayerId, mode: GameMode);
    /// Sets where `player` respawns; none gives it back to the world's.
    fn set_spawn(&mut self, player: PlayerId, at: Option<Vec3>);
    /// Puts `player` in the team named `team` on the server (`players::set_team`): the players
    /// of a team do not hurt each other; none takes it out of its team. Nothing by default.
    fn set_team(&mut self, player: PlayerId, team: Option<&str>) {
        let _ = (player, team);
    }
    /// Gives `count` of `item` to `player`.
    fn give_item(&mut self, player: PlayerId, item: ItemId, count: u32);
    /// Puts `item`, a piece of armour or an accessory, on `player` (`players::equip`); false when
    /// it could not, and by default.
    fn equip(&mut self, player: PlayerId, item: ItemId) -> bool {
        let _ = (player, item);
        false
    }
    /// The accessory slots of `player` (`players::accessories`); none when it is not connected,
    /// and by default.
    fn accessories(&self, player: PlayerId) -> Option<WornAccessories> {
        let _ = player;
        None
    }
    /// Puts `item` in the accessory slot `slot` of `player`, or empties it with none
    /// (`players::set_accessory`); false when it could not, and by default.
    fn set_accessory(&mut self, player: PlayerId, slot: u8, item: Option<ItemId>) -> bool {
        let _ = (player, slot, item);
        false
    }
    /// Lends `player` the accessories of `loadout` and locks its accessory slots, its own set
    /// aside (`players::lock_accessories`); false when it could not, and by default.
    fn lock_accessories(&mut self, player: PlayerId, loadout: &[ItemId]) -> bool {
        let _ = (player, loadout);
        false
    }
    /// Gives `player` its own accessories back, unlocked (`players::unlock_accessories`); false
    /// when none were lent, and by default.
    fn unlock_accessories(&mut self, player: PlayerId) -> bool {
        let _ = player;
        false
    }
    /// Sets the glyphs of the wizards `player` knows, by their names, the novice ones always
    /// known (`players::set_glyphs`); an empty list takes back those learned. False when it
    /// could not, and by default.
    fn set_glyphs(&mut self, player: PlayerId, glyphs: &[&str]) -> bool {
        let _ = (player, glyphs);
        false
    }
    /// Sets the ether of `player`, 0 to 150 (`players::set_ether`). False when it could not, and
    /// by default.
    fn set_ether(&mut self, player: PlayerId, ether: f32) -> bool {
        let _ = (player, ether);
        false
    }
    /// Brings `player`, dead, back where it respawns (`players::respawn`); false when it could
    /// not, and by default.
    fn respawn(&mut self, player: PlayerId) -> bool {
        let _ = player;
        false
    }
    /// Writes `message` in the chat of `player`.
    fn tell(&mut self, player: PlayerId, message: &str);
    /// Shows a title to `player`; a text that is a key of the language files is translated.
    fn show_title(&mut self, player: PlayerId, title: &str, subtitle: &str);
    /// Shows `text` over the hotbar of `player`.
    fn action_bar(&mut self, player: PlayerId, text: &str);
    /// Shows the side panel of `player`.
    fn set_sidebar(&mut self, player: PlayerId, title: &str, lines: &[String]);
    /// Shows the waiting room of `player` in place of its side panel; none takes it away.
    /// Nothing by default.
    fn set_waiting_room(&mut self, player: PlayerId, room: Option<&WaitingRoom>) {
        let _ = (player, room);
    }
    /// [`Host::set_waiting_room`], with the options of the round under its players. By default
    /// the room alone.
    fn set_waiting_room_options(
        &mut self,
        player: PlayerId,
        room: Option<&WaitingRoom>,
        options: &[WaitingOption],
    ) {
        let _ = options;
        self.set_waiting_room(player, room);
    }
    /// Shows the intro card of the round to `player`; none takes it away. Nothing by default.
    fn set_round_intro(&mut self, player: PlayerId, intro: Option<&RoundIntro>) {
        let _ = (player, intro);
    }
    /// Shows the bar at the top of the screen of `player`; none takes it away. Nothing by
    /// default.
    fn set_round_hud(&mut self, player: PlayerId, hud: Option<&RoundHud>) {
        let _ = (player, hud);
    }
    /// Shows the results of the round to `player`; none takes them away. Nothing by default.
    fn set_round_results(&mut self, player: PlayerId, results: Option<&RoundResults>) {
        let _ = (player, results);
    }
    /// Shows the series of rounds to `player`, under the bar at the top and on the results; none
    /// takes it away. Nothing by default.
    fn set_round_series(&mut self, player: PlayerId, series: Option<&RoundSeries>) {
        let _ = (player, series);
    }
    /// Tells `player` it watches the round, its camera free to follow one of `players`, those in
    /// play; none gives it back its own eyes (`client::set_spectating`). Nothing by default.
    fn set_spectating(&mut self, player: PlayerId, players: Option<&[WatchedPlayer]>) {
        let _ = (player, players);
    }
    /// Plays `shot` to `player`, its camera away from its eyes; none ends one that plays
    /// (`client::set_camera_shot`). Nothing by default.
    fn set_camera_shot(&mut self, player: PlayerId, shot: Option<&CameraShot>) {
        let _ = (player, shot);
    }
    /// Plays the replay of a moment of the round to `player`, its client playing again what it
    /// saw over its window; none ends it (`client::set_replay`). Nothing by default.
    fn set_replay(&mut self, player: PlayerId, replay: Option<&Replay>) {
        let _ = (player, replay);
    }
    /// Tells the hub the phase of this instance, with its players now and the most its round
    /// takes (`Settings::max_players`, which the options chosen may change): the queue sends
    /// no more there.
    fn set_phase(&mut self, phase: Phase, max_players: u32) -> Result<(), String>;
    /// Sends the results of the round to the hub, once per round: a round begins with the start
    /// of the server, and again with the phase `Waiting` after a report.
    fn report(&mut self, results: &[GameResult]) -> Result<(), String>;
    /// [`report`](Host::report), with what the game counted of the players' rounds, for the
    /// trophies and the challenges of the hub. By default the results alone.
    fn report_stats(&mut self, results: &[GameResult], stats: &[RoundStat]) -> Result<(), String> {
        let _ = stats;
        self.report(results)
    }
    /// Asks the hub for a lobby for `player`, which it is then sent to.
    fn to_lobby(&mut self, player: PlayerId) -> Result<(), String>;
    /// Whether the server plays the game on the bench (`network::bench`): one player may start
    /// a round alone, whatever `min_players` says. False by default.
    fn bench(&self) -> bool {
        false
    }
    /// Writes `message` to the server's log, as information.
    fn log(&mut self, message: &str);
    /// Writes a text of the language files in the chat of `player` (`players::tell_lang`).
    /// Nothing by default.
    fn tell_lang(&mut self, player: PlayerId, text: &LangText) {
        let _ = (player, text);
    }
    /// Shows a title of the language files to `player` (`client::show_title_lang`). Nothing by
    /// default.
    fn show_title_lang(&mut self, player: PlayerId, title: &LangText, subtitle: &LangText) {
        let _ = (player, title, subtitle);
    }
    /// Shows a text of the language files over the hotbar of `player`
    /// (`client::action_bar_lang`). Nothing by default.
    fn action_bar_lang(&mut self, player: PlayerId, text: &LangText) {
        let _ = (player, text);
    }
    /// Plays the sound `name` for `player` alone (`client::play_sound_for`). Nothing by default.
    fn play_sound_for(&mut self, player: PlayerId, name: &str, volume: f32, pitch: f32) {
        let _ = (player, name, volume, pitch);
    }
    /// Adds `velocity` to that of `player` (`players::launch`). Nothing by default.
    fn launch(&mut self, player: PlayerId, velocity: Vec3) {
        let _ = (player, velocity);
    }
    /// Gives back at once all that the moves of the air of `player` spend
    /// (`players::recharge_moves`). Nothing by default.
    fn recharge_moves(&mut self, player: PlayerId) {
        let _ = player;
    }
    /// Gives `player` an effect (`players::add_effect`). Nothing by default.
    fn add_effect(&mut self, player: PlayerId, kind: Effect, level: u8, ticks: u32) {
        let _ = (player, kind, level, ticks);
    }
    /// Takes every effect away from `player` (`players::clear_effects`). Nothing by default.
    fn clear_effects(&mut self, player: PlayerId) {
        let _ = player;
    }
    /// Recharges `item` for `player` for `ticks` (`players::set_cooldown`). Nothing by default.
    fn set_cooldown(&mut self, player: PlayerId, item: ItemId, ticks: u32) {
        let _ = (player, item, ticks);
    }
    /// Lets `player` build only inside `zones`, none anywhere (`players::set_build_zones`).
    /// Nothing by default.
    fn set_build_zones(&mut self, player: PlayerId, zones: Option<&[Region]>) {
        let _ = (player, zones);
    }
    /// The portals `player` placed with its portal gun, the blue first (`players::portals`);
    /// none by default.
    fn portals(&self, player: PlayerId) -> Vec<PlacedPortal> {
        let _ = player;
        Vec::new()
    }
    /// Closes both portals of `player`, as an emancipation grid does (`players::clear_portals`):
    /// whether it had one; false by default.
    fn clear_portals(&mut self, player: PlayerId) -> bool {
        let _ = player;
        false
    }
    /// Moves `player`, its feet at `to`, looking toward `yaw` and `pitch` in degrees
    /// (`players::teleport_facing`); false when it could not, and by default.
    fn teleport_facing(&mut self, player: PlayerId, to: Vec3, yaw: f32, pitch: f32) -> bool {
        let _ = (player, to, yaw, pitch);
        false
    }
    /// Puts `count` of `item` in the slot `slot` of `player` (`players::set_slot`); false when
    /// it could not, and by default.
    fn set_slot(&mut self, player: PlayerId, slot: u8, item: ItemId, count: u32) -> bool {
        let _ = (player, slot, item, count);
        false
    }
    /// Selects the hotbar slot `slot` of `player` (`players::select_slot`). Nothing by default.
    fn select_slot(&mut self, player: PlayerId, slot: u8) {
        let _ = (player, slot);
    }
    /// How many of `item` `player` carries in the 36 slots of its inventory and its accessory
    /// slots, not in the off hand nor as armour (`players::count_item`); 0 by default.
    fn count_item(&self, player: PlayerId, item: ItemId) -> u32 {
        let _ = (player, item);
        0
    }
    /// Takes `count` of `item` from `player`'s inventory (`players::take_item`): how many it
    /// took, 0 by default.
    fn take_item(&mut self, player: PlayerId, item: ItemId, count: u32) -> u32 {
        let _ = (player, item, count);
        0
    }
    /// Strings a zipline between the posts at `a` and `b` (`world::string_zipline`): whether
    /// the cable is there; false by default.
    fn string_zipline(&mut self, a: BlockPos, b: BlockPos) -> bool {
        let _ = (a, b);
        false
    }
    /// Blows a blast up (`world::explode`): the cells it broke and the players it hit. Nothing
    /// by default.
    fn explode(&mut self, blast: &Blast) -> BlastResult {
        let _ = blast;
        BlastResult {
            broken: Vec::new(),
            hits: Vec::new(),
        }
    }
    /// Lights the TNT block at `pos` with a fuse of `fuse` ticks, which blows up then if `blast`
    /// (`world::prime_tnt`): its id, none by default.
    fn prime_tnt(&mut self, pos: BlockPos, fuse: u32, blast: bool) -> Option<u32> {
        let _ = (pos, fuse, blast);
        None
    }
    /// Where the primed TNT `id` is and the ticks left of its fuse (`world::primed_tnt`); none
    /// by default.
    fn primed_tnt(&self, id: u32) -> Option<(Vec3, u32)> {
        let _ = id;
        None
    }
    /// The way `player` looks, a vector of length 1 from its eyes (`players::look`), if it is
    /// connected. None by default.
    fn look(&self, player: PlayerId) -> Option<Vec3> {
        let _ = player;
        None
    }
    /// Puts `block` in every cell of `area` (`world::fill`): how many it filled, 0 by default.
    fn fill(&mut self, area: Region, block: BlockId) -> u32 {
        let _ = (area, block);
        0
    }
    /// Copies the cells of `src` to the box whose lowest corner is `dest` (`world::copy`): how
    /// many it wrote, 0 by default.
    fn copy(&mut self, src: Region, dest: BlockPos) -> u32 {
        let _ = (src, dest);
        0
    }
    /// Starts recording `player`'s way (`ghosts::record_start`); false when it could not, and
    /// by default.
    fn record_start(&mut self, player: PlayerId) -> bool {
        let _ = player;
        false
    }
    /// Starts recording `player`'s way, keeping its last `ticks` alone (`ghosts::record_last`);
    /// false when it could not, and by default.
    fn record_last(&mut self, player: PlayerId, ticks: u32) -> bool {
        let _ = (player, ticks);
        false
    }
    /// Stops recording `player`: the ghost it made (`ghosts::record_stop`); none when nothing
    /// recorded it, and by default.
    fn record_stop(&mut self, player: PlayerId) -> Option<GhostId> {
        let _ = player;
        None
    }
    /// Plays `ghost` to `viewers` alone, tinted `color`, its tick `start_tick` now
    /// (`ghosts::play`): the playback, none when it could not, and by default.
    fn play_ghost(
        &mut self,
        viewers: &[PlayerId],
        ghost: GhostId,
        start_tick: i32,
        color: u32,
    ) -> Option<PlaybackId> {
        let _ = (viewers, ghost, start_tick, color);
        None
    }
    /// [`play_ghost`](Host::play_ghost) at `speed`, 0.5 at half speed
    /// (`ghosts::play_at_speed`): the playback, none when it could not, and by default.
    fn play_ghost_at_speed(
        &mut self,
        viewers: &[PlayerId],
        ghost: GhostId,
        start_tick: i32,
        color: u32,
        speed: f32,
    ) -> Option<PlaybackId> {
        let _ = (viewers, ghost, start_tick, color, speed);
        None
    }
    /// [`play_ghost_at_speed`](Host::play_ghost_at_speed) as the replay of a moment: the player
    /// drawn as itself, with what it holds, its blows and its hurts, and the blocks around it as
    /// they were (`ghosts::play_replay`). The playback, none when it could not; by default played
    /// as a ghost.
    fn play_replay(
        &mut self,
        viewers: &[PlayerId],
        ghost: GhostId,
        start_tick: i32,
        color: u32,
        speed: f32,
    ) -> Option<PlaybackId> {
        self.play_ghost_at_speed(viewers, ghost, start_tick, color, speed)
    }
    /// The samples of `ghost`, a tick each (`ghosts::info`); none for no ghost, and by default.
    fn ghost_ticks(&self, ghost: GhostId) -> Option<u32> {
        let _ = ghost;
        None
    }
    /// Stops `playback` (`ghosts::stop`). Nothing by default.
    fn stop_ghost(&mut self, playback: PlaybackId) {
        let _ = playback;
    }
    /// Lets the server drop `ghost` (`ghosts::forget`). Nothing by default.
    fn forget_ghost(&mut self, ghost: GhostId) {
        let _ = ghost;
    }
    /// The time of `ghost`, in milliseconds from its start, at its sample nearest to `at`
    /// (`ghosts::time_near`); none when its way passes farther, and by default.
    fn ghost_time_near(&self, ghost: GhostId, at: Vec3) -> Option<u32> {
        let _ = (ghost, at);
        None
    }
    /// Keeps `ghost` on the hub as a run of `account` of `time_ms` on `course`
    /// (`network::save_ghost`); its answer comes to [`Game::on_ghost_saved`]. Unavailable by
    /// default.
    ///
    /// [`Game::on_ghost_saved`]: crate::Game::on_ghost_saved
    fn save_ghost(
        &mut self,
        ghost: GhostId,
        course: &str,
        account: &str,
        time_ms: u64,
    ) -> Result<(), String> {
        let _ = (ghost, course, account, time_ms);
        Err("unavailable".to_string())
    }
    /// Asks the hub for the best ghost of `account` on `course`, or for the record of the
    /// course (`network::load_ghost`): the number its answer comes to [`Game::on_ghost_loaded`]
    /// with. Unavailable by default.
    ///
    /// [`Game::on_ghost_loaded`]: crate::Game::on_ghost_loaded
    fn load_ghost(&mut self, course: &str, account: Option<&str>) -> Result<u64, String> {
        let _ = (course, account);
        Err("unavailable".to_string())
    }
    /// Shows the bar of a boss at the top of the screen of `player`; none takes it away
    /// (`client::set_boss_bar`). Nothing by default.
    fn set_boss_bar(&mut self, player: PlayerId, bar: Option<&BossBar>) {
        let _ = (player, bar);
    }
    /// Makes a mob of `kind` appear standing at `at` (`mobs::spawn`): its id, none when it could
    /// not, and by default.
    fn spawn_mob(&mut self, kind: MobKind, at: Vec3) -> Option<MobId> {
        let _ = (kind, at);
        None
    }
    /// Removes the mob `mob`, if it is there (`mobs::remove`). Nothing by default.
    fn remove_mob(&mut self, mob: MobId) {
        let _ = mob;
    }
    /// Launches a fireball of `owner` centred at `at`, at `velocity` in blocks per second, which
    /// bursts on what it meets or after `life` ticks (`mobs::launch_fireball`): its id, none when
    /// it could not, and by default.
    fn launch_fireball(
        &mut self,
        owner: PlayerId,
        at: Vec3,
        velocity: Vec3,
        life: u32,
    ) -> Option<MobId> {
        let _ = (owner, at, velocity, life);
        None
    }
    /// The fireball `mob`, flying or burst, and where (`mobs::fireball`); none once it is gone,
    /// and by default.
    fn fireball(&self, mob: MobId) -> Option<FireballFlight> {
        let _ = mob;
        None
    }
    /// Pins `mob` where it stands, or unpins it (`mobs::pin`): a pinned mob neither moves nor is
    /// pushed, and only turns to the nearest player. False for no such mob, and by default.
    fn pin_mob(&mut self, mob: MobId, pinned: bool) -> bool {
        let _ = (mob, pinned);
        false
    }
    /// The health of `mob` (`mobs::health`); none once it is gone, and by default.
    fn mob_health(&self, mob: MobId) -> Option<MobHealth> {
        let _ = mob;
        None
    }
    /// The centre of the body of `mob` (`mobs::position`); none once it is gone, and by
    /// default.
    fn mob_position(&self, mob: MobId) -> Option<Vec3> {
        let _ = mob;
        None
    }
    /// Who last touched the orb of ether `mob`, and how many ticks ago (`mobs::touched_by`);
    /// none for no such orb or no touch yet, and by default.
    fn touched_by(&self, mob: MobId) -> Option<(PlayerId, u32)> {
        let _ = mob;
        None
    }
    /// Summons the Ember Mother standing at `at` (`mobs::summon_boss`): her id, none when she
    /// could not come, and by default.
    fn summon_boss(&mut self, at: Vec3) -> Option<MobId> {
        let _ = at;
        None
    }
    /// Opens the trade screen of `player` with `mob`, showing `offers` (`players::open_trade`);
    /// false when it could not, and by default.
    fn open_trade(&mut self, player: PlayerId, mob: MobId, offers: &[TradeOffer]) -> bool {
        let _ = (player, mob, offers);
        false
    }
    /// Shows `shop` to `player`, or closes it (`client::set_shop`). Nothing by default.
    fn set_shop(&mut self, player: PlayerId, shop: Option<&Shop>) {
        let _ = (player, shop);
    }
    /// Puts `enchantment` at `level` on every stack of `item` `player` carries
    /// (`players::enchant`): how many it changed, 0 by default.
    fn enchant(
        &mut self,
        player: PlayerId,
        item: ItemId,
        enchantment: Enchantment,
        level: u8,
    ) -> u32 {
        let _ = (player, item, enchantment, level);
        0
    }
    /// Places the saved map `name` of the pack, its lowest corner at `at`, turned by `turns`
    /// quarter turns (`maps::place`): its placement. Unavailable by default.
    fn place_map(&mut self, name: &str, at: BlockPos, turns: u8) -> Result<PlacementId, String> {
        let _ = (name, at, turns);
        Err("unavailable".to_string())
    }
    /// Puts the placement `placement` back as its map was saved (`maps::reset`): the cells it
    /// wrote. Unavailable by default.
    fn reset_map(&mut self, placement: PlacementId) -> Result<u32, String> {
        let _ = placement;
        Err("unavailable".to_string())
    }
    /// Where the mark `name` of the map of `placement` is in the world (`maps::mark`); none by
    /// default.
    fn map_mark(&self, placement: PlacementId, name: &str) -> Option<BlockPos> {
        let _ = (placement, name);
        None
    }
    /// The box `placement` fills (`maps::bounds`); none by default.
    fn map_bounds(&self, placement: PlacementId) -> Option<Region> {
        let _ = placement;
        None
    }
    /// The chunks of the box of `placement` its map has not gone into yet (`maps::pending`);
    /// none by default.
    fn map_pending(&self, placement: PlacementId) -> Option<u32> {
        let _ = placement;
        None
    }
    /// Forgets the placement `placement` (`maps::forget`): its cells stay, and the chunks that
    /// load are left alone. Nothing by default.
    fn forget_map(&mut self, placement: PlacementId) {
        let _ = placement;
    }
    /// Adds a bot named `Bot <name>` with its feet at `at` (`bots::spawn`): a player with no
    /// connection, which [`order_bot`](Host::order_bot) moves. None when it could not, and by
    /// default.
    fn spawn_bot(&mut self, name: &str, at: Vec3) -> Option<PlayerId> {
        let _ = (name, at);
        None
    }
    /// Takes the bot `bot` away (`bots::remove`); false when it is no bot, and by default.
    fn remove_bot(&mut self, bot: PlayerId) -> bool {
        let _ = bot;
        false
    }
    /// Gives the bot `bot` its orders, kept until the next (`bots::order`); false when it is no
    /// bot, and by default.
    fn order_bot(&mut self, bot: PlayerId, orders: &BotOrders) -> bool {
        let _ = (bot, orders);
        false
    }
    /// How the orders of the bot `bot` go (`bots::status`); none by default.
    fn bot_status(&self, bot: PlayerId) -> Option<BotStatus> {
        let _ = bot;
        None
    }
    /// Whether the bots of the kit are habitants here ([`spawn_habitant`](Host::spawn_habitant),
    /// `docs/reference/architecture/habitants.md`): on the official network, its bench aside. False
    /// by default: the bots are then the kit's `Bot` ones, and the option Bots shows.
    fn habitants(&self) -> bool {
        false
    }
    /// The hub's policy for the habitants of this server (`network::habitants_policy`): whether
    /// the admins let them play, and the personas the kit must not draw (another server runs
    /// them, or an account has their name). By default, on and none excluded.
    fn habitants_policy(&self) -> HabitantPolicy {
        HabitantPolicy {
            enabled: true,
            population_factor: 1.0,
            excluded: Vec::new(),
        }
    }
    /// Tells the hub the personas of the habitants this server runs now, all of them
    /// (`network::report_habitants`); nothing by default.
    fn report_habitants(&mut self, ids: &[u32]) {
        let _ = ids;
    }
    /// The time of the world outside, in milliseconds since 1970 (UTC): the hour of the
    /// habitants' sessions and the level they show. 0 by default.
    fn unix_time_ms(&self) -> u64 {
        0
    }
    /// Adds a habitant named `name` exactly, its feet at `at`, looking as `look` says; the chat
    /// says it joined unless `quiet` (`bots::spawn_habitant`). Its id, or why not; by default
    /// `unsupported`.
    fn spawn_habitant(
        &mut self,
        name: &str,
        at: Vec3,
        look: &HabitantLook,
        quiet: bool,
    ) -> Result<PlayerId, String> {
        let _ = (name, at, look, quiet);
        Err("unsupported".into())
    }
    /// Makes the bot `bot` say `text` in the chat, as a player who typed it (`bots::say`); false
    /// when it could not, and by default.
    fn say(&mut self, bot: PlayerId, text: &str) -> bool {
        let _ = (bot, text);
        false
    }
    /// Sets how the bot `bot` plays (`bots::set_style`); false when it could not, and by default.
    fn set_style(&mut self, bot: PlayerId, style: &BotStyle) -> bool {
        let _ = (bot, style);
        false
    }
    /// The style of a player of `skill`, 0 a beginner, 0.5 an average player, 1 a very good one
    /// (`bots::style_of_skill`); none by default.
    fn style_of_skill(&self, skill: f32) -> Option<BotStyle> {
        let _ = skill;
        None
    }
}

/// The server itself, through the imports of the mod API.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModHost;

impl Host for ModHost {
    fn connected(&self) -> Vec<PlayerId> {
        rustcraft_modapi::players::all()
    }

    fn name(&self, player: PlayerId) -> Option<String> {
        rustcraft_modapi::players::name(player)
    }

    fn account(&self, player: PlayerId) -> Option<String> {
        rustcraft_modapi::players::account(player)
    }

    fn party(&self, player: PlayerId) -> Option<String> {
        rustcraft_modapi::players::party(player)
    }

    fn position(&self, player: PlayerId) -> Option<Vec3> {
        rustcraft_modapi::players::position(player)
    }

    fn teleport(&mut self, player: PlayerId, to: Vec3) -> bool {
        rustcraft_modapi::players::teleport(player, to)
    }

    fn set_health(&mut self, player: PlayerId, health: u32) {
        rustcraft_modapi::players::set_health(player, health);
    }

    fn set_damage_immune(&mut self, player: PlayerId, immune: bool) {
        rustcraft_modapi::players::set_damage_immune(player, immune);
    }

    fn set_hunger(&mut self, player: PlayerId, food: u32) {
        rustcraft_modapi::players::set_hunger(player, food);
    }

    fn clear_inventory(&mut self, player: PlayerId) {
        rustcraft_modapi::players::clear_inventory(player);
    }

    fn set_game_mode(&mut self, player: PlayerId, mode: GameMode) {
        rustcraft_modapi::players::set_game_mode(player, mode);
    }

    fn set_spawn(&mut self, player: PlayerId, at: Option<Vec3>) {
        rustcraft_modapi::players::set_spawn(player, at);
    }

    fn set_team(&mut self, player: PlayerId, team: Option<&str>) {
        rustcraft_modapi::players::set_team(player, team);
    }

    fn give_item(&mut self, player: PlayerId, item: ItemId, count: u32) {
        rustcraft_modapi::players::give_item(player, item, count);
    }

    fn equip(&mut self, player: PlayerId, item: ItemId) -> bool {
        rustcraft_modapi::players::equip(player, item)
    }

    fn accessories(&self, player: PlayerId) -> Option<WornAccessories> {
        rustcraft_modapi::players::accessories(player)
    }

    fn set_accessory(&mut self, player: PlayerId, slot: u8, item: Option<ItemId>) -> bool {
        rustcraft_modapi::players::set_accessory(player, slot, item)
    }

    fn lock_accessories(&mut self, player: PlayerId, loadout: &[ItemId]) -> bool {
        rustcraft_modapi::players::lock_accessories(player, loadout)
    }

    fn unlock_accessories(&mut self, player: PlayerId) -> bool {
        rustcraft_modapi::players::unlock_accessories(player)
    }

    fn set_glyphs(&mut self, player: PlayerId, glyphs: &[&str]) -> bool {
        let glyphs: Vec<String> = glyphs.iter().map(|glyph| glyph.to_string()).collect();
        rustcraft_modapi::players::set_glyphs(player, &glyphs)
    }

    fn set_ether(&mut self, player: PlayerId, ether: f32) -> bool {
        rustcraft_modapi::players::set_ether(player, ether)
    }

    fn respawn(&mut self, player: PlayerId) -> bool {
        rustcraft_modapi::players::respawn(player)
    }

    fn tell(&mut self, player: PlayerId, message: &str) {
        rustcraft_modapi::players::tell(player, message);
    }

    fn show_title(&mut self, player: PlayerId, title: &str, subtitle: &str) {
        rustcraft_modapi::client::show_title(player, title, subtitle);
    }

    fn action_bar(&mut self, player: PlayerId, text: &str) {
        rustcraft_modapi::client::action_bar(player, text);
    }

    fn set_sidebar(&mut self, player: PlayerId, title: &str, lines: &[String]) {
        rustcraft_modapi::client::set_sidebar(player, title, lines);
    }

    fn set_waiting_room(&mut self, player: PlayerId, room: Option<&WaitingRoom>) {
        rustcraft_modapi::client::set_waiting_room(player, room);
    }

    fn set_waiting_room_options(
        &mut self,
        player: PlayerId,
        room: Option<&WaitingRoom>,
        options: &[WaitingOption],
    ) {
        rustcraft_modapi::client::set_waiting_room_options(player, room, options);
    }

    fn set_round_intro(&mut self, player: PlayerId, intro: Option<&RoundIntro>) {
        rustcraft_modapi::client::set_round_intro(player, intro);
    }

    fn set_round_hud(&mut self, player: PlayerId, hud: Option<&RoundHud>) {
        rustcraft_modapi::client::set_round_hud(player, hud);
    }

    fn set_round_results(&mut self, player: PlayerId, results: Option<&RoundResults>) {
        rustcraft_modapi::client::set_round_results(player, results);
    }

    fn set_round_series(&mut self, player: PlayerId, series: Option<&RoundSeries>) {
        rustcraft_modapi::client::set_round_series(player, series);
    }

    fn set_spectating(&mut self, player: PlayerId, players: Option<&[WatchedPlayer]>) {
        rustcraft_modapi::client::set_spectating(player, players);
    }

    fn set_camera_shot(&mut self, player: PlayerId, shot: Option<&CameraShot>) {
        rustcraft_modapi::client::set_camera_shot(player, shot);
    }

    fn set_replay(&mut self, player: PlayerId, replay: Option<&Replay>) {
        rustcraft_modapi::client::set_replay(player, replay);
    }

    fn set_phase(&mut self, phase: Phase, max_players: u32) -> Result<(), String> {
        rustcraft_modapi::network::set_phase_max(phase, max_players)
    }

    fn report(&mut self, results: &[GameResult]) -> Result<(), String> {
        rustcraft_modapi::network::report(results)
    }

    fn report_stats(&mut self, results: &[GameResult], stats: &[RoundStat]) -> Result<(), String> {
        rustcraft_modapi::network::report_stats(results, stats)
    }

    fn to_lobby(&mut self, player: PlayerId) -> Result<(), String> {
        rustcraft_modapi::network::to_lobby(player)
    }

    fn bench(&self) -> bool {
        rustcraft_modapi::network::bench()
    }

    fn log(&mut self, message: &str) {
        rustcraft_modapi::log::info(message);
    }

    fn tell_lang(&mut self, player: PlayerId, text: &LangText) {
        rustcraft_modapi::players::tell_lang(player, text);
    }

    fn show_title_lang(&mut self, player: PlayerId, title: &LangText, subtitle: &LangText) {
        rustcraft_modapi::client::show_title_lang(player, title, subtitle);
    }

    fn action_bar_lang(&mut self, player: PlayerId, text: &LangText) {
        rustcraft_modapi::client::action_bar_lang(player, text);
    }

    fn play_sound_for(&mut self, player: PlayerId, name: &str, volume: f32, pitch: f32) {
        rustcraft_modapi::client::play_sound_for(player, name, volume, pitch);
    }

    fn launch(&mut self, player: PlayerId, velocity: Vec3) {
        rustcraft_modapi::players::launch(player, velocity);
    }

    fn recharge_moves(&mut self, player: PlayerId) {
        rustcraft_modapi::players::recharge_moves(player);
    }

    fn add_effect(&mut self, player: PlayerId, kind: Effect, level: u8, ticks: u32) {
        rustcraft_modapi::players::add_effect(player, kind, level, ticks);
    }

    fn clear_effects(&mut self, player: PlayerId) {
        rustcraft_modapi::players::clear_effects(player);
    }

    fn set_cooldown(&mut self, player: PlayerId, item: ItemId, ticks: u32) {
        rustcraft_modapi::players::set_cooldown(player, item, ticks);
    }

    fn set_build_zones(&mut self, player: PlayerId, zones: Option<&[Region]>) {
        rustcraft_modapi::players::set_build_zones(player, zones);
    }

    fn portals(&self, player: PlayerId) -> Vec<PlacedPortal> {
        rustcraft_modapi::players::portals(player)
    }

    fn clear_portals(&mut self, player: PlayerId) -> bool {
        rustcraft_modapi::players::clear_portals(player)
    }

    fn teleport_facing(&mut self, player: PlayerId, to: Vec3, yaw: f32, pitch: f32) -> bool {
        rustcraft_modapi::players::teleport_facing(player, to, yaw, pitch)
    }

    fn set_slot(&mut self, player: PlayerId, slot: u8, item: ItemId, count: u32) -> bool {
        rustcraft_modapi::players::set_slot(player, slot, item, count)
    }

    fn select_slot(&mut self, player: PlayerId, slot: u8) {
        rustcraft_modapi::players::select_slot(player, slot);
    }

    fn count_item(&self, player: PlayerId, item: ItemId) -> u32 {
        rustcraft_modapi::players::count_item(player, item)
    }

    fn take_item(&mut self, player: PlayerId, item: ItemId, count: u32) -> u32 {
        rustcraft_modapi::players::take_item(player, item, count)
    }

    fn string_zipline(&mut self, a: BlockPos, b: BlockPos) -> bool {
        rustcraft_modapi::world::string_zipline(a, b)
    }

    fn look(&self, player: PlayerId) -> Option<Vec3> {
        rustcraft_modapi::players::look(player)
    }

    fn explode(&mut self, blast: &Blast) -> BlastResult {
        rustcraft_modapi::world::explode(blast)
    }

    fn prime_tnt(&mut self, pos: BlockPos, fuse: u32, blast: bool) -> Option<u32> {
        rustcraft_modapi::world::prime_tnt(pos, fuse, blast)
    }

    fn primed_tnt(&self, id: u32) -> Option<(Vec3, u32)> {
        rustcraft_modapi::world::primed_tnt(id)
    }

    fn fill(&mut self, area: Region, block: BlockId) -> u32 {
        rustcraft_modapi::world::fill(area, block)
    }

    fn copy(&mut self, src: Region, dest: BlockPos) -> u32 {
        rustcraft_modapi::world::copy(src, dest)
    }

    fn record_start(&mut self, player: PlayerId) -> bool {
        rustcraft_modapi::ghosts::record_start(player)
    }

    fn record_last(&mut self, player: PlayerId, ticks: u32) -> bool {
        rustcraft_modapi::ghosts::record_last(player, ticks)
    }

    fn record_stop(&mut self, player: PlayerId) -> Option<GhostId> {
        rustcraft_modapi::ghosts::record_stop(player)
    }

    fn play_ghost(
        &mut self,
        viewers: &[PlayerId],
        ghost: GhostId,
        start_tick: i32,
        color: u32,
    ) -> Option<PlaybackId> {
        rustcraft_modapi::ghosts::play(viewers, ghost, start_tick, PlayOptions { color })
    }

    fn play_ghost_at_speed(
        &mut self,
        viewers: &[PlayerId],
        ghost: GhostId,
        start_tick: i32,
        color: u32,
        speed: f32,
    ) -> Option<PlaybackId> {
        let options = PlayOptions { color };
        rustcraft_modapi::ghosts::play_at_speed(viewers, ghost, start_tick, options, speed)
    }

    fn play_replay(
        &mut self,
        viewers: &[PlayerId],
        ghost: GhostId,
        start_tick: i32,
        color: u32,
        speed: f32,
    ) -> Option<PlaybackId> {
        let options = PlayOptions { color };
        rustcraft_modapi::ghosts::play_replay(viewers, ghost, start_tick, options, speed)
    }

    fn ghost_ticks(&self, ghost: GhostId) -> Option<u32> {
        rustcraft_modapi::ghosts::info(ghost).map(|info| info.ticks)
    }

    fn stop_ghost(&mut self, playback: PlaybackId) {
        rustcraft_modapi::ghosts::stop(playback);
    }

    fn forget_ghost(&mut self, ghost: GhostId) {
        rustcraft_modapi::ghosts::forget(ghost);
    }

    fn ghost_time_near(&self, ghost: GhostId, at: Vec3) -> Option<u32> {
        rustcraft_modapi::ghosts::time_near(ghost, at)
    }

    fn save_ghost(
        &mut self,
        ghost: GhostId,
        course: &str,
        account: &str,
        time_ms: u64,
    ) -> Result<(), String> {
        rustcraft_modapi::network::save_ghost(ghost, course, account, time_ms)
    }

    fn load_ghost(&mut self, course: &str, account: Option<&str>) -> Result<u64, String> {
        rustcraft_modapi::network::load_ghost(course, account)
    }

    fn set_boss_bar(&mut self, player: PlayerId, bar: Option<&BossBar>) {
        rustcraft_modapi::client::set_boss_bar(player, bar);
    }

    fn spawn_mob(&mut self, kind: MobKind, at: Vec3) -> Option<MobId> {
        rustcraft_modapi::mobs::spawn(kind, at)
    }

    fn remove_mob(&mut self, mob: MobId) {
        rustcraft_modapi::mobs::remove(mob);
    }

    fn launch_fireball(
        &mut self,
        owner: PlayerId,
        at: Vec3,
        velocity: Vec3,
        life: u32,
    ) -> Option<MobId> {
        rustcraft_modapi::mobs::launch_fireball(owner, at, velocity, life)
    }

    fn fireball(&self, mob: MobId) -> Option<FireballFlight> {
        rustcraft_modapi::mobs::fireball(mob)
    }

    fn pin_mob(&mut self, mob: MobId, pinned: bool) -> bool {
        rustcraft_modapi::mobs::pin(mob, pinned)
    }

    fn mob_health(&self, mob: MobId) -> Option<MobHealth> {
        rustcraft_modapi::mobs::health(mob)
    }

    fn mob_position(&self, mob: MobId) -> Option<Vec3> {
        rustcraft_modapi::mobs::position(mob)
    }

    fn touched_by(&self, mob: MobId) -> Option<(PlayerId, u32)> {
        rustcraft_modapi::mobs::touched_by(mob)
    }

    fn summon_boss(&mut self, at: Vec3) -> Option<MobId> {
        rustcraft_modapi::mobs::summon_boss(at)
    }

    fn open_trade(&mut self, player: PlayerId, mob: MobId, offers: &[TradeOffer]) -> bool {
        rustcraft_modapi::players::open_trade(player, mob, offers)
    }

    fn set_shop(&mut self, player: PlayerId, shop: Option<&Shop>) {
        rustcraft_modapi::client::set_shop(player, shop);
    }

    fn enchant(
        &mut self,
        player: PlayerId,
        item: ItemId,
        enchantment: Enchantment,
        level: u8,
    ) -> u32 {
        rustcraft_modapi::players::enchant(player, item, enchantment, level)
    }

    fn place_map(&mut self, name: &str, at: BlockPos, turns: u8) -> Result<PlacementId, String> {
        rustcraft_modapi::maps::place(name, at, turns)
    }

    fn reset_map(&mut self, placement: PlacementId) -> Result<u32, String> {
        rustcraft_modapi::maps::reset(placement)
    }

    fn map_mark(&self, placement: PlacementId, name: &str) -> Option<BlockPos> {
        rustcraft_modapi::maps::mark(placement, name)
    }

    fn map_bounds(&self, placement: PlacementId) -> Option<Region> {
        rustcraft_modapi::maps::bounds(placement)
    }

    fn map_pending(&self, placement: PlacementId) -> Option<u32> {
        rustcraft_modapi::maps::pending(placement)
    }

    fn forget_map(&mut self, placement: PlacementId) {
        rustcraft_modapi::maps::forget(placement);
    }

    fn spawn_bot(&mut self, name: &str, at: Vec3) -> Option<PlayerId> {
        rustcraft_modapi::bots::spawn(name, at)
    }

    fn remove_bot(&mut self, bot: PlayerId) -> bool {
        rustcraft_modapi::bots::remove(bot)
    }

    fn order_bot(&mut self, bot: PlayerId, orders: &BotOrders) -> bool {
        rustcraft_modapi::bots::order(bot, *orders)
    }

    fn bot_status(&self, bot: PlayerId) -> Option<BotStatus> {
        rustcraft_modapi::bots::status(bot)
    }

    fn habitants(&self) -> bool {
        rustcraft_modapi::network::instance().is_some() && !rustcraft_modapi::network::bench()
    }

    fn habitants_policy(&self) -> HabitantPolicy {
        rustcraft_modapi::network::habitants_policy()
    }

    fn report_habitants(&mut self, ids: &[u32]) {
        rustcraft_modapi::network::report_habitants(ids);
    }

    fn unix_time_ms(&self) -> u64 {
        // the clock of WASI, the server's
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64)
    }

    fn spawn_habitant(
        &mut self,
        name: &str,
        at: Vec3,
        look: &HabitantLook,
        quiet: bool,
    ) -> Result<PlayerId, String> {
        rustcraft_modapi::bots::spawn_habitant(name, at, look, quiet)
    }

    fn say(&mut self, bot: PlayerId, text: &str) -> bool {
        rustcraft_modapi::bots::say(bot, text)
    }

    fn set_style(&mut self, bot: PlayerId, style: &BotStyle) -> bool {
        rustcraft_modapi::bots::set_style(bot, *style)
    }

    fn style_of_skill(&self, skill: f32) -> Option<BotStyle> {
        Some(rustcraft_modapi::bots::style_of_skill(skill))
    }
}
