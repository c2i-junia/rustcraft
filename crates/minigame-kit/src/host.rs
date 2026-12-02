//! What the kit asks of the server, behind a trait: [`ModHost`] calls the imports of the mod
//! API, and the tests put a fake in its place.

use rustcraft_modapi::client::WaitingRoom;
use rustcraft_modapi::network::{GameResult, Phase};
use rustcraft_modapi::{GameMode, ItemId, PlayerId, Vec3};

/// The server, as the kit and the games see it: the imports of `rustcraft_modapi` they use.
/// [`ModHost`] is the real one; a test implements it to watch what a round does.
pub trait Host {
    /// The players connected, in the order of their ids.
    fn connected(&self) -> Vec<PlayerId>;
    /// The name of `player`, if it is connected.
    fn name(&self, player: PlayerId) -> Option<String>;
    /// The account of `player` on the hub, if it has one.
    fn account(&self, player: PlayerId) -> Option<String>;
    /// The position of `player` (the centre of its body), if it is connected.
    fn position(&self, player: PlayerId) -> Option<Vec3>;
    /// Moves `player` so that its feet are at `to`.
    fn teleport(&mut self, player: PlayerId, to: Vec3) -> bool;
    /// Sets the health of `player`, at most 20.
    fn set_health(&mut self, player: PlayerId, health: u32);
    /// Sets the food of `player`, at most 20.
    fn set_hunger(&mut self, player: PlayerId, food: u32);
    /// Empties the inventory of `player`, its armour included.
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
    /// Puts `item`, a piece of armour, on `player` (`players::equip`); false when it could not,
    /// and by default.
    fn equip(&mut self, player: PlayerId, item: ItemId) -> bool {
        let _ = (player, item);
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
    /// Tells the hub the phase of this instance, with its players now.
    fn set_phase(&mut self, phase: Phase) -> Result<(), String>;
    /// Sends the results of the round to the hub, once per start of the server.
    fn report(&mut self, results: &[GameResult]) -> Result<(), String>;
    /// Asks the hub for a lobby for `player`, which it is then sent to.
    fn to_lobby(&mut self, player: PlayerId) -> Result<(), String>;
    /// Writes `message` to the server's log, as information.
    fn log(&mut self, message: &str);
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

    fn position(&self, player: PlayerId) -> Option<Vec3> {
        rustcraft_modapi::players::position(player)
    }

    fn teleport(&mut self, player: PlayerId, to: Vec3) -> bool {
        rustcraft_modapi::players::teleport(player, to)
    }

    fn set_health(&mut self, player: PlayerId, health: u32) {
        rustcraft_modapi::players::set_health(player, health);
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

    fn set_phase(&mut self, phase: Phase) -> Result<(), String> {
        rustcraft_modapi::network::set_phase(phase)
    }

    fn report(&mut self, results: &[GameResult]) -> Result<(), String> {
        rustcraft_modapi::network::report(results)
    }

    fn to_lobby(&mut self, player: PlayerId) -> Result<(), String> {
        rustcraft_modapi::network::to_lobby(player)
    }

    fn log(&mut self, message: &str) {
        rustcraft_modapi::log::info(message);
    }
}
