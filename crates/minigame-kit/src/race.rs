//! The bookkeeping of a race against the clock, shared by The Maze (`games/course/`) and
//! The Skyway (`games/skyway/`): from a start through checkpoints to a finish (three by
//! default, [`SECTIONS`] sections; a track may have more, [`Track::finish`]), a fall taking a
//! runner back to its last checkpoint, or to a rest past it where the track has some
//! ([`Track::rest_at`]). The game says where its checkpoints are and when
//! a runner fell ([`Track`]); [`Race`] does the rest:
//!
//! - each runner's progress, its time once it finished, and the medal of its time ([`Medals`]);
//! - the gates of a race of three or more: once the places of a checkpoint are taken, those
//!   still behind it are out ([`gate_places`]);
//! - the ghosts: each run is recorded, a player's best is kept (on the hub too, under
//!   [`Track::ghost_course`]), and at the next start each player races the best ghost of another
//!   player (its own when alone), reading its gap to it at each checkpoint;
//! - the live ranking, the bar at the top, the side panel, the action bar and the results.
//!
//! [`Race::tick`] returns what happened to each runner ([`Moment`]), so that the game adds its
//! own: The Maze its "Checkpoint!" title, The Skyway the title of the next section and its kit.

use rustcraft_modapi::client::{lang, lang_line, HudEntry, RoundHud};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::{GameMode, LangText, PlayerId, Vec3};
use serde::{Deserialize, Serialize};

use crate::game::{Ctx, ResultLine, Standing, TICKS_PER_SECOND};
use crate::ghost;
use crate::hud::MAX_ENTRIES;

/// The sections of a race, between its checkpoints, unless its track says otherwise
/// ([`Track::finish`]).
pub const SECTIONS: usize = 4;
/// The checkpoints of a race, the start (0) and the finish ([`FINISH`]) included.
pub const CHECKPOINTS: usize = SECTIONS + 1;
/// The index of the finish among the checkpoints.
pub const FINISH: usize = SECTIONS;

/// The height of a player's body: the server's `PLAYER_HEIGHT`. Its feet are half of it under
/// the centre a position gives.
const PLAYER_HEIGHT: f32 = 1.8;
/// The seconds left from which the clock of the bar shows red.
const URGENT_SECS: u64 = 30;

/// The medals of a time, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Medal {
    /// The time of the course's maker: the expert line all the way, hardly a step wasted.
    Ember,
    Gold,
    Silver,
    Bronze,
}

impl Medal {
    pub const ALL: [Medal; 4] = [Medal::Ember, Medal::Gold, Medal::Silver, Medal::Bronze];

    /// The key of its name in the lang files (`race.medal.<name>`), for the side panel.
    pub fn name(self) -> &'static str {
        match self {
            Medal::Ember => "minigame.race.medal.ember",
            Medal::Gold => "minigame.race.medal.gold",
            Medal::Silver => "minigame.race.medal.silver",
            Medal::Bronze => "minigame.race.medal.bronze",
        }
    }

    /// The key of `, <name> medal` in the lang files, after a time in the chat and the action
    /// bar.
    fn chat_key(self) -> &'static str {
        match self {
            Medal::Ember => "minigame.race.chat.medal.ember",
            Medal::Gold => "minigame.race.chat.medal.gold",
            Medal::Silver => "minigame.race.chat.medal.silver",
            Medal::Bronze => "minigame.race.chat.medal.bronze",
        }
    }

    /// The key of its title in the lang files (`course.medal.<name>`, shared by the races).
    pub fn key(self) -> &'static str {
        match self {
            Medal::Ember => "course.medal.ember",
            Medal::Gold => "course.medal.gold",
            Medal::Silver => "course.medal.silver",
            Medal::Bronze => "course.medal.bronze",
        }
    }

    /// The key of the line of a time with it in the results (`course.results.<name>`).
    pub fn result_key(self) -> &'static str {
        match self {
            Medal::Ember => "course.results.ember",
            Medal::Gold => "course.results.gold",
            Medal::Silver => "course.results.silver",
            Medal::Bronze => "course.results.bronze",
        }
    }
}

/// The time each medal asks at most, in milliseconds, in the order of [`Medal::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Medals(pub [u64; 4]);

impl Medals {
    /// The best medal `time_ms` earns, if any.
    pub fn of(&self, time_ms: u64) -> Option<Medal> {
        Medal::ALL
            .into_iter()
            .zip(self.0)
            .find(|&(_, limit)| time_ms <= limit)
            .map(|(medal, _)| medal)
    }

    /// The time `medal` asks at most.
    pub fn time(&self, medal: Medal) -> u64 {
        self.0[medal as usize]
    }
}

/// The places of each gate, the checkpoints between the start and the finish, in a race of
/// `players`: once that many players passed a gate, those still behind it are out. The last
/// gate leaves two for the end; a race of fewer than three has no gate.
pub fn gate_places(players: usize) -> Option<[usize; SECTIONS - 1]> {
    let places = gate_places_of(players, SECTIONS)?;
    Some(std::array::from_fn(|gate| places[gate]))
}

/// [`gate_places`] in a race of `sections` sections: a gate at each of its `sections - 1`
/// checkpoints.
pub fn gate_places_of(players: usize, sections: usize) -> Option<Vec<usize>> {
    let gates = sections.saturating_sub(1);
    if players < 3 || gates == 0 {
        return None;
    }
    let out = players - 2;
    Some(
        (1..=gates)
            .map(|gate| players - (gate * out).div_ceil(gates))
            .collect(),
    )
}

/// How far a player went: its last checkpoint, when it reached it (milliseconds since the
/// start), and its time if it finished.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub checkpoint: usize,
    pub reached_ms: u64,
    pub finished_ms: Option<u64>,
}

impl Run {
    /// The key a player ranks by, the smallest first: the farthest checkpoint, then the soonest
    /// reached. A finisher ranks by its time.
    fn key(&self) -> (std::cmp::Reverse<usize>, u64) {
        (std::cmp::Reverse(self.checkpoint), self.reached_ms)
    }
}

/// The players by rank, with their placement (1 for the first; equal runs share it).
pub fn ranking<T: Copy>(runs: &[(T, Run)]) -> Vec<(T, Run, u32)> {
    let mut sorted: Vec<(T, Run)> = runs.to_vec();
    sorted.sort_by_key(|(_, run)| run.key());
    let mut ranked: Vec<(T, Run, u32)> = Vec::with_capacity(sorted.len());
    for (index, (player, run)) in sorted.into_iter().enumerate() {
        let placement = match ranked.last() {
            Some((_, previous, placement)) if previous.key() == run.key() => *placement,
            _ => index as u32 + 1,
        };
        ranked.push((player, run, placement));
    }
    ranked
}

/// `ms` as `m:ss.d`.
pub fn clock(ms: u64) -> String {
    let tenths = ms / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// The text over the hotbar of a player of the round, `elapsed_ms` since the start: its time
/// and its checkpoint, or its final time and its medal; a text of the lang files.
pub fn action_bar(elapsed_ms: u64, run: &Run, medals: &Medals) -> LangText {
    action_bar_of(elapsed_ms, run, medals, FINISH)
}

/// [`action_bar`] on a track whose finish is the checkpoint `finish`.
pub fn action_bar_of(elapsed_ms: u64, run: &Run, medals: &Medals, finish: usize) -> LangText {
    match run.finished_ms {
        Some(time) => match medals.of(time) {
            // ", gold medal", as in the chat: "médaille d'or" in French, not "médaille Or"
            Some(medal) => lang("minigame.race.bar.medal", &[&clock(time), medal.chat_key()]),
            None => lang("minigame.race.bar.finished", &[&clock(time)]),
        },
        None => lang(
            "minigame.race.bar.checkpoint",
            &[
                &clock(elapsed_ms),
                &run.checkpoint.to_string(),
                &(finish - 1).to_string(),
            ],
        ),
    }
}

/// A line of the side panel with a run: `{key}_time` with its time if it finished, else
/// `{key}_cp` with its checkpoint, after `args`.
fn progress_line(key: &str, args: &[&str], run: &Run, finish: usize) -> String {
    let mut all: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    let key = match run.finished_ms {
        Some(time) => {
            all.push(clock(time));
            format!("{key}_time")
        }
        None => {
            all.push(run.checkpoint.to_string());
            all.push((finish - 1).to_string());
            format!("{key}_cp")
        }
    };
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    lang_line(&key, &all)
}

/// The next gate still open: its checkpoint, and how many of its places are left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub checkpoint: usize,
    pub left: usize,
}

/// The side panel of the round: the time left, the medals, the next gate, the players ranked
/// (live), and the viewer's place, or that it watches. `ranked` is [`ranking`]'s, by name;
/// `viewer` its index there.
pub fn sidebar(
    seconds_left: u64,
    medals: &Medals,
    gate: Option<Gate>,
    ranked: &[(String, Run, u32)],
    viewer: Option<usize>,
) -> Vec<String> {
    sidebar_of(seconds_left, medals, gate, ranked, viewer, FINISH)
}

/// [`sidebar`] on a track whose finish is the checkpoint `finish`.
pub fn sidebar_of(
    seconds_left: u64,
    medals: &Medals,
    gate: Option<Gate>,
    ranked: &[(String, Run, u32)],
    viewer: Option<usize>,
    finish: usize,
) -> Vec<String> {
    let time = |medal| clock(medals.time(medal));
    let medal_pair = |a: Medal, b: Medal| {
        lang_line(
            "minigame.race.sidebar.medals",
            &[a.name(), &time(a), b.name(), &time(b)],
        )
    };
    let mut lines = vec![
        lang_line(
            "minigame.race.sidebar.time_left",
            &[&format!("{}:{:02}", seconds_left / 60, seconds_left % 60)],
        ),
        medal_pair(Medal::Ember, Medal::Gold),
        medal_pair(Medal::Silver, Medal::Bronze),
    ];
    if let Some(gate) = gate {
        let key = if gate.left == 1 {
            "minigame.race.sidebar.gate_one"
        } else {
            "minigame.race.sidebar.gate_many"
        };
        lines.push(lang_line(
            key,
            &[&gate.checkpoint.to_string(), &gate.left.to_string()],
        ));
    }
    lines.push(String::new());
    // 15 lines at most: the first ones, then how many more
    let rows = 15 - lines.len() - 3;
    let shown = if ranked.len() <= rows + 1 {
        ranked.len()
    } else {
        rows
    };
    for (name, run, placement) in &ranked[..shown] {
        let name: String = name.chars().take(16).collect();
        lines.push(progress_line(
            "minigame.race.sidebar.row",
            &[&placement.to_string(), &name],
            run,
            finish,
        ));
    }
    if shown < ranked.len() {
        lines.push(lang_line(
            "minigame.sidebar.more",
            &[&(ranked.len() - shown).to_string()],
        ));
    }
    lines.push(String::new());
    lines.push(match viewer.and_then(|index| ranked.get(index)) {
        Some((_, run, placement)) => progress_line(
            "minigame.race.sidebar.you",
            &[&placement.to_string()],
            run,
            finish,
        ),
        None => lang_line("minigame.spectating", &[]),
    });
    lines
}

/// The course of a race, as [`Race`] reads it: its checkpoints, falls and medals. Positions are
/// a player's feet.
pub trait Track {
    /// The course the hub keeps the ghosts and records of its runs under: a run of one course
    /// is no ghost on another.
    fn ghost_course(&self) -> String;
    /// The checkpoint whose zone the feet `at` are in, if any (0 the start, [`Track::finish`]
    /// the finish).
    fn checkpoint_at(&self, at: [f32; 3]) -> Option<usize>;
    /// Whether the feet `at` of a player whose last checkpoint is `checkpoint` fell off.
    fn fallen(&self, at: [f32; 3], checkpoint: usize) -> bool;
    /// Where a player goes back to once it reached `checkpoint` and fell.
    fn respawn(&self, checkpoint: usize) -> [f32; 3];
    /// Where the `count` players of a round start.
    fn start_positions(&self, count: usize) -> Vec<[f32; 3]>;
    /// The medals of its times.
    fn medals(&self) -> Medals;
    /// The index of its finish among its checkpoints: its sections, [`FINISH`] by default.
    fn finish(&self) -> usize {
        FINISH
    }
    /// Where the runner of the lane `lane` goes back to once it reached `checkpoint` and fell:
    /// [`Track::respawn`] by default. A track that gives each runner a lane of its own (The
    /// Chambers) says where in that lane; a runner's lane is its rank among the starts of
    /// [`Track::start_positions`].
    fn lane_respawn(&self, lane: usize, checkpoint: usize) -> [f32; 3] {
        let _ = lane;
        self.respawn(checkpoint)
    }
    /// The rest of the section after `checkpoint` whose zone the feet `at` are in, if any, the
    /// first one of the section 0. A rest is only a nearer place to go back to after a fall: it
    /// counts for no rank, gate, score, time or ghost, and the game gives nothing there. None by
    /// default: a track without rests.
    fn rest_at(&self, at: [f32; 3], checkpoint: usize) -> Option<usize> {
        let _ = (at, checkpoint);
        None
    }
    /// Where a runner that reached the rest `rest` of the section after `checkpoint` goes back to
    /// once it fell.
    fn rest_respawn(&self, checkpoint: usize, rest: usize) -> [f32; 3] {
        let _ = rest;
        self.respawn(checkpoint)
    }
    /// Whether a round of `runners` records their runs and plays them ghosts. True by default;
    /// a track that gives each runner a lane of its own says false for a race of several, where
    /// a run recorded in one lane would play in another.
    fn has_ghosts(&self, runners: usize) -> bool {
        let _ = runners;
        true
    }
    /// The checkpoint whose zone the feet `at` of `player` are in, if any: by default
    /// [`Track::checkpoint_at`], the same for every runner. A track whose checkpoints open to a
    /// runner only once it did what their section asks (La Ligne Rouge: each of its targets
    /// struck down) says none until then.
    fn checkpoint_of(&self, player: PlayerId, at: [f32; 3]) -> Option<usize> {
        let _ = player;
        self.checkpoint_at(at)
    }
    /// The text over the hotbar of `player`, `elapsed_ms` since the start, which has gone as far
    /// as `run`: by default its time and its checkpoint, or its final time and its medal
    /// ([`action_bar_of`]).
    fn action_bar_for(&self, player: PlayerId, elapsed_ms: u64, run: &Run) -> LangText {
        let _ = player;
        action_bar_of(elapsed_ms, run, &self.medals(), self.finish())
    }
}

/// What happened to a runner in a tick of [`Race::tick`], for the game to add its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// It reached `checkpoint` for the first time (the track's finish: it finished). The race already
    /// told it its time, and at the finish showed its medal; the title of a checkpoint is the
    /// game's.
    Reached { player: PlayerId, checkpoint: usize },
    /// It fell, and was taken back to `checkpoint`, its last, or to a rest past it
    /// ([`Track::rest_at`]).
    Fell { player: PlayerId, checkpoint: usize },
}

/// How far a player went, kept across ticks and reloads.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Progress {
    player: PlayerId,
    /// Its last checkpoint: 0 the start, the track's finish the finish.
    checkpoint: usize,
    /// When it reached it, in milliseconds since the start.
    reached_ms: u64,
    /// Its time, once it finished.
    finished_ms: Option<u64>,
    /// How many times it fell.
    falls: u32,
    /// Its lane: its rank among the starts of the round ([`Track::lane_respawn`]).
    lane: usize,
    /// The rests it reached past its checkpoint, the farthest counted from 1: 0 for none
    /// ([`Track::rest_at`]).
    #[serde(default)]
    rest: usize,
}

impl Progress {
    /// Where it goes back to once it fell: its farthest rest past its checkpoint, else its
    /// checkpoint.
    fn back(&self, track: &dyn Track) -> [f32; 3] {
        match self.rest.checked_sub(1) {
            Some(rest) => track.rest_respawn(self.checkpoint, rest),
            None => track.lane_respawn(self.lane, self.checkpoint),
        }
    }

    fn run(&self) -> Run {
        Run {
            checkpoint: self.checkpoint,
            reached_ms: self.reached_ms,
            finished_ms: self.finished_ms,
        }
    }
}

/// The best run of a player, kept as a ghost by the server.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Best {
    player: PlayerId,
    ghost: u64,
    time_ms: u64,
}

/// A ghost played to a player during the round.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Chase {
    viewer: PlayerId,
    ghost: u64,
    playback: u64,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// The state of a race: each player's progress, the ghosts and the gates. Kept in the game's
/// state, across reloads.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Race {
    /// The longest a round lasts, in seconds: then the players still on the course are ranked by
    /// how far they went.
    limit_secs: u64,
    progress: Vec<Progress>,
    /// Each player's best run, from this instance or the hub.
    bests: Vec<Best>,
    /// The ghost each player races this round.
    chases: Vec<Chase>,
    /// The bests asked of the hub, by the number of the request.
    loads: Vec<(u64, PlayerId)>,
    /// The places of each gate, in a race of three or more, and how many gates closed.
    gates: Option<Vec<usize>>,
    closed: usize,
    /// The index of the finish of the track of the round ([`Track::finish`]).
    finish: usize,
}

impl Race {
    /// A race whose rounds last `limit_secs` at most.
    pub fn new(limit_secs: u64) -> Self {
        Race {
            limit_secs,
            progress: Vec::new(),
            bests: Vec::new(),
            chases: Vec::new(),
            loads: Vec::new(),
            gates: None,
            closed: 0,
            finish: FINISH,
        }
    }

    /// Makes the rounds from the next on last `limit_secs` at most: a track of another length.
    pub fn set_limit_secs(&mut self, limit_secs: u64) {
        self.limit_secs = limit_secs;
    }

    /// The index of the finish of the track of the round.
    pub fn finish(&self) -> usize {
        self.finish
    }

    fn get(&self, player: PlayerId) -> Progress {
        self.progress
            .iter()
            .find(|progress| progress.player == player)
            .copied()
            .unwrap_or(Progress {
                player,
                ..Default::default()
            })
    }

    fn get_mut(&mut self, player: PlayerId) -> &mut Progress {
        let index = match self.progress.iter().position(|p| p.player == player) {
            Some(index) => index,
            None => {
                self.progress.push(Progress {
                    player,
                    ..Default::default()
                });
                self.progress.len() - 1
            }
        };
        &mut self.progress[index]
    }

    /// How far `player` went this round.
    pub fn run(&self, player: PlayerId) -> Run {
        self.get(player).run()
    }

    /// How many times `player` fell this round.
    pub fn falls(&self, player: PlayerId) -> u32 {
        self.get(player).falls
    }

    /// The lane of `player` this round: its rank among the starts ([`Track::lane_respawn`]).
    pub fn lane(&self, player: PlayerId) -> usize {
        self.get(player).lane
    }

    /// Whether this round has gates: a race of three or more.
    pub fn has_gates(&self) -> bool {
        self.gates.is_some()
    }

    /// The seconds left of the round.
    pub fn seconds_left(&self, ctx: &Ctx) -> u64 {
        self.limit_secs
            .saturating_sub(ctx.elapsed_ticks() / TICKS_PER_SECOND)
    }

    /// The participants by rank, with their placement.
    pub fn ranking(&self, ctx: &Ctx) -> Vec<(PlayerId, Run, u32)> {
        let runs: Vec<(PlayerId, Run)> = ctx
            .participants()
            .into_iter()
            .map(|player| (player, self.run(player)))
            .collect();
        ranking(&runs)
    }

    fn best(&self, player: PlayerId) -> Option<&Best> {
        self.bests.iter().find(|best| best.player == player)
    }

    /// The ghost of `player`'s best run and its time, if it has one: the run it just finished
    /// when that was its best, for a game to play it back (`Host::play_replay`). The race keeps
    /// it; the game does not forget it.
    pub fn best_ghost(&self, player: PlayerId) -> Option<(u64, u64)> {
        self.best(player).map(|best| (best.ghost, best.time_ms))
    }

    /// Keeps `ghost` of `player`'s run of `time_ms` when it is its best, and tells the hub;
    /// else lets it go.
    fn keep(&mut self, ctx: &mut Ctx, course: &str, player: PlayerId, ghost: u64, time_ms: u64) {
        if self
            .best(player)
            .is_some_and(|best| best.time_ms <= time_ms)
        {
            ctx.host.forget_ghost(ghost);
            return;
        }
        if let Some(account) = ctx.host.account(player) {
            // the hub answers in `on_ghost_saved`; nothing to do with a refusal
            let _ = ctx.host.save_ghost(ghost, course, &account, time_ms);
        }
        self.set_best(ctx, player, ghost, time_ms);
    }

    fn set_best(&mut self, ctx: &mut Ctx, player: PlayerId, ghost: u64, time_ms: u64) {
        if let Some(old) = self.bests.iter().position(|best| best.player == player) {
            let old = self.bests.remove(old);
            if !self.chases.iter().any(|chase| chase.ghost == old.ghost) {
                ctx.host.forget_ghost(old.ghost);
            }
        }
        self.bests.push(Best {
            player,
            ghost,
            time_ms,
        });
    }

    /// Each participant races the fastest best of another one, else its own.
    fn start_chases(&mut self, ctx: &mut Ctx) {
        let participants = ctx.participants();
        for &viewer in &participants {
            let fastest = |of_others: bool| {
                self.bests
                    .iter()
                    .filter(|best| participants.contains(&best.player))
                    .filter(|best| (best.player != viewer) == of_others)
                    .min_by_key(|best| best.time_ms)
                    .cloned()
            };
            let Some(best) = fastest(true).or_else(|| fastest(false)) else {
                continue;
            };
            let colour = ctx.colour_of(best.player);
            if let Some(playback) = ctx.host.play_ghost(&[viewer], best.ghost, 0, colour) {
                self.chases.push(Chase {
                    viewer,
                    ghost: best.ghost,
                    playback,
                });
            }
        }
    }

    /// The next gate still open, and how many of its places are left.
    pub fn next_gate(&self, ctx: &Ctx) -> Option<Gate> {
        let places = *self.gates.as_ref()?.get(self.closed)?;
        let checkpoint = self.closed + 1;
        let through = ctx
            .participants()
            .into_iter()
            .filter(|&player| self.get(player).checkpoint >= checkpoint)
            .count();
        Some(Gate {
            checkpoint,
            left: places.saturating_sub(through),
        })
    }

    /// Closes the gates whose places are all taken: the players still behind them are out.
    fn close_gates(&mut self, ctx: &mut Ctx) {
        while let Some(gate) = self.next_gate(ctx).filter(|gate| gate.left == 0) {
            self.closed = gate.checkpoint;
            let behind: Vec<PlayerId> = ctx
                .alive()
                .into_iter()
                .filter(|&player| self.get(player).checkpoint < gate.checkpoint)
                .collect();
            if behind.is_empty() {
                continue;
            }
            let names: Vec<String> = behind.iter().map(|&player| ctx.name(player)).collect();
            self.stop_ghosts(ctx, &behind);
            for &player in &behind {
                ctx.eliminate(player);
            }
            ctx.tell_all_lang(&lang(
                "minigame.race.chat.gate_closed",
                &[&gate.checkpoint.to_string(), &names.join(", ")],
            ));
        }
    }

    /// The round is over for `players`: their ghosts stop, and the runs they did not finish
    /// are let go.
    fn stop_ghosts(&mut self, ctx: &mut Ctx, players: &[PlayerId]) {
        for &player in players {
            if let Some(unfinished) = ctx.host.record_stop(player) {
                ctx.host.forget_ghost(unfinished);
            }
        }
        let (stopped, kept): (Vec<Chase>, Vec<Chase>) = std::mem::take(&mut self.chases)
            .into_iter()
            .partition(|chase| players.contains(&chase.viewer));
        self.chases = kept;
        for chase in stopped {
            ctx.host.stop_ghost(chase.playback);
        }
    }

    /// The round starts: every player on the start, in adventure, its spawn there, its run
    /// recorded, and its best asked of the hub when it has none here yet; each races a ghost.
    /// `welcome`, a key of the lang files, is told to everyone, then the gates of a race of
    /// three or more.
    pub fn start(&mut self, ctx: &mut Ctx, track: &dyn Track, welcome: &str) {
        self.progress.clear();
        let players = ctx.alive();
        self.finish = track.finish();
        self.gates = gate_places_of(players.len(), self.finish);
        self.closed = 0;
        let course = track.ghost_course();
        let ghosts = track.has_ghosts(players.len());
        let starts = track.start_positions(players.len());
        for (lane, (&player, at)) in players.iter().zip(starts).enumerate() {
            ctx.host.teleport(player, vec3(at));
            ctx.host
                .set_spawn(player, Some(vec3(track.lane_respawn(lane, 0))));
            ctx.host.set_game_mode(player, GameMode::Adventure);
            self.progress.push(Progress {
                player,
                lane,
                ..Default::default()
            });
            if !ghosts {
                continue;
            }
            ctx.host.record_start(player);
            // the best on the hub, for the next start
            if self.best(player).is_none() {
                if let Some(account) = ctx.host.account(player) {
                    if let Ok(request) = ctx.host.load_ghost(&course, Some(&account)) {
                        self.loads.push((request, player));
                    }
                }
            }
        }
        if ghosts {
            self.start_chases(ctx);
        }
        ctx.tell_all_lang(&lang(welcome, &[]));
        if let Some(places) = &self.gates {
            ctx.tell_all_lang(&lang("minigame.race.chat.gates", &[&places[0].to_string()]));
        }
    }

    /// A tick of the round: the checkpoints reached (the chat line with the gap to the ghost,
    /// the medal at the finish, the run kept as a ghost), the falls taken back, the action bars,
    /// and the gates. Returns what happened, for the game to add its own.
    pub fn tick(&mut self, ctx: &mut Ctx, track: &dyn Track) -> Vec<Moment> {
        let mut moments = Vec::new();
        let now = ctx.elapsed_ms();
        let show = ctx.elapsed_ticks().is_multiple_of(2);
        let medals = track.medals();
        let finish = self.finish;
        for player in ctx.alive() {
            let Some(centre) = ctx.host.position(player) else {
                continue;
            };
            let feet = [centre.x, centre.y - PLAYER_HEIGHT / 2.0, centre.z];
            let reached = track.checkpoint_of(player, feet);
            let progress = *self.get_mut(player);
            let mut changed = false;
            if progress.finished_ms.is_none() {
                if let Some(index) = reached.filter(|&index| index > progress.checkpoint) {
                    let entry = self.get_mut(player);
                    entry.checkpoint = index;
                    entry.reached_ms = now;
                    entry.rest = 0;
                    changed = true;
                    let back = track.lane_respawn(progress.lane, index);
                    ctx.host.set_spawn(player, Some(vec3(back)));
                    let name = ctx.name(player);
                    // the gap to the ghost it races, where it stands
                    let gap = self
                        .chases
                        .iter()
                        .find(|chase| chase.viewer == player)
                        .and_then(|chase| ctx.host.ghost_time_near(chase.ghost, centre))
                        .map(|ghost_ms| format!(" ({})", ghost::gap(now, u64::from(ghost_ms))))
                        .unwrap_or_default();
                    if index == finish {
                        self.get_mut(player).finished_ms = Some(now);
                        let time = clock(now);
                        let medal = medals.of(now);
                        let title = medal.map_or("course.finished", |medal| medal.key());
                        ctx.host.show_title(player, title, &time);
                        let medal = medal.map_or("", Medal::chat_key);
                        let text =
                            lang("minigame.race.chat.finished", &[&name, &time, medal, &gap]);
                        ctx.tell_all_lang(&text);
                        if let Some(run) = ctx.host.record_stop(player) {
                            self.keep(ctx, &track.ghost_course(), player, run, now);
                        }
                    } else {
                        let text = lang(
                            "minigame.race.chat.checkpoint",
                            &[
                                &index.to_string(),
                                &(finish - 1).to_string(),
                                &clock(now),
                                &gap,
                            ],
                        );
                        ctx.host.tell_lang(player, &text);
                    }
                    moments.push(Moment::Reached {
                        player,
                        checkpoint: index,
                    });
                }
            }
            let mut progress = self.get(player);
            let rest = track.rest_at(feet, progress.checkpoint);
            if let Some(rest) = rest.filter(|&rest| rest >= progress.rest) {
                progress.rest = rest + 1;
                self.get_mut(player).rest = progress.rest;
                let back = vec3(progress.back(track));
                ctx.host.set_spawn(player, Some(back));
                ctx.host
                    .tell_lang(player, &lang("minigame.race.chat.rest", &[]));
                ctx.host.play_sound_for(player, "ui/click", 1.0, 1.4);
            }
            if track.fallen(feet, progress.checkpoint) {
                ctx.host.teleport(player, vec3(progress.back(track)));
                self.get_mut(player).falls += 1;
                moments.push(Moment::Fell {
                    player,
                    checkpoint: progress.checkpoint,
                });
            }
            if show || changed {
                let text = track.action_bar_for(player, now, &self.run(player));
                ctx.host.action_bar_lang(player, &text);
            }
        }
        self.close_gates(ctx);
        if self.is_over(ctx) {
            let participants = ctx.participants();
            self.stop_ghosts(ctx, &participants);
        }
        moments
    }

    /// A participant left: its ghosts stop.
    pub fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        self.stop_ghosts(ctx, &[player]);
    }

    /// A best from the hub, for a player who has none here yet.
    pub fn on_ghost_loaded(
        &mut self,
        ctx: &mut Ctx,
        request: u64,
        ghost: Result<Option<LoadedGhost>, String>,
    ) {
        let Some(index) = self.loads.iter().position(|(asked, _)| *asked == request) else {
            return;
        };
        let (_, player) = self.loads.remove(index);
        let Ok(Some(loaded)) = ghost else {
            return;
        };
        if self
            .best(player)
            .is_some_and(|best| best.time_ms <= loaded.time_ms)
        {
            ctx.host.forget_ghost(loaded.ghost);
        } else {
            self.set_best(ctx, player, loaded.ghost, loaded.time_ms);
        }
    }

    /// The time is up, or every player not out finished.
    pub fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.elapsed_ticks() >= self.limit_secs * TICKS_PER_SECOND
            || ctx
                .alive()
                .into_iter()
                .all(|player| self.get(player).finished_ms.is_some())
    }

    /// A finisher, free at the finish, watches the others race, its camera following one of
    /// them.
    pub fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player) && self.get(player).finished_ms.is_none()
    }

    /// The standings: each finisher with its time, the best one winning; the score is the
    /// checkpoints reached.
    pub fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        self.ranking(ctx)
            .into_iter()
            .map(|(player, run, placement)| Standing {
                player,
                placement,
                won: run.finished_ms.is_some() && placement == 1,
                score: run.checkpoint as i64,
                time_ms: run.finished_ms,
            })
            .collect()
    }

    /// The players chose to play again: their progress goes, and the ghosts of the round stop;
    /// the bests stay for the next start.
    pub fn reset(&mut self, ctx: &mut Ctx) {
        let players: Vec<PlayerId> = self.progress.iter().map(|p| p.player).collect();
        self.stop_ghosts(ctx, &players);
        self.progress.clear();
    }

    /// The track changes between two rounds: the bests held, runs of the other track, are let
    /// go, and those asked of the hub are no longer waited for. The next round asks the hub for
    /// the new track's.
    pub fn forget_bests(&mut self, ctx: &mut Ctx) {
        for best in std::mem::take(&mut self.bests) {
            if !self.chases.iter().any(|chase| chase.ghost == best.ghost) {
                ctx.host.forget_ghost(best.ghost);
            }
        }
        self.loads.clear();
    }

    /// The bar at the top: the time left, and the leaders, each one's time once it finished,
    /// else its checkpoint. `objective` is the key of the objective, `gated` its key in a race
    /// with gates.
    pub fn hud(&self, ctx: &Ctx, viewer: PlayerId, objective: &str, gated: &str) -> RoundHud {
        let left = self.seconds_left(ctx);
        let entries = self
            .ranking(ctx)
            .into_iter()
            .take(MAX_ENTRIES)
            .map(|(player, run, _)| HudEntry {
                label: ctx.name(player),
                // the checkpoints passed out of those before the finish, as the action bar and
                // the side panel count them; a finisher shows its time
                value: match run.finished_ms {
                    Some(ms) => clock(ms),
                    None => format!("{}/{}", run.checkpoint, self.finish - 1),
                },
                color: ctx.colour_of(player),
                you: player == viewer,
                out: !ctx.is_alive(player),
            })
            .collect();
        RoundHud {
            clock: crate::sidebar::clock(left * TICKS_PER_SECOND),
            urgent: left <= URGENT_SECS,
            entries,
            objective: if self.gates.is_some() {
                gated
            } else {
                objective
            }
            .to_string(),
        }
    }

    /// The side panel of `viewer`: the time left, the medals, the next gate and the ranking.
    pub fn sidebar(&self, ctx: &Ctx, viewer: PlayerId, medals: &Medals) -> Vec<String> {
        let ranking = self.ranking(ctx);
        let viewer = ranking.iter().position(|(player, ..)| {
            *player == viewer && ctx.member(*player).is_some_and(|m| m.alive())
        });
        let named: Vec<(String, Run, u32)> = ranking
            .into_iter()
            .map(|(player, run, placement)| (ctx.name(player), run, placement))
            .collect();
        sidebar_of(
            self.seconds_left(ctx),
            medals,
            self.next_gate(ctx),
            &named,
            viewer,
            self.finish,
        )
    }
}

/// A line of the results: a finisher's time and its medal; the checkpoints the others passed out
/// of those before the finish, as the action bar counts them.
pub fn result_line(medals: &Medals, standing: &Standing) -> ResultLine {
    result_line_of(medals, standing, FINISH)
}

/// [`result_line`] on a track whose finish is the checkpoint `finish`.
pub fn result_line_of(medals: &Medals, standing: &Standing, finish: usize) -> ResultLine {
    match standing.time_ms {
        Some(ms) => ResultLine {
            score: clock(ms),
            stat: medals
                .of(ms)
                .map_or("minigame.results.time", |medal| medal.result_key())
                .to_string(),
        },
        None => ResultLine {
            score: format!("{}/{}", standing.score, finish - 1),
            stat: "course.results.checkpoints".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gates_let_fewer_and_fewer_through() {
        assert_eq!(gate_places(1), None);
        assert_eq!(gate_places(2), None);
        assert_eq!(gate_places(3), Some([2, 2, 2]));
        assert_eq!(gate_places(4), Some([3, 2, 2]));
        assert_eq!(gate_places(5), Some([4, 3, 2]));
        assert_eq!(gate_places(16), Some([11, 6, 2]));
        for players in 3..=16 {
            let places = gate_places(players).unwrap();
            assert!(places[0] < players, "one out at least: {players}");
            assert!(places.windows(2).all(|p| p[0] >= p[1]));
            assert_eq!(places[SECTIONS - 2], 2, "two for the end");
        }
        // a longer track: a gate at each of its checkpoints, two for the end
        let places = gate_places_of(16, 13).unwrap();
        assert_eq!(places.len(), 12);
        assert!(places.windows(2).all(|p| p[0] >= p[1]), "{places:?}");
        assert_eq!((places[0], places[11]), (14, 2));
        assert_eq!(gate_places_of(16, 1), None);
        assert_eq!(
            gate_places(7).map(Vec::from),
            gate_places_of(7, SECTIONS),
            "the same as before"
        );
    }

    #[test]
    fn the_players_rank_by_their_time_then_how_far_they_went() {
        let run = |checkpoint, reached_ms, finished: bool| Run {
            checkpoint,
            reached_ms,
            finished_ms: finished.then_some(reached_ms),
        };
        let runs = [
            ('a', run(2, 30_000, false)),
            ('b', run(FINISH, 90_000, true)),
            ('c', run(2, 20_000, false)),
            ('d', run(FINISH, 70_000, true)),
            ('e', run(0, 0, false)),
            ('f', run(0, 0, false)),
        ];
        let ranked: Vec<(char, u32)> = ranking(&runs)
            .into_iter()
            .map(|(player, _, placement)| (player, placement))
            .collect();
        assert_eq!(
            ranked,
            [('d', 1), ('b', 2), ('c', 3), ('a', 4), ('e', 5), ('f', 5)]
        );
        let tie = [
            ('x', run(FINISH, 5000, true)),
            ('y', run(FINISH, 5000, true)),
        ];
        let placements: Vec<u32> = ranking(&tie).iter().map(|(_, _, p)| *p).collect();
        assert_eq!(placements, [1, 1]);
    }

    #[test]
    fn the_medals_of_a_time() {
        let medals = Medals([30_000, 40_000, 55_000, 80_000]);
        assert_eq!(medals.of(30_000), Some(Medal::Ember));
        assert_eq!(medals.of(30_001), Some(Medal::Gold));
        assert_eq!(medals.of(54_999), Some(Medal::Silver));
        assert_eq!(medals.of(80_000), Some(Medal::Bronze));
        assert_eq!(medals.of(80_001), None);
        assert_eq!(medals.time(Medal::Silver), 55_000);
        let standing = |time_ms, score| Standing {
            player: 1,
            placement: 1,
            won: true,
            score,
            time_ms,
        };
        let line = result_line(&medals, &standing(Some(38_450), 4));
        assert_eq!(
            (line.score.as_str(), line.stat.as_str()),
            ("0:38.4", "course.results.gold")
        );
        let line = result_line(&medals, &standing(Some(90_000), 4));
        assert_eq!(line.stat, "minigame.results.time");
        let line = result_line(&medals, &standing(None, 2));
        assert_eq!(line.stat, "course.results.checkpoints");
        // counted as the action bar counts them, out of the checkpoints before the finish
        let going = Run {
            checkpoint: 2,
            reached_ms: 40_000,
            finished_ms: None,
        };
        let bar = action_bar(61_250, &going, &medals);
        assert_eq!(line.score, format!("{}/{}", bar.args[1], bar.args[2]));
    }

    #[test]
    fn the_clock_the_action_bar_and_the_side_panel() {
        assert_eq!(clock(0), "0:00.0");
        assert_eq!(clock(83_450), "1:23.4");
        assert_eq!(clock(600_000), "10:00.0");
        let medals = Medals([30_000, 40_000, 55_000, 80_000]);
        let going = Run {
            checkpoint: 2,
            reached_ms: 40_000,
            finished_ms: None,
        };
        assert_eq!(
            action_bar(61_250, &going, &medals),
            lang("minigame.race.bar.checkpoint", &["1:01.2", "2", "3"])
        );
        let done = Run {
            checkpoint: FINISH,
            reached_ms: 38_450,
            finished_ms: Some(38_450),
        };
        assert_eq!(
            action_bar(90_000, &done, &medals),
            lang(
                "minigame.race.bar.medal",
                &["0:38.4", "minigame.race.chat.medal.gold"]
            )
        );
        let slow = Run {
            finished_ms: Some(83_450),
            ..done
        };
        assert_eq!(
            action_bar(90_000, &slow, &medals),
            lang("minigame.race.bar.finished", &["1:23.4"])
        );

        let ranked = vec![("ann".to_string(), done, 1), ("bob".to_string(), going, 2)];
        assert_eq!(
            sidebar(185, &medals, None, &ranked, Some(1)),
            [
                lang_line("minigame.race.sidebar.time_left", &["3:05"]),
                lang_line(
                    "minigame.race.sidebar.medals",
                    &[
                        "minigame.race.medal.ember",
                        "0:30.0",
                        "minigame.race.medal.gold",
                        "0:40.0"
                    ]
                ),
                lang_line(
                    "minigame.race.sidebar.medals",
                    &[
                        "minigame.race.medal.silver",
                        "0:55.0",
                        "minigame.race.medal.bronze",
                        "1:20.0"
                    ]
                ),
                String::new(),
                lang_line("minigame.race.sidebar.row_time", &["1", "ann", "0:38.4"]),
                lang_line("minigame.race.sidebar.row_cp", &["2", "bob", "2", "3"]),
                String::new(),
                lang_line("minigame.race.sidebar.you_cp", &["2", "2", "3"]),
            ]
        );
        let gate = Gate {
            checkpoint: 2,
            left: 1,
        };
        let lines = sidebar(185, &medals, Some(gate), &ranked, Some(0));
        assert_eq!(
            lines[3],
            lang_line("minigame.race.sidebar.gate_one", &["2", "1"])
        );
        let many: Vec<(String, Run, u32)> = (0..16)
            .map(|i| (format!("a_rather_long_player_name_{i}"), going, i + 1))
            .collect();
        let lines = sidebar(0, &medals, Some(gate), &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        // a name keeps 16 characters, the client cutting the line to 40 once translated
        assert!(
            lines.iter().all(|line| !line.contains("a_rather_long_pla")),
            "{lines:?}"
        );
        assert!(
            lines.contains(&lang_line("minigame.sidebar.more", &["9"])),
            "{lines:?}"
        );
        assert_eq!(
            lines.last().unwrap(),
            &lang_line("minigame.spectating", &[])
        );
    }
}
