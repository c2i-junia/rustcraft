//! What a mini-game is to the kit: [`Game`], its [`Settings`], its [`Standing`]s, and the
//! [`Ctx`] the kit hands its hooks.

use rustcraft_modapi::client::{CameraOrbit, CameraSubject, IntroRule, RoundHud, Verdict};
use rustcraft_modapi::network::{LoadedGhost, SavedGhost};
use rustcraft_modapi::{BlockEvent, GameMode, ItemId, LangText, PlayerId, Registry, Vec3};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::host::Host;
use crate::options::GameOption;

/// The server's ticks in a second.
pub const TICKS_PER_SECOND: u64 = 20;

/// The colours of the players, as `0xRRGGBB`, in the order they came, and of the teams, in
/// their order: Braise and Givre (ember and frost) for the two of a duel or the two teams, then
/// jade, amethyst, copper and bone.
pub const COLOURS: [u32; 6] = [0xFF6A1A, 0x5FE1FF, 0x4ED69A, 0xB07CFF, 0xD4874A, 0xF3E9DC];

/// A rule of the intro card: the item drawn before it (a name of the content, none when empty)
/// and its text, a key of the language files or the text itself.
pub fn rule(icon: &str, text: &str) -> IntroRule {
    IntroRule {
        icon: icon.to_string(),
        text: text.to_string(),
    }
}

/// How a game wants its round run, asked once when the kit is made.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The title of the side panel: the game's name (at most 40 characters).
    pub title: String,
    /// The game's name on the waiting room, the intro card and the results: a key of the
    /// language files, translated by the client, or the text itself. `title` by default.
    pub display_name: String,
    /// What the round asks, in one line, on the intro card (a key or the text); none when empty.
    pub intro_goal: String,
    /// The rules of the intro card, at most 3 ([`rule`]).
    pub intro_rules: Vec<IntroRule>,
    /// How long the intro card shows, in seconds, its countdown included (3, 2, 1 over its last
    /// seconds), the players held at the waiting spawn; 0 starts the round at once.
    pub intro_secs: u32,
    /// The players it takes to start the countdown.
    pub min_players: u32,
    /// The players a round takes at most: past them an arrival is sent back to the lobby.
    pub max_players: u32,
    /// The countdown, in seconds, once `min_players` are there.
    pub countdown_secs: u32,
    /// The countdown left, in seconds, once `max_players` are there, when it was longer.
    pub full_countdown_secs: u32,
    /// While bots wait among the players, the seconds a round waits at least after the last
    /// player came, so that the friends following it have time to come: the bots, always there
    /// at once, never start a round alone. Every player ready (`/start`) starts it sooner.
    pub people_wait_secs: u32,
    /// How long the results show, in seconds, before everyone goes back to the lobby, or plays
    /// again; shorter once every player chose.
    pub ending_secs: u32,
    /// The names of the teams; none is every player for themselves.
    pub teams: Vec<String>,
    /// Where the players wait for the round, and respawn while they wait.
    pub waiting_spawn: Vec3,
    /// Where the spectators are, and respawn.
    pub spectator_spawn: Vec3,
    /// The game mode of the players who wait, of the spectators and of everyone on the podium.
    pub idle_mode: GameMode,
    /// The middle of where the round is played, and how far its sides are from it, in blocks:
    /// the camera turns about it while the intro card shows ([`Game::intro_shot`]).
    pub stage: Vec3,
    pub stage_radius: f32,
    /// How long the camera turns about the winners before the results show, in seconds; 0
    /// shows them at once. Their time is the results', which show for the rest of
    /// `ending_secs`.
    pub winners_secs: u32,
    /// The last seconds of the round played again at half speed before the turn about the
    /// winners, from the ways of the participants: the decisive moment, the last death when it
    /// came within 2 seconds of the end, else the end itself. 0, by default, plays none; a game
    /// that records its players' ways itself (`Host::record_start`) keeps it 0.
    pub replay_secs: u32,
    /// The accessories the game lends every player for as long as it is there, its accessory
    /// slots locked (`Host::lock_accessories`): lent at each arrival and each start, its own
    /// given back when it leaves the server. None, by default, leaves each player its own,
    /// unlocked; an empty loadout locks the slots empty.
    pub loadout: Option<Vec<ItemId>>,
    /// The compass of return, opt-in: the item (`item("compass")`) the kit keeps in the last slot
    /// of the hotbar ([`RETURN_COMPASS_SLOT`]) of every participant in play, given back at once
    /// whenever it is gone (a death, a respawn, an inventory the game emptied, a compass
    /// dropped). A right click with it takes its player back to [`Game::return_point`], once
    /// every [`RETURN_COMPASS_COOLDOWN_TICKS`]: for a player stuck somewhere. None, by default,
    /// gives no compass. A game that writes its own `Gameplay` around the kit registers the
    /// item (`reg.on_use_item`) and passes its clicks to [`MiniGame::use_item`](crate::MiniGame::use_item).
    pub return_compass: Option<ItemId>,
}

/// The slot of the hotbar the compass of return is kept in ([`Settings::return_compass`]): the
/// last one.
pub const RETURN_COMPASS_SLOT: u8 = 8;

/// The ticks between two uses of the compass of return: 5 s.
pub const RETURN_COMPASS_COOLDOWN_TICKS: u64 = 5 * TICKS_PER_SECOND;

impl Settings {
    /// Settings with the usual times (a countdown of 20 s, 5 s when full, 30 s at
    /// least after a player came to a room with bots, an intro of 5 s,
    /// results for 15 s, the first 3 of them about the winners), no intro texts, no teams,
    /// everyone waiting and watching at `spawn` in Adventure, and the stage there, 16 blocks
    /// wide each way.
    pub fn new(title: &str, min_players: u32, max_players: u32, spawn: Vec3) -> Self {
        Self {
            title: title.to_string(),
            display_name: title.to_string(),
            intro_goal: String::new(),
            intro_rules: Vec::new(),
            intro_secs: 5,
            min_players: min_players.max(1),
            max_players: max_players.max(min_players.max(1)),
            countdown_secs: 20,
            full_countdown_secs: 5,
            people_wait_secs: 30,
            ending_secs: 15,
            teams: Vec::new(),
            waiting_spawn: spawn,
            spectator_spawn: spawn,
            idle_mode: GameMode::Adventure,
            stage: spawn,
            stage_radius: 16.0,
            winners_secs: 3,
            replay_secs: 0,
            loadout: None,
            return_compass: None,
        }
    }
}

/// Where a player ended a round, as [`Game::results`] gives it. The kit adds its account, and
/// reports it to the hub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    pub player: PlayerId,
    /// 1 for the first; ties share a placement.
    pub placement: u32,
    pub won: bool,
    pub score: i64,
    /// The time of a player who finished, in milliseconds.
    pub time_ms: Option<u64>,
}

/// Where the round is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// The players gather; `countdown` is the ticks left before the round starts, once there
    /// are enough of them.
    Waiting { countdown: Option<u64> },
    /// The intro card shows for `left` more ticks, the teams made, the players held at the
    /// waiting spawn; then the round starts.
    Intro { left: u64 },
    /// The round runs.
    Playing,
    /// The results show for `left` more ticks; then those who chose to play again wait for the
    /// next round, and the others go back to the lobby.
    Ending { left: u64 },
    /// Everyone was sent back to the lobby: the instance waits for the hub to stop it.
    Closed,
}

/// What a player is to the round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// It waits for the round, plays it, or played it.
    Participant,
    /// It came while the round ran: it watches.
    Spectator,
}

/// How a player's line of the results reads: its score as shown (`42`, `1:23`) and a word of
/// what it is (a key of the language files, or the text), which may be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultLine {
    pub score: String,
    pub stat: String,
}

/// A player the round has seen; kept after it leaves, for the results.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: PlayerId,
    pub name: String,
    /// Its account on the hub, kept for the results.
    pub account: Option<String>,
    pub role: Role,
    /// Its team, an index of [`Settings::teams`], from the start of the round.
    pub team: Option<usize>,
    pub connected: bool,
    /// The order of its elimination (0 for the first out), if it is out; a participant who
    /// leaves while the round runs is out.
    pub out: Option<u32>,
    /// The ticks of the round it was in, until it was out.
    pub survived: u64,
    /// Dead and not yet respawned.
    pub dead: bool,
    /// A bot of the kit (the option Bots): a player of the server with no connection, which the
    /// game moves ([`Game::bot_tick`]), always ready, never sent to the hub nor to the lobby.
    #[serde(default)]
    pub bot: bool,
    /// What the bot remembers from a tick to the next ([`Ctx::mind`]).
    #[serde(default)]
    pub mind: crate::bot_ai::BotMind,
    /// How a habitant feels and plays now ([`Ctx::temper`]); none for a player or a bot of the
    /// kit's own.
    #[serde(default)]
    pub temper: Option<crate::bot_ai::Temper>,
}

impl Member {
    /// A participant not out.
    pub fn alive(&self) -> bool {
        self.role == Role::Participant && self.out.is_none()
    }

    /// A bot of the kit's own, ready as soon as it comes; a habitant says it is ready as a
    /// person does.
    pub fn always_ready(&self) -> bool {
        self.bot && self.temper.is_none()
    }
}

/// The players of the round, and its clock: the part of the kit's state the games read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Roster {
    /// In the order they came.
    pub members: Vec<Member>,
    /// The ticks since the round started.
    pub elapsed: u64,
    /// How many are out.
    pub outs: u32,
}

impl Roster {
    pub fn get(&self, player: PlayerId) -> Option<&Member> {
        self.members.iter().find(|member| member.id == player)
    }

    pub(crate) fn get_mut(&mut self, player: PlayerId) -> Option<&mut Member> {
        self.members.iter_mut().find(|member| member.id == player)
    }
}

/// What a hook of [`Game`] works with: the server, the players of the round and its clock.
pub struct Ctx<'a> {
    /// The server.
    pub host: &'a mut dyn Host,
    pub(crate) roster: &'a mut Roster,
    pub(crate) settings: &'a Settings,
    pub(crate) phase: Phase,
    pub(crate) now: u64,
    /// The value of each option of the rules, by id.
    pub(crate) options: &'a [(String, String)],
}

impl Ctx<'_> {
    /// The server's tick.
    pub fn now(&self) -> u64 {
        self.now
    }

    /// Where the round is.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The settings of the game.
    pub fn settings(&self) -> &Settings {
        self.settings
    }

    /// The choice of the option of the rules `id` ([`Game::options`], and `match` for every
    /// game), as the waiting room set it: the id of the choice, or an empty text for an option
    /// the game does not have. It changes only while the players wait; a round reads it in
    /// [`Game::on_start`].
    pub fn option(&self, id: &str) -> &str {
        crate::options::choice(self.options, id)
    }

    /// Every player the round has seen.
    pub fn members(&self) -> &[Member] {
        &self.roster.members
    }

    /// The player `player`, if the round has seen it.
    pub fn member(&self, player: PlayerId) -> Option<&Member> {
        self.roster.get(player)
    }

    /// The participants, out or not, connected or not.
    pub fn participants(&self) -> Vec<PlayerId> {
        self.ids(|member| member.role == Role::Participant)
    }

    /// The participants not out (all of them connected).
    pub fn alive(&self) -> Vec<PlayerId> {
        self.ids(Member::alive)
    }

    /// Whether `player` plays and is not out.
    pub fn is_alive(&self, player: PlayerId) -> bool {
        self.roster.get(player).is_some_and(Member::alive)
    }

    /// The players connected that do not play: those out, and those who came late.
    pub fn spectators(&self) -> Vec<PlayerId> {
        self.ids(|member| member.connected && !member.alive())
    }

    /// The connected players.
    pub fn connected(&self) -> Vec<PlayerId> {
        self.ids(|member| member.connected)
    }

    /// Whether `player` is a bot of the kit (the option Bots).
    pub fn is_bot(&self, player: PlayerId) -> bool {
        self.roster.get(player).is_some_and(|member| member.bot)
    }

    /// What the bot `bot` remembered ([`Ctx::set_mind`]); the default for a player not met.
    pub fn mind(&self, bot: PlayerId) -> crate::bot_ai::BotMind {
        self.roster
            .get(bot)
            .map(|member| member.mind)
            .unwrap_or_default()
    }

    /// Keeps `mind` for the bot `bot`, until the next tick or the end of the round.
    pub fn set_mind(&mut self, bot: PlayerId, mind: crate::bot_ai::BotMind) {
        if let Some(member) = self.roster.get_mut(bot) {
            member.mind = mind;
        }
    }

    /// Whether `player` is a habitant: a bot that plays as a person
    /// (`docs/reference/architecture/habitants.md`).
    pub fn is_habitant(&self, player: PlayerId) -> bool {
        self.roster
            .get(player)
            .is_some_and(|member| member.temper.is_some())
    }

    /// How the bot `bot` feels and plays now: a habitant's level and mood, the default (an
    /// average player at ease) for a bot of the kit or a player not met.
    pub fn temper(&self, bot: PlayerId) -> crate::bot_ai::Temper {
        self.roster
            .get(bot)
            .and_then(|member| member.temper)
            .unwrap_or_default()
    }

    /// The participants not out that are not bots: the players the bots play against.
    pub fn alive_humans(&self) -> Vec<PlayerId> {
        self.ids(|member| member.alive() && !member.bot)
    }

    /// The team of each of `players`, in their order, from the team the game deals each
    /// (`usual`): the members of a group of the network (`/party`) together, the others in their
    /// usual team while it has room ([`crate::parties::deal`]). For a game that makes its own
    /// teams; the kit deals those of [`Settings::teams`] so.
    pub fn party_teams(&self, players: &[PlayerId], usual: &[usize]) -> Vec<usize> {
        let parties = crate::parties::of(&*self.host, self.roster, players);
        crate::parties::deal(&parties, usual)
    }

    /// The team of `player`, an index of [`Settings::teams`].
    pub fn team_of(&self, player: PlayerId) -> Option<usize> {
        self.roster.get(player).and_then(|member| member.team)
    }

    /// The participants of `team`, out or not.
    pub fn team(&self, team: usize) -> Vec<PlayerId> {
        self.ids(|member| member.role == Role::Participant && member.team == Some(team))
    }

    /// The name of `player`, as it was when it came.
    pub fn name(&self, player: PlayerId) -> String {
        self.roster
            .get(player)
            .map(|member| member.name.clone())
            .unwrap_or_else(|| format!("#{player}"))
    }

    /// The colour of `player` ([`COLOURS`]): its team's, or by its order among the participants;
    /// the last one for a player who does not play.
    pub fn colour_of(&self, player: PlayerId) -> u32 {
        let index = match self.team_of(player) {
            Some(team) => Some(team),
            None => self
                .participants()
                .iter()
                .position(|&other| other == player),
        };
        index.map_or(COLOURS[COLOURS.len() - 1], |index| {
            COLOURS[index % COLOURS.len()]
        })
    }

    /// The ticks since the round started.
    pub fn elapsed_ticks(&self) -> u64 {
        self.roster.elapsed
    }

    /// The time since the round started, in milliseconds.
    pub fn elapsed_ms(&self) -> u64 {
        self.roster.elapsed * 1000 / TICKS_PER_SECOND
    }

    /// Puts `player` out of the round: it becomes a spectator, at once if it is alive, when it
    /// respawns if it is dead. Nothing for a player already out or that does not play.
    pub fn eliminate(&mut self, player: PlayerId) {
        let elapsed = self.roster.elapsed;
        let outs = self.roster.outs;
        let Some(member) = self.roster.get_mut(player) else {
            return;
        };
        if !member.alive() {
            return;
        }
        member.out = Some(outs);
        member.survived = elapsed;
        let (connected, dead) = (member.connected, member.dead);
        self.roster.outs += 1;
        if connected {
            let at = self.settings.spectator_spawn;
            self.host.set_spawn(player, Some(at));
            self.host.show_title(player, "minigame.eliminated", "");
            if !dead {
                crate::kit::make_spectator(self.host, self.settings, player);
            }
        }
    }

    /// Writes `message` in the chat of every connected player.
    pub fn tell_all(&mut self, message: &str) {
        for player in self.connected() {
            self.host.tell(player, message);
        }
    }

    /// Writes a text of the language files in the chat of every connected player.
    pub fn tell_all_lang(&mut self, text: &LangText) {
        for player in self.connected() {
            self.host.tell_lang(player, text);
        }
    }

    /// Shows a title to every connected player.
    pub fn title_all(&mut self, title: &str, subtitle: &str) {
        for player in self.connected() {
            self.host.show_title(player, title, subtitle);
        }
    }

    /// The standings of a round of survival: the participants not out share the first place,
    /// and win; the others follow, the last out first. The score is the seconds survived.
    pub fn survival_standings(&self) -> Vec<Standing> {
        let alive = self.alive();
        let mut standings: Vec<Standing> = alive
            .iter()
            .map(|&player| Standing {
                player,
                placement: 1,
                won: true,
                score: (self.roster.elapsed / TICKS_PER_SECOND) as i64,
                time_ms: None,
            })
            .collect();
        let mut out: Vec<&Member> = self
            .roster
            .members
            .iter()
            .filter(|member| member.role == Role::Participant && member.out.is_some())
            .collect();
        out.sort_by_key(|member| std::cmp::Reverse(member.out));
        let first = if alive.is_empty() { 1 } else { 2 };
        for (rank, member) in out.into_iter().enumerate() {
            standings.push(Standing {
                player: member.id,
                placement: first + rank as u32,
                won: false,
                score: (member.survived / TICKS_PER_SECOND) as i64,
                time_ms: None,
            });
        }
        standings
    }

    /// The standings of a round of teams scored `scores` (an entry per team of
    /// [`Settings::teams`]): the players of the best team share the first place and win (of
    /// every team tied for it), the next team the second, and so on. A player's score is its
    /// team's.
    pub fn team_standings(&self, scores: &[i64]) -> Vec<Standing> {
        let mut standings = Vec::new();
        for member in &self.roster.members {
            let Some(team) = member.team.filter(|_| member.role == Role::Participant) else {
                continue;
            };
            let score = scores.get(team).copied().unwrap_or(0);
            let placement = 1 + scores.iter().filter(|&&other| other > score).count() as u32;
            standings.push(Standing {
                player: member.id,
                placement,
                won: placement == 1,
                score,
                time_ms: None,
            });
        }
        standings.sort_by_key(|standing| standing.placement);
        standings
    }

    fn ids(&self, keep: impl Fn(&Member) -> bool) -> Vec<PlayerId> {
        self.roster
            .members
            .iter()
            .filter(|member| keep(member))
            .map(|member| member.id)
            .collect()
    }
}

/// A mini-game: what happens in its round. The kit runs the rest: the waiting and its
/// countdown, the teams, the spectators, the side panel, the podium, the results sent to the
/// hub and the way back to the lobby. Its value is the state of the round, saved with the
/// kit's.
pub trait Game: Serialize + DeserializeOwned + Sized + 'static {
    /// Registers what the game handles beyond what the kit does (the kit registers the
    /// players, the network, a tick each tick and `/lobby`), sets the world's rules, and
    /// returns the game's first value. Called by `init` in the server only.
    fn setup(reg: &mut Registry) -> Self;

    /// How the round is run; asked when the kit is made, after a reload, and each time an option
    /// of the rules changes, then passed through [`settings_with`](Game::settings_with).
    fn settings(&self) -> Settings;

    /// The options of the rules the players of the waiting room choose, after the one every game
    /// has, Match (a single round, the best of 3 or of 5, which the kit plays itself; none for a
    /// game without series, [`has_series`](Game::has_series)). The game reads them with
    /// [`Ctx::option`]. Asked when the kit is made and after a reload; none by default.
    fn options(&self) -> Vec<GameOption> {
        Vec::new()
    }

    /// Whether the waiting room offers Match, the series of the best of 3 or of 5. True by
    /// default; a game played in single rounds only (Bed Wars, whose round is long) says false:
    /// it has no Match, `ctx.option("match")` is empty, and every round is a single one.
    fn has_series(&self) -> bool {
        true
    }

    /// The settings of [`settings`](Game::settings) with what the options chosen decide:
    /// `choices` is each option's id and its choice (read with [`options::choice`]). Bed Wars
    /// takes 8 players at most played one per team, 16 two or four per team. The kit asks it
    /// whenever the choices change, and refuses a choice whose `max_players` is below the
    /// players waiting (the bots aside, which it takes away); the arrivals, the countdown, the
    /// bots and the side panel follow what it returns. `settings` unchanged by default.
    ///
    /// [`options::choice`]: crate::options::choice
    fn settings_with(&self, settings: Settings, choices: &[(String, String)]) -> Settings {
        let _ = choices;
        settings
    }

    /// The intro of a round begins ([`Settings::intro_secs`]): the teams are made and the
    /// participants held at the waiting spawn, before the first shot of the intro's camera
    /// ([`Game::intro_shot`]). Lay what that camera shows, when the round changes it (the
    /// Skyway's course of a new month, Bed Wars's map). The kit asks for
    /// [`settings_with`](Game::settings_with) again after it, so that the intro shows what it
    /// laid. Nothing by default; without an intro, `on_start` alone.
    fn on_intro(&mut self, ctx: &mut Ctx) {
        let _ = ctx;
    }

    /// The round starts: the teams are made, every participant is healed, fed, emptied and
    /// still in the idle mode at the waiting spawn. Put them in place and give them their
    /// tools.
    fn on_start(&mut self, ctx: &mut Ctx);

    /// Each tick of the round.
    fn on_tick(&mut self, ctx: &mut Ctx) {
        let _ = ctx;
    }

    /// A participant not out died, killed by `killer` if a player did. By default it is out
    /// ([`Ctx::eliminate`]).
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        let _ = killer;
        ctx.eliminate(player);
    }

    /// A participant not out respawned (where its spawn is).
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let _ = (ctx, player);
    }

    /// Where the compass of return ([`Settings::return_compass`]) takes `player`, a participant
    /// in play who used it: the waiting spawn by default. `None` leaves it where it is.
    fn return_point(&self, ctx: &Ctx, player: PlayerId) -> Option<Vec3> {
        let _ = player;
        Some(ctx.settings().waiting_spawn)
    }

    /// A participant left during the round; it is out already.
    fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let _ = (ctx, player);
    }

    /// Whether the round is over: checked after each hook of the round. The kit also ends it
    /// once no participant is left.
    fn is_over(&self, ctx: &Ctx) -> bool;

    /// The standings of the round, once it is over. A participant left out is put last.
    fn results(&self, ctx: &Ctx) -> Vec<Standing>;

    /// The lines of the side panel of `viewer` during the round (at most 15 of 40
    /// characters). By default the players left, the teams' and the time.
    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        crate::sidebar::default_playing(ctx, viewer)
    }

    /// The bar at the top of the screen of `viewer` during the round, each tick; none hides it.
    /// By default the time, and the players (without teams, up to 6 of them; past them the
    /// players left) or the players left of each team ([`crate::hud::default_hud`]).
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        crate::hud::default_hud(ctx, viewer)
    }

    /// Whether `player` is in play now: a camera may follow it, and a player not in play watches
    /// (`client::set_spectating`), its camera following one of those in play, or flying free.
    /// Asked each tick of the round, for every connected player. By default a participant not
    /// out ([`Ctx::is_alive`]); a game whose players wait out a part of the round in a gallery
    /// (The Cage) says they are not in play meanwhile.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player)
    }

    /// What the camera shows while the intro card does, asked each tick of the intro: by
    /// default half a turn about the stage ([`Settings::stage`]), from a little past its sides
    /// and above; a path through the round's way (The Maze), or none to leave the players their
    /// eyes.
    fn intro_shot(&self, ctx: &Ctx) -> Option<CameraSubject> {
        let settings = ctx.settings();
        let radius = settings.stage_radius.max(4.0);
        Some(CameraSubject::Orbit(CameraOrbit {
            centre: settings.stage,
            radius: radius * 1.25,
            height: radius * 0.6,
        }))
    }

    /// The colour of `player` in the results, the replay and the camera's list of players: a
    /// game that deals its own teams (Bed Wars, eight of them) gives its team's, past the six
    /// colours of [`Ctx::colour_of`]. None by default: [`Ctx::colour_of`]'s.
    fn colour(&self, ctx: &Ctx, player: PlayerId) -> Option<u32> {
        let _ = (ctx, player);
        None
    }

    /// How the line of `standing` reads in the results. By default its time when it has one,
    /// else its score.
    fn result_line(&self, ctx: &Ctx, standing: &Standing) -> ResultLine {
        let _ = ctx;
        crate::hud::default_result_line(standing)
    }

    /// How the round ended for `viewer`, as its results say it; none, by default, for the kit's
    /// own: a victory for a winner, a draw when nobody won, else a defeat, and over for a player
    /// who did not play. A game of a team against the world (all won or all lost) says a defeat
    /// when the world won.
    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        let _ = (ctx, viewer);
        None
    }

    /// What the game counted of the round of the player of `standing`, by name (`kills`,
    /// `walls`): the hub reads it for its trophies and its challenges. At most 8, each named with
    /// 1 to 32 of `a-z` and `_`; none by default.
    fn stats(&self, ctx: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let _ = (ctx, standing);
        Vec::new()
    }

    /// The players chose to play again: the instance waits for its next round, with them. Put
    /// the map back as the round found it, and forget what the round kept that `on_start` does
    /// not set again. The roster is the players who stay, waiting; nothing by default.
    fn reset(&mut self, ctx: &mut Ctx) {
        let _ = ctx;
    }

    /// A player broke a block; with `reg.on_blocks()` in [`setup`](Game::setup).
    fn on_block_broken(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let _ = (ctx, event);
    }

    /// A player placed a block; with `reg.on_blocks()` in [`setup`](Game::setup).
    fn on_block_placed(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let _ = (ctx, event);
    }

    /// How the hub took a ghost of [`Host::save_ghost`](crate::Host::save_ghost) for `account`
    /// on `course`. Nothing by default.
    fn on_ghost_saved(
        &mut self,
        ctx: &mut Ctx,
        course: &str,
        account: &str,
        saved: Result<SavedGhost, String>,
    ) {
        let _ = (ctx, course, account, saved);
    }

    /// The ghost [`Host::load_ghost`](crate::Host::load_ghost) asked for under the number
    /// `request`, held by the server now: none when the hub has no such run. Nothing by default.
    fn on_ghost_loaded(
        &mut self,
        ctx: &mut Ctx,
        request: u64,
        ghost: Result<Option<LoadedGhost>, String>,
    ) {
        let _ = (ctx, request, ghost);
    }

    /// Whether the game plays with bots: its waiting room then has the option Bots (none, as
    /// many as the game needs, as many as it takes), and [`bot_tick`](Game::bot_tick) moves them.
    /// False by default: a game whose bots do nothing does not offer them.
    fn has_bots(&self) -> bool {
        false
    }

    /// Each tick of the round, for each bot not out and alive, after [`on_tick`](Game::on_tick):
    /// give it its orders ([`Host::order_bot`](crate::Host::order_bot)), kept until the next.
    /// The kit stands still the bots out of play. Nothing by default.
    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let _ = (ctx, bot);
    }

    /// A command the game registered in [`setup`](Game::setup).
    fn command(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
        args: &[String],
        player: PlayerId,
    ) -> Result<String, String> {
        let _ = (ctx, args, player);
        Err(crate::sidebar::lang("minigame.command.nothing", &[name]))
    }
}
