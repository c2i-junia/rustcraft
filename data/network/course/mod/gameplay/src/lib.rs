//! The Maze's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) on the layout of the month (`common::layout_at`), picked when the
//! server starts. Every player starts on the gold start and jumps along the course, in adventure,
//! each section by its normal line or its expert one; a player who falls goes back to the last
//! checkpoint it reached. Its time runs in its action bar, the live ranking (checkpoint, then
//! time) and the times of the medals in the side panel. A player who reaches the finish stays
//! there, free, with the medal of its time; the round ends once everyone finished, or after
//! `TIME_LIMIT_SECS`. The hub gets each finisher's time (`time_ms`), the best one winning.
//!
//! A race of three players or more has gates: once the places of a checkpoint are taken, those
//! still behind it are out (`common::gate_places`), the last gate leaving two for the end.
//!
//! Each run is recorded as a ghost (`docs/MINIGAMES.md`, "Ghosts"): a player's best is kept, on
//! the hub too, and at the next start each player races the best ghost of another player (its
//! own when it is alone), and reads its gap to it at each checkpoint.

use common::{Course, Gate, Run, FINISH, PLAYER_HEIGHT, SECTIONS, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::hud::MAX_ENTRIES;
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    ghost, rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{CameraKey, CameraSubject, HudEntry, RoundHud};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::prelude::*;

/// The seconds left from which the clock of the bar shows red.
const URGENT_SECS: u64 = 30;

/// The course of `layout`, as the hub keeps its ghosts: a run of one layout is no ghost on
/// another.
fn ghost_course(layout: usize) -> String {
    format!("maze1-{layout:02}")
}

/// How far from the box the checkpoints the intro flies over may be, in blocks: within the
/// ground a client has around a player who waits there.
const SHOT_REACH: f32 = 88.0;

/// The layout of this month, by the clock of the server.
fn layout_now() -> usize {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    common::layout_at(secs)
}

/// A course kept across a reload as its layout, and laid again from it.
mod layout {
    use common::{Course, LAYOUTS};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(course: &Course, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(course.layout as u64)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Course, D::Error> {
        let layout = u64::deserialize(from)?;
        Ok(Course::new((layout as usize).min(LAYOUTS - 1)))
    }
}

/// How far a player went, kept across ticks and reloads.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Progress {
    player: PlayerId,
    /// Its last checkpoint: 0 the start, `FINISH` the finish.
    checkpoint: usize,
    /// When it reached it, in milliseconds since the start.
    reached_ms: u64,
    /// Its time, once it finished.
    finished_ms: Option<u64>,
    /// How many times it fell.
    falls: u32,
}

impl Progress {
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
struct Race {
    viewer: PlayerId,
    ghost: u64,
    playback: u64,
}

/// The state of the round: the layout, each player's progress, the ghosts and the gates. The
/// course itself is laid again from `common` after a reload.
#[derive(Serialize, Deserialize)]
struct Maze {
    #[serde(with = "layout", default)]
    course: Course,
    progress: Vec<Progress>,
    /// Each player's best run, from this instance or the hub.
    #[serde(default)]
    bests: Vec<Best>,
    /// The ghost each player races this round.
    #[serde(default)]
    races: Vec<Race>,
    /// The bests asked of the hub, by the number of the request.
    #[serde(default)]
    loads: Vec<(u64, PlayerId)>,
    /// The places of each gate, in a race of three or more, and how many gates closed.
    #[serde(default)]
    gates: Option<[usize; SECTIONS - 1]>,
    #[serde(default)]
    closed: usize,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

impl Maze {
    fn progress(&self, player: PlayerId) -> Progress {
        self.progress
            .iter()
            .find(|progress| progress.player == player)
            .copied()
            .unwrap_or(Progress {
                player,
                ..Default::default()
            })
    }

    fn progress_mut(&mut self, player: PlayerId) -> &mut Progress {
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

    /// The participants by rank, with their placement.
    fn ranking(&self, ctx: &Ctx) -> Vec<(PlayerId, Run, u32)> {
        let runs: Vec<(PlayerId, Run)> = ctx
            .participants()
            .into_iter()
            .map(|player| (player, self.progress(player).run()))
            .collect();
        common::ranking(&runs)
    }

    fn best(&self, player: PlayerId) -> Option<&Best> {
        self.bests.iter().find(|best| best.player == player)
    }

    /// Keeps `ghost` of `player`'s run of `time_ms` when it is its best, and tells the hub;
    /// else lets it go.
    fn keep(&mut self, ctx: &mut Ctx, player: PlayerId, ghost: u64, time_ms: u64) {
        if self
            .best(player)
            .is_some_and(|best| best.time_ms <= time_ms)
        {
            ctx.host.forget_ghost(ghost);
            return;
        }
        if let Some(account) = ctx.host.account(player) {
            // the hub answers in `on_ghost_saved`; nothing to do with a refusal
            let course = ghost_course(self.course.layout);
            let _ = ctx.host.save_ghost(ghost, &course, &account, time_ms);
        }
        self.set_best(ctx, player, ghost, time_ms);
    }

    fn set_best(&mut self, ctx: &mut Ctx, player: PlayerId, ghost: u64, time_ms: u64) {
        if let Some(old) = self.bests.iter().position(|best| best.player == player) {
            let old = self.bests.remove(old);
            if !self.races.iter().any(|race| race.ghost == old.ghost) {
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
    fn start_races(&mut self, ctx: &mut Ctx) {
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
                self.races.push(Race {
                    viewer,
                    ghost: best.ghost,
                    playback,
                });
            }
        }
    }

    /// The next gate still open, and how many of its places are left.
    fn next_gate(&self, ctx: &Ctx) -> Option<Gate> {
        let places = *self.gates?.get(self.closed)?;
        let checkpoint = self.closed + 1;
        let through = ctx
            .participants()
            .into_iter()
            .filter(|&player| self.progress(player).checkpoint >= checkpoint)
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
                .filter(|&player| self.progress(player).checkpoint < gate.checkpoint)
                .collect();
            if behind.is_empty() {
                continue;
            }
            let names: Vec<String> = behind.iter().map(|&player| ctx.name(player)).collect();
            self.stop_ghosts(ctx, &behind);
            for &player in &behind {
                ctx.eliminate(player);
            }
            ctx.tell_all(&format!(
                "Gate {} closed: {} out",
                gate.checkpoint,
                names.join(", ")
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
        let (stopped, kept): (Vec<Race>, Vec<Race>) = std::mem::take(&mut self.races)
            .into_iter()
            .partition(|race| players.contains(&race.viewer));
        self.races = kept;
        for race in stopped {
            ctx.host.stop_ghost(race.playback);
        }
    }
}

impl Game for Maze {
    fn setup(_: &mut Registry) -> Self {
        // nothing but the jumps: no blows, no hunger, no mob, nothing dropped, no harm from a
        // fall (a fall only takes back to the checkpoint)
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the jumps of the course are made for a plain jump, which a mantle onto
            // its two-block walls, a wall-kick, a long jump out of a slide, wings or a hook
            // would skip; a bounce cap a map lays still bounces
            ("sliding", false),
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        Maze {
            course: Course::new(layout_now()),
            progress: Vec::new(),
            bests: Vec::new(),
            races: Vec::new(),
            loads: Vec::new(),
            gates: None,
            closed: 0,
        }
    }

    fn settings(&self) -> Settings {
        // everyone waits in the box at the spawn, whatever the layout: the start of the round
        // takes them to the month's
        let mut settings = Settings::new("course.name", 1, 16, vec3(common::WAITING_SPAWN));
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.intro_goal = "course.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("light_blue_wool", "course.intro.checkpoints"),
            rule("purple_concrete", "course.intro.expert"),
            rule("gold_block", "course.intro.medals"),
        ];
        settings
    }

    /// From checkpoint to checkpoint of the month's layout, beside and above them, looking at
    /// the next: those within `SHOT_REACH` of the box alone, whose ground the players have
    /// (a layout farther off keeps the players' eyes).
    fn intro_shot(&self, _: &Ctx) -> Option<CameraSubject> {
        let [bx, _, bz] = common::WAITING_SPAWN;
        let tops: Vec<[f32; 3]> = (0..common::CHECKPOINTS)
            .map(|index| self.course.checkpoint(index).top())
            .take_while(|[x, _, z]| (x - bx).hypot(z - bz) <= SHOT_REACH)
            .collect();
        if tops.len() < 2 {
            return None;
        }
        let keys = tops
            .windows(2)
            .map(|pair| {
                let [[x, y, z], next] = [pair[0], pair[1]];
                CameraKey {
                    at: vec3([x - 6.0, y + 6.0, z - 10.0]),
                    look_at: vec3(next),
                }
            })
            .collect();
        Some(CameraSubject::Path(keys))
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.progress.clear();
        let players = ctx.alive();
        self.gates = common::gate_places(players.len());
        self.closed = 0;
        let start = vec3(self.course.respawn(0));
        for (&player, at) in players
            .iter()
            .zip(self.course.start_positions(players.len()))
        {
            ctx.host.teleport(player, vec3(at));
            ctx.host.set_spawn(player, Some(start));
            ctx.host.set_game_mode(player, GameMode::Adventure);
            self.progress.push(Progress {
                player,
                ..Default::default()
            });
            ctx.host.record_start(player);
            // the best on the hub, for the next start
            if self.best(player).is_none() {
                if let Some(account) = ctx.host.account(player) {
                    let course = ghost_course(self.course.layout);
                    if let Ok(request) = ctx.host.load_ghost(&course, Some(&account)) {
                        self.loads.push((request, player));
                    }
                }
            }
        }
        self.start_races(ctx);
        ctx.tell_all(
            "Run to the gold at the end: the purple line is harder but faster, and a fall takes \
             you back to your last checkpoint",
        );
        if let Some(places) = self.gates {
            ctx.tell_all(&format!(
                "Gates: only the first {} go on past checkpoint 1",
                places[0]
            ));
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ms();
        let show = ctx.elapsed_ticks().is_multiple_of(2);
        for player in ctx.alive() {
            let Some(centre) = ctx.host.position(player) else {
                continue;
            };
            let feet = [centre.x, centre.y - PLAYER_HEIGHT / 2.0, centre.z];
            let reached = self.course.checkpoint_at(feet);
            let progress = *self.progress_mut(player);
            let mut changed = false;
            if progress.finished_ms.is_none() {
                if let Some(index) = reached.filter(|&index| index > progress.checkpoint) {
                    let entry = self.progress_mut(player);
                    entry.checkpoint = index;
                    entry.reached_ms = now;
                    changed = true;
                    let respawn = vec3(self.course.respawn(index));
                    ctx.host.set_spawn(player, Some(respawn));
                    let name = ctx.name(player);
                    // the gap to the ghost it races, where it stands
                    let gap = self
                        .races
                        .iter()
                        .find(|race| race.viewer == player)
                        .and_then(|race| ctx.host.ghost_time_near(race.ghost, centre))
                        .map(|ghost_ms| format!(" ({})", ghost::gap(now, u64::from(ghost_ms))))
                        .unwrap_or_default();
                    if index == FINISH {
                        self.progress_mut(player).finished_ms = Some(now);
                        let time = common::clock(now);
                        let medal = self.course.medals.of(now);
                        let title = medal.map_or("course.finished", |medal| medal.key());
                        ctx.host.show_title(player, title, &time);
                        let medal = medal
                            .map(|medal| format!(", {} medal", medal.name().to_lowercase()))
                            .unwrap_or_default();
                        ctx.tell_all(&format!("{name} finished in {time}{medal}{gap}"));
                        if let Some(run) = ctx.host.record_stop(player) {
                            self.keep(ctx, player, run, now);
                        }
                    } else {
                        let of = format!("{index}/{}", FINISH - 1);
                        ctx.host.show_title(player, "course.checkpoint", &of);
                        ctx.host.tell(
                            player,
                            &format!("Checkpoint {of} at {}{gap}", common::clock(now)),
                        );
                    }
                }
            }
            let progress = self.progress(player);
            if self.course.fallen(feet, progress.checkpoint) {
                ctx.host
                    .teleport(player, vec3(self.course.respawn(progress.checkpoint)));
                self.progress_mut(player).falls += 1;
            }
            if show || changed {
                let run = self.progress(player).run();
                let text = common::action_bar(now, &run, &self.course.medals);
                ctx.host.action_bar(player, &text);
            }
        }
        self.close_gates(ctx);
        if self.is_over(ctx) {
            let participants = ctx.participants();
            self.stop_ghosts(ctx, &participants);
        }
    }

    /// Nobody is out: a player who dies (it should not, with no fall damage) respawns at its
    /// last checkpoint, its spawn.
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        self.stop_ghosts(ctx, &[player]);
    }

    /// A best from the hub, for a player who has none here yet.
    fn on_ghost_loaded(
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

    fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.elapsed_ticks() >= TIME_LIMIT_SECS * TICKS_PER_SECOND
            || ctx
                .alive()
                .into_iter()
                .all(|player| self.progress(player).finished_ms.is_some())
    }

    /// A finisher, free at the finish, watches the others race, its camera following one of
    /// them.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player) && self.progress(player).finished_ms.is_none()
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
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
    /// the course itself never changes, and the bests stay for the next start.
    fn reset(&mut self, ctx: &mut Ctx) {
        let players: Vec<PlayerId> = self.progress.iter().map(|p| p.player).collect();
        self.stop_ghosts(ctx, &players);
        self.progress.clear();
    }

    /// The time left, and the leaders: each one's time once it finished, else its checkpoint.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let left = TIME_LIMIT_SECS.saturating_sub(ctx.elapsed_ticks() / TICKS_PER_SECOND);
        let entries = self
            .ranking(ctx)
            .into_iter()
            .take(MAX_ENTRIES)
            .map(|(player, run, _)| HudEntry {
                label: ctx.name(player),
                value: match run.finished_ms {
                    Some(ms) => common::clock(ms),
                    None => format!("{}/{FINISH}", run.checkpoint),
                },
                color: ctx.colour_of(player),
                you: player == viewer,
                out: !ctx.is_alive(player),
            })
            .collect();
        Some(RoundHud {
            clock: clock(left * TICKS_PER_SECOND),
            urgent: left <= URGENT_SECS,
            entries,
            objective: if self.gates.is_some() {
                "course.hud.gates"
            } else {
                "course.hud.objective"
            }
            .to_string(),
        })
    }

    /// A finisher's time and its medal; the checkpoints of the others.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        match standing.time_ms {
            Some(ms) => ResultLine {
                score: common::clock(ms),
                stat: self
                    .course
                    .medals
                    .of(ms)
                    .map_or("minigame.results.time", |medal| medal.result_key())
                    .to_string(),
            },
            None => ResultLine {
                score: format!("{}/{FINISH}", standing.score),
                stat: "course.results.checkpoints".to_string(),
            },
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let ranking = self.ranking(ctx);
        let viewer = ranking.iter().position(|(player, ..)| {
            *player == viewer && ctx.member(*player).is_some_and(|m| m.alive())
        });
        let named: Vec<(String, Run, u32)> = ranking
            .into_iter()
            .map(|(player, run, placement)| (ctx.name(player), run, placement))
            .collect();
        let left = TIME_LIMIT_SECS.saturating_sub(ctx.elapsed_ticks() / TICKS_PER_SECOND);
        let gate = self.next_gate(ctx);
        common::sidebar(left, &self.course.medals, gate, &named, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Maze>);
