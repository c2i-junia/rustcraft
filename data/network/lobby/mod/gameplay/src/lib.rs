//! The lobby's gameplay, as the pack's `gameplay.wasm`: Le Brasier, the hub of the official
//! network. Every arrival is put in adventure on the gold block of the Grand Foyer
//! (`common::SPAWN`), facing the forge, healed, fed and emptied; the world's rules are those of a
//! peaceful place, at the blue hour for good (`common::BLUE_HOUR`).
//!
//! A player who walks into the frame of an islet's portal, or types `/play <game>`, is queued
//! for that game (`network::queue`), once at a time: the hub's answer (`queue_result`) tells it
//! how it went, and a placed player is sent by the host. The host of each islet, a villager,
//! shows the card of its mode on a right click (`use_mob`); the host of Game Night, by the
//! forge, starts one for the group of whoever talks to it (`network::start_night`); the Artisan
//! of the Workshop opens its screen, its cosmetics to try and buy (`network::open_screen`), and
//! the Archivist of the Hall of Records the Carnet des rivalités of the profile; the statues of
//! the Hall stand on its plinths (`network::set_hall`). A right click goes to the host of its
//! kind nearest the player, as two may share a kind. The whim of the week (`network::whim`) is
//! told to every arrival, by the board of the Foyer, and on the cards of the modes it plays in;
//! so is the featured mode of the week of the season running (`network::season`), whose rounds
//! give double experience, on its own card.
//! The jump pad of an islet launches whoever steps on it to the next islet. The twelve embers of La Voie du
//! Vertige, the parkour round the cliffs of the Foyer, are kept per account while the lobby
//! runs. The forge's flame grows with the rounds of the week, all games together, from the
//! catalogue (`network::games`); `/forge <stage>` shows a stage, for an operator. A player who
//! falls into the clouds comes back to the spawn. The side panel shows each player its shards,
//! wins and embers, and the games with their players.
//!
//! The titles, the cards and the lines of the action bar are keys of `data/lang/*.ron`
//! (`lobby.*`), which the clients translate; the chat lines and the side panel are in English,
//! as the server's other messages.

use std::collections::BTreeMap;

use common::{Cell, Islet, Place, EMBERS, ISLETS};
use rustcraft_modapi::client::{lang, IntroRule, RoundIntro};
use rustcraft_modapi::network::{self, QueueOutcome};
use rustcraft_modapi::prelude::*;

/// The ticks between two asks of the catalogue, for the players of each game and the rounds of
/// the week (10 s).
const GAMES_TICKS: u64 = 200;
/// The ticks after which the name of the place a player is near is shown again (the action bar
/// fades after 3 s).
const HINT_TICKS: u64 = 50;
/// The line of the board of the Foyer while a whim of the week plays: its name, then the daily
/// challenges still to come.
const BOARD_WHIM: &str = "lobby.place.board_whim";
/// The lines of the board while a season runs: its featured mode, and the whim when one plays.
const BOARD_SEASON: &str = "lobby.place.board_season";
const BOARD_FEATURED: &str = "lobby.place.board_featured";
/// The ticks between two checks of the hosts, and of the flame where it could not be laid.
const CARE_TICKS: u64 = 40;
/// The ticks a card of a mode stays, and how far from its host a player may walk before it goes.
const CARD_TICKS: u64 = 240;
const CARD_REACH: f32 = 7.0;
/// The ticks before a jump pad launches the same player again.
const PAD_TICKS: u64 = 15;
/// How far from where a host stands it may be and still be counted there.
const HOST_REACH: f32 = 6.0;
/// The title of the side panel.
const SIDEBAR_TITLE: &str = "Official server";
/// The usage of `/play`, and of `/forge`.
const PLAY_USAGE: &str =
    "/play <floor|course|arena|replica|wall|firebrand|front|pass|rail|trapline|descent|hearths>";
const FORGE_USAGE: &str = "/forge <0-4|auto>";

/// What the card of a mode shows besides its name and its goal (`<game>.intro.goal`): the rule
/// that says most of it, with its icon, from the mode's own intro.
fn card_rule(game: &str) -> (&'static str, &'static str) {
    match game {
        "replica" => ("orange_wool", "replica.intro.copy"),
        "floor" => ("snow", "floor.intro.crumble"),
        "course" => ("light_blue_wool", "course.intro.checkpoints"),
        "wall" => ("feather", "wall.intro.holes"),
        "firebrand" => ("bow", "firebrand.intro.pad"),
        "front" => ("snowball", "front.intro.paint"),
        "pass" => ("orange_wool", "pass.intro.goal_hole"),
        "rail" => ("rail", "rail.intro.fork"),
        "trapline" => ("stone_button", "trapline.intro.button"),
        "descent" => ("campfire", "descent.intro.revive"),
        "hearths" => ("coal", "hearths.intro.hearth"),
        _ => ("iron_sword", "arena.intro.knock"),
    }
}

/// The rule of the whim of the week on the card of a mode it plays in, with its icon: the line
/// the intro of its rounds adds (`rustcraft_minigame_kit::whim`). None for a whim unknown.
fn whim_rule(id: &str) -> Option<IntroRule> {
    let icon = match id {
        "night" => "black_wool",
        "swift" => "feather",
        "leap" => "leather_boots",
        _ => return None,
    };
    Some(IntroRule {
        icon: icon.to_string(),
        text: format!("whim.{id}.rule"),
    })
}

/// The whim of the week, when the hub named one.
fn whim() -> Option<network::WeekWhim> {
    network::whim()
}

/// The featured mode of the week on a card: its rounds give double experience.
fn featured_rule() -> IntroRule {
    IntroRule {
        icon: "gold_ingot".to_string(),
        text: "lobby.card.featured".to_string(),
    }
}

/// The line of the board of the Foyer: the featured mode of the season running, the whim of the
/// week, or both; none when neither is.
fn board_line(
    whim: Option<&network::WeekWhim>,
    season: Option<&network::SeasonWeek>,
) -> Option<rustcraft_modapi::LangText> {
    let whim_name = |whim: &network::WeekWhim| format!("whim.{}.name", whim.id);
    let game_name = |season: &network::SeasonWeek| format!("{}.name", season.featured);
    Some(match (season, whim) {
        (Some(season), Some(whim)) => lang(BOARD_FEATURED, &[&game_name(season), &whim_name(whim)]),
        (Some(season), None) => lang(BOARD_SEASON, &[&game_name(season)]),
        (None, Some(whim)) => lang(BOARD_WHIM, &[&whim_name(whim)]),
        (None, None) => return None,
    })
}

/// What the lobby knows of a player.
#[derive(Default, Serialize, Deserialize)]
struct Visitor {
    /// The game a place was asked for, until the hub's last answer.
    queued: Option<String>,
    /// Whether the hub said an instance starts for it.
    starting: bool,
    /// The game of the portal whose zone its feet were in at the last tick.
    inside: Option<String>,
    /// The key of the place it is near, and the tick its line was last shown at.
    hint: Option<(String, u64)>,
    /// The game whose card it is shown, and the tick it was shown at.
    card: Option<(String, u64)>,
    /// The tick from which a jump pad launches it again.
    pad_ready: u64,
    /// Its coins, wins and rounds, once the hub told them; `Err` when it could not.
    profile: Option<Result<Profile, ()>>,
    /// Its best of each game, once the hub told it: a score or a time in milliseconds.
    bests: BTreeMap<String, Best>,
    /// The side panel it was last given.
    shown: Vec<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Profile {
    coins: u64,
    wins: u32,
    played: u32,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Best {
    Score(i64),
    TimeMs(u64),
}

/// The lobby's state, kept across a reload of the mod.
#[derive(Default, Serialize, Deserialize)]
pub struct Lobby {
    visitors: BTreeMap<PlayerId, Visitor>,
    /// The players of each game now, by its id, from the last catalogue.
    players: BTreeMap<String, u32>,
    /// The rounds of the week, all games together, from the last catalogue.
    rounds_week: Option<u32>,
    /// The stage of the flame `/forge` holds, over that of the rounds.
    forced: Option<usize>,
    /// The stage of the flame laid in the world, once it is.
    laid: Option<usize>,
    /// The embers found by each account (or `#<player>` for a player with none), a bit each.
    embers: BTreeMap<String, u16>,
    /// Whether the time of day was set, at the first tick.
    #[serde(skip)]
    timed: bool,
}

/// A position as the API takes it.
fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// The feet of a player whose body's centre is at `at`.
fn feet(at: Vec3) -> [f32; 3] {
    // the engine's position of a player is the middle of its 1.8 blocks
    [at.x, at.y - 0.9, at.z]
}

/// Sends `player` to the spawn, facing the forge.
fn to_spawn(player: PlayerId) {
    players::teleport_facing(player, vec3(common::SPAWN), common::SPAWN_YAW, 0.0);
}

/// The key the embers of `player` are kept under.
fn ember_key(player: PlayerId) -> String {
    players::account(player).unwrap_or_else(|| format!("#{player}"))
}

/// A best as the card's chat line shows it.
fn show_best(best: Best) -> String {
    match best {
        Best::Score(score) => score.to_string(),
        Best::TimeMs(ms) => format!("{}:{:02}.{}", ms / 60_000, ms / 1000 % 60, ms / 100 % 10),
    }
}

/// What a host does when it is talked to.
#[derive(Clone, Copy)]
enum Host {
    /// Shows the card of the mode of its islet.
    Islet(&'static Islet),
    /// Starts a Game Night.
    Night,
    /// Opens the Workshop.
    Workshop,
    /// Opens the Carnet des rivalités of the Hall of Records.
    Hall,
}

/// Every host: its kind of mob, what it does, and where its feet stand.
fn hosts() -> Vec<(MobKind, Host, [f32; 3])> {
    let mut hosts: Vec<_> = ISLETS
        .iter()
        .filter_map(|islet| Some((mob(islet.host?), Host::Islet(islet), islet.host_feet()?)))
        .collect();
    hosts.push((
        mob(common::NIGHT_HOST_KIND),
        Host::Night,
        common::NIGHT_HOST,
    ));
    hosts.push((
        mob(common::WORKSHOP_HOST_KIND),
        Host::Workshop,
        common::WORKSHOP_HOST,
    ));
    hosts.push((mob(common::HALL_HOST_KIND), Host::Hall, common::HALL_HOST));
    hosts
}

/// The host of `kind` nearest `at`.
fn host_near(kind: MobKind, at: [f32; 3]) -> Option<Host> {
    let distance = |[x, _, z]: [f32; 3]| (x - at[0]).powi(2) + (z - at[2]).powi(2);
    hosts()
        .into_iter()
        .filter(|(host_kind, _, _)| *host_kind == kind)
        .min_by(|(_, _, a), (_, _, b)| distance(*a).total_cmp(&distance(*b)))
        .map(|(_, host, _)| host)
}

impl Lobby {
    /// Asks the hub a place in `game` for `player`; the error is said to it.
    fn queue(&mut self, player: PlayerId, islet: &Islet) -> Result<(), String> {
        let visitor = self.visitors.entry(player).or_default();
        if visitor.queued.is_some() {
            client::action_bar(player, "lobby.queue.waiting");
            return Err("You are already looking for a game: wait for the answer".into());
        }
        network::queue(player, islet.game)
            .map_err(|why| format!("No game of {} could be asked for: {why}", islet.name))?;
        visitor.queued = Some(islet.game.to_string());
        visitor.starting = false;
        client::action_bar(player, &format!("lobby.queue.{}", islet.game));
        Ok(())
    }

    /// The embers `player` found, a bit each.
    fn found(&self, player: PlayerId) -> u16 {
        self.embers.get(&ember_key(player)).copied().unwrap_or(0)
    }

    /// The lines of the side panel of `player`.
    fn sidebar(&self, player: PlayerId, visitor: &Visitor) -> Vec<String> {
        let mut lines = match visitor.profile {
            None => vec!["Shards: ...".to_string(), "Wins: ...".to_string()],
            Some(Err(())) => vec!["Profile unavailable".to_string()],
            Some(Ok(profile)) => vec![
                format!("Shards: {}", profile.coins),
                format!("Wins: {}", profile.wins),
                format!("Rounds: {}", profile.played),
            ],
        };
        let found = self.found(player).count_ones();
        lines.push(format!("Embers: {{ember}}{found}/{EMBERS}{{/}}"));
        lines.push(String::new());
        lines.push("Games (/play <game>):".to_string());
        for islet in ISLETS.iter().filter(|islet| islet.open) {
            let playing = self.players.get(islet.game).copied().unwrap_or(0);
            lines.push(format!("{:<10}{:<16}{playing:>3}", islet.game, islet.name));
        }
        if let Some(game) = &visitor.queued {
            let name = common::portal(game).map_or(game.as_str(), |islet| islet.name);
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
        let lines = self.sidebar(player, visitor);
        if lines != visitor.shown {
            client::set_sidebar(player, SIDEBAR_TITLE, &lines);
            if let Some(visitor) = self.visitors.get_mut(&player) {
                visitor.shown = lines;
            }
        }
    }

    /// What happens to `player`, at `feet`, this tick: a fall, a portal entered, a jump pad, an
    /// ember, a place neared, a card walked away from.
    fn watch(&mut self, player: PlayerId, feet: [f32; 3], now: u64) {
        if common::fallen(feet) {
            to_spawn(player);
            client::action_bar(player, "lobby.fell");
            if let Some(visitor) = self.visitors.get_mut(&player) {
                visitor.inside = None;
            }
            return;
        }
        let portal = common::portal_at(feet);
        let visitor = self.visitors.entry(player).or_default();
        let entered = match portal {
            Some(islet) if visitor.inside.as_deref() != Some(islet.game) => Some(islet),
            _ => None,
        };
        visitor.inside = portal.map(|islet| islet.game.to_string());
        if let Some(islet) = entered {
            if let Err(why) = self.queue(player, islet) {
                players::tell(player, &why);
            }
            self.refresh(player);
            return;
        }
        if let Some(islet) = common::pad_at(feet) {
            if now >= visitor.pad_ready {
                visitor.pad_ready = now + PAD_TICKS;
                players::launch(player, vec3(common::pad_launch(islet)));
                client::play_sound("ui/enchant", vec3(feet), 0.6);
            }
        }
        if let Some(number) = common::ember_at(feet) {
            self.take_ember(player, number, feet);
        }
        self.hint(player, feet, now);
        let visitor = self.visitors.entry(player).or_default();
        if let Some((game, at)) = &visitor.card {
            let host = hosts()
                .into_iter()
                .find(|(_, host, _)| matches!(host, Host::Islet(islet) if islet.game == game))
                .map(|(_, _, feet)| feet);
            let far = host.is_none_or(|[x, _, z]| {
                (feet[0] - x).powi(2) + (feet[2] - z).powi(2) > CARD_REACH * CARD_REACH
            });
            if far || now >= at + CARD_TICKS {
                visitor.card = None;
                client::set_round_intro(player, None);
            }
        }
    }

    /// Shows `player` the line of the islet or the place its feet are near, again after
    /// `HINT_TICKS`.
    fn hint(&mut self, player: PlayerId, feet: [f32; 3], now: u64) {
        let visitor = self.visitors.entry(player).or_default();
        let board = board_line(whim().as_ref(), network::season().as_ref());
        let key = match (common::islet_near(feet), common::place_near(feet)) {
            (Some(islet), _) if islet.open => format!("lobby.portal.{}", islet.game),
            (Some(islet), _) => format!("lobby.soon.{}", islet.game),
            // the board of the Foyer announces the featured mode and the whim of the week (its
            // key marks the board's line, whichever of them it shows)
            (None, Some(Place::Board)) if board.is_some() => BOARD_WHIM.to_string(),
            (None, Some(place)) => place.key().to_string(),
            (None, None) => {
                visitor.hint = None;
                return;
            }
        };
        if visitor.queued.is_some() {
            return;
        }
        let stale = match &visitor.hint {
            Some((shown, at)) => *shown != key || now >= at + HINT_TICKS,
            None => true,
        };
        if stale {
            match board.filter(|_| key == BOARD_WHIM) {
                Some(line) => client::action_bar_lang(player, &line),
                None => client::action_bar(player, &key),
            }
            visitor.hint = Some((key, now));
        }
    }

    /// `player` reached the ember `number`, at `feet`: found, if it had not been.
    fn take_ember(&mut self, player: PlayerId, number: usize, feet: [f32; 3]) {
        let found = self.embers.entry(ember_key(player)).or_default();
        if *found & (1 << number) != 0 {
            return;
        }
        *found |= 1 << number;
        let count = found.count_ones().to_string();
        client::play_sound("player/orb2", vec3(feet), 0.8);
        client::action_bar_lang(
            player,
            &lang("lobby.ember.found", &[&count, &EMBERS.to_string()]),
        );
        if found.count_ones() as usize == EMBERS {
            client::play_sound_for(player, "ui/achievement", 1.0, 1.0);
            client::show_title(player, "lobby.ember.all", "lobby.ember.all_hint");
        }
        self.refresh(player);
    }

    /// Spawns the hosts that are not standing where they should.
    fn care_for_hosts(&mut self) {
        for (kind, _, at) in hosts() {
            if mobs::count(kind, vec3(at), HOST_REACH) == 0 {
                // none where the world is not loaded: again at the next care
                let _ = mobs::spawn(kind, vec3(at));
            }
        }
    }

    /// The stage of the flame now: that of `/forge`, else that of the rounds of the week.
    fn wanted_flame(&self) -> usize {
        self.forced
            .unwrap_or_else(|| common::flame_stage(self.rounds_week.unwrap_or(0)))
    }

    /// Lays the stage of the flame wanted, if it is not and its cells are loaded.
    fn lay_flame(&mut self) {
        let stage = self.wanted_flame();
        if self.laid == Some(stage) {
            return;
        }
        let cells = common::flame_cells(stage);
        let loaded = cells
            .iter()
            .all(|&([x, y, z], _)| world::is_loaded(BlockPos { x, y, z }));
        if !loaded {
            return;
        }
        let (lava, ember, flame) = (
            block("lava"),
            block("orange_stained_glass"),
            block("yellow_stained_glass"),
        );
        // the glass first and the lava last, so that no lava is ever beside the air
        let order = |cell: &Cell| match cell {
            Cell::Keep => 0,
            Cell::Lava => 2,
            _ => 1,
        };
        let mut cells = cells;
        cells.sort_by_key(|(_, cell)| order(cell));
        for ([x, y, z], cell) in cells {
            let id = match cell {
                Cell::Lava => lava,
                Cell::EmberGlass => ember,
                Cell::FlameGlass => flame,
                _ => AIR,
            };
            world::set_block(BlockPos { x, y, z }, id);
        }
        self.laid = Some(stage);
    }

    /// Shows `player` the card of the mode of `islet`, and its best in it in the chat.
    fn show_card(&mut self, player: PlayerId, islet: &Islet, now: u64) {
        let (icon, rule) = card_rule(islet.game);
        let card = RoundIntro {
            title: format!("{}.name", islet.game),
            goal: format!("{}.intro.goal", islet.game),
            rules: vec![
                IntroRule {
                    icon: icon.to_string(),
                    text: rule.to_string(),
                },
                IntroRule {
                    icon: "orange_wool".to_string(),
                    text: format!("lobby.card.{}.two", islet.game),
                },
                IntroRule {
                    icon: "light_blue_wool".to_string(),
                    text: format!("lobby.card.{}.six", islet.game),
                },
            ]
            .into_iter()
            // and the whim of the week, when it plays in the mode
            .chain(
                whim()
                    .filter(|whim| whim.games.iter().any(|game| game == islet.game))
                    .and_then(|whim| whim_rule(&whim.id)),
            )
            // and the featured mode of the season, when it is this one
            .chain(
                network::season()
                    .filter(|season| season.featured == islet.game)
                    .map(|_| featured_rule()),
            )
            .collect(),
            countdown: None,
        };
        client::set_round_intro(player, Some(&card));
        client::play_sound_for(player, "ui/trade_open", 0.8, 1.0);
        let visitor = self.visitors.entry(player).or_default();
        visitor.card = Some((islet.game.to_string(), now));
        let name = format!("{}.name", islet.game);
        match visitor.bests.get(islet.game) {
            Some(&best) => {
                players::tell_lang(player, &lang("lobby.card.best", &[&name, &show_best(best)]))
            }
            None => players::tell_lang(player, &lang("lobby.card.portal", &[&name])),
        }
    }
}

impl Gameplay for Lobby {
    fn init(reg: &mut Registry) -> Self {
        reg.on_players();
        reg.on_network();
        reg.every(1);
        reg.command_for_all("play", PLAY_USAGE);
        reg.command("forge", FORGE_USAGE);
        for (kind, _, _) in hosts() {
            reg.on_use_mob(kind);
        }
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
        // the statues of the Hall of Records, off the network none
        let plinths: Vec<network::Plinth> = common::hall_plinths()
            .into_iter()
            .map(|(at, yaw, slot)| network::Plinth {
                at: vec3(at),
                yaw,
                slot: match slot {
                    common::HallSlot::Record(game) => network::HallSlot::GameRecord(game.into()),
                    common::HallSlot::Crown => network::HallSlot::Crown(0),
                },
            })
            .collect();
        let _ = network::set_hall(&plinths);
        Self::default()
    }

    fn player_joined(&mut self, player: PlayerId) {
        players::clear_inventory(player);
        players::set_game_mode(player, GameMode::Adventure);
        players::set_spawn(player, Some(vec3(common::SPAWN)));
        to_spawn(player);
        players::set_health(player, 20);
        players::set_hunger(player, 20);
        client::show_title(player, "lobby.welcome", "lobby.welcome_hint");
        if let Some(whim) = whim() {
            players::tell_lang(
                player,
                &lang("lobby.whim", &[&format!("whim.{}.name", whim.id)]),
            );
        }
        if let Some(season) = network::season() {
            players::tell_lang(
                player,
                &lang(
                    "lobby.featured",
                    &[
                        &format!("{}.name", season.featured),
                        &season.number.to_string(),
                        &season.week.to_string(),
                    ],
                ),
            );
        }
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
        self.embers.remove(&format!("#{player}"));
    }

    fn player_respawned(&mut self, player: PlayerId) {
        players::set_game_mode(player, GameMode::Adventure);
        to_spawn(player);
    }

    fn tick(&mut self, now: u64) {
        if !self.timed {
            self.timed = true;
            world::set_time_of_day(common::BLUE_HOUR);
        }
        if now.is_multiple_of(GAMES_TICKS) {
            let _ = network::games();
        }
        if now.is_multiple_of(CARE_TICKS) {
            self.care_for_hosts();
            self.lay_flame();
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

    fn use_mob(&mut self, event: MobUseEvent) {
        let Some(at) = players::position(event.player) else {
            return;
        };
        let Some(host) = host_near(event.kind, feet(at)) else {
            return;
        };
        let player = event.player;
        match host {
            Host::Islet(islet) => self.show_card(player, islet, world::now()),
            Host::Night => match network::start_night(player) {
                // the hub answers in the chat
                Ok(()) => client::play_sound_for(player, "ui/trade_open", 0.8, 1.0),
                Err(_) => client::action_bar(player, "lobby.night.offline"),
            },
            Host::Workshop => match network::open_screen(player, "workshop") {
                // the screen opens once the hub answered
                Ok(()) => client::play_sound_for(player, "ui/trade_open", 0.8, 1.0),
                Err(_) => client::action_bar(player, "lobby.workshop.offline"),
            },
            Host::Hall => match network::open_screen(player, "rivals") {
                Ok(()) => client::play_sound_for(player, "ui/trade_open", 0.8, 1.0),
                Err(_) => client::action_bar(player, "lobby.hall.offline"),
            },
        }
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        if name == "forge" {
            let stage = match args.first().map(String::as_str) {
                Some("auto") => None,
                Some(stage) => match stage.parse::<usize>() {
                    Ok(stage) if stage < common::FLAME_STAGES.len() => Some(stage),
                    _ => return Err(format!("Usage: {FORGE_USAGE}")),
                },
                None => return Err(format!("Usage: {FORGE_USAGE}")),
            };
            self.forced = stage;
            self.lay_flame();
            return Ok(format!(
                "The flame burns at stage {} ({} rounds this week)",
                self.wanted_flame(),
                self.rounds_week.unwrap_or(0)
            ));
        }
        let Some(game) = args.first() else {
            return Err(format!("Usage: {PLAY_USAGE}"));
        };
        let Some(islet) = common::portal(game) else {
            return Err(format!("There is no game {game}. Usage: {PLAY_USAGE}"));
        };
        self.queue(player, islet)?;
        self.refresh(player);
        Ok(format!("Looking for a game of {}...", islet.name))
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        let Some(visitor) = self.visitors.get_mut(&player) else {
            return;
        };
        let name = visitor
            .queued
            .as_deref()
            .and_then(common::portal)
            .map_or("the game", |islet| islet.name);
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
            if let Ok(profile) = &profile {
                visitor.bests = profile
                    .games
                    .iter()
                    .filter_map(|stats| {
                        let best = match (stats.best_score, stats.best_time_ms) {
                            (_, Some(ms)) => Best::TimeMs(ms),
                            (Some(score), None) => Best::Score(score),
                            (None, None) => return None,
                        };
                        Some((stats.game.clone(), best))
                    })
                    .collect();
            }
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
            self.rounds_week = Some(games.iter().map(|game| game.rounds_week).sum());
            self.players = games
                .into_iter()
                .map(|game| (game.id, game.players))
                .collect();
            self.lay_flame();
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
