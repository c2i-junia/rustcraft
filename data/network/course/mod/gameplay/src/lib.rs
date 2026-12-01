//! Parkour's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`). Every player starts on the gold start and jumps along the course, in
//! adventure; a player who falls goes back to the last checkpoint it reached, nobody is ever out.
//! Its time runs in its action bar, the live ranking (checkpoint, then time) in the side panel.
//! A player who reaches the finish stays there, free; the round ends once everyone finished, or
//! after `TIME_LIMIT_SECS`. The hub gets each finisher's time (`time_ms`), the best one winning.

use common::{Course, Run, FINISH, PLAYER_HEIGHT, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::{Ctx, Game, MiniGame, Settings, Standing, TICKS_PER_SECOND};
use rustcraft_modapi::prelude::*;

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

/// The state of the round: each player's progress. The course itself is laid again from
/// `common` after a reload.
#[derive(Serialize, Deserialize)]
struct Parkour {
    #[serde(skip)]
    course: Course,
    progress: Vec<Progress>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

impl Parkour {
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
}

impl Game for Parkour {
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
        ] {
            rules::set(rule, value);
        }
        Parkour {
            course: Course::new(),
            progress: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("Parkour", 1, 16, vec3(common::WAITING_SPAWN));
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.progress.clear();
        let players = ctx.alive();
        let start = vec3(self.course.respawn(0));
        for (&player, at) in players.iter().zip(common::start_positions(players.len())) {
            ctx.host.teleport(player, vec3(at));
            ctx.host.set_spawn(player, Some(start));
            ctx.host.set_game_mode(player, GameMode::Adventure);
            self.progress.push(Progress {
                player,
                ..Default::default()
            });
        }
        ctx.tell_all("Run to the gold at the end: a fall takes you back to your last checkpoint");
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
                    if index == FINISH {
                        self.progress_mut(player).finished_ms = Some(now);
                        let time = common::clock(now);
                        ctx.host.show_title(player, "course.finished", &time);
                        ctx.tell_all(&format!("{name} finished in {time}"));
                    } else {
                        let of = format!("{index}/{}", FINISH - 1);
                        ctx.host.show_title(player, "course.checkpoint", &of);
                        ctx.host.tell(
                            player,
                            &format!("Checkpoint {of} at {}", common::clock(now)),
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
                let text = common::action_bar(now, &self.progress(player).run());
                ctx.host.action_bar(player, &text);
            }
        }
    }

    /// Nobody is out: a player who dies (it should not, with no fall damage) respawns at its
    /// last checkpoint, its spawn.
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.elapsed_ticks() >= TIME_LIMIT_SECS * TICKS_PER_SECOND
            || ctx
                .alive()
                .into_iter()
                .all(|player| self.progress(player).finished_ms.is_some())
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
        common::sidebar(left, &named, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Parkour>);
