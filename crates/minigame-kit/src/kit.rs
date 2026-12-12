//! The round of a mini-game, from the waiting to the way back to the lobby, or to the next
//! round: [`MiniGame`].

use rustcraft_habitants::{MoodEvent, Trigger};
use rustcraft_modapi::client::{
    lang, CameraShot, CameraSubject, Replay as ReplayView, ResultRow, RoundHud, RoundIntro,
    RoundResults, RoundSeries, SeriesSide as SeriesSideView, Verdict, WaitingOption, WaitingPlayer,
    WaitingRoom, WatchedPlayer,
};
use rustcraft_modapi::network::{
    Credit, GameResult, LoadedGhost, Phase as NetworkPhase, QueueOutcome, RoundStat, SavedGhost,
};
use rustcraft_modapi::{BlockEvent, ItemUseEvent, PlayerId};
use serde::{Deserialize, Serialize};

use crate::game::{
    Ctx, Game, Member, Phase, Role, Roster, Settings, Standing, RETURN_COMPASS_COOLDOWN_TICKS,
    RETURN_COMPASS_SLOT, TICKS_PER_SECOND,
};
use crate::host::Host;
use crate::options::{self, GameOption, Series, SeriesSide, SideKey, MATCH};
use crate::sidebar;
use crate::sidebar::lang as answer;

pub mod bots;
pub mod habitants;
pub mod speech;

/// `/seats <off|min|max>`, an operator's command: the option Bots, as `/option bots` (the
/// server's tests of the network packs set it so).
pub const SEATS: &str = "seats";

/// `/replayed`: the player saw enough of the replay of the end (`Replay`), or takes it back.
pub const REPLAYED: &str = "replayed";

/// The ticks before a player the hub could not send to a lobby is asked for again.
pub const LOBBY_RETRY_TICKS: u64 = 5 * TICKS_PER_SECOND;

/// The countdown, in seconds, once every participant said it is ready (`/start`).
pub const READY_COUNTDOWN_SECS: u32 = 3;

/// The ticks the start (the 0 of the intro's countdown) stays on the screen once the round runs.
pub const GO_TICKS: u64 = TICKS_PER_SECOND;

/// How old the moment of a death may be at the end of the round to be the one replayed.
pub const MOMENT_FRESH_TICKS: u64 = 2 * TICKS_PER_SECOND;
/// The speed of the replay of the end: half the speed of the round.
pub const REPLAY_SPEED: f32 = 0.5;
/// How many times the replay of the end plays, unless every player said it saw enough first
/// (`/replayed`).
pub const REPLAY_PASSES: u8 = 3;
/// How long after the death it replays the window of the replay goes on, in ticks: the fall
/// of the one who died.
pub const REPLAY_TAIL_TICKS: u64 = TICKS_PER_SECOND;

/// The beats of the intro's countdown: 3, 2, 1 over its last seconds.
const INTRO_BEATS: u64 = 3;

/// How long the results of a round of a series show before its next round, in seconds, after
/// the shots of the camera (the replay, the winners).
pub const SERIES_RESULTS_SECS: u32 = 5;

/// The kit's part of the state, saved with the game's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KitState {
    pub phase: Phase,
    pub roster: Roster,
    /// The standings of the round, once it is over.
    pub standings: Vec<Standing>,
    /// Whether the results of this round went to the hub.
    pub reported: bool,
    /// The tick of the last call of [`MiniGame::tick`].
    pub last_now: Option<u64>,
    /// The players to send to the lobby again, with the ticks left before it.
    pub lobby_retries: Vec<(PlayerId, u64)>,
    /// The participants who said they are ready (`/start`), while the players gather.
    pub ready: Vec<PlayerId>,
    /// Whether the countdown that runs is the one of a unanimous vote.
    pub voted: bool,
    /// The rounds this instance played before this one.
    pub round: u32,
    /// The players who chose to play again (`/again`), while the results show.
    pub again: Vec<PlayerId>,
    /// The players sent to the lobby, still connected: not waited for to play again.
    pub leaving: Vec<PlayerId>,
    /// The shards the hub credited for the round, by account.
    pub credits: Vec<(String, u32)>,
    /// The moment of the last death, kept for the replay of the end ([`Settings::replay_secs`]).
    #[serde(default)]
    pub moment: Option<Moment>,
    /// The replay of the end, while it plays.
    #[serde(default)]
    pub replay: Option<Replay>,
    /// The choice of each option of the rules, by id ([`Game::options`], and Match).
    #[serde(default)]
    pub options: Vec<(String, String)>,
    /// The series of rounds being played, from the intro of its first round to the end of the
    /// results of its last; none for a single round.
    #[serde(default)]
    pub series: Option<Series>,
    /// The ticks the results of this round show in all ([`Phase::Ending`] counts them down).
    #[serde(default)]
    pub ending_ticks: u64,
    /// The habitants among the bots, on the official network
    /// (`docs/reference/architecture/habitants.md`).
    #[serde(default)]
    pub habitants: habitants::Habitants,
    /// The ticks the waiting room still waits for people while bots are in it
    /// ([`Settings::people_wait_secs`] from the last player who came).
    #[serde(default)]
    pub people_wait: u64,
}

/// A moment of a round its replay may show: its tick, and the players the replay shows first
/// (the one who died and its killer, or the winners).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    pub at: u64,
    pub focus: Vec<PlayerId>,
}

/// The replay of the end: the window of the round it plays again, in ticks of the world
/// (`Host::now`), the players it shows first, how long a pass lasts in ticks of the end, the
/// players who said they saw enough (`/replayed`), and the tick of the end it stopped at, if
/// it did. Each client plays again what it saw itself over the window (`client::set_replay`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Replay {
    pub start: u64,
    pub end: u64,
    pub focus: Vec<PlayerId>,
    pub pass_ticks: u64,
    #[serde(default)]
    pub seen: Vec<PlayerId>,
    #[serde(default)]
    pub over_at: Option<u64>,
}

impl Replay {
    /// The ticks of the end the replay plays at most: its passes.
    pub fn ticks(&self) -> u64 {
        self.pass_ticks * u64::from(REPLAY_PASSES)
    }

    /// The ticks of the end it plays: until it stopped, else its passes.
    pub fn played_ticks(&self) -> u64 {
        self.over_at.unwrap_or_else(|| self.ticks())
    }
}

impl Default for KitState {
    fn default() -> Self {
        Self {
            phase: Phase::Waiting { countdown: None },
            roster: Roster::default(),
            standings: Vec::new(),
            reported: false,
            last_now: None,
            lobby_retries: Vec::new(),
            ready: Vec::new(),
            voted: false,
            round: 0,
            again: Vec::new(),
            leaving: Vec::new(),
            credits: Vec::new(),
            moment: None,
            replay: None,
            options: Vec::new(),
            series: None,
            ending_ticks: 0,
            habitants: Default::default(),
            people_wait: 0,
        }
    }
}

/// A round of the game `G`: the kit's state and the game's. Every event of the server goes to
/// one of its methods, with the [`Host`]; in a mod, `rustcraft_modapi::gameplay!(MiniGame<G>)`
/// does it all.
pub struct MiniGame<G: Game> {
    game: G,
    state: KitState,
    settings: Settings,
    /// The options of the rules: Match, then the game's.
    options: Vec<GameOption>,
    /// The side panel last sent to each player: the same one is not sent again.
    shown: Vec<(PlayerId, Vec<String>)>,
    /// The waiting room and its options last sent to each player, likewise; none once taken
    /// away.
    rooms: Vec<(PlayerId, Option<RoomShown>)>,
    /// The intro card, the bar at the top and the results last sent to each player, likewise.
    intros: Vec<(PlayerId, Option<RoundIntro>)>,
    huds: Vec<(PlayerId, Option<RoundHud>)>,
    results: Vec<(PlayerId, Option<RoundResults>)>,
    series: Vec<(PlayerId, Option<RoundSeries>)>,
    /// The players each player who watches may follow, likewise.
    spectating: Vec<(PlayerId, Option<Vec<WatchedPlayer>>)>,
    /// The shot of the camera each player plays, likewise.
    shots: Vec<(PlayerId, Option<CameraShot>)>,
    /// The replay each player plays, likewise.
    replays: Vec<(PlayerId, Option<ReplayView>)>,
    /// The tick of the round each player last used the compass of return at.
    compass_used: Vec<(PlayerId, u64)>,
}

/// A waiting room as a player was sent it, with its options.
type RoomShown = (WaitingRoom, Vec<WaitingOption>);

impl<G: Game> MiniGame<G> {
    /// The kit around `game`, waiting for players.
    pub fn new(game: G) -> Self {
        let options = options_of(&game);
        let state = KitState {
            options: chosen(&options, &[]),
            ..Default::default()
        };
        let settings = game.settings_with(game.settings(), &state.options);
        Self {
            game,
            state,
            settings,
            options,
            shown: Vec::new(),
            rooms: Vec::new(),
            intros: Vec::new(),
            huds: Vec::new(),
            results: Vec::new(),
            series: Vec::new(),
            spectating: Vec::new(),
            shots: Vec::new(),
            replays: Vec::new(),
            compass_used: Vec::new(),
        }
    }

    pub fn game(&self) -> &G {
        &self.game
    }

    pub fn game_mut(&mut self) -> &mut G {
        &mut self.game
    }

    pub fn state(&self) -> &KitState {
        &self.state
    }

    pub fn phase(&self) -> Phase {
        self.state.phase
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The kit's state and the game's, as bytes, for `save-state`.
    pub fn save(&self) -> Vec<u8> {
        rustcraft_modapi::state::to_bytes(&(&self.state, &self.game))
    }

    /// Takes back what [`save`](MiniGame::save) returned; bytes of another layout are dropped
    /// (with a warning in the log), and the round goes on from where it was.
    pub fn load(&mut self, bytes: &[u8]) {
        if let Some((state, game)) = rustcraft_modapi::state::from_bytes::<(KitState, G)>(bytes) {
            self.state = state;
            self.game = game;
            self.options = options_of(&self.game);
            self.state.options = chosen(&self.options, &self.state.options);
            self.settings = self
                .game
                .settings_with(self.game.settings(), &self.state.options);
            self.shown.clear();
            self.rooms.clear();
            self.intros.clear();
            self.huds.clear();
            self.results.clear();
            self.series.clear();
            self.spectating.clear();
            self.shots.clear();
        }
    }

    /// The game and a [`Ctx`] on the rest.
    fn parts<'a>(&'a mut self, host: &'a mut dyn Host) -> (&'a mut G, Ctx<'a>) {
        let ctx = Ctx {
            host,
            roster: &mut self.state.roster,
            settings: &self.settings,
            phase: self.state.phase,
            now: self.state.last_now.unwrap_or(0),
            options: &self.state.options,
        };
        (&mut self.game, ctx)
    }

    /// The connected participants.
    fn gathered(&self) -> Vec<PlayerId> {
        self.state
            .roster
            .members
            .iter()
            .filter(|member| member.connected && member.role == Role::Participant)
            .map(|member| member.id)
            .collect()
    }

    fn connected(&self) -> Vec<PlayerId> {
        self.state
            .roster
            .members
            .iter()
            .filter(|member| member.connected)
            .map(|member| member.id)
            .collect()
    }

    /// Adds `player` to the roster, or marks it connected again.
    fn arrive(&mut self, host: &mut dyn Host, player: PlayerId, role: Role) {
        let name = host.name(player).unwrap_or_else(|| format!("#{player}"));
        let account = host.account(player);
        match self.state.roster.get_mut(player) {
            Some(member) => {
                member.connected = true;
                member.dead = false;
                member.name = name;
                if account.is_some() {
                    member.account = account;
                }
            }
            None => self.state.roster.members.push(Member {
                id: player,
                name,
                account,
                role,
                team: None,
                connected: true,
                out: None,
                survived: 0,
                dead: false,
                bot: false,
                mind: Default::default(),
                temper: None,
            }),
        }
    }

    /// `player` is in the world.
    pub fn player_joined(&mut self, host: &mut dyn Host, player: PlayerId) {
        match self.state.phase {
            Phase::Waiting { .. } => {
                if self.gathered().len() >= self.settings.max_players as usize
                    && !self.make_room(host)
                {
                    self.arrive(host, player, Role::Spectator);
                    make_spectator(host, &self.settings, player);
                    host.tell_lang(player, &lang("minigame.chat.full", &[]));
                    self.send_to_lobby(host, player);
                    return;
                }
                self.arrive(host, player, Role::Participant);
                if !self.is_bot(player) {
                    // its friends may follow it: the bots wait for them
                    self.state.people_wait =
                        u64::from(self.settings.people_wait_secs) * TICKS_PER_SECOND;
                }
                let at = self.settings.waiting_spawn;
                reset(host, &self.settings, player);
                host.teleport(player, at);
                host.set_spawn(player, Some(at));
                self.update_countdown(host);
                self.tell_phase(host);
            }
            Phase::Intro { .. } | Phase::Playing => {
                self.arrive(host, player, Role::Spectator);
                make_spectator(host, &self.settings, player);
                host.show_title(player, "minigame.spectating", "");
                self.tell_phase(host);
            }
            Phase::Ending { .. } | Phase::Closed => {
                self.arrive(host, player, Role::Spectator);
                make_spectator(host, &self.settings, player);
                self.send_to_lobby(host, player);
            }
        }
    }

    /// `player` left.
    pub fn player_left(&mut self, host: &mut dyn Host, player: PlayerId) {
        self.shown.retain(|(id, _)| *id != player);
        self.rooms.retain(|(id, _)| *id != player);
        self.intros.retain(|(id, _)| *id != player);
        self.huds.retain(|(id, _)| *id != player);
        self.results.retain(|(id, _)| *id != player);
        self.series.retain(|(id, _)| *id != player);
        self.spectating.retain(|(id, _)| *id != player);
        self.shots.retain(|(id, _)| *id != player);
        self.state.ready.retain(|&id| id != player);
        self.state.again.retain(|&id| id != player);
        self.state.leaving.retain(|&id| id != player);
        self.state.lobby_retries.retain(|(id, _)| *id != player);
        let Some(member) = self.state.roster.get_mut(player) else {
            return;
        };
        member.connected = false;
        member.dead = false;
        match self.state.phase {
            Phase::Waiting { .. } => {
                self.state
                    .roster
                    .members
                    .retain(|member| member.id != player);
                self.update_countdown(host);
                self.tell_phase(host);
            }
            Phase::Intro { .. } => {
                // out before the game started: the game is not told
                if member.alive() {
                    let (_, mut ctx) = self.parts(host);
                    ctx.eliminate(player);
                }
                self.tell_phase(host);
            }
            Phase::Playing => {
                let alive = member.alive();
                if alive {
                    let (game, mut ctx) = self.parts(host);
                    ctx.eliminate(player);
                    game.on_leave(&mut ctx, player);
                }
                self.tell_phase(host);
                self.check_over(host);
            }
            Phase::Ending { .. } | Phase::Closed => {}
        }
    }

    /// `player` died, killed by `killer` if a player did.
    pub fn player_died(&mut self, host: &mut dyn Host, player: PlayerId, killer: Option<PlayerId>) {
        let Some(member) = self.state.roster.get_mut(player) else {
            return;
        };
        member.dead = true;
        if self.state.phase == Phase::Playing && member.alive() {
            // a death of no one's doing is a silly one: a fall, the void
            let death = match killer {
                Some(_) => MoodEvent::Died,
                None => MoodEvent::DiedStupidly,
            };
            self.feel(player, death);
            let name_of = |player: PlayerId| self.state.roster.get(player).map(|m| m.name.clone());
            let (victim, by) = (name_of(player), killer.and_then(name_of));
            match killer {
                Some(_) => self.react(player, Trigger::Death, by.as_deref()),
                None => self.react(player, Trigger::StupidDeath, None),
            };
            if let Some(killer) = killer.filter(|&killer| killer != player) {
                self.feel(killer, MoodEvent::Killed);
                self.react(killer, Trigger::Kill, victim.as_deref());
            }
            self.keep_moment(std::iter::once(player).chain(killer).collect());
            let (game, mut ctx) = self.parts(host);
            game.on_death(&mut ctx, player, killer);
            self.check_over(host);
        }
    }

    /// `player` came back to life.
    pub fn player_respawned(&mut self, host: &mut dyn Host, player: PlayerId) {
        let Some(member) = self.state.roster.get_mut(player) else {
            return;
        };
        member.dead = false;
        let alive = member.alive();
        match self.state.phase {
            Phase::Waiting { .. } | Phase::Intro { .. } if alive => {
                let at = self.settings.waiting_spawn;
                reset(host, &self.settings, player);
                host.teleport(player, at);
            }
            Phase::Playing if alive => {
                let (game, mut ctx) = self.parts(host);
                game.on_respawn(&mut ctx, player);
                self.check_over(host);
                self.keep_compasses(host);
            }
            Phase::Waiting { .. }
            | Phase::Intro { .. }
            | Phase::Playing
            | Phase::Ending { .. }
            | Phase::Closed => {
                make_spectator(host, &self.settings, player);
            }
        }
    }

    /// A tick of the server, `now`: the countdown, the intro, the round, the results, the side
    /// panels and the views of the round.
    pub fn tick(&mut self, host: &mut dyn Host, now: u64) {
        let delta = match self.state.last_now {
            Some(last) if now > last => (now - last).min(10 * TICKS_PER_SECOND),
            _ => 1,
        };
        self.state.last_now = Some(now);
        self.sync_bots(host);
        self.live_habitants(host);
        self.report_habitants(host);
        if matches!(self.state.phase, Phase::Waiting { .. }) {
            self.state.people_wait = self.state.people_wait.saturating_sub(delta);
        }
        match self.state.phase {
            Phase::Waiting {
                countdown: Some(left),
            } => {
                let rest = left.saturating_sub(delta);
                let (before, after) = (
                    left.div_ceil(TICKS_PER_SECOND),
                    rest.div_ceil(TICKS_PER_SECOND),
                );
                // the intro has its own 3, 2, 1
                let beat = after == 10 || (after <= 5 && self.settings.intro_secs == 0);
                if after != before && beat && after > 0 {
                    for player in self.gathered() {
                        host.show_title(player, &after.to_string(), "minigame.starting");
                    }
                }
                if rest == 0 {
                    self.begin(host);
                } else {
                    self.state.phase = Phase::Waiting {
                        countdown: Some(rest),
                    };
                }
            }
            Phase::Waiting { countdown: None } => {}
            Phase::Intro { left } => {
                let rest = left.saturating_sub(delta);
                if rest == 0 {
                    self.start(host);
                } else {
                    self.state.phase = Phase::Intro { left: rest };
                }
            }
            Phase::Playing => {
                self.state.roster.elapsed += delta;
                let (game, mut ctx) = self.parts(host);
                game.on_tick(&mut ctx);
                self.check_over(host);
                self.keep_compasses(host);
            }
            Phase::Ending { left } => {
                let mut rest = left.saturating_sub(delta);
                let ending = self.state.ending_ticks.max(1);
                // every player saw enough of the replay: the rest of its passes is skipped
                let voters = self.replay_voters();
                if let Some(replay) = &mut self.state.replay {
                    let elapsed = ending.saturating_sub(rest);
                    let all_saw = !voters.is_empty()
                        && voters.iter().all(|player| replay.seen.contains(player));
                    if replay.over_at.is_none() && elapsed < replay.ticks() && all_saw {
                        let skipped = replay.ticks() - elapsed;
                        replay.over_at = Some(elapsed);
                        let skipped = skipped.min(rest.saturating_sub(1));
                        rest -= skipped;
                        self.state.ending_ticks = ending - skipped;
                    }
                }
                if self.series_goes_on() && self.end_series_if_deserted() {
                    // the last results of the series: as long as those of a single round
                    let more = self.full_ending_ticks().saturating_sub(rest);
                    self.state.ending_ticks += more;
                    rest += more;
                }
                if self.series_goes_on() {
                    if rest == 0 {
                        self.next_in_series(host);
                    } else {
                        self.state.phase = Phase::Ending { left: rest };
                    }
                } else if rest == 0 || self.everyone_chose() {
                    self.close(host);
                } else {
                    self.state.phase = Phase::Ending { left: rest };
                }
            }
            Phase::Closed => {}
        }
        let mut due = Vec::new();
        self.state.lobby_retries.retain_mut(|(player, left)| {
            *left = left.saturating_sub(delta);
            if *left == 0 {
                due.push(*player);
            }
            *left > 0
        });
        for player in due {
            self.send_to_lobby(host, player);
        }
        self.drive_bots(host);
        self.refresh_sidebars(host);
        self.refresh_waiting_rooms(host);
        self.refresh_ceremony(host);
    }

    /// Whether every player waiting said it is ready, and there are enough participants to
    /// play: one per team, and two when the game asks for two or more (one for a game that can be
    /// played alone). On the bench one is enough, whatever the game: its author tries it alone.
    /// The bots are not asked: the players choose when they play, never the bots alone.
    fn unanimous(&self, bench: bool) -> bool {
        let gathered = self.gathered();
        let least = if bench {
            1
        } else {
            let least = (self.settings.min_players as usize).clamp(1, 2);
            self.settings.teams.len().max(least)
        };
        let mut people = gathered
            .iter()
            .filter(|&&player| !self.is_bot(player))
            .peekable();
        gathered.len() >= least
            && people.peek().is_some()
            && people.all(|player| self.state.ready.contains(player))
    }

    /// The ticks the countdown runs at least: while bots wait among the players, the time left
    /// to wait for people after the last player came ([`Settings::people_wait_secs`]).
    fn people_wait_left(&self) -> u64 {
        let bots = self.gathered().iter().any(|&player| self.is_bot(player));
        if bots {
            self.state.people_wait
        } else {
            0
        }
    }

    /// Starts the countdown once there are enough players, stops it when there are no longer,
    /// and shortens it once the round is full, though never under the wait for people while
    /// bots are there ([`Self::people_wait_left`]). Once every player is ready, the countdown
    /// is of [`READY_COUNTDOWN_SECS`], even with fewer than `min_players`; when that is no longer
    /// so, the usual rules apply again from the start.
    fn update_countdown(&mut self, host: &mut dyn Host) {
        let Phase::Waiting { countdown } = self.state.phase else {
            return;
        };
        if self.unanimous(host.bench()) {
            let ready = u64::from(READY_COUNTDOWN_SECS) * TICKS_PER_SECOND;
            if !self.state.voted {
                for player in self.gathered() {
                    let secs = READY_COUNTDOWN_SECS.to_string();
                    host.tell_lang(player, &lang("minigame.chat.all_ready", &[&secs]));
                }
            }
            self.state.voted = true;
            self.state.phase = Phase::Waiting {
                countdown: Some(countdown.map_or(ready, |left| left.min(ready)).max(1)),
            };
            return;
        }
        let running = countdown.is_some();
        // the countdown of the vote does not go on under the usual rules
        let countdown = if std::mem::take(&mut self.state.voted) {
            None
        } else {
            countdown
        };
        let count = self.gathered().len();
        let countdown = if count < self.settings.min_players as usize {
            if running {
                for player in self.gathered() {
                    host.show_title(player, "minigame.cancelled", "");
                }
            }
            None
        } else {
            // never longer than the usual countdown, once the wait for people no longer holds
            let usual = u64::from(self.settings.countdown_secs) * TICKS_PER_SECOND;
            let mut left = countdown.unwrap_or(usual).min(usual);
            if count >= self.settings.max_players as usize {
                left = left.min(u64::from(self.settings.full_countdown_secs) * TICKS_PER_SECOND);
            }
            // the bots fill the room at once: the people following a player still have time
            let left = left.max(self.people_wait_left()).max(1);
            if countdown.is_none() {
                let secs = left.div_ceil(TICKS_PER_SECOND).to_string();
                for player in self.gathered() {
                    host.tell_lang(player, &lang("minigame.chat.starts_in", &[&secs]));
                }
            }
            Some(left)
        };
        self.state.phase = Phase::Waiting { countdown };
    }

    /// Tells the hub the phase, with the players now.
    fn tell_phase(&mut self, host: &mut dyn Host) {
        let phase = match self.state.phase {
            Phase::Waiting { .. } => NetworkPhase::Waiting,
            Phase::Intro { .. } | Phase::Playing => NetworkPhase::Playing,
            Phase::Ending { .. } | Phase::Closed => NetworkPhase::Ending,
        };
        // off the network it is `unavailable`, and the hub logs its own failures
        let _ = host.set_phase(phase, self.settings.max_players);
    }

    /// The countdown is over: the teams are made, and told to the server, whose players of a
    /// team do not hurt each other; the players are held at the waiting spawn while the intro
    /// card shows, then the round starts. Without an intro, it starts at once.
    fn begin(&mut self, host: &mut dyn Host) {
        let players = self.gathered();
        let next_in_series = self.state.series.is_some();
        if players.len() < self.settings.min_players as usize
            && !self.unanimous(host.bench())
            && !next_in_series
        {
            self.state.phase = Phase::Waiting { countdown: None };
            return;
        }
        self.state.ready.clear();
        self.state.voted = false;
        self.state.people_wait = 0;
        let teams = self.settings.teams.len();
        // a group of the network plays in one team
        let parties = crate::parties::of(&*host, &self.state.roster, &players);
        let usual: Vec<usize> = (0..players.len()).map(|i| i % teams.max(1)).collect();
        let dealt = crate::parties::deal(&parties, &usual);
        let at = self.settings.waiting_spawn;
        for (index, &player) in players.iter().enumerate() {
            // in a series, each player keeps the team of its side
            let kept = self.state.series.as_ref().and_then(|series| {
                let side = series.side_of(player)?;
                match series.sides[side].key {
                    SideKey::Team(team) => Some(team),
                    SideKey::Player(_) => None,
                }
            });
            if let Some(member) = self.state.roster.get_mut(player) {
                member.team = (teams > 0).then(|| kept.unwrap_or(dealt[index]));
                member.out = None;
                member.survived = 0;
                member.mind = Default::default();
                let team = member.team.map(|team| self.settings.teams[team].as_str());
                host.set_team(player, team);
            }
            reset(host, &self.settings, player);
            host.teleport(player, at);
        }
        self.state.roster.elapsed = 0;
        self.state.roster.outs = 0;
        self.tune_habitants(host);
        if !next_in_series {
            self.open_series(host);
        }
        self.state.moment = None;
        self.state.replay = None;
        let intro = u64::from(self.settings.intro_secs) * TICKS_PER_SECOND;
        if intro == 0 {
            for &player in &players {
                host.show_title(player, "minigame.go", "");
            }
            self.start(host);
        } else {
            let (game, mut ctx) = self.parts(host);
            game.on_intro(&mut ctx);
            // what the game laid may change what its intro shows (the map of the round)
            self.settings = self
                .game
                .settings_with(self.game.settings(), &self.state.options);
            self.state.phase = Phase::Intro { left: intro };
            self.tell_phase(host);
        }
    }

    /// The round starts: the game puts the players in place. When every participant left during
    /// the intro, the players there wait again instead.
    fn start(&mut self, host: &mut dyn Host) {
        let (_, ctx) = self.parts(host);
        if ctx.alive().is_empty() {
            let connected = self.connected();
            self.wait_again(host, &connected, false);
            return;
        }
        self.state.phase = Phase::Playing;
        let bots = self.bots();
        for &bot in &bots {
            self.feel(bot, MoodEvent::RoundStarted);
        }
        self.react_some(&bots, Trigger::RoundStart, None);
        self.tell_phase(host);
        let (game, mut ctx) = self.parts(host);
        game.on_start(&mut ctx);
        self.compass_used.clear();
        if self.settings.return_compass.is_some() {
            self.keep_compasses(host);
            let help = lang("minigame.compass.help", &[]);
            for player in self.gathered() {
                host.tell_lang(player, &help);
            }
        }
        self.check_over(host);
    }

    /// Ends the round once the game says it is over, or no participant is left.
    fn check_over(&mut self, host: &mut dyn Host) {
        if self.state.phase != Phase::Playing {
            return;
        }
        let (game, ctx) = self.parts(host);
        let over = ctx.alive().is_empty() || game.is_over(&ctx);
        if over {
            self.end(host);
        }
    }

    /// The round is over: the standings go to the hub, and the results show.
    fn end(&mut self, host: &mut dyn Host) {
        let (game, ctx) = self.parts(host);
        let mut standings = game.results(&ctx);
        let last = standings.iter().map(|s| s.placement).max().unwrap_or(0) + 1;
        for member in &self.state.roster.members {
            if member.role == Role::Participant && !standings.iter().any(|s| s.player == member.id)
            {
                standings.push(Standing {
                    player: member.id,
                    placement: last,
                    won: false,
                    score: 0,
                    time_ms: None,
                });
            }
        }
        standings.sort_by_key(|standing| standing.placement);
        if let Some(series) = &mut self.state.series {
            let winners: Vec<PlayerId> = standings
                .iter()
                .filter(|standing| standing.won)
                .map(|standing| standing.player)
                .collect();
            series.score(&winners);
        }
        self.end_series_if_deserted();
        self.state.standings = standings;
        self.habitants_after_round();
        self.habitants_decide(host);
        self.play_the_replay();
        let full = self.full_ending_ticks();
        let replay = self.state.replay.as_ref().map_or(0, Replay::ticks);
        let shots = replay + u64::from(self.settings.winners_secs) * TICKS_PER_SECOND;
        let results = u64::from(SERIES_RESULTS_SECS) * TICKS_PER_SECOND;
        self.state.ending_ticks = if self.series_goes_on() {
            // short results between two rounds of a series, after the replay and the winners
            shots + results
        } else {
            // the results show at least a while after the replay and the winners
            full.max(shots + results)
        };
        self.state.phase = Phase::Ending {
            left: self.state.ending_ticks,
        };
        if !self.state.reported {
            self.state.reported = true;
            let results = self.results();
            let stats = self.round_stats(host);
            if let Err(why) = host.report_stats(&results, &stats) {
                host.log(&format!("the results were not sent to the hub: {why}"));
            }
        }
        self.tell_phase(host);
        let winners: Vec<String> = self
            .state
            .standings
            .iter()
            .filter(|standing| standing.won)
            .filter_map(|standing| self.state.roster.get(standing.player))
            .map(|member| member.name.clone())
            .collect();
        let headline = match winners.len() {
            0 => lang("minigame.over", &[]),
            _ => lang("minigame.over.winner", &[&winners.join(", ")]),
        };
        let mut podium = Vec::new();
        for standing in &self.state.standings {
            if let Some(member) = self.state.roster.get(standing.player) {
                podium.push(format!(
                    "{}. {} ({})",
                    standing.placement, member.name, standing.score
                ));
            }
        }
        // the verdict shows on the results, which the next tick sends
        for player in self.connected() {
            if let Some(compass) = self.settings.return_compass {
                host.take_item(player, compass, u32::MAX);
            }
            host.set_game_mode(player, self.settings.idle_mode);
            host.set_health(player, 20);
            host.tell_lang(player, &headline);
            for line in &podium {
                host.tell(player, line);
            }
        }
    }

    /// The standings as the hub takes them: the players with an account.
    pub fn results(&self) -> Vec<GameResult> {
        self.state
            .standings
            .iter()
            .filter_map(|standing| {
                let account = self.state.roster.get(standing.player)?.account.clone()?;
                Some(GameResult {
                    account,
                    placement: standing.placement,
                    won: standing.won,
                    score: standing.score,
                    time_ms: standing.time_ms,
                })
            })
            .collect()
    }

    /// What the game counted of the rounds of the players with an account ([`Game::stats`]).
    fn round_stats(&mut self, host: &mut dyn Host) -> Vec<RoundStat> {
        let standings = self.state.standings.clone();
        let (game, ctx) = self.parts(host);
        standings
            .iter()
            .filter_map(|standing| {
                let account = ctx.member(standing.player)?.account.clone()?;
                Some((account, game.stats(&ctx, standing)))
            })
            .flat_map(|(account, stats)| {
                stats.into_iter().map(move |(name, value)| RoundStat {
                    account: account.clone(),
                    name,
                    value,
                })
            })
            .collect()
    }

    /// The players connected who are not on their way to the lobby.
    fn staying(&self) -> Vec<PlayerId> {
        self.connected()
            .into_iter()
            .filter(|player| !self.state.leaving.contains(player))
            .collect()
    }

    /// Whether every player staying chose to play again, while the results show.
    fn everyone_chose(&self) -> bool {
        // the kit's bots choose nothing: they go; a habitant about to choose is waited for
        let staying: Vec<PlayerId> = self
            .staying()
            .into_iter()
            .filter(|&player| !self.is_bot(player))
            .collect();
        let habitants = &self.state.habitants.people;
        !staying.is_empty()
            && staying
                .iter()
                .all(|player| self.state.again.contains(player))
            && habitants.iter().all(|habitant| habitant.again_at.is_none())
    }

    /// The results are over: those who chose to play again wait for the next round here, and
    /// the others go back to the lobby; everyone does when no one chose to.
    fn close(&mut self, host: &mut dyn Host) {
        let mut stayers: Vec<PlayerId> = self
            .staying()
            .into_iter()
            .filter(|player| self.state.again.contains(player))
            .collect();
        // the bots do not play again among themselves
        if stayers.iter().all(|&player| self.is_bot(player)) {
            stayers.clear();
        }
        if stayers.is_empty() {
            self.state.phase = Phase::Closed;
            for player in self.connected() {
                self.send_to_lobby(host, player);
            }
            return;
        }
        for player in self.connected() {
            if !stayers.contains(&player) && !self.state.leaving.contains(&player) {
                self.send_to_lobby(host, player);
            }
        }
        self.state.round += 1;
        let names: Vec<String> = stayers
            .iter()
            .filter_map(|&player| self.state.roster.get(player))
            .map(|member| member.name.clone())
            .collect();
        let line = lang("minigame.chat.again", &[&names.join(", ")]);
        self.wait_again(host, &stayers, true);
        for &player in &stayers {
            host.tell_lang(player, &line);
        }
    }

    /// The instance waits for a round again, with `stayers` as its participants, ready when
    /// `ready` (they chose to play again), and the game puts its map back ([`Game::reset`]).
    /// The players who left are forgotten; the others connected, on their way to the lobby,
    /// watch.
    fn wait_again(&mut self, host: &mut dyn Host, stayers: &[PlayerId], ready: bool) {
        self.state.series = None;
        self.regroup(host, stayers);
        self.state.ready = if ready { stayers.to_vec() } else { Vec::new() };
        self.state.phase = Phase::Waiting { countdown: None };
        self.update_countdown(host);
        self.tell_phase(host);
    }

    /// Makes `stayers` the participants of the next round, back at `waiting_spawn`, and the
    /// game puts its map back ([`Game::reset`]). The players who left are forgotten; the others
    /// connected, on their way to the lobby, watch.
    fn regroup(&mut self, host: &mut dyn Host, stayers: &[PlayerId]) {
        self.state.roster.members.retain(|member| member.connected);
        for member in &mut self.state.roster.members {
            member.role = if stayers.contains(&member.id) {
                Role::Participant
            } else {
                Role::Spectator
            };
            member.team = None;
            member.out = None;
            member.survived = 0;
        }
        self.state.roster.elapsed = 0;
        self.state.roster.outs = 0;
        self.state.standings.clear();
        self.state.reported = false;
        self.state.again.clear();
        self.state
            .leaving
            .retain(|player| !stayers.contains(player));
        self.state.credits.clear();
        self.state.voted = false;
        self.state.ready.clear();
        let at = self.settings.waiting_spawn;
        for &player in stayers {
            host.set_team(player, None);
            reset(host, &self.settings, player);
            host.teleport(player, at);
            host.set_spawn(player, Some(at));
        }
        let (game, mut ctx) = self.parts(host);
        game.reset(&mut ctx);
    }

    /// Opens the series of the round that begins, when Match asks for one: its sides are the
    /// teams just dealt, or the participants.
    fn open_series(&mut self, host: &mut dyn Host) {
        self.state.series = None;
        let best_of = options::best_of(self.option(MATCH));
        if best_of <= 1 {
            return;
        }
        let (_, ctx) = self.parts(host);
        let mut sides: Vec<SeriesSide> = Vec::new();
        for player in ctx.participants() {
            let key = match ctx.team_of(player) {
                Some(team) => SideKey::Team(team),
                None => SideKey::Player(player),
            };
            match sides.iter_mut().find(|side| side.key == key) {
                Some(side) => side.players.push(player),
                None => sides.push(SeriesSide {
                    key,
                    label: match key {
                        SideKey::Team(team) => ctx.settings().teams[team].clone(),
                        SideKey::Player(_) => ctx.name(player),
                    },
                    colour: ctx.colour_of(player),
                    players: vec![player],
                    wins: 0,
                }),
            }
        }
        self.state.series = Some(Series::new(best_of, sides));
    }

    /// The choice of the option `id`.
    fn option(&self, id: &str) -> &str {
        options::choice(&self.state.options, id)
    }

    /// Whether a series runs that is not over: its next round follows these results.
    fn series_goes_on(&self) -> bool {
        self.state
            .series
            .as_ref()
            .is_some_and(|series| !series.is_over())
    }

    /// Ends the series once a side of it is gone: its players left, or are on their way to the
    /// lobby. True when it ended now.
    fn end_series_if_deserted(&mut self) -> bool {
        let present: Vec<PlayerId> = self.staying();
        match &mut self.state.series {
            Some(series) => series.end_if_deserted(|player| present.contains(&player)),
            None => false,
        }
    }

    /// The ticks the results of a single round show, as the settings say.
    fn full_ending_ticks(&self) -> u64 {
        (u64::from(self.settings.ending_secs) * TICKS_PER_SECOND).max(1)
    }

    /// The results of a round of a series are over: its next round begins at once with the
    /// players of the series still there, its intro first; there is no vote. Those who came
    /// meanwhile go back to the lobby.
    fn next_in_series(&mut self, host: &mut dyn Host) {
        let stayers: Vec<PlayerId> = self
            .staying()
            .into_iter()
            .filter(|&player| {
                let member = self.state.roster.get(player);
                member.is_some_and(|member| member.role == Role::Participant)
            })
            .collect();
        if stayers.is_empty() {
            self.state.series = None;
            self.close(host);
            return;
        }
        for player in self.connected() {
            if !stayers.contains(&player) && !self.state.leaving.contains(&player) {
                self.send_to_lobby(host, player);
            }
        }
        self.state.round += 1;
        if let Some(series) = &mut self.state.series {
            series.round += 1;
        }
        self.regroup(host, &stayers);
        self.begin(host);
    }

    /// Asks the hub for a lobby for `player`; asked again later when it fails.
    fn send_to_lobby(&mut self, host: &mut dyn Host, player: PlayerId) {
        // a bot has no lobby: it goes away
        if self.is_bot(player) {
            self.remove_bot(host, player);
            return;
        }
        self.state.again.retain(|&id| id != player);
        match host.to_lobby(player) {
            Ok(()) => self.leave_for_lobby(player),
            // off the network: there is no lobby to go to
            Err(why) if why == "unavailable" => {
                host.tell_lang(player, &lang("minigame.chat.no_lobby", &[]));
            }
            Err(why) => {
                host.log(&format!(
                    "could not send player {player} to the lobby: {why}"
                ));
                self.leave_for_lobby(player);
                self.retry_lobby(player);
            }
        }
    }

    fn leave_for_lobby(&mut self, player: PlayerId) {
        if !self.state.leaving.contains(&player) {
            self.state.leaving.push(player);
        }
    }

    fn retry_lobby(&mut self, player: PlayerId) {
        if !self.state.lobby_retries.iter().any(|(id, _)| *id == player) {
            self.state.lobby_retries.push((player, LOBBY_RETRY_TICKS));
        }
    }

    /// How a request for a lobby went: a failure is asked again a little later.
    pub fn queue_result(&mut self, host: &mut dyn Host, player: PlayerId, outcome: &QueueOutcome) {
        match outcome {
            QueueOutcome::Sent | QueueOutcome::Starting => {}
            QueueOutcome::Full | QueueOutcome::Failed(_) => {
                let connected = self
                    .state
                    .roster
                    .get(player)
                    .is_some_and(|member| member.connected);
                if connected {
                    host.tell_lang(player, &lang("minigame.chat.lobby_retry", &[]));
                    self.retry_lobby(player);
                }
            }
        }
    }

    /// The shards (the coins of the network) the hub credited for the results: each player
    /// connected is told its own, which its results show.
    pub fn report_result(&mut self, host: &mut dyn Host, credited: Result<Vec<Credit>, String>) {
        match credited {
            Ok(credits) => {
                if matches!(self.state.phase, Phase::Ending { .. } | Phase::Closed) {
                    self.state.credits = credits
                        .iter()
                        .map(|credit| (credit.account.clone(), credit.coins))
                        .collect();
                }
                for credit in credits {
                    let member = self.state.roster.members.iter().find(|member| {
                        member.connected && member.account.as_deref() == Some(&credit.account)
                    });
                    if let Some(member) = member {
                        let coins = credit.coins.to_string();
                        host.tell_lang(member.id, &lang("minigame.chat.shards", &[&coins]));
                    }
                }
            }
            Err(why) => host.log(&format!("the hub did not take the results: {why}")),
        }
    }

    /// The hub took a ghost of the game's, or did not.
    pub fn ghost_saved(
        &mut self,
        host: &mut dyn Host,
        course: &str,
        account: &str,
        saved: Result<SavedGhost, String>,
    ) {
        let (game, mut ctx) = self.parts(host);
        game.on_ghost_saved(&mut ctx, course, account, saved);
        self.check_over(host);
    }

    /// A ghost the game asked for came, or did not.
    pub fn ghost_loaded(
        &mut self,
        host: &mut dyn Host,
        request: u64,
        ghost: Result<Option<LoadedGhost>, String>,
    ) {
        let (game, mut ctx) = self.parts(host);
        game.on_ghost_loaded(&mut ctx, request, ghost);
        self.check_over(host);
    }

    /// A player broke a block.
    /// Puts the compass of return ([`Settings::return_compass`]) back in the last slot of the
    /// hotbar of each participant in play who has none, and takes the spares of one who picked
    /// up another's: the game may have emptied an inventory, the player dropped it or died.
    fn keep_compasses(&mut self, host: &mut dyn Host) {
        let Some(compass) = self.settings.return_compass else {
            return;
        };
        if self.state.phase != Phase::Playing {
            return;
        }
        let players: Vec<PlayerId> = self
            .state
            .roster
            .members
            .iter()
            .filter(|member| member.connected && member.alive() && !member.dead)
            .map(|member| member.id)
            .collect();
        for player in players {
            match host.count_item(player, compass) {
                0 => {
                    host.set_slot(player, RETURN_COMPASS_SLOT, compass, 1);
                }
                1 => {}
                more => {
                    host.take_item(player, compass, more - 1);
                }
            }
        }
    }

    /// A right click with an item the kit registered: the compass of return takes its player,
    /// a participant in play, back to [`Game::return_point`], unless it used it less than
    /// [`RETURN_COMPASS_COOLDOWN_TICKS`] ago.
    pub fn use_item(&mut self, host: &mut dyn Host, event: ItemUseEvent) {
        if self.settings.return_compass != Some(event.item) || self.state.phase != Phase::Playing {
            return;
        }
        let player = event.player;
        let in_play = self
            .state
            .roster
            .get(player)
            .is_some_and(|member| member.alive() && !member.dead);
        if !in_play {
            return;
        }
        let now = self.state.roster.elapsed;
        let last = self
            .compass_used
            .iter()
            .find(|(id, _)| *id == player)
            .map(|&(_, at)| at);
        if let Some(last) = last {
            let ready = last + RETURN_COMPASS_COOLDOWN_TICKS;
            if now < ready {
                let secs = (ready - now).div_ceil(TICKS_PER_SECOND).to_string();
                host.action_bar_lang(player, &lang("minigame.compass.wait", &[&secs]));
                return;
            }
        }
        let (game, ctx) = self.parts(host);
        let Some(to) = game.return_point(&ctx, player) else {
            return;
        };
        host.teleport(player, to);
        host.play_sound_for(player, "ui/enchant", 0.6, 1.2);
        host.action_bar_lang(player, &lang("minigame.compass.returned", &[]));
        host.set_cooldown(player, event.item, RETURN_COMPASS_COOLDOWN_TICKS as u32);
        self.compass_used.retain(|(id, _)| *id != player);
        self.compass_used.push((player, now));
    }

    pub fn block_broken(&mut self, host: &mut dyn Host, event: BlockEvent) {
        let (game, mut ctx) = self.parts(host);
        game.on_block_broken(&mut ctx, event);
        self.check_over(host);
    }

    /// A player placed a block.
    pub fn block_placed(&mut self, host: &mut dyn Host, event: BlockEvent) {
        let (game, mut ctx) = self.parts(host);
        game.on_block_placed(&mut ctx, event);
        self.check_over(host);
    }

    /// A command: `/lobby` and `/start` are the kit's, the others the game's.
    pub fn command(
        &mut self,
        host: &mut dyn Host,
        name: &str,
        args: &[String],
        player: PlayerId,
    ) -> Result<String, String> {
        if name == "lobby" {
            self.send_to_lobby(host, player);
            return Ok(answer("minigame.command.lobby", &[]));
        }
        if name == "start" {
            return self.vote(host, player);
        }
        if name == "again" {
            return self.choose_again(host, player);
        }
        if name == REPLAYED {
            return self.replayed(player);
        }
        if name == "option" {
            return self.set_option(host, player, args);
        }
        if name == SEATS {
            // the option Bots, as `/option bots`: the operators' and the tests' shorthand
            let mut args = args.to_vec();
            args.insert(0, bots::BOTS.to_string());
            return self.set_option(host, player, &args);
        }
        let (game, mut ctx) = self.parts(host);
        let answer = game.command(&mut ctx, name, args, player);
        self.check_over(host);
        answer
    }

    /// `/start`: `player` says it is ready, or no longer is. Everyone is told; the answer is
    /// empty, since its author is told with them.
    fn vote(&mut self, host: &mut dyn Host, player: PlayerId) -> Result<String, String> {
        match self.state.phase {
            Phase::Waiting { .. } => {}
            Phase::Intro { .. } | Phase::Playing => {
                return Err(answer("minigame.command.started", &[]));
            }
            Phase::Ending { .. } | Phase::Closed => {
                return Err(answer("minigame.command.over", &[]));
            }
        }
        let Some(member) = self.state.roster.get(player) else {
            return Err(answer("minigame.command.not_in", &[]));
        };
        if !member.connected || member.role != Role::Participant {
            return Err(answer("minigame.command.only_players_start", &[]));
        }
        let name = member.name.clone();
        let ready = !self.state.ready.contains(&player);
        if ready {
            self.state.ready.push(player);
        } else {
            self.state.ready.retain(|&id| id != player);
        }
        let gathered = self.gathered();
        let count = gathered
            .iter()
            .filter(|&&player| self.state.ready.contains(&player) || self.always_ready(player))
            .count();
        let key = if ready {
            "minigame.chat.ready"
        } else {
            "minigame.chat.not_ready"
        };
        let line = lang(
            key,
            &[&name, &count.to_string(), &gathered.len().to_string()],
        );
        for &other in &gathered {
            host.tell_lang(other, &line);
        }
        self.update_countdown(host);
        Ok(String::new())
    }

    /// `/option <id> [choice]`: `player` gives the option `id` its next choice, or `choice`,
    /// while the players wait. Everyone is told who changed what, and no one is ready any more:
    /// the rules changed. The answer is empty, since its author is told with them. The option
    /// Bots is there for every game that has bots, habitants or not: a player can always play
    /// without them.
    fn set_option(
        &mut self,
        host: &mut dyn Host,
        player: PlayerId,
        args: &[String],
    ) -> Result<String, String> {
        if !matches!(self.state.phase, Phase::Waiting { .. }) {
            return Err(answer("minigame.command.rules_set", &[]));
        }
        let Some(member) = self.state.roster.get(player) else {
            return Err(answer("minigame.command.not_in", &[]));
        };
        if !member.connected || member.role != Role::Participant {
            return Err(answer("minigame.command.only_players_rules", &[]));
        }
        let name = member.name.clone();
        let ids: Vec<&str> = self
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        let Some(id) = args.first() else {
            return Err(answer(
                "minigame.command.usage",
                &[&format!("/option <{}> [choice]", ids.join("|"))],
            ));
        };
        let Some(spec) = self.options.iter().find(|option| option.id == *id) else {
            return Err(answer("minigame.command.no_option", &[id, &ids.join(", ")]));
        };
        let current = self.option(id).to_string();
        let choice = match args.get(1) {
            None => spec.next(&current).to_string(),
            Some(choice) if spec.index_of(choice).is_some() => choice.clone(),
            Some(_) => {
                let choices: Vec<&str> = spec.choices.iter().map(|(id, _)| id.as_str()).collect();
                return Err(answer(
                    "minigame.command.one_of",
                    &[id, &choices.join(", ")],
                ));
            }
        };
        if choice == current {
            return Ok(String::new());
        }
        let line = lang(
            "minigame.option.changed",
            &[&name, &spec.label, spec.label_of(&choice)],
        );
        let mut choices = self.state.options.clone();
        match choices.iter_mut().find(|(option, _)| option == id) {
            Some((_, value)) => value.clone_from(&choice),
            None => choices.push((id.clone(), choice.clone())),
        }
        // the players waiting must fit the round the choice makes; the bots make room
        let settings = self.game.settings_with(self.game.settings(), &choices);
        let humans = self.gathered().into_iter();
        let humans = humans.filter(|&player| !self.is_bot(player)).count();
        if humans > settings.max_players as usize {
            return Err(answer(
                "minigame.command.too_many",
                &[spec.label_of(&choice), &settings.max_players.to_string()],
            ));
        }
        let max_changed = settings.max_players != self.settings.max_players;
        self.state.options = choices;
        self.settings = settings;
        self.state.ready.clear();
        for other in self.connected() {
            host.tell_lang(other, &line);
        }
        self.update_countdown(host);
        self.sync_bots(host);
        // the queue sends no more players than the round now takes
        if max_changed {
            self.tell_phase(host);
        }
        Ok(String::new())
    }

    /// `/again`: `player` chooses to play again once the results are over, or no longer does.
    /// Everyone is told; the answer is empty, since its author is told with them.
    fn choose_again(&mut self, host: &mut dyn Host, player: PlayerId) -> Result<String, String> {
        if !matches!(self.state.phase, Phase::Ending { .. }) {
            return Err(answer("minigame.command.no_again", &[]));
        }
        if self.series_goes_on() {
            return Err(answer("minigame.command.series", &[]));
        }
        let Some(member) = self.state.roster.get(player).filter(|m| m.connected) else {
            return Err(answer("minigame.command.not_in", &[]));
        };
        let name = member.name.clone();
        let chosen = !self.state.again.contains(&player);
        if chosen {
            self.state.again.push(player);
            self.state.leaving.retain(|&id| id != player);
        } else {
            self.state.again.retain(|&id| id != player);
        }
        let staying = self.staying();
        let count = staying
            .iter()
            .filter(|player| self.state.again.contains(player))
            .count();
        let key = if chosen {
            "minigame.chat.wants_again"
        } else {
            "minigame.chat.not_again"
        };
        let line = lang(
            key,
            &[&name, &count.to_string(), &staying.len().to_string()],
        );
        for other in self.connected() {
            host.tell_lang(other, &line);
        }
        Ok(String::new())
    }

    /// The intro card as it shows now: in the intro, the card, with the beats of its last
    /// seconds; in the first second of the round, the start.
    fn intro(&self) -> Option<RoundIntro> {
        let countdown = match self.state.phase {
            Phase::Intro { left } => {
                let beat = left.div_ceil(TICKS_PER_SECOND);
                (beat <= INTRO_BEATS).then_some(beat as u32)
            }
            Phase::Playing
                if self.settings.intro_secs > 0 && self.state.roster.elapsed < GO_TICKS =>
            {
                Some(0)
            }
            _ => return None,
        };
        // the game's three rules at most
        let rules: Vec<_> = self.settings.intro_rules.iter().take(3).cloned().collect();
        Some(RoundIntro {
            title: self.settings.display_name.clone(),
            goal: self.settings.intro_goal.clone(),
            rules,
            countdown,
        })
    }

    /// The results as `viewer` sees them, once the round is over.
    fn round_results(&mut self, host: &mut dyn Host, viewer: PlayerId) -> RoundResults {
        // the last results of a series tell the series
        let series = self.state.series.as_ref().filter(|series| series.is_over());
        let series_verdict = series.map(|series| match series.side_of(viewer) {
            None => Verdict::Over,
            Some(_) if series.won_by(viewer) => Verdict::Victory,
            Some(_) if series.winners.as_ref().is_some_and(Vec::is_empty) => Verdict::Draw,
            Some(_) => Verdict::Defeat,
        });
        let standings = std::mem::take(&mut self.state.standings);
        let (game, ctx) = self.parts(host);
        let rows = standings
            .iter()
            .take(8)
            .map(|standing| {
                let line = game.result_line(&ctx, standing);
                ResultRow {
                    placement: standing.placement,
                    name: ctx.name(standing.player),
                    score: line.score,
                    stat: line.stat,
                    color: game
                        .colour(&ctx, standing.player)
                        .unwrap_or_else(|| ctx.colour_of(standing.player)),
                    you: standing.player == viewer,
                }
            })
            .collect();
        let verdict = series_verdict.unwrap_or_else(|| {
            game.verdict(&ctx, viewer).unwrap_or_else(|| {
                match standings.iter().find(|standing| standing.player == viewer) {
                    None => Verdict::Over,
                    Some(standing) if standing.won => Verdict::Victory,
                    Some(_) if standings.iter().all(|standing| !standing.won) => Verdict::Draw,
                    Some(_) => Verdict::Defeat,
                }
            })
        });
        self.state.standings = standings;
        let account = self
            .state
            .roster
            .get(viewer)
            .and_then(|m| m.account.clone());
        let shards = self
            .state
            .credits
            .iter()
            .find(|(credited, _)| Some(credited) == account.as_ref())
            .map(|(_, shards)| *shards);
        let staying = self.staying();
        let again = staying
            .iter()
            .filter(|player| self.state.again.contains(player))
            .count();
        let left = match self.state.phase {
            Phase::Ending { left } => left,
            _ => 0,
        };
        RoundResults {
            title: self.settings.display_name.clone(),
            verdict,
            rows,
            shards,
            again: again as u32,
            players: staying.len() as u32,
            chosen: self.state.again.contains(&viewer),
            seconds: left.div_ceil(TICKS_PER_SECOND) as u32,
        }
    }

    /// Sends each connected player the intro card, the bar at the top and the results of the
    /// phase, the shot of the camera (before the results, which wait for it), and to a player
    /// who watches the round the players it may follow, when they changed, and takes them away
    /// after.
    fn refresh_ceremony(&mut self, host: &mut dyn Host) {
        let intro = self.intro();
        let shot = self.shot(host);
        for player in self.connected() {
            if changed(&mut self.shots, player, &shot) {
                host.set_camera_shot(player, shot.as_ref());
            }
            let replay = self.replay_view(player);
            if changed(&mut self.replays, player, &replay) {
                host.set_replay(player, replay.as_ref());
            }
            if changed(&mut self.intros, player, &intro) {
                host.set_round_intro(player, intro.as_ref());
            }
            let series = self.series_view(player);
            if changed(&mut self.series, player, &series) {
                host.set_round_series(player, series.as_ref());
            }
            let hud = match self.state.phase {
                Phase::Playing => {
                    let (game, ctx) = self.parts(host);
                    game.hud(&ctx, player)
                }
                _ => None,
            };
            if changed(&mut self.huds, player, &hud) {
                host.set_round_hud(player, hud.as_ref());
            }
            let results = match self.state.phase {
                Phase::Ending { .. } | Phase::Closed => Some(self.round_results(host, player)),
                _ => None,
            };
            if changed(&mut self.results, player, &results) {
                host.set_round_results(player, results.as_ref());
            }
            let watching = match self.state.phase {
                Phase::Playing => self.watched(host, player),
                _ => None,
            };
            if changed(&mut self.spectating, player, &watching) {
                host.set_spectating(player, watching.as_deref());
            }
        }
    }

    /// The series as `viewer` sees it, from the intro of its first round to the end of its
    /// last results.
    fn series_view(&self, viewer: PlayerId) -> Option<RoundSeries> {
        let series = self.state.series.as_ref()?;
        if matches!(self.state.phase, Phase::Waiting { .. }) {
            return None;
        }
        let you = series.side_of(viewer);
        Some(RoundSeries {
            best_of: series.best_of,
            round: series.round,
            sides: series
                .sides
                .iter()
                .enumerate()
                .map(|(index, side)| SeriesSideView {
                    label: sidebar::clip(&side.label),
                    wins: side.wins,
                    color: side.colour,
                    you: you == Some(index),
                    won: series
                        .winners
                        .as_ref()
                        .is_some_and(|winners| winners.contains(&index)),
                })
                .collect(),
            over: series.is_over(),
        })
    }

    /// The shot of the camera of the phase: in the intro, the game's ([`Game::intro_shot`]) for
    /// as long as the card shows; at the end, a turn about the winners connected for
    /// [`Settings::winners_secs`], before the results.
    fn shot(&mut self, host: &mut dyn Host) -> Option<CameraShot> {
        match self.state.phase {
            Phase::Intro { .. } => {
                let (game, ctx) = self.parts(host);
                let subject = game.intro_shot(&ctx)?;
                Some(CameraShot {
                    subject,
                    seconds: self.settings.intro_secs as f32,
                    caption: lang("", &[]),
                })
            }
            Phase::Ending { left } => {
                let secs = self.settings.winners_secs;
                let ending = self.state.ending_ticks.max(1);
                let elapsed = ending.saturating_sub(left);
                // the replay plays first, on each client (`replay_view`)
                let replay = self.state.replay.as_ref().map_or(0, Replay::played_ticks);
                if elapsed < replay {
                    return None;
                }
                if elapsed - replay >= u64::from(secs) * TICKS_PER_SECOND {
                    return None;
                }
                let winners: Vec<&Member> = self
                    .state
                    .standings
                    .iter()
                    .filter(|standing| standing.won)
                    .filter_map(|standing| self.state.roster.get(standing.player))
                    .filter(|member| member.connected)
                    .collect();
                if winners.is_empty() {
                    return None;
                }
                let names: Vec<&str> = winners.iter().map(|member| member.name.as_str()).collect();
                let key = match winners.len() {
                    1 => "minigame.shot.winner",
                    _ => "minigame.shot.winners",
                };
                Some(CameraShot {
                    subject: CameraSubject::Players(winners.iter().map(|m| m.id).collect()),
                    seconds: secs as f32,
                    caption: lang(key, &[&names.join(", ")]),
                })
            }
            Phase::Waiting { .. } | Phase::Playing | Phase::Closed => None,
        }
    }

    /// The ticks of the last seconds a replay plays again; none without a replay.
    fn replay_ticks(&self) -> Option<u64> {
        let ticks = u64::from(self.settings.replay_secs) * TICKS_PER_SECOND;
        (ticks > 0).then_some(ticks)
    }

    /// With a replay, keeps the moment of now, which `focus` shows first: the one before goes.
    fn keep_moment(&mut self, focus: Vec<PlayerId>) {
        if self.replay_ticks().is_none() {
            return;
        }
        let at = self.state.last_now.unwrap_or(0);
        self.state.moment = Some(Moment { at, focus });
    }

    /// The players whose votes the replay waits for (`/replayed`): the people connected, not
    /// the bots.
    fn replay_voters(&self) -> Vec<PlayerId> {
        let connected = self.connected();
        connected
            .into_iter()
            .filter(|&player| !self.is_bot(player))
            .collect()
    }

    /// With a replay, the round over: its decisive moment plays again on every client, at half
    /// speed, [`REPLAY_PASSES`] times or until every player saw enough: the last death and a
    /// moment after it when it came within `MOMENT_FRESH_TICKS` of the end, else the last
    /// seconds, the winners first. Never from before the round.
    fn play_the_replay(&mut self) {
        let Some(ticks) = self.replay_ticks() else {
            return;
        };
        if self.replay_voters().is_empty() {
            return;
        }
        let now = self.state.last_now.unwrap_or(0);
        let fresh = self
            .state
            .moment
            .take()
            .filter(|moment| now.saturating_sub(moment.at) <= MOMENT_FRESH_TICKS);
        let (end, focus) = match fresh {
            Some(moment) => ((moment.at + REPLAY_TAIL_TICKS).min(now), moment.focus),
            None => {
                let winners = self.state.standings.iter().filter(|s| s.won);
                (now, winners.map(|standing| standing.player).collect())
            }
        };
        let round_start = now.saturating_sub(self.state.roster.elapsed);
        let start = end.saturating_sub(ticks).max(round_start);
        if end <= start {
            return;
        }
        let pass_ticks = ((end - start) as f32 / REPLAY_SPEED).ceil() as u64;
        self.state.replay = Some(Replay {
            start,
            end,
            focus,
            pass_ticks,
            seen: Vec::new(),
            over_at: None,
        });
    }

    /// The replay as `viewer` is sent it, while it plays: none before and after.
    fn replay_view(&self, viewer: PlayerId) -> Option<ReplayView> {
        let Phase::Ending { left } = self.state.phase else {
            return None;
        };
        let replay = self.state.replay.as_ref()?;
        let elapsed = self.state.ending_ticks.saturating_sub(left);
        if elapsed >= replay.played_ticks() {
            return None;
        }
        let voters = self.replay_voters();
        let votes = voters.iter().filter(|p| replay.seen.contains(p)).count();
        Some(ReplayView {
            start: replay.start,
            end: replay.end,
            speed: REPLAY_SPEED,
            focus: replay.focus.clone(),
            passes: REPLAY_PASSES,
            votes: votes as u32,
            voters: voters.len() as u32,
            voted: replay.seen.contains(&viewer),
            caption: lang("minigame.shot.replay", &[]),
        })
    }

    /// `/replayed`: `player` saw enough of the replay, or takes it back. Once every player
    /// did, the replay stops (`tick`).
    fn replayed(&mut self, player: PlayerId) -> Result<String, String> {
        let Phase::Ending { left } = self.state.phase else {
            return Err(answer("minigame.command.no_replay", &[]));
        };
        let elapsed = self.state.ending_ticks.saturating_sub(left);
        let Some(replay) = self
            .state
            .replay
            .as_mut()
            .filter(|replay| elapsed < replay.played_ticks())
        else {
            return Err(answer("minigame.command.no_replay", &[]));
        };
        if replay.seen.contains(&player) {
            replay.seen.retain(|&id| id != player);
        } else {
            replay.seen.push(player);
        }
        Ok(String::new())
    }

    /// The players `viewer` may follow with its camera, while it is not in play
    /// ([`Game::in_play`]): those connected who are; none while it plays.
    fn watched(&mut self, host: &mut dyn Host, viewer: PlayerId) -> Option<Vec<WatchedPlayer>> {
        let (game, ctx) = self.parts(host);
        if game.in_play(&ctx, viewer) {
            return None;
        }
        let players = ctx
            .connected()
            .into_iter()
            .filter(|&player| player != viewer && game.in_play(&ctx, player))
            .map(|player| WatchedPlayer {
                id: player,
                name: ctx.name(player),
                color: game
                    .colour(&ctx, player)
                    .unwrap_or_else(|| ctx.colour_of(player)),
            })
            .collect();
        Some(players)
    }

    /// The waiting room as `viewer` sees it.
    fn waiting_room(&self, viewer: PlayerId, countdown: Option<u64>) -> WaitingRoom {
        let players = self
            .state
            .roster
            .members
            .iter()
            .filter(|member| member.connected && member.role == Role::Participant)
            .map(|member| WaitingPlayer {
                name: member.name.clone(),
                ready: member.always_ready() || self.state.ready.contains(&member.id),
            })
            .collect();
        WaitingRoom {
            title: sidebar::clip(&self.settings.display_name),
            players,
            ready: self.state.ready.contains(&viewer),
            countdown: countdown.map(|ticks| ticks.div_ceil(TICKS_PER_SECOND) as u32),
        }
    }

    /// Sends each connected player its waiting room while the players gather, and takes it
    /// away after, when it changed.
    fn refresh_waiting_rooms(&mut self, host: &mut dyn Host) {
        for player in self.connected() {
            let room = match self.state.phase {
                Phase::Waiting { countdown } => {
                    let participant = self
                        .state
                        .roster
                        .get(player)
                        .is_some_and(|member| member.role == Role::Participant);
                    participant.then(|| self.waiting_room(player, countdown))
                }
                Phase::Intro { .. } | Phase::Playing | Phase::Ending { .. } | Phase::Closed => None,
            };
            let room = room.map(|room| (room, self.waiting_options()));
            match self.rooms.iter_mut().find(|(id, _)| *id == player) {
                Some((_, shown)) if *shown == room => continue,
                Some((_, shown)) => *shown = room.clone(),
                // nothing to take away from a player never shown one
                None if room.is_none() => continue,
                None => self.rooms.push((player, room.clone())),
            }
            match &room {
                Some((room, options)) => host.set_waiting_room_options(player, Some(room), options),
                None => host.set_waiting_room_options(player, None, &[]),
            }
        }
    }

    /// The options of the rules as the waiting room shows them: each with its choice now.
    fn waiting_options(&self) -> Vec<WaitingOption> {
        self.options
            .iter()
            .map(|option| WaitingOption {
                id: option.id.clone(),
                label: option.label.clone(),
                value: option.label_of(self.option(&option.id)).to_string(),
            })
            .collect()
    }

    /// Sends each connected player its side panel, when it changed.
    fn refresh_sidebars(&mut self, host: &mut dyn Host) {
        let title = sidebar::clip(&self.settings.title);
        for player in self.connected() {
            let lines = match self.state.phase {
                Phase::Waiting { countdown } => {
                    let members = &self.state.roster.members;
                    sidebar::waiting(&self.settings, members, &self.state.ready, countdown)
                }
                Phase::Intro { .. } => {
                    let members = &self.state.roster.members;
                    sidebar::intro(members)
                }
                Phase::Playing => {
                    let (game, ctx) = self.parts(host);
                    game.sidebar(&ctx, player)
                }
                Phase::Ending { .. } | Phase::Closed => {
                    let standings = std::mem::take(&mut self.state.standings);
                    let (_, ctx) = self.parts(host);
                    let lines = sidebar::podium(&ctx, &standings, player);
                    self.state.standings = standings;
                    lines
                }
            };
            let lines = sidebar::clip_lines(lines);
            match self.shown.iter_mut().find(|(id, _)| *id == player) {
                Some((_, shown)) if *shown == lines => continue,
                Some((_, shown)) => *shown = lines.clone(),
                None => self.shown.push((player, lines.clone())),
            }
            host.set_sidebar(player, &title, &lines);
        }
    }
}

/// The options of the rules of `game`: Match, unless it has no series, then its own (one of its
/// own named `match` is left out).
fn options_of<G: Game>(game: &G) -> Vec<GameOption> {
    let own = game.options().into_iter();
    let own = own.filter(|option| option.id != MATCH && !option.choices.is_empty());
    // Bots, for a game that moves them
    let bots = game.has_bots().then(bots::bots_option);
    let series = game.has_series().then(options::match_option);
    series
        .into_iter()
        .chain(own.filter(|option| option.id != bots::BOTS))
        .chain(bots)
        .collect()
}

/// The choice of each of `options`: the one of `kept` when it is still one of its choices, else
/// its default.
fn chosen(options: &[GameOption], kept: &[(String, String)]) -> Vec<(String, String)> {
    options
        .iter()
        .map(|option| {
            let kept = kept.iter().find(|(id, _)| *id == option.id);
            let value = match kept {
                Some((_, value)) if option.index_of(value).is_some() => value.clone(),
                _ => option.default_choice().to_string(),
            };
            (option.id.clone(), value)
        })
        .collect()
}

/// Whether `view` differs from what `player` was last sent of it in `sent`, which then holds it:
/// nothing is sent to take away what a player was never shown.
fn changed<T: Clone + PartialEq>(
    sent: &mut Vec<(PlayerId, Option<T>)>,
    player: PlayerId,
    view: &Option<T>,
) -> bool {
    match sent.iter_mut().find(|(id, _)| *id == player) {
        Some((_, shown)) if shown == view => false,
        Some((_, shown)) => {
            *shown = view.clone();
            true
        }
        None if view.is_none() => false,
        None => {
            sent.push((player, view.clone()));
            true
        }
    }
}

/// Heals, feeds and empties `player`, in the idle mode, lending it the game's loadout of
/// accessories, if it has one (`Settings::loadout`).
fn reset(host: &mut dyn Host, settings: &Settings, player: PlayerId) {
    host.set_game_mode(player, settings.idle_mode);
    host.set_health(player, 20);
    host.set_hunger(player, 20);
    host.clear_inventory(player);
    if let Some(loadout) = &settings.loadout {
        host.lock_accessories(player, loadout);
    }
}

/// Makes `player` a spectator: emptied, healed, in the idle mode, at the spectators' spawn,
/// which it respawns at.
pub(crate) fn make_spectator(host: &mut dyn Host, settings: &Settings, player: PlayerId) {
    reset(host, settings, player);
    host.teleport(player, settings.spectator_spawn);
    host.set_spawn(player, Some(settings.spectator_spawn));
}
