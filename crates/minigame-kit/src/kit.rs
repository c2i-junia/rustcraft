//! The round of a mini-game, from the waiting to the way back to the lobby: [`MiniGame`].

use rustcraft_modapi::network::{Credit, GameResult, Phase as NetworkPhase, QueueOutcome};
use rustcraft_modapi::{BlockEvent, PlayerId};
use serde::{Deserialize, Serialize};

use crate::game::{Ctx, Game, Member, Phase, Role, Roster, Settings, Standing, TICKS_PER_SECOND};
use crate::host::Host;
use crate::sidebar;

/// The ticks before a player the hub could not send to a lobby is asked for again.
pub const LOBBY_RETRY_TICKS: u64 = 5 * TICKS_PER_SECOND;

/// The kit's part of the state, saved with the game's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KitState {
    pub phase: Phase,
    pub roster: Roster,
    /// The standings of the round, once it is over.
    pub standings: Vec<Standing>,
    /// Whether the results went to the hub: once per start of the server.
    pub reported: bool,
    /// The tick of the last call of [`MiniGame::tick`].
    pub last_now: Option<u64>,
    /// The players to send to the lobby again, with the ticks left before it.
    pub lobby_retries: Vec<(PlayerId, u64)>,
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
    /// The side panel last sent to each player: the same one is not sent again.
    shown: Vec<(PlayerId, Vec<String>)>,
}

impl<G: Game> MiniGame<G> {
    /// The kit around `game`, waiting for players.
    pub fn new(game: G) -> Self {
        let settings = game.settings();
        Self {
            game,
            state: KitState::default(),
            settings,
            shown: Vec::new(),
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
            self.settings = self.game.settings();
            self.shown.clear();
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
            }),
        }
    }

    /// `player` is in the world.
    pub fn player_joined(&mut self, host: &mut dyn Host, player: PlayerId) {
        match self.state.phase {
            Phase::Waiting { .. } => {
                if self.gathered().len() >= self.settings.max_players as usize {
                    self.arrive(host, player, Role::Spectator);
                    make_spectator(host, &self.settings, player);
                    host.tell(player, "This game is full: back to the lobby");
                    self.send_to_lobby(host, player);
                    return;
                }
                self.arrive(host, player, Role::Participant);
                let at = self.settings.waiting_spawn;
                reset(host, &self.settings, player);
                host.teleport(player, at);
                host.set_spawn(player, Some(at));
                self.update_countdown(host);
                self.tell_phase(host);
            }
            Phase::Playing => {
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
            Phase::Waiting { .. } => {
                let at = self.settings.waiting_spawn;
                reset(host, &self.settings, player);
                host.teleport(player, at);
            }
            Phase::Playing if alive => {
                let (game, mut ctx) = self.parts(host);
                game.on_respawn(&mut ctx, player);
                self.check_over(host);
            }
            Phase::Playing | Phase::Ending { .. } | Phase::Closed => {
                make_spectator(host, &self.settings, player);
            }
        }
    }

    /// A tick of the server, `now`: the countdown, the round, the podium and the side panels.
    pub fn tick(&mut self, host: &mut dyn Host, now: u64) {
        let delta = match self.state.last_now {
            Some(last) if now > last => (now - last).min(10 * TICKS_PER_SECOND),
            _ => 1,
        };
        self.state.last_now = Some(now);
        match self.state.phase {
            Phase::Waiting {
                countdown: Some(left),
            } => {
                let rest = left.saturating_sub(delta);
                let (before, after) = (
                    left.div_ceil(TICKS_PER_SECOND),
                    rest.div_ceil(TICKS_PER_SECOND),
                );
                if after != before && (after <= 5 || after == 10) && after > 0 {
                    for player in self.gathered() {
                        host.show_title(player, &after.to_string(), "minigame.starting");
                    }
                }
                if rest == 0 {
                    self.start(host);
                } else {
                    self.state.phase = Phase::Waiting {
                        countdown: Some(rest),
                    };
                }
            }
            Phase::Waiting { countdown: None } => {}
            Phase::Playing => {
                self.state.roster.elapsed += delta;
                let (game, mut ctx) = self.parts(host);
                game.on_tick(&mut ctx);
                self.check_over(host);
            }
            Phase::Ending { left } => {
                let rest = left.saturating_sub(delta);
                if rest == 0 {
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
        self.refresh_sidebars(host);
    }

    /// Starts the countdown once there are enough players, stops it when there are no longer,
    /// and shortens it once the round is full.
    fn update_countdown(&mut self, host: &mut dyn Host) {
        let Phase::Waiting { countdown } = self.state.phase else {
            return;
        };
        let count = self.gathered().len();
        let countdown = if count < self.settings.min_players as usize {
            if countdown.is_some() {
                for player in self.gathered() {
                    host.show_title(player, "minigame.cancelled", "");
                }
            }
            None
        } else {
            let mut left = match countdown {
                Some(left) => left,
                None => {
                    let secs = self.settings.countdown_secs;
                    for player in self.gathered() {
                        host.tell(player, &format!("The game starts in {secs} seconds"));
                    }
                    u64::from(secs) * TICKS_PER_SECOND
                }
            };
            if count >= self.settings.max_players as usize {
                left = left.min(u64::from(self.settings.full_countdown_secs) * TICKS_PER_SECOND);
            }
            Some(left.max(1))
        };
        self.state.phase = Phase::Waiting { countdown };
    }

    /// Tells the hub the phase, with the players now.
    fn tell_phase(&mut self, host: &mut dyn Host) {
        let phase = match self.state.phase {
            Phase::Waiting { .. } => NetworkPhase::Waiting,
            Phase::Playing => NetworkPhase::Playing,
            Phase::Ending { .. } | Phase::Closed => NetworkPhase::Ending,
        };
        // off the network it is `unavailable`, and the hub logs its own failures
        let _ = host.set_phase(phase);
    }

    /// The round starts: the teams are made, and told to the server, whose players of a team
    /// do not hurt each other, and the game puts the players in place.
    fn start(&mut self, host: &mut dyn Host) {
        let players = self.gathered();
        if players.len() < self.settings.min_players as usize {
            self.state.phase = Phase::Waiting { countdown: None };
            return;
        }
        let teams = self.settings.teams.len();
        for (index, &player) in players.iter().enumerate() {
            if let Some(member) = self.state.roster.get_mut(player) {
                member.team = (teams > 0).then_some(index % teams.max(1));
                member.out = None;
                member.survived = 0;
                let team = member.team.map(|team| self.settings.teams[team].as_str());
                host.set_team(player, team);
            }
            reset(host, &self.settings, player);
        }
        self.state.roster.elapsed = 0;
        self.state.roster.outs = 0;
        self.state.phase = Phase::Playing;
        for &player in &players {
            host.show_title(player, "minigame.go", "");
        }
        self.tell_phase(host);
        let (game, mut ctx) = self.parts(host);
        game.on_start(&mut ctx);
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

    /// The round is over: the standings go to the hub, and the podium shows.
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
        self.state.standings = standings;
        self.state.phase = Phase::Ending {
            left: (u64::from(self.settings.ending_secs) * TICKS_PER_SECOND).max(1),
        };
        if !self.state.reported {
            self.state.reported = true;
            let results = self.results();
            if let Err(why) = host.report(&results) {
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
        let subtitle = match winners.len() {
            0 => String::new(),
            _ => format!("Winner: {}", winners.join(", ")),
        };
        let mut podium = vec!["Game over".to_string()];
        for standing in &self.state.standings {
            if let Some(member) = self.state.roster.get(standing.player) {
                podium.push(format!(
                    "{}. {} ({})",
                    standing.placement, member.name, standing.score
                ));
            }
        }
        for player in self.connected() {
            let won = self
                .state
                .standings
                .iter()
                .any(|standing| standing.player == player && standing.won);
            let title = if won {
                "minigame.victory"
            } else {
                "minigame.defeat"
            };
            host.set_game_mode(player, self.settings.idle_mode);
            host.set_health(player, 20);
            host.show_title(player, title, &subtitle);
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

    /// The podium is over: everyone goes back to the lobby.
    fn close(&mut self, host: &mut dyn Host) {
        self.state.phase = Phase::Closed;
        for player in self.connected() {
            self.send_to_lobby(host, player);
        }
    }

    /// Asks the hub for a lobby for `player`; asked again later when it fails.
    fn send_to_lobby(&mut self, host: &mut dyn Host, player: PlayerId) {
        match host.to_lobby(player) {
            Ok(()) => {}
            // off the network: there is no lobby to go to
            Err(why) if why == "unavailable" => {
                host.tell(player, "There is no lobby to go back to");
            }
            Err(why) => {
                host.log(&format!(
                    "could not send player {player} to the lobby: {why}"
                ));
                self.retry_lobby(player);
            }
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
                    host.tell(player, "The lobby could not be reached: trying again");
                    self.retry_lobby(player);
                }
            }
        }
    }

    /// The coins the hub credited for the results: each player connected is told its own.
    pub fn report_result(&mut self, host: &mut dyn Host, credited: Result<Vec<Credit>, String>) {
        match credited {
            Ok(credits) => {
                for credit in credits {
                    let member = self.state.roster.members.iter().find(|member| {
                        member.connected && member.account.as_deref() == Some(&credit.account)
                    });
                    if let Some(member) = member {
                        host.tell(member.id, &format!("+{} coins", credit.coins));
                    }
                }
            }
            Err(why) => host.log(&format!("the hub did not take the results: {why}")),
        }
    }

    /// A player broke a block.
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

    /// A command: `/lobby` is the kit's, the others the game's.
    pub fn command(
        &mut self,
        host: &mut dyn Host,
        name: &str,
        args: &[String],
        player: PlayerId,
    ) -> Result<String, String> {
        if name == "lobby" {
            self.send_to_lobby(host, player);
            return Ok("Back to the lobby...".to_string());
        }
        let (game, mut ctx) = self.parts(host);
        let answer = game.command(&mut ctx, name, args, player);
        self.check_over(host);
        answer
    }

    /// Sends each connected player its side panel, when it changed.
    fn refresh_sidebars(&mut self, host: &mut dyn Host) {
        let title = sidebar::clip(&self.settings.title);
        for player in self.connected() {
            let lines = match self.state.phase {
                Phase::Waiting { countdown } => {
                    sidebar::waiting(&self.settings, &self.state.roster.members, countdown)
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

/// Heals, feeds and empties `player`, in the idle mode.
fn reset(host: &mut dyn Host, settings: &Settings, player: PlayerId) {
    host.set_game_mode(player, settings.idle_mode);
    host.set_health(player, 20);
    host.set_hunger(player, 20);
    host.clear_inventory(player);
}

/// Makes `player` a spectator: emptied, healed, in the idle mode, at the spectators' spawn,
/// which it respawns at.
pub(crate) fn make_spectator(host: &mut dyn Host, settings: &Settings, player: PlayerId) {
    reset(host, settings, player);
    host.teleport(player, settings.spectator_spawn);
    host.set_spawn(player, Some(settings.spectator_spawn));
}
