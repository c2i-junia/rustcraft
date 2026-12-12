//! The kit of the official network's mini-games: the round of a game, from the waiting room to
//! the way back to the lobby. A game implements [`Game`] (its start, its ticks, its deaths, when
//! it is over and its standings); the kit, [`MiniGame`], does the rest:
//!
//! - **Waiting**: the players gather at the waiting spawn; once `min_players` are there a
//!   countdown runs, stopped if one leaves and they are no longer enough, shortened once the
//!   round is full; once every participant said it is ready (`/start`), it is of 3 s, even
//!   with fewer than `min_players`. The hub is told the phase each time the players change.
//! - **Intro**: the teams are made, and the intro card shows (the game's name, its goal, its
//!   rules, then 3, 2, 1), the players held at the waiting spawn.
//! - **Playing**: the game plays. A player who comes now, or is out ([`Ctx::eliminate`]),
//!   watches as a spectator. The round ends when [`Game::is_over`] says so, or when no
//!   participant is left. A bar at the top of the screen shows the time and the scores
//!   ([`Game::hud`]).
//! - **Ending**: the standings ([`Game::results`]) go to the hub once (`network::report`), the
//!   results show, with Play again (`/again`) and Back to lobby (`/lobby`). Then those who chose
//!   to play again wait for the next round in the same instance ([`Game::reset`] puts the map
//!   back), and the others are sent back to the lobby (`network::to_lobby`).
//!
//! The players of the waiting room choose the rules (`/option`, [`options`]): Match, a single
//! round or the best of 3 or 5, which the kit plays as a series of rounds (the next one begins
//! after short results, with no vote; none for a game of single rounds, [`Game::has_series`]),
//! and the game's own options ([`Game::options`]), which it reads with [`Ctx::option`] and which
//! may change its settings, as the players a round takes ([`Game::settings_with`]).
//!
//! The side panel of each player shows the phase; while waiting, each participant also gets its
//! waiting room ([`Host::set_waiting_room`]), which the client shows in its place. The server is
//! reached through [`Host`], whose [`ModHost`] calls the mod API, so that a round is tested
//! natively with a fake. How to write a game: `docs/MINIGAMES.md`.
//!
//! ```ignore
//! use rustcraft_minigame_kit::{Ctx, Game, MiniGame, Settings, Standing};
//! use rustcraft_modapi::prelude::*;
//!
//! #[derive(Serialize, Deserialize)]
//! struct Floor;
//!
//! impl Game for Floor {
//!     fn setup(_: &mut Registry) -> Self { Floor }
//!     fn settings(&self) -> Settings { Settings::new("Collapse", 2, 6, SPAWN) }
//!     fn on_start(&mut self, ctx: &mut Ctx) { /* teleport, give a shovel */ }
//!     fn is_over(&self, ctx: &Ctx) -> bool { ctx.alive().len() <= 1 }
//!     fn results(&self, ctx: &Ctx) -> Vec<Standing> { ctx.survival_standings() }
//! }
//! rustcraft_modapi::gameplay!(MiniGame<Floor>);
//! ```

pub mod boss;
pub mod bot_ai;
mod game;
pub mod ghost;
mod host;
pub mod hud;
mod kit;
pub mod options;
pub mod parties;
pub mod race;
pub mod sidebar;

#[cfg(test)]
mod tests;

pub use boss::{Arena, BarColour, BossFight, BossState};
pub use game::{
    rule, Ctx, Game, Member, Phase, ResultLine, Role, Roster, Settings, Standing, COLOURS,
    RETURN_COMPASS_COOLDOWN_TICKS, RETURN_COMPASS_SLOT, TICKS_PER_SECOND,
};
pub use host::{Host, ModHost};
pub use kit::bots::{bots_option, BOTS, BOT_NAMES};
pub use kit::habitants::{Habitant, Habitants, HUMAN_MEDIAN_SKILL, HUMAN_P90_SKILL};
pub use kit::{
    KitState, MiniGame, GO_TICKS, LOBBY_RETRY_TICKS, READY_COUNTDOWN_SECS, REPLAYED, SEATS,
    SERIES_RESULTS_SECS,
};
pub use options::{GameOption, Series};

/// The loadouts of accessories the games of the network lend (`Settings::loadout`), by the names
/// of their items in the content: `Some(loadouts::RUNNER.map(item).to_vec())`.
pub mod loadouts {
    /// The knee pads and the slide greaves: the roll, the slide and its long jump. The Cage,
    /// Bed Wars, The Wall, Collapse and the orb's game.
    pub const RUNNER: [&str; 2] = ["knee_pads", "slide_greaves"];
    /// The four accessories of the body: the roll, the slide, the mantle and the wall-kick.
    /// The courses of the École and of The Skyway.
    pub const BODY: [&str; 4] = ["knee_pads", "slide_greaves", "grip_gloves", "crampon_soles"];
}

use rustcraft_modapi::network::{
    Credit, GameInfo, LoadedGhost, NetworkProfile, QueueOutcome, SavedGhost,
};
use rustcraft_modapi::{BlockEvent, Gameplay, ItemUseEvent, PlayerId, Registry};

/// The round as the server's mod: `rustcraft_modapi::gameplay!(MiniGame<MyGame>)`.
impl<G: Game> Gameplay for MiniGame<G> {
    fn init(reg: &mut Registry) -> Self {
        reg.on_players();
        reg.on_network();
        // the people's lines, which the habitants may answer
        reg.on_chat();
        reg.every(1);
        reg.command_for_all("lobby", "/lobby");
        reg.command_for_all("start", "/start");
        reg.command_for_all("again", "/again");
        reg.command_for_all(REPLAYED, "/replayed");
        reg.command_for_all("option", "/option <name> [choice]");
        // the option Bots, a shorthand for the operators and the server's tests (`kit::SEATS`)
        reg.command(SEATS, "/seats <off|min|max>");
        let kit = MiniGame::new(G::setup(reg));
        if let Some(compass) = kit.settings().return_compass {
            reg.on_use_item(compass);
        }
        kit
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        MiniGame::use_item(self, &mut ModHost, event);
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        MiniGame::command(self, &mut ModHost, name, args, player)
    }

    fn chat(&mut self, player: PlayerId, message: &str) {
        MiniGame::chat(self, &mut ModHost, player, message);
    }

    fn tick(&mut self, now: u64) {
        MiniGame::tick(self, &mut ModHost, now);
    }

    fn player_joined(&mut self, player: PlayerId) {
        MiniGame::player_joined(self, &mut ModHost, player);
    }

    fn player_left(&mut self, player: PlayerId) {
        MiniGame::player_left(self, &mut ModHost, player);
    }

    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        MiniGame::player_died(self, &mut ModHost, player, killer);
    }

    fn player_respawned(&mut self, player: PlayerId) {
        MiniGame::player_respawned(self, &mut ModHost, player);
    }

    fn block_broken(&mut self, event: BlockEvent) {
        MiniGame::block_broken(self, &mut ModHost, event);
    }

    fn block_placed(&mut self, event: BlockEvent) {
        MiniGame::block_placed(self, &mut ModHost, event);
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        MiniGame::queue_result(self, &mut ModHost, player, &outcome);
    }

    fn profile_result(&mut self, _: PlayerId, _: Result<NetworkProfile, String>) {}

    fn games_result(&mut self, _: Result<Vec<GameInfo>, String>) {}

    fn report_result(&mut self, credited: Result<Vec<Credit>, String>) {
        MiniGame::report_result(self, &mut ModHost, credited);
    }

    fn ghost_saved(&mut self, course: &str, account: &str, saved: Result<SavedGhost, String>) {
        MiniGame::ghost_saved(self, &mut ModHost, course, account, saved);
    }

    fn ghost_loaded(&mut self, request: u64, ghost: Result<Option<LoadedGhost>, String>) {
        MiniGame::ghost_loaded(self, &mut ModHost, request, ghost);
    }

    fn save(&self) -> Vec<u8> {
        MiniGame::save(self)
    }

    fn load(&mut self, state: &[u8]) {
        MiniGame::load(self, state);
    }
}
