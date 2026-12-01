//! What a mini-game is to the kit: [`Game`], its [`Settings`], its [`Standing`]s, and the
//! [`Ctx`] the kit hands its hooks.

use rustcraft_modapi::{BlockEvent, GameMode, PlayerId, Registry, Vec3};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::host::Host;

/// The server's ticks in a second.
pub const TICKS_PER_SECOND: u64 = 20;

/// How a game wants its round run, asked once when the kit is made.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The title of the side panel: the game's name (at most 40 characters).
    pub title: String,
    /// The players it takes to start the countdown.
    pub min_players: u32,
    /// The players a round takes at most: past them an arrival is sent back to the lobby.
    pub max_players: u32,
    /// The countdown, in seconds, once `min_players` are there.
    pub countdown_secs: u32,
    /// The countdown left, in seconds, once `max_players` are there, when it was longer.
    pub full_countdown_secs: u32,
    /// How long the podium shows, in seconds, before everyone goes back to the lobby.
    pub ending_secs: u32,
    /// The names of the teams; none is every player for themselves.
    pub teams: Vec<String>,
    /// Where the players wait for the round, and respawn while they wait.
    pub waiting_spawn: Vec3,
    /// Where the spectators are, and respawn.
    pub spectator_spawn: Vec3,
    /// The game mode of the players who wait, of the spectators and of everyone on the podium.
    pub idle_mode: GameMode,
}

impl Settings {
    /// Settings with the usual times (a countdown of 20 s, 5 s when full, a podium of 10 s),
    /// no teams, and everyone waiting and watching at `spawn` in Adventure.
    pub fn new(title: &str, min_players: u32, max_players: u32, spawn: Vec3) -> Self {
        Self {
            title: title.to_string(),
            min_players: min_players.max(1),
            max_players: max_players.max(min_players.max(1)),
            countdown_secs: 20,
            full_countdown_secs: 5,
            ending_secs: 10,
            teams: Vec::new(),
            waiting_spawn: spawn,
            spectator_spawn: spawn,
            idle_mode: GameMode::Adventure,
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
    /// The round runs.
    Playing,
    /// The podium shows for `left` more ticks.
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
}

impl Member {
    /// A participant not out.
    pub fn alive(&self) -> bool {
        self.role == Role::Participant && self.out.is_none()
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

    /// How the round is run; asked once.
    fn settings(&self) -> Settings;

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

    /// A player broke a block; with `reg.on_blocks()` in [`setup`](Game::setup).
    fn on_block_broken(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let _ = (ctx, event);
    }

    /// A player placed a block; with `reg.on_blocks()` in [`setup`](Game::setup).
    fn on_block_placed(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        let _ = (ctx, event);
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
        Err(format!("/{name} does nothing"))
    }
}
