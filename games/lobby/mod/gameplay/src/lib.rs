//! The lobby's gameplay, as the pack's `gameplay.wasm`: Le Brasier, the hub of the official
//! network. Every arrival is put in adventure on the gold block of the Heart (`common::SPAWN`),
//! facing the Heartcrystal, healed, fed and emptied; the world's rules are those of a peaceful
//! place, in a golden late morning for good (`common::MORNING`).
//!
//! A player who walks into the frame of an islet's portal, or types `/play <game>`, is queued
//! for that game (`network::queue`), once at a time: the hub's answer (`queue_result`) tells it
//! how it went, and a placed player is sent by the host. The host of each islet, a villager,
//! shows the card of its mode on a right click (`use_mob`); the host of Game Night starts one for
//! the group of whoever talks to it (`network::start_night`); the Herald of the board opens the
//! profile on the daily challenges, the Artisan of the Workshop its screen, its cosmetics to try
//! and buy (`network::open_screen`), and the Archivist of the Hall of Records the Carnet des
//! rivalités of the profile; the statues of the Hall stand on its plinths (`network::set_hall`).
//! The lobby knows its hosts by their mob, pins each where it stands, so that it never walks off
//! nor is pushed and only turns to the players near (`mobs::pin`), and marks each as something
//! to use (`scenery::set_mob_interactable`). The featured mode of the week of the season running
//! (`network::season`), whose rounds give double experience, is told to every arrival, by the
//! board, and on its own card.
//!
//! The jump pads launch whoever steps on them, from their centre, to the island they show
//! (`common::pads`): the lobby steers the flight, putting back on its way a player its keys pushed
//! off it and on the landing one that came down elsewhere, and a fall during or just after a
//! flight puts back on its landing rather than at the spawn (`common::Pad::steer`). The
//! twelve embers of La Voie du Vertige, the parkour round the cliffs of the Heart, are kept per
//! account while the lobby runs. The Heartcrystal grows with the rounds of the week, all games
//! together, from the catalogue (`network::games`); `/crystal <stage>` shows a stage, for an
//! operator. A player who falls into the clouds comes back to the spawn. The side panel shows each
//! player its shards, wins and embers, and the games with their players.
//!
//! Over the world float the titles of the islets with their players, the names of the places,
//! and over each pad where it sends; the portals hold their films of light (`scenery`).
//!
//! The titles, the cards, the labels and the lines of the action bar are keys of
//! `assets/lang/*.ron` (`lobby.*`), which the clients translate; the chat lines and the side panel
//! are in English, as the server's other messages.

use std::collections::BTreeMap;

mod habitants;

use common::{Film, Gear, Isle, Islet, Pad, Place, Station, EMBERS, ISLETS};
use rustcraft_modapi::bots;
use rustcraft_modapi::client::{lang, lang_line, IntroRule, RoundIntro};
use rustcraft_modapi::network::{self, QueueOutcome};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::{FilmStyle, Label, PortalFilm};

/// The ticks between two asks of the catalogue, for the players of each game and the rounds of
/// the week (10 s).
const GAMES_TICKS: u64 = 200;
/// The ticks after which the name of the place a player is near is shown again (the action bar
/// fades after 3 s).
const HINT_TICKS: u64 = 50;
/// The line of the board of the Heart while a season runs: its featured mode.
const BOARD_SEASON: &str = "lobby.place.board_season";
/// The ticks between two checks of the hosts, and of the crystal where it could not be laid.
const CARE_TICKS: u64 = 40;
/// The ticks a card of a mode stays, and how far from its host a player may walk before it goes.
const CARD_TICKS: u64 = 240;
const CARD_REACH: f32 = 7.0;
/// The ticks of a second.
const TICKS_PER_SECOND: u64 = 20;
/// The ticks before a jump pad launches the same player again.
const PAD_TICKS: u64 = 15;
/// The ticks after a pad's flight landed during which a fall puts the player back on its
/// landing rather than at the spawn (3 s).
const PAD_SAFE_TICKS: u64 = 60;
/// How far from its stand a host may be found (pinned, it never moves: only after a restart,
/// before it is pinned again) before it is brought back.
const HOST_REACH: f32 = 0.5;
/// The title of the side panel.
const SIDEBAR_TITLE: &str = "home.official";
/// The usage of `/play` in its answers: the games are listed in the side panel, over the islets
/// and by the chat (`play_choices`). And that of `/crystal`.
const PLAY_USAGE: &str = "/play <game>";
const CRYSTAL_USAGE: &str = "/crystal <0-4|auto>";
/// The pads `dress` dresses a tick, two messages each, well under the host's quota of a tick.
const PADS_DRESSED_PER_TICK: usize = 24;

/// The usage `/play` is registered with, which names every game: the chat suggests them from it.
fn play_choices() -> String {
    let games: Vec<&str> = ISLETS.iter().map(|islet| islet.game).collect();
    format!("/play <{}>", games.join("|"))
}

/// The answer of a command used wrong: its usage, in the language of each client.
fn usage(usage: &str) -> String {
    lang_line("minigame.command.usage", &[usage])
}
/// The gold of Le Brasier, for the marks and the labels of the places.
const GOLD: u32 = 0xFFC14D;
/// The colour of the label of the crystal.
const CRYSTAL_RGB: u32 = 0xBFEFFF;

/// What the card of a mode shows besides its name and its goal (`<game>.intro.goal`): the rule
/// that says most of it, with its icon, from the mode's own intro.
fn card_rule(game: &str) -> (&'static str, &'static str) {
    match game {
        "replica" => ("orange_wool", "replica.intro.copy"),
        "floor" => ("snow", "floor.intro.crumble"),
        "course" => ("light_blue_wool", "course.intro.checkpoints"),
        "wall" => ("feather", "wall.intro.holes"),
        "pass" => ("orange_wool", "pass.intro.goal_hole"),
        "skyway" => ("ice_axe", "skyway.intro.kit"),
        "descent" => ("campfire", "descent.intro.revive"),
        "bedwars" => ("bedroll", "bedwars.intro.bed"),
        "skyblock" => ("cobblestone", "skyblock.intro.generator"),
        "orb" => ("wizard_staff", "orb.intro.shoot"),
        "weightless" => ("jetpack", "weightless.intro.jetpack"),
        "bombercraft" => ("tnt", "bombercraft.intro.bombs"),
        "chambers" => ("portal_gun", "chambers.intro.gun"),
        "overload" => ("crystal_shard", "overload.intro.crystals"),
        "vertigo" => ("leap_feather", "vertigo.intro.faces"),
        "pit" => ("glass", "pit.intro.slam"),
        "redline" => ("dagger", "redline.intro.targets"),
        _ => ("iron_sword", "arena.intro.knock"),
    }
}

/// The featured mode of the week on a card: its rounds give double experience.
fn featured_rule() -> IntroRule {
    IntroRule {
        icon: "gold_ingot".to_string(),
        text: "lobby.card.featured".to_string(),
    }
}

/// The line of the board of the Heart: the featured mode of the season running; none when no
/// season runs.
fn board_line(season: Option<&network::SeasonWeek>) -> Option<rustcraft_modapi::LangText> {
    season.map(|season| lang(BOARD_SEASON, &[&format!("{}.name", season.featured)]))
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
    /// The gear the stations of the École handed it, a bit each (`Gear::bit`).
    gear: u8,
    /// Whether its feet were in the École at the last tick: a fall puts it back at its door.
    in_ecole: bool,
    /// Whether the École lent it its accessories (`common::loadout`), its slots locked.
    #[serde(default)]
    lent: bool,
    /// The flight of the jump pad that last launched it, while it flies and just after.
    #[serde(default)]
    flight: Option<PadFlight>,
}

/// The flight of a jump pad a player is in, which the lobby steers (`common::Pad::steer`).
#[derive(Clone, Copy, Serialize, Deserialize)]
struct PadFlight {
    /// The pad, an index of `common::pads`.
    pad: usize,
    /// The tick it was launched at.
    launched: u64,
    /// The tick it came down at the landing, once it did.
    landed: Option<u64>,
}

impl PadFlight {
    fn pad(&self) -> Option<&'static Pad> {
        common::pads().get(self.pad)
    }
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
    /// The stage of the crystal `/crystal` holds, over that of the rounds.
    forced: Option<usize>,
    /// The stage of the crystal laid in the world, once it is.
    laid: Option<usize>,
    /// The embers found by each account (or `#<player>` for a player with none), a bit each.
    embers: BTreeMap<String, u16>,
    /// The mob of each host, by its index in `hosts()`, once spawned (`kept`).
    host_mobs: BTreeMap<usize, (u64, u64)>,
    /// Whether the time of day was set, at the first tick.
    #[serde(skip)]
    timed: bool,
    /// Whether the zipline of the École is strung (the world keeps it).
    strung: bool,
    /// Whether the labels, the films and the marks were set since the mod started: a reload
    /// takes them away.
    #[serde(skip)]
    dressed: bool,
    /// The ticks `dress` spent on them so far.
    #[serde(skip)]
    dress_step: usize,
    /// Whether the signs of the École were set since the mod started (`dress_ecole`).
    #[serde(skip)]
    ecole_dressed: bool,
    /// The subtitles of the labels set, by their id, to set again only those that change.
    #[serde(skip)]
    subtitles: BTreeMap<String, Option<rustcraft_modapi::LangText>>,
    /// The habitants who live in the lobby (`habitants`).
    #[serde(default)]
    habitants: habitants::Habitants,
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

/// A mob as the state keeps it, and back.
fn kept(mob: MobId) -> (u64, u64) {
    (mob.hi, mob.lo)
}

fn mob_id((hi, lo): (u64, u64)) -> MobId {
    MobId { hi, lo }
}

/// Sends `player` to the spawn, facing the crystal.
fn to_spawn(player: PlayerId) {
    players::teleport_facing(player, vec3(common::SPAWN), common::SPAWN_YAW, 0.0);
}

/// The colour of the signs of the École de l'Élan: the Skyway's.
const ECOLE_RGB: u32 = 0xF26BDC;

/// The id of `gear` in the keys of its lines, `lobby.ecole.given.<id>`.
fn gear_id(gear: Gear) -> &'static str {
    match gear {
        Gear::IceAxes => "ice_axes",
        Gear::Grapple => "grapple",
        Gear::Wings => "wings",
    }
}

/// Lends `player`, of `visitor`, what the École lends for the gear its stations handed
/// (`common::loadout`): that gear and the accessories of the body, its accessory slots locked,
/// its own set aside until it leaves the École.
fn lend(player: PlayerId, visitor: &mut Visitor) {
    let loadout: Vec<ItemId> = common::loadout(visitor.gear)
        .into_iter()
        .map(item)
        .collect();
    visitor.lent = players::lock_accessories(player, &loadout);
}

/// Takes back from `player`, of `visitor`, what the École lent it, its own accessories given
/// back, and empties its inventory of a piece another threw: the lobby gives nothing else.
fn take_back(player: PlayerId, visitor: &mut Visitor) {
    players::unlock_accessories(player);
    players::clear_inventory(player);
    visitor.gear = 0;
    visitor.lent = false;
}

/// How many of `gear` `player` carries beside what it wears: a piece another threw.
fn carried(player: PlayerId, gear: Gear) -> u32 {
    let piece = item(gear.item());
    let worn = players::accessories(player).map_or(0, |worn| {
        let passives = worn.passives.into_iter();
        let all = [worn.back, worn.active].into_iter().chain(passives);
        all.filter(|&slot| slot == Some(piece)).count() as u32
    });
    players::count_item(player, piece).saturating_sub(worn)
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

/// Launches `player`, of `visitor`, from the centre of `pad` to its landing: its flight starts
/// the same wherever on the pad it stepped and however it came.
fn launch(player: PlayerId, visitor: &mut Visitor, pad: &'static Pad, now: u64) {
    let Some(index) = common::pads().iter().position(|p| p == pad) else {
        return;
    };
    players::teleport(player, vec3(pad.start_feet()));
    players::launch(player, vec3(pad.launch()));
    visitor.flight = Some(PadFlight {
        pad: index,
        launched: now,
        landed: None,
    });
}

/// Steers `player`, of `visitor`, at `feet`, in the flight of a pad (`common::Pad::steer`): put
/// back on its way when it strays, on the landing when it comes down elsewhere. Returns whether
/// it is still in the air of a flight: no pad launches it then.
fn steer_flight(player: PlayerId, visitor: &mut Visitor, feet: [f32; 3], now: u64) -> bool {
    let Some(flight) = visitor.flight else {
        return false;
    };
    if let Some(landed) = flight.landed {
        if now >= landed + PAD_SAFE_TICKS {
            visitor.flight = None;
        }
        return false;
    }
    let Some(pad) = flight.pad() else {
        visitor.flight = None;
        return false;
    };
    let elapsed = now.saturating_sub(flight.launched) as f32 / TICKS_PER_SECOND as f32;
    match pad.steer(feet, elapsed) {
        common::Steer::Fly => true,
        common::Steer::Correct { feet, velocity } => {
            players::teleport(player, vec3(feet));
            players::launch(player, vec3(velocity));
            true
        }
        common::Steer::Landed => {
            visitor.flight = Some(PadFlight {
                landed: Some(now),
                ..flight
            });
            false
        }
        common::Steer::Land { feet } => {
            players::teleport(player, vec3(feet));
            visitor.flight = Some(PadFlight {
                landed: Some(now),
                ..flight
            });
            false
        }
    }
}

/// Steers `player`, of `visitor`, at `feet`, in the flight of a pad, or launches it from the pad
/// it stepped on.
fn fly(player: PlayerId, visitor: &mut Visitor, feet: [f32; 3], now: u64) {
    if !steer_flight(player, visitor, feet, now) {
        if let Some(pad) = common::pad_at(feet) {
            if now >= visitor.pad_ready {
                visitor.pad_ready = now + PAD_TICKS;
                launch(player, visitor, pad, now);
                client::play_sound("ui/enchant", vec3(feet), 0.6);
            }
        }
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
    /// Opens the profile on the daily challenges.
    Board,
}

impl Host {
    /// The hint under the crosshair of a player aiming at it, and the colour of its mark.
    fn prompt(self) -> (rustcraft_modapi::LangText, u32) {
        match self {
            Host::Islet(islet) => (
                lang("lobby.prompt.card", &[&format!("{}.name", islet.game)]),
                islet.rgb,
            ),
            Host::Night => (lang("lobby.prompt.night", &[]), 0xFFD84A),
            Host::Workshop => (lang("lobby.prompt.workshop", &[]), GOLD),
            Host::Hall => (lang("lobby.prompt.hall", &[]), GOLD),
            Host::Board => (lang("lobby.prompt.board", &[]), GOLD),
        }
    }
}

/// Every host: its kind of mob, what it does, and where its feet stand.
fn hosts() -> Vec<(MobKind, Host, [f32; 3])> {
    let mut hosts: Vec<_> = ISLETS
        .iter()
        .map(|islet| (mob(islet.host), Host::Islet(islet), islet.host_feet()))
        .collect();
    for (kind, host, at) in [
        (common::NIGHT_HOST_KIND, Host::Night, common::NIGHT_HOST),
        (
            common::WORKSHOP_HOST_KIND,
            Host::Workshop,
            common::WORKSHOP_HOST,
        ),
        (common::HALL_HOST_KIND, Host::Hall, common::HALL_HOST),
        (common::BOARD_HOST_KIND, Host::Board, common::BOARD_HOST),
    ] {
        hosts.push((mob(kind), host, at));
    }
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

/// The style of film of `film`.
fn film_style(film: Film) -> FilmStyle {
    match film {
        Film::Ember => FilmStyle::Ember,
        Film::Frost => FilmStyle::Frost,
        Film::Aurora => FilmStyle::Aurora,
        Film::Verdant => FilmStyle::Verdant,
        Film::Prism => FilmStyle::Prism,
        Film::Abyss => FilmStyle::Abyss,
        Film::Storm => FilmStyle::Storm,
        Film::Gold => FilmStyle::Gold,
    }
}

/// The film of a pad, of the style of where it sends.
fn pad_film(pad: &Pad) -> FilmStyle {
    pad.to
        .islet()
        .map_or(FilmStyle::Gold, |islet| film_style(islet.film))
}

/// The id of the label and of the film of a pad.
fn pad_id(pad: &Pad) -> String {
    let name = |isle: Isle| match isle {
        Isle::Heart => "heart".to_string(),
        Isle::Islet(slot) => ISLETS[slot].game.to_string(),
    };
    format!("pad.{}.{}", name(pad.on), name(pad.to))
}

impl Lobby {
    /// Asks the hub a place in `game` for `player`; the error is said to it.
    fn queue(&mut self, player: PlayerId, game: &str) -> Result<(), LangText> {
        let visitor = self.visitors.entry(player).or_default();
        if visitor.queued.is_some() {
            client::action_bar(player, "lobby.queue.waiting");
            return Err(lang("lobby.command.already_queued", &[]));
        }
        let name = format!("{game}.name");
        network::queue(player, game)
            .map_err(|why| lang("lobby.command.queue_failed", &[&name, &why]))?;
        visitor.queued = Some(game.to_string());
        visitor.starting = false;
        client::action_bar(player, &format!("lobby.queue.{game}"));
        Ok(())
    }

    /// Lends `player`, at `feet`, the accessories of the body as it walks into the École, and the
    /// gear of the station it stands at, its accessory slots locked; takes back what the École
    /// lent once it left it, back on the ground, its own accessories given back; a piece thrown
    /// and picked up by another is taken back from it too, once a second.
    fn train(&mut self, player: PlayerId, feet: [f32; 3], now: u64) {
        let visitor = self.visitors.entry(player).or_default();
        visitor.in_ecole = common::in_ecole(feet);
        if visitor.in_ecole && !visitor.lent {
            lend(player, visitor);
            client::action_bar(player, "lobby.ecole.lent");
        }
        if let Some(gear) = common::gear_at(feet) {
            if visitor.gear & gear.bit() == 0 {
                visitor.gear |= gear.bit();
                lend(player, visitor);
                client::action_bar(player, &format!("lobby.ecole.given.{}", gear_id(gear)));
                client::play_sound_for(player, "ui/trade_open", 0.6, 1.2);
            }
        }
        let grounded = feet[1] <= (ISLETS[common::ECOLE_SLOT].top() + 2) as f32;
        let picked = || {
            now.is_multiple_of(TICKS_PER_SECOND)
                && Gear::ALL.iter().any(|&gear| carried(player, gear) > 0)
        };
        if !visitor.in_ecole && grounded && (visitor.lent || visitor.gear != 0 || picked()) {
            take_back(player, visitor);
            client::action_bar(player, "lobby.ecole.taken");
        }
    }

    /// Strings the zipline of the École, once its posts are loaded.
    fn string_zipline(&mut self, now: u64) {
        if self.strung || !now.is_multiple_of(CARE_TICKS) {
            return;
        }
        let [top, bottom] = common::zipline_posts().map(|[x, y, z]| BlockPos { x, y, z });
        if world::is_loaded(top) && world::is_loaded(bottom) {
            self.strung = world::string_zipline(top, bottom);
        }
    }

    /// The embers `player` found, a bit each.
    fn found(&self, player: PlayerId) -> u16 {
        self.embers.get(&ember_key(player)).copied().unwrap_or(0)
    }

    /// The lines of the side panel of `player`.
    fn sidebar(&self, player: PlayerId, visitor: &Visitor) -> Vec<String> {
        let record = visitor
            .profile
            .map(|profile| profile.map(|p| (p.coins, p.wins, p.played)));
        let queued = visitor
            .queued
            .as_deref()
            .map(|game| (game, visitor.starting));
        let embers = self.found(player).count_ones();
        common::sidebar(record, embers, queued, |game| {
            self.players.get(game).copied().unwrap_or(0)
        })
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
            let visitor = self.visitors.entry(player).or_default();
            visitor.inside = None;
            // a fall in or just after the flight of a pad puts back on its landing
            let flight = visitor.flight.take();
            let recent = flight.filter(|f| f.landed.is_none_or(|at| now < at + PAD_SAFE_TICKS));
            if let Some(pad) = recent.as_ref().and_then(PadFlight::pad) {
                players::teleport(player, vec3(pad.landing_feet()));
                return;
            }
            // a fall off the École puts back at its door, with its gear
            if visitor.in_ecole {
                players::teleport(player, vec3(common::ecole_door()));
                client::action_bar(player, "lobby.ecole.fell");
            } else {
                to_spawn(player);
                client::action_bar(player, "lobby.fell");
            }
            return;
        }
        let portal = common::portal_at(feet).map(|islet| (islet.game, islet.name));
        let visitor = self.visitors.entry(player).or_default();
        let entered = match portal {
            Some((game, name)) if visitor.inside.as_deref() != Some(game) => Some((game, name)),
            _ => None,
        };
        visitor.inside = portal.map(|(game, _)| game.to_string());
        if let Some((game, _)) = entered {
            if visitor.gear != 0 {
                take_back(player, visitor);
            }
            if let Err(why) = self.queue(player, game) {
                players::tell_lang(player, &why);
            }
            self.refresh(player);
            return;
        }
        fly(player, visitor, feet, now);
        if let Some(number) = common::ember_at(feet) {
            self.take_ember(player, number, feet);
        }
        self.train(player, feet, now);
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

    /// Watches the bot `player` (a habitant), its feet at `feet`, as a person but for what an
    /// account has: a fall puts it back (on the landing of a pad's flight, else at the spawn),
    /// the pads launch it, and its habitant is told of the portal it steps into and the ember it
    /// comes on (`habitants`); it is queued for nothing, takes no ember that counts, is lent
    /// nothing by the École, and is shown no line nor panel.
    fn watch_bot(&mut self, player: PlayerId, feet: [f32; 3], now: u64) {
        let visitor = self.visitors.entry(player).or_default();
        if common::fallen(feet) {
            let flight = visitor.flight.take();
            let recent = flight.filter(|f| f.landed.is_none_or(|at| now < at + PAD_SAFE_TICKS));
            match recent.as_ref().and_then(PadFlight::pad) {
                Some(pad) => {
                    players::teleport(player, vec3(pad.landing_feet()));
                }
                None => {
                    to_spawn(player);
                    self.habitants.fell(player, now);
                }
            }
            return;
        }
        fly(player, visitor, feet, now);
        if let Some(islet) = common::portal_at(feet) {
            self.habitants.entered(player, islet.slot(), now);
        }
        if let Some(number) = common::ember_at(feet) {
            self.habitants.ember(player, number, feet, now);
        }
    }

    /// Shows `player` the line of the islet or the place its feet are near, again after
    /// `HINT_TICKS`.
    fn hint(&mut self, player: PlayerId, feet: [f32; 3], now: u64) {
        let visitor = self.visitors.entry(player).or_default();
        let board = board_line(network::season().as_ref());
        let near = common::islet_near(feet).map(|islet| islet.game);
        let key = match (near, common::place_near(feet)) {
            (Some(game), _) => format!("lobby.portal.{game}"),
            // the board announces the featured mode of the week (its key marks the board's
            // line)
            (None, Some(Place::Board)) if board.is_some() => BOARD_SEASON.to_string(),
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
            match board.filter(|_| key == BOARD_SEASON) {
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

    /// Spawns the hosts that are gone, pinned where they stand (`mobs::pin`: they never move,
    /// and only turn to the players near), brings back one found off its stand, and marks each
    /// as something to use. A host known is pinned again at each care: a pin is not saved.
    fn care_for_hosts(&mut self) {
        for (index, (kind, host, at)) in hosts().into_iter().enumerate() {
            let known = self.host_mobs.get(&index).copied().map(mob_id);
            let wandered = known
                .and_then(mobs::position)
                .map(|p| (p.x - at[0]).powi(2) + (p.z - at[2]).powi(2) > HOST_REACH * HOST_REACH);
            match (known, wandered) {
                (Some(mob), Some(false)) => {
                    mobs::pin(mob, true);
                    continue;
                }
                (Some(mob), Some(true)) => mobs::remove(mob),
                _ => {}
            }
            self.host_mobs.remove(&index);
            // none where the world is not loaded: again at the next care
            if let Some(mob) = mobs::spawn(kind, vec3(at)) {
                mobs::pin(mob, true);
                self.host_mobs.insert(index, kept(mob));
                let (prompt, colour) = host.prompt();
                scenery::set_mob_interactable(mob, Some(&prompt), colour);
            }
        }
    }

    /// Sets the labels, the films of the portals and of the pads, and the marks of the hosts
    /// known, as the mod starts or reloads: over a few ticks, the films and labels of the
    /// portals, the places and the hosts at the first, those of the pads after, a batch a tick,
    /// so that each tick's messages stay under the host's quota.
    fn dress(&mut self) {
        let step = self.dress_step;
        self.dress_step += 1;
        if step > 0 {
            self.dress_pads(step - 1);
            return;
        }
        for islet in &ISLETS {
            let (min, max) = islet.film_box();
            let film = PortalFilm {
                min: vec3(min),
                max: vec3(max),
                color: islet.rgb,
                style: film_style(islet.film),
            };
            scenery::set_portal_film(&format!("portal.{}", islet.game), Some(film));
        }
        for place in Place::ALL {
            let (title, hint) = place.label_key();
            let label = Label {
                pos: vec3(place.label_at()),
                text: lang(title, &[]),
                color: GOLD,
                size: 0.9,
                max_distance: 64.0,
                subtitle: Some(lang(hint, &[])),
            };
            scenery::set_label(&format!("place.{}", place.key()), Some(&label));
        }
        for (index, (_, host, _)) in hosts().into_iter().enumerate() {
            if let Some(&mob) = self.host_mobs.get(&index) {
                let (prompt, colour) = host.prompt();
                scenery::set_mob_interactable(mob_id(mob), Some(&prompt), colour);
            }
        }
        self.subtitles.clear();
        self.label_counts();
    }

    /// Sets the films and the labels of the pads of the batch `batch`, two messages each: the
    /// last batch done, the lobby is dressed.
    fn dress_pads(&mut self, batch: usize) {
        let pads = common::pads();
        let from = batch * PADS_DRESSED_PER_TICK;
        for pad in pads.iter().skip(from).take(PADS_DRESSED_PER_TICK) {
            let id = pad_id(pad);
            let (min, max) = pad.film_box();
            let film = PortalFilm {
                min: vec3(min),
                max: vec3(max),
                color: pad.to.rgb(),
                style: pad_film(pad),
            };
            scenery::set_portal_film(&id, Some(film));
            let label = Label {
                pos: vec3(pad.label_at()),
                text: lang("lobby.pad.to", &[&pad.to.name_key()]),
                color: pad.to.rgb(),
                size: 0.45,
                max_distance: 24.0,
                subtitle: None,
            };
            scenery::set_label(&id, Some(&label));
        }
        if from + PADS_DRESSED_PER_TICK >= pads.len() {
            self.dressed = true;
        }
    }

    /// Sets the signs of the École de l'Élan, over its door and its stations: the tick after
    /// `dress`, whose messages fill a tick's quota.
    fn dress_ecole(&mut self) {
        self.ecole_dressed = true;
        let signs = Station::ALL.into_iter().map(|station| {
            let key = format!("lobby.ecole.{}", station.id());
            (
                format!("ecole.{}", station.id()),
                key,
                station.sign_at(),
                0.6,
            )
        });
        let door = (
            "ecole".to_string(),
            "lobby.ecole".to_string(),
            common::ecole_sign_at(),
            1.2,
        );
        for (id, key, at, size) in std::iter::once(door).chain(signs) {
            let label = Label {
                pos: vec3(at),
                text: lang(&key, &[]),
                color: ECOLE_RGB,
                size,
                max_distance: 32.0,
                subtitle: Some(lang(&format!("{key}_hint"), &[])),
            };
            scenery::set_label(&id, Some(&label));
        }
    }

    /// Sets the titles of the islets with their players, and the label of the crystal with the
    /// rounds of the week, where they changed.
    fn label_counts(&mut self) {
        let mut labels: Vec<(String, Label)> = ISLETS
            .iter()
            .map(|islet| {
                let subtitle = self
                    .players
                    .get(islet.game)
                    .map(|playing| lang("lobby.label.players", &[&playing.to_string()]));
                let label = Label {
                    pos: vec3(islet.title_at()),
                    text: lang(&format!("{}.name", islet.game), &[]),
                    color: islet.rgb,
                    size: 5.0,
                    max_distance: 256.0,
                    subtitle,
                };
                (format!("title.{}", islet.game), label)
            })
            .collect();
        let stage = self.laid.unwrap_or(0);
        let rounds = self
            .rounds_week
            .map(|rounds| lang("lobby.label.heart_rounds", &[&rounds.to_string()]));
        labels.push((
            format!("crystal.{stage}"),
            Label {
                pos: vec3(common::crystal_label_at(stage)),
                text: lang("lobby.label.heart", &[]),
                color: CRYSTAL_RGB,
                size: 1.4,
                max_distance: 128.0,
                subtitle: rounds,
            },
        ));
        for (id, label) in labels {
            if self.subtitles.get(&id) == Some(&label.subtitle) {
                continue;
            }
            self.subtitles.insert(id.clone(), label.subtitle.clone());
            scenery::set_label(&id, Some(&label));
        }
    }

    /// The stage of the crystal now: that of `/crystal`, else that of the rounds of the week.
    fn wanted_crystal(&self) -> usize {
        self.forced
            .unwrap_or_else(|| common::crystal_stage(self.rounds_week.unwrap_or(0)))
    }

    /// Lays the stage of the crystal wanted, if it is not and its cells are loaded, and moves
    /// its label over it.
    fn lay_crystal(&mut self) {
        let stage = self.wanted_crystal();
        if self.laid == Some(stage) {
            return;
        }
        let cells = common::crystal_cells(stage);
        let loaded = cells
            .iter()
            .all(|&([x, y, z], _)| world::is_loaded(BlockPos { x, y, z }));
        if !loaded {
            return;
        }
        let mut ids: BTreeMap<String, BlockId> = BTreeMap::new();
        for ([x, y, z], cell) in cells {
            let id = match cell.name() {
                Some(name) => *ids.entry(name.clone()).or_insert_with(|| block(&name)),
                None => AIR,
            };
            world::set_block(BlockPos { x, y, z }, id);
        }
        if let Some(old) = self.laid {
            let id = format!("crystal.{old}");
            scenery::set_label(&id, None);
            self.subtitles.remove(&id);
        }
        self.laid = Some(stage);
        if self.dressed {
            self.label_counts();
        }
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

/// Opens the screen `screen` of the hub for `player`, or says `offline` when it cannot.
fn open_screen(player: PlayerId, screen: &str, offline: &str) {
    match network::open_screen(player, screen) {
        // the screen opens once the hub answered
        Ok(()) => client::play_sound_for(player, "ui/trade_open", 0.8, 1.0),
        Err(_) => client::action_bar(player, offline),
    }
}

impl Gameplay for Lobby {
    fn init(reg: &mut Registry) -> Self {
        reg.on_players();
        reg.on_network();
        reg.on_chat();
        reg.every(1);
        reg.command_for_all("play", &play_choices());
        reg.command("crystal", CRYSTAL_USAGE);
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
            world::set_time_of_day(common::MORNING);
        }
        if !self.dressed {
            self.dress();
        } else if !self.ecole_dressed {
            self.dress_ecole();
        }
        if now.is_multiple_of(GAMES_TICKS) {
            let _ = network::games();
        }
        if now.is_multiple_of(CARE_TICKS) {
            self.care_for_hosts();
            self.lay_crystal();
        }
        self.string_zipline(now);
        let mut people = Vec::new();
        for player in players::all() {
            // one there before a reload that lost the state is known from now on
            self.visitors.entry(player).or_default();
            if bots::is_bot(player) {
                if let Some(at) = players::position(player) {
                    self.watch_bot(player, feet(at), now);
                }
                continue;
            }
            if let Some(at) = players::position(player) {
                self.watch(player, feet(at), now);
                people.push((player, feet(at)));
            }
            self.refresh(player);
        }
        let visitors = &self.visitors;
        let flight = |bot: PlayerId| {
            let flight = visitors.get(&bot)?.flight?;
            Some(match flight.landed {
                None => habitants::Flight::Air,
                Some(_) => habitants::Flight::Landed,
            })
        };
        for bot in self.habitants.tick(now, &people, flight) {
            self.visitors.remove(&bot);
        }
    }

    fn chat(&mut self, player: PlayerId, message: &str) {
        self.habitants.heard(player, message, world::now());
    }

    fn use_mob(&mut self, event: MobUseEvent) {
        let Some(at) = players::position(event.player) else {
            return;
        };
        // the host clicked, known by its mob, or else the one of its kind nearest the player
        let hosts = hosts();
        let known = self
            .host_mobs
            .iter()
            .find(|(_, &mob)| mob == kept(event.mob))
            .and_then(|(&index, _)| hosts.get(index))
            .map(|&(_, host, _)| host);
        let Some(host) = known.or_else(|| host_near(event.kind, feet(at))) else {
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
            Host::Workshop => open_screen(player, "workshop", "lobby.workshop.offline"),
            Host::Hall => open_screen(player, "rivals", "lobby.hall.offline"),
            Host::Board => open_screen(player, "profile", "lobby.board.offline"),
        }
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        if name == "crystal" {
            let stage = match args.first().map(String::as_str) {
                Some("auto") => None,
                Some(stage) => match stage.parse::<usize>() {
                    Ok(stage) if stage < common::CRYSTAL_STAGES.len() => Some(stage),
                    _ => return Err(usage(CRYSTAL_USAGE)),
                },
                None => return Err(usage(CRYSTAL_USAGE)),
            };
            self.forced = stage;
            self.lay_crystal();
            return Ok(lang_line(
                "lobby.command.crystal",
                &[
                    &self.wanted_crystal().to_string(),
                    &self.rounds_week.unwrap_or(0).to_string(),
                ],
            ));
        }
        let Some(game) = args.first() else {
            return Err(usage(PLAY_USAGE));
        };
        if common::game_key(game).is_none() {
            return Err(lang_line("lobby.command.no_game", &[game, PLAY_USAGE]));
        }
        self.queue(player, game).map_err(|why| {
            let args: Vec<&str> = why.args.iter().map(String::as_str).collect();
            lang_line(&why.key, &args)
        })?;
        self.refresh(player);
        // the words of the action bar, "Looking for a game of The Maze..."
        Ok(lang_line(&format!("lobby.queue.{game}"), &[]))
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        let Some(visitor) = self.visitors.get_mut(&player) else {
            return;
        };
        let name = visitor
            .queued
            .as_deref()
            .and_then(common::game_key)
            .unwrap_or_else(|| "lobby.chat.the_game".to_string());
        match outcome {
            QueueOutcome::Sent => {
                visitor.queued = None;
                client::action_bar(player, "lobby.queue.sent");
                players::tell_lang(player, &client::lang("lobby.chat.sent", &[&name]));
            }
            QueueOutcome::Starting => {
                visitor.starting = true;
                client::action_bar(player, "lobby.queue.starting");
                players::tell_lang(player, &client::lang("lobby.chat.starting", &[&name]));
            }
            QueueOutcome::Full => {
                visitor.queued = None;
                client::action_bar(player, "lobby.queue.full");
                players::tell_lang(player, &client::lang("lobby.chat.full", &[&name]));
            }
            QueueOutcome::Failed(why) => {
                visitor.queued = None;
                client::action_bar(player, "lobby.queue.failed");
                players::tell_lang(player, &client::lang("lobby.chat.failed", &[&name, &why]));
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
            self.lay_crystal();
            if self.dressed {
                self.label_counts();
            }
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
