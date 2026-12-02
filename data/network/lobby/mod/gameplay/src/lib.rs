//! The lobby's gameplay, as the pack's `gameplay.wasm`. Every arrival is put in adventure at the
//! spawn of the island (`common::SPAWN`), healed, fed and emptied; the world's rules are those of
//! a peaceful place. A player who walks into the zone of a portal, or types `/play <game>`, is
//! queued for that game (`network::queue`), once at a time: the hub's answer (`queue_result`)
//! tells it how it went, and a placed player is sent by the host. A player who falls off the
//! island comes back to the spawn. The side panel shows each player its shards and wins
//! (`network::profile`) and the games with their players (`network::games`).
//!
//! The titles and the lines of the action bar are keys of `data/lang/*.ron` (`lobby.*`), which the
//! clients translate; the chat lines and the side panel are in English, as the server's other
//! messages.

use std::collections::BTreeMap;

use common::{Portal, PORTALS};
use rustcraft_modapi::network::{self, QueueOutcome};
use rustcraft_modapi::prelude::*;

/// The ticks between two asks of the catalogue, for the players of each game (10 s).
const GAMES_TICKS: u64 = 200;
/// The ticks after which the name of the portal a player is near is shown again (the action bar
/// fades after 3 s).
const HINT_TICKS: u64 = 50;
/// The title of the side panel.
const SIDEBAR_TITLE: &str = "Official server";
/// The usage of `/play`.
const PLAY_USAGE: &str = "/play <floor|course|arena|replica|wall|firebrand|front>";

/// What the lobby knows of a player.
#[derive(Default, Serialize, Deserialize)]
struct Visitor {
    /// The game a place was asked for, until the hub's last answer.
    queued: Option<String>,
    /// Whether the hub said an instance starts for it.
    starting: bool,
    /// The game of the portal whose zone its feet were in at the last tick.
    inside: Option<String>,
    /// The game of the portal it is near, and the tick its name was last shown at.
    hint: Option<(String, u64)>,
    /// Its coins, wins and rounds, once the hub told them; `Err` when it could not.
    profile: Option<Result<Profile, ()>>,
    /// The side panel it was last given.
    shown: Vec<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Profile {
    coins: u64,
    wins: u32,
    played: u32,
}

/// The lobby's state, kept across a reload of the mod.
#[derive(Default, Serialize, Deserialize)]
pub struct Lobby {
    visitors: BTreeMap<PlayerId, Visitor>,
    /// The players of each game now, by its id, from the last catalogue.
    players: BTreeMap<String, u32>,
}

/// The spawn as the API takes it.
fn spawn() -> Vec3 {
    let [x, y, z] = common::SPAWN;
    Vec3 { x, y, z }
}

/// The feet of a player whose body's centre is at `at`.
fn feet(at: Vec3) -> [f32; 3] {
    // the engine's position of a player is the middle of its 1.8 blocks
    [at.x, at.y - 0.9, at.z]
}

impl Lobby {
    /// Asks the hub a place in `game` for `player`; the error is said to it.
    fn queue(&mut self, player: PlayerId, portal: &Portal) -> Result<(), String> {
        let visitor = self.visitors.entry(player).or_default();
        if visitor.queued.is_some() {
            client::action_bar(player, "lobby.queue.waiting");
            return Err("You are already looking for a game: wait for the answer".into());
        }
        network::queue(player, portal.game)
            .map_err(|why| format!("No game of {} could be asked for: {why}", portal.name))?;
        visitor.queued = Some(portal.game.to_string());
        visitor.starting = false;
        client::action_bar(player, &format!("lobby.queue.{}", portal.game));
        Ok(())
    }

    /// The lines of the side panel of `visitor`.
    fn sidebar(&self, visitor: &Visitor) -> Vec<String> {
        let mut lines = match visitor.profile {
            None => vec!["Shards: ...".to_string(), "Wins: ...".to_string()],
            Some(Err(())) => vec!["Profile unavailable".to_string()],
            Some(Ok(profile)) => vec![
                format!("Shards: {}", profile.coins),
                format!("Wins: {}", profile.wins),
                format!("Rounds: {}", profile.played),
            ],
        };
        lines.push(String::new());
        lines.push("Games (/play <game>):".to_string());
        for portal in PORTALS {
            let playing = self.players.get(portal.game).copied().unwrap_or(0);
            lines.push(format!(
                "{:<10}{:<16}{playing:>3}",
                portal.game, portal.name
            ));
        }
        if let Some(game) = &visitor.queued {
            let name = common::portal(game).map_or(game.as_str(), |portal| portal.name);
            lines.push(String::new());
            lines.push(if visitor.starting {
                format!("Starting {name}...")
            } else {
                format!("Looking for {name}...")
            });
        }
        lines
    }

    /// Sends `player` its side panel, if it changed.
    fn refresh(&mut self, player: PlayerId) {
        let Some(visitor) = self.visitors.get(&player) else {
            return;
        };
        let lines = self.sidebar(visitor);
        if lines != visitor.shown {
            client::set_sidebar(player, SIDEBAR_TITLE, &lines);
            if let Some(visitor) = self.visitors.get_mut(&player) {
                visitor.shown = lines;
            }
        }
    }

    /// What happens to `player`, at `feet`, this tick: a fall, a portal entered or neared.
    fn watch(&mut self, player: PlayerId, feet: [f32; 3], now: u64) {
        if common::fallen(feet) {
            players::teleport(player, spawn());
            client::action_bar(player, "lobby.fell");
            if let Some(visitor) = self.visitors.get_mut(&player) {
                visitor.inside = None;
            }
            return;
        }
        let portal = common::portal_at(feet);
        let visitor = self.visitors.entry(player).or_default();
        let entered = match portal {
            Some(portal) if visitor.inside.as_deref() != Some(portal.game) => Some(portal),
            _ => None,
        };
        visitor.inside = portal.map(|portal| portal.game.to_string());
        if let Some(portal) = entered {
            if let Err(why) = self.queue(player, portal) {
                players::tell(player, &why);
            }
            self.refresh(player);
            return;
        }
        let visitor = self.visitors.entry(player).or_default();
        match common::portal_near(feet) {
            Some(near) if visitor.queued.is_none() => {
                let stale = match &visitor.hint {
                    Some((game, at)) => game != near.game || now >= at + HINT_TICKS,
                    None => true,
                };
                if stale {
                    visitor.hint = Some((near.game.to_string(), now));
                    client::action_bar(player, &format!("lobby.portal.{}", near.game));
                }
            }
            _ => visitor.hint = None,
        }
    }
}

impl Gameplay for Lobby {
    fn init(reg: &mut Registry) -> Self {
        reg.on_players();
        reg.on_network();
        reg.every(1);
        reg.command_for_all("play", PLAY_USAGE);
        // a peaceful place: no fight, no hunger, no mob, no fall, nothing dropped, a fixed sky
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("fall_damage", false),
            ("item_drops", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        let _ = network::games();
        Self::default()
    }

    fn player_joined(&mut self, player: PlayerId) {
        players::clear_inventory(player);
        players::set_game_mode(player, GameMode::Adventure);
        players::set_spawn(player, Some(spawn()));
        players::teleport(player, spawn());
        players::set_health(player, 20);
        players::set_hunger(player, 20);
        client::show_title(player, "lobby.welcome", "lobby.welcome_hint");
        let profile = match network::profile(player) {
            Ok(()) => None,
            // off the network, or a player with no account: nothing will come
            Err(_) => Some(Err(())),
        };
        self.visitors.insert(
            player,
            Visitor {
                profile,
                ..Visitor::default()
            },
        );
        self.refresh(player);
    }

    fn player_left(&mut self, player: PlayerId) {
        self.visitors.remove(&player);
    }

    fn player_respawned(&mut self, player: PlayerId) {
        players::set_game_mode(player, GameMode::Adventure);
        players::teleport(player, spawn());
    }

    fn tick(&mut self, now: u64) {
        if now.is_multiple_of(GAMES_TICKS) {
            let _ = network::games();
        }
        for player in players::all() {
            // one there before a reload that lost the state is known from now on
            self.visitors.entry(player).or_default();
            if let Some(at) = players::position(player) {
                self.watch(player, feet(at), now);
            }
            self.refresh(player);
        }
    }

    fn command(
        &mut self,
        _name: &str,
        args: &[String],
        player: PlayerId,
    ) -> Result<String, String> {
        let Some(game) = args.first() else {
            return Err(format!("Usage: {PLAY_USAGE}"));
        };
        let Some(portal) = common::portal(game) else {
            return Err(format!("There is no game {game}. Usage: {PLAY_USAGE}"));
        };
        self.queue(player, portal)?;
        self.refresh(player);
        Ok(format!("Looking for a game of {}...", portal.name))
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        let Some(visitor) = self.visitors.get_mut(&player) else {
            return;
        };
        let name = visitor
            .queued
            .as_deref()
            .and_then(common::portal)
            .map_or("the game", |portal| portal.name);
        match outcome {
            QueueOutcome::Sent => {
                visitor.queued = None;
                client::action_bar(player, "lobby.queue.sent");
                players::tell(player, &format!("Off to {name}!"));
            }
            QueueOutcome::Starting => {
                visitor.starting = true;
                client::action_bar(player, "lobby.queue.starting");
                players::tell(
                    player,
                    &format!("A game of {name} is starting, please wait..."),
                );
            }
            QueueOutcome::Full => {
                visitor.queued = None;
                client::action_bar(player, "lobby.queue.full");
                players::tell(
                    player,
                    &format!("Every game of {name} is full: try again in a moment"),
                );
            }
            QueueOutcome::Failed(why) => {
                visitor.queued = None;
                client::action_bar(player, "lobby.queue.failed");
                players::tell(player, &format!("No game of {name} could be joined: {why}"));
            }
        }
        if visitor.queued.is_none() {
            visitor.starting = false;
        }
        self.refresh(player);
    }

    fn profile_result(
        &mut self,
        player: PlayerId,
        profile: Result<network::NetworkProfile, String>,
    ) {
        if let Some(visitor) = self.visitors.get_mut(&player) {
            visitor.profile = Some(
                profile
                    .map(|profile| Profile {
                        coins: profile.coins,
                        wins: profile.wins,
                        played: profile.played,
                    })
                    .map_err(|_| ()),
            );
            self.refresh(player);
        }
    }

    fn games_result(&mut self, games: Result<Vec<network::GameInfo>, String>) {
        if let Ok(games) = games {
            self.players = games
                .into_iter()
                .map(|game| (game.id, game.players))
                .collect();
        }
    }

    fn save(&self) -> Vec<u8> {
        state::to_bytes(self)
    }

    fn load(&mut self, bytes: &[u8]) {
        if let Some(saved) = state::from_bytes::<Lobby>(bytes) {
            *self = saved;
            // the panels are sent again: a reload may have changed them
            for visitor in self.visitors.values_mut() {
                visitor.shown.clear();
            }
        }
    }
}

rustcraft_modapi::gameplay!(Lobby);
