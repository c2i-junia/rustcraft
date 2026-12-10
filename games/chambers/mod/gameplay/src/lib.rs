//! The Chambers' gameplay, as the pack's `gameplay.wasm`: a race of the kit of the mini-games
//! (`docs/MINIGAMES.md`, `rustcraft_minigame_kit::race`) through the five chambers of `common`,
//! each player in its own lane with a portal gun, its blue and orange portals its own.
//!
//! A player may not break nor place a block (an empty build zone), but shoots portals: the kit's
//! Adventure forbids that too, so the round plays in Survival, with no hunger, no blows, no mob
//! and no harm from a fall. A fall, or a player stuck at the bottom of a chute with no portal to
//! go on, takes it back to the airlock of its chamber; reaching an airlock, falling and leaving
//! clear its portals, as an emancipation grid does. Its time and the portals it placed show over
//! its hotbar, in its side panel and in the results; the hub gets its time (`time_ms`) and its
//! portals (`portals`).
//!
//! Alone, a player races the ghost of its best (the kit's), and a new best is played back to it at
//! once at the finish, at half speed. With others, each in its lane, there is no ghost; from three
//! players on, the gates of the kit leave fewer and fewer through each airlock.

use std::sync::OnceLock;

use common::{clock, Course, CHAMBERS, FINISH, TIME_LIMIT_SECS};
use rustcraft_minigame_kit::race::{self, Moment, Race, Track};
use rustcraft_minigame_kit::{rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing};
use rustcraft_modapi::client::{lang, lang_line, RoundHud, Verdict};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::players::PlacedPortal;
use rustcraft_modapi::prelude::*;

/// The ticks a player stands at the bottom of a chute before it is taken back: 2 seconds.
const STUCK_TICKS: u32 = 40;
/// The last seconds of a new best played back at the finish, and how fast.
const REPLAY_TICKS: u32 = 6 * 20;
const REPLAY_SPEED: f32 = 0.5;
/// The slot of the hotbar the portal gun is kept in.
const GUN_SLOT: u8 = 0;

/// The course, laid again from `common` whenever the mod starts.
fn course() -> &'static Course {
    static COURSE: OnceLock<Course> = OnceLock::new();
    COURSE.get_or_init(Course::new)
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// A portal as compared from a tick to the next: its anchor and the way it faces.
type Seen = [i32; 6];

fn seen(portal: &PlacedPortal) -> Seen {
    let (a, f) = (portal.anchor, portal.facing);
    [a.x, a.y, a.z, f.x, f.y, f.z]
}

/// What the game keeps of a player besides its race: its portals as last seen (blue, orange),
/// how many it placed this round, and how long it stands stuck.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Runner {
    player: PlayerId,
    seen: [Option<Seen>; 2],
    placed: u32,
    stuck_ticks: u32,
}

/// The state of the round: the race (each player's progress, lane, ghosts and gates) and the
/// portals of each runner. The course itself is laid again from `common`.
#[derive(Serialize, Deserialize)]
struct Chambers {
    race: Race,
    #[serde(default)]
    runners: Vec<Runner>,
}

impl Chambers {
    fn runner(&mut self, player: PlayerId) -> &mut Runner {
        let index = match self.runners.iter().position(|r| r.player == player) {
            Some(index) => index,
            None => {
                self.runners.push(Runner {
                    player,
                    ..Default::default()
                });
                self.runners.len() - 1
            }
        };
        &mut self.runners[index]
    }

    fn placed(&self, player: PlayerId) -> u32 {
        self.runners
            .iter()
            .find(|r| r.player == player)
            .map_or(0, |r| r.placed)
    }

    /// The emancipation: the portals of `player` go.
    fn emancipate(&mut self, ctx: &mut Ctx, player: PlayerId) {
        ctx.host.clear_portals(player);
        let runner = self.runner(player);
        runner.seen = [None; 2];
        runner.stuck_ticks = 0;
    }

    /// Counts the portals `player` placed since the last tick: each colour newly where it was
    /// not. A portal shot again onto the very same panel is not counted.
    fn count_portals(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let portals = ctx.host.portals(player);
        let now: [Option<Seen>; 2] = [false, true].map(|orange| {
            portals
                .iter()
                .find(|portal| portal.orange == orange)
                .map(seen)
        });
        let runner = self.runner(player);
        for (before, after) in runner.seen.iter().zip(now) {
            if after.is_some() && after != *before {
                runner.placed += 1;
            }
        }
        runner.seen = now;
    }

    /// Takes `player` back to the airlock of its chamber once it stood `STUCK_TICKS` at the
    /// bottom of a chute.
    fn unstick(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(centre) = ctx.host.position(player) else {
            return;
        };
        let feet = [centre.x, centre.y - common::PLAYER_HEIGHT / 2.0, centre.z];
        let stuck = course().stuck_at(feet);
        let runner = self.runner(player);
        runner.stuck_ticks = if stuck { runner.stuck_ticks + 1 } else { 0 };
        if runner.stuck_ticks < STUCK_TICKS {
            return;
        }
        let back = course().lane_respawn(self.race.lane(player), self.race.run(player).checkpoint);
        ctx.host.teleport(player, vec3(back));
        self.emancipate(ctx, player);
        ctx.host
            .tell_lang(player, &lang("chambers.chat.stuck", &[]));
    }

    /// Gives `player` its portal gun again if it has none.
    fn arm(ctx: &mut Ctx, player: PlayerId) {
        let gun = item("portal_gun");
        if ctx.host.count_item(player, gun) == 0 {
            ctx.host.set_slot(player, GUN_SLOT, gun, 1);
            ctx.host.select_slot(player, GUN_SLOT);
        }
    }

    /// A new best of `player`, alone, played back to it at once, its last seconds at half speed.
    fn replay(&self, ctx: &mut Ctx, player: PlayerId) {
        let finished = self.race.run(player).finished_ms;
        let Some((ghost, time_ms)) = self.race.best_ghost(player) else {
            return;
        };
        if finished != Some(time_ms) {
            return;
        }
        let ticks = ctx.host.ghost_ticks(ghost).unwrap_or(0);
        let start = ticks.saturating_sub(REPLAY_TICKS) as i32;
        let colour = ctx.colour_of(player);
        ctx.host
            .play_replay(&[player], ghost, start, colour, REPLAY_SPEED);
        ctx.host
            .tell_lang(player, &lang("chambers.chat.replay", &[]));
    }
}

impl Game for Chambers {
    fn setup(_: &mut Registry) -> Self {
        // nothing but the portals: no blows, no hunger, no mob, nothing dropped, no harm from a
        // fall; none of the moves that would skip a gap without them
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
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
        Chambers {
            race: Race::new(TIME_LIMIT_SECS),
            runners: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("chambers.name", 1, 8, vec3(common::WAITING_SPAWN));
        // no accessory: the slots locked empty, every player on the same feet
        settings.loadout = Some(Vec::new());
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.intro_goal = "chambers.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("portal_gun", "chambers.intro.gun"),
            rule("white_concrete", "chambers.intro.panels"),
            rule("light_blue_stained_glass", "chambers.intro.airlocks"),
            rule("purple_concrete", "chambers.intro.expert"),
            rule("gold_block", "chambers.intro.medals"),
        ];
        // no replay of the kit (`replay_secs` 0): its recording of the last seconds would take
        // the place of the race's recording of a whole run, the ghost of a best
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.runners.clear();
        for player in ctx.alive() {
            ctx.host.clear_portals(player);
        }
        self.race.start(ctx, course(), "chambers.chat.welcome");
        let first = &course().chambers[0];
        for player in ctx.alive() {
            // the race puts the players in adventure, where no portal is shot
            ctx.host.set_game_mode(player, GameMode::Survival);
            ctx.host.set_build_zones(player, Some(&[]));
            Self::arm(ctx, player);
            self.runner(player);
            let title = format!("chambers.chamber.{}", first.key);
            let hint = format!("chambers.hint.{}", first.key);
            ctx.host.show_title(player, &title, &hint);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let course = course();
        for moment in self.race.tick(ctx, course) {
            match moment {
                Moment::Reached { player, checkpoint } => {
                    self.emancipate(ctx, player);
                    if checkpoint < FINISH {
                        let key = course.chambers[checkpoint].key;
                        let title = format!("chambers.chamber.{key}");
                        let hint = format!("chambers.hint.{key}");
                        ctx.host.show_title(player, &title, &hint);
                    } else {
                        let placed = self.placed(player).to_string();
                        let text = lang("chambers.chat.portals", &[&ctx.name(player), &placed]);
                        ctx.tell_all_lang(&text);
                        if ctx.participants().len() == 1 {
                            self.replay(ctx, player);
                        }
                    }
                }
                Moment::Fell { player, .. } => self.emancipate(ctx, player),
            }
        }
        let now = ctx.elapsed_ms();
        for player in ctx.alive() {
            let run = self.race.run(player);
            if run.finished_ms.is_some() {
                continue;
            }
            Self::arm(ctx, player);
            self.count_portals(ctx, player);
            self.unstick(ctx, player);
            // over the kit's: the time, the chamber and the portals placed
            let text = lang(
                "chambers.bar",
                &[
                    &clock(now),
                    &(run.checkpoint + 1).to_string(),
                    &CHAMBERS.to_string(),
                    &self.placed(player).to_string(),
                ],
            );
            ctx.host.action_bar_lang(player, &text);
        }
        // out at a gate, a player leaves no portal behind
        for player in ctx.participants() {
            if !ctx.is_alive(player) && !ctx.host.portals(player).is_empty() {
                self.emancipate(ctx, player);
            }
        }
    }

    /// Nobody dies (no fall damage, no blows): a player who would respawns at its airlock.
    fn on_death(&mut self, _: &mut Ctx, _: PlayerId, _: Option<PlayerId>) {}

    fn on_leave(&mut self, ctx: &mut Ctx, player: PlayerId) {
        self.race.on_leave(ctx, player);
        ctx.host.clear_portals(player);
    }

    fn on_ghost_loaded(
        &mut self,
        ctx: &mut Ctx,
        request: u64,
        ghost: Result<Option<LoadedGhost>, String>,
    ) {
        self.race.on_ghost_loaded(ctx, request, ghost);
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.race.is_over(ctx)
    }

    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        self.race.in_play(ctx, player)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        self.race.results(ctx)
    }

    /// Played again: the progress, the portals and their count go; the bests stay.
    fn reset(&mut self, ctx: &mut Ctx) {
        for runner in &self.runners {
            ctx.host.clear_portals(runner.player);
        }
        self.runners.clear();
        self.race.reset(ctx);
    }

    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        Some(
            self.race
                .hud(ctx, viewer, "chambers.hud.objective", "chambers.hud.gates"),
        )
    }

    /// A finisher's time, the others' airlocks out of the finish, each followed by the portals it
    /// placed and their word, then the medal: "1:23.4 · 7 portals, gold medal", "2/5 · 4 portals".
    /// The client writes the score, then the text of the stat's key, which takes no number: the
    /// count of portals ends the score so that the word right after it is its own, in the singular
    /// for one portal (the keys ending in `_one`).
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let line = race::result_line_of(&course().medals, standing, FINISH);
        let placed = self.placed(standing.player);
        let one = if placed == 1 { "_one" } else { "" };
        let stat = match line.stat.rsplit('.').next() {
            Some(medal @ ("ember" | "gold" | "silver" | "bronze"))
                if standing.time_ms.is_some() =>
            {
                format!("chambers.results.{medal}{one}")
            }
            _ => format!("chambers.results.portals{one}"),
        };
        ResultLine {
            score: format!("{} · {placed}", line.score),
            stat,
        }
    }

    /// Alone, a run that reached the finish is a victory and one the clock stopped a defeat, not
    /// the kit's draw of a round nobody won; a race keeps the kit's verdict.
    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        match self.race.results(ctx).as_slice() {
            [alone] if alone.player == viewer => Some(if alone.time_ms.is_some() {
                Verdict::Victory
            } else {
                Verdict::Defeat
            }),
            _ => None,
        }
    }

    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        vec![(
            "portals".to_string(),
            i64::from(self.placed(standing.player)),
        )]
    }

    /// The kit's (the time left, the medals, the next gate, the ranking), the portals the
    /// viewer placed under the time left.
    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let mut lines = self.race.sidebar(ctx, viewer, &course().medals);
        let placed = self.placed(viewer).to_string();
        lines.insert(1, lang_line("chambers.sidebar.portals", &[&placed]));
        // 15 lines at most: one row of the ranking less
        if lines.len() > 15 {
            lines.remove(lines.len() - 3);
        }
        lines
    }
}

rustcraft_modapi::gameplay!(MiniGame<Chambers>);
